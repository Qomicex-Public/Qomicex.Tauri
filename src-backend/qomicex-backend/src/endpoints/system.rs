// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! System 端点（对应源 Endpoints/SystemEndpoints.cs）。
//! 自包含切片：无需额外服务注入，用于验证框架/错误封装/设置持久化/CORS/HTTP ping。

use std::convert::Infallible;
use std::io::{Read, Seek, SeekFrom};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use axum::extract::{Path as AxumPath, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::StreamExt;
use serde::Serialize;
use tokio::sync::broadcast;

use crate::error::{ApiError, ApiResult};
use crate::models::*;
use crate::settings;
use crate::settings::SettingsResponse;
use crate::state::SharedState;

/// ping 单源超时：所有 ping 端点并行执行，单个源 5s 内必须返回。
/// 实测 Modrinth 官方 API 约 3.1s，3s 超时会误判不可用。
const PING_TIMEOUT: Duration = Duration::from_secs(5);

/// 共享 ping client（短超时）。一次构建全局复用连接池，
/// 避免 `ping_head`/`ping_get_fast` 每次请求新建 client。
fn ping_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(PING_TIMEOUT)
            .user_agent(crate::state::USER_AGENT)
            .build()
            .expect("构建 ping client 失败")
    })
}

const DOWNLOAD_SOURCES: &[(i32, &str, &str)] = &[
    // 官方源 ping 目标用真实存在的库文件：根路径 HEAD 恒 404，会误判不可用
    (
        0,
        "官方源",
        "https://libraries.minecraft.net/org/ow2/asm/asm/9.6/asm-9.6.jar",
    ),
    (1, "BMCLAPI 镜像", "https://bmclapi2.bangbang93.com"),
];

const MOD_SOURCES: &[(i32, &str, &str)] = &[
    (0, "Modrinth 官方", "https://api.modrinth.com/v2/statistics"),
    (
        1,
        "MCIM 镜像",
        "https://mod.mcimirror.top/statistics?modrinth=true",
    ),
];

/// 资源（mod 文件 CDN）下载源。1 = 镜像源：MCIM 优先（cdn.modrinth.com /
/// edge.forgecdn.net → mod.mcimirror.top），MCIM 不覆盖的 cdn-alt.modrinth.com /
/// mediafilez.forgecdn.net（MCIM 明确禁止接管）走 QML Mirror；运行期失败自动回退
/// QML 节点、官方 CDN 兜底（services/file_mirror.rs）。
///
/// 测速目标用 **pinned 的真实文件**（Modrinth sodium 0.5.13 jar，版本已锁定不会
/// 变动）：MCIM/QML 的 API 透传路径与文件路径是不同路由，测 API 路径不能证明
/// 文件路径可用。实测根路径/robots.txt/API 路径在各节点的 HEAD 多为 404/400，
/// 真实文件路径 HEAD 全部 200。
const FILE_DOWNLOAD_SOURCES: &[(i32, &str, &str)] = &[
    (
        0,
        "官方源",
        "https://cdn.modrinth.com/data/AANobbMI/versions/OihdIimA/sodium-fabric-0.5.13%2Bmc1.20.1.jar",
    ),
    (
        1,
        "镜像源",
        "https://mod.mcimirror.top/data/AANobbMI/versions/OihdIimA/sodium-fabric-0.5.13%2Bmc1.20.1.jar",
    ),
];

/// 镜像源（id=1）的探测节点，**按实际下载顺序排列**：模组镜像链只保留 MCIM
/// （自有节点已撤下，见 services/file_mirror.rs 模块头）。**不含官方 CDN 兜底**——
/// MCIM 失败时镜像源必须报告不可用，让 auto-select 直接选官方源。
const FILE_MIRROR_PING_URLS: &[&str] = &[
    "https://mod.mcimirror.top/data/AANobbMI/versions/OihdIimA/sodium-fabric-0.5.13%2Bmc1.20.1.jar",
];

/// 官方源 ping 目标（pinned 真实文件，见 FILE_DOWNLOAD_SOURCES 注释）。
const FILE_OFFICIAL_PING_URL: &str =
    "https://cdn.modrinth.com/data/AANobbMI/versions/OihdIimA/sodium-fabric-0.5.13%2Bmc1.20.1.jar";

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/health", get(health))
        .route("/diagnostics/health", get(diagnostics_health))
        .route("/diagnostics/trace", get(diagnostics_trace))
        .route("/diagnostics/trace/stream", get(diagnostics_trace_stream))
        .route("/diagnostics/dump", post(diagnostics_dump))
        .route("/system/info", get(sysinfo))
        .route("/systeminfo", get(sysinfo))
        .route("/system/region", get(region))
        .route("/system/open-url", post(open_url))
        .route("/settings", get(get_settings).put(put_settings))
        .route("/settings/data-dir", get(get_data_dir).put(put_data_dir))
        .route("/settings/open-folder", post(open_folder))
        .route("/settings/list-dir", post(list_dir))
        .route("/settings/ensure-dir", post(ensure_dir))
        .route("/settings/backgrounds-dir", get(backgrounds_dir_path))
        .route("/settings/open-backgrounds", post(open_backgrounds))
        .route("/settings/backgrounds", get(list_backgrounds))
        .route("/settings/backgrounds/{name}", get(get_background))
        .route("/settings/fonts", get(list_system_fonts))
        .route(
            "/settings/download-sources/ping",
            get(ping_download_sources),
        )
        .route("/settings/mod-sources/ping", get(ping_mod_sources))
        .route(
            "/settings/file-download-sources/ping",
            get(ping_file_download_sources),
        )
        .route(
            "/settings/clear-curseforge-cache",
            post(clear_curseforge_cache),
        )
        .route("/settings/clear-neoforge-cache", post(clear_neoforge_cache))
        .route("/settings/clear-cache", post(clear_cache_files))
        .route("/settings/clear-ftb-cache", post(clear_ftb_cache))
        .route(
            "/settings/clear-mods-list-cache",
            post(clear_mods_list_cache),
        )
        .route(
            "/settings/clear-mod-updates-cache",
            post(clear_mod_updates_cache),
        )
        .route("/settings/clear-modpack-temp", post(clear_modpack_temp))
        .route("/settings/cache-stats", get(cache_stats))
        .route(
            "/process/{pid}/resource-usage",
            get(get_process_resource_usage),
        )
}

