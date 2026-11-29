// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Account endpoints.
//! All routes are served through `state.account` (persistent CRUD). Route
//! prefix is `/api/account` (routes below start with `/account/...`).
//!
//! Differences from source:
//! - Source `GetAccounts` returns the full list; per-account `GET /{uuid}` and
//!   `GET /default` return 404 via `Results.NotFound()`. Here we map that to
//!   `ApiError::not_found("NOT_FOUND", ...)`.
//! - `GET /offline-uuid` 复用 auth 端点的离线 UUID 生成（MD5 + v3），与游戏启动
//!   时 core 使用的 UUID 保持一致。
//! - `GET /yggdrasil-meta`: source returns 400 (BadRequest) on empty
//!   `serverUrl`; on request/parse failure it swallows the error and returns an
//!   empty `serverName`. We preserve both behaviours (empty -> 400, upstream
//!   error -> empty name).

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::services::account::{AccountInfo, StoredAccount};
use crate::state::SharedState;

// =====================================================================
// DTO
// =====================================================================

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LostResponse {
    lost: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OfflineUuidResponse {
    uuid: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct YggdrasilMetaResponse {
    server_name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct YggdrasilResolveResponse {
    api_root: String,
    changed: bool,
    insecure: bool,
}

#[derive(Deserialize)]
struct ResolveUrlRequest {
    url: String,
}

#[derive(Deserialize)]
struct NameQuery {
    name: String,
}

#[derive(Deserialize)]
struct ServerUrlQuery {
    server_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupRequest {
    /// 备份文件绝对路径（由前端文件对话框选定）。
    path: String,
    password: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupResponse {
    accounts: usize,
}

// =====================================================================
// Router
// =====================================================================

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/account", get(list_accounts).post(save_account))
        .route("/account/{uuid}", get(get_account).delete(delete_account))
        .route("/account/default", get(get_default).delete(clear_default))
        .route("/account/{uuid}/default", put(set_default))
        .route("/account/lost", get(check_lost))
        .route("/account/offline-uuid", get(offline_uuid))
        .route("/account/yggdrasil-meta", get(yggdrasil_meta))
        .route("/account/yggdrasil-resolve", post(yggdrasil_resolve))
        .route("/account/backup/export", post(backup_export))
        .route("/account/backup/import", post(backup_import))
}

// =====================================================================
// Handlers
// =====================================================================

/// 备份/还原共用的入参校验（口令是唯一密钥，太短等于没有）。
fn validate_backup(request: &BackupRequest) -> ApiResult<()> {
    if request.path.trim().is_empty() {
        return Err(ApiError::bad_request(
            "BACKUP_PATH_REQUIRED",
            "缺少备份文件路径",
        ));
    }
    if request.password.chars().count() < 8 {
        return Err(ApiError::bad_request(
            "BACKUP_WEAK_PASSWORD",
            "备份口令至少 8 个字符",
        ));
    }
    Ok(())
}

async fn backup_export(
    State(state): State<SharedState>,
    Json(request): Json<BackupRequest>,
) -> ApiResult<Json<BackupResponse>> {
    validate_backup(&request)?;
    let accounts = state
        .account
        .export_backup(std::path::Path::new(&request.path), &request.password)
        .await?;
    Ok(Json(BackupResponse { accounts }))
}

async fn backup_import(
    State(state): State<SharedState>,
    Json(request): Json<BackupRequest>,
) -> ApiResult<Json<BackupResponse>> {
    validate_backup(&request)?;
    let accounts = state
        .account
        .import_backup(std::path::Path::new(&request.path), &request.password)
        .await?;
    Ok(Json(BackupResponse { accounts }))
}

async fn list_accounts(State(state): State<SharedState>) -> ApiResult<Json<Vec<AccountInfo>>> {
    let accounts = state.account.get_accounts().await?;
    Ok(Json(accounts))
}

async fn get_account(
    State(state): State<SharedState>,
    AxumPath(uuid): AxumPath<String>,
) -> ApiResult<Json<StoredAccount>> {
    let account = state
        .account
        .get_account(&uuid)
        .await?
        .ok_or_else(|| ApiError::not_found("NOT_FOUND", "Account not found"))?;
    Ok(Json(account.redacted()))
}

async fn save_account(
    State(state): State<SharedState>,
    Json(mut body): Json<StoredAccount>,
) -> ApiResult<Json<StoredAccount>> {
    state.account.auto_set_default_on_save(&mut body).await?;
    Ok(Json(body.redacted()))
}

async fn delete_account(
    State(state): State<SharedState>,
    AxumPath(uuid): AxumPath<String>,
) -> ApiResult<StatusCode> {
    let account = state.account.get_account(&uuid).await?;
    if let Some(account) = account {
        if account.is_default {
            state.account.auto_reassign_default_on_delete(&uuid).await?;
        } else {
            state.account.delete_account(&uuid).await?;
        }
    } else {
        state.account.delete_account(&uuid).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn get_default(State(state): State<SharedState>) -> ApiResult<Json<StoredAccount>> {
    let account = state
        .account
        .get_default()
        .await?
        .ok_or_else(|| ApiError::not_found("NOT_FOUND", "No default account"))?;
    Ok(Json(account.redacted()))
}

async fn set_default(
    State(state): State<SharedState>,
    AxumPath(uuid): AxumPath<String>,
) -> ApiResult<Json<StoredAccount>> {
    let account = state
        .account
        .get_account(&uuid)
        .await?
        .ok_or_else(|| ApiError::not_found("NOT_FOUND", "Account not found"))?;
    state.account.set_default(&uuid).await?;
    Ok(Json(account.redacted()))
}

async fn clear_default(State(state): State<SharedState>) -> ApiResult<StatusCode> {
    state.account.clear_default().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn check_lost(State(state): State<SharedState>) -> ApiResult<Json<LostResponse>> {
    let lost = state.account.check_accounts_lost().await;
    Ok(Json(LostResponse { lost }))
}

async fn offline_uuid(Query(q): Query<NameQuery>) -> ApiResult<Json<OfflineUuidResponse>> {
    let name = q.name.trim();
    if name.is_empty() {
        return Err(ApiError::bad_request("BAD_REQUEST", "name is required"));
    }
    Ok(Json(OfflineUuidResponse {
        uuid: offline_uuid_dashed(name),
    }))
}

async fn yggdrasil_meta(
    State(state): State<SharedState>,
    Query(q): Query<ServerUrlQuery>,
) -> ApiResult<Json<YggdrasilMetaResponse>> {
    let server_url = q.server_url.trim();
    if server_url.is_empty() {
        return Err(ApiError::bad_request(
            "BAD_REQUEST",
            "serverUrl is required",
        ));
    }
    let name = fetch_server_name(&state.http_client, server_url).await;
    Ok(Json(YggdrasilMetaResponse { server_name: name }))
}

/// POST /api/account/yggdrasil-resolve
///
/// Resolve a user-supplied verification-server address to the Yggdrasil API
/// root, following the authlib-injector ALI (API Location Indicator) spec:
/// 1. if the URL lacks a scheme, prepend `https://` (never downgrade to http);
/// 2. GET the address (following HTTP redirects);
/// 3. if the response carries an `X-Authlib-Injector-API-Location` header, that
///    points to the API root — relative values are resolved against the final
///    response URL, and a header pointing back to the input keeps the input;
/// 4. otherwise the (normalized) input address itself is the API root.
///
/// Transport failures (unreachable host, TLS, DNS) surface as upstream errors;
/// a completed non-2xx response is still inspected for the ALI header.
async fn yggdrasil_resolve(
    State(state): State<SharedState>,
    Json(req): Json<ResolveUrlRequest>,
) -> ApiResult<Json<YggdrasilResolveResponse>> {
    let resolved = resolve_yggdrasil_url(&state.http_client, &req.url).await?;
    Ok(Json(resolved))
}

// =====================================================================
// Helpers
// =====================================================================

/// ALI resolution (see the `yggdrasil_resolve` docs). Shared by the handler
/// and the unit tests.
async fn resolve_yggdrasil_url(
    client: &reqwest::Client,
    raw: &str,
) -> ApiResult<YggdrasilResolveResponse> {
    let normalized = normalize_server_url(raw)
        .ok_or_else(|| ApiError::bad_request("BAD_REQUEST", "url is required"))?;
    let resp = client
        .get(&normalized)
        .send()
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?;
    let final_url = resp.url().clone();
    let ali = resp
        .headers()
        .get("x-authlib-injector-api-location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let api_root = apply_ali(ali.as_deref(), &final_url, &normalized);
    let insecure = url::Url::parse(&api_root)
        .map(|u| u.scheme() == "http")
        .unwrap_or(false);
    Ok(YggdrasilResolveResponse {
        changed: api_root != normalized,
        api_root,
        insecure,
    })
}

/// Spec §设置验证服务器·在启动器中输入地址: if the URL lacks a scheme,
/// prepend `https://`. An empty input yields `None`.
fn normalize_server_url(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    if input.contains("://") {
        Some(input.to_string())
    } else {
        Some(format!("https://{input}"))
    }
}

/// Spec §处理 API 地址指示（ALI）: apply the `X-Authlib-Injector-API-Location`
/// rule. `base` is the final response URL (redirects already followed);
/// relative headers are resolved against it. A header that resolves to the
/// input itself leaves the input unchanged.
fn apply_ali(header: Option<&str>, base: &url::Url, input: &str) -> String {
    let Some(header) = header else {
        return input.to_string();
    };
    let header = header.trim();
    if header.is_empty() {
        return input.to_string();
    }
    let new_url = match url::Url::parse(header) {
        Ok(abs) => abs,
        Err(_) => match base.join(header) {
            Ok(joined) => joined,
            Err(_) => return input.to_string(),
        },
    };
    let new_url = new_url.to_string();
    if new_url == input {
        input.to_string()
    } else {
        new_url
    }
}

/// Fetch remote yggdrasil metadata and return the `meta.serverName` value.
/// Mirrors source: on any request/parse failure the error is swallowed and an
/// empty string is returned.
async fn fetch_server_name(client: &reqwest::Client, server_url: &str) -> String {
    let text = match client.get(server_url).send().await {
        Ok(resp) => match resp.text().await {
            Ok(t) => t,
            Err(_) => return String::new(),
        },
        Err(_) => return String::new(),
    };
    let value = match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(v) => v,
        Err(_) => return String::new(),
    };
    value
        .get("meta")
        .and_then(|m| m.get("serverName"))
        .and_then(|s| s.as_str())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// 离线 UUID：与 Java `UUID.nameUUIDFromBytes("OfflinePlayer:{name}")` 一致
/// （MD5 + version 3 + RFC 4122 variant，标准字节序），带连字符输出。
///
/// 历史实现照搬了 C# 的 `hash[6] |= 0x40` + `new Guid(hash)`：既把版本位写成 4，
/// 又按 .NET GUID 的小端顺序重排字节，结果和游戏启动时 core 用的 UUID 不一致。
fn offline_uuid_dashed(name: &str) -> String {
    let compact = crate::endpoints::auth::offline_uuid(name);
    format!(
        "{}-{}-{}-{}-{}",
        &compact[0..8],
        &compact[8..12],
        &compact[12..16],
        &compact[16..20],
        &compact[20..32]
    )
}

#[cfg(test)]
mod backup_validation_tests {
    use super::*;

    fn request(path: &str, password: &str) -> BackupRequest {
        BackupRequest {
            path: path.to_string(),
            password: password.to_string(),
        }
    }

    #[test]
    fn rejects_empty_path_and_short_password() {
        assert!(validate_backup(&request("", "long-enough")).is_err());
        assert!(validate_backup(&request(r"C:\a.qenc", "short")).is_err());
        assert!(validate_backup(&request(r"C:\a.qenc", "12345678")).is_ok());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_uuid_matches_java_name_uuid() {
        // HMCL: UUID.nameUUIDFromBytes(("OfflinePlayer:" + username).getBytes(UTF_8))
        assert_eq!(
            offline_uuid_dashed("JunSi"),
            "1bf9be64-8d29-3add-8df5-869d7277b77a"
        );
        assert_eq!(
            offline_uuid_dashed("Steve"),
            "5627dd98-e6be-3c21-b8a8-e92344183641"
        );
        assert_eq!(
            offline_uuid_dashed("Notch"),
            "b50ad385-829d-3141-a216-7e7d7539ba7f"
        );
    }

    #[test]
    fn normalize_prepends_https_when_scheme_missing() {
        assert_eq!(
            normalize_server_url("littleskin.cn").as_deref(),
            Some("https://littleskin.cn")
        );
        assert_eq!(
            normalize_server_url("example.com/api/yggdrasil/").as_deref(),
            Some("https://example.com/api/yggdrasil/")
        );
        assert_eq!(
            normalize_server_url("https://littleskin.cn/api/yggdrasil").as_deref(),
            Some("https://littleskin.cn/api/yggdrasil")
        );
        // Explicit http is preserved (frontend warns about it).
        assert_eq!(
            normalize_server_url("http://example.com").as_deref(),
            Some("http://example.com")
        );
        assert_eq!(normalize_server_url(""), None);
        assert_eq!(normalize_server_url("   "), None);
    }

    #[test]
    fn ali_absolute_header_replaces_input() {
        let base = url::Url::parse("https://littleskin.cn/").unwrap();
        assert_eq!(
            apply_ali(
                Some("https://littleskin.cn/api/yggdrasil"),
                &base,
                "https://littleskin.cn"
            ),
            "https://littleskin.cn/api/yggdrasil"
        );
    }

    #[test]
    fn ali_relative_header_resolves_against_response_url() {
        let base = url::Url::parse("https://example.com/start").unwrap();
        assert_eq!(
            apply_ali(Some("/api/yggdrasil"), &base, "https://example.com/start"),
            "https://example.com/api/yggdrasil"
        );
        assert_eq!(
            apply_ali(Some("api/yggdrasil/"), &base, "https://example.com/start"),
            "https://example.com/api/yggdrasil/"
        );
    }

    #[test]
    fn ali_header_pointing_to_self_keeps_input() {
        let base = url::Url::parse("https://example.com/api/yggdrasil").unwrap();
        assert_eq!(
            apply_ali(
                Some("https://example.com/api/yggdrasil"),
                &base,
                "https://example.com/api/yggdrasil"
            ),
            "https://example.com/api/yggdrasil"
        );
    }

    #[test]
    fn missing_or_invalid_ali_header_keeps_input() {
        let base = url::Url::parse("https://example.com/").unwrap();
        assert_eq!(
            apply_ali(None, &base, "https://example.com/api/yggdrasil"),
            "https://example.com/api/yggdrasil"
        );
        assert_eq!(
            apply_ali(Some(""), &base, "https://example.com/api/yggdrasil"),
            "https://example.com/api/yggdrasil"
        );
        // Unparseable header (empty host) falls back to the input.
        assert_eq!(
            apply_ali(Some("//"), &base, "https://example.com/api/yggdrasil"),
            "https://example.com/api/yggdrasil"
        );
    }

    fn serve_once(
        listener: tokio::net::TcpListener,
        response: String,
    ) -> tokio::task::JoinHandle<()> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf).await;
            let _ = sock.write_all(response.as_bytes()).await;
        })
    }

    fn http_ok(extra_headers: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
    }

    #[tokio::test]
    async fn resolve_uses_ali_header_from_server() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = serve_once(
            listener,
            http_ok("X-Authlib-Injector-API-Location: /api/yggdrasil\r\n", "{}"),
        );
        let client = reqwest::Client::new();
        let out = resolve_yggdrasil_url(&client, &format!("http://127.0.0.1:{port}/"))
            .await
            .unwrap();
        handle.await.unwrap();
        assert_eq!(
            out.api_root,
            format!("http://127.0.0.1:{port}/api/yggdrasil")
        );
        assert!(out.changed);
        // Plain http api root -> flagged insecure for the frontend warning.
        assert!(out.insecure);
    }

    #[tokio::test]
    async fn resolve_without_ali_header_keeps_url() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = serve_once(listener, http_ok("", "{}"));
        let client = reqwest::Client::new();
        let input = format!("http://127.0.0.1:{port}/api/yggdrasil");
        let out = resolve_yggdrasil_url(&client, &input).await.unwrap();
        handle.await.unwrap();
        assert_eq!(out.api_root, input);
        assert!(!out.changed);
        assert!(out.insecure);
    }

    #[tokio::test]
    async fn resolve_follows_redirects_then_ali() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        let base_in = base.clone();
        let handle = tokio::spawn(async move {
            // First request: 301 redirect.
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf).await;
            let redirect = format!(
                "HTTP/1.1 301 Moved Permanently\r\nLocation: {base_in}/yggdrasil\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = sock.write_all(redirect.as_bytes()).await;
            // Second request: final response carrying the ALI header.
            let (mut sock2, _) = listener.accept().await.unwrap();
            let mut buf2 = [0u8; 4096];
            let _ = sock2.read(&mut buf2).await;
            let body = "{}";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nX-Authlib-Injector-API-Location: {base_in}/api/yggdrasil\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = sock2.write_all(resp.as_bytes()).await;
        });
        let client = reqwest::Client::new();
        let out = resolve_yggdrasil_url(&client, &format!("{base}/start"))
            .await
            .unwrap();
        handle.await.unwrap();
        assert_eq!(out.api_root, format!("{base}/api/yggdrasil"));
        assert!(out.changed);
    }
}
