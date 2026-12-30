// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Instance endpoints.
//!
//! Provides game-instance CRUD, default-instance management, mod loader
//! enumeration and the launch/install flow (progress, pause/resume/cancel).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use qomicex_core::core::GameCore;
use qomicex_core::models::auth::{AuthMode, AuthOptions};
use qomicex_core::models::installer::ModLoaderType;
use qomicex_core::models::java::JavaSearchMode;
use qomicex_core::models::launch::{JavaOptions, LaunchOptions};
use qomicex_core::util::command_line::split_command_line;
use qomicex_downloader::{DownloadEvent, DownloadTask, TaskId, TaskState};

use crate::endpoints::java;
use crate::endpoints::loader::LoaderVersionInfo;
use crate::error::{ApiError, ApiResult};
use crate::services::auto_memory;
use crate::services::install_service::InstallRequestData;
use crate::services::install_tracker::InstallProgress;
use crate::services::instance::GameInstance;
use crate::services::instance_config;
use crate::services::instance_group::InstanceGroup;
use crate::services::launch_tracker::LaunchProgress;
use crate::state::SharedState;
use crate::util::pcl_icon::{base64_decode, normalize_icon_data_uri, resolve_pcl_icon};

// =====================================================================
// DTO
// =====================================================================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateInstanceRequest {
    name: String,
    game_version: String,
    #[serde(default)]
    loader: Option<String>,
    #[serde(default)]
    loader_version: Option<String>,
    #[serde(default)]
    java_path: Option<String>,
    #[serde(default)]
    max_memory: Option<i32>,
    #[serde(default)]
    memory_mode: Option<String>,
    #[serde(default)]
    memory_expert_mode: Option<bool>,
    #[serde(default)]
    gc: Option<String>,
    #[serde(default)]
    game_dir: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    icon_data: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInstanceRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    game_version: Option<String>,
    #[serde(default)]
    loader: Option<String>,
    #[serde(default)]
    loader_version: Option<String>,
    /// 缺失=不修改；null=清除；字符串=设置。下同。
    #[serde(default, deserialize_with = "deserialize_double_option")]
    java_path: Option<Option<String>>,
    #[serde(default)]
    max_memory: Option<i32>,
    /// 缺失=不修改；null=恢复默认 auto；"auto"/"custom"=设置。
    #[serde(default, deserialize_with = "deserialize_double_option")]
    memory_mode: Option<Option<String>>,
    /// 缺失=不修改；null=关闭；bool=设置。
    #[serde(default, deserialize_with = "deserialize_double_option")]
    memory_expert_mode: Option<Option<bool>>,
    /// 缺失=不修改；null/空白=恢复 auto；"g1"/"zgc"/...=设置。
    #[serde(default, deserialize_with = "deserialize_double_option")]
    gc: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    jvm_args: Option<Option<String>>,
    #[serde(default)]
    is_hidden: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    version_isolation: Option<Option<bool>>,
    #[serde(default)]
    skip_integrity_check: Option<bool>,
    /// 缺失=不修改；null=跟随全局；字符串=设置。
    #[serde(default, deserialize_with = "deserialize_double_option")]
    game_window_mode: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    game_window_width: Option<Option<i32>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    game_window_height: Option<Option<i32>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    process_priority: Option<Option<String>>,
    /// 缺失=不修改；null/空白=跟随全局；安全渲染器 id=覆盖。
    #[serde(default, deserialize_with = "deserialize_double_option")]
    android_renderer: Option<Option<String>>,
    /// 缺失=不修改；null=跟随全局；25-100=实例缩放。
    #[serde(default, deserialize_with = "deserialize_double_option")]
    android_resolution_scale: Option<Option<i32>>,
    /// 缺失=不修改；null=跟随全局；0=不限/10-260=上限。
    #[serde(default, deserialize_with = "deserialize_double_option")]
    android_max_frame_rate: Option<Option<i32>>,
    #[serde(default)]
    custom_group_ids: Option<Vec<String>>,
    /// 用户自定义备注：缺失=不修改；null=清除；Some(Some(v))=设置。
    #[serde(default, deserialize_with = "deserialize_double_option")]
    remark: Option<Option<String>>,
    /// 内置图标名：缺失=不修改；null=回到图片/加载器默认；字符串=设置。
    #[serde(default, deserialize_with = "deserialize_double_option")]
    icon: Option<Option<String>>,
    /// 图片图标（data URI）：缺失=不修改；null=清除；字符串=设置。
    #[serde(default, deserialize_with = "deserialize_double_option")]
    icon_data: Option<Option<String>>,
}

/// 区分「字段缺失」与「显式 null」。
///
/// `Option<Option<T>>` 默认反序列化会把 JSON null 当成外层 None，清空请求
/// 会被静默忽略（重置某一项失败，界面却显示已重置）。
fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// 空白字符串按「清除」处理，避免独立配置回退到旧值。
fn normalize_optional_text(value: String) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// 实例内存模式：空白/null 恢复默认 auto；只接受 auto/custom。
fn normalize_memory_mode(value: Option<String>) -> ApiResult<Option<String>> {
    match value.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some("auto") => Ok(Some("auto".to_string())),
        Some("custom") => Ok(Some("custom".to_string())),
        Some(_) => Err(ApiError::bad_request(
            "INSTANCE_MEMORY_MODE_INVALID",
            "memoryMode must be auto or custom",
        )),
    }
}

/// 实例垃圾回收器：空白/null 恢复默认 auto；只接受已知枚举值。
fn normalize_gc(value: Option<String>) -> ApiResult<Option<String>> {
    match value.as_deref().map(str::trim) {
        None | Some("") | Some("auto") => Ok(None),
        Some(v @ ("g1" | "zgc" | "parallel" | "serial" | "cms")) => Ok(Some(v.to_string())),
        Some(_) => Err(ApiError::bad_request(
            "INSTANCE_GC_INVALID",
            "gc must be auto, g1, zgc, parallel, serial or cms",
        )),
    }
}

fn normalize_android_renderer(value: Option<String>) -> ApiResult<Option<String>> {
    match value.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(_) => crate::services::renderers::normalize_renderer_id(value.as_deref())
            .map(Some)
            .ok_or_else(|| {
                ApiError::bad_request(
                    "INSTANCE_ANDROID_RENDERER_INVALID",
                    "androidRenderer contains invalid characters",
                )
            }),
    }
}

fn record_explicit_clear(cleared: &mut Vec<String>, key: &str) {
    if !cleared.iter().any(|k| k == key) {
        cleared.push(key.to_string());
    }
}

/// 图片图标体积上限。PNG 会由 `pcl_icon` 缩到 128px，入口上限用于挡住
/// 解不出图的坏 data URI，避免把 `instances.json` 撑大。
const MAX_ICON_DATA_LEN: usize = 512 * 1024;

/// 自定义图片的源图最大边长。`pcl_icon` 允许 4096px，但一个 4096×4096 的
/// PNG 解码要 ~64 MiB；自定义图标最终只有 128px，没有必要放开。
const MAX_ICON_EDGE: u32 = 1024;

/// 与前端 `ICON_NAMES` 对应的打包图标（`public/instances-icons/*.png`）。
/// 只校验语法会让「语法安全但资源不存在」的名字落库，界面显示破图。
const BUILTIN_ICONS: &[&str] = &[
    "Grass",
    "GrassPath",
    "CobbleStone",
    "GoldBlock",
    "RedstoneBlock",
    "RedstoneLampOn",
    "RedstoneLampOff",
    "CommandBlock",
    "Anvil",
    "Egg",
    "Fabric",
    "Quilt",
    "NeoForge",
    "OptiFabric",
    "LabyMod",
    "Cleanroom",
    "TNT",
];

/// 内置图标名：只允许字母数字/`_`/`-`（允许尾部 `.png`），且必须是打包图标。
/// 名称会被拼进 `/instances-icons/{name}.png`，必须挡住分隔符与 `..`。
fn normalize_icon_name(value: &str) -> ApiResult<String> {
    let name = value.trim().trim_end_matches(".png");
    if name.is_empty()
        || name.len() > 32
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        || !BUILTIN_ICONS.contains(&name)
    {
        return Err(ApiError::bad_request(
            "INSTANCE_ICON_INVALID",
            "icon must be a builtin icon name",
        ));
    }
    Ok(name.to_string())
}

fn icon_data_invalid() -> ApiError {
    ApiError::bad_request(
        "INSTANCE_ICON_INVALID",
        "iconData must be a PNG data URI of at most 1024x1024",
    )
}

/// 只解一帧、不保留像素：`normalize_icon_data_uri` 解码失败会把输入原样透传，
/// 只查头部挡不住「只有 IHDR 的截断文件」，落库后前端渲染成破图。
/// 尺寸已在调用前限制到 ≤1024，缓冲最多约 4 MiB。
fn png_decodes(bytes: &[u8]) -> bool {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let Ok(mut reader) = decoder.read_info() else {
        return false;
    };
    let mut buf = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut buf).is_ok()
}

/// 只收 PNG：前端 canvas 固定输出 PNG，PCL/整合包图标也是 PNG；
/// 其它格式没有现成的解码尺寸检查，原样存储会让 webview 解码超大位图。
fn normalize_icon_data(value: &str) -> ApiResult<String> {
    let value = value.trim();
    let Some(rest) = value.strip_prefix("data:image/png;base64,") else {
        return Err(icon_data_invalid());
    };
    let Some(bytes) = base64_decode(rest) else {
        return Err(icon_data_invalid());
    };
    // PNG 签名 + IHDR：先按头部拒掉超大图，再真正解一帧确认数据完整。
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return Err(icon_data_invalid());
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width == 0 || height == 0 || width > MAX_ICON_EDGE || height > MAX_ICON_EDGE {
        return Err(icon_data_invalid());
    }
    if !png_decodes(&bytes) {
        return Err(icon_data_invalid());
    }
    let normalized = normalize_icon_data_uri(value);
    if normalized.len() > MAX_ICON_DATA_LEN {
        return Err(icon_data_invalid());
    }
    Ok(normalized)
}

/// 实例新建/更新/删除会改本机记录与磁盘：挡掉外部网页的跨站请求，
/// 与日志导出等端点同口径（Tauri/本地 dev 请求不带 Origin 或为本机来源）。
fn reject_foreign_origin(headers: &axum::http::HeaderMap) -> ApiResult<()> {
    if let Some(origin) = headers
        .get(axum::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok())
    {
        if !crate::util::origin::is_local_origin(origin) {
            return Err(ApiError::forbidden(
                "INSTANCE_ORIGIN_REJECTED",
                "该操作仅允许在启动器内调用",
            ));
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MessageResponse {
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MemoryRecommendationDto {
    recommended_mb: i32,
    mod_count: usize,
    modpack: bool,
    /// 当前配置下的安全边界（MiB），供前端滑杆上限使用。
    ceiling_mb: i32,
    /// 版本 JSON 链声明的 Java 大版本（GC 选项按它过滤）。
    java_major_version: i32,
    /// 该 Java 版本可选的 GC（含 "auto"）。
    supported_gcs: Vec<&'static str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoadersQuery {
    game_version: Option<String>,
    r#type: Option<String>,
}

/// POST /api/instance/{id}/install body (source: InstallerRequest).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
struct InstallerRequest {
    #[serde(default)]
    download_threads: Option<i32>,
    #[serde(default)]
    download_source_id: Option<i32>,
    #[serde(default)]
    loader: Option<String>,
    #[serde(default)]
    loader_version: Option<String>,
    #[serde(default)]
    addons: Option<Vec<String>>,
    #[serde(default)]
    version_isolation: Option<bool>,
    #[serde(default)]
    optifine_version: Option<String>,
}

/// POST /api/instance/sync-scan body：前端扫描结果。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncScanRequest {
    game_dir: String,
    versions: Vec<SyncScanVersion>,
}

/// 前端扫描的版本条目。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncScanVersion {
    name: String,
    /// 版本目录名（= 实例记录的身份键）。前端从 `ScannedVersion.dirName` 回传；
    /// 旧前端缺失时回退 `name`（旧行为，issue #244 修复点）。
    #[serde(default)]
    dir_name: Option<String>,
    game_version: String,
    #[serde(default)]
    loader: Option<String>,
    #[serde(default)]
    loader_version: Option<String>,
    #[serde(default)]
    icon_data: Option<String>,
    #[serde(default)]
    modpack_name: Option<String>,
    #[serde(default)]
    modpack_version: Option<String>,
    #[serde(default)]
    modpack_author: Option<String>,
    #[serde(default)]
    modpack_summary: Option<String>,
}

/// POST /api/instance/{id}/launch body (source: LaunchInstanceRequest).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LaunchInstanceRequest {
    #[serde(default)]
    join_server: Option<String>,
    #[serde(default)]
    join_world: Option<String>,
    #[serde(default)]
    account_uuid: Option<String>,
    /// 前端按窗口预设换算后的像素宽高；`window_fullscreen` 优先。
    #[serde(default)]
    window_width: Option<i32>,
    #[serde(default)]
    window_height: Option<i32>,
    #[serde(default)]
    window_fullscreen: Option<bool>,
    /// 前端解析后的界面语言（「跟随系统」已落成具体语言）；缺省回退 settings.language。
    #[serde(default)]
    language: Option<String>,
}

/// POST /api/instance/{id}/launch response (source: LaunchResultDto).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LaunchResultDto {
    success: bool,
    process_id: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stage: Option<String>,
}

// =====================================================================
// Router
// =====================================================================

/// `/instance/sync-scan` 的请求体上限。
///
/// 请求体会把当前 gameDir 下全部实例的 `iconData`（base64 data URI）回传：
/// axum 对 `Json` 提取器的默认上限只有 2MB，实测 73 个实例 + 512x512 图标就是
/// 11.7MB，直接 413 —— 而前端 `catch {}` 会把它吞掉，表现为实例分组/元数据
/// 静默不更新。图标已在 `util::pcl_icon` 缩到 128px（约 34KB base64/个），
/// 取 64MB 覆盖数百个实例的情况，同时保留对异常大请求的防护。
const SYNC_SCAN_MAX_BYTES: usize = 64 * 1024 * 1024;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/instance", get(list_instances).post(create_instance))
        .route("/instance/running", get(list_running_instances))
        .route("/instance/default", get(get_default))
        .route("/instance/loaders", get(list_loaders))
        .route(
            "/instance/{id}/default",
            put(set_default).delete(clear_default),
        )
        .route(
            "/instance/{id}",
            get(get_instance)
                .put(update_instance)
                .delete(delete_instance),
        )
        .route("/instance/{id}/launch", post(launch_instance))
        .route("/instance/{id}/launch/progress", get(launch_progress))
        .route("/instance/{id}/launch/cancel", post(launch_cancel))
        .route(
            "/instance/{id}/memory-recommendation",
            get(memory_recommendation),
        )
        .route(
            "/instance/{id}/export-diagnostics",
            post(export_diagnostics),
        )
        .route("/instance/{id}/install", post(install_instance))
        .route("/instance/{id}/install/progress", get(install_progress))
        .route("/instance/{id}/install/pause", post(install_pause))
        .route("/instance/{id}/install/resume", post(install_resume))
        .route("/instance/{id}/install/cancel", post(install_cancel))
        // 资源完整性：校验（只读）+ 补全（后台任务，进度走 install tracker）。
        // 三个路由此前缺失，前端调用一律 404（issue #138）。
        .route("/instance/{id}/verify-resources", get(verify_resources))
        .route("/instance/{id}/repair-resources", post(repair_resources))
        .route("/instance/{id}/repair", post(repair_instance))
        // 实例扫描同步。请求体会把全部实例的 iconData（base64 data URI）回传，
        // 默认 2MB 的 axum body 上限在几十个实例时就爆（413），必须显式放大。
        .route(
            "/instance/sync-scan",
            post(sync_scan).route_layer(DefaultBodyLimit::max(SYNC_SCAN_MAX_BYTES)),
        )
        // 实例自定义分组
        .route("/instance-groups", get(list_groups).post(create_group))
        .route(
            "/instance-groups/{id}",
            put(update_group).delete(delete_group),
        )
}