async fn health() -> ApiResult<Json<HealthResponse>> {
    Ok(Json(HealthResponse {
        status: "OK".to_string(),
        timestamp: chrono::Utc::now().to_rfc3339(),
    }))
}

async fn diagnostics_health() -> ApiResult<Json<DiagnosticsHealthResponse>> {
    // 并行 ping（tokio::join!），避免串行时慢源阻塞整个诊断端点
    let (modrinth, curseforge) = tokio::join!(
        ping_get_fast("https://api.modrinth.com/v2/statistics"),
        ping_get_fast("https://api.curseforge.com"),
    );
    Ok(Json(DiagnosticsHealthResponse {
        backend: true,
        modrinth: PingResult {
            ok: modrinth.0,
            latency: modrinth.1,
        },
        curseforge: PingResult {
            ok: curseforge.0,
            latency: curseforge.1,
        },
    }))
}

/// GET /api/diagnostics/trace — 返回内存 trace 缓冲快照（对应 C# TraceBufferStore.Snapshot）。
async fn diagnostics_trace(State(state): State<SharedState>) -> ApiResult<Json<Vec<String>>> {
    Ok(Json(state.trace_buffer.snapshot()))
}

/// GET /api/diagnostics/trace/stream — SSE 实时 trace 流：先推当前缓冲快照（逐行），
/// 再推送新追加行（`trace_append` 广播）。供 `qomicex debug` / 日志面板实时查看后端日志。
async fn diagnostics_trace_stream(State(state): State<SharedState>) -> Response {
    let tx = crate::services::trace::trace_broadcast();
    let snapshot = state.trace_buffer.snapshot();
    let initial = futures::stream::iter(
        snapshot
            .into_iter()
            .map(|line| Ok::<Event, Infallible>(Event::default().data(line))),
    );
    let live = futures::stream::unfold(tx.subscribe(), |mut rx| async move {
        match rx.recv().await {
            Ok(line) => Some((Ok::<Event, Infallible>(Event::default().data(line)), rx)),
            Err(broadcast::error::RecvError::Lagged(_)) => Some((
                Ok::<Event, Infallible>(Event::default().data("[trace] 日志过密，丢弃部分行")),
                rx,
            )),
            Err(broadcast::error::RecvError::Closed) => None,
        }
    });
    Sse::new(initial.chain(live))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response()
}

/// POST /api/diagnostics/dump — 将缓冲 dump 到 `{BaseDir}/logs/backend-trace-*.log`，返回路径。
async fn diagnostics_dump(State(state): State<SharedState>) -> ApiResult<Json<OpenPathResponse>> {
    let path = state.trace_dump.dump("manual").map_err(ApiError::from)?;
    Ok(Json(OpenPathResponse {
        path: path.to_string_lossy().into_owned(),
    }))
}

async fn sysinfo(State(state): State<SharedState>) -> ApiResult<Json<SystemInfoResponse>> {
    let (total, avail) = crate::util::sysinfo::memory();
    let git_commit = option_env!("QOMICEX_GIT_HASH")
        .unwrap_or("unknown")
        .to_string();
    Ok(Json(SystemInfoResponse {
        os: crate::util::sysinfo::os_name().to_string(),
        architecture: crate::util::sysinfo::architecture(),
        os_name: crate::util::sysinfo::os_description(),
        os_version: crate::util::sysinfo::os_version(),
        os_version_id: crate::util::sysinfo::os_version_id(),
        os_display_name: crate::util::sysinfo::os_display_name(),
        git_commit,
        memory: total as i64,
        available_memory: avail as i64,
        app_version: state.app_version.clone(),
        data_dir: state.data_dir.to_string_lossy().into_owned(),
        official_game_dir: crate::settings::official_game_dir()
            .to_string_lossy()
            .into_owned(),
        #[cfg(target_os = "android")]
        private_game_dir: Some(
            crate::settings::private_game_dir()
                .to_string_lossy()
                .into_owned(),
        ),
        #[cfg(not(target_os = "android"))]
        private_game_dir: None,
        #[cfg(target_os = "android")]
        public_game_dir: crate::settings::public_game_dir()
            .map(|dir| dir.to_string_lossy().into_owned()),
        #[cfg(not(target_os = "android"))]
        public_game_dir: None,
    }))
}

