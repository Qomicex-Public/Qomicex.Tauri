// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 本地 Yggdrasil 服务：让离线账户在游戏内显示启动器里设置的皮肤。
//!
//! 独立监听 `127.0.0.1:0`（动态端口），不经过主 `/api` 监听——release 用
//! `QOMICEX_NO_TCP=1` 关掉了 TCP 监听，挂在主监听上会直接失效。
//!
//! 启动离线账户时把 authlib-injector 指向本服务（见 `launch_args`），游戏便从
//! `/sessionserver/session/minecraft/profile/{uuid}` 取到纹理属性。纹理属性必须
//! 用 metadata 里的 `signaturePublickey` 对应私钥签名，游戏端才会采信。
//!
//! 只暴露 `Offline` 账户：其它账户的皮肤有各自的远端来源，不该从本机泄露。

use std::path::PathBuf;
use std::sync::OnceLock;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::{EncodePublicKey, LineEnding};
use rsa::signature::{SignatureEncoding, Signer};
use rsa::PrivateKey;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

use crate::endpoints::skin::SkinService;
use crate::services::account::StoredAccount;
use crate::state::{SharedState, APP_VERSION};

/// 内嵌的 authlib-injector 版本；写进解包后的文件名，升级时不会复用旧文件。
const JAR_VERSION: &str = "1.2.8";
const JAR_BYTES: &[u8] = include_bytes!("../../Resources/authlib-injector.jar");

static PORT: OnceLock<u16> = OnceLock::new();
static SIGNING_KEY: OnceLock<PrivateKey> = OnceLock::new();

/// 本服务的动态端口（`spawn` 成功后才有值）。
pub fn port() -> Option<u16> {
    PORT.get().copied()
}

fn base_url() -> Option<String> {
    port().map(|port| format!("http://localhost:{port}"))
}

fn signing_key() -> &'static PrivateKey {
    SIGNING_KEY.get_or_init(|| {
        PrivateKey::new(&mut getrandom4::SysRng, 2048).expect("generate local yggdrasil key")
    })
}

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/", get(metadata))
        .route(
            "/sessionserver/session/minecraft/profile/{uuid}",
            get(profile),
        )
        .route("/sessionserver/session/minecraft/join", post(join))
        .route("/textures/{uuid}/{file}", get(texture))
}

/// 解包内嵌的 authlib-injector，返回可传给 `-javaagent:` 的路径。
pub fn ensure_jar() -> std::io::Result<PathBuf> {
    let dir = crate::settings::resolve_base_dir();
    let path = dir.join(format!("authlib-injector-{JAR_VERSION}.jar"));
    let up_to_date = std::fs::metadata(&path)
        .map(|meta| meta.len() as usize == JAR_BYTES.len())
        .unwrap_or(false);
    if !up_to_date {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&path, JAR_BYTES)?;
    }
    Ok(path)
}

/// 启动游戏时需要的 `-javaagent` 参数。
///
/// - 离线账户：只有设置过本地皮肤才注入（没有皮肤就保持原版行为）。
/// - Yggdrasil / 统一通行证：始终按账户的验证服务器地址注入。
pub fn launch_args(account: Option<&StoredAccount>) -> Vec<String> {
    let Some(account) = account else {
        return Vec::new();
    };
    let server = match account.login_method.to_ascii_lowercase().as_str() {
        "offline" if crate::endpoints::skin::local_skin_exists(&account.uuid) => base_url(),
        "yggdrasil" | "统一通行证" => account.server_url.clone(),
        _ => None,
    };
    let Some(server) = server.filter(|url| !url.trim().is_empty()) else {
        return Vec::new();
    };
    let Ok(jar) = ensure_jar() else {
        tracing::warn!("authlib-injector 解包失败，本次启动不注入皮肤支持");
        return Vec::new();
    };
    vec![format!("-javaagent:{}={server}", jar.display())]
}

/// 绑定动态端口并在后台提供服务。端口失败只影响皮肤，不阻断启动。
pub async fn spawn(
    state: SharedState,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) -> std::io::Result<u16> {
    let _ = ensure_jar();
    // 预热密钥：首次生成 RSA-2048 需要几十到几百毫秒，别压在第一个游戏请求上。
    let _ = signing_key();

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let _ = PORT.set(port);
    let app = router();
    tokio::spawn(async move {
        let served = axum::serve(listener, app.with_state(state))
            .with_graceful_shutdown(async move {
                if !*shutdown.borrow() {
                    let _ = shutdown.changed().await;
                }
            })
            .await;
        if let Err(error) = served {
            tracing::warn!(%error, "本地 Yggdrasil 服务退出");
        }
    });
    tracing::info!(port, "本地 Yggdrasil 皮肤服务已启动");
    Ok(port)
}