// =====================================================================
// Handlers
// =====================================================================

fn enrich_instance_icon(inst: &mut GameInstance) {
    if inst.icon_data.is_none() {
        let game_root = if Path::new(&inst.game_dir).is_absolute() {
            PathBuf::from(&inst.game_dir)
        } else {
            crate::settings::resolve_base_dir().join(&inst.game_dir)
        };
        let version_dir = game_root.join("versions").join(&inst.name);
        if let Some(data) = resolve_pcl_icon(&version_dir) {
            inst.icon_data = Some(data);
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RunningInstanceDto {
    instance_id: String,
    name: String,
    started_at: i64,
    process_id: i32,
    stage: String,
}

/// GET /instance/running: 当前运行中的实例与未终结的启动任务
/// （供前端退出警告/恢复后接管与计时使用）。
async fn list_running_instances(
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<RunningInstanceDto>>> {
    let snapshot = state.launch_tracker.resume_snapshot();
    let name_of = |id: &str| {
        state
            .instance
            .get_by_id(id)
            .map(|i| i.name)
            .unwrap_or_else(|| id.to_string())
    };
    let mut items: Vec<RunningInstanceDto> = snapshot
        .running
        .into_iter()
        .map(|(id, ps)| RunningInstanceDto {
            name: name_of(&id),
            instance_id: id,
            started_at: ps.started_at.timestamp_millis(),
            process_id: ps.process_id,
            stage: "running".to_string(),
        })
        .collect();
    for (id, p) in snapshot.pending {
        items.push(RunningInstanceDto {
            name: name_of(&id),
            instance_id: id,
            started_at: 0,
            process_id: 0,
            stage: p.stage,
        });
    }
    Ok(Json(items))
}

/// GET /instance: list all instances.
async fn list_instances(State(state): State<SharedState>) -> ApiResult<Json<Vec<GameInstance>>> {
    // 以磁盘实际目录为主：过滤掉残留（下载失败/已删除文件但 JSON 未清理）的实例
    let mut instances = state.instance.list_existing();
    for inst in &mut instances {
        enrich_instance_icon(inst);
    }
    Ok(Json(instances))
}

/// POST /instance/sync-scan: 更新扫描缓存并返回同步后的实例列表。
async fn sync_scan(
    State(state): State<SharedState>,
    Json(req): Json<SyncScanRequest>,
) -> ApiResult<Json<Vec<GameInstance>>> {
    // 将前端扫描结果转换为 ScannedVersionInfo
    let scanned: Vec<crate::services::instance::ScannedVersionInfo> = req
        .versions
        .into_iter()
        .map(|v| crate::services::instance::ScannedVersionInfo {
            name: v.name,
            dir_name: v.dir_name,
            game_version: v.game_version,
            game_dir: req.game_dir.clone(),
            loader: v.loader,
            loader_version: v.loader_version,
            icon_data: v.icon_data,
            modpack_name: v.modpack_name,
            modpack_version: v.modpack_version,
            modpack_author: v.modpack_author,
            modpack_summary: v.modpack_summary,
        })
        .collect();

    // 更新扫描缓存
    state.instance.update_scan_cache(&req.game_dir, scanned);

    // 返回同步后的实例列表
    let mut instances = state.instance.list_existing();
    for inst in &mut instances {
        enrich_instance_icon(inst);
    }
    Ok(Json(instances))
}

/// GET /instance/default: return the default instance or 204 if unset.
async fn get_default(State(state): State<SharedState>) -> ApiResult<Response> {
    let Some(id) = state.instance.get_default_id() else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    match state.instance.get_by_id(&id) {
        Some(mut inst) => {
            enrich_instance_icon(&mut inst);
            Ok(Json(inst).into_response())
        }
        None => Ok(StatusCode::NO_CONTENT.into_response()),
    }
}

/// PUT /instance/{id}/default: set the default instance.
async fn set_default(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Response> {
    state.instance.set_default_id(&id);
    match state.instance.get_by_id(&id) {
        Some(mut inst) => {
            enrich_instance_icon(&mut inst);
            Ok(Json(inst).into_response())
        }
        None => Ok(StatusCode::NO_CONTENT.into_response()),
    }
}

/// DELETE /instance/{id}/default: clear the default instance.
async fn clear_default(
    AxumPath(_id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<StatusCode> {
    state.instance.clear_default_id();
    Ok(StatusCode::NO_CONTENT)
}

/// 从创建请求构造实例；图标字段与更新接口复用同一套白名单/PNG 校验。
fn build_instance(req: CreateInstanceRequest) -> ApiResult<GameInstance> {
    let icon = req.icon.as_deref().map(normalize_icon_name).transpose()?;
    let icon_data = req
        .icon_data
        .as_deref()
        .map(normalize_icon_data)
        .transpose()?;
    Ok(GameInstance {
        id: short_id(),
        name: req.name,
        game_version: req.game_version,
        loader: req.loader,
        loader_version: req.loader_version,
        java_path: req.java_path,
        max_memory: req.max_memory.unwrap_or(4096),
        memory_mode: normalize_memory_mode(req.memory_mode)?,
        memory_expert_mode: req.memory_expert_mode,
        gc: normalize_gc(req.gc)?,
        // Android 的 HOME 常为 `/`，字面量 `.minecraft` 经 home 展开会落到不可写路径。
        #[cfg(target_os = "android")]
        game_dir: req
            .game_dir
            .unwrap_or_else(crate::settings::default_game_dir),
        #[cfg(not(target_os = "android"))]
        game_dir: req.game_dir.unwrap_or_else(|| ".minecraft".to_string()),
        icon,
        icon_data,
        ..Default::default()
    })
}

/// POST /instance: create a new instance.
async fn create_instance(
    headers: axum::http::HeaderMap,
    State(state): State<SharedState>,
    Json(req): Json<CreateInstanceRequest>,
) -> ApiResult<(StatusCode, Json<GameInstance>)> {
    reject_foreign_origin(&headers)?;
    if !instance_config::is_safe_instance_name(&req.name) {
        return Err(ApiError::bad_request(
            "INSTANCE_NAME_INVALID",
            "Instance name must be a single valid directory name",
        ));
    }
    let instance = build_instance(req)?;
    let created = state
        .instance
        .create(instance)
        .map_err(|e| ApiError::bad_request("INSTANCE_CREATE_FAILED", e))?;
    Ok((StatusCode::CREATED, Json(created)))
}

/// GET /instance/{id}: return an instance by id.
async fn get_instance(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Response> {
    match state.instance.get_by_id(&id) {
        Some(mut inst) => {
            enrich_instance_icon(&mut inst);
            Ok(Json(inst).into_response())
        }
        None => Err(instance_not_found(&id)),
    }
}

/// PUT /instance/{id}: update selected fields of an instance.
async fn update_instance(
    headers: axum::http::HeaderMap,
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(req): Json<UpdateInstanceRequest>,
) -> ApiResult<Json<GameInstance>> {
    reject_foreign_origin(&headers)?;
    // name 即 VersionDirName：先同步重命名磁盘版本目录，成功才更新记录；
    // 目录被占用/目标已存在/名称非法 → 拒绝改名并返回错误（记录保持原名不变）。
    let new_name = req.name.as_deref().map(str::trim);
    // 先校验 memoryMode：非法值必须在任何目录改名之前返回，否则请求失败会留下
    // 「目录已改名、记录未更新」的半完成状态。
    let memory_mode_patch = match req.memory_mode.clone() {
        Some(value) => Some(normalize_memory_mode(value)?),
        None => None,
    };
    let gc_patch = match req.gc.clone() {
        Some(value) => Some(normalize_gc(value)?),
        None => None,
    };
    // 图标同样先校验：非法值不进入更新闭包，避免失败请求留下部分改动。
    let icon_patch = match req.icon.clone() {
        Some(Some(value)) => Some(Some(normalize_icon_name(&value)?)),
        Some(None) => Some(None),
        None => None,
    };
    let icon_data_patch = match req.icon_data.clone() {
        Some(Some(value)) => Some(Some(normalize_icon_data(&value)?)),
        Some(None) => Some(None),
        None => None,
    };
    let android_renderer_patch = match req.android_renderer.clone() {
        Some(value) => Some(normalize_android_renderer(value)?),
        None => None,
    };
    // 显式 null/空白重置即使旧值本来就是 None 也要记 cleared，避免接管时被旧记录补回。
    let android_renderer_explicit_clear =
        android_renderer_patch.as_ref().is_some_and(Option::is_none);
    let android_scale_explicit_clear = matches!(req.android_resolution_scale, Some(None));
    let android_fps_explicit_clear = matches!(req.android_max_frame_rate, Some(None));
    // 改名成功但后续配置/镜像写入失败时，需要把目录名还原，避免记录与磁盘错位。
    let mut renamed_from: Option<(GameInstance, String)> = None;
    if let Some(name) = new_name {
        if name.is_empty() {
            return Err(ApiError::bad_request(
                "INSTANCE_NAME_EMPTY",
                "Instance name cannot be empty",
            ));
        }
        if !instance_config::is_safe_instance_name(name) {
            return Err(ApiError::bad_request(
                "INSTANCE_NAME_INVALID",
                "Instance name must be a single valid directory name",
            ));
        }
        let Some(existing) = state.instance.get_by_id(&id) else {
            return Err(instance_not_found(&id));
        };
        if name != existing.name {
            state
                .instance
                .rename_version_dir(&existing, name)
                .map_err(|e| match e {
                    crate::services::instance::RenameFailure::TargetExists(msg)
                    | crate::services::instance::RenameFailure::InvalidName(msg) => {
                        ApiError::bad_request("INSTANCE_NAME_CONFLICT", msg)
                    }
                    crate::services::instance::RenameFailure::Io(msg) => ApiError::internal(msg),
                })?;
            renamed_from = Some((existing, name.to_string()));
        }
    }
    // 补丁在实例锁内应用到**最新**记录：并发 PUT 不会用各自读到的旧快照
    // 互相覆盖未修改的字段。
    let update_result = state.instance.update_with(&id, |existing| {
        if let Some(name) = new_name {
            existing.name = name.to_string();
        }
        if let Some(v) = req.game_version.clone() {
            existing.game_version = v;
        }
        if let Some(v) = req.loader.clone() {
            existing.loader = Some(v);
        }
        if let Some(v) = req.loader_version.clone() {
            existing.loader_version = Some(v);
        }
        if let Some(v) = req.java_path.clone() {
            existing.java_path = v.and_then(normalize_optional_text);
        }
        if let Some(v) = req.max_memory {
            existing.max_memory = v;
        }
        if let Some(v) = memory_mode_patch.clone() {
            existing.memory_mode = v;
        }
        if let Some(v) = req.memory_expert_mode {
            existing.memory_expert_mode = v;
        }
        if let Some(v) = gc_patch.clone() {
            existing.gc = v;
        }
        if let Some(v) = req.jvm_args.clone() {
            existing.jvm_args = v.and_then(normalize_optional_text);
        }
        if let Some(v) = req.is_hidden {
            existing.is_hidden = v;
        }
        if let Some(v) = req.version_isolation {
            existing.version_isolation = v;
        }
        if let Some(v) = req.skip_integrity_check {
            existing.skip_integrity_check = v;
        }
        if let Some(v) = req.game_window_mode.clone() {
            existing.game_window_mode = v.and_then(|mode| {
                crate::services::game_window::normalize_mode(Some(mode.as_str()))
                    .map(str::to_string)
            });
        }
        if let Some(v) = req.game_window_width {
            existing.game_window_width = crate::services::game_window::normalize_dimension(v);
        }
        if let Some(v) = req.game_window_height {
            existing.game_window_height = crate::services::game_window::normalize_dimension(v);
        }
        if let Some(v) = req.process_priority.clone() {
            existing.process_priority =
                v.filter(|level| crate::services::hardware::is_known_priority(level));
        }
        if let Some(v) = android_renderer_patch.clone() {
            existing.android_renderer = v;
            if android_renderer_explicit_clear {
                record_explicit_clear(&mut existing.cleared_settings, "androidRenderer");
            }
        }
        if let Some(v) = req.android_resolution_scale {
            existing.android_resolution_scale =
                v.map(crate::services::renderers::normalize_resolution_scale);
            if android_scale_explicit_clear {
                record_explicit_clear(&mut existing.cleared_settings, "androidResolutionScale");
            }
        }
        if let Some(v) = req.android_max_frame_rate {
            existing.android_max_frame_rate =
                v.map(crate::services::renderers::normalize_frame_rate_cap);
            if android_fps_explicit_clear {
                record_explicit_clear(&mut existing.cleared_settings, "androidMaxFrameRate");
            }
        }
        if let Some(v) = req.custom_group_ids.clone() {
            existing.custom_group_ids = v;
        }
        if let Some(v) = req.remark.clone() {
            existing.remark = v.and_then(normalize_optional_text);
        }
        // 两个字段各写各的：选内置图标保留 iconData（随时能切回图片），选图片由
        // 前端同时发 icon:null（InstanceIcon 优先 icon）。不在后端按 iconData 反推
        // 清空 icon，否则防抖批次里「先传图、后点内置」会被图片反过来覆盖。
        if let Some(v) = icon_patch.clone() {
            existing.icon = v;
        }
        if let Some(v) = icon_data_patch.clone() {
            existing.icon_data = v;
        }
    });
    let rollback_rename = |renamed_from: Option<(GameInstance, String)>| {
        if let Some((old, current_name)) = renamed_from {
            let mut current = old.clone();
            current.name = current_name;
            if let Err(rollback) = state.instance.rename_version_dir(&current, &old.name) {
                tracing::error!(error = ?rollback, "更新失败后回滚实例目录名失败");
            }
        }
    };
    let mut updated = match update_result {
        Ok(Some(updated)) => updated,
        Ok(None) => {
            rollback_rename(renamed_from);
            return Err(instance_not_found(&id));
        }
        Err(e) => {
            rollback_rename(renamed_from);
            return Err(ApiError::internal(e));
        }
    };
    // 图片可能只在 GET 时从 PCL/整合包文件补出来（记录里 iconData 为空）：
    // 响应同样补一次，「默认图标」选择后前端才不会退回加载器图标。
    enrich_instance_icon(&mut updated);
    Ok(Json(updated))
}

/// DELETE /instance/{id}: delete an instance.
async fn delete_instance(
    headers: axum::http::HeaderMap,
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<MessageResponse>> {
    reject_foreign_origin(&headers)?;
    // try_delete：目录被占用时透传错误给用户（原静默失败 → 幽灵实例复活）。
    match state.instance.try_delete(&id) {
        Ok(Some(_)) => Ok(Json(MessageResponse {
            message: format!("Instance {id} deleted"),
        })),
        Ok(None) => Err(instance_not_found(&id)),
        Err(e) => Err(ApiError::internal(e)),
    }
}

/// GET /api/instance-groups: list custom instance groups.
async fn list_groups(State(state): State<SharedState>) -> ApiResult<Json<Vec<InstanceGroup>>> {
    Ok(Json(state.instance_groups.get_all()))
}

/// POST /api/instance-groups: create a custom group.
async fn create_group(
    State(state): State<SharedState>,
    Json(req): Json<GroupUpsertRequest>,
) -> ApiResult<Json<InstanceGroup>> {
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request(
            "GROUP_NAME_EMPTY",
            "Group name cannot be empty",
        ));
    }
    state
        .instance_groups
        .create(name, req.color.unwrap_or_else(default_group_color))
        .ok_or_else(|| {
            ApiError::bad_request("GROUP_NAME_EXISTS", "A group with this name already exists")
        })
        .map(Json)
}

/// PUT /api/instance-groups/{id}: rename / recolor a custom group.
async fn update_group(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(req): Json<GroupUpsertRequest>,
) -> ApiResult<Json<InstanceGroup>> {
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request(
            "GROUP_NAME_EMPTY",
            "Group name cannot be empty",
        ));
    }
    let color = req.color.unwrap_or_else(default_group_color);
    state
        .instance_groups
        .update(&id, name, color)
        .ok_or_else(|| {
            ApiError::bad_request("GROUP_NAME_EXISTS", "A group with this name already exists")
        })
        .map(Json)
}

/// DELETE /api/instance-groups/{id}: delete a group and remove it from all instances.
async fn delete_group(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<MessageResponse>> {
    if state.instance_groups.delete(&id).is_none() {
        return Err(ApiError::not_found(
            "GROUP_NOT_FOUND",
            "Instance group not found",
        ));
    }
    // 清理所有实例对该分组的引用
    for inst in state.instance.get_all() {
        if inst.custom_group_ids.iter().any(|g| g == &id) {
            let _ = state.instance.update_with(&inst.id, |current| {
                current.custom_group_ids.retain(|g| g != &id)
            });
        }
    }
    Ok(Json(MessageResponse {
        message: format!("Group {id} deleted"),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupUpsertRequest {
    name: String,
    #[serde(default)]
    color: Option<String>,
}

/// 默认分组颜色（无指定时使用），取青色。
fn default_group_color() -> String {
    "#22d3ee".to_string()
}

/// GET /instance/loaders: enumerate mod loaders for a game version.
async fn list_loaders(
    State(state): State<SharedState>,
    Query(q): Query<LoadersQuery>,
) -> ApiResult<Json<Vec<LoaderVersionInfo>>> {
    let game_version = q.game_version.unwrap_or_default();
    if game_version.trim().is_empty() {
        return Err(ApiError::bad_request(
            "INSTANCE_LOADERS_MISSING_GAME_VERSION",
            "gameVersion is required",
        ));
    }
    let loader_type = match q.r#type.as_deref() {
        Some(s) => parse_loader(s).ok_or_else(|| {
            ApiError::bad_request(
                "INSTANCE_LOADERS_INVALID_TYPE",
                format!("Invalid loader type: {s}"),
            )
        })?,
        None => ModLoaderType::All,
    };
    let loaders = state
        .core
        .installer_provider()
        .get_available_mod_loaders(&game_version, loader_type)
        .await
        .map_err(map_core_error)?;
    let infos = loaders
        .into_iter()
        .map(|l| LoaderVersionInfo {
            r#type: l.r#type as i32,
            version: l.version,
            minecraft_version: l.game_version,
            download_url: l.url,
            sha1: l.sha1,
            is_recommended: l.is_recommand,
            published_at: l.release_time,
        })
        .collect();
    Ok(Json(infos))
}

// =====================================================================
// Launch (depends on LaunchTracker + core.launch())
// =====================================================================

/// GET /api/instance/{id}/memory-recommendation — 自动内存推荐值（issue #319）。
async fn memory_recommendation(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<MemoryRecommendationDto>> {
    let instance = state
        .instance
        .get_by_id(&id)
        .ok_or_else(|| instance_not_found(&id))?;
    let (total_mb, _available_mb) = crate::util::sysinfo::memory();
    let modpack = auto_memory::is_modpack(&instance);
    let expert = auto_memory::is_expert(&instance);
    // 与启动链路同口径：加载器（Cleanroom/Babric）可能把要求的 Java 版本抬高。
    let loader_lower = instance_loader(&instance.game_dir, &instance.name).unwrap_or_default();
    let java_major_version = apply_loader_java_requirement(
        &loader_lower,
        &instance.name,
        required_java_version(&instance.game_dir, &instance.name),
    );
    let snapshot = instance.clone();
    let mod_count = tokio::task::spawn_blocking(move || auto_memory::count_mods(&snapshot))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(ApiError::internal)?;
    let plan = auto_memory::recommend(total_mb as f64, mod_count, modpack, expert);
    Ok(Json(MemoryRecommendationDto {
        recommended_mb: plan.recommended_mb,
        mod_count,
        modpack,
        ceiling_mb: plan.ceiling_mb,
        java_major_version,
        supported_gcs: auto_memory::supported_gcs(java_major_version),
    }))
}

/// POST /api/instance/{id}/launch — start a game instance in the background.
///
/// Mirrors the C# `InstanceEndpoints` launch orchestration: resolve the auth
/// options, then run integrity check (unless `skipIntegrityCheck`), pick the
/// Java runtime, assemble `LaunchOptions` and call `core.launch().launch()`.
/// Progress is written into `LaunchTracker` and consumed by
/// GET /launch/progress. The handler returns immediately (stage "starting").
async fn launch_instance(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
    request: Option<Json<LaunchInstanceRequest>>,
) -> ApiResult<Json<LaunchResultDto>> {
    let instance = state
        .instance
        .get_by_id(&instance_id)
        .ok_or_else(|| instance_not_found(&instance_id))?;

    // 同步正在替换这个实例的存档时不允许启动：否则游戏会读到半写完的
    // 世界，或被随后的 rename 抽掉底层文件。
    //
    // 用 `try_begin_launch` 而非「先查门、再登记准备中」：后者是
    // 「查门」与「登记准备中」两步，同步侧可以插在中间判定「没在启动」并替换存档。
    let Some(start_guard) = state.launch_tracker.try_begin_launch_guarded(&instance_id) else {
        return Err(ApiError::conflict(
            "INSTANCE_LAUNCH_BLOCKED_BY_SYNC",
            "该实例的存档正在被同步恢复，请稍后再启动",
        ));
    };
    // spawn 之前任何提前返回（账户查询/令牌刷新等）都要清掉 `starting` 进度，
    // 否则恢复窗口后的运行列表会把它当作仍在启动。守卫按请求 token 清理，不误删并发启动。

    let req = request
        .map(|Json(r)| r)
        .unwrap_or_else(|| LaunchInstanceRequest {
            join_server: None,
            join_world: None,
            account_uuid: None,
            window_width: None,
            window_height: None,
            window_fullscreen: None,
            language: None,
        });

    // Resolve auth options from the (default or requested) stored account.
    let account = match &req.account_uuid {
        Some(uuid) if !uuid.is_empty() => state.account.get_account(uuid).await?,
        _ => state.account.get_default().await?,
    };
    let account = refresh_account_token(
        &state.http_client,
        state.core.auth(),
        &state.account,
        account,
    )
    .await?;
    let authlib_jvm_args = crate::endpoints::local_yggdrasil::launch_args(account.as_ref());
    let auth_options = resolve_auth_options(account);

    #[cfg(target_os = "android")]
    let _ = crate::services::pojavexec::ensure_installed(&state.http_client)
        .await
        .map_err(|e| {
            state.launch_tracker.cancel_and_remove(&instance_id);
            ApiError::bad_request(
                "POJAVEXEC_UNAVAILABLE",
                format!("Android POJAVEXEC 库不可用，无法启动：{e}"),
            )
        })?;

    #[cfg(target_os = "android")]
    let android_launch = {
        let settings = crate::settings::load_settings();
        crate::services::renderers::prepare_launch(&state.http_client, &instance, &settings)
            .await
            .map_err(|message| {
                state.launch_tracker.cancel_and_remove(&instance_id);
                ApiError::bad_request("RENDERER_UNAVAILABLE", message)
            })?
    };

    // issue #319：auto 模式在每次启动前按实际模组数重算，并落盘供设置页展示。
    let mut max_memory = instance.max_memory;
    if auto_memory::is_auto_mode(&instance) {
        let (total_mb, _available_mb) = crate::util::sysinfo::memory();
        let snapshot = instance.clone();
        let scan = tokio::task::spawn_blocking(move || auto_memory::count_mods(&snapshot)).await;
        let mod_count = match scan {
            Ok(Ok(count)) => Some(count),
            Ok(Err(error)) => {
                tracing::warn!(
                    instance_id = %instance_id,
                    error = %error,
                    "统计模组目录失败，跳过自动内存重算"
                );
                None
            }
            Err(error) => {
                tracing::warn!(
                    instance_id = %instance_id,
                    error = %error,
                    "统计模组目录任务失败，跳过自动内存重算"
                );
                None
            }
        };
        if let Some(mod_count) = mod_count {
            // 在锁内按**最新**记录重算：扫描期间用户可能切换了专家模式。
            let plan = |inst: &GameInstance| {
                auto_memory::recommend(
                    total_mb as f64,
                    mod_count,
                    auto_memory::is_modpack(inst),
                    auto_memory::is_expert(inst),
                )
                .recommended_mb
            };
            // 等待期间用户可能已切到自定义：以锁内最新记录为准，
            // 只有仍是 auto 才写入推荐值；custom 则用其当前 maxMemory 启动。
            match state.instance.update_with(&instance_id, |current| {
                if auto_memory::is_auto_mode(current) {
                    current.max_memory = plan(current);
                }
            }) {
                Ok(Some(current)) => {
                    max_memory = current.max_memory;
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(
                        instance_id = %instance_id,
                        error = %error,
                        "自动内存落盘失败，本次启动仍使用推荐值"
                    );
                    max_memory = plan(&instance);
                }
            }
        }
    }

    let tracker = state.launch_tracker.clone();
    let game_log = state.game_log.clone();
    #[cfg(target_os = "android")]
    let log_owned = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    #[cfg(target_os = "android")]
    let log_owned_task = log_owned.clone();
    let core = state.core.clone();
    let download_manager = state.download_manager_snapshot().manager.clone();
    let game_dir = instance.game_dir.clone();
    let name = instance.name.clone();
    let game_version = instance.game_version.clone();
    let skip_integrity_check = instance.skip_integrity_check;
    let user_java_path = instance.java_path.clone();
    let jvm_args = instance.jvm_args.clone();
    let gc_setting = instance.gc.clone();
    let required_java = required_java_version(&game_dir, &name);
    let version_isolation = instance
        .version_isolation
        .unwrap_or_else(crate::settings::get_global_version_isolation);
    let join_server = req.join_server;
    let join_world = req.join_world;
    let process_priority = instance.process_priority.clone();
    let extra_game_args = crate::services::game_window::extra_game_args(
        req.window_width,
        req.window_height,
        req.window_fullscreen,
    );
    let launch_http_client = state.http_client.clone();
    let game_language = req
        .language
        .unwrap_or_else(|| crate::settings::load_settings().language);
    let cancel_flag = tracker.get_or_create_cancel(&instance_id);

    // Build a per-instance repair core rooted at this instance's game_dir (not
    // the global settings root), mirroring the C# repair stage. This fixes the
    // integrity-check path mismatch that made downloads land in the global dir.
    let repair_core = {
        let download_source =
            crate::services::source_policy::SourcePlan::load().vanilla_mirror_id();
        crate::services::install_service::build_repair_core(
            &game_dir,
            download_source,
            state.http_client.clone(),
        )
    };

    // `starting` 进度已由入口的 `try_begin_launch` 登记（它同时挡住了同步设门），
    // 这里不再重复写。
    start_guard.disarm();

    tokio::spawn(async move {
        let mut progress = LaunchProgress {
            stage: "checking".to_string(),
            message: "正在检查文件完整性...".to_string(),
            progress: 5.0,
            is_running: false,
            ..Default::default()
        };
        tracker.set_progress(&instance_id, progress.clone());

        let result: Result<(i32, String), String> = async {
            let adaptation = crate::services::compat_libraries::adaptation(
                &launch_http_client,
                &game_dir,
                &name,
            )
            .await;
            let copied =
                crate::services::lwjgl::materialize_into_game_dir(&adaptation.libraries, &game_dir)
                    .await;
            if copied > 0 {
                tracing::info!(copied, "已从启动器缓存复制 LWJGL 兼容库到游戏目录");
            }
            // Integrity check: enumerate missing files from the version JSON and
            // download them (unless skipped).
            if !skip_integrity_check {
                if cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    return Err("启动已取消".to_string());
                }
                let version_json = std::path::Path::new(&game_dir)
                    .join("versions")
                    .join(&name)
                    .join(format!("{name}.json"));
                let json_content = tokio::fs::read_to_string(&version_json)
                    .await
                    .map_err(|_| format!("版本 JSON 不存在: {}", version_json.display()))?;

                let miss_files = repair_core
                    .locator()
                    .get_miss_files_from_json_with_extra(
                        &json_content,
                        &adaptation.libraries,
                        &adaptation.remove,
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                let miss_files: Vec<_> = miss_files
                    .into_iter()
                    .filter(|f| !f.path.is_empty() && !f.url.is_empty())
                    .collect();

                if !miss_files.is_empty() {
                    // 同 dest 的多条 miss 记录必须合并：「普通 jar 条目」与同坐标的
                    // 「natives 条目」共享同一个 artifact 路径（`check_libs_ver` 的分组键
                    // 给 natives 加角色后缀，两者都会保留）。两个下载任务会共用
                    // `{dest}.part`，交错执行时后完成者 finalize 直接 os error 2（issue #122）。
                    // UI 的名称列表与文件总数用**原始** miss 列表：去重只是下载层的优化，
                    // 不该让重复记录从"正在补全哪些文件"里消失、总数也缩水（#124 评审）。
                    let missing_names: Vec<String> =
                        miss_files.iter().map(|f| f.name.clone()).collect();
                    let total_missing = miss_files.len();
                    // 传真实下载根：MissFileInfo.path 是相对路径，大小写探测必须问 game_root
                    // 而不是后端进程工作目录（#124 评审）。
                    let game_root = std::path::PathBuf::from(&game_dir);
                    progress.stage = "repairing".to_string();
                    progress.message = format!("正在补全 {} 个缺失文件...", total_missing);
                    progress.progress = 10.0;
                    progress.missing_files = Some(missing_names);
                    progress.total_files = total_missing as i32;
                    tracker.set_progress(&instance_id, progress.clone());

                    download_missing_files(
                        &download_manager,
                        &game_root,
                        miss_files,
                        &cancel_flag,
                        |done, total| {
                            progress.completed_files = done as i32;
                            progress.progress = 10.0 + (done as f64 / total.max(1) as f64) * 20.0;
                            tracker.set_progress(&instance_id, progress.clone());
                        },
                    )
                    .await?;
                }
            }

            if cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
                return Err("启动已取消".to_string());
            }
            progress.stage = "preparing".to_string();
            progress.message = "正在准备环境...".to_string();
            progress.progress = 30.0;
            tracker.set_progress(&instance_id, progress.clone());

            // Auto-set the game language on first launch (only when options.txt
            // has no `lang` yet, so in-game language choices are respected).
            crate::services::options::ensure_lang(
                &core,
                &game_dir,
                &name,
                &game_version,
                version_isolation,
                &game_language,
            );
            #[cfg(target_os = "android")]
            crate::services::options::apply_max_fps(
                &core,
                &game_dir,
                &name,
                &game_version,
                version_isolation,
                android_launch.settings.max_frame_rate,
            );

            // Determine required Java major version from the version JSON chain.
            // Pick the Java runtime: user-specified path wins, else auto-recommend.
            let selected_java_path =
                resolve_java_path(&core, &game_dir, &name, &user_java_path).await?;

            if cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
                return Err("启动已取消".to_string());
            }

            // 独显偏好/游戏模式必须在进程创建前就位（Windows 在 CreateProcess 时读取偏好）。
            crate::services::hardware::prepare_launch(&selected_java_path);

            // core.launch 细分阶段回调：natives（解压游戏文件）/ params（生成启动参数）。
            // 供启动 dialog 分步展示；进度快照直接覆盖（repairing 等历史阶段由前端 seen 集合判定）。
            let cb_tracker = tracker.clone();
            let cb_instance = instance_id.clone();
            let stage_callback: qomicex_core::models::launch::LaunchStageCallback =
                Arc::new(move |stage: &str| {
                    let (s, msg, prog) = match stage {
                        "natives" => ("natives", "正在解压游戏文件...", 55.0),
                        "params" => ("params", "正在生成启动参数...", 80.0),
                        _ => return,
                    };
                    cb_tracker.set_progress(
                        &cb_instance,
                        LaunchProgress {
                            stage: s.to_string(),
                            message: msg.to_string(),
                            progress: prog,
                            is_running: false,
                            ..Default::default()
                        },
                    );
                });

            // GC 联动：用户 jvmArgs 自带 GC 时以其为准（core 也会跳过默认的 G1）。
            let gc_args = gc_jvm_args(
                core.java_provider(),
                jvm_args.as_deref(),
                gc_setting.as_deref(),
                &selected_java_path,
                required_java,
                max_memory,
            );

            let options = LaunchOptions {
                version: name.clone(),
                version_isolation,
                join_server,
                join_world,
                java_options: Some(JavaOptions {
                    java_path: selected_java_path,
                    max_memory_mb: max_memory,
                    extra_jvm_args: {
                        let mut args: Vec<String> = jvm_args
                            .as_deref()
                            .map(split_command_line)
                            .unwrap_or_default();
                        crate::endpoints::local_yggdrasil::merge_launch_args(
                            &mut args,
                            &authlib_jvm_args,
                        );
                        args.extend(gc_args);
                        #[cfg(target_os = "android")]
                        crate::services::renderers::append_launch_args(
                            &mut args,
                            &android_launch.installed.lib_path,
                            &android_launch.settings,
                        );
                        (!args.is_empty()).then_some(args)
                    },
                }),
                auth_options: Some(auth_options),
                game_root: Some(game_dir.clone()),
                extra_libraries: Some(adaptation.libraries.clone()),
                remove_libraries: Some(adaptation.remove.clone()),
                extra_game_args,
                on_stage: Some(stage_callback),
            };
            #[cfg(target_os = "android")]
            crate::services::lwjgl::cleanup_stale_native_layouts(&game_dir, &name);
            // Android 的 JVM 运行在远端 :game 进程，handle.pid() 恒为 None（core 用 0 作为哨兵）；
            // 先登记实例日志映射，避免 core launch 阶段预排队/首帧输出因 pid 未知被丢弃。
            #[cfg(target_os = "android")]
            {
                let owned = game_log.try_register(&instance_id, 0)?;
                log_owned_task.store(owned, std::sync::atomic::Ordering::SeqCst);
            }
            let result = core
                .launch()
                .launch(options)
                .await
                .map_err(|e| e.to_string())?;
            if !result.success {
                return Err(result.message.unwrap_or_else(|| "启动失败".to_string()));
            }
            Ok((result.process_id, result.message.unwrap_or_default()))
        }
        .await;

        match result {
            Ok((pid, _msg)) => {
                // 取消可能落在 core.launch() 无检查点窗口内：若已置取消位，杀掉刚
                // 拉起的进程并按取消结算，不进运行列表（否则取消后游戏仍被启动）。
                if cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    core.launch().kill_blocking(pid);
                    tracing::info!(instance = %instance_id, pid, "launch: cancelled after process start");
                    tracker.cancel_and_remove(&instance_id);
                    #[cfg(target_os = "android")]
                    if log_owned.load(std::sync::atomic::Ordering::SeqCst) {
                        game_log.release(&instance_id);
                    }
                    return;
                }
                tracing::info!(instance = %instance_id, pid, "launch: game started");
                crate::services::hardware::apply_priority(pid, process_priority.as_deref());
                tracker.set_progress(
                    &instance_id,
                    LaunchProgress {
                        stage: "launching".to_string(),
                        message: "正在启动游戏...".to_string(),
                        progress: 95.0,
                        is_running: false,
                        ..Default::default()
                    },
                );
                tracker.track(&instance_id, pid);
                game_log.register(&instance_id, pid);
                tracker.set_progress(
                    &instance_id,
                    LaunchProgress {
                        stage: "running".to_string(),
                        message: "游戏运行中".to_string(),
                        progress: 100.0,
                        is_running: true,
                        process_id: Some(pid),
                        ..Default::default()
                    },
                );
            }
            Err(err) => {
                tracing::error!(instance = %instance_id, error = %err, "launch: failed");
                crate::services::hardware::abort_launch();
                // 用户取消：清掉进度即可，不写回 failed 终态（否则已取消的
                // 流程被复活成错误进度，前端 dialog 关了又弹回）。
                if cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    tracker.cancel_and_remove(&instance_id);
                    #[cfg(target_os = "android")]
                    if log_owned.load(std::sync::atomic::Ordering::SeqCst) {
                        game_log.release(&instance_id);
                    }
                    return;
                }
                #[cfg(target_os = "android")]
                if log_owned.load(std::sync::atomic::Ordering::SeqCst) {
                    game_log.release(&instance_id);
                }
                let _ = std::fs::create_dir_all(std::path::Path::new(&game_dir).join("logs"));
                let _ = std::fs::write(
                    std::path::Path::new(&game_dir).join("logs/launch-errors.log"),
                    format!("[{:?}] [{}] {}\n\n", chrono::Utc::now(), instance_id, err),
                );
                tracker.set_progress(
                    &instance_id,
                    LaunchProgress {
                        stage: "failed".to_string(),
                        message: "启动失败".to_string(),
                        progress: 0.0,
                        is_running: false,
                        error: Some(err),
                        ..Default::default()
                    },
                );
            }
        }
    });

    Ok(Json(LaunchResultDto {
        success: true,
        process_id: 0,
        error: None,
        detail: None,
        stage: Some("starting".to_string()),
    }))
}

/// 只有真实 OS PID 才做进程存活探测；Android 远程 :game 进程的 0 哨兵不能当死进程。
fn should_probe_process_alive(process_id: i32) -> bool {
    process_id > 0
}

#[cfg(test)]
mod launch_progress_tests {
    use super::should_probe_process_alive;

    #[test]
    fn android_zero_pid_is_not_probed_as_dead_process() {
        assert!(!should_probe_process_alive(0));
        assert!(!should_probe_process_alive(-1));
        assert!(should_probe_process_alive(1234));
    }
}

/// GET /api/instance/{id}/launch/progress — mirror the C# handler.
async fn launch_progress(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<Json<LaunchProgress>> {
    let tracker = &state.launch_tracker;
    let Some(progress) = tracker.get_progress(&instance_id) else {
        // No progress recorded: fall back to process state.
        return match tracker.get_state(&instance_id) {
            Some(state) => Ok(Json(LaunchProgress {
                stage: "running".to_string(),
                message: "游戏运行中".to_string(),
                progress: 100.0,
                is_running: true,
                process_id: Some(state.process_id),
                ..Default::default()
            })),
            None => Ok(Json(LaunchProgress {
                stage: "completed".to_string(),
                message: "进程已结束".to_string(),
                progress: 100.0,
                is_running: false,
                ..Default::default()
            })),
        };
    };

    if progress.stage == "running" {
        // 终态/结算由 crash_watcher 统一处理。state 缺失（已被 watcher 摘除接管中）
        // 则落到末尾继续返回 running 等终态；state 仍存在且进程已死 = 事件总线失效
        // 的兜底场景（watcher 不会再来结算），此处报 completed 并代为结算时长
        // （watcher 未接管 ⇒ 不存在双算）。
        if let Some(ps) = tracker.get_state(&instance_id) {
            // Android 的 JVM 在 :game 进程，handle.pid() 为 None，core 以 0 作为哨兵；
            // 0 不是可探测的 OS PID，必须等 :game 退出事件由 crash_watcher 结算并释放日志映射。
            if should_probe_process_alive(ps.process_id)
                && !crate::services::launch_tracker::process_alive(ps.process_id)
            {
                tracker.remove_state(&instance_id);
                crate::services::crash_watcher::settle_play_time(
                    &state.instance,
                    &instance_id,
                    ps.started_at,
                );
                return Ok(Json(LaunchProgress {
                    stage: "completed".to_string(),
                    message: "游戏已退出".to_string(),
                    progress: 100.0,
                    is_running: false,
                    ..Default::default()
                }));
            }
        }
    }

    Ok(Json(progress))
}

/// POST /api/instance/{id}/launch/cancel — cancel + kill (source LaunchTracker.Stop).
async fn launch_cancel(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<Json<MessageResponse>> {
    state.launch_tracker.stop(&instance_id);
    state.game_log.release(&instance_id);
    Ok(Json(MessageResponse {
        message: format!("Launch cancelled for {instance_id}"),
    }))
}

/// POST /api/instance/{id}/export-diagnostics — 打包诊断信息为 zip 下载
/// （对应 C# DiagnosticExportController.Export）。
async fn export_diagnostics(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<Response> {
    let instance = state
        .instance
        .get_by_id(&instance_id)
        .ok_or_else(|| instance_not_found(&instance_id))?;
    let progress = state.launch_tracker.get_progress(&instance_id);
    let trace_dump = state.trace_dump.clone();

    let safe_name: String = instance
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._- ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let file_name = format!("diagnostics-{safe_name}-{stamp}.zip");

    // 闭包内使用的实例字段提前解包，规避部分移动问题
    let game_version = instance.game_version.clone();
    let game_dir = PathBuf::from(&instance.game_dir);
    let version_name = instance.name.clone();

    let buf = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        use std::io::{Cursor, Write as _};
        use zip::write::SimpleFileOptions;

        let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
        fn add_text(
            zw: &mut zip::ZipWriter<Cursor<Vec<u8>>>,
            name: &str,
            text: &str,
        ) -> Result<(), String> {
            zw.start_file(name, SimpleFileOptions::default())
                .map_err(|e: zip::result::ZipError| e.to_string())?;
            zw.write_all(text.as_bytes()).map_err(|e| e.to_string())
        }

        // system-info.json（对应 C# SystemInfoHelper 段）
        let (total_mem, avail_mem) = crate::util::sysinfo::memory();
        let sys_info = serde_json::json!({
            "os": crate::util::sysinfo::os_name(),
            "osName": crate::util::sysinfo::os_description(),
            "osVersion": crate::util::sysinfo::os_version(),
            "architecture": crate::util::sysinfo::architecture(),
            "osVersionId": crate::util::sysinfo::os_version_id(),
            "osDisplayName": crate::util::sysinfo::os_display_name(),
            "gitCommit": option_env!("QOMICEX_GIT_HASH").unwrap_or("unknown"),
            "memory": total_mem,
            "availableMemory": avail_mem as f64 / (1024.0 * 1024.0),
        });
        add_text(&mut zw, "system-info.json", &sys_info.to_string())?;

        // launcher-version.json
        let version_info = serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "gitCommit": option_env!("QOMICEX_GIT_HASH").unwrap_or("unknown"),
            "instanceGameVersion": game_version,
            "timestamp": chrono::Utc::now().to_rfc3339(),
        });
        add_text(&mut zw, "launcher-version.json", &version_info.to_string())?;

        // launch-error.json：仅 failed/crashed 终态时附带崩溃详情
        if let Some(p) = &progress {
            if p.stage == "failed" || p.stage == "crashed" {
                let launch_error = serde_json::json!({
                    "stage": p.stage,
                    "error": p.error,
                    "message": p.message,
                    "exitCode": p.exit_code,
                    "crashReport": p.crash_report,
                });
                add_text(&mut zw, "launch-error.json", &launch_error.to_string())?;
            }
        }

        // crash-report.txt：最新崩溃报告，截断 100K
        let crash_dir_candidates = [
            game_dir
                .join("versions")
                .join(&version_name)
                .join("crash-reports"),
            game_dir.join("crash-reports"),
        ];
        for dir in crash_dir_candidates {
            if let Some(latest) = latest_txt_file(&dir) {
                if let Ok(content) = std::fs::read_to_string(&latest) {
                    add_text(
                        &mut zw,
                        "crash-report.txt",
                        &truncate_chars(&content, 100_000),
                    )?;
                }
                break;
            }
        }

        // hs_err.log：game_dir 向上遍历找最新 JVM 崩溃日志，截断 100K
        let mut cur = Some(game_dir.clone());
        while let Some(d) = cur {
            if let Ok(entries) = std::fs::read_dir(&d) {
                let mut hs_errs: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_file()
                            && p.file_name()
                                .and_then(|n| n.to_str())
                                .is_some_and(|n| n.starts_with("hs_err_pid"))
                    })
                    .collect();
                hs_errs.sort_by_key(|p| {
                    std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok())
                });
                if let Some(first) = hs_errs.first() {
                    if let Ok(content) = std::fs::read_to_string(first) {
                        add_text(&mut zw, "hs_err.log", &truncate_chars(&content, 100_000))?;
                    }
                    break;
                }
            }
            cur = d.parent().map(Path::to_path_buf);
        }

        // backend-trace.log：后端日志缓冲落盘后打包（失败不阻塞导出；与其他
        // 文本条目一致按 100K 截断，避免超大 trace 撑爆内存 zip）
        if let Ok(path) = trace_dump.dump("diagnostic-export") {
            if let Ok(content) = std::fs::read_to_string(&path) {
                add_text(
                    &mut zw,
                    "backend-trace.log",
                    &truncate_chars(&content, 100_000),
                )?;
            }
        }

        let cursor = zw
            .finish()
            .map_err(|e: zip::result::ZipError| e.to_string())?;
        Ok(cursor.into_inner())
    })
    .await
    .map_err(|e| ApiError::internal(format!("诊断导出任务失败: {e}")))?
    .map_err(|e| ApiError::internal(format!("诊断打包失败: {e}")))?;

    let disposition = format!("attachment; filename=\"{file_name}\"");
    let mut resp = (StatusCode::OK, buf).into_response();
    resp.headers_mut().insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/zip"),
    );
    resp.headers_mut().insert(
        axum::http::header::CONTENT_DISPOSITION,
        axum::http::HeaderValue::from_str(&disposition)
            .unwrap_or_else(|_| axum::http::HeaderValue::from_static("attachment")),
    );
    Ok(resp)
}

/// 目录下最新修改的 *.txt（无则 None）。
fn latest_txt_file(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("txt"))
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

/// 按字符数截断并追加省略标记（按字符边界，避免切断多字节字符）。
fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{cut}\n... (truncated)")
}