async fn region() -> ApiResult<Json<RegionResponse>> {
    Ok(Json(RegionResponse {
        china_mainland: crate::services::region::machine_is_china_mainland(),
    }))
}

async fn open_url(Json(body): Json<OpenUrlRequest>) -> ApiResult<StatusCode> {
    let url = body.url.trim();
    if url.is_empty() || !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(ApiError::bad_request("BAD_REQUEST", "Invalid URL"));
    }
    open::that_detached(url).map_err(|e| {
        ApiError::bad_request(
            "BAD_REQUEST",
            format!(
                "打开 URL 失败（{}）: {}",
                crate::util::url::redact_url(url),
                crate::util::error::error_chain(&e)
            ),
        )
    })?;
    Ok(StatusCode::OK)
}

async fn get_settings() -> ApiResult<Json<SettingsResponse>> {
    Ok(Json(settings::load_settings()))
}

async fn put_settings(
    State(state): State<SharedState>,
    Json(mut body): Json<SettingsResponse>,
) -> ApiResult<StatusCode> {
    // 在边界处规范化：这些值会被拿去构造 Semaphore / Duration，越界值必须在落盘前
    // 就钳住，否则一个手改的 settings.json 或一次直连 API 调用就能让后续请求 panic。
    body.clamp_numeric_ranges();
    settings::normalize_game_window(&mut body);
    // 写入路径同样收敛脏值：否则未知 closeAction 会落盘，读回时才变回 ask。
    if !matches!(
        body.close_action.as_deref(),
        Some("ask") | Some("tray") | Some("exit")
    ) {
        body.close_action = Some("ask".to_string());
    }

    // 自定义联机节点（issue #112）在落盘前强制校验并规范化：非法条目拒绝保存。
    // 放在这里而非仅在前端校验 —— settings.json 可手改、本地 API 也能被插件直接调用，
    // 而坏节点要等到建房时 easytier 启动失败才暴露，归因困难。
    body.relay_nodes = settings::validate_relay_nodes(body.relay_nodes.as_deref())
        .map_err(|e| ApiError::bad_request("CONNECTOR_RELAY_INVALID", e))?;

    // `gameDir` 与 load_settings 同一规则：只存绝对路径。前端在设置未加载成功时
    // 会退回本地默认值 `.minecraft`，若原样落盘，macOS GUI 启动就会拼成 `/.minecraft`。
    body.game_dir = settings::normalize_game_dir(&body.game_dir);

    // 任意客户端都可能省略该字段；写入发生在迁移之后，落盘即视为已完成迁移，
    // 否则省略字段会让显式选择的 mymemory 在下次读取时被改回 index。
    body.translation_provider_migrated = Some(true);

    // 保存、比较、内存状态写入与管理器热替换放在同一把写锁内，串行化并发保存：
    // 否则两个并发 PUT 会按不同顺序写设置与替换管理器，留下「设置 90 / 管理器 30」。
    let rebuild_download_manager;
    {
        let mut settings_guard = state.settings.write().await;
        let old = settings_guard.clone();
        // 开关从开切到关：立即还原已写入的系统状态（独显偏好 / 游戏模式）。
        if old.launch_hardware_boost.unwrap_or(true) && !body.launch_hardware_boost.unwrap_or(true)
        {
            crate::services::hardware::disable_boost();
        }
        settings::save_settings(&body)?;
        state
            .curseforge_fetch
            .set_config(body.curseforge_fetch_config());
        // 下载管理器相关的（HTTP/3 开关 / 下载线程数 / 分片数 / 超时 / 代理 / 忽略 SSL）任一变化 →
        // 热替换下载管理器（旧管理器进行中的任务被取消），使新值立即生效。
        rebuild_download_manager = old.enable_http3.unwrap_or(false)
            != body.enable_http3.unwrap_or(false)
            || old.download_threads != body.download_threads
            || old.file_chunk_threads != body.file_chunk_threads
            || old.download_timeout != body.download_timeout
            || old.proxy_mode != body.proxy_mode
            || old.proxy_host != body.proxy_host
            || old.ignore_ssl_cert.unwrap_or(false) != body.ignore_ssl_cert.unwrap_or(false)
            || old.http1_parallel != body.http1_parallel;
        *settings_guard = body.clone();
        // 持锁替换：并发保存时最终安装的管理器必须对应最终保存的设置，而不是最后
        // 写盘但更早拿到旧设置的请求。
        if rebuild_download_manager {
            state.replace_download_manager(&body);
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn get_data_dir(State(state): State<SharedState>) -> ApiResult<Json<DataDirResponse>> {
    Ok(Json(DataDirResponse {
        path: state.data_dir.to_string_lossy().into_owned(),
    }))
}

async fn put_data_dir(Json(body): Json<DataDirRequest>) -> ApiResult<Json<DataDirResponse>> {
    if body.path.trim().is_empty() {
        return Err(ApiError::bad_request(
            "INVALID_PATH",
            "Data directory path cannot be empty",
        ));
    }
    settings::set_base_dir(&body.path)?;
    Ok(Json(DataDirResponse { path: body.path }))
}

async fn open_folder(Json(body): Json<OpenPathRequest>) -> ApiResult<StatusCode> {
    let mut path = body.path.trim().to_string();
    if path.is_empty() {
        return Ok(StatusCode::BAD_REQUEST);
    }
    if std::path::Path::new(&path).is_relative() {
        path = crate::settings::resolve_base_dir()
            .join(&path)
            .to_string_lossy()
            .into_owned();
    }
    ensure_dir_for_open(std::path::Path::new(&path))?;
    avoid_desktop_open(std::path::Path::new(&path))?;
    Ok(StatusCode::OK)
}

/// Android 没有桌面 shell，打开文件夹由前端应用内文件浏览器承接；
/// 这里拒绝而非假装成功，避免继续依赖 `open::that_detached`。
fn avoid_desktop_open(path: &std::path::Path) -> ApiResult<()> {
    #[cfg(target_os = "android")]
    {
        let _ = path;
        Err(ApiError::bad_request(
            "ANDROID_USE_IN_APP_BROWSER",
            "Android uses the in-app folder browser",
        ))
    }
    #[cfg(not(target_os = "android"))]
    {
        open::that_detached(path)
            .map_err(|e| ApiError::internal(format!("Open folder failed: {e}")))
    }
}

/// 只补齐目标目录本身。父目录不存在说明宿主目录（如已删除实例的版本目录）已消失，
/// 此时再 `create_dir_all` 会把它重建出来，删除实例后就留下一个空目录。
fn ensure_dir_for_open(target: &std::path::Path) -> ApiResult<()> {
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            return Err(ApiError::not_found(
                "PATH_NOT_FOUND",
                format!("Target directory no longer exists: {}", target.display()),
            ));
        }
    }
    std::fs::create_dir_all(target)?;
    Ok(())
}

async fn list_dir(Json(body): Json<ListDirRequest>) -> ApiResult<Json<DirListResponse>> {
    let mut path = body.path.trim().to_string();
    if path.is_empty() {
        return Err(ApiError::bad_request(
            "INVALID_PATH",
            "Directory path is empty",
        ));
    }
    if std::path::Path::new(&path).is_relative() {
        path = crate::settings::resolve_base_dir()
            .join(&path)
            .to_string_lossy()
            .into_owned();
    }
    let create = body.create.unwrap_or(true);
    let mut dir = std::path::Path::new(&path).to_path_buf();
    if dir.is_file() {
        dir = dir
            .parent()
            .map(std::path::Path::to_path_buf)
            .ok_or_else(|| ApiError::bad_request("NOT_A_DIRECTORY", "Path is not a directory"))?;
    } else if !dir.exists() {
        if create {
            ensure_dir_for_open(&dir)?;
        } else {
            return Err(ApiError::not_found(
                "PATH_NOT_FOUND",
                format!("Path no longer exists: {}", dir.display()),
            ));
        }
    }
    if !dir.is_dir() {
        return Err(ApiError::bad_request(
            "NOT_A_DIRECTORY",
            "Path is not a directory",
        ));
    }
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let entry = entry?;
        let entry_path = entry.path();
        let metadata = std::fs::metadata(&entry_path).ok();
        let is_dir = metadata.as_ref().is_some_and(|m| m.is_dir());
        let size = metadata.as_ref().map(|m| m.len()).unwrap_or(0);
        let full = entry_path.to_string_lossy().into_owned();
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push(DirEntryInfo {
            name,
            path: full,
            is_dir,
            size,
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let canonical = dir.canonicalize().unwrap_or(dir);
    let parent = canonical.parent().map(|p| p.to_string_lossy().into_owned());
    Ok(Json(DirListResponse {
        path: canonical.to_string_lossy().into_owned(),
        parent,
        entries,
    }))
}

async fn ensure_dir(Json(body): Json<OpenPathRequest>) -> ApiResult<StatusCode> {
    let path = body.path.trim();
    if path.is_empty() {
        return Err(ApiError::bad_request(
            "INVALID_PATH",
            "Directory path is empty",
        ));
    }
    std::fs::create_dir_all(path)?;
    Ok(StatusCode::OK)
}

async fn backgrounds_dir_path() -> ApiResult<Json<OpenPathResponse>> {
    let dir = backgrounds_dir();
    std::fs::create_dir_all(&dir)?;
    Ok(Json(OpenPathResponse {
        path: dir.to_string_lossy().into_owned(),
    }))
}

async fn open_backgrounds() -> ApiResult<StatusCode> {
    let dir = backgrounds_dir();
    std::fs::create_dir_all(&dir)?;
    avoid_desktop_open(&dir)?;
    Ok(StatusCode::OK)
}

async fn list_backgrounds() -> ApiResult<Json<Vec<String>>> {
    let dir = backgrounds_dir();
    std::fs::create_dir_all(&dir)?;
    let mut files: Vec<String> = std::fs::read_dir(&dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .collect();
    files.sort();
    Ok(Json(files))
}

async fn get_background(
    AxumPath(name): AxumPath<String>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Response> {
    let path = backgrounds_dir().join(&name);
    if !path.is_file() {
        return Err(ApiError::not_found(
            "BACKGROUND_NOT_FOUND",
            "Background image not found",
        ));
    }
    // 视频文件可有几十 MB：Range 命中时只读请求的那一段，不整份读进内存再切片。
    let total = std::fs::metadata(&path)?.len();
    let mime = background_content_type(&name);
    let full = |path: &std::path::Path| -> ApiResult<Response> {
        let mut resp = (StatusCode::OK, std::fs::read(path)?).into_response();
        resp.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
        resp.headers_mut()
            .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        Ok(resp)
    };
    // `<video>` 会先发 `Range: bytes=0-`，忽略 Range 就得整份 200 响应，
    // loop/seek 每次都重下并重读整个文件。
    let Some(spec) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) else {
        return full(&path);
    };
    let (start, end) = match parse_range(spec, total) {
        // 单位不认识：按 RFC 7233 §3.1 忽略整个 Range 头，返回完整 200
        RangeSpec::Ignore => return full(&path),
        RangeSpec::Unsatisfiable => {
            let mut resp = (StatusCode::RANGE_NOT_SATISFIABLE, "").into_response();
            resp.headers_mut().insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes */{total}"))
                    .unwrap_or_else(|_| HeaderValue::from_static("bytes */*")),
            );
            return Ok(resp);
        }
        RangeSpec::Bytes(start, end) => (start, end),
    };
    let mut slice = vec![0u8; (end - start + 1) as usize];
    let mut file = std::fs::File::open(&path)?;
    file.seek(SeekFrom::Start(start))?;
    file.read_exact(&mut slice)?;
    let mut resp = (StatusCode::PARTIAL_CONTENT, slice).into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    resp.headers_mut()
        .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    resp.headers_mut().insert(
        header::CONTENT_RANGE,
        HeaderValue::from_str(&format!("bytes {start}-{end}/{total}"))
            .unwrap_or_else(|_| HeaderValue::from_static("bytes */*")),
    );
    Ok(resp)
}

/// 单段 `Range` 的解析结果。
#[derive(Debug, PartialEq)]
enum RangeSpec {
    /// 单位不认识 / 头无法解释：按 RFC 7233 忽略 Range，返回完整 200。
    Ignore,
    /// 单位是 `bytes` 但范围越界：416。
    Unsatisfiable,
    /// 闭区间。
    Bytes(u64, u64),
}

/// 解析单段 `Range: bytes=a-b`。多段只取第一段。单位大小写不敏感。
fn parse_range(spec: &str, total: u64) -> RangeSpec {
    let Some((unit, value)) = spec.trim().split_once('=') else {
        return RangeSpec::Ignore;
    };
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return RangeSpec::Ignore;
    }
    if total == 0 {
        return RangeSpec::Unsatisfiable;
    }
    // 只实现单段：多段请求按 RFC 7233 允许的方式整体忽略，返回完整 200，
    // 避免「首段越界但后面有可满足区间」被误判成 416。
    if value.contains(',') {
        return RangeSpec::Ignore;
    }
    let first = value.split(',').next().unwrap_or("").trim();
    let Some((a, b)) = first.split_once('-') else {
        return RangeSpec::Unsatisfiable;
    };
    if a.is_empty() {
        let Ok(n) = b.parse::<u64>() else {
            return RangeSpec::Unsatisfiable;
        };
        if n == 0 {
            return RangeSpec::Unsatisfiable;
        }
        return RangeSpec::Bytes(total.saturating_sub(n), total - 1);
    }
    let Ok(start) = a.parse::<u64>() else {
        return RangeSpec::Unsatisfiable;
    };
    if start >= total {
        return RangeSpec::Unsatisfiable;
    }
    let end = if b.is_empty() {
        total - 1
    } else {
        match b.parse::<u64>() {
            Ok(end) => end.min(total - 1),
            Err(_) => return RangeSpec::Unsatisfiable,
        }
    };
    if end < start {
        return RangeSpec::Unsatisfiable;
    }
    RangeSpec::Bytes(start, end)
}

/// 按扩展名返回背景资源的 MIME 类型。支持静态图片、动图（GIF/APNG/动态 WebP）
/// 与视频（MP4/WebM/MKV）；未知扩展名回退 `application/octet-stream`。
fn background_content_type(name: &str) -> &'static str {
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "apng" => "image/apng",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "ogv" | "ogg" => "video/ogg",
        "mov" => "video/quicktime",
        _ => "application/octet-stream",
    }
}

