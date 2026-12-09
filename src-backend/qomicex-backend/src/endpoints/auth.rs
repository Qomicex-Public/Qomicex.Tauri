// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Auth endpoints (port of Endpoints/AuthEndpoints.cs).
//!
//! Handles offline / Microsoft (device-code + poll + info + refresh) /
//! Yggdrasil (external auth) / tongyi login, token validation and
//! invalidation. Persists accounts through `state.account` and performs
//! authentication through `state.core.auth()` (qomicex_core AuthProvider),
//! except the raw Yggdrasil routes (yggdrasil / tongyi / validate / invalidate)
//! which call the account's own auth server directly like the C# source does.
//!
//! NOTE ON PREFIX: routes are declared relative to the "/api" nest and start
//! with "/auth/...", producing the public paths /api/auth/... (see app.rs).

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};

use qomicex_core::api::auth::AuthProvider;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::services::account::{AccountService, StoredAccount};
use crate::state::SharedState;

const YGGDRASIL_DEFAULT: &str = "https://littleskin.cn/api/yggdrasil";

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/auth/offline", post(offline))
        .route("/auth/microsoft/device-code", post(microsoft_device_code))
        .route("/auth/microsoft/poll", post(microsoft_poll))
        .route("/auth/microsoft/info", post(microsoft_info))
        .route("/auth/microsoft/refresh", post(microsoft_refresh))
        .route("/auth/yggdrasil", post(yggdrasil))
        .route("/auth/yggdrasil/select", post(yggdrasil_select))
        .route("/auth/tongyi", post(tongyi))
        .route("/auth/validate", post(validate))
        .route("/auth/invalidate", post(invalidate))
}