// =====================================================================
// Resource integrity: verify / repair (issue #138)
// =====================================================================

/// `GET /api/instance/{id}/verify-resources` 响应（前端 `VerifyResourcesResult`）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VerifyResourcesResponse {
    complete: bool,
    total_count: i32,
    missing_files: Vec<MissingFileDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MissingFileDto {
    name: String,
    path: String,
    url: String,
    sha1: String,
}

/// `POST /api/instance/{id}/repair-resources` 响应（前端 `RepairResourcesResult`）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RepairResourcesResponse {
    status: String,
    missing_count: i32,
}

/// `POST /api/instance/{id}/repair?threads=` 的请求查询参数。
#[derive(Deserialize, Default)]
struct RepairQuery {
    #[serde(default)]
    threads: Option<i32>,
}

/// 读取实例版本 JSON 并算出缺失文件列表（`verify-resources` / `repair-*` 共用）。
///
/// 复用启动前完整性检查的同一套能力：`build_repair_core`（按实例 game_dir 建 core，
/// 而非全局 settings 根）+ `locator().get_miss_files_from_json_with_extra`。
/// 返回 `(game_dir, 已过滤空 path/url 的 miss 列表)`。
async fn scan_missing_files(
    state: &crate::state::AppState,
    instance_id: &str,
) -> ApiResult<(
    String,
    String,
    Vec<qomicex_core::models::installer::MissFileInfo>,
)> {
    let instance = state
        .instance
        .get_by_id(instance_id)
        .ok_or_else(|| instance_not_found(instance_id))?;
    let game_dir = instance.game_dir.clone();
    let version_dir_name = instance.name.clone();
    let version_json = Path::new(&game_dir)
        .join("versions")
        .join(&version_dir_name)
        .join(format!("{version_dir_name}.json"));
    let json_content = tokio::fs::read_to_string(&version_json)
        .await
        .map_err(|_| {
            ApiError::not_found(
                "VERSION_JSON_NOT_FOUND",
                format!("版本 JSON 不存在: {}", version_json.display()),
            )
        })?;
    let download_source = crate::services::source_policy::SourcePlan::load().vanilla_mirror_id();
    let repair_core = crate::services::install_service::build_repair_core(
        &game_dir,
        download_source,
        state.http_client.clone(),
    );
    let adaptation = crate::services::compat_libraries::adaptation(
        &state.http_client,
        &game_dir,
        &version_dir_name,
    )
    .await;
    let miss_files = repair_core
        .locator()
        .get_miss_files_from_json_with_extra(
            &json_content,
            &adaptation.libraries,
            &adaptation.remove,
        )
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let miss_files: Vec<_> = miss_files
        .into_iter()
        .filter(|f| !f.path.is_empty() && !f.url.is_empty())
        .collect();
    Ok((game_dir, version_dir_name, miss_files))
}

