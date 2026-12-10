// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Skin endpoints.
//!
//! Mounted at `/api/skin`. Provides player profile fetch (Mojang / Yggdrasil /
//! Offline), skin texture bytes (local override -> remote fetch -> default),
//! plus local skin upload / reset.
//!
//! SkinService is a file-private struct; uploaded skin PNG files are cached
//! under `{BaseDir}/QML/skins` keyed by uuid-without-dashes. The C# backend
//! embeds `Alex.png` as the default skin; here the same 64x64 Mojang Alex
//! (slim) PNG is embedded (see DEFAULT_SKIN_LITERAL).
//!
//! Login methods (query `type`): "Microsoft", "Offline", "Yggdrasil",
//! and "TongYiPassport" (matches the Chinese value used by the C# backend,
//! which is kept as a string literal below, not in a comment). Skin caching
//! across processes is not kept in memory; only the result DTO is returned.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, Request, State};
use axum::http::{header, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{ApiError, ApiResult};
use crate::services::account::StoredAccount;
use crate::state::SharedState;

/// Microsoft profile response cache TTL (C#: 30s), keyed by access token.
const MC_PROFILE_TTL: Duration = Duration::from_secs(30);

static MC_PROFILE_CACHE: OnceLock<Mutex<HashMap<String, (Instant, Value)>>> = OnceLock::new();
fn mc_profile_cache() -> &'static Mutex<HashMap<String, (Instant, Value)>> {
    MC_PROFILE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Default skin bytes: the real Mojang Alex.png (64x64, slim), embedded from
/// `Resources/Alex.png` (same blob the previous C# backend shipped).
const DEFAULT_SKIN_LITERAL: &[u8] = include_bytes!("../../Resources/Alex.png");

/// 皮肤服务（源：Services/SkinService.cs）。pub(crate)：connector.rs 联机头像复用。
pub(crate) struct SkinService {
    http: Client,
}

impl SkinService {
    pub(crate) fn new(http: Client) -> Self {
        Self { http }
    }

    /// Cached default (placeholder) skin bytes (source: GetDefaultSkinBytes).
    fn default_skin_bytes() -> &'static [u8] {
        static DEFAULT_SKIN: OnceLock<Vec<u8>> = OnceLock::new();
        DEFAULT_SKIN
            .get_or_init(|| DEFAULT_SKIN_LITERAL.to_vec())
            .as_slice()
    }

    /// Local skin bytes for a uuid, if one was uploaded (source: GetLocalSkin).
    pub(crate) fn get_local_skin(&self, uuid: &str) -> Option<Vec<u8>> {
        let path = skin_path(uuid)?;
        if path.is_file() {
            std::fs::read(&path).ok()
        } else {
            None
        }
    }

    /// Persist an uploaded skin (source: SaveSkin).
    fn save_skin(&self, uuid: &str, data: &[u8]) -> std::io::Result<()> {
        let path = skin_path(uuid).ok_or_else(invalid_uuid_error)?;
        std::fs::create_dir_all(skin_dir())?;
        std::fs::write(path, data)
    }

    /// 记录本地皮肤的粗/细手臂模型（Offline 账户没有远端档案可查）。
    fn save_skin_model(&self, uuid: &str, is_slim: bool) -> std::io::Result<()> {
        let path = skin_model_path(uuid).ok_or_else(invalid_uuid_error)?;
        std::fs::create_dir_all(skin_dir())?;
        std::fs::write(path, if is_slim { "slim" } else { "classic" })
    }

    pub(crate) fn local_skin_model(&self, uuid: &str) -> Option<String> {
        let raw = std::fs::read_to_string(skin_model_path(uuid)?).ok()?;
        Some(if raw.trim() == "slim" {
            "slim".to_string()
        } else {
            "classic".to_string()
        })
    }

    /// Remove a locally uploaded skin (source: DeleteSkin).
    fn delete_skin(&self, uuid: &str) {
        for path in [skin_path(uuid), skin_model_path(uuid)]
            .into_iter()
            .flatten()
        {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    /// Resolve a profile DTO by login method (source: FetchProfile).
    async fn fetch_profile(
        &self,
        uuid: &str,
        login_method: &str,
        server_url: Option<&str>,
    ) -> Option<SkinProfile> {
        match login_method {
            "Microsoft" => self.fetch_mojang_profile(uuid).await,
            "Offline" => Some(SkinProfile {
                profile_id: Some(uuid.to_string()),
                model: "slim".to_string(),
                ..SkinProfile::default()
            }),
            "Yggdrasil" | "统一通行证" => self.fetch_yggdrasil_profile(uuid, server_url).await,
            _ => None,
        }
    }

    async fn fetch_mojang_profile(&self, uuid: &str) -> Option<SkinProfile> {
        let url = format!(
            "https://sessionserver.mojang.com/session/minecraft/profile/{}",
            uuid.replace('-', "")
        );
        self.fetch_profile_from_url(&url).await
    }

    async fn fetch_yggdrasil_profile(
        &self,
        uuid: &str,
        server_url: Option<&str>,
    ) -> Option<SkinProfile> {
        let server = server_url.map(|s| s.trim_end_matches('/')).unwrap_or("");
        if server.is_empty() {
            return None;
        }
        let url = format!(
            "{server}/sessionserver/session/minecraft/profile/{}",
            uuid.replace('-', "")
        );
        self.fetch_profile_from_url(&url).await
    }

    /// GET a profile JSON from a session server (source: FetchProfileFromUrl).
    async fn fetch_profile_from_url(&self, url: &str) -> Option<SkinProfile> {
        let resp = self.http.get(url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body = read_body_limited(resp, 1024 * 1024, "profile").await.ok()?;
        let json: Value = serde_json::from_slice(&body).ok()?;
        Self::parse_profile(&json)
    }

    /// Parse the base64 `textures` property into a SkinProfile (source: ParseProfile).
    fn parse_profile(json: &Value) -> Option<SkinProfile> {
        let props = json.get("properties")?.as_array()?;
        for prop in props {
            if prop.get("name").and_then(Value::as_str) != Some("textures") {
                continue;
            }
            let value = prop.get("value").and_then(Value::as_str)?;
            let raw = base64_decode(value)?;
            let decoded: Value = serde_json::from_slice(&raw).ok()?;

            let mut profile = SkinProfile::default();
            if let Some(pid) = decoded.get("profileId").and_then(Value::as_str) {
                profile.profile_id = Some(pid.to_string());
            }
            if let Some(pn) = decoded.get("profileName").and_then(Value::as_str) {
                profile.profile_name = Some(pn.to_string());
            }
            if let Some(textures) = decoded.get("textures") {
                if let Some(skin) = textures.get("SKIN") {
                    profile.skin_url = skin
                        .get("url")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if let Some(model) = skin
                        .get("metadata")
                        .and_then(|m| m.get("model"))
                        .and_then(Value::as_str)
                    {
                        profile.model =
                            if model == "slim" { "slim" } else { "classic" }.to_string();
                    }
                }
                if let Some(cape) = textures.get("CAPE") {
                    profile.cape_url = cape
                        .get("url")
                        .and_then(Value::as_str)
                        .map(|s| s.to_string());
                }
            }
            return Some(profile);
        }
        None
    }

    /// Download raw skin image bytes (source: DownloadSkin).
    async fn download_skin(&self, url: &str) -> Option<Vec<u8>> {
        let resp = self.http.get(url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        read_body_limited(resp, MAX_LIBRARY_IMAGE_BYTES, "skin")
            .await
            .ok()
    }

    /// Resolve the effective skin bytes: local override -> remote -> default.
    pub(crate) async fn resolve_skin_bytes(
        &self,
        uuid: &str,
        login: &str,
        server: Option<&str>,
    ) -> Vec<u8> {
        if let Some(bytes) = self.get_local_skin(uuid) {
            return bytes;
        }
        if login == "Offline" {
            return Self::default_skin_bytes().to_vec();
        }
        if let Some(profile) = self.fetch_profile(uuid, login, server).await {
            if !profile.skin_url.is_empty() {
                if let Some(data) = self.download_skin(&profile.skin_url).await {
                    return data;
                }
            }
        }
        Self::default_skin_bytes().to_vec()
    }

    // ---- Real skin upload / reset (source: UploadSkinAsync / ResetSkinAsync) ----

    /// Upload the skin to the official Minecraft services API (Microsoft).
    async fn upload_skin_to_ms(&self, token: &str, data: &[u8], is_slim: bool) -> ApiResult<()> {
        let form = reqwest::multipart::Form::new()
            .text("variant", if is_slim { "slim" } else { "classic" })
            .part("file", part_from_bytes(data));
        let resp = self
            .http
            .post("https://api.minecraftservices.com/minecraft/profile/skins")
            .bearer_auth(token)
            .multipart(form)
            .send()
            .await
            .map_err(|e| ApiError::upstream(e.to_string()))?;
        let (code, body) = (
            resp.status().as_u16(),
            resp.text().await.unwrap_or_default(),
        );
        check_upload_response(code, &body, "SKIN_UPLOAD_FAILED")
    }

    /// Reset the skin via the official API (Microsoft).
    async fn reset_skin_ms(&self, token: &str) -> ApiResult<()> {
        let resp = self
            .http
            .delete("https://api.minecraftservices.com/minecraft/profile/skins/active")
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| ApiError::upstream(e.to_string()))?;
        let (code, body) = (
            resp.status().as_u16(),
            resp.text().await.unwrap_or_default(),
        );
        check_upload_response(code, &body, "SKIN_RESET_FAILED")
    }

    /// Upload the skin to a Yggdrasil-compatible server.
    async fn upload_skin_to_ygg(
        &self,
        token: &str,
        server_url: &str,
        uuid: &str,
        data: &[u8],
        is_slim: bool,
    ) -> ApiResult<()> {
        let form = reqwest::multipart::Form::new()
            .text("model", if is_slim { "slim" } else { "" })
            .part("file", part_from_bytes(data));
        let url = format!(
            "{}/api/user/profile/{}/skin",
            server_url.trim_end_matches('/'),
            uuid.replace('-', "")
        );
        let resp = self
            .http
            .put(&url)
            .bearer_auth(token)
            .multipart(form)
            .send()
            .await
            .map_err(|e| ApiError::upstream(e.to_string()))?;
        let (code, body) = (
            resp.status().as_u16(),
            resp.text().await.unwrap_or_default(),
        );
        check_upload_response(code, &body, "SKIN_UPLOAD_FAILED")
    }

    /// Reset the skin on a Yggdrasil-compatible server.
    async fn reset_skin_ygg(&self, token: &str, server_url: &str, uuid: &str) -> ApiResult<()> {
        let url = format!(
            "{}/api/user/profile/{}/skin",
            server_url.trim_end_matches('/'),
            uuid.replace('-', "")
        );
        let resp = self
            .http
            .delete(&url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| ApiError::upstream(e.to_string()))?;
        let (code, body) = (
            resp.status().as_u16(),
            resp.text().await.unwrap_or_default(),
        );
        check_upload_response(code, &body, "SKIN_RESET_FAILED")
    }

    // ---- Microsoft cape management (api.minecraftservices.com) ----

    /// Authenticated GET to the Minecraft services API.
    async fn mc_api_get(&self, url: &str, token: &str) -> ApiResult<Value> {
        let resp = self
            .http
            .get(url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| ApiError::upstream(e.to_string()))?;
        let (code, body) = (
            resp.status().as_u16(),
            resp.text().await.unwrap_or_default(),
        );
        Self::mc_response_or_throw(code, &body)
    }

    /// Authenticated POST/PUT/DELETE to the Minecraft services API.
    async fn mc_api_send(
        &self,
        method: reqwest::Method,
        url: &str,
        token: &str,
        json_body: Option<&str>,
    ) -> ApiResult<Option<Value>> {
        let mut req = self.http.request(method, url).bearer_auth(token);
        if let Some(body) = json_body {
            req = req
                .header("Content-Type", "application/json")
                .body(body.to_string());
        }
        let resp = req
            .send()
            .await
            .map_err(|e| ApiError::upstream(e.to_string()))?;
        let (code, body) = (
            resp.status().as_u16(),
            resp.text().await.unwrap_or_default(),
        );
        if body.trim().is_empty() {
            Self::mc_response_or_throw(code, "{}")?;
            return Ok(None);
        }
        Ok(Some(Self::mc_response_or_throw(code, &body)?))
    }

    /// Map a Minecraft services HTTP response, mirroring the C# helper.
    fn mc_response_or_throw(code: u16, body: &str) -> ApiResult<Value> {
        if code == 401 {
            return Err(ApiError {
                code: "TOKEN_EXPIRED".to_string(),
                message: "microsoft token expired or invalid, please re-login".to_string(),
                detail: None,
                status: StatusCode::UNAUTHORIZED,
            });
        }
        if !(200..300).contains(&code) {
            let truncated = if body.len() > 200 { &body[..200] } else { body }.to_string();
            return Err(ApiError {
                code: "MC_API_ERROR".to_string(),
                message: format!("minecraftservices API {code}: {truncated}"),
                detail: None,
                status: StatusCode::BAD_GATEWAY,
            });
        }
        serde_json::from_str(body).map_err(|_| ApiError {
            code: "MC_API_ERROR".to_string(),
            message: "unparseable minecraftservices response".to_string(),
            detail: None,
            status: StatusCode::BAD_GATEWAY,
        })
    }

    /// Fetch + cache (30s) the Microsoft profile (source: McProfileAsync).
    async fn mc_profile(&self, token: &str) -> ApiResult<Value> {
        {
            let guard = mc_profile_cache().lock().unwrap();
            if let Some((ts, doc)) = guard.get(token) {
                if ts.elapsed() < MC_PROFILE_TTL {
                    return Ok(doc.clone());
                }
            }
        }
        let doc = self
            .mc_api_get("https://api.minecraftservices.com/minecraft/profile", token)
            .await?;
        if let Ok(mut guard) = mc_profile_cache().lock() {
            guard.insert(token.to_string(), (Instant::now(), doc.clone()));
        }
        Ok(doc)
    }

    fn clear_mc_profile_cache(token: &str) {
        if let Ok(mut guard) = mc_profile_cache().lock() {
            guard.remove(token);
        }
    }

    /// List the account's Microsoft capes (source: GetMcCapesAsync).
    async fn get_mc_capes(&self, token: &str) -> ApiResult<Vec<McCape>> {
        let doc = self.mc_profile(token).await?;
        let mut capes = Vec::new();
        if let Some(list) = doc.get("capes").and_then(Value::as_array) {
            for c in list {
                let id = c
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if id.is_empty() {
                    continue;
                }
                capes.push(McCape {
                    id,
                    state: c
                        .get("state")
                        .and_then(Value::as_str)
                        .unwrap_or("INACTIVE")
                        .to_string(),
                    alias: c.get("alias").and_then(Value::as_str).map(String::from),
                });
            }
        }
        Ok(capes)
    }

    /// Download a specific Microsoft cape PNG (None if not available).
    async fn download_mc_cape(&self, token: &str, cape_id: &str) -> ApiResult<Option<Vec<u8>>> {
        let doc = self.mc_profile(token).await?;
        let mut url: Option<String> = None;
        if let Some(list) = doc.get("capes").and_then(Value::as_array) {
            for c in list {
                if c.get("id").and_then(Value::as_str) == Some(cape_id) {
                    url = c.get("url").and_then(Value::as_str).map(String::from);
                    break;
                }
            }
        }
        match url {
            Some(u) if !u.is_empty() => Ok(self.download_skin(&u).await),
            _ => Ok(None),
        }
    }

    /// Equip a Microsoft cape.
    async fn equip_mc_cape(&self, token: &str, cape_id: &str) -> ApiResult<()> {
        let body = format!("{{\"capeId\":\"{cape_id}\"}}");
        self.mc_api_send(
            reqwest::Method::PUT,
            "https://api.minecraftservices.com/minecraft/profile/capes/active",
            token,
            Some(&body),
        )
        .await?;
        Self::clear_mc_profile_cache(token);
        Ok(())
    }

    /// Unequip the active Microsoft cape.
    async fn unequip_mc_cape(&self, token: &str) -> ApiResult<()> {
        self.mc_api_send(
            reqwest::Method::DELETE,
            "https://api.minecraftservices.com/minecraft/profile/capes/active",
            token,
            None,
        )
        .await?;
        Self::clear_mc_profile_cache(token);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/skin/profile/{uuid}", get(profile))
        .route("/skin/texture/{uuid}", get(texture))
        .route(
            "/skin/upload/{uuid}",
            post(upload)
                .delete(reset_upload)
                .route_layer(DefaultBodyLimit::max(MAX_LIBRARY_IMAGE_BYTES + 512 * 1024)),
        )
        .route("/skin/cape/{uuid}", get(cape))
        .route("/skin/mc-capes/{uuid}", get(mc_capes))
        .route("/skin/mc-cape/{uuid}/{capeId}", get(mc_cape))
        .route(
            "/skin/mc-capes/{uuid}/{capeId}",
            put(equip_cape).delete(unequip_cape),
        )
        .route("/skin/save-to", post(save_to))
        .route(
            "/skin/library",
            get(library_list)
                .post(library_create)
                .route_layer(DefaultBodyLimit::max(MAX_LIBRARY_IMAGE_BYTES + 512 * 1024)),
        )
        .route("/skin/library/import", post(library_import))
        .route("/skin/library/from-player", post(library_from_player))
        .route("/skin/lookup", get(player_lookup))
        .route("/skin/library/from-catalog", post(library_from_catalog))
        .route("/skin/library/sync-accounts", post(library_sync_accounts))
        .route(
            "/skin/library/{id}",
            put(library_update).delete(library_delete),
        )
        .route("/skin/library/{id}/texture", get(library_texture))
        .route("/skin/catalog", get(catalog))
        .route("/skin/catalog/texture", get(catalog_texture))
        .route("/skin/player-texture/{uuid}", get(player_texture))
        .layer(middleware::from_fn(guard_mutating_origin))
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// GET /api/skin/profile/{uuid}?type=&server= (source: MapGet /profile).
async fn profile(
    State(state): State<SharedState>,
    AxumPath(uuid): AxumPath<String>,
    Query(query): Query<SkinQuery>,
) -> ApiResult<Json<SkinProfile>> {
    normalized_uuid(&uuid)?;
    let svc = SkinService::new(state.http_client.clone());
    let login = query
        .r#type
        .clone()
        .unwrap_or_else(|| "Microsoft".to_string());
    let mut profile = svc
        .fetch_profile(&uuid, &login, query.server.as_deref())
        .await
        .ok_or_else(|| ApiError::not_found("PROFILE_NOT_FOUND", "profile not found"))?;
    if svc.get_local_skin(&uuid).is_some() {
        profile.skin_source = "local".to_string();
        if let Some(model) = svc.local_skin_model(&uuid) {
            profile.model = model;
        }
    }
    Ok(Json(profile))
}

/// GET /api/skin/texture/{uuid}?type=&server=&download= (source: MapGet /texture).
///
/// When `download=1`, the response carries `Content-Disposition: attachment`
/// so the browser saves the skin PNG ("另存为") instead of rendering it inline.
async fn texture(
    State(state): State<SharedState>,
    AxumPath(uuid): AxumPath<String>,
    Query(query): Query<SkinQuery>,
) -> ApiResult<Response> {
    normalized_uuid(&uuid)?;
    let svc = SkinService::new(state.http_client.clone());
    let download = query.download.as_deref() == Some("1");
    let login = query
        .r#type
        .clone()
        .unwrap_or_else(|| "Microsoft".to_string());
    let bytes = svc
        .resolve_skin_bytes(&uuid, &login, query.server.as_deref())
        .await;
    Ok(skin_response(bytes, download))
}

/// POST /api/skin/save-to (desktop "另存为" flow).
///
/// Resolves the skin bytes then writes them to a user-chosen path (from the
/// Tauri save dialog). Mirrors the existing `/logs/export-to` pattern so the
/// skin can be saved anywhere without the browser-blocked save-as dialog.
async fn save_to(
    State(state): State<SharedState>,
    Json(req): Json<SaveToRequest>,
) -> ApiResult<Json<MessageResponse>> {
    if req.path.trim().is_empty() {
        return Err(ApiError::bad_request("INVALID_PATH", "path is required"));
    }
    normalized_uuid(&req.uuid)?;
    let svc = SkinService::new(state.http_client.clone());
    let login = req
        .r#type
        .clone()
        .unwrap_or_else(|| "Microsoft".to_string());
    let bytes = svc
        .resolve_skin_bytes(&req.uuid, &login, req.server.as_deref())
        .await;
    let path = std::path::Path::new(&req.path);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, &bytes).map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(MessageResponse {
        message: format!("Skin saved to {}", req.path),
    }))
}

/// POST /api/skin/upload/{uuid}?type=&server=&model= (source: MapPost /upload).
///
/// Microsoft / Yggdrasil accounts upload to the official API (real, aligned
/// with C# UploadSkinAsync); Offline accounts save locally.
async fn upload(
    State(state): State<SharedState>,
    AxumPath(uuid): AxumPath<String>,
    Query(query): Query<SkinUploadQuery>,
    body: Bytes,
) -> ApiResult<Json<MessageResponse>> {
    normalized_uuid(&uuid)?;
    let data = extract_file_field(&body, "file")
        .filter(|d| !d.is_empty())
        .ok_or_else(|| ApiError::bad_request("NO_FILE_UPLOADED", "No file uploaded"))?;
    let login = query
        .r#type
        .clone()
        .unwrap_or_else(|| "Microsoft".to_string());
    let is_slim = query.model.as_deref() == Some("slim");
    let svc = SkinService::new(state.http_client.clone());

    match login.as_str() {
        "Microsoft" => {
            let token = mc_token(&state, &uuid).await?;
            svc.upload_skin_to_ms(&token, &data, is_slim).await?;
            svc.delete_skin(&uuid);
        }
        "Yggdrasil" | "统一通行证" => {
            let server = query.server.clone().unwrap_or_default();
            if server.trim().is_empty() {
                return Err(ApiError::bad_request(
                    "MISSING_SERVER",
                    "missing server for Yggdrasil upload",
                ));
            }
            let token = account_token(&state, &uuid).await?;
            svc.upload_skin_to_ygg(&token, &server, &uuid, &data, is_slim)
                .await?;
            svc.delete_skin(&uuid);
        }
        _ => {
            svc.save_skin(&uuid, &data).map_err(ApiError::from)?;
            if let Err(error) = svc.save_skin_model(&uuid, is_slim) {
                // 模型写失败时回滚本次 PNG，避免纹理与模型错配。
                svc.delete_skin(&uuid);
                return Err(ApiError::internal(format!(
                    "save local skin model: {error}"
                )));
            }
        }
    }
    Ok(Json(MessageResponse {
        message: "Skin uploaded".to_string(),
    }))
}

/// DELETE /api/skin/upload/{uuid}?type=&server= (source: MapDelete /upload).
async fn reset_upload(
    State(state): State<SharedState>,
    AxumPath(uuid): AxumPath<String>,
    Query(query): Query<SkinUploadQuery>,
) -> ApiResult<Json<MessageResponse>> {
    normalized_uuid(&uuid)?;
    let login = query
        .r#type
        .clone()
        .unwrap_or_else(|| "Microsoft".to_string());
    let svc = SkinService::new(state.http_client.clone());

    match login.as_str() {
        "Microsoft" => {
            let token = mc_token(&state, &uuid).await?;
            svc.reset_skin_ms(&token).await?;
        }
        "Yggdrasil" | "统一通行证" => {
            let server = query.server.clone().unwrap_or_default();
            if server.trim().is_empty() {
                return Err(ApiError::bad_request(
                    "MISSING_SERVER",
                    "missing server for Yggdrasil reset",
                ));
            }
            let token = account_token(&state, &uuid).await?;
            svc.reset_skin_ygg(&token, &server, &uuid).await?;
        }
        _ => {}
    }
    svc.delete_skin(&uuid);
    Ok(Json(MessageResponse {
        message: "Skin reset to default".to_string(),
    }))
}

/// GET /api/skin/cape/{uuid}?type=&server= (source: MapGet /cape/{uuid}).
async fn cape(
    State(state): State<SharedState>,
    AxumPath(uuid): AxumPath<String>,
    Query(query): Query<SkinQuery>,
) -> ApiResult<Response> {
    let svc = SkinService::new(state.http_client.clone());
    let login = query
        .r#type
        .clone()
        .unwrap_or_else(|| "Microsoft".to_string());
    let profile = svc
        .fetch_profile(&uuid, &login, query.server.as_deref())
        .await
        .ok_or_else(|| ApiError::not_found("CAPE_NOT_FOUND", "no cape for this account"))?;
    let cape_url = profile
        .cape_url
        .ok_or_else(|| ApiError::not_found("CAPE_NOT_FOUND", "no cape for this account"))?;
    let data = svc
        .download_skin(&cape_url)
        .await
        .ok_or_else(|| ApiError::not_found("CAPE_NOT_FOUND", "no cape for this account"))?;
    Ok(png_response(data))
}

/// GET /api/skin/mc-capes/{uuid} (source: MapGet /mc-capes/{uuid}).
async fn mc_capes(
    State(state): State<SharedState>,
    AxumPath(uuid): AxumPath<String>,
) -> ApiResult<Json<McCapeListResponse>> {
    let token = mc_token(&state, &uuid).await?;
    let svc = SkinService::new(state.http_client.clone());
    let capes = svc.get_mc_capes(&token).await?;
    Ok(Json(McCapeListResponse { capes }))
}

/// GET /api/skin/mc-cape/{uuid}/{capeId} (source: MapGet /mc-cape/{uuid}/{capeId}).
async fn mc_cape(
    State(state): State<SharedState>,
    AxumPath((uuid, cape_id)): AxumPath<(String, String)>,
) -> ApiResult<Response> {
    let token = mc_token(&state, &uuid).await?;
    let svc = SkinService::new(state.http_client.clone());
    let data = svc
        .download_mc_cape(&token, &cape_id)
        .await?
        .ok_or_else(|| ApiError::not_found("CAPE_NOT_FOUND", "cape not found"))?;
    Ok(png_response(data))
}

/// PUT /api/skin/mc-capes/{uuid}/{capeId} (source: MapPut /mc-capes/{uuid}/{capeId}).
async fn equip_cape(
    State(state): State<SharedState>,
    AxumPath((uuid, cape_id)): AxumPath<(String, String)>,
) -> ApiResult<Json<MessageResponse>> {
    let token = mc_token(&state, &uuid).await?;
    let svc = SkinService::new(state.http_client.clone());
    svc.equip_mc_cape(&token, &cape_id).await?;
    Ok(Json(MessageResponse {
        message: "Cape equipped".to_string(),
    }))
}

/// DELETE /api/skin/mc-capes/{uuid}/{capeId} (source: MapDelete /mc-capes/{uuid}/{capeId}).
async fn unequip_cape(
    State(state): State<SharedState>,
    AxumPath((uuid, _cape_id)): AxumPath<(String, String)>,
) -> ApiResult<Json<MessageResponse>> {
    let token = mc_token(&state, &uuid).await?;
    let svc = SkinService::new(state.http_client.clone());
    svc.unequip_mc_cape(&token).await?;
    Ok(Json(MessageResponse {
        message: "Cape unequipped".to_string(),
    }))
}

/// Resolve the stored Microsoft account's access token (source: GetMicrosoftTokenAsync).
/// 先强制刷新令牌：过期则续期（覆盖披风列表/切换/上传等鉴权操作），refresh_token
/// 失效返回 TOKEN_EXPIRED、断网返回 NETWORK_ERROR（与启动链路同一分流策略）。
async fn mc_token(state: &SharedState, uuid: &str) -> ApiResult<String> {
    let account: StoredAccount = state
        .account
        .get_account(uuid)
        .await?
        .ok_or_else(|| ApiError::not_found("ACCOUNT_NOT_FOUND", "account not found"))?;
    if account.login_method != "Microsoft" {
        return Err(ApiError::bad_request(
            "NOT_MICROSOFT",
            "not a Microsoft account",
        ));
    }
    let account = crate::endpoints::instance::refresh_account_token(
        &state.http_client,
        state.core.auth(),
        &state.account,
        Some(account),
    )
    .await?
    .ok_or_else(|| ApiError::not_found("ACCOUNT_NOT_FOUND", "account not found"))?;
    if account.access_token.is_empty() {
        return Err(ApiError {
            code: "TOKEN_EXPIRED".to_string(),
            message: "access token missing, please re-login".to_string(),
            detail: None,
            status: StatusCode::UNAUTHORIZED,
        });
    }
    Ok(account.access_token)
}

/// Resolve a generic stored account's access token (source: GetAccountTokenAsync).
async fn account_token(state: &SharedState, uuid: &str) -> ApiResult<String> {
    let account: StoredAccount = state
        .account
        .get_account(uuid)
        .await?
        .ok_or_else(|| ApiError::not_found("ACCOUNT_NOT_FOUND", "account not found"))?;
    if account.access_token.is_empty() {
        return Err(ApiError {
            code: "TOKEN_EXPIRED".to_string(),
            message: "access token missing, please re-login".to_string(),
            detail: None,
            status: StatusCode::UNAUTHORIZED,
        });
    }
    Ok(account.access_token)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct SkinQuery {
    #[serde(rename = "type")]
    r#type: Option<String>,
    server: Option<String>,
    download: Option<String>,
}

#[derive(Deserialize)]
struct SkinUploadQuery {
    #[serde(rename = "type")]
    r#type: Option<String>,
    server: Option<String>,
    model: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveToRequest {
    path: String,
    uuid: String,
    #[serde(rename = "type")]
    r#type: Option<String>,
    server: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MessageResponse {
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct McCape {
    id: String,
    state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    alias: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct McCapeListResponse {
    capes: Vec<McCape>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkinProfile {
    #[serde(skip_serializing_if = "Option::is_none")]
    profile_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    profile_name: Option<String>,
    skin_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    cape_url: Option<String>,
    model: String,
    skin_source: String,
}

impl Default for SkinProfile {
    fn default() -> Self {
        Self {
            profile_id: None,
            profile_name: None,
            skin_url: String::new(),
            cape_url: None,
            model: "classic".to_string(),
            skin_source: "remote".to_string(),
        }
    }
}

/// Build a `image/png` response from raw bytes.
fn png_response(bytes: Vec<u8>) -> Response {
    (StatusCode::OK, [(header::CONTENT_TYPE, "image/png")], bytes).into_response()
}

/// Build a `image/png` response, optionally forcing a file download ("另存为").
fn skin_response(bytes: Vec<u8>, download: bool) -> Response {
    let mut resp = png_response(bytes);
    if download {
        if let Ok(val) = header::HeaderValue::from_str("attachment; filename=\"skin.png\"") {
            resp.headers_mut().insert(header::CONTENT_DISPOSITION, val);
        }
    }
    resp
}

/// `{BaseDir}/QML/skins` (source: SkinService.SkinDir).
fn skin_dir() -> std::path::PathBuf {
    crate::settings::resolve_base_dir()
        .join("QML")
        .join("skins")
}

/// `{SkinDir}/{uuid-no-dashes}.png` (source: SkinService.SkinPath).
///
/// UUID 来自账号库（可被 `POST /account` 写入任意字符串），构造路径前必须校验，
/// 否则 `../` 之类会让本地 Yggdrasil 读到 skins 目录以外的文件。
fn skin_path(uuid: &str) -> Option<std::path::PathBuf> {
    let compact = normalized_uuid(uuid).ok()?;
    Some(skin_dir().join(format!("{compact}.png")))
}

/// 本地皮肤是否存在（启动参数决定是否注入 authlib-injector 时用，不读文件内容）。
pub(crate) fn local_skin_exists(uuid: &str) -> bool {
    skin_path(uuid).is_some_and(|path| path.is_file())
}

fn invalid_uuid_error() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid account uuid")
}

/// `{SkinDir}/{uuid-no-dashes}.model` — 本地皮肤的粗/细手臂模型。
fn skin_model_path(uuid: &str) -> Option<std::path::PathBuf> {
    let compact = normalized_uuid(uuid).ok()?;
    Some(skin_dir().join(format!("{compact}.model")))
}

/// Minimal multipart form extractor.
///
/// The axum `multipart` feature is not enabled in this crate, so the raw body
/// is scanned for the first part whose header contains `name="<field>"` and its
/// payload bytes are returned. This mirrors `request.Form.Files.GetFile("file")`.
fn extract_file_field(body: &[u8], field: &str) -> Option<Vec<u8>> {
    let marker = format!("name=\"{field}\"").into_bytes();
    // `filename="file"` 里也含 `name="file"`；跳过紧跟在 `file` 之后的那次匹配。
    let mut from = 0;
    let idx = loop {
        let found = find_slice(body, &marker, from)?;
        if found >= 4 && &body[found - 4..found] == b"file" {
            from = found + marker.len();
            continue;
        }
        break found;
    };

    // The `name` marker sits inside the part header (e.g.
    // `Content-Disposition: form-data; name="file"; filename="x.png"`), and the
    // header/body separator `\r\n\r\n` comes AFTER the marker. Locate it there.
    let after = &body[idx..];
    let sep_len = if let Some(p) = after.windows(4).position(|w| w == b"\r\n\r\n") {
        p + 4
    } else if let Some(p) = after.windows(2).position(|w| w == b"\n\n") {
        p + 2
    } else {
        return None;
    };
    let data_start = idx + sep_len;

    // Boundary = first line of the body (e.g. "----WebKitFormBoundary...").
    let first_crlf = body
        .windows(2)
        .position(|w| w == b"\r\n")
        .unwrap_or(body.len());
    let boundary = &body[..first_crlf];

    // Part data ends right before a `\r\n--boundary` (part or final marker).
    let mut term = Vec::with_capacity(boundary.len() + 2);
    term.extend_from_slice(b"\r\n");
    term.extend_from_slice(boundary);
    let term_idx = find_slice(body, &term, data_start).unwrap_or(body.len());

    let data = &body[data_start..term_idx];
    if data.is_empty() {
        None
    } else {
        Some(data.to_vec())
    }
}

/// Find the first occurrence of `needle` in `hay` at or after `from`.
fn find_slice(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() || from >= hay.len() {
        return None;
    }
    let window = hay.get(from..)?;
    window
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

/// Build a `Part` carrying skin PNG bytes.
fn part_from_bytes(data: &[u8]) -> reqwest::multipart::Part {
    reqwest::multipart::Part::bytes(data.to_vec())
        .file_name("skin.png")
        .mime_str("image/png")
        .unwrap_or_else(|_| reqwest::multipart::Part::bytes(data.to_vec()).file_name("skin.png"))
}

/// Validate a skin upload/reset HTTP response (source: inline C# handling).
fn check_upload_response(code: u16, body: &str, fail_code: &str) -> ApiResult<()> {
    if code == 401 {
        return Err(ApiError {
            code: "TOKEN_EXPIRED".to_string(),
            message: "token expired or invalid, please re-login".to_string(),
            detail: None,
            status: StatusCode::UNAUTHORIZED,
        });
    }
    if !(200..300).contains(&code) {
        let truncated = if body.len() > 200 { &body[..200] } else { body }.to_string();
        return Err(ApiError {
            code: fail_code.to_string(),
            message: format!("skin operation failed ({code}): {truncated}"),
            detail: None,
            status: StatusCode::BAD_GATEWAY,
        });
    }
    Ok(())
}

/// Decode a standard (RFC 4648) base64 string to bytes.
///
/// Used to decode the Minecraft session `textures` property value. Whitespace is
/// tolerated; padding (`=`) ends the stream. A url-safe variant is not needed
/// because the official/Mojang and Yggdrasil payloads use the standard alphabet.
fn base64_decode(encoded: &str) -> Option<Vec<u8>> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut reverse = [255u8; 256];
    for (i, &c) in ALPHABET.iter().enumerate() {
        reverse[c as usize] = i as u8;
    }

    let mut out = Vec::with_capacity(encoded.len() / 4 * 3);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for &b in encoded.as_bytes() {
        if b == b'=' {
            break;
        }
        if b.is_ascii_whitespace() {
            continue;
        }
        let v = reverse[b as usize];
        if v == 255 {
            return None;
        }
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// 跨站请求可以不带 Origin 直接打本地端口；写操作必须来自本机/Tauri 来源。
async fn guard_mutating_origin(request: Request, next: Next) -> Result<Response, ApiError> {
    if !matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    ) {
        if let Some(origin) = request
            .headers()
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
        {
            if !crate::util::origin::is_local_origin(origin) {
                return Err(ApiError::forbidden(
                    "ORIGIN_REJECTED",
                    "cross-origin request rejected",
                ));
            }
        }
    }
    Ok(next.run(request).await)
}

const MAX_LIBRARY_IMAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_CATALOG_HTML_BYTES: usize = 4 * 1024 * 1024;
const CATALOG_CACHE_TTL: Duration = Duration::from_secs(300);

static CATALOG_CACHE: OnceLock<Mutex<HashMap<String, (Instant, String)>>> = OnceLock::new();

fn catalog_cache() -> &'static Mutex<HashMap<String, (Instant, String)>> {
    CATALOG_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct LibrarySkin {
    id: String,
    name: String,
    model: String,
    source: String,
    created_at: u64,
    /// 贴图内容哈希（sha256 前 16 字节）；旧条目首次读取时补算。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
}

#[derive(Deserialize)]
struct LibraryCreateQuery {
    name: Option<String>,
    model: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LibraryImportRequest {
    url: String,
    name: Option<String>,
    model: Option<String>,
}

#[derive(Deserialize)]
struct LibraryPlayerRequest {
    query: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LibraryUpdateRequest {
    name: Option<String>,
    model: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LibraryFromCatalogRequest {
    source: String,
    id: String,
    name: Option<String>,
    model: Option<String>,
}

#[derive(Deserialize)]
struct CatalogQuery {
    source: Option<String>,
    sort: Option<String>,
    tag: Option<String>,
    keyword: Option<String>,
    page: Option<u32>,
    after: Option<String>,
}

#[derive(Deserialize)]
struct CatalogTextureQuery {
    source: Option<String>,
    id: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CatalogItem {
    source: String,
    id: String,
    name: String,
    model: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogPage {
    source: String,
    items: Vec<CatalogItem>,
    next: Option<String>,
    fallback: bool,
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 同一时间只允许一个写者做「查重 -> 分配 id -> 落盘」，避免并发保存互相覆盖。
static LIBRARY_WRITE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn library_write_lock() -> &'static Mutex<()> {
    LIBRARY_WRITE_LOCK.get_or_init(|| Mutex::new(()))
}

/// 先写 `*.tmp` 再 rename，读取方永远只会看到完整文件。
fn atomic_write(path: &Path, bytes: &[u8]) -> ApiResult<()> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| ApiError::internal("invalid library file path"))?;
    let tmp = path.with_file_name(format!("{file_name}.tmp"));
    std::fs::write(&tmp, bytes)
        .map_err(|e| ApiError::internal(format!("write {file_name}: {e}")))?;
    if let Err(error) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(ApiError::internal(format!("replace {file_name}: {error}")));
    }
    Ok(())
}

/// 逐块读取，超过上限立即停，避免压缩炸弹/无长度响应把整个 body 缓冲进内存。
async fn read_body_limited(
    mut resp: reqwest::Response,
    limit: usize,
    what: &str,
) -> ApiResult<Vec<u8>> {
    if let Some(len) = resp.content_length() {
        if len as usize > limit {
            return Err(ApiError::bad_request(
                "RESPONSE_TOO_LARGE",
                format!("{what} response exceeds limit"),
            ));
        }
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| ApiError::upstream(format!("{what} body read failed: {e}")))?
    {
        if body.len() + chunk.len() > limit {
            return Err(ApiError::bad_request(
                "RESPONSE_TOO_LARGE",
                format!("{what} response exceeds limit"),
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [first, second, ..] = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                // 100.64.0.0/10 (CGNAT)
                || (first == 100 && (64..=127).contains(&second))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_ip(IpAddr::V4(v4));
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

static IMPORT_CLIENT: OnceLock<Client> = OnceLock::new();

/// 用户提供 URL 专用：不自动跟随重定向，每一跳都重新校验。
fn import_client() -> &'static Client {
    IMPORT_CLIENT.get_or_init(|| {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .user_agent(concat!("QomicexLauncher/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

/// 解析主机名并拒绝私网/回环地址（含 IPv4-mapped 与 IPv6 link-local）。
async fn validate_remote_url(raw: &str) -> ApiResult<reqwest::Url> {
    let url = validate_image_url(raw)?;
    let host = url
        .host_str()
        .ok_or_else(|| ApiError::bad_request("INVALID_URL", "image url has no host"))?;
    if host.parse::<IpAddr>().is_err() {
        let port = url.port_or_known_default().unwrap_or(443);
        let addresses: Vec<_> = tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| ApiError::bad_request("INVALID_URL", "image host cannot be resolved"))?
            .collect();
        if addresses.is_empty() || addresses.iter().any(|addr| is_private_ip(addr.ip())) {
            return Err(ApiError::bad_request(
                "INVALID_URL",
                "private or loopback host is not allowed",
            ));
        }
    }
    Ok(url)
}

async fn fetch_remote_image(raw_url: &str) -> ApiResult<Vec<u8>> {
    let mut current = validate_remote_url(raw_url).await?;
    for _ in 0..4 {
        let resp = import_client()
            .get(current.clone())
            .send()
            .await
            .map_err(|e| ApiError::upstream(format!("image request failed: {e}")))?;
        let status = resp.status();
        if status.is_redirection() {
            let location = resp
                .headers()
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| ApiError::upstream("redirect without location"))?;
            let next = current
                .join(location)
                .map_err(|_| ApiError::bad_request("INVALID_URL", "invalid redirect target"))?;
            current = validate_remote_url(next.as_str()).await?;
            continue;
        }
        if !status.is_success() {
            return Err(ApiError::upstream(format!(
                "image request returned {status}"
            )));
        }
        return read_body_limited(resp, MAX_LIBRARY_IMAGE_BYTES, "image").await;
    }
    Err(ApiError::bad_request(
        "TOO_MANY_REDIRECTS",
        "too many redirects",
    ))
}

fn library_dir() -> std::path::PathBuf {
    skin_dir().join("library")
}

fn library_paths(id: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = library_dir();
    (
        dir.join(format!("{id}.png")),
        dir.join(format!("{id}.json")),
    )
}

/// Library item ids are generated by this module; anything else is rejected
/// before it can reach a file path (no separators, no `..`, no dots).
fn valid_library_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn truncate_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        "Skin".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn normalize_skin_name(name: &str) -> String {
    truncate_name(name)
}

fn normalize_skin_model(model: &str) -> String {
    if model.trim().eq_ignore_ascii_case("slim") {
        "slim".to_string()
    } else {
        "classic".to_string()
    }
}

/// 哈希命中时按请求的模型覆盖条目：同一纹理可以按经典/纤细两种手臂几何保存，
/// 保留旧标记会让预览与应用按错误的手臂宽度渲染。返回是否需要落盘。
/// `None` 表示请求没有指定模型（导入接口省略了 `model`），此时保留既有标记。
fn apply_library_model(existing: &mut LibrarySkin, requested: Option<&str>) -> bool {
    let Some(requested) = requested else {
        return false;
    };
    let model = normalize_skin_model(requested);
    if existing.model == model {
        return false;
    }
    existing.model = model;
    true
}

/// Accept standard skin textures only; also blocks HTML error pages that were
/// saved under a `.png` name by a broken upstream.
fn validate_skin_png(data: &[u8]) -> ApiResult<()> {
    const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if data.len() > MAX_LIBRARY_IMAGE_BYTES {
        return Err(ApiError::bad_request(
            "SKIN_IMAGE_TOO_LARGE",
            "image exceeds 2 MiB",
        ));
    }
    if data.len() < 24 || !data.starts_with(PNG_SIGNATURE) || &data[12..16] != b"IHDR".as_slice() {
        return Err(ApiError::bad_request(
            "SKIN_INVALID_IMAGE",
            "not a valid PNG image",
        ));
    }
    let width = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
    let height = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
    if !matches!(
        (width, height),
        (64, 64) | (64, 32) | (128, 128) | (128, 64)
    ) {
        return Err(ApiError::bad_request(
            "SKIN_INVALID_SIZE",
            "unsupported skin size (expected 64x64, 64x32, 128x128 or 128x64)",
        ));
    }
    // 只校验签名 + IHDR 会让截断文件通过；走完 chunk 链并要求 IEND。
    let mut pos = 8usize;
    let mut saw_iend = false;
    while pos + 12 <= data.len() {
        let length =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let kind = &data[pos + 4..pos + 8];
        let next = pos + 12 + length;
        if next > data.len() {
            return Err(ApiError::bad_request(
                "SKIN_INVALID_IMAGE",
                "truncated PNG chunk",
            ));
        }
        if kind == b"IEND".as_slice() {
            saw_iend = true;
            break;
        }
        pos = next;
    }
    if !saw_iend {
        return Err(ApiError::bad_request(
            "SKIN_INVALID_IMAGE",
            "PNG is missing IEND",
        ));
    }
    Ok(())
}

/// Content hash used to keep one entry per distinct texture.
fn skin_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(32);
    for byte in digest.iter().take(16) {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Backfill `hash` for entries created before the field existed.
fn ensure_library_hash(item: &mut LibrarySkin) -> bool {
    if item.hash.is_some() {
        return false;
    }
    let Ok(bytes) = std::fs::read(library_paths(&item.id).0) else {
        return false;
    };
    // 只在内存补算；落盘会拿旧条目整体覆盖并发保存的改名/模型。
    item.hash = Some(skin_hash(&bytes));
    true
}

fn write_library_meta(item: &LibrarySkin) -> ApiResult<()> {
    let (_, meta) = library_paths(&item.id);
    let body = serde_json::to_vec(item)
        .map_err(|e| ApiError::internal(format!("serialize skin metadata: {e}")))?;
    atomic_write(&meta, &body)
}

/// Persist a validated PNG as a new library item. Items are stored as
/// `{id}.png` + `{id}.json`, so listing never needs a shared index file.
/// `model == None` 只影响去重命中的更新；新条目仍按 `classic` 缺省。
fn write_library_item(
    bytes: &[u8],
    name: &str,
    model: Option<&str>,
    source: &str,
) -> ApiResult<LibrarySkin> {
    validate_skin_png(bytes)?;
    let hash = skin_hash(bytes);
    let _guard = library_write_lock()
        .lock()
        .map_err(|_| ApiError::internal("skin library lock poisoned"))?;
    if let Some(mut existing) = read_library_items()?
        .into_iter()
        .find(|item| item.hash.as_deref() == Some(hash.as_str()))
    {
        if apply_library_model(&mut existing, model) {
            write_library_meta(&existing)?;
        }
        return Ok(existing);
    }
    let dir = library_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| ApiError::internal(format!("create skin library dir: {e}")))?;
    let created_at = now_millis();
    let mut id = format!("{created_at:x}");
    let mut suffix = 0u32;
    loop {
        let (png, meta) = library_paths(&id);
        if png.exists() || meta.exists() {
            suffix += 1;
            id = format!("{created_at:x}{suffix:x}");
            continue;
        }
        let item = LibrarySkin {
            id,
            name: normalize_skin_name(name),
            model: normalize_skin_model(model.unwrap_or("classic")),
            source: source.to_string(),
            created_at,
            hash: Some(hash),
        };
        atomic_write(&png, bytes)?;
        if let Err(error) = write_library_meta(&item) {
            // 元数据写失败时不要留下孤儿 PNG（本次请求自己创建的文件才删）。
            let _ = std::fs::remove_file(&png);
            return Err(error);
        }
        return Ok(item);
    }
}

fn read_library_item(id: &str) -> ApiResult<LibrarySkin> {
    if !valid_library_id(id) {
        return Err(ApiError::bad_request("INVALID_SKIN_ID", "invalid skin id"));
    }
    let (png, meta) = library_paths(id);
    if !png.is_file() {
        return Err(ApiError::not_found(
            "SKIN_NOT_FOUND",
            "skin not found in library",
        ));
    }
    let raw = std::fs::read_to_string(&meta)
        .map_err(|e| ApiError::internal(format!("read skin metadata: {e}")))?;
    let mut item = serde_json::from_str(&raw)
        .map_err(|e| ApiError::internal(format!("parse skin metadata: {e}")))?;
    ensure_library_hash(&mut item);
    Ok(item)
}

fn read_library_items() -> ApiResult<Vec<LibrarySkin>> {
    let dir = library_dir();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(ApiError::internal(format!(
                "read skin library dir: {error}"
            )))
        }
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(item) = serde_json::from_str::<LibrarySkin>(&raw) else {
            continue;
        };
        // Skip metadata left behind by a failed write (png is the source of truth).
        if valid_library_id(&item.id) && library_paths(&item.id).0.is_file() {
            let mut item = item;
            ensure_library_hash(&mut item);
            items.push(item);
        }
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.created_at));
    Ok(items)
}

async fn fetch_image_bytes(client: &Client, url: &str) -> ApiResult<Vec<u8>> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| ApiError::upstream(format!("image request failed: {e}")))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(ApiError::upstream(format!(
            "image request returned {status}"
        )));
    }
    read_body_limited(resp, MAX_LIBRARY_IMAGE_BYTES, "image").await
}

fn is_private_host(host: &str) -> bool {
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(ip) => is_private_ip(ip),
        Err(_) => false,
    }
}

fn validate_image_url(raw: &str) -> ApiResult<reqwest::Url> {
    let url = reqwest::Url::parse(raw.trim())
        .map_err(|_| ApiError::bad_request("INVALID_URL", "invalid image url"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ApiError::bad_request(
            "INVALID_URL",
            "only http/https urls are allowed",
        ));
    }
    let host = url
        .host_str()
        .ok_or_else(|| ApiError::bad_request("INVALID_URL", "image url has no host"))?;
    if is_private_host(host) {
        return Err(ApiError::bad_request(
            "INVALID_URL",
            "private or loopback host is not allowed",
        ));
    }
    Ok(url)
}

fn is_uuid_like(value: &str) -> bool {
    let compact: String = value.chars().filter(|c| *c != '-').collect();
    compact.len() == 32 && compact.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_dashed_uuid(value: &str) -> bool {
    value.len() == 36 && is_uuid_like(value)
}

/// 账户 UUID 只允许 32 位十六进制（可带连字符）；用它构造文件路径前必须先过这里。
fn normalized_uuid(raw: &str) -> ApiResult<String> {
    crate::util::uuid::parse(raw)
        .ok_or_else(|| ApiError::bad_request("INVALID_UUID", "invalid account uuid"))
}

// ---------------------------------------------------------------------------
// Library handlers
// ---------------------------------------------------------------------------

async fn library_list() -> ApiResult<Json<Vec<LibrarySkin>>> {
    Ok(Json(read_library_items()?))
}

async fn library_create(
    State(_state): State<SharedState>,
    Query(query): Query<LibraryCreateQuery>,
    body: Bytes,
) -> ApiResult<Json<LibrarySkin>> {
    let data = extract_file_field(&body, "file")
        .filter(|d| !d.is_empty())
        .ok_or_else(|| ApiError::bad_request("NO_FILE_UPLOADED", "No file uploaded"))?;
    let item = write_library_item(
        &data,
        query.name.as_deref().unwrap_or("Skin"),
        query.model.as_deref(),
        "local",
    )?;
    Ok(Json(item))
}

async fn library_import(
    State(_state): State<SharedState>,
    Json(req): Json<LibraryImportRequest>,
) -> ApiResult<Json<LibrarySkin>> {
    let bytes = fetch_remote_image(&req.url).await?;
    let item = write_library_item(
        &bytes,
        req.name.as_deref().unwrap_or("Skin"),
        req.model.as_deref(),
        "url",
    )?;
    Ok(Json(item))
}

async fn resolve_player_uuid(client: &Client, query: &str) -> ApiResult<(String, Option<String>)> {
    let query = query.trim();
    if is_uuid_like(query) {
        return Ok((query.replace('-', "").to_ascii_lowercase(), None));
    }
    if query.is_empty()
        || query.len() > 16
        || !query
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(ApiError::bad_request(
            "INVALID_PLAYER_NAME",
            "invalid player name",
        ));
    }
    let url = format!("https://api.mojang.com/users/profiles/minecraft/{query}");
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| ApiError::upstream(format!("player lookup failed: {e}")))?;
    let status = resp.status();
    if status == StatusCode::NOT_FOUND || status == StatusCode::NO_CONTENT {
        return Err(ApiError::not_found("PLAYER_NOT_FOUND", "player not found"));
    }
    if !status.is_success() {
        return Err(ApiError::upstream(format!(
            "player lookup returned {status}"
        )));
    }
    let body = read_body_limited(resp, 1024 * 1024, "player lookup").await?;
    let json: Value = serde_json::from_slice(&body)
        .map_err(|e| ApiError::upstream(format!("player lookup parse failed: {e}")))?;
    let id = json
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::not_found("PLAYER_NOT_FOUND", "player not found"))?;
    let name = json.get("name").and_then(Value::as_str).map(String::from);
    Ok((id.to_ascii_lowercase(), name))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlayerLookup {
    uuid: String,
    name: String,
    model: String,
    skin_url: String,
}

async fn player_lookup(
    State(state): State<SharedState>,
    Query(query): Query<LibraryPlayerRequest>,
) -> ApiResult<Json<PlayerLookup>> {
    let (uuid, name) = resolve_player_uuid(&state.http_client, &query.query).await?;
    let svc = SkinService::new(state.http_client.clone());
    let profile = svc
        .fetch_mojang_profile(&uuid)
        .await
        .ok_or_else(|| ApiError::not_found("PROFILE_NOT_FOUND", "profile not found"))?;
    if profile.skin_url.is_empty() {
        return Err(ApiError::not_found("SKIN_NOT_FOUND", "player has no skin"));
    }
    Ok(Json(PlayerLookup {
        uuid,
        name: name
            .or(profile.profile_name.clone())
            .unwrap_or_else(|| "Skin".to_string()),
        model: profile.model,
        skin_url: profile.skin_url,
    }))
}

/// GET /api/skin/player-texture/{uuid} — 官方档案纹理，不读本地覆盖。
///
/// `/skin/texture` 会优先返回本地覆盖，玩家查询预览会因此显示成本机皮肤。
async fn player_texture(
    State(state): State<SharedState>,
    AxumPath(uuid): AxumPath<String>,
) -> ApiResult<Response> {
    let uuid = uuid.replace('-', "").to_ascii_lowercase();
    if uuid.len() != 32 || !uuid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ApiError::bad_request("INVALID_UUID", "invalid player uuid"));
    }
    let svc = SkinService::new(state.http_client.clone());
    let profile = svc
        .fetch_mojang_profile(&uuid)
        .await
        .ok_or_else(|| ApiError::not_found("PROFILE_NOT_FOUND", "profile not found"))?;
    if profile.skin_url.is_empty() {
        return Err(ApiError::not_found("SKIN_NOT_FOUND", "player has no skin"));
    }
    let bytes = svc
        .download_skin(&profile.skin_url)
        .await
        .ok_or_else(|| ApiError::upstream("failed to download player skin"))?;
    Ok(png_response(bytes))
}

async fn library_from_player(
    State(state): State<SharedState>,
    Json(req): Json<LibraryPlayerRequest>,
) -> ApiResult<Json<LibrarySkin>> {
    let (uuid, name) = resolve_player_uuid(&state.http_client, &req.query).await?;
    let svc = SkinService::new(state.http_client.clone());
    let profile = svc
        .fetch_mojang_profile(&uuid)
        .await
        .ok_or_else(|| ApiError::not_found("PROFILE_NOT_FOUND", "profile not found"))?;
    if profile.skin_url.is_empty() {
        return Err(ApiError::not_found("SKIN_NOT_FOUND", "player has no skin"));
    }
    let bytes = svc
        .download_skin(&profile.skin_url)
        .await
        .ok_or_else(|| ApiError::upstream("failed to download player skin"))?;
    let display = name
        .or_else(|| profile.profile_name.clone())
        .unwrap_or_else(|| uuid.clone());
    let source = format!("player:{display}");
    Ok(Json(write_library_item(
        &bytes,
        &display,
        Some(&profile.model),
        &source,
    )?))
}

async fn library_update(
    AxumPath(id): AxumPath<String>,
    Json(req): Json<LibraryUpdateRequest>,
) -> ApiResult<Json<LibrarySkin>> {
    let _guard = library_write_lock()
        .lock()
        .map_err(|_| ApiError::internal("skin library lock poisoned"))?;
    let mut item = read_library_item(&id)?;
    if let Some(name) = req.name.as_deref() {
        item.name = normalize_skin_name(name);
    }
    if let Some(model) = req.model.as_deref() {
        item.model = normalize_skin_model(model);
    }
    write_library_meta(&item)?;
    Ok(Json(item))
}

async fn library_delete(AxumPath(id): AxumPath<String>) -> ApiResult<Json<MessageResponse>> {
    if !valid_library_id(&id) {
        return Err(ApiError::bad_request("INVALID_SKIN_ID", "invalid skin id"));
    }
    let _guard = library_write_lock()
        .lock()
        .map_err(|_| ApiError::internal("skin library lock poisoned"))?;
    let (png, meta) = library_paths(&id);
    if !png.exists() && !meta.exists() {
        return Err(ApiError::not_found(
            "SKIN_NOT_FOUND",
            "skin not found in library",
        ));
    }
    for path in [&png, &meta] {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(ApiError::internal(format!("remove library file: {error}"))),
        }
    }
    Ok(Json(MessageResponse {
        message: "Skin removed from library".to_string(),
    }))
}

async fn library_texture(AxumPath(id): AxumPath<String>) -> ApiResult<Response> {
    if !valid_library_id(&id) {
        return Err(ApiError::bad_request("INVALID_SKIN_ID", "invalid skin id"));
    }
    let (png, _) = library_paths(&id);
    let bytes = std::fs::read(&png)
        .map_err(|_| ApiError::not_found("SKIN_NOT_FOUND", "skin not found in library"))?;
    Ok(png_response(bytes))
}

// ---------------------------------------------------------------------------
// Online catalog (SkinMC primary, MineSkin fallback)
// ---------------------------------------------------------------------------

/// LittleSkin skin model values are `alex` / `steve`; convert to launcher names.
fn model_from_variant(variant: &str) -> String {
    if variant.eq_ignore_ascii_case("alex") || variant.eq_ignore_ascii_case("slim") {
        "slim".to_string()
    } else {
        "classic".to_string()
    }
}

fn normalize_keyword(keyword: Option<&str>) -> Option<String> {
    let keyword = keyword?.trim();
    if keyword.is_empty() {
        return None;
    }
    Some(keyword.chars().take(60).collect())
}

fn parse_littleskin_list(json: &Value, page: u32) -> (Vec<CatalogItem>, Option<String>) {
    let items = json
        .get("data")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let id = match entry.get("tid")? {
                        Value::Number(number) => number.as_u64()?.to_string(),
                        Value::String(text) => text.clone(),
                        _ => return None,
                    };
                    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    Some(CatalogItem {
                        source: "littleskin".to_string(),
                        id,
                        name: truncate_name(
                            entry.get("name").and_then(Value::as_str).unwrap_or(""),
                        ),
                        model: model_from_variant(
                            entry.get("type").and_then(Value::as_str).unwrap_or(""),
                        ),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let has_more = json
        .get("next_page_url")
        .map(|value| !value.is_null())
        .unwrap_or(false);
    let next = if has_more && !items.is_empty() && page < 500 {
        Some((page + 1).to_string())
    } else {
        None
    };
    (items, next)
}

fn parse_mczwlt_list(json: &Value, page: u32) -> (Vec<CatalogItem>, Option<String>) {
    const PAGE_SIZE: u64 = 20;
    let items = json
        .get("data")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let id = entry.get("id").and_then(Value::as_str)?;
                    if id.len() != 24 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return None;
                    }
                    let model = entry
                        .get("skin")
                        .and_then(|skin| skin.get("model"))
                        .and_then(Value::as_str)
                        .map(model_from_variant)
                        .unwrap_or_else(|| "classic".to_string());
                    Some(CatalogItem {
                        source: "mczwlt".to_string(),
                        id: id.to_ascii_lowercase(),
                        name: truncate_name(
                            entry.get("name").and_then(Value::as_str).unwrap_or(""),
                        ),
                        model,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let count = json.get("count").and_then(Value::as_u64).unwrap_or(0);
    let next = if !items.is_empty() && page < 500 && u64::from(page) * PAGE_SIZE < count {
        Some((page + 1).to_string())
    } else {
        None
    };
    (items, next)
}

async fn fetch_littleskin_page(
    client: &Client,
    sort: &str,
    keyword: Option<&str>,
    page: u32,
) -> ApiResult<(Vec<CatalogItem>, Option<String>)> {
    let sort_param = if sort == "popular" { "likes" } else { "time" };
    let page_param = page.to_string();
    let mut request = client.get("https://littleskin.cn/skinlib/list").query(&[
        ("filter", "skin"),
        ("sort", sort_param),
        ("page", page_param.as_str()),
    ]);
    if let Some(keyword) = keyword {
        // reqwest 的 query() 负责百分号编码（中文关键词同理），不要手工拼接 URL。
        request = request.query(&[("keyword", keyword)]);
    }
    let resp = request
        .send()
        .await
        .map_err(|e| ApiError::upstream(format!("littleskin request failed: {e}")))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(ApiError::upstream(format!("littleskin returned {status}")));
    }
    let body = read_body_limited(resp, 2 * 1024 * 1024, "littleskin").await?;
    let json: Value = serde_json::from_slice(&body)
        .map_err(|e| ApiError::upstream(format!("littleskin parse failed: {e}")))?;
    Ok(parse_littleskin_list(&json, page))
}

async fn fetch_mczwlt_page(
    client: &Client,
    keyword: Option<&str>,
    page: u32,
) -> ApiResult<(Vec<CatalogItem>, Option<String>)> {
    const SKIN_TYPE: &str = "67890843334c577af0ad3e08";
    let page_param = page.to_string();
    let mut request = client
        .get("https://www.mczwlt.net/api/hub/search/resource")
        .query(&[
            ("limit", "20"),
            ("page", page_param.as_str()),
            ("type", SKIN_TYPE),
        ]);
    if let Some(keyword) = keyword {
        request = request.query(&[("query", keyword)]);
    }
    let resp = request
        .send()
        .await
        .map_err(|e| ApiError::upstream(format!("mczwlt request failed: {e}")))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(ApiError::upstream(format!("mczwlt returned {status}")));
    }
    let body = read_body_limited(resp, 2 * 1024 * 1024, "mczwlt").await?;
    let json: Value = serde_json::from_slice(&body)
        .map_err(|e| ApiError::upstream(format!("mczwlt parse failed: {e}")))?;
    Ok(parse_mczwlt_list(&json, page))
}

async fn littleskin_texture_hash(client: &Client, tid: &str) -> ApiResult<String> {
    let cache_key = format!("littleskin:hash:{tid}");
    if let Ok(cache) = catalog_cache().lock() {
        if let Some((at, hash)) = cache.get(&cache_key) {
            if at.elapsed() < Duration::from_secs(3600) {
                return Ok(hash.clone());
            }
        }
    }
    let resp = client
        .get(format!("https://littleskin.cn/texture/{tid}"))
        .send()
        .await
        .map_err(|e| ApiError::upstream(format!("littleskin texture request failed: {e}")))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(ApiError::upstream(format!(
            "littleskin texture returned {status}"
        )));
    }
    let body = read_body_limited(resp, 64 * 1024, "littleskin texture").await?;
    let json: Value = serde_json::from_slice(&body)
        .map_err(|e| ApiError::upstream(format!("littleskin texture parse failed: {e}")))?;
    let hash = json
        .get("hash")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::upstream("littleskin texture has no hash"))?;
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ApiError::upstream("littleskin texture hash is invalid"));
    }
    if let Ok(mut cache) = catalog_cache().lock() {
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(cache_key, (Instant::now(), hash.to_string()));
    }
    Ok(hash.to_string())
}

/// Resolve a catalog entry's PNG bytes. Handles the per-source URL shape and
/// validates the result before anything is stored or served.
async fn catalog_texture_bytes(client: &Client, source: &str, id: &str) -> ApiResult<Vec<u8>> {
    let url = match source {
        "skinmc" => {
            if !is_dashed_uuid(id) {
                return Err(ApiError::bad_request("INVALID_SKIN_ID", "invalid skin id"));
            }
            format!("https://skinmc.net/api/v1/renders/skins/{id}/skin")
        }
        "mineskin" => {
            if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(ApiError::bad_request("INVALID_SKIN_ID", "invalid skin id"));
            }
            format!("https://textures.minecraft.net/texture/{id}")
        }
        "littleskin" => {
            if id.is_empty() || id.len() > 20 || !id.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ApiError::bad_request("INVALID_SKIN_ID", "invalid skin id"));
            }
            let hash = littleskin_texture_hash(client, id).await?;
            format!("https://littleskin.cn/textures/{hash}")
        }
        "mczwlt" => {
            if id.len() != 24 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(ApiError::bad_request("INVALID_SKIN_ID", "invalid skin id"));
            }
            format!("https://www.mczwlt.net/api/hub/skin/{id}/download")
        }
        _ => {
            return Err(ApiError::bad_request(
                "INVALID_SOURCE",
                "unknown catalog source",
            ))
        }
    };
    let bytes = fetch_image_bytes(client, &url).await?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(ApiError::upstream("catalog texture is not a PNG image"));
    }
    Ok(bytes)
}