// ---------------------------------------------------------------------------
// Request DTOs
// ---------------------------------------------------------------------------

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AuthRequest {
    pub username: Option<String>,
    pub password: Option<String>,
    pub access_token: Option<String>,
    pub server_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrosoftInfoRequest {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrosoftRefreshRequest {
    pub account_uuid: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YggdrasilSelectRequest {
    pub access_token: String,
    #[serde(default)]
    pub client_token: Option<String>,
    #[serde(default)]
    pub server_url: Option<String>,
    #[serde(default)]
    pub selected_profiles: Vec<YggdrasilProfileInfo>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YggdrasilProfileInfo {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TongyiLoginRequest {
    pub server_id: String,
    pub email: String,
    pub password: String,
}

// ---------------------------------------------------------------------------
// Response DTOs
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthResponse {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_in: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_pending: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrosoftRefreshResponse {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expired: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YggdrasilProfilesResponse {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profiles: Option<Vec<YggdrasilProfileInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidateResponse {
    pub valid: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageResponse {
    pub message: String,
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// POST /api/auth/offline
///
/// Offline login does not depend on the (Microsoft-bound) singleton
/// `core.auth()`. It computes the offline UUID directly (MD5 of
/// "OfflinePlayer:{name}", v3, 32-hex no-dash — matching the core
/// OfflineAuthProvider.generate_uuid), then persists the account.
async fn offline(
    State(state): State<SharedState>,
    Json(req): Json<AuthRequest>,
) -> ApiResult<Json<AuthResponse>> {
    let name = req.username.clone().unwrap_or_else(|| "Player".to_string());
    let uuid = offline_uuid(&name);
    let access_token = uuid::Uuid::new_v4().to_string();

    let response = AuthResponse {
        success: true,
        username: Some(name.clone()),
        access_token: Some(access_token.clone()),
        uuid: Some(uuid.clone()),
        user_type: Some("legacy".to_string()),
        error_message: None,
        refresh_token: None,
        device_code: None,
        user_code: None,
        verification_uri: None,
        interval: None,
        expires_in: None,
        is_pending: None,
    };

    // Persist the offline account and make it default when none exists yet.
    let mut account = StoredAccount {
        name,
        uuid: uuid.clone(),
        token: access_token.clone(),
        access_token,
        refresh_token: String::new(),
        login_method: "Offline".to_string(),
        last_used: now_unix(),
        is_default: false,
        server_url: None,
        oauth_provider: None,
        oauth_refresh_token: None,
    };
    let _ = state.account.auto_set_default_on_save(&mut account).await;

    Ok(Json(response))
}

/// Offline UUID: MD5("OfflinePlayer:{name}"), version-nibble 3, 32-hex no dash.
/// Non-empty names defer to core's `generate_uuid` (same algorithm). Empty names
/// keep the historical MD5-derived value: core returns an empty string for that
/// case, which would change the stored UUID of a blank offline account.
pub(crate) fn offline_uuid(name: &str) -> String {
    if !name.is_empty() {
        return qomicex_core::util::platform::generate_uuid(name);
    }

    use md5::{Digest, Md5};
    let mut hasher = Md5::new();
    hasher.update(format!("OfflinePlayer:{name}"));
    let digest = hasher.finalize();
    let mut hash = [0u8; 16];
    hash.copy_from_slice(digest.as_slice());
    hash[6] = (hash[6] & 0x0f) | 0x30;
    hash[8] = (hash[8] & 0x3f) | 0x80;
    let mut s = String::with_capacity(32);
    use std::fmt::Write as _;
    for b in hash {
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// POST /api/auth/microsoft/device-code
async fn microsoft_device_code(State(state): State<SharedState>) -> ApiResult<Json<AuthResponse>> {
    let device = state
        .core
        .auth()
        .start_device_code()
        .await
        .map_err(map_core_err)?
        .ok_or_else(|| {
            ApiError::bad_request(
                "NOT_SUPPORTED",
                "Device code flow not supported by current auth provider",
            )
        })?;
    Ok(Json(AuthResponse {
        success: true,
        username: None,
        access_token: None,
        uuid: None,
        user_type: Some("microsoft".to_string()),
        error_message: None,
        refresh_token: None,
        device_code: Some(device.device_code),
        user_code: Some(device.user_code),
        verification_uri: Some(device.verification_uri),
        interval: Some(device.interval),
        expires_in: Some(device.expires_in),
        is_pending: None,
    }))
}

/// POST /api/auth/microsoft/poll
async fn microsoft_poll(
    State(state): State<SharedState>,
    Json(req): Json<AuthRequest>,
) -> ApiResult<Json<AuthResponse>> {
    let device_code = req.access_token.as_deref().unwrap_or("");
    if device_code.is_empty() {
        return Err(ApiError::bad_request(
            "MISSING_PARAMETER",
            "deviceCode is required",
        ));
    }
    let poll = state
        .core
        .auth()
        .poll_for_token(device_code)
        .await
        .map_err(map_core_err)?
        .ok_or_else(|| {
            ApiError::bad_request(
                "NOT_SUPPORTED",
                "Polling not supported by current auth provider",
            )
        })?;

    if poll.is_completed {
        if let Some(access_token) = poll.access_token.as_deref() {
            let refresh = poll.refresh_token.as_deref().unwrap_or("");
            let auth = state
                .core
                .auth()
                .complete_login(access_token, refresh)
                .await
                .map_err(map_core_err)?;
            return Ok(Json(AuthResponse {
                success: auth.success,
                username: auth.username,
                access_token: auth.access_token,
                uuid: auth.uuid,
                user_type: auth
                    .user_type
                    .clone()
                    .or_else(|| Some("microsoft".to_string())),
                error_message: auth.error_message,
                refresh_token: auth.refresh_token,
                device_code: None,
                user_code: None,
                verification_uri: None,
                interval: None,
                expires_in: None,
                is_pending: None,
            }));
        }
    }
    Ok(Json(AuthResponse {
        success: false,
        username: None,
        access_token: None,
        uuid: None,
        user_type: Some("microsoft".to_string()),
        error_message: poll.error,
        refresh_token: None,
        device_code: None,
        user_code: None,
        verification_uri: None,
        interval: None,
        expires_in: None,
        is_pending: Some(poll.is_pending),
    }))
}

/// POST /api/auth/microsoft/info
async fn microsoft_info(
    State(state): State<SharedState>,
    Json(req): Json<MicrosoftInfoRequest>,
) -> ApiResult<Json<StoredAccount>> {
    let resp = state
        .http_client
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(&req.access_token)
        .send()
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(ApiError::bad_request(
            "NO_MINECRAFT_PROFILE",
            "This Microsoft account has no linked Minecraft profile",
        ));
    }
    let body = resp
        .text()
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?;
    let doc: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| ApiError::internal(e.to_string()))?;
    let uuid = doc.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if uuid.is_empty() {
        return Err(ApiError::bad_request(
            "NO_MINECRAFT_PROFILE",
            "This Microsoft account has no linked Minecraft profile",
        ));
    }
    let mut stored = StoredAccount {
        name: doc
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        uuid: uuid.to_string(),
        token: req.access_token.clone(),
        access_token: req.access_token,
        refresh_token: req.refresh_token.clone().unwrap_or_default(),
        login_method: "Microsoft".to_string(),
        last_used: 0,
        is_default: false,
        server_url: None,
        oauth_provider: None,
        oauth_refresh_token: None,
    };
    state.account.save_account(&mut stored).await?;
    Ok(Json(stored.redacted()))
}

/// POST /api/auth/microsoft/refresh
async fn microsoft_refresh(
    State(state): State<SharedState>,
    Json(req): Json<MicrosoftRefreshRequest>,
) -> ApiResult<Json<MicrosoftRefreshResponse>> {
    let mut account = state
        .account
        .get_account(&req.account_uuid)
        .await?
        .ok_or_else(|| ApiError::not_found("ACCOUNT_NOT_FOUND", "Account not found"))?;
    if account.login_method != "Microsoft" {
        return Err(ApiError::bad_request(
            "INVALID_ACCOUNT_TYPE",
            "Not a Microsoft account",
        ));
    }
    if account.refresh_token.is_empty() {
        return Err(ApiError::bad_request(
            "MISSING_REFRESH_TOKEN",
            "Missing refresh token",
        ));
    }

    let result = state
        .core
        .auth()
        .refresh_login(&account.refresh_token.clone())
        .await
        .map_err(map_core_err)?;
    if !result.success {
        return Ok(Json(MicrosoftRefreshResponse {
            success: false,
            expired: Some(true),
            error_code: Some("TOKEN_EXPIRED".to_string()),
        }));
    }
    if let Some(t) = result.access_token {
        account.access_token = t;
    }
    if let Some(t) = result.refresh_token {
        account.refresh_token = t;
    }
    if let Some(name) = result.username {
        account.name = name;
    }
    // 不覆盖 uuid：refresh 返回的 uuid 是微软 XUID，与启动器用作账户稳定标识的
    // Minecraft profile UUID 不一致；覆盖会污染账户标识，使重新登录/刷新修不好该账户。
    state.account.save_account(&mut account).await?;
    Ok(Json(MicrosoftRefreshResponse {
        success: true,
        expired: None,
        error_code: None,
    }))
}

/// POST /api/auth/yggdrasil
async fn yggdrasil(
    State(state): State<SharedState>,
    Json(req): Json<AuthRequest>,
) -> ApiResult<Json<YggdrasilProfilesResponse>> {
    let base_url = req
        .server_url
        .clone()
        .unwrap_or_else(|| YGGDRASIL_DEFAULT.to_string());
    let base_url = base_url.trim_end_matches('/');

    let payload = serde_json::json!({
        "agent": { "name": "Minecraft", "version": 1 },
        "username": req.username,
        "password": req.password,
        "clientToken": uuid_v4_nodash(),
        "requestUser": true
    });
    let url = format!("{base_url}/authserver/authenticate");
    let resp = state
        .http_client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?;
    let doc: serde_json::Value = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);

    if !status.is_success() {
        let err_msg = doc
            .get("errorMessage")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Authentication failed: {}", status.as_u16()));
        return Ok(Json(YggdrasilProfilesResponse {
            success: false,
            access_token: None,
            client_token: None,
            profiles: None,
            error_message: Some(err_msg),
        }));
    }

    let Some(access_token) = doc
        .get("accessToken")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    else {
        return Ok(Json(YggdrasilProfilesResponse {
            success: false,
            access_token: None,
            client_token: None,
            profiles: None,
            error_message: Some("Authentication failed: no access token".to_string()),
        }));
    };
    let access_token = access_token.to_string();
    let client_token = doc
        .get("clientToken")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let mut profiles = Vec::new();
    if let Some(arr) = doc.get("availableProfiles").and_then(|v| v.as_array()) {
        for p in arr {
            let id = p
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let name = p
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            profiles.push(YggdrasilProfileInfo { id, name });
        }
    }

    Ok(Json(YggdrasilProfilesResponse {
        success: true,
        access_token: Some(access_token),
        client_token: Some(client_token),
        profiles: if profiles.is_empty() {
            None
        } else {
            Some(profiles)
        },
        error_message: None,
    }))
}

/// POST /api/auth/yggdrasil/select
async fn yggdrasil_select(
    State(state): State<SharedState>,
    Json(req): Json<YggdrasilSelectRequest>,
) -> ApiResult<Json<Vec<StoredAccount>>> {
    let mut saved = Vec::with_capacity(req.selected_profiles.len());
    for p in &req.selected_profiles {
        let mut stored = StoredAccount {
            name: p.name.clone(),
            uuid: p.id.clone(),
            token: req.access_token.clone(),
            access_token: req.access_token.clone(),
            refresh_token: req.client_token.clone().unwrap_or_default(),
            login_method: "Yggdrasil".to_string(),
            last_used: 0,
            is_default: false,
            server_url: req.server_url.clone(),
            // 密码登录路径：无 OAuth 提供方（与 issue #145 的 OAuth 账户区分）。
            oauth_provider: None,
            oauth_refresh_token: None,
        };
        state.account.save_account(&mut stored).await?;
        saved.push(stored.redacted());
    }
    Ok(Json(saved))
}

/// POST /api/auth/tongyi
async fn tongyi(
    State(state): State<SharedState>,
    Json(req): Json<TongyiLoginRequest>,
) -> ApiResult<Json<StoredAccount>> {
    let server_url = format!("https://auth.mc-user.com:233/{}/", req.server_id);

    let payload = serde_json::json!({
        "agent": { "name": "Minecraft", "version": 1 },
        "username": req.email,
        "password": req.password,
        "clientToken": uuid_v4_nodash(),
        "requestUser": true
    });
    let url = format!("{server_url}authserver/authenticate");
    let resp = state
        .http_client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?;
    let doc: serde_json::Value = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);

    // Unlike the yggdrasil endpoint, tongyi fails the whole request when auth fails.
    if !status.is_success() {
        let err_msg = doc
            .get("errorMessage")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| {
                status
                    .canonical_reason()
                    .map(|r| format!("Authentication failed: {r}"))
            })
            .unwrap_or_else(|| format!("Authentication failed: {}", status.as_u16()));
        return Err(ApiError::bad_request("AUTH_FAILED", err_msg));
    }

    let Some(access_token) = doc
        .get("accessToken")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    else {
        return Err(ApiError::bad_request(
            "AUTH_FAILED",
            "Authentication failed: no access token",
        ));
    };
    let access_token = access_token.to_string();
    let client_token = doc
        .get("clientToken")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let first_profile = doc
        .get("availableProfiles")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|p| {
            let id = p.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if id.is_empty() || name.is_empty() {
                None
            } else {
                Some((id, name))
            }
        });
    let Some((uuid, name)) = first_profile else {
        return Err(ApiError::bad_request(
            "AUTH_FAILED",
            "Authentication failed: no profile",
        ));
    };

    let mut stored = StoredAccount {
        name: name.to_string(),
        uuid: uuid.to_string(),
        token: access_token.clone(),
        access_token,
        refresh_token: client_token,
        login_method: "统一通行证".to_string(),
        last_used: 0,
        is_default: false,
        server_url: Some(server_url),
        oauth_provider: None,
        oauth_refresh_token: None,
    };
    state.account.save_account(&mut stored).await?;
    Ok(Json(stored.redacted()))
}

/// POST /api/auth/validate
///
/// 令牌不属于 Yggdrasil 系账户时仍交给 core 的 Microsoft 提供方。
async fn validate(
    State(state): State<SharedState>,
    Json(req): Json<AuthRequest>,
) -> ApiResult<Json<ValidateResponse>> {
    let token = require_token(&req)?;
    let valid = validate_token(&state.account, state.core.auth(), token).await?;
    Ok(Json(ValidateResponse { valid }))
}

/// POST /api/auth/invalidate
async fn invalidate(
    State(state): State<SharedState>,
    Json(req): Json<AuthRequest>,
) -> ApiResult<Json<MessageResponse>> {
    let token = require_token(&req)?;
    invalidate_token(&state.account, state.core.auth(), token).await?;
    Ok(Json(MessageResponse {
        message: "Token invalidated".to_string(),
    }))
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// 取访问令牌：纯空白也算缺失——发出去只会换回一个无意义的 4xx。
/// 令牌本身不 trim，请求里给什么就发什么。
fn require_token(req: &AuthRequest) -> ApiResult<&str> {
    let token = req.access_token.as_deref().unwrap_or("");
    if token.trim().is_empty() {
        return Err(ApiError::bad_request(
            "MISSING_PARAMETER",
            "accessToken is required",
        ));
    }
    Ok(token)
}

/// 由第三方 Yggdrasil 认证服务器签发的账户（统一通行证同一协议）。
fn is_yggdrasil_login(login_method: &str) -> bool {
    login_method.eq_ignore_ascii_case("Yggdrasil") || login_method == "统一通行证"
}

/// 令牌的归属与去向。
enum TokenRoute {
    /// 没有 Yggdrasil 系账户持有该令牌：可能是 Microsoft 令牌，也可能持有的是
    /// 轮换后的新令牌（库里只有旧值）。后者会落到 Microsoft 校验并判为失效——
    /// 这是有意的安全取舍：宁可误判，也不用调用方给的 `serverUrl` 发已存令牌。
    Unknown,
    /// 账户没记认证服务器地址，无法安全发送。
    MissingServer,
    /// 同一令牌挂在多个不同服务器的账户上，归属不明。
    Conflict,
    Yggdrasil {
        base: String,
        client_token: String,
    },
}

/// 解析令牌去向。
///
/// 只用账户里登记的 `server_url`：请求体里的 `serverUrl` 由调用方提供，
/// 拿它发送已存令牌等于把凭据交给调用方指定的主机。
async fn resolve_token_route(accounts: &AccountService, token: &str) -> ApiResult<TokenRoute> {
    let ygg: Vec<StoredAccount> = accounts
        .find_by_access_token(token)
        .await?
        .into_iter()
        .filter(|a| is_yggdrasil_login(&a.login_method))
        .collect();
    if ygg.is_empty() {
        return Ok(TokenRoute::Unknown);
    }

    let mut bases: Vec<String> = Vec::new();
    for account in &ygg {
        let Some(base) = account
            .server_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok(TokenRoute::MissingServer);
        };
        let base = base.trim_end_matches('/').to_string();
        if !bases.contains(&base) {
            bases.push(base);
        }
    }
    if bases.len() > 1 {
        return Ok(TokenRoute::Conflict);
    }

    // clientToken 由登录响应写进 refresh_token，校验/作废要与签发时一致。
    let client_token = ygg
        .iter()
        .find(|a| !a.refresh_token.is_empty())
        .map(|a| a.refresh_token.clone())
        .unwrap_or_default();

    Ok(TokenRoute::Yggdrasil {
        base: bases.remove(0),
        client_token,
    })
}

/// 认证服务器专用客户端：不跟随重定向，令牌不能被 302 带去别的主机。
fn auth_server_client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("构建认证服务器 HTTP 客户端失败")
}

/// `POST {base}/authserver/{action}`；Yggdrasil 协议对令牌只有 validate /
/// invalidate 两个动作，请求体同构。
async fn post_authserver(
    base: &str,
    action: &str,
    token: &str,
    client_token: &str,
) -> ApiResult<reqwest::Response> {
    auth_server_client()
        .post(format!("{base}/authserver/{action}"))
        .json(&serde_json::json!({ "accessToken": token, "clientToken": client_token }))
        .send()
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))
}

/// 校验令牌；只有未命中任何 Yggdrasil 账户时才交给 core 的 Microsoft 提供方。
async fn validate_token(
    accounts: &AccountService,
    microsoft: &dyn AuthProvider,
    token: &str,
) -> ApiResult<bool> {
    let (base, client_token) = match resolve_token_route(accounts, token).await? {
        TokenRoute::Unknown => return microsoft.validate(token).await.map_err(map_core_err),
        TokenRoute::Yggdrasil { base, client_token } => (base, client_token),
        TokenRoute::MissingServer => {
            tracing::warn!("Yggdrasil 账户未记录认证服务器地址，拒绝校验其令牌");
            return Ok(false);
        }
        TokenRoute::Conflict => {
            tracing::warn!("同一令牌属于多个不同认证服务器的账户，拒绝校验");
            return Ok(false);
        }
    };
    // 规范只认 204：200 也可能是认证服务器的错误页或中间代理的响应。
    let resp = post_authserver(&base, "validate", token, &client_token).await?;
    Ok(resp.status() == reqwest::StatusCode::NO_CONTENT)
}

/// 作废令牌；只有 204 算成功，其余一律报错——静默成功会让调用方以为令牌
/// 已经作废。
async fn invalidate_token(
    accounts: &AccountService,
    microsoft: &dyn AuthProvider,
    token: &str,
) -> ApiResult<()> {
    let (base, client_token) = match resolve_token_route(accounts, token).await? {
        TokenRoute::Unknown => return microsoft.invalidate(token).await.map_err(map_core_err),
        TokenRoute::Yggdrasil { base, client_token } => (base, client_token),
        TokenRoute::MissingServer => {
            return Err(ApiError::bad_request(
                "YGGDRASIL_SERVER_UNKNOWN",
                "Account has no authentication server address; token was not invalidated",
            ))
        }
        TokenRoute::Conflict => {
            return Err(ApiError::conflict(
                "YGGDRASIL_TOKEN_AMBIGUOUS",
                "Token belongs to accounts on different authentication servers",
            ))
        }
    };
    let resp = post_authserver(&base, "invalidate", token, &client_token).await?;
    if resp.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(());
    }
    Err(ApiError::upstream(format!(
        "Yggdrasil invalidate returned {}",
        resp.status().as_u16()
    )))
}

/// Map a qomicex_core Error into an ApiError (C#: unhandled -> 500).
fn map_core_err(e: qomicex_core::error::Error) -> ApiError {
    ApiError::internal(e.to_string())
}

/// Guid.NewGuid().ToString("N") equivalent (lowercase hex, no dashes).
fn uuid_v4_nodash() -> String {
    uuid::Uuid::new_v4().to_string().replace('-', "")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use axum::http::StatusCode;
    use axum::routing::post as axum_post;
    use axum::Router;
    use qomicex_core::error::Error;
    use qomicex_core::models::auth::{AuthRequest as CoreAuthRequest, AuthResult};

    use super::*;
    use crate::services::account::AccountService;

    #[test]
    fn offline_uuid_matches_known_vectors() {
        assert_eq!(offline_uuid("JunSi"), "1bf9be648d293add8df5869d7277b77a");
        assert_eq!(offline_uuid("Steve"), "5627dd98e6be3c21b8a8e92344183641");
        assert_eq!(offline_uuid("Notch"), "b50ad385829d3141a2167e7d7539ba7f");
    }

    #[test]
    fn offline_uuid_keeps_historical_empty_name_value() {
        // 历史行为：MD5("OfflinePlayer:") 改写版本/变体位。core 对空名返回空串，
        // 直接透传会改变空名离线账户的 UUID，故保留此值。
        assert_eq!(offline_uuid(""), "fc5bc365aedf30a88b8904e462e29bde");
    }

    fn account(
        login_method: &str,
        server_url: Option<&str>,
        access_token: &str,
        client_token: &str,
    ) -> StoredAccount {
        StoredAccount {
            name: "player".to_string(),
            uuid: format!("uuid-{}-{access_token}", server_url.unwrap_or("none")),
            token: access_token.to_string(),
            access_token: access_token.to_string(),
            refresh_token: client_token.to_string(),
            login_method: login_method.to_string(),
            last_used: 0,
            is_default: false,
            server_url: server_url.map(str::to_string),
            oauth_provider: None,
            oauth_refresh_token: None,
        }
    }

    fn temp_store() -> (std::path::PathBuf, AccountService) {
        let dir = std::env::temp_dir().join(format!("qomicex-ygg-auth-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("accounts.dat");
        (dir, AccountService::for_test(file))
    }

    async fn save(accounts: &AccountService, mut stored: StoredAccount) {
        accounts.save_account(&mut stored).await.unwrap();
    }

    fn yggdrasil_route(route: TokenRoute) -> Option<(String, String)> {
        match route {
            TokenRoute::Yggdrasil { base, client_token } => Some((base, client_token)),
            _ => None,
        }
    }

    #[tokio::test]
    async fn token_route_uses_only_the_stored_server() {
        let (dir, accounts) = temp_store();
        save(
            &accounts,
            account(
                "Yggdrasil",
                Some("https://a.example/api/yggdrasil/"),
                "t-ygg",
                "ct-ygg",
            ),
        )
        .await;
        save(
            &accounts,
            account(
                "统一通行证",
                Some("https://b.example"),
                "t-tongyi",
                "ct-tongyi",
            ),
        )
        .await;
        save(&accounts, account("Yggdrasil", None, "t-noserver", "")).await;
        save(&accounts, account("Microsoft", None, "t-ms", "")).await;
        save(&accounts, account("Offline", None, "t-offline", "")).await;
        save(
            &accounts,
            account("Yggdrasil", Some("https://c.example"), "t-both", ""),
        )
        .await;
        save(
            &accounts,
            account("Yggdrasil", Some("https://d.example"), "t-both", ""),
        )
        .await;

        assert_eq!(
            yggdrasil_route(resolve_token_route(&accounts, "t-ygg").await.unwrap()),
            Some((
                "https://a.example/api/yggdrasil".to_string(),
                "ct-ygg".to_string()
            ))
        );
        assert_eq!(
            yggdrasil_route(resolve_token_route(&accounts, "t-tongyi").await.unwrap()),
            Some(("https://b.example".to_string(), "ct-tongyi".to_string()))
        );
        assert!(matches!(
            resolve_token_route(&accounts, "t-noserver").await.unwrap(),
            TokenRoute::MissingServer
        ));
        assert!(matches!(
            resolve_token_route(&accounts, "t-ms").await.unwrap(),
            TokenRoute::Unknown
        ));
        assert!(matches!(
            resolve_token_route(&accounts, "t-offline").await.unwrap(),
            TokenRoute::Unknown
        ));
        assert!(matches!(
            resolve_token_route(&accounts, "no-such-token")
                .await
                .unwrap(),
            TokenRoute::Unknown
        ));
        assert!(matches!(
            resolve_token_route(&accounts, "t-both").await.unwrap(),
            TokenRoute::Conflict
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn blank_tokens_are_rejected_without_trimming_real_ones() {
        let req = |token: Option<&str>| AuthRequest {
            username: None,
            password: None,
            access_token: token.map(str::to_string),
            server_url: None,
        };

        let err = require_token(&req(Some("  "))).unwrap_err();
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert_eq!(err.code, "MISSING_PARAMETER");
        assert!(require_token(&req(None)).is_err());
        assert_eq!(require_token(&req(Some(" tok "))).unwrap(), " tok ");
    }

    /// core 提供方替身：记录调用次数。Yggdrasil 令牌走到这里就是分流错了。
    struct RecordingMicrosoft {
        validate_calls: AtomicUsize,
        invalidate_calls: AtomicUsize,
    }

    impl RecordingMicrosoft {
        fn new() -> Self {
            Self {
                validate_calls: AtomicUsize::new(0),
                invalidate_calls: AtomicUsize::new(0),
            }
        }
    }

    #[async_trait::async_trait]
    impl AuthProvider for RecordingMicrosoft {
        async fn authenticate(&self, _request: CoreAuthRequest) -> Result<AuthResult, Error> {
            panic!("validate/invalidate 不应调用 Microsoft 认证")
        }

        async fn validate(&self, _access_token: &str) -> Result<bool, Error> {
            self.validate_calls.fetch_add(1, Ordering::SeqCst);
            Ok(false)
        }

        async fn invalidate(&self, _access_token: &str) -> Result<(), Error> {
            self.invalidate_calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    #[derive(Clone)]
    struct MockAuthServer {
        good_token: Arc<str>,
        invalidate_status: StatusCode,
        invalidations: Arc<AtomicUsize>,
        last_invalidated: Arc<std::sync::Mutex<Option<serde_json::Value>>>,
    }

    async fn mock_validate(
        axum::extract::State(state): axum::extract::State<MockAuthServer>,
        axum::Json(body): axum::Json<serde_json::Value>,
    ) -> StatusCode {
        if body.get("accessToken").and_then(|v| v.as_str()) == Some(&*state.good_token) {
            StatusCode::NO_CONTENT
        } else {
            StatusCode::FORBIDDEN
        }
    }

    async fn mock_invalidate(
        axum::extract::State(state): axum::extract::State<MockAuthServer>,
        axum::Json(body): axum::Json<serde_json::Value>,
    ) -> StatusCode {
        state.invalidations.fetch_add(1, Ordering::SeqCst);
        *state.last_invalidated.lock().unwrap() = Some(body);
        state.invalidate_status
    }

    type LastBody = Arc<std::sync::Mutex<Option<serde_json::Value>>>;

    async fn spawn_mock_auth_server(
        good_token: &str,
        invalidate_status: StatusCode,
    ) -> (String, Arc<AtomicUsize>, LastBody) {
        let invalidations = Arc::new(AtomicUsize::new(0));
        let last_invalidated: LastBody = Arc::new(std::sync::Mutex::new(None));
        let app = Router::new()
            .route("/authserver/validate", axum_post(mock_validate))
            .route("/authserver/invalidate", axum_post(mock_invalidate))
            .with_state(MockAuthServer {
                good_token: Arc::from(good_token),
                invalidate_status,
                invalidations: invalidations.clone(),
                last_invalidated: last_invalidated.clone(),
            });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), invalidations, last_invalidated)
    }

    #[tokio::test]
    async fn yggdrasil_tokens_hit_their_own_server() {
        let (dir, accounts) = temp_store();
        let (base, invalidations, last_invalidated) =
            spawn_mock_auth_server("good-token", StatusCode::NO_CONTENT).await;
        save(
            &accounts,
            account("Yggdrasil", Some(&base), "good-token", "client-1"),
        )
        .await;
        save(
            &accounts,
            account("统一通行证", Some(&base), "bad-token", "client-2"),
        )
        .await;

        let microsoft = RecordingMicrosoft::new();

        assert!(validate_token(&accounts, &microsoft, "good-token")
            .await
            .unwrap());
        assert!(!validate_token(&accounts, &microsoft, "bad-token")
            .await
            .unwrap());
        assert_eq!(microsoft.validate_calls.load(Ordering::SeqCst), 0);

        invalidate_token(&accounts, &microsoft, "good-token")
            .await
            .unwrap();
        assert_eq!(invalidations.load(Ordering::SeqCst), 1);
        assert_eq!(microsoft.invalidate_calls.load(Ordering::SeqCst), 0);
        let body = last_invalidated.lock().unwrap().clone().unwrap();
        assert_eq!(body["accessToken"], "good-token");
        assert_eq!(body["clientToken"], "client-1");

        assert!(!validate_token(&accounts, &microsoft, "unknown-token")
            .await
            .unwrap());
        assert_eq!(microsoft.validate_calls.load(Ordering::SeqCst), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn invalidate_requires_204() {
        let (dir, accounts) = temp_store();
        let (base, invalidations, _) = spawn_mock_auth_server("good-token", StatusCode::OK).await;
        save(
            &accounts,
            account("Yggdrasil", Some(&base), "good-token", ""),
        )
        .await;

        let microsoft = RecordingMicrosoft::new();
        let err = invalidate_token(&accounts, &microsoft, "good-token")
            .await
            .unwrap_err();
        assert_eq!(err.status, StatusCode::BAD_GATEWAY);
        assert_eq!(invalidations.load(Ordering::SeqCst), 1);
        assert_eq!(microsoft.invalidate_calls.load(Ordering::SeqCst), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn yggdrasil_account_without_server_is_not_sent_to_microsoft() {
        let (dir, accounts) = temp_store();
        save(&accounts, account("Yggdrasil", None, "no-server", "")).await;
        save(&accounts, account("Microsoft", None, "ms-token", "")).await;

        let microsoft = RecordingMicrosoft::new();
        assert!(!validate_token(&accounts, &microsoft, "no-server")
            .await
            .unwrap());
        assert_eq!(
            invalidate_token(&accounts, &microsoft, "no-server")
                .await
                .unwrap_err()
                .code,
            "YGGDRASIL_SERVER_UNKNOWN"
        );
        assert_eq!(microsoft.validate_calls.load(Ordering::SeqCst), 0);
        assert_eq!(microsoft.invalidate_calls.load(Ordering::SeqCst), 0);

        assert!(!validate_token(&accounts, &microsoft, "ms-token")
            .await
            .unwrap());
        invalidate_token(&accounts, &microsoft, "ms-token")
            .await
            .unwrap();
        assert_eq!(microsoft.validate_calls.load(Ordering::SeqCst), 1);
        assert_eq!(microsoft.invalidate_calls.load(Ordering::SeqCst), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn ambiguous_token_is_rejected() {
        let (dir, accounts) = temp_store();
        save(
            &accounts,
            account("Yggdrasil", Some("https://c.example"), "t-both", ""),
        )
        .await;
        save(
            &accounts,
            account("Yggdrasil", Some("https://d.example"), "t-both", ""),
        )
        .await;

        let microsoft = RecordingMicrosoft::new();
        assert!(!validate_token(&accounts, &microsoft, "t-both")
            .await
            .unwrap());
        assert_eq!(
            invalidate_token(&accounts, &microsoft, "t-both")
                .await
                .unwrap_err()
                .code,
            "YGGDRASIL_TOKEN_AMBIGUOUS"
        );
        assert_eq!(microsoft.validate_calls.load(Ordering::SeqCst), 0);
        assert_eq!(microsoft.invalidate_calls.load(Ordering::SeqCst), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