/// 下载缺失文件：按目标路径去重、附加镜像、响应取消。
///
/// `on_progress(已完成, 总数)` 由调用方决定是否驱动 UI：普通启动用它更新
/// LaunchProgress，联机建房只关心全部完成。
pub(crate) async fn download_missing_files(
    download_manager: &qomicex_downloader::DownloadManager,
    game_root: &Path,
    miss_files: Vec<qomicex_core::models::installer::MissFileInfo>,
    cancel_flag: &std::sync::atomic::AtomicBool,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<(), String> {
    let (miss_files, dropped) =
        crate::services::install_service::dedup_miss_files(miss_files, game_root);
    // 被合并记录的 URL 可能来自另一个下载源：按判重键归并后挂成镜像备选。
    // 键必须与 dedup_miss_files 内部一致（分隔符归一化 + 目标目录实际大小写
    // 敏感性）：用 miss_file_key(path, root) 取同一个键，避免大小写/分隔符
    // 不一致时 remove 落空、镜像被静默丢弃。
    let dropped_count = dropped.len();
    let mut extra_mirrors = crate::services::install_service::merge_dropped_mirrors(dropped);
    let rescue_urls: usize = extra_mirrors.values().map(Vec::len).sum();
    let mut attached_urls = 0usize;
    if rescue_urls > 0 {
        tracing::warn!(
            dropped = dropped_count,
            rescue_urls,
            "instance repair: 合并重复下载目标（同 dest 多任务会互相删 .part，issue #122），不同源 URL 将并入镜像备选"
        );
    }

    let ids: Vec<TaskId> = miss_files
        .iter()
        .map(|f| {
            let dest = game_root.join(&f.path);
            if let Some(parent) = dest.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            // 与 download_batch 对齐：镜像表含下载源策略给出的兜底 + 抢救 URL，
            // 由 attach_mirrors 统一去重、跳过与主 URL 相同的冗余项。
            let mut mirrors = crate::services::source_policy::mod_fallbacks(
                &f.url,
                &crate::services::source_policy::SourcePlan::load(),
            );
            let before = mirrors.len();
            crate::services::install_service::attach_mirrors(
                &mut mirrors,
                &f.url,
                extra_mirrors.remove(&crate::services::install_service::miss_file_key(
                    &f.path, game_root,
                )),
            );
            attached_urls += mirrors.len() - before;
            let mut task = DownloadTask::new(f.url.clone(), dest);
            if !mirrors.is_empty() {
                task = task.with_mirrors(mirrors);
            }
            download_manager.add(task)
        })
        .collect();
    if rescue_urls > 0 {
        tracing::info!(
            dropped = dropped_count,
            rescue_urls,
            attached_urls,
            "instance repair: 重复下载目标已合并，不同源 URL 已并入镜像备选"
        );
    }

    let total = ids.len();
    let id_set: std::collections::HashSet<u64> = ids.iter().copied().collect();
    let mut done_ids: std::collections::HashSet<u64> = std::collections::HashSet::new();
    let mut failed: Option<String> = None;
    let mut rx = download_manager.subscribe();

    while done_ids.len() < ids.len() {
        if cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
            for id in &ids {
                let _ = download_manager.cancel(*id).await;
            }
            return Err("启动已取消".to_string());
        }
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(DownloadEvent::StateChanged { id, state, .. })
                    if id_set.contains(&id) => {
                        match state {
                            TaskState::Completed => { done_ids.insert(id); }
                            TaskState::Failed
                                if failed.is_none() => {
                                    failed = Some("文件补全失败".to_string());
                                }
                            _ => {}
                        }
                    }
                _ => {}
            },
            _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {}
        }
        on_progress(done_ids.len(), total);
    }
    if let Some(err) = failed {
        return Err(err);
    }
    Ok(())
}