fn skinmc_list_url(sort: &str, tag: Option<&str>, page: u32) -> String {
    let base = match tag {
        Some(tag) => format!("https://skinmc.net/skins/tagged/{tag}"),
        None => "https://skinmc.net/skins".to_string(),
    };
    let mut params: Vec<String> = Vec::new();
    match sort {
        "popular" => params.push("profiles=1".to_string()),
        "random" => params.push("random=1".to_string()),
        "today" => params.push("today=1".to_string()),
        "latest" => params.push("latest=1".to_string()),
        _ => {}
    }
    if page > 1 {
        params.push(format!("page={page}"));
    }
    if params.is_empty() {
        base
    } else {
        format!("{base}?{}", params.join("&"))
    }
}

fn skinmc_skin_name(block: &str) -> Option<String> {
    // Card markup: <span class="rounded-0 text-truncate small btn-sm fw-medium">Name</span>
    let marker = "small btn-sm fw-medium";
    let start = block.find(marker)?;
    let tail = &block[start + marker.len()..];
    let after_tag = &tail[tail.find('>')? + 1..];
    let raw = &after_tag[..after_tag.find('<')?];
    let name = raw.trim();
    if name.is_empty() {
        None
    } else {
        Some(truncate_name(name))
    }
}

/// Extract cards from a SkinMC list page. Card links use
/// `href="https://skinmc.net/skins/<uuid>"`; tag chips use
/// `/skins/tagged/<slug>` and are skipped by the UUID check.
fn parse_skinmc_list(html: &str) -> Vec<CatalogItem> {
    const HREF: &str = "href=\"https://skinmc.net/skins/";
    let mut items: Vec<CatalogItem> = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = html[cursor..].find(HREF) {
        let id_start = cursor + rel + HREF.len();
        let id: String = html[id_start..].chars().take(36).collect();
        if !is_dashed_uuid(&id) {
            cursor = id_start;
            continue;
        }
        let next = html[id_start..]
            .find(HREF)
            .map(|p| id_start + p)
            .unwrap_or(html.len());
        let block = &html[id_start..next];
        if !items.iter().any(|item| item.id == id) {
            items.push(CatalogItem {
                source: "skinmc".to_string(),
                id: id.clone(),
                name: skinmc_skin_name(block).unwrap_or_else(|| "Skin".to_string()),
                model: "classic".to_string(),
            });
        }
        cursor = next;
    }
    items
}