async fn metadata() -> Response {
    let body = metadata_json(signing_key());
    ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

fn metadata_json(key: &PrivateKey) -> Value {
    json!({
        "meta": {
            "serverName": "Qomicex Launcher (Offline)",
            "implementationName": "Qomicex Launcher",
            "implementationVersion": APP_VERSION,
            "feature.non_email_login": true,
        },
        "skinDomains": ["localhost", "127.0.0.1"],
        "signaturePublickey": public_key_pem(key),
    })
}

fn public_key_pem(key: &PrivateKey) -> String {
    key.to_public_key()
        .to_public_key_pem(LineEnding::LF)
        .expect("encode local yggdrasil public key")
}

fn sign_value(key: &PrivateKey, value: &str) -> String {
    let signing_key = SigningKey::<Sha1>::new(key.clone());
    STANDARD.encode(signing_key.sign(value.as_bytes()).to_vec())
}

/// 32 位无连字符小写 UUID；不是合法 UUID 返回 `None`。
fn compact_uuid(raw: &str) -> Option<String> {
    let compact = raw.replace('-', "").to_ascii_lowercase();
    if compact.len() == 32 && compact.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(compact)
    } else {
        None
    }
}

fn dashed_uuid(compact: &str) -> String {
    format!(
        "{}-{}-{}-{}-{}",
        &compact[0..8],
        &compact[8..12],
        &compact[12..16],
        &compact[16..20],
        &compact[20..32]
    )
}

/// 账户存的是带连字符的 UUID，游戏请求的是无连字符形式；两种都试。
///
/// 离线启动时 core 会把 `--uuid` 覆盖成 `OfflinePlayer:{name}` 的 v3 UUID
/// （`jvm_args.rs` 的 legacy 分支），而账户 UUID 可能是随机值或用户手填，两者不一定
/// 相等。因此直接查找失败后，再按「名称派生的离线 UUID」匹配离线账户，否则游戏请求
/// profile 会 404、回退默认皮肤。
async fn find_offline_account(state: &SharedState, compact: &str) -> Option<StoredAccount> {
    for candidate in [compact.to_string(), dashed_uuid(compact)] {
        if let Ok(Some(account)) = state.account.get_account(&candidate).await {
            if account.login_method.eq_ignore_ascii_case("Offline") {
                return Some(account);
            }
            return None;
        }
    }
    let accounts = state.account.get_accounts().await.ok()?;
    let matched = accounts.into_iter().find(|account| {
        account.login_method.eq_ignore_ascii_case("Offline")
            && crate::endpoints::auth::offline_uuid(&account.name) == compact
    })?;
    state
        .account
        .get_account(&matched.uuid)
        .await
        .ok()
        .flatten()
}

async fn profile(
    State(state): State<SharedState>,
    AxumPath(uuid): AxumPath<String>,
    Query(_query): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let Some(compact) = compact_uuid(&uuid) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(account) = find_offline_account(&state, &compact).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let skin = SkinService::new(state.http_client.clone()).get_local_skin(&account.uuid);
    let model = SkinService::new(state.http_client.clone())
        .local_skin_model(&account.uuid)
        // 与 `/api/skin/profile` 的离线默认一致：没有模型文件时按细臂（slim）。
        .unwrap_or_else(|| "slim".to_string());
    let base = base_url().unwrap_or_default();
    let body = profile_json(
        signing_key(),
        &base,
        &compact,
        &account.name,
        skin.as_deref(),
        &model,
    );
    ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

fn profile_json(
    key: &PrivateKey,
    base_url: &str,
    compact: &str,
    name: &str,
    skin: Option<&[u8]>,
    model: &str,
) -> Value {
    let Some(skin) = skin else {
        return json!({ "id": compact, "name": name });
    };
    let hash = skin_hash(skin);
    let mut texture = json!({ "url": format!("{base_url}/textures/{compact}/{hash}.png") });
    if model == "slim" {
        texture["metadata"] = json!({ "model": "slim" });
    }
    let payload = json!({
        "timestamp": now_millis(),
        "profileId": compact,
        "profileName": name,
        "textures": { "SKIN": texture },
    });
    let value = STANDARD.encode(payload.to_string());
    let signature = sign_value(key, &value);
    json!({
        "id": compact,
        "name": name,
        "properties": [{ "name": "textures", "value": value, "signature": signature }],
    })
}

async fn join() -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn texture(
    State(state): State<SharedState>,
    AxumPath((uuid, file)): AxumPath<(String, String)>,
) -> Response {
    let Some(compact) = compact_uuid(&uuid) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(account) = find_offline_account(&state, &compact).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(bytes) = SkinService::new(state.http_client.clone()).get_local_skin(&account.uuid)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // URL 里的哈希是内容寻址的一部分：皮肤已更新时不返回新内容，避免旧 URL 在
    // 客户端/代理上缓存 30 天后仍显示旧皮肤。缓存未命中由客户端重新拉 profile 解决。
    let requested = file.strip_suffix(".png").unwrap_or(file.as_str());
    if requested != skin_hash(&bytes) {
        return (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "no-store")]).into_response();
    }
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "public, max-age=2592000"),
        ],
        bytes,
    )
        .into_response()
}