/// GET /api/instance/{id}/verify-resources — 只读校验，返回缺失文件清单。
///
/// 只做扫描、**不下载**（`repair-resources` 才下载）。此前该路由不存在，
/// 前端拿到 404 后又被 `catch` 当成成功，用户会看到假的「资源完整」（issue #138）。
async fn verify_resources(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<Json<VerifyResourcesResponse>> {
    let (_game_dir, _version_dir_name, miss_files) =
        scan_missing_files(&state, &instance_id).await?;
    let missing_files: Vec<MissingFileDto> = miss_files
        .iter()
        .map(|f| MissingFileDto {
            name: f.name.clone(),
            path: f.path.clone(),
            url: f.url.clone(),
            sha1: f.sha1.clone(),
        })
        .collect();
    Ok(Json(VerifyResourcesResponse {
        complete: missing_files.is_empty(),
        total_count: missing_files.len() as i32,
        missing_files,
    }))
}

/// POST /api/instance/{id}/repair-resources — 后台补全缺失文件，进度走 install tracker。
///
/// 复用 `InstallTracker` + `download_batch`：前端已按 `GET /install/progress`
/// 轮询该实例的进度（`handleRepairResources` 现有逻辑即是），因此补全进度与
/// 「下载新版本」共用同一条展示通道，无需新进度协议。
async fn repair_resources(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<Json<RepairResourcesResponse>> {
    ensure_no_pending_blocked(&state, &instance_id)?;
    let (_game_dir, _version_dir_name, miss_files) =
        scan_missing_files(&state, &instance_id).await?;
    let missing_count = miss_files.len() as i32;
    if missing_count == 0 {
        // 无需补全：直接完成，避免前端长时间挂着一个空任务。
        return Ok(Json(RepairResourcesResponse {
            status: "completed".to_string(),
            missing_count: 0,
        }));
    }
    let game_dir = state
        .instance
        .get_by_id(&instance_id)
        .ok_or_else(|| instance_not_found(&instance_id))?
        .game_dir
        .clone();
    spawn_repair_task(state, instance_id, game_dir, miss_files);
    Ok(Json(RepairResourcesResponse {
        status: "started".to_string(),
        missing_count,
    }))
}

/// POST /api/instance/{id}/repair?threads= — 兼容「补全文件」入口（同 repair-resources）。
///
/// `threads` 由前端传入（源实现用于控制下载并发）；当前下载并发由全局
/// `download_manager` 的信号量决定，这里接受该参数但只在日志中体现，
/// 以免出现「传了 threads 却不生效」的静默差异。
async fn repair_instance(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
    Query(q): Query<RepairQuery>,
) -> ApiResult<Json<RepairResourcesResponse>> {
    if let Some(threads) = q.threads {
        tracing::info!(
            instance = %instance_id,
            threads,
            "instance repair: threads 参数由全局下载并发控制托管，此处仅记录"
        );
    }
    ensure_no_pending_blocked(&state, &instance_id)?;
    let (_game_dir, _version_dir_name, miss_files) =
        scan_missing_files(&state, &instance_id).await?;
    let missing_count = miss_files.len() as i32;
    if missing_count == 0 {
        return Ok(Json(RepairResourcesResponse {
            status: "completed".to_string(),
            missing_count: 0,
        }));
    }
    let game_dir = state
        .instance
        .get_by_id(&instance_id)
        .ok_or_else(|| instance_not_found(&instance_id))?
        .game_dir
        .clone();
    spawn_repair_task(state, instance_id, game_dir, miss_files);
    Ok(Json(RepairResourcesResponse {
        status: "started".to_string(),
        missing_count,
    }))
}

/// 待补全任务占着实例的 tracker 槽位：修复会覆盖它（下载中心的待补卡片会变成
/// 修复任务，缺失状态随之丢失）。让用户先在下载中心补全或跳过（issue #291）。
fn ensure_no_pending_blocked(state: &SharedState, instance_id: &str) -> ApiResult<()> {
    let awaiting = state
        .install_tracker
        .get_state(instance_id)
        .is_some_and(|p| {
            p.status == crate::services::install_tracker::InstallStatus::AwaitingFiles.as_str()
        });
    // tracker 可能因进程重启丢失等待态，清单仍在磁盘上。
    let pending = state.instance.get_by_id(instance_id).is_some_and(|inst| {
        let version_isolation = inst
            .version_isolation
            .unwrap_or_else(crate::settings::get_global_version_isolation);
        crate::services::modpack_blocked::has_pending(&inst.game_dir, &inst.name, version_isolation)
    });
    if awaiting && !pending {
        // 用户可能已在文件管理器里补齐：清掉过期等待态，否则修复会被一直挡住。
        state.install_tracker.finish_awaiting(instance_id);
    }
    if pending {
        return Err(ApiError::conflict(
            "MISSING_MODS_PENDING",
            "该实例还有待补全的整合包文件，请先在下载中心补全或跳过",
        ));
    }
    Ok(())
}

/// 把补全交给 `InstallTracker` 后台跑（进度经 `/install/progress` 与 SSE 暴露）。
///
/// `game_dir` 必须显式传入：`MissFileInfo.path` 是**相对**路径，直接拿它做目标
/// 会让文件落到后端进程的工作目录（启动前完整性检查同样要先 join game_root）。
fn spawn_repair_task(
    state: SharedState,
    instance_id: String,
    game_dir: String,
    miss_files: Vec<qomicex_core::models::installer::MissFileInfo>,
) {
    let tracker = state.install_tracker.clone();
    let mgr = state.download_manager_snapshot().manager.clone();
    // 用既有的 resource-completion 入口（kind = "resource"）：语义就是「补全本实例
    // 缺失的游戏资源」，与 install/modpack 区分，进度经 /install/progress 与 SSE
    // 的 installs 列表一并暴露（get_all_active 不筛 kind）。
    tracker.start_resource_completion(instance_id, move |handle| async move {
        handle.set_status(crate::services::install_tracker::InstallStatus::Downloading);
        handle.set_stage("repairing");
        let total = miss_files.len();
        handle.update(|f| {
            f.total_files = total as i32;
        });
        let step_id = "repair-files";
        handle.define_steps(
            &[crate::services::install_tracker::InstallStepSpec {
                id: step_id,
                weight: crate::services::install_service::INSTALL_STEP_BUDGET_TOP,
            }],
            crate::services::install_service::INSTALL_STEP_BUDGET_TOP,
        );
        handle.mark_step(step_id, "active");
        // 复用批量下载：已含同 dest 合并（issue #122）、镜像备选、暂停/取消与
        // 冷启动/stall 看门狗，无需在补全路径重写一遍。
        let game_root = std::path::PathBuf::from(&game_dir);
        let files: Vec<crate::services::install_service::DownloadTarget> = miss_files
            .into_iter()
            .map(|f| {
                let dest = game_root.join(&f.path);
                if let Some(parent) = dest.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                crate::services::install_service::DownloadTarget::new(f.url, dest)
                    .with_sha1(&f.sha1)
            })
            .collect();
        let result =
            crate::services::install_service::download_batch(&handle, &mgr, files, Some(step_id))
                .await;
        match result {
            Ok(()) => {
                handle.mark_step(step_id, "done");
                handle.set_stage("completed");
                Ok(())
            }
            Err(e) => Err(e),
        }
    });
}

// =====================================================================
// Install
// =====================================================================

/// POST /api/instance/{id}/install — start an install in the background.
///
/// Minimal-but-real (vanilla) path: register an InstallTracker task, then run
/// `core.version().install_version(instance.name)` (resolves metadata and
/// downloads the game jar / libraries / assets). Loader install (forge/fabric
/// etc.) still needs core's installer_factory (pub(crate)); that is recorded
/// as TODO. Progress is exposed via GET /install/progress and the SSE stream.
async fn install_instance(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
    Json(req): Json<InstallerRequest>,
) -> ApiResult<Json<MessageResponse>> {
    let instance = state
        .instance
        .get_by_id(&instance_id)
        .ok_or_else(|| instance_not_found(&instance_id))?;

    let data = InstallRequestData {
        game_version: instance.game_version.clone(),
        game_dir: instance.game_dir.clone(),
        version_dir_name: instance.name.clone(),
        loader: req.loader.clone(),
        loader_version: req.loader_version.clone(),
        addons: req.addons.clone().unwrap_or_default(),
        include_default_addons: true,
        download_threads: req.download_threads.unwrap_or(8).max(1),
        version_isolation: req
            .version_isolation
            .unwrap_or_else(crate::settings::get_global_version_isolation),
        // 前端不传具体源（前端 startInstall 约定后端统一解析）：按设置的
        // 「偏好 + 资源类型」解析，与整合包安装一致；写死 0 会让「镜像源优先」
        // 对实例安装静默失效。
        download_source_id: req.download_source_id.unwrap_or_else(|| {
            crate::services::source_policy::SourcePlan::load().vanilla_mirror_id()
        }),
        optifine_version: req.optifine_version.clone(),
    };

    let tracker = state.install_tracker.clone();
    let mgr = state.download_manager_snapshot().manager.clone();
    let http_client = state.http_client.clone();
    let cf_api_key = state.curse_forge_api_key.clone();
    let inst_svc = state.instance.clone();
    let inst_id_inner = instance_id.clone();

    tracker.start(instance_id.clone(), "install", move |handle| async move {
        let result = crate::services::install_service::run_install_pipeline(
            &handle,
            mgr,
            http_client,
            &cf_api_key,
            data,
            crate::services::install_service::INSTALL_STEP_BUDGET_TOP,
        )
        .await;
        if result.is_err() {
            // 回滚：安装失败/取消 → 删除实例记录 + 版本隔离目录，不残留不可用空实例。
            // 刚取消时文件常被下载线程/杀软短暂占用，删除重试数轮再放弃（issue #224）。
            let mut last_err: Option<String> = None;
            let mut removed = false;
            for _ in 0..3 {
                match inst_svc.try_delete(&inst_id_inner) {
                    Ok(_) => {
                        removed = true;
                        break;
                    }
                    Err(e) => last_err = Some(e),
                }
                tokio::time::sleep(std::time::Duration::from_millis(700)).await;
            }
            if !removed {
                let result_err = result.as_ref().err().map(String::as_str).unwrap_or("");
                let delete_err = last_err.unwrap_or_default();
                return Err(format!(
                    "{result_err}；另：{delete_err}，实例记录已保留，请手动删除或重试"
                ));
            }
        }
        result
    });

    Ok(Json(MessageResponse {
        message: format!("Install started for {instance_id}"),
    }))
}

/// GET /api/instance/{id}/install/progress response：直接复用 `InstallProgress`
/// （install_tracker 对外进度 DTO），不再另定义精简副本。
///
/// 该端点原先只返回 6 个字段，而前端 `InstallProgressResponse`（types/index.ts）
/// 声明 11 个、SSE 载荷给全字段，导致 `stage` / `failedFiles` / `currentFile` /
/// `currentFileProgress` / `speed` / `isPaused` 恒为 `undefined`，且 TS 编译期不报错。
/// 复用同一 DTO 后，「后端字段 ⊇ 前端类型」由类型系统保证，新增字段不会再漂移。
async fn install_progress(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<Json<InstallProgress>> {
    let p = state.install_tracker.get_state(&instance_id);
    Ok(Json(p.unwrap_or_else(|| InstallProgress {
        instance_id,
        status: "not-started".to_string(),
        ..Default::default()
    })))
}

async fn install_pause(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<Json<MessageResponse>> {
    state.install_tracker.pause(&instance_id);
    Ok(Json(MessageResponse {
        message: format!("Install paused for {instance_id}"),
    }))
}

async fn install_resume(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<Json<MessageResponse>> {
    state.install_tracker.resume(&instance_id);
    Ok(Json(MessageResponse {
        message: format!("Install resumed for {instance_id}"),
    }))
}

async fn install_cancel(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<Json<MessageResponse>> {
    state.install_tracker.cancel(&instance_id);
    Ok(Json(MessageResponse {
        message: format!("Install cancelled for {instance_id}"),
    }))
}

// =====================================================================
// Utils
// =====================================================================

fn instance_not_found(id: &str) -> ApiError {
    ApiError::not_found("INSTANCE_NOT_FOUND", format!("Instance {id} not found"))
}

/// Microsoft 账户启动前强制刷新令牌并落库。
///
/// 失败分流：
/// - 微软认证被拒（refresh_token 失效，success=false）→ `Err(TOKEN_EXPIRED)`
///   阻止启动；前端按 code 弹出微软重新登录引导。
/// - 传输层失败（断网等，core 返回 Err）→ `Err(NETWORK_ERROR)` 阻止启动；
///   前端按 code 提示检查网络或改用离线登录。
/// 非 Microsoft 账户或缺 refresh_token（历史数据）时不刷新、原样放行。
///
/// 全局账户刷新锁：串行化「读取→刷新→保存」窗口，防止并发刷新同一账户时
/// 旧 refresh_token 覆盖上游轮换后的新值（微软与 LittleSkin OAuth 共用此锁，
/// 两者都是「一次性/可轮换刷新令牌」语义，详见 refresh_account_token）。
static ACCOUNT_REFRESH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Microsoft 账户启动前强制刷新令牌并落库（保留原入口，其单元测试与语义不变）。
///
/// 新代码请优先使用 [`refresh_account_token`]，它额外覆盖 LittleSkin OAuth 账户。
pub(crate) async fn refresh_microsoft_token(
    auth: &dyn qomicex_core::api::auth::AuthProvider,
    accounts: &crate::services::account::AccountService,
    account: Option<crate::services::account::StoredAccount>,
) -> Result<Option<crate::services::account::StoredAccount>, ApiError> {
    let Some(incoming) = account else {
        return Ok(None);
    };
    let _guard = ACCOUNT_REFRESH_LOCK.lock().await;
    let acc = match accounts.get_account(&incoming.uuid).await? {
        Some(latest) => latest,
        None => incoming,
    };
    refresh_microsoft_locked(auth, accounts, acc)
        .await
        .map(Some)
}

/// 微软刷新主体。**调用方必须已持有 `ACCOUNT_REFRESH_LOCK`。**
async fn refresh_microsoft_locked(
    auth: &dyn qomicex_core::api::auth::AuthProvider,
    accounts: &crate::services::account::AccountService,
    mut acc: crate::services::account::StoredAccount,
) -> Result<crate::services::account::StoredAccount, ApiError> {
    if !acc.login_method.eq_ignore_ascii_case("microsoft") || acc.refresh_token.is_empty() {
        return Ok(acc);
    }
    let result = match auth.refresh_login(acc.refresh_token.as_str()).await {
        Ok(r) => r,
        Err(_) => {
            return Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "NETWORK_ERROR",
                "Cannot reach the Microsoft authentication service, please check your network or switch to offline login",
            ));
        }
    };
    if !result.success {
        let msg = result.error_message.clone().unwrap_or_default();
        // 429 限流 ≠ 令牌过期：微软上游（Xbox/XSTS/MC services 链）限流时
        // 降级放行现有 token，由下游 MC API 的 401 才判真过期。否则刚登录
        // 就撞限流窗口会被误判"账户过期"引导重登，而重登后再开披风页照样
        // 强制刷新、照样撞限流，形成"永远过期"死循环。
        if msg.contains("429") || msg.contains("Too Many Requests") {
            tracing::warn!(uuid = %acc.uuid, "microsoft refresh rate-limited, falling back to existing token");
            return Ok(acc);
        }
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "TOKEN_EXPIRED",
            format!(
                "Microsoft login expired, please sign in again ({})",
                result.error_message.unwrap_or_else(|| "unknown".into())
            ),
        ));
    }
    if let Some(t) = result.access_token {
        acc.access_token = t;
    }
    if let Some(t) = result.refresh_token {
        acc.refresh_token = t;
    }
    if let Some(n) = result.username {
        acc.name = n;
    }
    // 不覆盖 uuid：refresh 返回的 uuid 是微软 XUID，与启动器用作账户稳定标识的
    // Minecraft profile UUID 并不一致；覆盖后会污染账户标识，使 save_account 按
    // 新 uuid 追加重复账户，原账户令牌无人续期，导致「重新登录也修不好披风/启动」。
    accounts.save_account(&mut acc).await?;
    Ok(acc)
}

/// 启动前账户令牌刷新总入口（覆盖 Microsoft 与 LittleSkin OAuth 两类账户）。
///
/// 与 [`refresh_microsoft_token`] 共用同一把全局锁，语义一致：
/// - 非托管账户（离线/统一通行证/密码登录的 Yggdrasil）→ 原样放行；
/// - Microsoft → 走 core 刷新链，失败分流见 [`refresh_microsoft_locked`]；
/// - LittleSkin OAuth → 见 [`refresh_littleskin_oauth_locked`]。
pub(crate) async fn refresh_account_token(
    http: &reqwest::Client,
    auth: &dyn qomicex_core::api::auth::AuthProvider,
    accounts: &crate::services::account::AccountService,
    account: Option<crate::services::account::StoredAccount>,
) -> Result<Option<crate::services::account::StoredAccount>, ApiError> {
    let Some(incoming) = account else {
        return Ok(None);
    };
    let _guard = ACCOUNT_REFRESH_LOCK.lock().await;
    let acc = match accounts.get_account(&incoming.uuid).await? {
        Some(latest) => latest,
        None => incoming,
    };

    // LittleSkin OAuth 账户（login_method 沿用 "Yggdrasil"，以 oauth_provider 区分）
    if acc.login_method.eq_ignore_ascii_case("yggdrasil") {
        if let Some(rt) = acc.oauth_refresh_token.clone().filter(|s| !s.is_empty()) {
            return refresh_littleskin_oauth_locked(http, accounts, acc, &rt)
                .await
                .map(Some);
        }
        // 密码登录的第三方账户没有 OAuth 刷新令牌 → 原样放行（行为同历史）。
        return Ok(Some(acc));
    }

    refresh_microsoft_locked(auth, accounts, acc)
        .await
        .map(Some)
}

/// LittleSkin OAuth 账户续期。**调用方必须已持有 `ACCOUNT_REFRESH_LOCK`。**
///
/// 两步：① OAuth 刷新令牌换新访问令牌；② 用新访问令牌换新 Minecraft 令牌。
///
/// ⚠️ 关键顺序：LittleSkin 的 OAuth 刷新令牌**一次性且轮换**，第 ① 步成功即意味着
/// 旧刷新令牌作废。因此**先落库新的 OAuth 令牌**，再尝试第 ② 步——否则第 ② 步
/// 失败时新的刷新令牌丢失，该账户将永久无法续期（只能重新登录）。
async fn refresh_littleskin_oauth_locked(
    http: &reqwest::Client,
    accounts: &crate::services::account::AccountService,
    mut acc: crate::services::account::StoredAccount,
    oauth_refresh_token: &str,
) -> Result<crate::services::account::StoredAccount, ApiError> {
    // ① 换新的 OAuth 访问令牌（旧刷新令牌在此刻被作废）
    let (oauth_access, new_oauth_refresh) =
        crate::endpoints::littleskin::refresh_oauth_token(oauth_refresh_token).await?;

    // 立刻持久化轮换后的刷新令牌：新值未随响应下发时沿用旧值。
    // 必须先存后取 MC 令牌：若第 ② 步失败，新的刷新令牌已经落库，
    // 下次启动仍可续期（否则旧令牌已作废而新令牌丢失，只能重新登录）。
    let rotated_token = new_oauth_refresh.unwrap_or_else(|| oauth_refresh_token.to_string());
    acc.oauth_refresh_token = Some(rotated_token.clone());
    accounts.save_account(&mut acc).await?;

    // 同一次授权签发的其它角色账户共享同一个刷新令牌，而旧值此刻已作废：
    // 同步给它们，否则那些角色下次续期会拿着失效的旧值得到 TOKEN_EXPIRED。
    match accounts
        .propagate_oauth_refresh_token(
            acc.oauth_provider.as_deref().unwrap_or("LittleSkin"),
            oauth_refresh_token,
            &rotated_token,
            &acc.uuid,
        )
        .await
    {
        Ok(n) if n > 0 => {
            tracing::info!(uuid = %acc.uuid, updated = n, "propagated rotated LittleSkin OAuth refresh token to sibling accounts")
        }
        Ok(_) => {}
        // 传播失败不影响当前账户续期（它已落库成功），仅记录。
        Err(e) => {
            tracing::warn!(uuid = %acc.uuid, error = %e.message, "failed to propagate rotated OAuth refresh token")
        }
    }

    // ② 用 OAuth 令牌换新的 Minecraft 令牌（access_token 即进服凭据）
    let mc = crate::endpoints::littleskin::create_minecraft_token(http, &oauth_access, &acc.uuid)
        .await?;

    acc.access_token = mc.access_token().unwrap_or_default().to_string();
    acc.token = acc.access_token.clone();
    if let Some(ct) = mc.client_token() {
        acc.refresh_token = ct.to_string();
    }
    if let Some(name) = mc.selected_profile_name() {
        acc.name = name;
    }
    accounts.save_account(&mut acc).await?;
    Ok(acc)
}

/// Build core `AuthOptions` from a stored account (source: ResolveAuthOptions).
/// Microsoft token refresh is handled by `refresh_microsoft_token` before this
/// mapping (core launch itself never refreshes).
pub(crate) fn resolve_auth_options(
    account: Option<crate::services::account::StoredAccount>,
) -> AuthOptions {
    let Some(account) = account else {
        return AuthOptions::default();
    };
    let mode = match account.login_method.to_ascii_lowercase().as_str() {
        "microsoft" => AuthMode::Microsoft,
        "yggdrasil" | "统一通行证" => AuthMode::Yggdrasil,
        _ => AuthMode::Offline,
    };
    let server_url = if mode == AuthMode::Yggdrasil {
        account.server_url.clone()
    } else {
        None
    };
    AuthOptions {
        mode,
        uuid: Some(account.uuid),
        name: Some(account.name),
        token: if account.token.is_empty() {
            None
        } else {
            Some(account.token)
        },
        access_token: Some(if account.access_token.is_empty() {
            "0".to_string()
        } else {
            account.access_token
        }),
        refresh_token: if account.refresh_token.is_empty() {
            None
        } else {
            Some(account.refresh_token)
        },
        server_url: server_url.clone(),
        // 旧 C# 用 `--authlibInjector={url}` 填版本 JSON 的占位符；这个值会被
        // legacy 版本当成 JVM 参数（`Unrecognized option`），而且现在由
        // `local_yggdrasil::launch_args` 直接注入 `-javaagent`，占位符不再需要。
        authlib_injector_param: None,
    }
}

/// 追加到 `extra_jvm_args` 的 GC 参数（普通启动与联机建房共用）。
///
/// 用户 `jvmArgs` 自带 GC 时返回空（以其为准）；所选 GC 与运行时实际版本不兼容
/// 时回退 G1——设置页按版本 JSON 声明的 Java 版本过滤，用户仍可能手动指到更旧的
/// 运行时（如给 1.17 包指定 Java 8），此时 ZGC/CMS 会让 JVM 直接启动失败。
pub(crate) fn gc_jvm_args(
    java: &dyn qomicex_core::api::java::JavaProvider,
    jvm_args: Option<&str>,
    gc: Option<&str>,
    java_path: &str,
    required_java: i32,
    heap_mb: i32,
) -> Vec<String> {
    if auto_memory::jvm_args_pick_gc(jvm_args) {
        return Vec::new();
    }
    let actual_java = java
        .java_major_from_path(std::path::Path::new(java_path))
        .unwrap_or(required_java);
    let setting = auto_memory::Gc::parse(gc);
    let gc = if setting != auto_memory::Gc::Auto && !auto_memory::gc_supported(setting, actual_java)
    {
        tracing::warn!(
            gc = setting.as_str(),
            java_major = actual_java,
            "所选 GC 与运行时不兼容，回退 G1"
        );
        auto_memory::Gc::G1
    } else {
        setting
    };
    auto_memory::gc_args(gc, actual_java, heap_mb)
}

/// Read the required Java major version from the version JSON (following the
/// `inheritsFrom` chain, defaulting to 8), mirroring `GetRequiredJavaFromNode`.
pub(crate) fn required_java_version(game_dir: &str, version: &str) -> i32 {
    let path = std::path::Path::new(game_dir)
        .join("versions")
        .join(version)
        .join(format!("{version}.json"));
    required_java_from_path(&path, game_dir)
}

/// 选择启动用 Java 路径：实例指定优先，其次全局默认 Java，否则从与手动选择器
/// 同源的候选集（`merged_java_runtimes`：quick 扫描 + 扫描缓存 + 自定义注册 +
/// 下载目录）里，按版本 JSON 要求的大版本选"刚好够用"的那个。供普通启动与联机建房复用。
pub(crate) async fn resolve_java_path(
    core: &Arc<GameCore>,
    game_dir: &str,
    name: &str,
    user_java_path: &Option<String>,
) -> Result<String, String> {
    if let Some(path) = user_java_path.as_ref().filter(|p| !p.is_empty()) {
        java::prepare_android_jre(path).await?;
        return Ok(path.clone());
    }
    let required_java = required_java_version(game_dir, name);
    let loader_lower = instance_loader(game_dir, name).unwrap_or_default();
    let effective_required = apply_loader_java_requirement(&loader_lower, name, required_java);
    if let Some(path) = java::default_java_path_for(core, effective_required) {
        java::prepare_android_jre(&path).await?;
        return Ok(path);
    }
    // 候选集必须和 `/java/list`（手动选择器）一致：启动前自动下载的 Java 经
    // add_custom 注册、用户扫描过的运行时在扫描缓存里，只看 quick 扫描会漏掉它们。
    // 传 game_dir 才能覆盖 `{gameDir}/runtime` 里的运行时。这里不做全盘扫描。
    let candidates = java::merged_java_runtimes(core, JavaSearchMode::Quick, Some(game_dir)).await;
    let picked = java::select_java_runtime(candidates, effective_required)
        .map(|java| java.path)
        .ok_or_else(|| java::java_runtime_missing_message(effective_required))?;
    java::prepare_android_jre(&picked).await?;
    Ok(picked)
}

fn required_java_from_path(path: &std::path::Path, game_dir: &str) -> i32 {
    required_java_from_path_depth(path, game_dir, 0)
}

/// `inheritsFrom` 链可能是自引用或成环（手改/损坏的版本 JSON），用深度上限收敛，
/// 避免启动链路无限递归。
fn required_java_from_path_depth(path: &std::path::Path, game_dir: &str, depth: u8) -> i32 {
    if depth > 8 {
        return 8;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return 8;
    };
    let Ok(node) = serde_json::from_str::<serde_json::Value>(&content) else {
        return 8;
    };
    if let Some(major) = node
        .get("javaVersion")
        .and_then(|j| j.get("majorVersion"))
        .and_then(|m| m.as_i64())
    {
        return major as i32;
    }
    if let Some(inherits) = node.get("inheritsFrom").and_then(|i| i.as_str()) {
        let parent = std::path::Path::new(game_dir)
            .join("versions")
            .join(inherits)
            .join(format!("{inherits}.json"));
        return required_java_from_path_depth(&parent, game_dir, depth + 1);
    }
    8
}

/// Sniff the loader from the version JSON's `inheritsFrom` / folder name,
/// mirroring the C# cleanroom/babric special-casing in the launch flow.
pub(crate) fn instance_loader(game_dir: &str, version: &str) -> Option<String> {
    let path = std::path::Path::new(game_dir)
        .join("versions")
        .join(version)
        .join(format!("{version}.json"));
    let lower = if let Ok(content) = std::fs::read_to_string(&path) {
        if let Ok(node) = serde_json::from_str::<serde_json::Value>(&content) {
            node.get("inheritsFrom")
                .and_then(|i| i.as_str())
                .map(|s| s.to_ascii_lowercase())
        } else {
            None
        }
    } else {
        None
    };
    lower.or_else(|| detect_loader(version).map(String::from))
}

/// Apply the C# cleanroom/babric Java-version bumps.
pub(crate) fn apply_loader_java_requirement(
    loader: &str,
    version_name: &str,
    required: i32,
) -> i32 {
    let mut required = required;
    if loader == "cleanroom" {
        // LoaderVersion may be embedded in the name (e.g. "...-cleanroom0.5.0").
        let cleanroom_ver = extract_cleanroom_version(version_name);
        if let Some(v) = cleanroom_ver {
            required = required.max(if v < 500 { 21 } else { 25 });
        }
    }
    if loader == "babric" {
        required = required.max(17);
    }
    required
}

/// Parse a cleanroom loader version like "0.5.0" from the version name;
/// returns `Some(major*100 + minor*10 + patch)`-style scaled int, or None.
fn extract_cleanroom_version(name: &str) -> Option<i32> {
    let idx = name.find("cleanroom")?;
    let rest = &name[idx + "cleanroom".len()..];
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let parts: Vec<u32> = digits
        .split('.')
        .filter_map(|p| p.parse().ok())
        .take(3)
        .collect();
    if parts.is_empty() {
        return None;
    }
    let major = parts[0];
    let minor = parts.get(1).copied().unwrap_or(0);
    let patch = parts.get(2).copied().unwrap_or(0);
    Some((major * 100 + minor * 10 + patch) as i32)
}

/// Detect a loader from a VersionDir-style name when `instance.loader` is unset.
fn detect_loader(name: &str) -> Option<&'static str> {
    // VersionDir names are `{gameVersion}-{Loader}_{LoaderVersion}` (e.g.
    // "1.12.2-Forge_14.23.5.2864"), so loaders are followed by '_' not '-'.
    let lower = name.to_ascii_lowercase();
    if lower.contains("-forge_") {
        Some("forge")
    } else if lower.contains("-neoforge_") {
        Some("neoforge")
    } else if lower.contains("-fabric_") {
        Some("fabric")
    } else if lower.contains("-quilt_") {
        Some("quilt")
    } else if lower.contains("-liteloader_") {
        Some("liteloader")
    } else if lower.contains("-optifine_") {
        Some("optifine")
    } else if lower.contains("-cleanroom") {
        Some("cleanroom")
    } else if lower.contains("-legacyfabric_") {
        Some("legacyfabric")
    } else if lower.contains("-babric_") {
        Some("babric")
    } else {
        None
    }
}

fn short_id() -> String {
    let full = format!("{:x}", uuid::Uuid::new_v4());
    full[..12].to_string()
}

/// Parse a loader type string (case-insensitive), mirroring the source
/// loader mapping. Returns None for unknown values.
fn parse_loader(s: &str) -> Option<ModLoaderType> {
    match s.trim().to_ascii_lowercase().as_str() {
        "all" => Some(ModLoaderType::All),
        "forge" => Some(ModLoaderType::Forge),
        "neoforge" => Some(ModLoaderType::NeoForge),
        "fabric" => Some(ModLoaderType::Fabric),
        "quilt" => Some(ModLoaderType::Quilt),
        "liteloader" => Some(ModLoaderType::LiteLoader),
        "optifine" => Some(ModLoaderType::OptiFine),
        "cleanroom" => Some(ModLoaderType::Cleanroom),
        "legacyfabric" => Some(ModLoaderType::LegacyFabric),
        "babric" => Some(ModLoaderType::Babric),
        _ => None,
    }
}

/// Map core errors to backend API errors (mirrors the source middleware:
/// upstream HTTP >=500 -> 502, otherwise -> 500).
fn map_core_error(e: qomicex_core::error::Error) -> ApiError {
    let is_upstream =
        matches!(&e, qomicex_core::error::Error::Http { status: Some(s), .. } if *s >= 500);
    if is_upstream {
        ApiError::upstream(e.to_string())
    } else {
        ApiError::internal(e.to_string())
    }
}

#[cfg(test)]
mod refresh_tests {
    use super::*;

    use qomicex_core::api::auth::AuthProvider;
    use qomicex_core::error::Error;
    use qomicex_core::models::auth::{AuthRequest, AuthResult};

    use crate::services::account::{AccountService, StoredAccount};
    // 复用全局唯一的 env 测试锁：QOMICEX_HOME 是进程全局的，cargo test 并行会互相串扰。
    use crate::services::error_report::tests::ENV_LOCK;

    fn set_env(key: &str, value: impl AsRef<std::ffi::OsStr>) -> Option<std::ffi::OsString> {
        let old = std::env::var_os(key);
        std::env::set_var(key, value);
        old
    }

    fn restore_env(key: &str, old: Option<std::ffi::OsString>) {
        match old {
            Some(v) => std::env::set_var(key, v),
            None => std::env::remove_var(key),
        }
    }

    fn auth_result(success: bool) -> AuthResult {
        AuthResult {
            success,
            username: None,
            access_token: None,
            client_token: None,
            refresh_token: None,
            uuid: None,
            user_type: None,
            expires_at: None,
            error_message: None,
        }
    }

    enum Scenario {
        NoCall,
        Rejected,
        TransportErr,
        Success(AuthResult),
    }

    /// 记录每次收到的 refresh_token 并返回轮换后的新值，用于验证并发刷新
    /// 时第二次调用基于第一次落库的最新令牌而非过期快照。
    struct RotatingAuth {
        seen: std::sync::Mutex<Vec<String>>,
    }

    #[async_trait::async_trait]
    impl AuthProvider for RotatingAuth {
        async fn authenticate(&self, _request: AuthRequest) -> Result<AuthResult, Error> {
            panic!("refresh path must not call authenticate")
        }
        async fn validate(&self, _access_token: &str) -> Result<bool, Error> {
            Ok(true)
        }
        async fn invalidate(&self, _access_token: &str) -> Result<(), Error> {
            Ok(())
        }
        async fn refresh_login(&self, refresh_token: &str) -> Result<AuthResult, Error> {
            let n = {
                let mut seen = self.seen.lock().unwrap();
                seen.push(refresh_token.to_string());
                seen.len()
            };
            let mut r = auth_result(true);
            r.access_token = Some(format!("access-{n}"));
            r.refresh_token = Some(format!("rotated-{n}"));
            Ok(r)
        }
    }

    struct MockAuth {
        scenario: Scenario,
    }

    #[async_trait::async_trait]
    impl AuthProvider for MockAuth {
        async fn authenticate(&self, _request: AuthRequest) -> Result<AuthResult, Error> {
            panic!("refresh path must not call authenticate")
        }
        async fn validate(&self, _access_token: &str) -> Result<bool, Error> {
            Ok(true)
        }
        async fn invalidate(&self, _access_token: &str) -> Result<(), Error> {
            Ok(())
        }
        async fn refresh_login(&self, _refresh_token: &str) -> Result<AuthResult, Error> {
            match &self.scenario {
                Scenario::NoCall => panic!("unexpected refresh_login call"),
                Scenario::Rejected => Ok(auth_result(false)),
                Scenario::TransportErr => Err(Error::Http {
                    message: "connection refused".into(),
                    status: None,
                    source: None,
                }),
                Scenario::Success(r) => Ok(r.clone()),
            }
        }
    }

    fn ms_account() -> StoredAccount {
        StoredAccount {
            name: "Steve".into(),
            uuid: "test-uuid".into(),
            token: String::new(),
            access_token: "stale-token".into(),
            refresh_token: "refresh-token".into(),
            login_method: "Microsoft".into(),
            last_used: 0,
            is_default: true,
            server_url: None,
            oauth_provider: None,
            oauth_refresh_token: None,
        }
    }

    /// Drop 时恢复 QOMICEX_HOME，保证 panic unwind 也不残留进程级环境变量。
    struct EnvGuard(Option<std::ffi::OsString>);
    impl Drop for EnvGuard {
        fn drop(&mut self) {
            restore_env("QOMICEX_HOME", self.0.take());
        }
    }

    fn test_account_service(tag: &str) -> (AccountService, EnvGuard) {
        let tmp = std::env::temp_dir().join(format!(
            "qomicex-refresh-test-{tag}-{}",
            uuid::Uuid::new_v4()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        let old = set_env("QOMICEX_HOME", &tmp);
        (
            AccountService::new().expect("account service"),
            EnvGuard(old),
        )
    }

    #[tokio::test]
    async fn none_account_passthrough() {
        // into_inner：锁被 panic 毒化时仍继续执行，避免连锁失败掩盖根因
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("none");
        let out = refresh_microsoft_token(
            &MockAuth {
                scenario: Scenario::NoCall,
            },
            &accounts,
            None,
        )
        .await
        .unwrap();
        assert!(out.is_none());
    }

    // ---------------- refresh_account_token（issue #145 统一入口） ----------------

    /// 密码登录的 Yggdrasil 账户（无 OAuth 刷新令牌）必须原样放行：
    /// 这是回归防线——若误判为 OAuth 账户会对不存在的刷新令牌发起网络请求。
    #[tokio::test]
    async fn yggdrasil_password_account_passthrough() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("ygg-pwd");
        let mut acc = ms_account();
        acc.login_method = "Yggdrasil".into();
        acc.oauth_provider = None;
        acc.oauth_refresh_token = None;
        let original = acc.clone();
        let out = refresh_account_token(
            &reqwest::Client::new(),
            &MockAuth {
                scenario: Scenario::NoCall,
            },
            &accounts,
            Some(acc),
        )
        .await
        .unwrap();
        assert_eq!(out, Some(original));
    }

    /// 有 oauth_provider 但刷新令牌为空（历史数据/异常态）同样放行，不发网络请求。
    #[tokio::test]
    async fn oauth_account_without_refresh_token_passthrough() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("ygg-oauth-nort");
        let mut acc = ms_account();
        acc.login_method = "Yggdrasil".into();
        acc.oauth_provider = Some("LittleSkin".into());
        acc.oauth_refresh_token = Some(String::new());
        let original = acc.clone();
        let out = refresh_account_token(
            &reqwest::Client::new(),
            &MockAuth {
                scenario: Scenario::NoCall,
            },
            &accounts,
            Some(acc),
        )
        .await
        .unwrap();
        assert_eq!(out, Some(original));
    }

    /// 微软账户经统一入口仍走 core 刷新链（此处为「拒绝」场景 → TOKEN_EXPIRED）。
    #[tokio::test]
    async fn microsoft_via_account_entry_blocks_on_rejected() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("acct-ms-rejected");
        let err = refresh_account_token(
            &reqwest::Client::new(),
            &MockAuth {
                scenario: Scenario::Rejected,
            },
            &accounts,
            Some(ms_account()),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "TOKEN_EXPIRED");
        assert_eq!(err.status, StatusCode::UNAUTHORIZED);
    }

    /// None 账户经统一入口直接返回 None（不触碰网络与锁竞争）。
    #[tokio::test]
    async fn account_entry_none_passthrough() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("acct-none");
        let out = refresh_account_token(
            &reqwest::Client::new(),
            &MockAuth {
                scenario: Scenario::NoCall,
            },
            &accounts,
            None,
        )
        .await
        .unwrap();
        assert!(out.is_none());
    }

    // ------- 多角色共享 OAuth 刷新令牌的传播（issue #145 评审发现） -------

    /// 一次授权签发的多个角色共享同一刷新令牌。旧值轮换后必须同步给其余角色，
    /// 否则它们下次续期会拿着已作废的旧值得到 TOKEN_EXPIRED。
    #[tokio::test]
    async fn propagate_oauth_refresh_token_updates_siblings_only() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("propagate");

        // 合规前置（ADR-117）：没有 Microsoft 账户时不允许新增第三方账户，先播种一个。
        accounts.save_account(&mut ms_account()).await.unwrap();

        let mk = |uuid: &str, provider: Option<&str>, rt: &str| {
            let mut a = ms_account();
            a.uuid = uuid.into();
            a.login_method = "Yggdrasil".into();
            a.oauth_provider = provider.map(str::to_string);
            a.oauth_refresh_token = Some(rt.to_string());
            a
        };

        // 同源同值（应更新）、同源不同值（不应更新）、异源同值（不应更新）
        accounts
            .save_account(&mut mk("a", Some("LittleSkin"), "OLD"))
            .await
            .unwrap();
        accounts
            .save_account(&mut mk("b", Some("LittleSkin"), "OLD"))
            .await
            .unwrap();
        accounts
            .save_account(&mut mk("c", Some("LittleSkin"), "OTHER"))
            .await
            .unwrap();
        accounts
            .save_account(&mut mk("d", Some("OtherSkin"), "OLD"))
            .await
            .unwrap();
        // 密码登录的 Yggdrasil 账户（无 provider）不应被牵连
        accounts
            .save_account(&mut mk("e", None, "OLD"))
            .await
            .unwrap();

        let n = accounts
            .propagate_oauth_refresh_token("LittleSkin", "OLD", "NEW", "a")
            .await
            .unwrap();
        assert_eq!(n, 1, "只应更新同源且持有旧值的 b");

        assert_eq!(
            accounts
                .get_account("b")
                .await
                .unwrap()
                .unwrap()
                .oauth_refresh_token
                .as_deref(),
            Some("NEW")
        );
        // 调用方自身的账户 a 不在此方法职责内
        assert_eq!(
            accounts
                .get_account("c")
                .await
                .unwrap()
                .unwrap()
                .oauth_refresh_token
                .as_deref(),
            Some("OTHER")
        );
        assert_eq!(
            accounts
                .get_account("d")
                .await
                .unwrap()
                .unwrap()
                .oauth_refresh_token
                .as_deref(),
            Some("OLD")
        );
        assert_eq!(
            accounts
                .get_account("e")
                .await
                .unwrap()
                .unwrap()
                .oauth_refresh_token
                .as_deref(),
            Some("OLD")
        );
    }

    /// 新旧值相同 / 旧值为空时是空操作（避免无谓写盘）。
    #[tokio::test]
    async fn propagate_oauth_refresh_token_noop_when_unchanged() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("propagate-noop");
        let n = accounts
            .propagate_oauth_refresh_token("LittleSkin", "SAME", "SAME", "a")
            .await
            .unwrap();
        assert_eq!(n, 0);
        let n = accounts
            .propagate_oauth_refresh_token("LittleSkin", "", "NEW", "a")
            .await
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn yggdrasil_auth_options_do_not_emit_legacy_injector_arg() {
        let mut acc = ms_account();
        acc.login_method = "Yggdrasil".into();
        acc.server_url = Some("https://example.com/api/yggdrasil".into());
        let options = resolve_auth_options(Some(acc));
        // legacy 版本 JSON 会把该字段当 JVM 参数，传 `--authlibInjector=` 会直接
        // 让 JVM 报 Unrecognized option；现由 local_yggdrasil 注入 -javaagent。
        assert!(options.authlib_injector_param.is_none());
        assert_eq!(
            options.server_url.as_deref(),
            Some("https://example.com/api/yggdrasil")
        );
    }

    #[tokio::test]
    async fn non_microsoft_passthrough_without_refresh_call() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("offline");
        let mut acc = ms_account();
        acc.login_method = "Offline".into();
        let original = acc.clone();
        let out = refresh_microsoft_token(
            &MockAuth {
                scenario: Scenario::NoCall,
            },
            &accounts,
            Some(acc),
        )
        .await
        .unwrap();
        assert_eq!(out, Some(original));
    }

    #[tokio::test]
    async fn microsoft_without_refresh_token_passthrough() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("no-rt");
        let mut acc = ms_account();
        acc.refresh_token.clear();
        let original = acc.clone();
        let out = refresh_microsoft_token(
            &MockAuth {
                scenario: Scenario::NoCall,
            },
            &accounts,
            Some(acc),
        )
        .await
        .unwrap();
        assert_eq!(out, Some(original));
    }

    #[tokio::test]
    async fn rejected_refresh_blocks_with_token_expired() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("rejected");
        let result = refresh_microsoft_token(
            &MockAuth {
                scenario: Scenario::Rejected,
            },
            &accounts,
            Some(ms_account()),
        )
        .await;
        assert_eq!(result.unwrap_err().code, "TOKEN_EXPIRED");
    }

    #[tokio::test]
    async fn rate_limited_refresh_falls_back_to_existing_token() {
        // 回归：MC services 链 429 时不得误判 TOKEN_EXPIRED（重登死循环），
        // 应降级放行现有 token，交由下游 MC API 401 判真过期。
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("rate-limited");
        let mut r = auth_result(false);
        r.error_message =
            Some("Response status code does not indicate success: 429 (Too Many Requests).".into());
        let out = refresh_microsoft_token(
            &MockAuth {
                scenario: Scenario::Success(r),
            },
            &accounts,
            Some(ms_account()),
        )
        .await
        .unwrap();
        assert_eq!(out.unwrap().access_token, "stale-token");
    }

    #[tokio::test]
    async fn transport_error_blocks_with_network_error() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("transport");
        let result = refresh_microsoft_token(
            &MockAuth {
                scenario: Scenario::TransportErr,
            },
            &accounts,
            Some(ms_account()),
        )
        .await;
        let err = result.unwrap_err();
        assert_eq!(err.code, "NETWORK_ERROR");
        assert_eq!(err.status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn success_updates_fields_and_persists() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("success");
        accounts.save_account(&mut ms_account()).await.unwrap();

        let mut fresh = auth_result(true);
        fresh.access_token = Some("new-access".into());
        fresh.refresh_token = Some("new-refresh".into());
        // 同一微软账户续期后 uuid 不变（仅 name 可因改名变化），保持原 uuid 走替换路径
        fresh.username = Some("Alex".into());

        let result = refresh_microsoft_token(
            &MockAuth {
                scenario: Scenario::Success(fresh),
            },
            &accounts,
            Some(ms_account()),
        )
        .await;
        let out = result.unwrap().expect("account");
        assert_eq!(out.access_token, "new-access");
        assert_eq!(out.refresh_token, "new-refresh");
        assert_eq!(out.name, "Alex");

        let persisted = accounts.get_account("test-uuid").await.unwrap().unwrap();
        assert_eq!(persisted.access_token, "new-access");
        assert_eq!(persisted.refresh_token, "new-refresh");
    }

    #[tokio::test]
    async fn concurrent_refreshes_serialize_and_read_latest() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (accounts, _env) = test_account_service("race");
        accounts.save_account(&mut ms_account()).await.unwrap();

        let auth = std::sync::Arc::new(RotatingAuth {
            seen: std::sync::Mutex::new(Vec::new()),
        });
        let accounts = std::sync::Arc::new(accounts);
        let a = auth.clone();
        let b = auth.clone();
        let ac = accounts.clone();
        let (r1, r2) = tokio::join!(
            async move { refresh_microsoft_token(a.as_ref(), ac.as_ref(), Some(ms_account())).await },
            async move {
                refresh_microsoft_token(b.as_ref(), accounts.as_ref(), Some(ms_account())).await
            },
        );
        r1.unwrap();
        r2.unwrap();

        let seen = auth.seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        // 第一次基于初始令牌；第二次必须基于第一次轮换并落库后的最新值，
        // 否则旧 refresh_token 覆盖新值会导致后续刷新永久失败
        assert_eq!(seen[0], "refresh-token");
        assert_eq!(seen[1], "rotated-1");
    }
}