async fn fetch_skinmc_html(client: &Client, url: &str) -> ApiResult<String> {
    if let Ok(cache) = catalog_cache().lock() {
        if let Some((at, html)) = cache.get(url) {
            if at.elapsed() < CATALOG_CACHE_TTL {
                return Ok(html.clone());
            }
        }
    }
    // SkinMC 列表页 ~750 KB 且偶发慢速；超时短于共享客户端的 30s，
    // 失败立即降级到 MineSkin，避免抽屉卡住。
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| ApiError::upstream(format!("skinmc request failed: {e}")))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(ApiError::upstream(format!("skinmc returned {status}")));
    }
    if let Some(len) = resp.content_length() {
        if len as usize > MAX_CATALOG_HTML_BYTES {
            return Err(ApiError::upstream("skinmc response too large"));
        }
    }
    let body = read_body_limited(resp, MAX_CATALOG_HTML_BYTES, "skinmc").await?;
    let html = String::from_utf8(body)
        .map_err(|e| ApiError::upstream(format!("skinmc body decode failed: {e}")))?;
    if let Ok(mut cache) = catalog_cache().lock() {
        if cache.len() >= 64 {
            cache.clear();
        }
        cache.insert(url.to_string(), (Instant::now(), html.clone()));
    }
    Ok(html)
}