async fn ping_download_sources() -> ApiResult<Json<Vec<DownloadSourcePing>>> {
    // 并行 ping 全部源（join_all 保序），总耗时 = 最慢单源 ≤ PING_TIMEOUT
    let pings =
        futures::future::join_all(DOWNLOAD_SOURCES.iter().map(|(_, _, url)| ping_head(url))).await;
    let mut results = Vec::with_capacity(DOWNLOAD_SOURCES.len());
    for ((id, name, url), (lat, ok)) in DOWNLOAD_SOURCES.iter().zip(pings) {
        results.push(DownloadSourcePing {
            id: *id,
            name: (*name).to_string(),
            url: (*url).to_string(),
            latency: lat,
            ok,
        });
    }
    Ok(Json(results))
}

async fn ping_mod_sources() -> ApiResult<Json<Vec<ModSourcePing>>> {
    let pings =
        futures::future::join_all(MOD_SOURCES.iter().map(|(_, _, url)| ping_get_fast(url))).await;
    let mut results = Vec::with_capacity(MOD_SOURCES.len());
    for ((id, name, url), (ok, lat)) in MOD_SOURCES.iter().zip(pings) {
        results.push(ModSourcePing {
            id: *id,
            name: (*name).to_string(),
            url: (*url).to_string(),
            ok,
            latency: lat,
            can_connect: ok,
        });
    }
    Ok(Json(results))
}