#[cfg(test)]
mod update_request_tests {
    use super::*;

    /// `Option<Option<T>>` 的默认反序列化会把 null 当成「没传」，清空设置会被
    /// 静默忽略。`deserialize_double_option` 必须区分三种状态。
    #[test]
    fn double_option_distinguishes_missing_null_and_value() {
        let missing: UpdateInstanceRequest = serde_json::from_str("{}").unwrap();
        assert!(missing.java_path.is_none(), "缺失应为 None");
        assert!(missing.jvm_args.is_none());
        assert!(missing.version_isolation.is_none());
        assert!(missing.remark.is_none());

        assert!(missing.icon.is_none());
        assert!(missing.icon_data.is_none());

        let nulls: UpdateInstanceRequest = serde_json::from_str(
            r#"{"javaPath":null,"jvmArgs":null,"versionIsolation":null,"remark":null,"icon":null,"iconData":null}"#,
        )
        .unwrap();
        assert_eq!(nulls.java_path, Some(None), "显式 null 应表示清除");
        assert_eq!(nulls.jvm_args, Some(None));
        assert_eq!(nulls.version_isolation, Some(None));
        assert_eq!(nulls.remark, Some(None));
        assert_eq!(nulls.icon, Some(None));
        assert_eq!(nulls.icon_data, Some(None));

        let values: UpdateInstanceRequest = serde_json::from_str(
            r#"{"javaPath":"C:/Java/bin/javaw.exe","jvmArgs":"-Xmx8G","versionIsolation":false,"remark":"测试","skipIntegrityCheck":true,"icon":"Grass","iconData":"data:image/png;base64,AAAA"}"#,
        )
        .unwrap();
        assert_eq!(values.icon, Some(Some("Grass".to_string())));
        assert_eq!(
            values.icon_data,
            Some(Some("data:image/png;base64,AAAA".to_string()))
        );
        assert_eq!(
            values.java_path,
            Some(Some("C:/Java/bin/javaw.exe".to_string()))
        );
        assert_eq!(values.jvm_args, Some(Some("-Xmx8G".to_string())));
        assert_eq!(values.version_isolation, Some(Some(false)));
        assert_eq!(values.remark, Some(Some("测试".to_string())));
        assert_eq!(values.skip_integrity_check, Some(true));
    }