async fn fetch_skinmc_page(
    client: &Client,
    sort: &str,
    tag: Option<&str>,
    page: u32,
) -> ApiResult<(Vec<CatalogItem>, bool)> {
    let url = skinmc_list_url(sort, tag, page);
    let html = fetch_skinmc_html(client, &url).await?;
    let items = parse_skinmc_list(&html);
    // 末页没有下一跳链接；比“本页非空就 +1”可靠。
    let has_next = html.contains("rel=\"next\"");
    Ok((items, has_next))
}

async fn fetch_mineskin_page(
    client: &Client,
    after: Option<&str>,
) -> ApiResult<(Vec<CatalogItem>, Option<String>)> {
    let mut url = String::from("https://api.mineskin.org/v2/skins?size=20");
    if let Some(after) = after {
        if after.len() != 32 || !after.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ApiError::bad_request(
                "INVALID_CURSOR",
                "invalid catalog cursor",
            ));
        }
        url.push_str("&after=");
        url.push_str(after);
    }
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| ApiError::upstream(format!("mineskin request failed: {e}")))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(ApiError::upstream(format!("mineskin returned {status}")));
    }
    let body = read_body_limited(resp, 2 * 1024 * 1024, "mineskin").await?;
    let json: Value = serde_json::from_slice(&body)
        .map_err(|e| ApiError::upstream(format!("mineskin parse failed: {e}")))?;
    let items = json
        .get("skins")
        .and_then(Value::as_array)
        .map(|skins| {
            skins
                .iter()
                .filter_map(|skin| {
                    let texture = skin.get("texture").and_then(Value::as_str)?;
                    if texture.len() != 64 || !texture.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return None;
                    }
                    // MineSkin 的生成皮肤大多没有名字；用 shortId 代替通用占位名，
                    // 避免列表里一排一模一样的 “Skin”。
                    let raw_name = skin.get("name").and_then(Value::as_str).unwrap_or("");
                    let short_id = skin.get("shortId").and_then(Value::as_str).unwrap_or("");
                    let name = if raw_name.trim().is_empty() {
                        if short_id.is_empty() {
                            truncate_name("")
                        } else {
                            format!("#{short_id}")
                        }
                    } else {
                        truncate_name(raw_name)
                    };
                    Some(CatalogItem {
                        source: "mineskin".to_string(),
                        id: texture.to_ascii_lowercase(),
                        name,
                        model: "classic".to_string(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let next = json
        .pointer("/pagination/next/after")
        .and_then(Value::as_str)
        .map(String::from);
    Ok((items, next))
}

async fn catalog(
    State(state): State<SharedState>,
    Query(query): Query<CatalogQuery>,
) -> ApiResult<Json<CatalogPage>> {
    let source = query.source.as_deref().unwrap_or("skinmc");
    match source {
        "mineskin" => {
            let (items, next) =
                fetch_mineskin_page(&state.http_client, query.after.as_deref()).await?;
            Ok(Json(CatalogPage {
                source: "mineskin".to_string(),
                items,
                next,
                fallback: false,
            }))
        }
        "littleskin" | "mczwlt" => {
            let page = query.page.unwrap_or(1);
            if page == 0 || page > 500 {
                return Err(ApiError::bad_request("INVALID_PAGE", "page out of range"));
            }
            let keyword = normalize_keyword(query.keyword.as_deref());
            let (items, next) = if source == "littleskin" {
                let sort = query.sort.as_deref().unwrap_or("latest");
                fetch_littleskin_page(&state.http_client, sort, keyword.as_deref(), page).await?
            } else {
                fetch_mczwlt_page(&state.http_client, keyword.as_deref(), page).await?
            };
            Ok(Json(CatalogPage {
                source: source.to_string(),
                items,
                next,
                fallback: false,
            }))
        }
        "skinmc" => {
            let sort = query.sort.as_deref().unwrap_or("latest");
            let page = query.page.unwrap_or(1);
            if page == 0 || page > 500 {
                return Err(ApiError::bad_request("INVALID_PAGE", "page out of range"));
            }
            if let Some(tag) = query.tag.as_deref() {
                if tag.is_empty()
                    || tag.len() > 40
                    || !tag
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                {
                    return Err(ApiError::bad_request("INVALID_TAG", "invalid catalog tag"));
                }
            }
            match fetch_skinmc_page(&state.http_client, sort, query.tag.as_deref(), page).await {
                Ok((items, has_next)) => {
                    let next = if items.is_empty() || !has_next || page >= 500 {
                        None
                    } else {
                        Some((page + 1).to_string())
                    };
                    Ok(Json(CatalogPage {
                        source: "skinmc".to_string(),
                        items,
                        next,
                        fallback: false,
                    }))
                }
                Err(_) => {
                    let (items, next) = fetch_mineskin_page(&state.http_client, None).await?;
                    Ok(Json(CatalogPage {
                        source: "mineskin".to_string(),
                        items,
                        next,
                        fallback: true,
                    }))
                }
            }
        }
        _ => Err(ApiError::bad_request(
            "INVALID_SOURCE",
            "unknown catalog source",
        )),
    }
}

async fn catalog_texture(
    State(state): State<SharedState>,
    Query(query): Query<CatalogTextureQuery>,
) -> ApiResult<Response> {
    let source = query.source.as_deref().unwrap_or("skinmc");
    let bytes = catalog_texture_bytes(&state.http_client, source, &query.id).await?;
    let mut resp = png_response(bytes);
    if let Ok(value) = header::HeaderValue::from_str("public, max-age=3600") {
        resp.headers_mut().insert(header::CACHE_CONTROL, value);
    }
    Ok(resp)
}

async fn library_from_catalog(
    State(state): State<SharedState>,
    Json(req): Json<LibraryFromCatalogRequest>,
) -> ApiResult<Json<LibrarySkin>> {
    let bytes = catalog_texture_bytes(&state.http_client, &req.source, &req.id).await?;
    let default_name = format!("#{}", &req.id[..req.id.len().min(8)]);
    let name = req
        .name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(default_name.as_str());
    let item = write_library_item(&bytes, name, req.model.as_deref(), &req.source)?;
    Ok(Json(item))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncAccountsResponse {
    added: usize,
    items: Vec<LibrarySkin>,
}

/// Import the skins currently used by every stored account into the library.
/// Deduplicated by texture hash, so repeated calls never create duplicates;
/// one failing account does not abort the whole sync.
async fn library_sync_accounts(
    State(state): State<SharedState>,
) -> ApiResult<Json<SyncAccountsResponse>> {
    let accounts = state.account.get_accounts().await?;
    let svc = SkinService::new(state.http_client.clone());
    let existing = read_library_items()?;
    let mut seen: std::collections::HashSet<String> = existing
        .iter()
        .filter_map(|item| item.hash.clone())
        .collect();
    let mut existing_ids: std::collections::HashSet<String> =
        existing.into_iter().map(|item| item.id).collect();
    let mut added: Vec<LibrarySkin> = Vec::new();
    for account in accounts {
        let login = if account.login_method.is_empty() {
            "Offline"
        } else {
            account.login_method.as_str()
        };
        let (bytes, model) = if let Some(local) = svc.get_local_skin(&account.uuid) {
            // 与 profile 的缺省一致：Offline 档案模型为 slim，其余按 classic。
            let fallback_model = if login == "Offline" {
                "slim"
            } else {
                "classic"
            };
            let model = svc
                .local_skin_model(&account.uuid)
                .unwrap_or_else(|| fallback_model.to_string());
            (Some(local), model)
        } else if login == "Offline" {
            (None, String::new())
        } else if let Some(profile) = svc
            .fetch_profile(&account.uuid, login, account.server_url.as_deref())
            .await
        {
            if profile.skin_url.is_empty() {
                (None, String::new())
            } else {
                (svc.download_skin(&profile.skin_url).await, profile.model)
            }
        } else {
            (None, String::new())
        };
        let Some(bytes) = bytes else { continue };
        let hash = skin_hash(&bytes);
        if seen.contains(&hash) {
            continue;
        }
        let model = if model.is_empty() {
            None
        } else {
            Some(model.as_str())
        };
        let Ok(item) = write_library_item(
            &bytes,
            &account.name,
            model,
            &format!("account:{}", account.name),
        ) else {
            continue;
        };
        if seen.insert(hash) && existing_ids.insert(item.id.clone()) {
            added.push(item);
        }
    }
    Ok(Json(SyncAccountsResponse {
        added: added.len(),
        items: added,
    }))
}

#[cfg(test)]
mod skin_library_tests {
    use super::*;

    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes
    }

    /// 结构完整的最小 PNG（IHDR + IEND）；CRC 不参与校验。
    fn png_file(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = png_header(width, height);
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes.extend_from_slice(&0u32.to_be_bytes());
        bytes.extend_from_slice(&0u32.to_be_bytes());
        bytes.extend_from_slice(b"IEND");
        bytes.extend_from_slice(&0u32.to_be_bytes());
        bytes
    }

    #[test]
    fn skin_paths_reject_non_uuid_account_ids() {
        // 账户 UUID 可被 `POST /account` 写入任意字符串；构造文件路径前必须校验。
        assert!(skin_path("../private").is_none());
        assert!(skin_path("..\\private").is_none());
        assert!(skin_model_path("../private").is_none());

        let dashed = "83e638e6-7ae3-c54c-a7e1-82aaec2e41d2";
        assert!(skin_path(dashed).is_some());
        assert!(skin_model_path(&dashed.replace('-', "")).is_some());
    }

    #[test]
    fn accepts_standard_skin_sizes() {
        assert!(validate_skin_png(&png_file(64, 64)).is_ok());
        assert!(validate_skin_png(&png_file(64, 32)).is_ok());
        assert!(validate_skin_png(&png_file(128, 128)).is_ok());
    }

    #[test]
    fn rejects_non_png_and_odd_sizes() {
        assert!(validate_skin_png(b"<html>blocked</html>").is_err());
        assert!(validate_skin_png(&png_file(32, 32)).is_err());
        assert!(validate_skin_png(&png_file(64, 64)[..30]).is_err());
    }

    #[test]
    fn rejects_png_without_iend() {
        assert!(validate_skin_png(&png_header(64, 64)).is_err());
    }

    #[test]
    fn library_ids_reject_path_traversal() {
        assert!(valid_library_id("1a2b3c"));
        assert!(!valid_library_id(""));
        assert!(!valid_library_id("../x"));
        assert!(!valid_library_id("a/b"));
        assert!(!valid_library_id("a.b"));
        assert!(!valid_library_id(&"a".repeat(33)));
    }

    #[test]
    fn import_urls_block_private_hosts() {
        assert!(validate_image_url("https://textures.minecraft.net/texture/ab.png").is_ok());
        assert!(validate_image_url("http://127.0.0.1/a.png").is_err());
        assert!(validate_image_url("http://localhost/a.png").is_err());
        assert!(validate_image_url("http://[::1]/a.png").is_err());
        assert!(validate_image_url("http://10.0.0.5/a.png").is_err());
        assert!(validate_image_url("ftp://example.com/a.png").is_err());
        assert!(validate_image_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn uuid_validation_rejects_path_like_values() {
        assert!(normalized_uuid("069a79f444e94726a5befca90e38aaf5").is_ok());
        assert!(normalized_uuid("069a79f4-44e9-4726-a5be-fca90e38aaf5").is_ok());
        assert!(normalized_uuid("../../../etc/passwd").is_err());
        assert!(normalized_uuid("xyz").is_err());
        assert!(normalized_uuid("").is_err());
    }

    #[test]
    fn multipart_picks_named_field_not_filename() {
        let body = b"--b\r\nContent-Disposition: form-data; name=\"attachment\"; filename=\"file\"\r\n\r\nAAA\r\n--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"x.png\"\r\n\r\nBBB\r\n--b--\r\n";
        assert_eq!(extract_file_field(body, "file"), Some(b"BBB".to_vec()));
    }

    #[test]
    fn private_ip_detection_covers_mapped_and_link_local() {
        assert!(is_private_ip("127.0.0.1".parse().unwrap()));
        assert!(is_private_ip("10.0.0.1".parse().unwrap()));
        assert!(is_private_ip("100.64.0.1".parse().unwrap()));
        assert!(is_private_ip("::1".parse().unwrap()));
        assert!(is_private_ip("fe80::1".parse().unwrap()));
        assert!(is_private_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_private_ip("1.1.1.1".parse().unwrap()));
        assert!(!is_private_ip("2606:4700::1111".parse().unwrap()));
    }

    #[test]
    fn parses_skinmc_cards() {
        let html = r#"
            <a href="https://skinmc.net/skins/tagged/girl"><span>Girl</span></a>
            <a href="https://skinmc.net/skins/6bacbc4f-38c4-465c-a1d3-7e126a7d314a" class="card">
                <img src="https://skinmc.net/api/v1/renders/skins/6bacbc4f-38c4-465c-a1d3-7e126a7d314a/full">
            </a>
            <span class="rounded-0 text-truncate small btn-sm fw-medium">ProxyF0xy</span>
            <a href="https://skinmc.net/skins/25002dad-8318-43b4-8c6f-385f306f01d8" class="card">
                <img src="https://skinmc.net/api/v1/renders/skins/25002dad-8318-43b4-8c6f-385f306f01d8/full">
            </a>
            <span class="rounded-0 text-truncate small btn-sm fw-medium">1nFormal</span>
        "#;
        let items = parse_skinmc_list(html);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "6bacbc4f-38c4-465c-a1d3-7e126a7d314a");
        assert_eq!(items[0].name, "ProxyF0xy");
        assert_eq!(items[1].name, "1nFormal");
    }

    #[test]
    fn parses_littleskin_list_and_models() {
        let json: Value = serde_json::from_str(
            r#"{
              "current_page": 1,
              "next_page_url": "https://littleskin.cn/skinlib/list?filter=skin&sort=time&page=2",
              "data": [
                {"tid": 942953, "name": "酒保", "type": "alex"},
                {"tid": 942950, "name": "芙兰", "type": "steve"}
              ]
            }"#,
        )
        .unwrap();
        let (items, next) = parse_littleskin_list(&json, 1);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "942953");
        assert_eq!(items[0].model, "slim");
        assert_eq!(items[1].model, "classic");
        assert_eq!(next.as_deref(), Some("2"));
    }

    #[test]
    fn parses_mczwlt_list_and_next_page() {
        let json: Value = serde_json::from_str(
            r#"{
              "count": 41,
              "data": [
                {"id": "69ae882a6f225c1d33bc4be8", "name": "兔子洞", "skin": {"model": "alex"}},
                {"id": "6835c7975f7d15673e3a514e", "name": "Win11娘", "skin": {"model": "steve"}}
              ]
            }"#,
        )
        .unwrap();
        let (items, next) = parse_mczwlt_list(&json, 1);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "69ae882a6f225c1d33bc4be8");
        assert_eq!(items[0].model, "slim");
        assert_eq!(items[1].model, "classic");
        assert_eq!(next.as_deref(), Some("2"));

        let (_, last) = parse_mczwlt_list(&json, 3);
        assert!(last.is_none());
    }

    #[test]
    fn keyword_normalization_trims_and_caps() {
        assert_eq!(normalize_keyword(Some("  龙女  ")).as_deref(), Some("龙女"));
        assert_eq!(normalize_keyword(Some("   ")), None);
        assert_eq!(normalize_keyword(None), None);
        assert_eq!(
            normalize_keyword(Some(&"a".repeat(80)))
                .unwrap()
                .chars()
                .count(),
            60
        );
    }

    #[test]
    fn skin_hash_is_stable_and_distinguishes_textures() {
        let first = skin_hash(&png_header(64, 64));
        assert_eq!(first.len(), 32);
        assert_eq!(first, skin_hash(&png_header(64, 64)));
        assert_ne!(first, skin_hash(&png_header(64, 32)));
    }

    #[test]
    fn legacy_library_item_without_hash_still_parses() {
        let item: LibrarySkin = serde_json::from_str(
            r#"{"id":"abc","name":"x","model":"classic","source":"local","createdAt":1}"#,
        )
        .unwrap();
        assert!(item.hash.is_none());
    }

    fn library_item(model: &str) -> LibrarySkin {
        LibrarySkin {
            id: "abc".to_string(),
            name: "x".to_string(),
            model: model.to_string(),
            source: "local".to_string(),
            created_at: 1,
            hash: Some("h".to_string()),
        }
    }

    #[test]
    fn hash_hit_updates_model_in_both_directions() {
        let mut classic = library_item("classic");
        assert!(apply_library_model(&mut classic, Some("slim")));
        assert_eq!(classic.model, "slim");

        let mut slim = library_item("slim");
        assert!(apply_library_model(&mut slim, Some("classic")));
        assert_eq!(slim.model, "classic");
    }

    #[test]
    fn hash_hit_without_explicit_model_keeps_existing() {
        // 导入接口省略 model 时不传模型：命中已有 slim 条目不能被缺省 classic 覆盖
        let mut slim = library_item("slim");
        assert!(!apply_library_model(&mut slim, None));
        assert_eq!(slim.model, "slim");

        let mut classic = library_item("classic");
        assert!(!apply_library_model(&mut classic, None));
        assert_eq!(classic.model, "classic");
    }

    #[test]
    fn hash_hit_with_same_model_skips_rewrite() {
        // 返回值即「是否需要 write_library_meta」：false 表示同模型重复保存不产生写入
        let mut classic = library_item("classic");
        assert!(!apply_library_model(&mut classic, Some("classic")));
        assert!(!apply_library_model(&mut classic, Some(" Classic ")));
        assert_eq!(classic.model, "classic");

        let mut slim = library_item("slim");
        assert!(!apply_library_model(&mut slim, Some("SLIM")));
    }
}