/// 镜像源探测：按 [`FILE_MIRROR_PING_URLS`] 的实际下载顺序逐个 HEAD，取第一个
/// 可用节点的延迟（与 rewrite_file_cdn 的首节点语义一致）。**从链路起点计时**：
/// 实际下载也要先等前置节点超时才轮到后续节点，只报末节点的 RTT 会高估镜像源。
async fn probe_mirror_source() -> (i64, bool) {
    let sw = Instant::now();
    for u in FILE_MIRROR_PING_URLS {
        let (_, ok) = ping_head(u).await;
        if ok {
            return (sw.elapsed().as_millis() as i64, true);
        }
    }
    (-1, false)
}

async fn ping_file_download_sources() -> ApiResult<Json<Vec<DownloadSourcePing>>> {
    // 两组探测互不依赖，同时启动（串行时官方源超时会拖慢镜像源的启动）。
    let (official, mirror) =
        futures::join!(ping_head(FILE_OFFICIAL_PING_URL), probe_mirror_source());
    let mut results = Vec::with_capacity(FILE_DOWNLOAD_SOURCES.len());
    for (id, name, url) in FILE_DOWNLOAD_SOURCES {
        let (lat, ok) = if *id == 1 { mirror } else { official };
        results.push(DownloadSourcePing {
            id: *id,
            name: (*name).to_string(),
            url: (*url).to_string(),
            latency: lat,
            ok,
        });
    }
    Ok(Json(results))
}