    #[test]
    fn blank_text_normalizes_to_clear() {
        assert_eq!(normalize_optional_text("   ".to_string()), None);
        assert_eq!(
            normalize_optional_text(" -Xmx8G ".to_string()),
            Some("-Xmx8G".to_string())
        );
    }

    #[test]
    fn android_renderer_update_fields_distinguish_missing_null_and_value() {
        let missing: UpdateInstanceRequest = serde_json::from_str("{}").unwrap();
        assert!(missing.android_renderer.is_none());
        assert!(missing.android_resolution_scale.is_none());
        assert!(missing.android_max_frame_rate.is_none());

        let nulls: UpdateInstanceRequest = serde_json::from_str(
            r#"{"androidRenderer":null,"androidResolutionScale":null,"androidMaxFrameRate":null}"#,
        )
        .unwrap();
        assert_eq!(nulls.android_renderer, Some(None));
        assert_eq!(nulls.android_resolution_scale, Some(None));
        assert_eq!(nulls.android_max_frame_rate, Some(None));

        let values: UpdateInstanceRequest = serde_json::from_str(
            r#"{"androidRenderer":" zink ","androidResolutionScale":75,"androidMaxFrameRate":0}"#,
        )
        .unwrap();
        assert_eq!(
            normalize_android_renderer(values.android_renderer.unwrap()).unwrap(),
            Some("zink".to_string())
        );
        assert_eq!(values.android_resolution_scale, Some(Some(75)));
        assert_eq!(values.android_max_frame_rate, Some(Some(0)));
        assert_eq!(
            normalize_android_renderer(Some("   ".into())).unwrap(),
            None
        );
        assert!(normalize_android_renderer(Some("../evil".into())).is_err());
    }

