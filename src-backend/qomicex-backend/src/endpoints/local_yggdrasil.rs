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
use crate::services::account::{AccountInfo, StoredAccount};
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
    let Some(server) = server
        .map(|url| url.trim().to_string())
        .filter(|url| valid_agent_server(url))
    else {
        tracing::warn!("账户的验证服务器地址不合法，跳过 authlib-injector 注入");
        return Vec::new();
    };
    let Ok(jar) = ensure_jar() else {
        tracing::warn!("authlib-injector 解包失败，本次启动不注入皮肤支持");
        return Vec::new();
    };
    vec![format!(
        "-javaagent:{}={server}",
        quote_path(&jar.display().to_string())
    )]
}

/// core 会把 JVM 参数拼成一行再按空白切分，路径含空白时必须加引号，
/// 否则 `C:\Users\John Smith\...` 会被拆成两个参数，JVM 直接打不开 agent。
fn quote_path(path: &str) -> String {
    if path.chars().any(char::is_whitespace) {
        format!("\"{path}\"")
    } else {
        path.to_string()
    }
}

/// `-javaagent` 的服务器地址必须是干净的 http(s) URL。
///
/// 该值来自账户库（可被 `POST /account` 写入任意字符串），而 core 会按空白切分
/// JVM 参数；带空白的内容会被拆成额外的 JVM 选项，必须拒绝。
fn valid_agent_server(server: &str) -> bool {
    (server.starts_with("http://") || server.starts_with("https://"))
        && !server.chars().any(|ch| ch.is_whitespace() || ch == '"')
}

/// 合并注入参数；用户已自带 `-javaagent` 时跳过，避免重复加载 agent。
pub fn merge_launch_args(existing: &mut Vec<String>, agent_args: &[String]) {
    if existing.iter().any(|arg| arg.starts_with("-javaagent")) {
        return;
    }
    existing.extend(agent_args.iter().cloned());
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

/// 离线账户的两种匹配：名称派生的 UUID 与账户里存储的 UUID。
///
/// 离线启动时 core 会把 `--uuid` 覆盖成 `OfflinePlayer:{name}` 的 v3 UUID
/// （`jvm_args.rs` 的 legacy 分支），而账户 UUID 可能是随机值或用户手填，两者不一定
/// 相等。只按存储 UUID 查会让这些账户的 profile 请求 404、回退默认皮肤。
fn offline_name_matches(login_method: &str, name: &str, compact: &str) -> bool {
    login_method.eq_ignore_ascii_case("Offline")
        && crate::endpoints::auth::offline_uuid(name) == compact
}

fn offline_stored_uuid_matches(login_method: &str, uuid: &str, compact: &str) -> bool {
    login_method.eq_ignore_ascii_case("Offline")
        && crate::util::uuid::parse(uuid).as_deref() == Some(compact)
}

fn pick_offline_account<'a>(accounts: &'a [AccountInfo], compact: &str) -> Option<&'a AccountInfo> {
    // 名称派生的 UUID 就是离线启动时游戏请求的 UUID，优先它能区分规范化后 UUID
    // 相同的存量账户；没有名称命中时再回退到存储 UUID。
    accounts
        .iter()
        .find(|account| offline_name_matches(&account.login_method, &account.name, compact))
        .or_else(|| {
            accounts.iter().find(|account| {
                offline_stored_uuid_matches(&account.login_method, &account.uuid, compact)
            })
        })
}

async fn find_offline_account(state: &SharedState, compact: &str) -> Option<StoredAccount> {
    let accounts = state.account.get_accounts().await.ok()?;
    let matched = pick_offline_account(&accounts, compact)?;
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
    let Some(compact) = crate::util::uuid::parse(&uuid) else {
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
    let Some(compact) = crate::util::uuid::parse(&uuid) else {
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
    fn javaagent_path_is_quoted_only_when_it_has_spaces() {
        assert_eq!(
            quote_path(r"C:\qomicex-launcher\authlib-injector-1.2.8.jar"),
            r"C:\qomicex-launcher\authlib-injector-1.2.8.jar"
        );
        assert_eq!(
            quote_path(r"C:\Users\John Smith\authlib-injector-1.2.8.jar"),
            r#""C:\Users\John Smith\authlib-injector-1.2.8.jar""#
        );
    }

    fn info(name: &str, uuid: &str) -> AccountInfo {
        AccountInfo {
            name: name.to_string(),
            uuid: uuid.to_string(),
            token: String::new(),
            access_token: String::new(),
            refresh_token: String::new(),
            login_method: "Offline".to_string(),
            last_used: 0,
            has_token: false,
            is_default: false,
            server_url: None,
            oauth_provider: None,
        }
    }

    #[test]
    fn agent_server_must_be_clean_http_url() {
        assert!(valid_agent_server("http://localhost:49776"));
        assert!(valid_agent_server("https://littleskin.cn/api/yggdrasil"));
        assert!(!valid_agent_server("https://example.com -Dfoo"));
        assert!(!valid_agent_server("https://example.com/a b"));
        assert!(!valid_agent_server(""));
    }

    #[test]
    fn offline_accounts_prefer_name_derived_uuid() {
        let derived = crate::endpoints::auth::offline_uuid("JunSi");
        let stored = "83e638e6-7ae3-c54c-a7e1-82aaec2e41d2";

        // 旧账户的存储 UUID 恰好等于 JunSi 的派生 UUID，但它不是实际启动的账户；
        // 名称命中优先，避免返回旧账户的皮肤。
        let accounts = vec![info("Old", &derived), info("JunSi", stored)];
        assert_eq!(
            pick_offline_account(&accounts, &derived).unwrap().name,
            "JunSi"
        );

        // 没有名称命中时按存储 UUID 回退。
        let compact = crate::util::uuid::parse(stored).unwrap();
        assert_eq!(
            pick_offline_account(&accounts, &compact).unwrap().name,
            "JunSi"
        );

        // 非离线账户不参与匹配。
        let mut microsoft = info("MS", &compact);
        microsoft.login_method = "Microsoft".to_string();
        assert!(pick_offline_account(std::slice::from_ref(&microsoft), &compact).is_none());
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