fn skin_hash(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::pkcs1v15::{Signature, VerifyingKey};
    use rsa::signature::Verifier;

    fn test_key() -> PrivateKey {
        PrivateKey::new(&mut getrandom4::SysRng, 2048).unwrap()
    }

    #[test]
    fn metadata_declares_local_skin_domains_and_public_key() {
        let body = metadata_json(&test_key());
        let domains = body["skinDomains"].as_array().unwrap();
        assert!(domains.iter().any(|value| value == "localhost"));
        let pem = body["signaturePublickey"].as_str().unwrap();
        assert!(pem.starts_with("-----BEGIN PUBLIC KEY-----"));
        assert_eq!(body["meta"]["serverName"], "Qomicex Launcher (Offline)");
    }

    #[test]
    fn profile_without_skin_has_no_textures_property() {
        let body = profile_json(
            &test_key(),
            "http://localhost:1234",
            "0123456789abcdef0123456789abcdef",
            "Steve",
            None,
            "classic",
        );
        assert!(body.get("properties").is_none());
        assert_eq!(body["name"], "Steve");
    }

    #[test]
    fn signed_textures_property_verifies_with_metadata_key() {
        let key = test_key();
        let skin = [0u8, 1, 2, 3];
        let body = profile_json(
            &key,
            "http://localhost:1234",
            "0123456789abcdef0123456789abcdef",
            "Alex",
            Some(&skin),
            "slim",
        );
        let prop = &body["properties"][0];
        let value = prop["value"].as_str().unwrap();
        let signature = STANDARD
            .decode(prop["signature"].as_str().unwrap())
            .unwrap();
        let verifier = VerifyingKey::<Sha1>::new(key.to_public_key());
        let parsed = Signature::try_from(signature.as_slice()).unwrap();
        verifier.verify(value.as_bytes(), &parsed).unwrap();

        let payload = STANDARD.decode(value).unwrap();
        let decoded: Value = serde_json::from_slice(&payload).unwrap();
        assert_eq!(decoded["textures"]["SKIN"]["metadata"]["model"], "slim");
        let url = decoded["textures"]["SKIN"]["url"].as_str().unwrap();
        assert!(url.starts_with("http://localhost:1234/textures/0123456789abcdef0123456789abcdef/"));
        // 1.12.2 会把 URL 最后一段当缓存文件名，`?query` 在 Windows 上非法。
        assert!(!url.contains('?'));
        assert!(url.ends_with(".png"));
    }

    #[test]
    fn uuid_forms_are_normalized() {
        let compact = compact_uuid("01234567-89AB-CDEF-0123-456789ABCDEF").unwrap();
        assert_eq!(compact, "0123456789abcdef0123456789abcdef");
        assert_eq!(
            dashed_uuid(&compact),
            "01234567-89ab-cdef-0123-456789abcdef"
        );
        assert!(compact_uuid("not-a-uuid").is_none());
    }

    #[test]
    fn legacy_uuid_is_derived_from_name() {
        // 1.12.2 实测：离线启动的 --uuid 是 OfflinePlayer:JunSi 的 v3 UUID，
        // 与账户里存的随机 UUID 不同，服务端必须按名称回退匹配。
        assert_eq!(
            crate::endpoints::auth::offline_uuid("JunSi"),
            "1bf9be648d293add8df5869d7277b77a"
        );
    }
}