fn backgrounds_dir() -> std::path::PathBuf {
    settings::resolve_base_dir().join("QML").join("backgrounds")
}

/// 系统字体列表缓存（fontdb 首次扫描系统字体目录较慢，进程内缓存一次）。
fn system_fonts() -> &'static Vec<String> {
    static FONTS: OnceLock<Vec<String>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut families: Vec<String> = db
            .faces()
            .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
            .collect();
        families.sort();
        families.dedup();
        families
    })
}

/// GET /api/settings/fonts — 系统已安装字体家族名（去重、排序），供外观设置选择。
async fn list_system_fonts() -> ApiResult<Json<Vec<String>>> {
    Ok(Json(system_fonts().clone()))
}

async fn ping_head(url: &str) -> (i64, bool) {
    let sw = Instant::now();
    match ping_client().head(url).send().await {
        Ok(resp) => (sw.elapsed().as_millis() as i64, resp.status().is_success()),
        Err(_) => (-1, false),
    }
}

async fn ping_get_fast(url: &str) -> (bool, i64) {
    let sw = Instant::now();
    match ping_client().get(url).send().await {
        Ok(resp) => (resp.status().is_success(), sw.elapsed().as_millis() as i64),
        Err(_) => (false, -1),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClearCurseForgeCacheResponse {
    deleted: usize,
}

async fn clear_curseforge_cache(
    State(state): State<SharedState>,
) -> ApiResult<Json<ClearCurseForgeCacheResponse>> {
    let deleted = state.curseforge_fetch.clear_cache();
    Ok(Json(ClearCurseForgeCacheResponse { deleted }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClearNeoForgeCacheResponse {
    deleted: usize,
}

/// 清理 NeoForge 版本缓存（%TEMP%/NeoForgeVersionCache/ 下所有 .json 文件）。
async fn clear_neoforge_cache() -> ApiResult<Json<ClearNeoForgeCacheResponse>> {
    let cache_dir = std::env::temp_dir().join("NeoForgeVersionCache");
    let deleted = delete_files_in_dir(&cache_dir, "json");
    Ok(Json(ClearNeoForgeCacheResponse { deleted }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClearCacheResponse {
    deleted: usize,
}

/// 递归统计并删除目录下指定扩展名的文件；目录不存在返回 0。
fn delete_files_in_dir(dir: &std::path::Path, ext: &str) -> usize {
    let mut deleted = 0usize;
    if dir.is_dir() {
        if let Ok(entries) = walk_dir_files(dir) {
            for path in entries {
                if path.extension().and_then(|e| e.to_str()) == Some(ext)
                    && std::fs::remove_file(&path).is_ok()
                {
                    deleted += 1;
                }
            }
        }
    }
    deleted
}

/// 递归删除目录下全部文件（含子目录内），返回删除数量。
fn delete_all_files_in_dir(dir: &std::path::Path) -> usize {
    let mut deleted = 0usize;
    if dir.is_dir() {
        if let Ok(entries) = walk_dir_files(dir) {
            for path in entries {
                if std::fs::remove_file(&path).is_ok() {
                    deleted += 1;
                }
            }
        }
    }
    deleted
}

/// 递归收集目录下的所有文件路径（不进入无法读取的子目录）。
fn walk_dir_files(dir: &std::path::Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d)?.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    Ok(out)
}

/// POST /api/settings/clear-cache — 清理 Forge 版本列表 HTML 缓存
/// （%TEMP%/ForgeVersionCache/，core `get_cache_file_path` 落盘位置）。
async fn clear_cache_files() -> ApiResult<Json<ClearCacheResponse>> {
    let cache_dir = std::env::temp_dir().join("ForgeVersionCache");
    let deleted = delete_files_in_dir(&cache_dir, "html");
    Ok(Json(ClearCacheResponse { deleted }))
}

/// POST /api/settings/clear-ftb-cache — 清理 FTB 整合包市场缓存
/// （{BaseDir}/QML/cache/ftb/ftb_cache.json，core FtbBase 落盘位置）。
async fn clear_ftb_cache(State(state): State<SharedState>) -> ApiResult<Json<ClearCacheResponse>> {
    let cache_dir = state.data_dir.join("QML").join("cache").join("ftb");
    let deleted = delete_files_in_dir(&cache_dir, "json");
    Ok(Json(ClearCacheResponse { deleted }))
}

/// POST /api/settings/clear-mods-list-cache — 清理所有实例的模组列表缓存
/// （{BaseDir}/QML/mods-cache/*.json，6h TTL）。
async fn clear_mods_list_cache(
    State(state): State<SharedState>,
) -> ApiResult<Json<ClearCacheResponse>> {
    let cache_dir = state.data_dir.join("QML").join("mods-cache");
    let deleted = delete_files_in_dir(&cache_dir, "json");
    Ok(Json(ClearCacheResponse { deleted }))
}

/// POST /api/settings/clear-mod-updates-cache — 清理所有实例的模组更新检查缓存
/// （{BaseDir}/QML/mods-update-cache/*.json，6h TTL）。
async fn clear_mod_updates_cache(
    State(state): State<SharedState>,
) -> ApiResult<Json<ClearCacheResponse>> {
    let cache_dir = state.data_dir.join("QML").join("mods-update-cache");
    let deleted = delete_files_in_dir(&cache_dir, "json");
    Ok(Json(ClearCacheResponse { deleted }))
}

/// POST /api/settings/clear-modpack-temp — 清理整合包导入临时文件
/// （{BaseDir}/temp/ 下 modpack-uploads / multimc-imports / technic-imports 及超期残留）。
async fn clear_modpack_temp(
    State(state): State<SharedState>,
) -> ApiResult<Json<ClearCacheResponse>> {
    let temp_dir = state.data_dir.join("temp");
    let mut deleted = delete_all_files_in_dir(&temp_dir.join("modpack-uploads"));
    deleted += delete_all_files_in_dir(&temp_dir.join("multimc-imports"));
    deleted += delete_all_files_in_dir(&temp_dir.join("technic-imports"));
    Ok(Json(ClearCacheResponse { deleted }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CacheDirStats {
    files: u64,
    bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CacheStatsResponse {
    forge_versions: CacheDirStats,
    neoforge: CacheDirStats,
    ftb: CacheDirStats,
    mods_list: CacheDirStats,
    mod_updates: CacheDirStats,
    modpack_temp: CacheDirStats,
}

/// 递归统计目录下指定扩展名文件的数量与总大小（字节）；目录不存在返回 0。
fn stat_files_in_dir(dir: &std::path::Path, ext: &str) -> CacheDirStats {
    let mut stats = CacheDirStats { files: 0, bytes: 0 };
    if dir.is_dir() {
        if let Ok(entries) = walk_dir_files(dir) {
            for path in entries {
                if path.extension().and_then(|e| e.to_str()) == Some(ext) {
                    if let Ok(meta) = std::fs::metadata(&path) {
                        stats.files += 1;
                        stats.bytes += meta.len();
                    }
                }
            }
        }
    }
    stats
}

/// 递归统计目录下全部文件的数量与总大小（字节）；目录不存在返回 0。
fn stat_all_files_in_dir(dir: &std::path::Path) -> CacheDirStats {
    let mut stats = CacheDirStats { files: 0, bytes: 0 };
    if dir.is_dir() {
        if let Ok(entries) = walk_dir_files(dir) {
            for path in entries {
                if let Ok(meta) = std::fs::metadata(&path) {
                    stats.files += 1;
                    stats.bytes += meta.len();
                }
            }
        }
    }
    stats
}

/// GET /api/settings/cache-stats — 各磁盘缓存的文件数与总大小（字节），
/// 与各 clear-* 端点的清理范围一一对应。
async fn cache_stats(State(state): State<SharedState>) -> ApiResult<Json<CacheStatsResponse>> {
    let temp = std::env::temp_dir();
    let uploads = stat_all_files_in_dir(&state.data_dir.join("temp").join("modpack-uploads"));
    let imports = stat_all_files_in_dir(&state.data_dir.join("temp").join("multimc-imports"));
    let technic = stat_all_files_in_dir(&state.data_dir.join("temp").join("technic-imports"));
    Ok(Json(CacheStatsResponse {
        forge_versions: stat_files_in_dir(&temp.join("ForgeVersionCache"), "html"),
        neoforge: stat_files_in_dir(&temp.join("NeoForgeVersionCache"), "json"),
        ftb: stat_files_in_dir(
            &state.data_dir.join("QML").join("cache").join("ftb"),
            "json",
        ),
        mods_list: stat_files_in_dir(&state.data_dir.join("QML").join("mods-cache"), "json"),
        mod_updates: stat_files_in_dir(
            &state.data_dir.join("QML").join("mods-update-cache"),
            "json",
        ),
        modpack_temp: CacheDirStats {
            files: uploads.files + imports.files + technic.files,
            bytes: uploads.bytes + imports.bytes + technic.bytes,
        },
    }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProcessResourceUsageResponse {
    pid: i32,
    cpu_usage: f32,
    memory_usage: u64,
    memory_usage_mb: f64,
}

/// 获取指定进程的资源使用情况（CPU/内存）。
/// 用于运行中游戏的实时监控。
async fn get_process_resource_usage(
    AxumPath(pid): AxumPath<i32>,
) -> ApiResult<Json<ProcessResourceUsageResponse>> {
    if pid <= 0 {
        return Err(ApiError::bad_request(
            "INVALID_PID",
            "PID must be a positive integer",
        ));
    }

    let mut sys = sysinfo::System::new();
    let syspid = sysinfo::Pid::from_u32(pid as u32);

    // 进程 CPU 使用率是两次采样间的差值：先刷新建立基线，等待最小采样间隔后
    // 再次刷新，`cpu_usage()` 才有效（单次刷新恒为 0）。
    sys.refresh_process(syspid);
    tokio::time::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL).await;
    sys.refresh_process(syspid);

    let process = sys.process(syspid).ok_or_else(|| {
        ApiError::not_found(
            "PROCESS_NOT_FOUND",
            format!("Process with PID {} not found", pid),
        )
    })?;

    // sysinfo 返回 0~100*ncpu（多核合计），归一化为整体占用百分比 0~100。
    let cpu_usage = (process.cpu_usage() / sys.cpus().len().max(1) as f32).clamp(0.0, 100.0);
    let memory_usage = process.memory(); // 字节

    Ok(Json(ProcessResourceUsageResponse {
        pid,
        cpu_usage,
        memory_usage,
        memory_usage_mb: memory_usage as f64 / (1024.0 * 1024.0),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_and_delete_count_files_recursively() {
        let dir = std::env::temp_dir().join(format!("qml-cache-stats-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("nested");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.join("a.json"), "12345").unwrap();
        std::fs::write(sub.join("b.json"), "1234567890").unwrap();
        std::fs::write(sub.join("c.txt"), "ignored").unwrap();

        let s = stat_files_in_dir(&dir, "json");
        assert_eq!(s.files, 2);
        assert_eq!(s.bytes, 15);

        let all = stat_all_files_in_dir(&dir);
        assert_eq!(all.files, 3);
        assert_eq!(all.bytes, 22);

        assert_eq!(delete_files_in_dir(&dir, "json"), 2);
        assert_eq!(delete_all_files_in_dir(&dir), 1);
        assert!(stat_all_files_in_dir(&dir).files == 0);
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(stat_files_in_dir(&dir.join("nonexistent"), "json").files, 0);
    }

    #[test]
    fn ensure_dir_for_open_skips_missing_parent() {
        let root =
            std::env::temp_dir().join(format!("qml-open-folder-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let target = root.join("versions").join("GTNH").join("mods");

        std::fs::create_dir_all(root.join("versions").join("GTNH")).unwrap();
        ensure_dir_for_open(&target).unwrap();
        assert!(target.is_dir());

        std::fs::remove_dir_all(&root).unwrap();
        assert!(ensure_dir_for_open(&target).is_err());
        assert!(!root.exists(), "missing parent must not be recreated");
    }

    #[test]
    fn background_content_type_serves_video_for_mkv() {
        assert_eq!(background_content_type("a.mp4"), "video/mp4");
        // mkv 回退 octet-stream 时前端按图片渲染，视频永远加载不出来
        assert_eq!(background_content_type("A.MKV"), "video/x-matroska");
        assert_eq!(background_content_type("a.png"), "image/png");
    }

    #[test]
    fn parse_range_handles_open_closed_suffix_and_invalid() {
        assert_eq!(parse_range("bytes=0-", 100), RangeSpec::Bytes(0, 99));
        assert_eq!(parse_range("bytes=10-19", 100), RangeSpec::Bytes(10, 19));
        assert_eq!(parse_range("bytes=90-200", 100), RangeSpec::Bytes(90, 99));
        assert_eq!(parse_range("bytes=-10", 100), RangeSpec::Bytes(90, 99));
        // 单位大小写不敏感（RFC 7233 的 range-unit 是大小写不敏感的 token）
        assert_eq!(parse_range("Bytes=10-19", 100), RangeSpec::Bytes(10, 19));
        // 不认识的单位：忽略整个 Range 头，交给调用方回 200
        assert_eq!(parse_range("items=0-1", 100), RangeSpec::Ignore);
        assert_eq!(parse_range("bytes", 100), RangeSpec::Ignore);
        // 多段：只支持单段，整体忽略（首段越界但后面可满足时不能误判 416）
        assert_eq!(parse_range("bytes=100-199,0-1", 100), RangeSpec::Ignore);
        assert_eq!(parse_range("bytes=0-1,5-9", 100), RangeSpec::Ignore);
        // 语法错误 / 越界：416
        assert_eq!(parse_range("bytes=-0", 100), RangeSpec::Unsatisfiable);
        assert_eq!(parse_range("bytes=100-", 100), RangeSpec::Unsatisfiable);
        assert_eq!(parse_range("bytes=9-1", 100), RangeSpec::Unsatisfiable);
        assert_eq!(parse_range("bytes=abc", 100), RangeSpec::Unsatisfiable);
        assert_eq!(parse_range("bytes=0-", 0), RangeSpec::Unsatisfiable);
    }
}