    /// 图标名会被拼进 `/instances-icons/{name}.png`：分隔符、`..`、空串、
    /// 以及没有被包进资源的名字都必须拒绝（否则界面显示破图）。
    #[test]
    fn icon_name_accepts_only_builtin_names() {
        for ok in ["Grass", "NeoForge", "TNT", "GrassPath.png"] {
            assert!(normalize_icon_name(ok).is_ok(), "{ok} 应被接受");
        }
        assert_eq!(
            normalize_icon_name("GrassPath.png").unwrap(),
            "GrassPath",
            "尾部 .png 应去掉"
        );
        for bad in ["", "   ", "../x", "a/b", "a\\b", "NotAnIcon"] {
            assert!(
                normalize_icon_name(bad).is_err(),
                "{bad:?} 必须拒绝（路径穿越/空/未打包）"
            );
        }
        assert!(
            normalize_icon_name(&"a".repeat(33)).is_err(),
            "超长名称必须拒绝"
        );
    }

    /// 只有 IHDR、没有 IDAT 的截断 PNG：头部合法但解码必须失败。
    fn truncated_png(width: u32, height: u32) -> String {
        use base64::Engine as _;
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    }

    fn encoded_png(width: u32, height: u32) -> String {
        use base64::Engine as _;
        let mut data = vec![0u8; (width * height * 4) as usize];
        for (i, b) in data.iter_mut().enumerate() {
            *b = (i % 251) as u8;
        }
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&data).unwrap();
        }
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(out)
        )
    }

    #[test]
    fn icon_data_accepts_only_decodable_small_png() {
        // 1x1 真实 PNG
        assert!(normalize_icon_data(
            "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
        )
        .is_ok());
        assert!(normalize_icon_data(&encoded_png(256, 256)).is_ok());
        for bad in [
            "https://example.com/icon.png",
            "data:image/jpeg;base64,/9j/4A==",
            "data:image/gif;base64,R0lGODlh",
            "data:image/webp;base64,UklGRgAAAABXRUJQ",
            "data:image/svg+xml;base64,PHN2Zz4=",
            "data:image/png;base64,",
            "not a data uri",
            // 签名不匹配 / base64 无效：存进去只会渲染成破图。
            "data:image/png;base64,AAAA",
            "data:image/png;base64,!!@@",
        ] {
            assert!(normalize_icon_data(bad).is_err(), "{bad:?} 必须拒绝");
        }
        // 头部合法但数据缺失：解码失败必须拒绝，不能原样存进 instances.json。
        assert!(normalize_icon_data(&truncated_png(128, 128)).is_err());
        // 解码尺寸过大会让 webview 分配几十 MB：即使编码后很小也必须拒绝。
        assert!(normalize_icon_data(&truncated_png(4096, 4096)).is_err());
    }
}

#[cfg(test)]
mod create_request_tests {
    use super::*;

    const PNG_1X1: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

    fn request(icon: Option<&str>, icon_data: Option<&str>) -> CreateInstanceRequest {
        let mut value = serde_json::json!({
            "name": "icon-test",
            "gameVersion": "1.20.1",
            "gameDir": ".minecraft",
        });
        if let Some(icon) = icon {
            value["icon"] = serde_json::json!(icon);
        }
        if let Some(data) = icon_data {
            value["iconData"] = serde_json::json!(data);
        }
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn create_request_carries_validated_icon_fields() {
        let inst = build_instance(request(Some("GrassPath.png"), Some(PNG_1X1))).unwrap();
        assert_eq!(inst.icon.as_deref(), Some("GrassPath"));
        assert_eq!(inst.icon_data.as_deref(), Some(PNG_1X1));
    }

    #[test]
    fn create_request_accepts_missing_icon_fields() {
        let inst = build_instance(request(None, None)).unwrap();
        assert!(inst.icon.is_none());
        assert!(inst.icon_data.is_none());
    }

    #[test]
    fn create_request_rejects_invalid_icon_fields() {
        let err = build_instance(request(Some("../evil"), None)).unwrap_err();
        assert_eq!(err.code, "INSTANCE_ICON_INVALID");
        let err = build_instance(request(None, Some("https://example.com/icon.png"))).unwrap_err();
        assert_eq!(err.code, "INSTANCE_ICON_INVALID");
    }
}

#[cfg(test)]
mod java_resolution_tests {
    use super::*;
    use crate::services::error_report::tests::ENV_LOCK;

    /// 伪造一个只有 `release` + 空可执行文件的运行时（探测只读 release，不执行进程）。
    fn write_fake_java(home: &std::path::Path, major: i32) -> String {
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join(if cfg!(windows) { "java.exe" } else { "java" });
        std::fs::write(&exe, b"").unwrap();
        std::fs::write(
            home.join("release"),
            format!("JAVA_VERSION=\"{major}.0.1\"\nOS_ARCH=\"x86_64\"\n"),
        )
        .unwrap();
        exe.to_string_lossy().into_owned()
    }

    /// 自动选择必须和手动选择器同源：只注册在自定义列表（`java-runtimes.json`）里的
    /// Java 21 也要被选中，而不是因为 quick 扫描为空就报"未找到"（issue #498）。
    #[tokio::test]
    async fn resolve_java_path_uses_registered_custom_runtimes() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let root = std::env::temp_dir().join(format!("qomicex-java-auto-{}", uuid::Uuid::new_v4()));
        let mut entries = Vec::new();
        for major in [8, 17, 21] {
            let exe = write_fake_java(&root.join(format!("jdk{major}")), major);
            entries.push(serde_json::json!({ "path": exe }));
        }
        std::fs::create_dir_all(root.join("QML")).unwrap();
        std::fs::write(
            root.join("QML").join("java-runtimes.json"),
            serde_json::to_string(&entries).unwrap(),
        )
        .unwrap();

        let game_dir = root.join("game");
        let name = "1.21.1-Forge-47.4.20";
        let version_dir = game_dir.join("versions").join(name);
        std::fs::create_dir_all(&version_dir).unwrap();
        std::fs::write(
            version_dir.join(format!("{name}.json")),
            r#"{"javaVersion":{"majorVersion":21}}"#,
        )
        .unwrap();

        let old_home = std::env::var_os("QOMICEX_HOME");
        std::env::set_var("QOMICEX_HOME", &root);
        let core = crate::test_support::core();
        let picked = resolve_java_path(&core, &game_dir.to_string_lossy(), name, &None).await;
        let picked_major = picked.as_ref().ok().and_then(|p| {
            core.java_provider()
                .java_major_from_path(std::path::Path::new(p))
        });
        match old_home {
            Some(v) => std::env::set_var("QOMICEX_HOME", v),
            None => std::env::remove_var("QOMICEX_HOME"),
        }
        let _ = std::fs::remove_dir_all(&root);

        let picked = picked.expect("应选中自定义列表里的 Java 21");
        assert_eq!(picked_major, Some(21), "选中的不是 Java 21: {picked}");
    }

    #[tokio::test]
    async fn resolve_java_path_prefers_compatible_default_java() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let root =
            std::env::temp_dir().join(format!("qomicex-java-default-{}", uuid::Uuid::new_v4()));
        let default_dir = root.join("default17");
        let default_exe = write_fake_java(&default_dir, 17);
        let custom_exe = write_fake_java(&root.join("custom21"), 21);
        std::fs::create_dir_all(root.join("QML")).unwrap();
        std::fs::write(
            root.join("QML").join("java-runtimes.json"),
            serde_json::to_string(&vec![serde_json::json!({ "path": custom_exe.clone() })])
                .unwrap(),
        )
        .unwrap();
        let settings = serde_json::json!({
            "gameDir": ".minecraft",
            "downloadThreads": 64,
            "versionIsolation": true,
            "closeAfterLaunch": false,
            "defaultMaxMemory": 4096,
            "jvmArgs": "",
            "language": "zh-CN",
            "defaultJavaPath": default_dir.to_string_lossy(),
            "downloadTimeout": 60,
            "translationProvider": "index",
            "cornerRadius": 8,
            "windowCorners": true,
            "curseforgeVersionFetchConcurrency": 10,
            "curseforgeVersionCacheTtlSeconds": 300
        });
        std::fs::write(root.join("QML").join("settings.json"), settings.to_string()).unwrap();

        let game_dir = root.join("game");
        for (name, major) in [("1.20.1", 17), ("1.21.1", 21)] {
            let version_dir = game_dir.join("versions").join(name);
            std::fs::create_dir_all(&version_dir).unwrap();
            std::fs::write(
                version_dir.join(format!("{name}.json")),
                format!(r#"{{"javaVersion":{{"majorVersion":{major}}}}}"#),
            )
            .unwrap();
        }

        let old_home = std::env::var_os("QOMICEX_HOME");
        std::env::set_var("QOMICEX_HOME", &root);
        let core = crate::test_support::core();
        let picked_17 =
            resolve_java_path(&core, &game_dir.to_string_lossy(), "1.20.1", &None).await;
        let picked_21 =
            resolve_java_path(&core, &game_dir.to_string_lossy(), "1.21.1", &None).await;
        let picked_21_major = picked_21.as_ref().ok().and_then(|p| {
            core.java_provider()
                .java_major_from_path(std::path::Path::new(p))
        });
        match old_home {
            Some(v) => std::env::set_var("QOMICEX_HOME", v),
            None => std::env::remove_var("QOMICEX_HOME"),
        }
        let _ = std::fs::remove_dir_all(&root);

        let picked_17 = picked_17.expect("默认 Java 17 应生效");
        assert_eq!(picked_17, default_exe);
        assert_eq!(
            picked_21_major,
            Some(21),
            "应回落选择 Java 21: {picked_21:?}"
        );
    }
}
