// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Instance files endpoints.
//!
//! Provides per-instance local file management for a single instance's
//! category directories (mods, resourcepacks, shaderpacks, datapacks,
//! screenshots, saves) plus metadata enumeration. Path resolution follows the
//! version-isolation rules in AGENTS.md: isolated categories live under
//! `{gameDir}/versions/{inst.Name}/{sub}`, otherwise directly under
//! `{gameDir}/{sub}`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use axum::extract::{DefaultBodyLimit, FromRef, Multipart, Path as AxumPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use qomicex_core::api::options::OptionsProvider;
use qomicex_core::models::expansion::curseforge::mod_loader_type;
use qomicex_core::models::expansion::local::LevelDatSettings;
use qomicex_core::models::local::OptionViewItem;
use qomicex_core::util::command_line::split_command_line;
use qomicex_core::util::version::compare_versions;

use crate::error::{ApiError, ApiResult};
use crate::services::instance::InstanceService;
use crate::services::launch_tracker::LaunchTracker;
use crate::services::schematic_assets;
use crate::settings;
use crate::state::SharedState;

// =====================================================================
// DTO (matching Models/InstanceFilesDtos.cs, camelCase)
// =====================================================================

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ModLoadProgressDto {
    current: i32,
    total: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileEntryDto {
    name: String,
    size: i64,
    last_modified: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    created: Option<String>,
    is_directory: bool,
    extension: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModMetadataDto {
    file_name: String,
    name: String,
    version: String,
    description: String,
    authors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon_base64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    curse_forge_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modrinth_id: Option<String>,
    /// Modrinth 版本（文件）id（enrich 反查后填充）
    #[serde(skip_serializing_if = "Option::is_none")]
    modrinth_version_id: Option<String>,
    /// CurseForge 文件 id（enrich 反查后填充）
    #[serde(skip_serializing_if = "Option::is_none")]
    curse_forge_file_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mcmod_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chinese_name: Option<String>,
    active: bool,
    file_size: i64,
    last_modified: String,
    /// 模组自身声明的 mod id（issue #165：依赖闭包判定的键）
    #[serde(default)]
    mod_id: String,
    /// 强制前置依赖（issue #165）；前端据此标出「缺失依赖」。
    /// `default` 保证旧缓存文件反序列化不失败。
    #[serde(default)]
    dependencies: Vec<ModDependencyDto>,
    /// 本 jar 额外提供的 mod id（issue #165：嵌套 Jar-in-Jar 子模块，
    /// 典型如 `fabric-api` 提供 `fabric-lifecycle-events-v1` 等）。不含自身 modId。
    #[serde(default)]
    provides_ids: Vec<String>,
}

/// 单条强制前置依赖（对应 core `ModDependencyInfo`，issue #165）。
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModDependencyDto {
    /// 被依赖的 mod id
    mod_id: String,
    /// 版本约束谓词；无约束 → 空串
    #[serde(default)]
    version_range: String,
}

/// POST /instance/{id}/files/mods/change-version body (source:
/// ChangeModVersionRequest). Ported late: the Rust rewrite shipped without this
/// route, so the frontend's 更换版本 action hit a router-level 404 and silently
/// did nothing (issue #117).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangeModVersionRequest {
    /// 现有 mod 文件名（旧版本，下载前先删除；含 .disabled 变体）。
    file_name: String,
    download_url: String,
    /// 新版本文件名（与 file_name 同名时视为原地重下）。
    new_file_name: String,
}

/// POST /instance/{id}/files/mods/install body (source: InstallModRequest).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallModRequest {
    download_url: String,
    file_name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ResourcePackMetadataDto {
    file_name: String,
    name: String,
    description: String,
    version: String,
    pack_format: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon_base64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    curse_forge_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modrinth_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShaderMetadataDto {
    file_name: String,
    name: String,
    description: String,
    version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon_base64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    curse_forge_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modrinth_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DataPackMetadataDto {
    file_name: String,
    name: String,
    description: String,
    version: String,
    pack_format: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon_base64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    curse_forge_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modrinth_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScreenshotMetadataDto {
    file_name: String,
    file_path: String,
    created_at: String,
    file_size: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SaveMetadataDto {
    name: String,
    file_path: String,
    last_played: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon_base64: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveCopyRequest {
    name: String,
    new_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveRenameRequest {
    old_name: String,
    new_name: String,
}

/// POST /instance/{id}/schematics/assets — blocks to extract (full names like
/// "minecraft:stone_bricks").
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SchematicAssetsRequest {
    blocks: Vec<String>,
}

/// 单个原理图文件最大体积（导入 / 预览字节下载上限）。
const SCHEMATIC_MAX_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Deserialize, Default)]
struct NameQuery {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize, Default)]
struct CategoryQuery {
    #[serde(default)]
    category: Option<String>,
}

#[derive(Deserialize, Default)]
struct AddressQuery {
    #[serde(default)]
    address: Option<String>,
}

#[derive(Deserialize, Default)]
struct IpQuery {
    #[serde(default)]
    ip: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddServerRequest {
    name: Option<String>,
    ip: Option<String>,
}

/// 服务器条目 DTO（C# OldServerEntryDto，camelCase）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OldServerEntryDto {
    name: String,
    ip: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon_base64: Option<String>,
    accept_textures: bool,
}

// =====================================================================
// In-memory mod-load progress store (C# ModLoadProgressStore)
// =====================================================================

static MOD_PROGRESS: LazyLock<Mutex<HashMap<String, ModLoadProgressDto>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn set_progress(id: &str, current: i32, total: i32) {
    if let Ok(mut m) = MOD_PROGRESS.lock() {
        m.insert(id.to_string(), ModLoadProgressDto { current, total });
    }
}

fn remove_progress(id: &str) {
    if let Ok(mut m) = MOD_PROGRESS.lock() {
        m.remove(id);
    }
}

// =====================================================================
// Mods list disk cache (6h TTL) + stale-while-revalidate refresh lock
// =====================================================================

const MODS_CACHE_TTL_SECS: i64 = 6 * 3600;
/// 扫描结果为空时的短缓存：避免临时失败（网络抖动/目录错位）把空列表冻结 6 小时。
const MODS_CACHE_EMPTY_TTL_SECS: i64 = 5 * 60;
/// mods 缓存结构版本（issue #165）：新增 modId / dependencies 字段后，旧缓存文件
/// 反序列化虽因 `#[serde(default)]` 不报错，但缺依赖数据 → 依赖警告最长 6 小时不出现。
/// 版本号不一致一律视为 miss，强制重扫一次。
/// v3：新增 `providesIds`（嵌套 Jar-in-Jar 子模块 id）——旧缓存缺该字段会把
/// `fabric-api` 的子模块判成缺失，造成误报，必须一并失效。
/// v4：mcmod.info 世代（1.12.2）补全 modId / requiredMods / @Mod 注解硬依赖——
/// 旧缓存的 modId/dependencies 恒为空，必须失效重扫。
/// v5：jar 元数据解析按实例 loader 选侧（issue #255）——旧缓存里 Forge 实例的
/// dependencies 取自 fabric.mod.json，含着 `fabric`/`fabricloader` 等 Fabric 侧依赖，
/// 不失效就会继续误报「缺少 fabric 前置」。
/// v6：解析 `provides` 别名（issue #373）——旧缓存的 providesIds 只有嵌套 jar id，
/// FFAPI 声明的 `fabric` / `fabric-api` 匹配不上，不失效会继续误报「缺少 Fabric API」。
/// v8：嵌套 jar 的别名也计入 providesIds，旧列表需随 core 的单文件缓存一起失效。
const MODS_CACHE_SCHEMA: u32 = 8;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModsCacheEntry {
    fetched_at: i64,
    entries: Vec<ModMetadataDto>,
    /// 缓存有效期（秒）；缺省 = MODS_CACHE_TTL_SECS（兼容旧缓存文件）。
    #[serde(default)]
    ttl_secs: Option<i64>,
    /// 写入时 mods 目录内容指纹；命中时与当前目录比对，不一致视为过期。
    /// 缺省 = 未记录（兼容旧缓存文件 → 直接 miss 重扫）。
    #[serde(default)]
    dir_signature: Option<u64>,
    /// 写入时的缓存结构版本；缺省/不匹配 = 旧结构（无依赖数据）→ miss。
    #[serde(default)]
    schema: Option<u32>,
    /// 写入时的实例加载器（issue #255）：jar 元数据按加载器选侧，实例换加载器（如
    /// Forge → Fabric）后解析结果不同，而目录签名不变、TTL 未到，不校验就会继续返回
    /// 按旧加载器解析的依赖（评审 sourcery 指出）。缺省 = 未记录 → miss 重扫。
    #[serde(default)]
    loader: Option<String>,
}

static REFRESH_LOCK: LazyLock<Mutex<HashMap<String, ()>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn mods_cache_path(data_dir: &Path, instance_id: &str) -> PathBuf {
    data_dir
        .join("QML")
        .join("mods-cache")
        .join(format!("{instance_id}-mods.json"))
}

fn read_mods_cache(
    data_dir: &Path,
    instance_id: &str,
    expected_signature: u64,
    expected_loader: Option<&str>,
) -> Option<Vec<ModMetadataDto>> {
    let path = mods_cache_path(data_dir, instance_id);
    let bytes = std::fs::read(path).ok()?;
    let cache: ModsCacheEntry = serde_json::from_slice(&bytes).ok()?;
    let now = now_secs();
    let ttl = cache.ttl_secs.unwrap_or(MODS_CACHE_TTL_SECS);
    // 结构版本不符（写了依赖字段之前的旧缓存）→ miss，强制重扫补齐依赖数据。
    if cache.schema != Some(MODS_CACHE_SCHEMA) {
        return None;
    }
    // 加载器变了（issue #255）→ 解析侧随之改变，必须重扫；比较时忽略大小写与首尾空白
    if !loader_matches(cache.loader.as_deref(), expected_loader) {
        return None;
    }
    // TTL 内还须目录指纹一致：用户在文件系统增删/改名/移动 mod 后立即失效。
    if now - cache.fetched_at < ttl && cache.dir_signature == Some(expected_signature) {
        Some(cache.entries)
    } else {
        None
    }
}

/// 缓存的写入加载器与当前实例加载器是否一致（issue #255）。
/// 两者都需要按「解析侧」等价比较：core 对 forge/neoforge/cleanroom 分派不同解析顺序，
/// 而 `fabric` 与未知都归入 Fabric 侧，故不能只做字符串相等。
fn loader_matches(cached: Option<&str>, current: Option<&str>) -> bool {
    fn side(loader: Option<&str>) -> &'static str {
        match loader
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("neoforge") => "neoforge",
            Some("forge") | Some("cleanroom") => "forge",
            _ => "fabric",
        }
    }
    side(cached) == side(current)
}

fn read_mods_cache_stale(
    data_dir: &Path,
    instance_id: &str,
    expected_signature: u64,
    expected_loader: Option<&str>,
) -> Option<Vec<ModMetadataDto>> {
    let path = mods_cache_path(data_dir, instance_id);
    let bytes = std::fs::read(path).ok()?;
    let cache: ModsCacheEntry = serde_json::from_slice(&bytes).ok()?;
    // 结构版本不符 → 连 stale 都不给：依赖数据缺失的列表若先返回再后台刷新，
    // 用户会看到「无缺失依赖」的错误结论，故宁可同步重扫。
    if cache.schema != Some(MODS_CACHE_SCHEMA) {
        return None;
    }
    // 加载器不符 → 同上，宁可同步重扫也不返回按旧加载器解析的依赖（issue #255）
    if !loader_matches(cache.loader.as_deref(), expected_loader) {
        return None;
    }
    // 仅"目录未动、纯 TTL 过期"走 stale-while-revalidate；
    // 签名不一致说明用户刚改过文件，必须同步重扫（见调用方）。
    if cache.dir_signature != Some(expected_signature) {
        return None;
    }
    Some(cache.entries)
}

fn write_mods_cache(
    data_dir: &Path,
    instance_id: &str,
    entries: Vec<ModMetadataDto>,
    ttl_secs: i64,
    dir_signature: u64,
    loader: Option<&str>,
) {
    let path = mods_cache_path(data_dir, instance_id);
    if let Some(dir) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            tracing::warn!("mods cache: create dir failed: {e}");
        }
    }
    let cache = ModsCacheEntry {
        fetched_at: now_secs(),
        entries,
        ttl_secs: Some(ttl_secs),
        dir_signature: Some(dir_signature),
        schema: Some(MODS_CACHE_SCHEMA),
        // issue #255：记录解析所用的加载器，命中时比对（实例换加载器即失效）
        loader: loader.map(str::to_string),
    };
    if let Ok(json) = serde_json::to_vec(&cache) {
        let _ = std::fs::write(path, json);
    }
}

fn publish_mods_cache(
    data_dir: &Path,
    instance_id: &str,
    entries: Vec<ModMetadataDto>,
    ttl_secs: i64,
    signature_before: u64,
    signature_after: u64,
    loader: Option<&str>,
) -> bool {
    if signature_before != signature_after {
        return false;
    }
    write_mods_cache(
        data_dir,
        instance_id,
        entries,
        ttl_secs,
        signature_after,
        loader,
    );
    true
}
/// Mods 目录内容指纹：全部文件 (文件名, 大小, mtime) 排序后哈希。
/// 目录不存在/读失败 → 空列表的哈希（与"空目录"一致，安全侧）。
fn mods_dir_signature(r: &Resolved) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut items: Vec<(String, u64, i64)> = std::fs::read_dir(category_dir(r, "mods"))
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let md = e.metadata().ok()?;
                    if !md.is_file() {
                        return None;
                    }
                    let mtime = md
                        .modified()
                        .ok()?
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()?
                        .as_secs() as i64;
                    Some((
                        e.file_name().to_string_lossy().into_owned(),
                        md.len(),
                        mtime,
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    items.sort();
    let mut h = DefaultHasher::new();
    items.hash(&mut h);
    h.finish()
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// =====================================================================
// Mods update-check disk cache (6h TTL) — 独立于 mods-cache。
// 结构见 ModUpdateEntryDto；check-updates 缓存命中直接返回，不联网。
// =====================================================================

const UPDATE_CACHE_TTL_SECS: i64 = 6 * 3600;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateCacheEntry {
    fetched_at: i64,
    updates: Vec<ModUpdateEntryDto>,
    /// 写入时的实例加载器（issue #255 评审补充）：`PUT /instance/{id}` 可以只改 loader，
    /// 而 `refresh_mod_updates` 按 loader 扫描模组、按 loader 筛选远程版本，命中则用
    /// 旧 loader 的清单做「删旧文件 + 下载新文件」。文件名/目录签名/TTL 都不变，
    /// 故必须单独校验。缺省（旧缓存）= None，与任何当前 loader 比较都按侧不同处理。
    #[serde(default)]
    loader: Option<String>,
}

fn update_cache_path(data_dir: &Path, instance_id: &str) -> PathBuf {
    data_dir
        .join("QML")
        .join("mods-update-cache")
        .join(format!("{instance_id}-updates.json"))
}

/// 更新检查缓存条目是否可按当前加载器复用（与 `ModsCacheEntry` 同一判定口径：
/// 按解析侧等价比较，见 [`loader_matches`]）。
fn update_cache_usable(cache: &UpdateCacheEntry, current_loader: Option<&str>) -> bool {
    loader_matches(cache.loader.as_deref(), current_loader)
}

fn dedup_mod_updates(updates: &mut Vec<ModUpdateEntryDto>) {
    let mut index_by_file: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    let mut deduped = Vec::with_capacity(updates.len());
    for entry in updates.drain(..) {
        match index_by_file.get(&entry.file_name).copied() {
            None => {
                index_by_file.insert(entry.file_name.clone(), deduped.len());
                deduped.push(entry);
            }
            Some(idx) if deduped[idx].download_url.is_empty() && !entry.download_url.is_empty() => {
                deduped[idx] = entry;
            }
            Some(_) => {}
        }
    }
    *updates = deduped;
}

fn read_update_cache(
    data_dir: &Path,
    instance_id: &str,
    current_loader: Option<&str>,
) -> Option<UpdateCacheEntry> {
    let path = update_cache_path(data_dir, instance_id);
    let bytes = std::fs::read(path).ok()?;
    let mut cache: UpdateCacheEntry = serde_json::from_slice(&bytes).ok()?;
    // 加载器变了（如 Forge → Fabric）→ 清单是按旧加载器筛出来的，不得复用
    if !update_cache_usable(&cache, current_loader) {
        return None;
    }
    let now = now_secs();
    if now - cache.fetched_at < UPDATE_CACHE_TTL_SECS {
        dedup_mod_updates(&mut cache.updates);
        Some(cache)
    } else {
        None
    }
}

fn read_update_cache_stale(
    data_dir: &Path,
    instance_id: &str,
    current_loader: Option<&str>,
) -> Option<UpdateCacheEntry> {
    let path = update_cache_path(data_dir, instance_id);
    let bytes = std::fs::read(path).ok()?;
    let mut cache: UpdateCacheEntry = serde_json::from_slice(&bytes).ok()?;
    // stale 分支同样要拒绝：返回按旧加载器的清单会让前端把错误的「可更新」标记
    // 贴到当前实例上。
    if !update_cache_usable(&cache, current_loader) {
        return None;
    }
    dedup_mod_updates(&mut cache.updates);
    Some(cache)
}

fn write_update_cache(
    data_dir: &Path,
    instance_id: &str,
    updates: Vec<ModUpdateEntryDto>,
    loader: Option<&str>,
) {
    let path = update_cache_path(data_dir, instance_id);
    if let Some(dir) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            tracing::warn!("mods update cache: create dir failed: {e}");
        }
    }
    let cache = UpdateCacheEntry {
        fetched_at: now_secs(),
        updates,
        // 记录生成本次清单所用加载器，供命中时比对
        loader: loader.map(str::to_string),
    };
    if let Ok(json) = serde_json::to_vec(&cache) {
        let _ = std::fs::write(path, json);
    }
}

async fn refresh_mods_cache(
    state: &SharedState,
    instance_id: &str,
) -> ApiResult<Vec<ModMetadataDto>> {
    let r = resolve(instance_id, state)?;
    let signature_before = mods_dir_signature(&r);
    let mods = state
        .core
        .local_resource_provider()
        .create_mods_with_loader(
            r.game_dir.to_str().unwrap_or_default(),
            &r.version,
            r.isolated,
            &state.curse_forge_api_key,
            r.loader.as_deref(),
        );
    let mut list = mods.get_mod_list(None).await.map_err(map_core_error)?;
    mods.enrich_mod_ids(&mut list).await;
    let mut dtos = map_mod_dtos(&list);
    fill_remote_icons(&state.http_client, &state.curse_forge_api_key, &mut dtos).await;
    let mcmod = crate::endpoints::mcmod::mcmod_data();
    let result: Vec<ModMetadataDto> = dtos
        .iter()
        .map(|d| {
            let cn = mcmod.lookup_with_id(&d.name);
            let cn = cn.or_else(|| {
                let local_name = list
                    .iter()
                    .find(|m| {
                        Path::new(&m.file_path)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            == Some(d.file_name.clone())
                    })
                    .map(|m| m.name.clone())
                    .unwrap_or_default();
                mcmod.lookup_with_id(&local_name)
            });
            ModMetadataDto {
                file_name: d.file_name.clone(),
                name: d.name.clone(),
                version: d.version.clone(),
                description: d.description.clone(),
                authors: d.authors.clone(),
                icon_url: d.icon_url.clone(),
                icon_base64: d.icon_base64.clone(),
                curse_forge_id: d.curse_forge_id,
                modrinth_id: d.modrinth_id.clone(),
                modrinth_version_id: d.modrinth_version_id.clone(),
                curse_forge_file_id: d.curse_forge_file_id,
                source: d.source.clone(),
                mcmod_id: cn.as_ref().map(|(_, id)| *id),
                chinese_name: cn.as_ref().map(|(c, _)| c.clone()),
                active: d.active,
                file_size: d.file_size,
                last_modified: d.last_modified.clone(),
                mod_id: d.mod_id.clone(),
                dependencies: d.dependencies.clone(),
                provides_ids: d.provides_ids.clone(),
            }
        })
        .collect();
    // 空结果只写短缓存（临时失败不冻结 6 小时）；非空结果写 6h 长缓存。
    let ttl = if result.is_empty() {
        MODS_CACHE_EMPTY_TTL_SECS
    } else {
        MODS_CACHE_TTL_SECS
    };
    let signature_after = mods_dir_signature(&r);
    publish_mods_cache(
        &state.data_dir,
        instance_id,
        result.clone(),
        ttl,
        signature_before,
        signature_after,
        r.loader.as_deref(),
    );
    Ok(result)
}

fn loader_provided_ids(
    loader: Option<&str>,
    version: Option<&str>,
    jvm_args: Option<&str>,
) -> Vec<&'static str> {
    let loader = loader.unwrap_or_default().trim().to_ascii_lowercase();
    let (minimum, alias) = match loader.as_str() {
        "fabric" => ("0.15.0", true),
        "quilt" => ("0.23.0", true),
        "neoforge" => ("20.2.84-beta", false),
        _ => return Vec::new(),
    };
    if !version.is_some_and(|version| {
        compare_versions(version, minimum).is_some_and(|ordering| ordering.is_ge())
    }) {
        return Vec::new();
    }
    if loader == "quilt" {
        const PROPERTY: &str = "loader.disable_builtin_mixin_extras";
        let last_is_true = jvm_args
            .map(split_command_line)
            .into_iter()
            .flatten()
            .rev()
            .find_map(|arg| {
                let suffix = arg.strip_prefix("-D")?.strip_prefix(PROPERTY)?;
                if suffix.is_empty() {
                    Some(false)
                } else {
                    Some(suffix.strip_prefix('=')?.eq_ignore_ascii_case("true"))
                }
            });
        if last_is_true == Some(true) {
            return Vec::new();
        }
    }
    if alias {
        vec!["mixinextras", "com_github_llamalad7_mixinextras"]
    } else {
        vec!["mixinextras"]
    }
}

// =====================================================================
// Router (C# MapGroup prefix is "/api/instance/{id}/files")
// =====================================================================

pub fn router() -> Router<SharedState> {
    Router::new()
        // mods
        .route("/instance/{id}/files/mods", get(list_mods))
        .route("/instance/{id}/files/mods/count", get(mods_count))
        .route("/instance/{id}/files/mods/progress", get(mods_progress))
        .route("/instance/{id}/files/installed-names", get(installed_names))
        .route("/instance/{id}/files/mods/metadata", get(mods_metadata))
        .route(
            "/instance/{id}/files/mods/loader-provided-ids",
            get(mods_loader_provided_ids),
        )
        .route("/instance/{id}/files/mods/enrich", post(mods_enrich))
        .route("/instance/{id}/files/mods/enable", post(enable_mod))
        .route("/instance/{id}/files/mods/disable", post(disable_mod))
        .route("/instance/{id}/files/mods/install", post(install_mod))
        .route(
            "/instance/{id}/files/mods/change-version",
            post(change_mod_version),
        )
        .route(
            "/instance/{id}/files/mods/batch-enable",
            post(batch_enable_mods),
        )
        .route(
            "/instance/{id}/files/mods/batch-disable",
            post(batch_disable_mods),
        )
        .route(
            "/instance/{id}/files/mods/batch-delete",
            post(batch_delete_mods),
        )
        .route("/instance/{id}/files/mods", delete(delete_mod))
        .route(
            "/instance/{id}/files/mods/update-cache",
            get(mods_update_cache).delete(mods_update_cache_invalidate),
        )
        .route(
            "/instance/{id}/files/mods/check-updates",
            get(check_mod_updates),
        )
        .route(
            "/instance/{id}/files/mods/batch-update",
            post(batch_update_mods),
        )
        .route("/instance/{id}/files/import-local", post(import_local))
        // resourcepacks
        .route(
            "/instance/{id}/files/resourcepacks",
            get(list_resourcepacks),
        )
        .route(
            "/instance/{id}/files/resourcepacks/metadata",
            get(resourcepacks_metadata),
        )
        .route(
            "/instance/{id}/files/resourcepacks",
            delete(delete_resourcepack),
        )
        // shaderpacks
        .route("/instance/{id}/files/shaderpacks", get(list_shaderpacks))
        .route(
            "/instance/{id}/files/shaderpacks/metadata",
            get(shaderpacks_metadata),
        )
        .route(
            "/instance/{id}/files/shaderpacks",
            delete(delete_shaderpack),
        )
        // datapacks
        .route("/instance/{id}/files/datapacks", get(list_datapacks))
        .route(
            "/instance/{id}/files/datapacks/metadata",
            get(datapacks_metadata),
        )
        .route("/instance/{id}/files/datapacks", delete(delete_datapack))
        // screenshots
        .route("/instance/{id}/files/screenshots", get(list_screenshots))
        .route(
            "/instance/{id}/files/screenshots/metadata",
            get(screenshots_metadata),
        )
        .route(
            "/instance/{id}/files/screenshots/{fileName}",
            get(get_screenshot),
        )
        .route(
            "/instance/{id}/files/screenshots",
            delete(delete_screenshot),
        )
        // schematics (投影原理图 / Litematica)
        .route("/instance/{id}/files/schematics", get(list_schematics))
        .route("/instance/{id}/files/schematics", delete(delete_schematic))
        .route(
            "/instance/{id}/files/schematics/rename",
            post(rename_schematic),
        )
        .route(
            "/instance/{id}/files/schematics/import",
            post(import_schematic).route_layer(DefaultBodyLimit::max(SCHEMATIC_MAX_BYTES as usize)),
        )
        .route(
            "/instance/{id}/files/schematics/{name}/bytes",
            get(schematic_bytes),
        )
        .route("/instance/{id}/schematics/assets", post(schematic_assets))
        // saves
        .route("/instance/{id}/files/saves", get(list_saves))
        .route("/instance/{id}/files/saves/metadata", get(saves_metadata))
        .route("/instance/{id}/files/saves/copy", post(copy_save))
        .route("/instance/{id}/files/saves/rename", post(rename_save))
        .route("/instance/{id}/files/saves/backup", post(backup_save))
        .route("/instance/{id}/files/saves", delete(delete_save))
        // save settings (level.dat NBT; see services/local/level_dat.rs in core)
        .route(
            "/instance/{id}/files/saves/{name}/settings",
            get(save_settings_get).put(save_settings_put),
        )
        .route(
            "/instance/{id}/files/saves/{name}/settings/restore",
            post(save_settings_restore),
        )
        // servers
        .route(
            "/instance/{id}/files/servers",
            get(list_servers).post(add_server),
        )
        .route("/instance/{id}/files/servers", delete(delete_server))
        .route("/instance/{id}/files/server-ping", get(server_ping))
        .route("/instance/{id}/files/lan-games", get(lan_games))
        // options (per-instance OptionsProvider; see services/options.rs)
        .route("/instance/{id}/files/options", get(options_list))
        .route(
            "/instance/{id}/files/options/{name}",
            get(options_get).put(options_put),
        )
}

// =====================================================================
// Path resolution
// =====================================================================

/// 文件端点实际用到的状态子集：handler 级测试据此装配 router，不必构造完整
/// `AppState`（`AppState::build()` 会读磁盘设置并初始化全部持久化服务，见 #463）。
#[derive(Clone)]
pub(crate) struct FilesState {
    pub(crate) instance: Arc<InstanceService>,
    pub(crate) launch_tracker: Arc<LaunchTracker>,
}

impl FromRef<SharedState> for FilesState {
    fn from_ref(state: &SharedState) -> Self {
        Self {
            instance: state.instance.clone(),
            launch_tracker: state.launch_tracker.clone(),
        }
    }
}

pub(crate) struct Resolved {
    pub(crate) game_dir: PathBuf,
    pub(crate) version: String,
    pub(crate) isolated: bool,
    /// 实例加载器（issue #255）：core 解析 jar 元数据时按它选侧——多端模组单 jar 内含
    /// fabric 与 forge 两套元数据，取错一侧会报出另一端的依赖（如 Forge 实例报缺 `fabric`）。
    loader: Option<String>,
}

pub(crate) fn resolve(id: &str, state: &crate::state::AppState) -> ApiResult<Resolved> {
    resolve_in(id, &state.instance)
}

fn resolve_in(id: &str, instance: &InstanceService) -> ApiResult<Resolved> {
    let inst = instance
        .get_by_id(id)
        .ok_or_else(|| instance_not_found(id))?;
    let isolated = inst
        .version_isolation
        .unwrap_or_else(settings::get_global_version_isolation);
    // When isolated, base on the game root (C# GetCategoryDir appends
    // versions/{version}). When not isolated, use the resolved game dir which
    // may already point at versions/{name}.
    let base = if isolated {
        PathBuf::from(&inst.game_dir)
    } else {
        PathBuf::from(
            inst.resolved_game_dir
                .clone()
                .unwrap_or_else(|| inst.game_dir.clone()),
        )
    };
    Ok(Resolved {
        game_dir: to_absolute(&base),
        version: inst.name,
        isolated,
        loader: inst.loader,
    })
}

/// Syntactic absolute-path resolution (C# Path.GetFullPath). Does not follow
/// symlinks, so it tolerates targets that do not exist yet.
fn to_absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        crate::settings::resolve_base_dir().join(path)
    }
}

/// Resolve the category directory, creating it if missing (C# GetCategoryDir).
fn category_dir(r: &Resolved, sub: &str) -> PathBuf {
    let full = if r.isolated {
        r.game_dir.join("versions").join(&r.version).join(sub)
    } else {
        r.game_dir.join(sub)
    };
    if let Err(e) = std::fs::create_dir_all(&full) {
        tracing::warn!(
            "instance files: create category dir {} failed: {e}",
            full.display()
        );
    }
    full
}

/// Enumerate a category directory into FileEntryDto (directories first, then
/// files), mirroring C# GetFileEntries.
fn file_entries(dir: &Path) -> Vec<FileEntryDto> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut entries = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.filter_map(|e| e.ok()) {
            let file_type = match e.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if file_type.is_dir() {
                entries.push(FileEntryDto {
                    name: e.file_name().to_string_lossy().into_owned(),
                    size: 0,
                    last_modified: fmt_epoch(),
                    created: None,
                    is_directory: true,
                    extension: String::new(),
                });
            } else if file_type.is_file() {
                let (size, last_modified) = match e.metadata() {
                    Ok(m) => (
                        m.len() as i64,
                        fmt_time(m.modified().unwrap_or(std::time::UNIX_EPOCH)),
                    ),
                    Err(_) => (0, fmt_epoch()),
                };
                let name = e.file_name().to_string_lossy().into_owned();
                let ext = Path::new(&name)
                    .extension()
                    .map(|x| x.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                entries.push(FileEntryDto {
                    name,
                    size,
                    last_modified,
                    created: None,
                    is_directory: false,
                    extension: ext,
                });
            }
        }
    }
    entries
}

fn fmt_time(t: std::time::SystemTime) -> String {
    let dt: chrono::DateTime<chrono::Local> = t.into();
    dt.to_rfc3339()
}

fn fmt_epoch() -> String {
    fmt_time(std::time::UNIX_EPOCH)
}

fn count_children(dir: &Path, ext: &str) -> i64 {
    if !dir.is_dir() {
        return 0;
    }
    let mut n = 0i64;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.filter_map(|e| e.ok()) {
            if e.file_type().map(|t| t.is_file()).unwrap_or(false)
                && Path::new(&e.file_name())
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case(ext))
            {
                n += 1;
            }
        }
    }
    n
}

// =====================================================================
// Handler: local file import (drag-and-drop install)
// =====================================================================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportLocalRequest {
    category: String,
    source_path: String,
    #[serde(default)]
    file_name: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportLocalResponse {
    file_name: String,
    target_path: String,
}

/// POST /instance/{id}/files/import-local — copy a local file into the
/// instance's (version-isolated) category directory. Backs the launcher's
/// drag-and-drop installer; the source file is left untouched.
async fn import_local(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(req): Json<ImportLocalRequest>,
) -> ApiResult<Json<ImportLocalResponse>> {
    let cat = match req.category.to_ascii_lowercase().as_str() {
        "mods" => "mods",
        "resourcepacks" | "resourcepack" => "resourcepacks",
        "shaderpacks" | "shaderpack" | "shader" => "shaderpacks",
        _ => {
            return Err(ApiError::bad_request(
                "IMPORT_CATEGORY_INVALID",
                "category must be one of mods/resourcepacks/shaderpacks",
            ))
        }
    };
    let src = PathBuf::from(req.source_path.trim());
    if !src.is_file() {
        return Err(ApiError::not_found(
            "FILE_NOT_FOUND",
            "Source file does not exist",
        ));
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    let allowed: &[&str] = if cat == "mods" {
        &["jar", "litemod"]
    } else {
        &["zip"]
    };
    if !allowed.contains(&ext.as_str()) {
        return Err(ApiError::bad_request(
            "IMPORT_EXTENSION_MISMATCH",
            format!(".{ext} is not a valid {cat} file"),
        ));
    }
    let r = resolve(&id, &state)?;
    let dir = category_dir(&r, cat);
    let original = req.file_name.clone().unwrap_or_else(|| {
        src.file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    if !schematic_assets::is_plain_file_name(&original) {
        return Err(ApiError::bad_request(
            "IMPORT_FILE_NAME_INVALID",
            "fileName must be a plain file name without path separators",
        ));
    }
    let dest = unique_destination(&dir, &original);
    std::fs::copy(&src, &dest)?;
    Ok(Json(ImportLocalResponse {
        file_name: dest
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        target_path: dest.to_string_lossy().into_owned(),
    }))
}

/// `name (n).ext` suffixing so repeated drops never silently overwrite.
fn unique_destination(dir: &Path, file_name: &str) -> PathBuf {
    let mut n = 0u32;
    loop {
        let candidate = if n == 0 {
            dir.join(file_name)
        } else {
            let p = Path::new(file_name);
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
            match p.extension().and_then(|s| s.to_str()) {
                Some(ext) => dir.join(format!("{stem} ({n}).{ext}")),
                None => dir.join(format!("{stem} ({n})")),
            }
        };
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

// =====================================================================
// Handlers: mods
// =====================================================================

async fn list_mods(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<FileEntryDto>>> {
    let r = resolve(&id, &state)?;
    Ok(Json(file_entries(&category_dir(&r, "mods"))))
}

async fn mods_count(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<i64>> {
    let r = resolve(&id, &state)?;
    let dir = category_dir(&r, "mods");
    Ok(Json(
        count_children(&dir, "jar") + count_children(&dir, "disabled"),
    ))
}

async fn mods_progress(
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Option<ModLoadProgressDto>>> {
    let p = MOD_PROGRESS.lock().ok().and_then(|m| m.get(&id).cloned());
    Ok(Json(p))
}

async fn installed_names(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<CategoryQuery>,
) -> ApiResult<Json<Vec<String>>> {
    let r = resolve(&id, &state)?;
    let cat = match q
        .category
        .as_deref()
        .unwrap_or("mods")
        .to_ascii_lowercase()
        .as_str()
    {
        "resourcepacks" | "resourcepack" => "resourcepacks",
        "shaderpacks" | "shader" => "shaderpacks",
        "datapacks" | "datapack" => "datapacks",
        "saves" | "save" => "saves",
        "screenshots" => "screenshots",
        "schematics" | "schematic" => "schematics",
        _ => "mods",
    };
    let dir = category_dir(&r, cat);
    let mut names: Vec<String> = if dir.is_dir() {
        std::fs::read_dir(&dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    names.sort();
    Ok(Json(names))
}

async fn mods_metadata(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Response> {
    // 目录指纹 + 加载器：文件系统变动或实例换加载器立即使磁盘缓存失效（issue #255）。
    let r = resolve(&id, &state)?;
    let loader = r.loader.clone();
    let sig = mods_dir_signature(&r);
    // Disk cache (6h TTL): fresh hit skips scan + network entirely.
    if let Some(entries) = read_mods_cache(&state.data_dir, &id, sig, loader.as_deref()) {
        return Ok(Json(entries).into_response());
    }
    // Stale hit（仅目录未动的纯 TTL 过期）: return stale + spawn background refresh.
    if let Some(entries) = read_mods_cache_stale(&state.data_dir, &id, sig, loader.as_deref()) {
        let state2 = state.clone();
        let id2 = id.clone();
        tokio::spawn(async move {
            let _ = refresh_mods_cache(&state2, &id2).await;
        });
        return Ok(Json(entries).into_response());
    }
    // No cache / 目录已变动: 同步全量扫描 + write cache（一次返回正确数据）。
    let entries = refresh_mods_cache(&state, &id).await?;
    Ok(Json(entries).into_response())
}

async fn mods_loader_provided_ids(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<&'static str>>> {
    let instance = state
        .instance
        .get_by_id(&id)
        .ok_or_else(|| instance_not_found(&id))?;
    Ok(Json(loader_provided_ids(
        instance.loader.as_deref(),
        instance.loader_version.as_deref(),
        instance.jvm_args.as_deref(),
    )))
}

/// ModInfo → ModMetadataDto 映射（mods_metadata 与 mods_enrich 共用）。
fn map_mod_dtos(list: &[qomicex_core::models::expansion::local::ModInfo]) -> Vec<ModMetadataDto> {
    list.iter()
        .map(|m| {
            let source = if m.curse_forge_id > 0 {
                Some("curseforge".to_string())
            } else if !m.modrinth_id.is_empty() {
                Some("modrinth".to_string())
            } else {
                None
            };
            let path = Path::new(&m.file_path);
            let (file_size, last_modified) = match std::fs::metadata(path) {
                Ok(md) => (
                    md.len() as i64,
                    fmt_time(md.modified().unwrap_or(std::time::UNIX_EPOCH)),
                ),
                Err(_) => (0, fmt_epoch()),
            };
            ModMetadataDto {
                file_name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                name: m.name.clone(),
                version: m.version.clone(),
                description: m.description.clone(),
                authors: m.authors.clone(),
                icon_url: None,
                icon_base64: opt_nonempty(&m.icon),
                curse_forge_id: if m.curse_forge_id > 0 {
                    Some(m.curse_forge_id)
                } else {
                    None
                },
                modrinth_id: opt_nonempty(&m.modrinth_id),
                modrinth_version_id: opt_nonempty(&m.modrinth_version_id),
                curse_forge_file_id: if m.curse_forge_file_id > 0 {
                    Some(m.curse_forge_file_id)
                } else {
                    None
                },
                source,
                // mcmod_id / chinese_name 由调用方 list_mods 经 mcmod 索引回填
                mcmod_id: None,
                chinese_name: None,
                active: m.is_active(),
                file_size,
                last_modified,
                mod_id: m.mod_id.clone(),
                dependencies: m
                    .dependencies
                    .iter()
                    .map(|d| ModDependencyDto {
                        mod_id: d.mod_id.clone(),
                        version_range: d.version_range.clone(),
                    })
                    .collect(),
                provides_ids: m.provides_ids.clone(),
            }
        })
        .collect()
}

/// check-updates 结果条目（对应前端 ModUpdateEntry）。
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModUpdateEntryDto {
    file_name: String,
    name: String,
    current_version: String,
    latest_version: String,
    project_id: String,
    source: String,
    download_url: String,
    new_file_name: String,
    /// 资源图标 URL（下载中心列表展示；default 兼容旧 update-cache）
    #[serde(default)]
    icon_url: Option<String>,
}

/// check-updates 响应：更新列表 + 本次是否真实联网（缓存命中时 refreshed=false）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModUpdatesResponse {
    updates: Vec<ModUpdateEntryDto>,
    refreshed: bool,
}

/// update-cache 响应：最近一次结果 + 是否过期（缓存缺失或超过 6h → stale=true）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModUpdatesCacheResponse {
    updates: Vec<ModUpdateEntryDto>,
    stale: bool,
}

#[derive(Deserialize)]
struct CheckUpdatesQuery {
    force: Option<i32>,
}

/// 批量删除的单项失败：前端据此把「哪个文件为什么没删掉」提示给用户。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchDeleteFailureDto {
    name: String,
    /// 稳定的机器可读错误码（如 `MOD_FILE_IN_USE`），供前端做文案映射
    code: String,
    message: String,
}

/// 批量删除响应：整体仍是 200（尽力而为，删掉多少算多少），
/// 失败项通过 `failed` 明确回传，避免「静默成功」。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchDeleteResponse {
    deleted: Vec<String>,
    failed: Vec<BatchDeleteFailureDto>,
}

/// enrich 结果条目：按 file_name 合并到前端 mod 列表（两段式第二步）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModEnrichDto {
    file_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    curse_forge_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modrinth_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modrinth_version_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    curse_forge_file_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    /// 远程图标 URL（本地无图标时按 id 批量反查填充；对应 C# 反查后图标兜底）
    #[serde(skip_serializing_if = "Option::is_none")]
    icon_url: Option<String>,
    /// 远程项目名称（CF name / MR title 回填）
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// mcmod.cn 中文名（离线映射）
    #[serde(skip_serializing_if = "Option::is_none")]
    chinese_name: Option<String>,
    /// mcmod.cn id（右键 MC百科 跳转）
    #[serde(skip_serializing_if = "Option::is_none")]
    mcmod_id: Option<i32>,
}

/// POST /instance/{id}/files/mods/enrich — 两段式第二步：light 扫描后批量网络反查
/// 远程 id（Modrinth SHA1 → project/version id、CurseForge 指纹 → mod/file id）。
/// 独立于 metadata（metadata 保持秒回），慢反查不阻塞列表展示。
async fn mods_enrich(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<ModEnrichDto>>> {
    // 目录指纹 + 加载器：文件系统变动或实例换加载器立即使磁盘缓存失效（与 mods_metadata 同一语义）。
    let r = resolve(&id, &state)?;
    let loader = r.loader.clone();
    let sig = mods_dir_signature(&r);
    // Disk cache (6h TTL): fresh hit skips scan + network entirely.
    if let Some(entries) = read_mods_cache(&state.data_dir, &id, sig, loader.as_deref()) {
        return Ok(Json(entries_to_enrich(entries)));
    }
    // Stale hit（仅目录未动的纯 TTL 过期）: return stale + spawn background refresh.
    if let Some(entries) = read_mods_cache_stale(&state.data_dir, &id, sig, loader.as_deref()) {
        let state2 = state.clone();
        let id2 = id.clone();
        tokio::spawn(async move {
            let _ = refresh_mods_cache(&state2, &id2).await;
        });
        return Ok(Json(entries_to_enrich(entries)));
    }
    // No cache / 目录已变动: 同步全量扫描 + enrich + write cache。
    let entries = refresh_mods_cache(&state, &id).await?;
    Ok(Json(entries_to_enrich(entries)))
}

fn entries_to_enrich(entries: Vec<ModMetadataDto>) -> Vec<ModEnrichDto> {
    entries
        .into_iter()
        .map(|d| ModEnrichDto {
            file_name: d.file_name,
            curse_forge_id: d.curse_forge_id,
            modrinth_id: d.modrinth_id,
            modrinth_version_id: d.modrinth_version_id,
            curse_forge_file_id: d.curse_forge_file_id,
            source: d.source,
            icon_url: d.icon_url,
            name: Some(d.name),
            chinese_name: d.chinese_name,
            mcmod_id: d.mcmod_id,
        })
        .collect()
}

/// GET /instance/{id}/files/mods/update-cache — 只读最近一次更新检查结果 + 是否过期。
/// 列表加载后的自动检查用它判断是否需联网（stale）；缓存命中时直接取 updates 标记。
async fn mods_update_cache(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<ModUpdatesCacheResponse>> {
    // 实例信息缺失时不能静默返回「无更新」：缓存只有按 loader 校验过的才可信
    let loader = state.instance.get_by_id(&id).and_then(|i| i.loader);
    if let Some(entry) = read_update_cache_stale(&state.data_dir, &id, loader.as_deref()) {
        let stale = now_secs() - entry.fetched_at >= UPDATE_CACHE_TTL_SECS;
        Ok(Json(ModUpdatesCacheResponse {
            updates: entry.updates,
            stale,
        }))
    } else {
        Ok(Json(ModUpdatesCacheResponse {
            updates: Vec::new(),
            stale: true,
        }))
    }
}

/// DELETE /instance/{id}/files/mods/update-cache — 删除该实例的更新检查磁盘缓存。
/// 模组更新成功（新文件已替换旧文件）后调用，避免下次自动检查返回过期的更新条目。
async fn mods_update_cache_invalidate(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<StatusCode> {
    let path = update_cache_path(&state.data_dir, &id);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(StatusCode::NO_CONTENT),
        Err(_) => Ok(StatusCode::NO_CONTENT),
    }
}

/// GET /instance/{id}/files/mods/check-updates?force=0|1 — 检查模组更新。
///
/// 批次哈希匹配：Modrinth SHA1 两步（`version_files` → 当前版本，
/// `version_files/update` → 匹配加载器/游戏版本的最新版本）；CurseForge 指纹 →
/// 命中 file + latestFiles。判定规则（每个本地文件）：updateFile.Available 为真 &&
/// 新版本发布时间晚于本地文件 && 新版本文件哈希 ≠ 本地文件哈希。
/// 结果写入独立 update 缓存（6h TTL）。force=1 绕过缓存强制联网；
/// force=0 缓存命中（<6h）直接返回 refreshed=false。
async fn check_mod_updates(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<CheckUpdatesQuery>,
) -> ApiResult<Json<ModUpdatesResponse>> {
    let force = q.force.unwrap_or(0) != 0;
    let loader = state.instance.get_by_id(&id).and_then(|i| i.loader);
    if !force {
        if let Some(entry) = read_update_cache(&state.data_dir, &id, loader.as_deref()) {
            let mut updates = entry.updates;
            // 旧缓存（添加 icon_url 之前写入）图标缺失：按需补全并回写，避免下载任务无图标
            if updates.iter().any(|u| u.icon_url.is_none()) {
                fill_mod_update_icons(&state.http_client, &state.curse_forge_api_key, &mut updates)
                    .await;
                write_update_cache(&state.data_dir, &id, updates.clone(), loader.as_deref());
            }
            return Ok(Json(ModUpdatesResponse {
                updates,
                refreshed: false,
            }));
        }
    }
    let updates = refresh_mod_updates(&state, &id).await?;
    write_update_cache(&state.data_dir, &id, updates.clone(), loader.as_deref());
    Ok(Json(ModUpdatesResponse {
        updates,
        refreshed: true,
    }))
}

/// 联网执行更新检查（light 扫描 + Modrinth/CurseForge 批次反查），返回结果列表。
async fn refresh_mod_updates(
    state: &SharedState,
    instance_id: &str,
) -> ApiResult<Vec<ModUpdateEntryDto>> {
    let r = resolve(instance_id, state)?;
    let inst = state
        .instance
        .get_by_id(instance_id)
        .ok_or_else(|| instance_not_found(instance_id))?;
    let game_version = inst.game_version.clone();
    let loader = inst.loader.clone().unwrap_or_default();

    let mods = state
        .core
        .local_resource_provider()
        .create_mods_with_loader(
            r.game_dir.to_str().unwrap_or_default(),
            &r.version,
            r.isolated,
            &state.curse_forge_api_key,
            r.loader.as_deref(),
        );
    let list = mods.get_mod_list_light().await.map_err(map_core_error)?;

    let mut updates: Vec<ModUpdateEntryDto> = Vec::new();

    // ── Modrinth 严格两步（批次）──
    let mr = state.core.create_modrinth_source();
    let sha1s: Vec<String> = list
        .iter()
        .filter(|m| !m.sha1_hash.is_empty())
        .map(|m| m.sha1_hash.clone())
        .collect();
    let loaders: Vec<String> = if loader.is_empty() {
        Vec::new()
    } else {
        vec![loader.to_lowercase()]
    };
    let game_versions: Vec<String> = if game_version.is_empty() {
        Vec::new()
    } else {
        vec![game_version.clone()]
    };
    let (cur_map, latest_map_res) = tokio::join!(
        mr.get_project_versions_from_hashes_dict(&sha1s),
        mr.get_latest_versions_from_hashes(&sha1s, &loaders, &game_versions),
    );
    // 兼容性回退：实例 loader（如 Cleanroom/LiteLoader）不是 Modrinth 已知加载器，
    // 严格按 loader 过滤可能一个都不匹配；对漏掉的哈希改用「任意 loader + 同游戏版本」重查，
    // 使 Forge 系 mod（如 JEI）仍能检出更新。
    let mut latest_map = latest_map_res.unwrap_or_default();
    if !loaders.is_empty() {
        let missed: Vec<String> = sha1s
            .iter()
            .filter(|h| !latest_map.contains_key(*h))
            .cloned()
            .collect();
        if !missed.is_empty() {
            if let Ok(extra) = mr
                .get_latest_versions_from_hashes(&missed, &[], &game_versions)
                .await
            {
                latest_map.extend(extra);
            }
        }
    }
    if let Ok(cur_map) = cur_map {
        for info in list.iter().filter(|m| !m.sha1_hash.is_empty()) {
            let Some(cur) = cur_map.get(&info.sha1_hash) else {
                continue;
            };
            let Some(latest) = latest_map.get(&info.sha1_hash) else {
                continue;
            };
            // updateFile.Available：最新版本至少有一个文件
            let latest_file = latest
                .files
                .as_ref()
                .and_then(|f| f.iter().find(|f| f.is_primary).or_else(|| f.first()));
            let Some(latest_file) = latest_file else {
                continue;
            };
            // 发布时间晚于本地版本
            if latest.published_at <= cur.published_at {
                continue;
            }
            // 哈希不同
            let latest_sha1 = latest_file
                .hashes
                .as_ref()
                .and_then(|h| h.sha1.clone())
                .unwrap_or_default();
            if latest_sha1.is_empty() || latest_sha1 == info.sha1_hash {
                continue;
            }
            let latest_version = latest.version_number.clone().unwrap_or_default();
            if latest_version.is_empty() {
                continue;
            }
            updates.push(ModUpdateEntryDto {
                file_name: file_name_of(&info.file_path),
                name: info.name.clone(),
                current_version: info.version.clone(),
                latest_version,
                project_id: cur.project_id.clone(),
                source: "modrinth".to_string(),
                download_url: latest_file.download_url.clone(),
                new_file_name: latest_file.filename.clone(),
                icon_url: None,
            });
        }
    }

    // ── CurseForge 指纹批次 ──
    if !state.curse_forge_api_key.is_empty() {
        let cf = state
            .core
            .create_curseforge_source(&state.curse_forge_api_key);
        let cf_hashes: Vec<i64> = list
            .iter()
            .filter(|m| m.cf_hash != 0)
            .map(|m| m.cf_hash)
            .collect();
        if let Ok(matches) = cf.get_fingerprint_matches(&cf_hashes).await {
            for m in matches {
                let Some(info) = list.iter().find(|i| i.cf_hash == m.fingerprint) else {
                    continue;
                };
                let Some(cur) = m.file.as_ref() else {
                    continue;
                };
                // updateFile = latestFiles 中匹配实例游戏版本/加载器、最新发布且 Available 的候选
                // （CF 指纹接口的 latestFiles 不随 gameVersion/modLoader 参数过滤，需在此自行过滤）
                let latest = m
                    .latest_files
                    .iter()
                    .filter(|f| f.is_available)
                    .filter(|f| f.game_versions.iter().any(|g| g == &game_version))
                    .filter(|f| {
                        // 实例 loader 非已知 CF 加载器（如 Cleanroom）时视为 Forge 兼容，不按加载器过滤
                        let is_known_loader = mod_loader_type::ALL
                            .iter()
                            .any(|l| l.eq_ignore_ascii_case(&loader));
                        let declared: Vec<&str> = f
                            .game_versions
                            .iter()
                            .map(|s| s.as_str())
                            .filter(|g| mod_loader_type::ALL.contains(g))
                            .collect();
                        !is_known_loader
                            || declared.is_empty()
                            || declared.iter().any(|g| g.eq_ignore_ascii_case(&loader))
                    })
                    .max_by(|a, b| a.file_date.cmp(&b.file_date));
                let Some(latest) = latest else {
                    continue;
                };
                let latest_date = latest.file_date.clone().unwrap_or_default();
                let cur_date = cur.file_date.clone().unwrap_or_default();
                // 发布时间晚于本地文件
                if latest_date.is_empty() || cur_date.is_empty() || latest_date <= cur_date {
                    continue;
                }
                // 哈希不同（algo 1 = SHA1）
                let latest_sha1 = latest
                    .hashes
                    .iter()
                    .find(|h| h.algo == 1)
                    .map(|h| h.value.clone())
                    .unwrap_or_default();
                if latest_sha1.is_empty() || latest_sha1 == info.sha1_hash {
                    continue;
                }
                let latest_version = latest
                    .display_name
                    .clone()
                    .or_else(|| latest.file_name.clone())
                    .unwrap_or_default();
                if latest_version.is_empty() {
                    continue;
                }
                updates.push(ModUpdateEntryDto {
                    file_name: file_name_of(&info.file_path),
                    name: info.name.clone(),
                    current_version: info.version.clone(),
                    latest_version,
                    project_id: cur.mod_id.to_string(),
                    source: "curseforge".to_string(),
                    download_url: latest.download_url.clone().unwrap_or_default(),
                    new_file_name: latest.file_name.clone().unwrap_or_default(),
                    icon_url: None,
                });
            }
        }
    }

    dedup_mod_updates(&mut updates);
    fill_mod_update_icons(&state.http_client, &state.curse_forge_api_key, &mut updates).await;

    Ok(updates)
}

/// check-updates 结果批量补图标：CF 按 modId、MR 按 projectId 各一次批次请求
/// （与 fill_remote_icons 同款接口），失败静默——图标缺失只影响展示。
async fn fill_mod_update_icons(
    client: &reqwest::Client,
    api_key: &str,
    updates: &mut [ModUpdateEntryDto],
) {
    if updates.is_empty() {
        return;
    }
    let cf_ids: Vec<i64> = updates
        .iter()
        .filter(|u| u.source == "curseforge")
        .filter_map(|u| u.project_id.parse().ok())
        .collect();
    let mr_ids: Vec<String> = updates
        .iter()
        .filter(|u| u.source == "modrinth")
        .map(|u| u.project_id.clone())
        .collect();

    let cf_fut = async {
        if cf_ids.is_empty() || api_key.is_empty() {
            return None;
        }
        let resp = client
            .post("https://api.curseforge.com/v1/mods")
            .header("x-api-key", api_key)
            .header(header::CONTENT_TYPE, "application/json")
            .body(serde_json::json!({ "modIds": cf_ids }).to_string())
            .send()
            .await
            .ok()?;
        let json = resp.json::<serde_json::Value>().await.ok()?;
        json.get("data").and_then(|d| d.as_array()).cloned()
    };
    let mr_fut = async {
        if mr_ids.is_empty() {
            return None;
        }
        let resp = client
            .get("https://api.modrinth.com/v2/projects")
            .query(&[("ids", serde_json::json!(mr_ids).to_string())])
            .send()
            .await
            .ok()?;
        resp.json::<serde_json::Value>()
            .await
            .ok()?
            .as_array()
            .cloned()
    };
    let (cf_array, mr_array) = tokio::join!(cf_fut, mr_fut);

    if let Some(array) = cf_array {
        for item in array {
            let id = item.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            let url = item
                .pointer("/logo/url")
                .and_then(|u| u.as_str())
                .filter(|s| !s.is_empty());
            if let Some(url) = url {
                let id_str = id.to_string();
                for u in updates
                    .iter_mut()
                    .filter(|u| u.source == "curseforge" && u.project_id == id_str)
                {
                    u.icon_url = Some(url.to_string());
                }
            }
        }
    }
    if let Some(array) = mr_array {
        for item in array {
            let url = item
                .get("icon_url")
                .and_then(|u| u.as_str())
                .filter(|s| !s.is_empty());
            let pid = item.get("id").and_then(|v| v.as_str());
            if let (Some(pid), Some(url)) = (pid, url) {
                for u in updates
                    .iter_mut()
                    .filter(|u| u.source == "modrinth" && u.project_id == pid)
                {
                    u.icon_url = Some(url.to_string());
                }
            }
        }
    }
}

async fn enable_mod(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<NameQuery>,
) -> ApiResult<StatusCode> {
    let name = required_name(q.name)?;
    let r = resolve(&id, &state)?;
    let path = category_dir(&r, "mods")
        .join(&name)
        .to_string_lossy()
        .into_owned();
    let mods = state
        .core
        .local_resource_provider()
        .create_mods_with_loader(
            r.game_dir.to_str().unwrap_or_default(),
            &r.version,
            r.isolated,
            &state.curse_forge_api_key,
            r.loader.as_deref(),
        );
    mods.enable_mod(&path);
    Ok(StatusCode::OK)
}

async fn disable_mod(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<NameQuery>,
) -> ApiResult<StatusCode> {
    let name = required_name(q.name)?;
    let r = resolve(&id, &state)?;
    let path = category_dir(&r, "mods")
        .join(&name)
        .to_string_lossy()
        .into_owned();
    let mods = state
        .core
        .local_resource_provider()
        .create_mods_with_loader(
            r.game_dir.to_str().unwrap_or_default(),
            &r.version,
            r.isolated,
            &state.curse_forge_api_key,
            r.loader.as_deref(),
        );
    mods.disable_mod(&path);
    Ok(StatusCode::OK)
}

async fn delete_mod(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<NameQuery>,
) -> ApiResult<StatusCode> {
    let name = required_name(q.name)?;
    let r = resolve(&id, &state)?;
    // 传播真实结果：占用→409 MOD_FILE_IN_USE、NotFound→404、PermissionDenied→403、其它→500。
    // 此前静默丢弃错误导致「删除失败但前端收到 204」，是 issue #140 的后端根因。
    delete_mod_file(&category_dir(&r, "mods").join(&name)).map_err(map_delete_mod_error)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn batch_enable_mods(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(names): Json<Vec<String>>,
) -> ApiResult<StatusCode> {
    let r = resolve(&id, &state)?;
    let dir = category_dir(&r, "mods");
    let mods = state
        .core
        .local_resource_provider()
        .create_mods_with_loader(
            r.game_dir.to_str().unwrap_or_default(),
            &r.version,
            r.isolated,
            &state.curse_forge_api_key,
            r.loader.as_deref(),
        );
    for name in names {
        let path = dir.join(&name).to_string_lossy().into_owned();
        mods.enable_mod(&path);
    }
    Ok(StatusCode::OK)
}

async fn batch_disable_mods(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(names): Json<Vec<String>>,
) -> ApiResult<StatusCode> {
    let r = resolve(&id, &state)?;
    let dir = category_dir(&r, "mods");
    let mods = state
        .core
        .local_resource_provider()
        .create_mods_with_loader(
            r.game_dir.to_str().unwrap_or_default(),
            &r.version,
            r.isolated,
            &state.curse_forge_api_key,
            r.loader.as_deref(),
        );
    for name in names {
        let path = dir.join(&name).to_string_lossy().into_owned();
        mods.disable_mod(&path);
    }
    Ok(StatusCode::OK)
}

/// 校验「纯文件名」：必须是单个普通路径分量，且是相对路径。
///
/// 拒绝 `/`、`\`、`..`、绝对路径、盘符前缀、冒号（Windows ADS）与控制字符
/// （NUL 会被各层 C 接口截断，`a\0b` 与 `a` 指向同一文件）。
/// **所有会与 mods 目录拼路径的用户输入都必须先过这里**——包括下载目标名，也包括被
/// 删除的旧文件名：早期版本只校验了前者，导致 `change-version` 的 `fileName` 可传
/// `../../x` 删除 mods 目录外的文件。
///
/// **不能只依赖 `Path::components()`**：它按**当前平台**解析，而 `..\..\evil.jar`
/// 在 Linux 上是一个普通分量（反斜杠不是分隔符）、在 Windows 上却是穿越路径。校验
/// 必须跨平台一致，否则 CI（Ubuntu）与本地（常在 Windows）结论不同 —— 曾因此在
/// Ubuntu 上放过 `..\..\evil.jar`。故先显式判分隔符，再用 components 兜平台原生情形
/// （如 Windows 的 `C:` 前缀 / 盘符相对路径）。
fn validate_plain_file_name(file_name: &str) -> ApiResult<()> {
    let trimmed = file_name.trim();
    // 两个平台的路径分隔符一律拒绝（mod 文件名不含它们）。
    let has_separator = file_name.contains(['/', '\\']);
    // 冒号：Windows 盘符相对路径（`C:evil.jar`）与备用数据流（`a.jar:ads`）都要挡。
    let has_colon = file_name.contains(':');
    // 单点/双点：components() 会把 `.` 规范化掉，必须单独判。
    let is_dot = trimmed == "." || trimmed == "..";
    // 控制字符（含 NUL）：NUL 会让下层 C 接口截断文件名，换行等也会污染日志/UI。
    let has_control = file_name.chars().any(char::is_control);
    // 兜一层平台原生判定（Windows 前缀等）。
    let single_normal_component = matches!(
        (
            Path::new(file_name).components().count(),
            Path::new(file_name).components().next()
        ),
        (1, Some(std::path::Component::Normal(_)))
    );
    if trimmed.is_empty()
        || has_separator
        || has_colon
        || is_dot
        || has_control
        || !single_normal_component
    {
        return Err(ApiError::bad_request(
            "INVALID_FILE_NAME",
            "fileName must be a plain file name",
        ));
    }
    Ok(())
}

/// 光影包专用的文件名校验。
///
/// 不能直接复用 [`validate_plain_file_name`]：Unix 上 `:` 是合法文件名字符
/// （如 `BSL:test.zip` 真实存在），Windows 上它是盘符/备用数据流必须拒绝。
fn validate_shaderpack_file_name(file_name: &str) -> ApiResult<()> {
    let trimmed = file_name.trim();
    let has_separator = file_name.contains(['/', '\\']);
    let has_nul = file_name.contains('\0');
    let is_dot = trimmed == "." || trimmed == "..";
    let single_normal_component = matches!(
        (
            Path::new(file_name).components().count(),
            Path::new(file_name).components().next()
        ),
        (1, Some(std::path::Component::Normal(_)))
    );
    if trimmed.is_empty()
        || has_separator
        || has_nul
        || is_dot
        || !single_normal_component
        || (cfg!(windows) && file_name.contains(':'))
    {
        return Err(ApiError::bad_request(
            "INVALID_FILE_NAME",
            "fileName must be a plain file name",
        ));
    }
    Ok(())
}

/// 把 `tmp` 就位到 `dest`，并在目标已存在时也能成功（跨平台）。
///
/// Windows 上 `rename` 目标存在会直接失败（`ERROR_ALREADY_EXISTS`），而「原地重下
/// 同一文件名」是本端点的正常用法（`new_file_name == 旧文件名`），所以先尝试 rename，
/// 失败且目标存在时改用「remove + rename」的降级路径，保证同名重下不会白下。
fn commit_downloaded_file(tmp: &Path, dest: &Path) -> ApiResult<()> {
    match std::fs::rename(tmp, dest) {
        Ok(()) => Ok(()),
        Err(e) => {
            // 仅当失败原因是「目标已存在」时才降级删除，避免掩盖其它错误
            // （如权限不足、跨卷 rename）。
            if !dest.exists() {
                return Err(ApiError::from(e));
            }
            std::fs::remove_file(dest).map_err(ApiError::from)?;
            std::fs::rename(tmp, dest).map_err(ApiError::from)
        }
    }
}

/// 下载一个 mod 文件到 `dir`，落盘用唯一 `.part` 临时文件 + 就位，避免半截文件
/// 被扫描成可用 mod。
///
/// 单个 mod 体积可达数百 MB，`resp.bytes()` 会把整包读进内存，故改为 `chunk()`
/// 流式落盘。
async fn download_mod_to_file(
    state: &crate::state::AppState,
    url: &str,
    dir: &Path,
    file_name: &str,
) -> ApiResult<()> {
    if url.trim().is_empty() {
        return Err(ApiError::bad_request(
            "MISSING_DOWNLOAD_URL",
            "downloadUrl is required",
        ));
    }
    validate_plain_file_name(file_name)?;

    std::fs::create_dir_all(dir).map_err(ApiError::from)?;
    let dest = dir.join(file_name);
    // 临时名必须**每请求唯一**：同一目标名的并发请求若共用 `{name}.part`，会互相
    // 覆盖半截内容，甚至把对方的内容 rename 成自己的目标文件。用进程内唯一后缀隔离。
    let tmp = dir.join(format!(
        ".{file_name}.{}.part",
        uuid::Uuid::new_v4().simple()
    ));

    let mut req = state.http_client.get(url);
    // CurseForge 文件下载需要 x-api-key（与 resource-download 同规则；
    // is_cf_url 由 resource_download 单一持有，避免多处各写一份判定）。
    if crate::endpoints::resource_download::is_cf_url(url) && !state.curse_forge_api_key.is_empty()
    {
        req = req.header("x-api-key", state.curse_forge_api_key.as_str());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(ApiError::upstream(format!(
            "下载失败：上游返回 {}",
            resp.status()
        )));
    }

    let write_result = async {
        let mut file = tokio::fs::File::create(&tmp).await?;
        let mut resp = resp;
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| ApiError::upstream(e.to_string()))?
        {
            tokio::io::AsyncWriteExt::write_all(&mut file, &chunk)
                .await
                .map_err(ApiError::from)?;
        }
        tokio::io::AsyncWriteExt::flush(&mut file)
            .await
            .map_err(ApiError::from)?;
        // 落盘后再就位：进程中断只会留下 .part，不会污染 mods 扫描。
        commit_downloaded_file(&tmp, &dest)
    }
    .await;

    if let Err(e) = write_result {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    Ok(())
}

/// POST /instance/{id}/files/mods/change-version — 换版本：下载新 jar 后替换旧文件。
///
/// 顺序刻意是「先下载成功、再删旧文件」：先删会让下载失败直接损失原 mod。
/// 若新旧文件名相同（原地重下），下载会覆盖同一路径。
async fn change_mod_version(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(req): Json<ChangeModVersionRequest>,
) -> ApiResult<StatusCode> {
    let r = resolve(&id, &state)?;
    let dir = category_dir(&r, "mods");
    let old_name = required_name(Some(req.file_name.clone()))?;
    let new_name = required_name(Some(req.new_file_name.clone()))?;
    // 旧名同样必须校验：它会被拼进 `dir.join` 并交给 `delete_mod_file`，
    // 不校验则 `fileName: "../../x"` 能删除 mods 目录外的任意文件。
    validate_plain_file_name(&old_name)?;

    // 下载前不动任何现有文件（失败要能回退）。
    download_mod_to_file(&state, &req.download_url, &dir, &new_name).await?;

    // 新文件已就位，此时才移除旧版本（含 .disabled 变体）。
    // 删除失败不再静默：新版本已落盘而旧版本仍在，两个版本会被同时加载，
    // 用户需要知道（#140 之后 delete_mod_file 返回 Result，占用映射 409）。
    if old_name != new_name {
        if let Err(e) = delete_mod_file(&dir.join(&old_name)) {
            tracing::warn!("change-version: remove old mod {old_name} failed: {e}");
            return Err(map_delete_mod_error(e));
        }
    }
    // 无需手动失效 mods 缓存：缓存命中要求目录指纹一致，而文件名/大小/mtime
    // 任一变化都会让指纹改变（mods_dir_signature），下次读取自然重扫。
    Ok(StatusCode::NO_CONTENT)
}

/// POST /instance/{id}/files/mods/install — 下载一个 mod 并放入 mods 目录。
///
/// 同样属「重写时漏移植」的端点（issue #117 排查时发现）。同名已存在时报
/// **409 MOD_ALREADY_EXISTS**，避免静默覆盖用户已装好的文件；调用方需自行处理重名。
async fn install_mod(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(req): Json<InstallModRequest>,
) -> ApiResult<StatusCode> {
    let r = resolve(&id, &state)?;
    let dir = category_dir(&r, "mods");
    let name = required_name(Some(req.file_name.clone()))?;
    validate_plain_file_name(&name)?;
    if dir.join(&name).is_file() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "MOD_ALREADY_EXISTS",
            "同名 mod 已存在，请先删除或改名",
        ));
    }
    download_mod_to_file(&state, &req.download_url, &dir, &name).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn batch_delete_mods(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(names): Json<Vec<String>>,
) -> ApiResult<Json<BatchDeleteResponse>> {
    let r = resolve(&id, &state)?;
    let dir = category_dir(&r, "mods");
    // 尽力而为：单个失败不中断其余删除，整体仍返回 200。
    // 但失败项必须显式回传——此前只写服务端 warn，前端一律走成功分支，
    // 用户在「删除被拒绝」时收不到任何提示（issue #140 的批删分支）。
    let mut deleted = Vec::new();
    let mut failed = Vec::new();
    for name in names {
        match delete_mod_file(&dir.join(&name)) {
            Ok(()) => deleted.push(name),
            Err(e) => {
                tracing::warn!("batch delete mod {name} failed: {e}");
                let api_err = map_delete_mod_error(e);
                failed.push(BatchDeleteFailureDto {
                    name,
                    code: api_err.code,
                    message: api_err.message,
                });
            }
        }
    }
    Ok(Json(BatchDeleteResponse { deleted, failed }))
}

/// POST /instance/{id}/files/mods/batch-update — 批量更新模组（下载新版本并替换旧文件）。
async fn batch_update_mods(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(updates): Json<Vec<ModUpdateEntryDto>>,
) -> ApiResult<StatusCode> {
    let r = resolve(&id, &state)?;
    let dir = category_dir(&r, "mods");
    for update in updates {
        let old_path = dir.join(&update.file_name);
        // 尽力而为：旧文件可能不存在（首次更新）或暂时不可删，都不应中断更新流程
        if let Err(e) = delete_mod_file(&old_path) {
            tracing::warn!("batch update: remove old mod {old_path:?} failed: {e}");
        }
        if update.download_url.is_empty() || update.new_file_name.is_empty() {
            continue;
        }
        let resp = state
            .http_client
            .get(&update.download_url)
            .send()
            .await
            .map_err(|e| ApiError::upstream(e.to_string()))?;
        if !resp.status().is_success() {
            continue;
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ApiError::upstream(e.to_string()))?;
        let new_path = dir.join(&update.new_file_name);
        std::fs::write(&new_path, &bytes).map_err(ApiError::from)?;
    }
    Ok(StatusCode::OK)
}

/// 目标文件正被其它进程占用（Windows 下游戏读着 jar 时删除会失败）。
/// 实测 `remove_file` 返回 `ErrorKind::Uncategorized` + `raw_os_error == 32`，
/// 即 `ERROR_SHARING_VIOLATION`——既不是 `PermissionDenied` 也不是 `NotFound`，
/// 因此在 `error.rs` 的通用 io 映射里会落到 500，语义完全丢失。
///
/// 仅在 Windows 上判定：errno 32 在 Linux/macOS 分别代表 `EPIPE`/其它含义，
/// 直接按数字匹配会把无关错误误报成「文件被占用」。
#[cfg(windows)]
const ERROR_SHARING_VIOLATION: i32 = 32;

fn is_file_in_use(e: &std::io::Error) -> bool {
    #[cfg(windows)]
    {
        e.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
    }
    #[cfg(not(windows))]
    {
        // 非 Windows 无共享冲突语义；Unix 下删除被占用的文件通常直接成功。
        let _ = e;
        false
    }
}

/// 把 `delete_mod_file` 的 io 错误转成对外 `ApiError`：
/// 占用 → 409 `MOD_FILE_IN_USE`（前端有专门文案），其余沿用既有映射
/// （NotFound→404 / PermissionDenied→403 / 其它→500）。
fn map_delete_mod_error(e: std::io::Error) -> ApiError {
    if is_file_in_use(&e) {
        // 系统原文（「另一个程序正在使用此文件」）放 detail，便于排查又不混淆主文案
        let mut err =
            ApiError::conflict("MOD_FILE_IN_USE", "mod file is in use by another process");
        err.detail = Some(e.to_string());
        return err;
    }
    ApiError::from(e)
}

fn delete_mod_file(path: &Path) -> std::io::Result<()> {
    // 候选顺序：原路径 → 追加 `.disabled` → `set_extension("disabled")` 历史回退。
    // 追加后缀是前端 `fileName + '.disabled'` 约定（见 ModCard `handleToggle`），
    // `set_extension` 会把 `foo.jar` 变成 `foo.disabled`，两种命名都保留以避免回归。
    let mut candidates = vec![path.to_path_buf()];
    let mut appended = path.as_os_str().to_os_string();
    appended.push(".disabled");
    candidates.push(PathBuf::from(appended));
    let mut legacy = path.to_path_buf();
    legacy.set_extension("disabled");
    candidates.push(legacy);

    for candidate in &candidates {
        // 用 metadata 而非 `is_file()`：后者在无权限访问时同样返回 false，
        // 会把权限故障误报成「文件不存在」（NotFound）。此处只让 NotFound 继续
        // 尝试下一个候选，其它错误（如 PermissionDenied）立即向上传播。
        match std::fs::metadata(candidate) {
            Ok(meta) if meta.is_file() => {
                // 错误向上传播：占用（共享冲突）与其它 IO 失败不再被 `let _ =` 吞掉
                return std::fs::remove_file(candidate);
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    // 刻意不回传解析后的文件系统路径：该消息会经 ApiError 进入 HTTP 响应体，
    // 对外只表达「目标不存在」，路径细节留在服务端侧即可。
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "mod file not found",
    ))
}

// =====================================================================
// Handlers: resourcepacks / shaderpacks / datapacks
// =====================================================================

async fn list_resourcepacks(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<FileEntryDto>>> {
    let r = resolve(&id, &state)?;
    Ok(Json(file_entries(&category_dir(&r, "resourcepacks"))))
}

async fn resourcepacks_metadata(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<ResourcePackMetadataDto>>> {
    let r = resolve(&id, &state)?;
    let rp = state.core.local_resource_provider().create_resourcepack(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
        &state.curse_forge_api_key,
    );
    let list = rp.get_resource_pack_list().await.map_err(map_core_error)?;
    let result = list
        .iter()
        .map(|x| ResourcePackMetadataDto {
            file_name: file_name_of(&x.file_path),
            name: x.name.clone(),
            description: x.description.clone(),
            version: x.version.clone(),
            pack_format: x.pack_format,
            icon_base64: opt_nonempty(&x.icon),
            curse_forge_id: positive_opt(x.curse_forge_id),
            modrinth_id: opt_nonempty(&x.modrinth_id),
            source: None,
        })
        .collect();
    Ok(Json(result))
}

async fn delete_resourcepack(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<NameQuery>,
) -> ApiResult<StatusCode> {
    let name = required_name(q.name)?;
    let r = resolve(&id, &state)?;
    delete_file(&category_dir(&r, "resourcepacks").join(&name));
    Ok(StatusCode::NO_CONTENT)
}

async fn list_shaderpacks(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<FileEntryDto>>> {
    let r = resolve(&id, &state)?;
    let mut entries = file_entries(&category_dir(&r, "shaderpacks"));
    entries.retain(|e| e.name != SHADERPACK_TRASH_DIR);
    Ok(Json(entries))
}

async fn shaderpacks_metadata(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<ShaderMetadataDto>>> {
    let r = resolve(&id, &state)?;
    let s = state.core.local_resource_provider().create_shaders(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
        &state.curse_forge_api_key,
    );
    let list = s.get_shader_list().await.map_err(map_core_error)?;
    let result = list
        .iter()
        .map(|x| ShaderMetadataDto {
            file_name: file_name_of(&x.file_path),
            name: x.name.clone(),
            description: x.description.clone(),
            version: x.version.clone(),
            icon_base64: opt_nonempty(&x.icon),
            curse_forge_id: positive_opt(x.curse_forge_id),
            modrinth_id: opt_nonempty(&x.modrinth_id),
            source: None,
        })
        .collect();
    Ok(Json(result))
}

async fn delete_shaderpack(
    AxumPath(id): AxumPath<String>,
    State(state): State<FilesState>,
    Query(q): Query<NameQuery>,
) -> ApiResult<StatusCode> {
    let name = required_name(q.name)?;
    let r = resolve_in(&id, &state.instance)?;
    // 运行中的游戏会在删除后把选项回写到 `{name}.txt`（#462），且删除窗口内的同名
    // 安装会与 sidecar 清理竞争（#464）。用启动门原子地拒掉「运行中/启动中」，
    // 并在删除期间挡住新的启动。
    let Some(_launch_gate) = state.launch_tracker.try_block_launch(&id) else {
        let mut err = ApiError::conflict(
            "SHADERPACK_FILE_IN_USE",
            "shaderpack cannot be deleted while the instance is running",
        );
        err.detail = Some("instance is running or starting; close the game and retry".to_string());
        return Err(err);
    };
    delete_shaderpack_files(&category_dir(&r, "shaderpacks"), &name)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_datapacks(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<FileEntryDto>>> {
    let r = resolve(&id, &state)?;
    Ok(Json(file_entries(&category_dir(&r, "datapacks"))))
}

async fn datapacks_metadata(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<DataPackMetadataDto>>> {
    let r = resolve(&id, &state)?;
    let dp = state.core.local_resource_provider().create_data_packs(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
        &state.curse_forge_api_key,
    );
    let list = dp.get_data_pack_list().await.map_err(map_core_error)?;
    let result = list
        .iter()
        .map(|x| DataPackMetadataDto {
            file_name: file_name_of(&x.file_path),
            name: x.name.clone(),
            description: x.description.clone(),
            version: x.version.clone(),
            pack_format: x.pack_format,
            icon_base64: opt_nonempty(&x.icon),
            curse_forge_id: positive_opt(x.curse_forge_id),
            modrinth_id: opt_nonempty(&x.modrinth_id),
            source: None,
        })
        .collect();
    Ok(Json(result))
}

async fn delete_datapack(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<NameQuery>,
) -> ApiResult<StatusCode> {
    let name = required_name(q.name)?;
    let r = resolve(&id, &state)?;
    delete_file(&category_dir(&r, "datapacks").join(&name));
    Ok(StatusCode::NO_CONTENT)
}

// =====================================================================
// Handlers: screenshots
// =====================================================================

async fn list_screenshots(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<FileEntryDto>>> {
    let r = resolve(&id, &state)?;
    Ok(Json(file_entries(&category_dir(&r, "screenshots"))))
}

async fn screenshots_metadata(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<ScreenshotMetadataDto>>> {
    let r = resolve(&id, &state)?;
    let sc = state.core.local_resource_provider().create_screenshots(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
        &state.curse_forge_api_key,
    );
    let result: Vec<ScreenshotMetadataDto> = sc
        .get_screenshot_list()
        .into_iter()
        .map(|s| ScreenshotMetadataDto {
            file_name: s.file_name,
            file_path: s.file_path,
            created_at: s.created_at,
            file_size: s.file_size,
        })
        .collect();
    Ok(Json(result))
}

async fn get_screenshot(
    AxumPath((id, file_name)): AxumPath<(String, String)>,
    State(state): State<SharedState>,
) -> ApiResult<Response> {
    let r = resolve(&id, &state)?;
    let path = category_dir(&r, "screenshots").join(&file_name);
    if !path.is_file() {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    let bytes = std::fs::read(&path)?;
    Ok((StatusCode::OK, [(header::CONTENT_TYPE, "image/png")], bytes).into_response())
}

async fn delete_screenshot(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<NameQuery>,
) -> ApiResult<StatusCode> {
    let name = required_name(q.name)?;
    let r = resolve(&id, &state)?;
    delete_file(&category_dir(&r, "screenshots").join(&name));
    Ok(StatusCode::NO_CONTENT)
}

// =====================================================================
// Handlers: schematics (投影原理图 / Litematica)
// =====================================================================

async fn list_schematics(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<FileEntryDto>>> {
    let r = resolve(&id, &state)?;
    Ok(Json(file_entries(&category_dir(&r, "schematics"))))
}

async fn delete_schematic(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<NameQuery>,
) -> ApiResult<StatusCode> {
    let name = required_name(q.name)?;
    if !schematic_assets::is_plain_file_name(&name) {
        return Err(ApiError::bad_request("INVALID_NAME", "非法的文件名"));
    }
    let r = resolve(&id, &state)?;
    delete_file(&category_dir(&r, "schematics").join(&name));
    Ok(StatusCode::NO_CONTENT)
}

async fn rename_schematic(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(req): Json<SaveRenameRequest>,
) -> ApiResult<StatusCode> {
    if !schematic_assets::is_plain_file_name(&req.old_name)
        || !schematic_assets::is_plain_file_name(&req.new_name)
    {
        return Err(ApiError::bad_request("INVALID_NAME", "非法的文件名"));
    }
    let r = resolve(&id, &state)?;
    let dir = category_dir(&r, "schematics");
    let src = dir.join(&req.old_name);
    if !src.is_file() {
        return Err(ApiError::not_found(
            "SCHEMATIC_NOT_FOUND",
            format!("原理图 '{}' 不存在", req.old_name),
        ));
    }
    let dst = dir.join(&req.new_name);
    if dst.exists() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "SCHEMATIC_EXISTS",
            format!("已存在同名文件 '{}'", req.new_name),
        ));
    }
    std::fs::rename(&src, &dst).map_err(|e| ApiError::internal(format!("重命名失败: {e}")))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn import_schematic(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    mut multipart: Multipart,
) -> ApiResult<StatusCode> {
    let r = resolve(&id, &state)?;
    let dir = category_dir(&r, "schematics");
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request("MULTIPART_ERROR", e.to_string()))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let file_name = field
            .file_name()
            .map(String::from)
            .ok_or_else(|| ApiError::bad_request("MISSING_FILENAME", "缺少文件名"))?;
        if !schematic_assets::is_plain_file_name(&file_name) {
            return Err(ApiError::bad_request("INVALID_NAME", "非法的文件名"));
        }
        if !schematic_assets::is_valid_schematic_ext(&file_name) {
            return Err(ApiError::bad_request(
                "SCHEMATIC_BAD_EXTENSION",
                "仅支持 .litematic / .schematic / .schem / .nbt 文件",
            ));
        }
        let data = field
            .bytes()
            .await
            .map_err(|e| ApiError::bad_request("UPLOAD_READ_ERROR", e.to_string()))?;
        if data.is_empty() {
            return Err(ApiError::bad_request("EMPTY_FILE", "文件为空"));
        }
        if data.len() as u64 > SCHEMATIC_MAX_BYTES {
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "SCHEMATIC_TOO_LARGE",
                "原理图文件过大",
            ));
        }
        let dst = dir.join(&file_name);
        if dst.exists() {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "SCHEMATIC_EXISTS",
                format!("已存在同名文件 '{file_name}'，请先重命名或删除"),
            ));
        }
        std::fs::write(&dst, &data).map_err(|e| ApiError::internal(format!("写入失败: {e}")))?;
        return Ok(StatusCode::NO_CONTENT);
    }
    Err(ApiError::bad_request(
        "MISSING_FILE",
        "缺少上传文件 (name=file)",
    ))
}

async fn schematic_bytes(
    AxumPath((id, name)): AxumPath<(String, String)>,
    State(state): State<SharedState>,
) -> ApiResult<Response> {
    if !schematic_assets::is_plain_file_name(&name) {
        return Err(ApiError::bad_request("INVALID_NAME", "非法的文件名"));
    }
    let r = resolve(&id, &state)?;
    let path = category_dir(&r, "schematics").join(&name);
    if !path.is_file() {
        return Err(ApiError::not_found(
            "SCHEMATIC_NOT_FOUND",
            format!("原理图 '{name}' 不存在"),
        ));
    }
    let meta = match std::fs::metadata(&path) {
        Ok(m) => m,
        Err(e) => return Err(ApiError::internal(format!("读取失败: {e}"))),
    };
    if meta.len() > SCHEMATIC_MAX_BYTES {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "SCHEMATIC_TOO_LARGE",
            "原理图文件过大，无法预览",
        ));
    }
    let bytes = std::fs::read(&path)?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/octet-stream")],
        bytes,
    )
        .into_response())
}

/// POST /instance/{id}/schematics/assets — 按调色板子集从用户游戏文件提取
/// blockstates/models/纹理（base64），磁盘缓存避免重复解 jar。
async fn schematic_assets(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(req): Json<SchematicAssetsRequest>,
) -> ApiResult<Json<schematic_assets::SchematicAssetsBundle>> {
    let inst = state
        .instance
        .get_by_id(&id)
        .ok_or_else(|| instance_not_found(&id))?;
    let game_version = inst.game_version.clone();
    if game_version.trim().is_empty() {
        return Err(ApiError::bad_request(
            "GAME_VERSION_MISSING",
            "实例缺少游戏版本，无法定位材质",
        ));
    }
    let game_root = {
        let base = PathBuf::from(&inst.game_dir);
        if base.is_absolute() {
            base
        } else {
            crate::settings::resolve_base_dir().join(base)
        }
    };
    if req.blocks.is_empty() {
        return Err(ApiError::bad_request(
            "MISSING_BLOCKS",
            "缺少要提取的方块列表",
        ));
    }
    // 去重、排序后与缓存匹配
    let mut blocks = req.blocks.clone();
    blocks.sort();
    blocks.dedup();
    // 始终附带 mogic stone 兜底：前端把缺材质的方块渲染为石头。
    if !blocks.iter().any(|b| b == "minecraft:stone") {
        blocks.push("minecraft:stone".to_string());
        blocks.sort();
    }
    let cache_key = schematic_assets::bundle_cache_key(&game_root, &game_version, &blocks);
    let cache_path = schematic_assets::bundle_cache_path(&state.data_dir, &cache_key);
    if let Some(cached) = schematic_assets::read_bundle_cache(&cache_path) {
        return Ok(Json(cached));
    }
    let source = schematic_assets::locate_asset_source(&game_root, &game_version)
        .map_err(|msg| ApiError::not_found("SCHEMATIC_ASSETS_NOT_FOUND", msg))?;
    let bundle = schematic_assets::extract_bundle(&source, &blocks)
        .map_err(|e| ApiError::internal(format!("材质提取失败: {e}")))?;
    schematic_assets::write_bundle_cache(&cache_path, &bundle);
    Ok(Json(bundle))
}

// =====================================================================
// Handlers: saves
// =====================================================================

async fn list_saves(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<FileEntryDto>>> {
    let r = resolve(&id, &state)?;
    Ok(Json(file_entries(&category_dir(&r, "saves"))))
}

async fn saves_metadata(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<SaveMetadataDto>>> {
    let r = resolve(&id, &state)?;
    let saves = state.core.local_resource_provider().create_saves(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
        &state.curse_forge_api_key,
    );
    let result: Vec<SaveMetadataDto> = saves
        .get_save_list()
        .into_iter()
        .map(|s| SaveMetadataDto {
            name: s.name,
            file_path: s.file_path,
            last_played: s.last_played,
            icon_base64: opt_nonempty(&s.icon),
        })
        .collect();
    Ok(Json(result))
}

async fn copy_save(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(req): Json<SaveCopyRequest>,
) -> ApiResult<StatusCode> {
    let r = resolve(&id, &state)?;
    let saves = state.core.local_resource_provider().create_saves(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
        &state.curse_forge_api_key,
    );
    copy_save_dir(
        saves.as_ref(),
        &category_dir(&r, "saves"),
        &req.name,
        &req.new_name,
    )?;
    Ok(StatusCode::OK)
}

async fn rename_save(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(req): Json<SaveRenameRequest>,
) -> ApiResult<StatusCode> {
    let r = resolve(&id, &state)?;
    let saves = state.core.local_resource_provider().create_saves(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
        &state.curse_forge_api_key,
    );
    let saves_dir = category_dir(&r, "saves");
    let path = saves_dir.join(&req.old_name).to_string_lossy().into_owned();
    saves.rename_save(&path, &req.new_name);
    Ok(StatusCode::OK)
}

async fn backup_save(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<NameQuery>,
) -> ApiResult<StatusCode> {
    let name = required_name(q.name)?;
    let r = resolve(&id, &state)?;
    let saves = state.core.local_resource_provider().create_saves(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
        &state.curse_forge_api_key,
    );
    let saves_dir = category_dir(&r, "saves");
    let path = saves_dir.join(&name).to_string_lossy().into_owned();
    saves.backup_save(&path);
    Ok(StatusCode::OK)
}

async fn delete_save(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<NameQuery>,
) -> ApiResult<StatusCode> {
    let name = required_name(q.name)?;
    let r = resolve(&id, &state)?;
    let path = category_dir(&r, "saves").join(&name);
    if path.is_dir() {
        let _ = std::fs::remove_dir_all(&path);
    }
    Ok(StatusCode::NO_CONTENT)
}

// =====================================================================
// Handlers: save settings (level.dat NBT, core services/local/level_dat.rs)
// =====================================================================

/// 解析存档目录并校验存在（不存在 → 404 SAVE_NOT_FOUND）。
fn save_settings_dir(r: &Resolved, name: &str) -> ApiResult<PathBuf> {
    let dir = category_dir(r, "saves").join(name);
    if !dir.is_dir() {
        return Err(ApiError::not_found(
            "SAVE_NOT_FOUND",
            format!("Save directory '{name}' not found"),
        ));
    }
    Ok(dir)
}

/// 创建 Saves 管理器（与 saves_metadata 一致）。
fn saves_manager(
    state: &crate::state::AppState,
    r: &Resolved,
) -> Box<dyn qomicex_core::api::local::SavesManager + Send + Sync> {
    state.core.local_resource_provider().create_saves(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
        &state.curse_forge_api_key,
    )
}

/// core 存档设置错误映射：文件级业务错误（Params）→ 400；其余 → 500。
fn map_level_dat_error(e: qomicex_core::error::Error) -> ApiError {
    match &e {
        qomicex_core::error::Error::Params { .. } => {
            ApiError::bad_request("BAD_REQUEST", e.to_string())
        }
        _ => ApiError::internal(e.to_string()),
    }
}

/// GET /instance/{id}/files/saves/{name}/settings — 读取存档设置。
async fn save_settings_get(
    AxumPath((id, name)): AxumPath<(String, String)>,
    State(state): State<SharedState>,
) -> ApiResult<Json<LevelDatSettings>> {
    let r = resolve(&id, &state)?;
    let save_dir = save_settings_dir(&r, &name)?;
    if !save_dir.join("level.dat").is_file() {
        return Err(ApiError::not_found(
            "SAVE_LEVEL_DAT_NOT_FOUND",
            format!("level.dat not found in save '{name}'"),
        ));
    }
    let saves = saves_manager(&state, &r);
    let settings = saves
        .read_level_dat_settings(&save_dir.to_string_lossy())
        .map_err(map_level_dat_error)?;
    Ok(Json(settings))
}

/// PUT /instance/{id}/files/saves/{name}/settings — 更新存档设置（写前备份+失败回滚）。
async fn save_settings_put(
    AxumPath((id, name)): AxumPath<(String, String)>,
    State(state): State<SharedState>,
    Json(req): Json<LevelDatSettings>,
) -> ApiResult<Json<LevelDatSettings>> {
    let r = resolve(&id, &state)?;
    let save_dir = save_settings_dir(&r, &name)?;
    if !save_dir.join("level.dat").is_file() {
        return Err(ApiError::not_found(
            "SAVE_LEVEL_DAT_NOT_FOUND",
            format!("level.dat not found in save '{name}'"),
        ));
    }
    let saves = saves_manager(&state, &r);
    let path = save_dir.to_string_lossy().into_owned();
    saves
        .update_level_dat_settings(&path, &req)
        .map_err(map_level_dat_error)?;
    // 返回服务器侧最新值（写回后重读，含默认补齐字段）。
    let updated = saves
        .read_level_dat_settings(&path)
        .map_err(map_level_dat_error)?;
    Ok(Json(updated))
}

/// POST /instance/{id}/files/saves/{name}/settings/restore — 从 level.dat_old 恢复。
async fn save_settings_restore(
    AxumPath((id, name)): AxumPath<(String, String)>,
    State(state): State<SharedState>,
) -> ApiResult<Json<LevelDatSettings>> {
    let r = resolve(&id, &state)?;
    let save_dir = save_settings_dir(&r, &name)?;
    if !save_dir.join("level.dat_old").is_file() {
        return Err(ApiError::not_found(
            "SAVE_LEVEL_DAT_OLD_NOT_FOUND",
            format!("level.dat_old not found in save '{name}'"),
        ));
    }
    let saves = saves_manager(&state, &r);
    let path = save_dir.to_string_lossy().into_owned();
    saves
        .restore_level_dat_from_old(&path)
        .map_err(map_level_dat_error)?;
    let settings = saves
        .read_level_dat_settings(&path)
        .map_err(map_level_dat_error)?;
    Ok(Json(settings))
}

// =====================================================================
// Handlers: servers (C# MapServerEndpoints)
// =====================================================================

/// 获取服务器列表（C# LoadServerList → OldServerEntryDto[]）。
async fn list_servers(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<OldServerEntryDto>>> {
    let r = resolve(&id, &state)?;
    let sm = state.core.local_resource_provider().create_server_manager(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
    );
    let result: Vec<OldServerEntryDto> = sm
        .load_server_list()
        .into_iter()
        .map(|s| OldServerEntryDto {
            name: s.name,
            ip: s.address,
            icon_base64: s.icon_base64,
            accept_textures: s.accept_textures,
        })
        .collect();
    Ok(Json(result))
}

/// 新增或更新服务器（C# AddOrUpdateServer(ServerEntry{Name, Address=Ip,
/// AcceptTextures=true}) → 200）。
async fn add_server(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Json(req): Json<AddServerRequest>,
) -> ApiResult<StatusCode> {
    let name = req
        .name
        .ok_or_else(|| ApiError::bad_request("MISSING_NAME", "name is required"))?;
    let ip = req
        .ip
        .ok_or_else(|| ApiError::bad_request("MISSING_IP", "ip is required"))?;
    let r = resolve(&id, &state)?;
    let sm = state.core.local_resource_provider().create_server_manager(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
    );
    sm.add_or_update_server(&qomicex_core::models::local::ServerEntry {
        name,
        address: ip,
        accept_textures: true,
        ..qomicex_core::models::local::ServerEntry::default()
    });
    Ok(StatusCode::OK)
}

/// 删除服务器（C# RemoveServer(ip)，?ip=xxx → 204 NoContent）。
async fn delete_server(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<IpQuery>,
) -> ApiResult<StatusCode> {
    let ip =
        q.ip.ok_or_else(|| ApiError::bad_request("MISSING_IP", "ip is required"))?;
    let r = resolve(&id, &state)?;
    let sm = state.core.local_resource_provider().create_server_manager(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
    );
    sm.remove_server(&ip);
    Ok(StatusCode::NO_CONTENT)
}

/// 查询服务器状态（C# GetServerStateByAddress，?address=xxx；
/// ServerState camelCase 序列化与前端 ServerState 一致，直通返回；
/// async 变体直调 core 编排核心，避免同步变体在 tokio worker 线程内 block_on panic）。
async fn server_ping(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
    Query(q): Query<AddressQuery>,
) -> ApiResult<Json<qomicex_core::models::local::ServerState>> {
    let address = q
        .address
        .ok_or_else(|| ApiError::bad_request("MISSING_ADDRESS", "address is required"))?;
    let r = resolve(&id, &state)?;
    let sm = state.core.local_resource_provider().create_server_manager(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
    );
    Ok(Json(sm.get_server_state_by_address_async(&address).await))
}

/// 发现局域网服务器（C# DiscoverLanServers(TimeSpan.FromSeconds(5))）。
async fn lan_games(
    AxumPath(id): AxumPath<String>,
    State(state): State<SharedState>,
) -> ApiResult<Json<Vec<qomicex_core::models::local::LanServerEntry>>> {
    let r = resolve(&id, &state)?;
    let sm = state.core.local_resource_provider().create_server_manager(
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        r.isolated,
    );
    Ok(Json(
        sm.discover_lan_servers(std::time::Duration::from_secs(5)),
    ))
}

// =====================================================================
// Options (per-instance options.txt; source: C# CreateGameSettingsOptions)
// =====================================================================

const GRAPHICS_BACKEND: &str = "preferredGraphicsBackend";

async fn supports_graphics_backend(root: &Path, version: &str) -> bool {
    crate::services::version_assets::asset_index_id(root, version)
        .await
        .and_then(|id| id.parse::<u32>().ok())
        .is_some_and(|id| id >= 31)
}

async fn option_items(
    options: &dyn OptionsProvider,
    language: &str,
    root: &Path,
    version: &str,
) -> ApiResult<Vec<OptionViewItem>> {
    let mut items = options
        .get_option_view_items(language)
        .map_err(|e| ApiError::internal(format!("读取 options.txt 失败: {e}")))?;
    if let Some(item) = items.iter_mut().find(|item| item.name == GRAPHICS_BACKEND) {
        item.is_available_in_current_version = supports_graphics_backend(root, version).await;
        if let Ok(value) = serde_json::from_str::<String>(&item.current_value) {
            item.current_value = value;
        }
    }
    Ok(items)
}

/// GET /instance/{id}/files/options — list all game settings.
async fn options_list(
    State(state): State<SharedState>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Vec<OptionViewItem>>> {
    let r = resolve(&id, &state)?;
    let inst = state
        .instance
        .get_by_id(&id)
        .ok_or_else(|| instance_not_found(&id))?;
    let language = settings::load_settings().language;
    let options = crate::services::options::create_options(
        &state.core,
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        &inst.game_version,
        r.isolated,
    );
    let root = to_absolute(Path::new(&inst.game_dir));
    Ok(Json(
        option_items(options.as_ref(), &language, &root, &r.version).await?,
    ))
}

/// GET /instance/{id}/files/options/{name} — single option definition.
async fn options_get(
    State(state): State<SharedState>,
    AxumPath((id, name)): AxumPath<(String, String)>,
) -> ApiResult<Json<OptionViewItem>> {
    let Json(items) = options_list(State(state), AxumPath(id)).await?;
    let item = items
        .into_iter()
        .find(|item| item.name == name)
        .ok_or_else(|| {
            ApiError::not_found("OPTION_NOT_FOUND", format!("Option '{name}' not found"))
        })?;
    Ok(Json(item))
}

/// PUT /instance/{id}/files/options/{name} — set an option value.
async fn options_put(
    State(state): State<SharedState>,
    AxumPath((id, name)): AxumPath<(String, String)>,
    Json(body): Json<OptionsPutBody>,
) -> ApiResult<StatusCode> {
    let r = resolve(&id, &state)?;
    let inst = state
        .instance
        .get_by_id(&id)
        .ok_or_else(|| instance_not_found(&id))?;
    let options = crate::services::options::create_options(
        &state.core,
        r.game_dir.to_str().unwrap_or_default(),
        &r.version,
        &inst.game_version,
        r.isolated,
    );
    let root = to_absolute(Path::new(&inst.game_dir));
    write_option(
        options.as_ref(),
        &root,
        &r.version,
        &inst.game_version,
        &name,
        body.value,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn write_option(
    options: &dyn OptionsProvider,
    root: &Path,
    version: &str,
    game_version: &str,
    name: &str,
    value: String,
) -> ApiResult<()> {
    let Some(definition) = options
        .get_definition(name)
        .map_err(|e| ApiError::internal(format!("读取 options.txt 失败: {e}")))?
    else {
        return Err(ApiError::bad_request(
            "OPTION_NOT_FOUND",
            format!("Option '{name}' not found"),
        ));
    };
    if !definition.is_available_in_current_version
        || (name == GRAPHICS_BACKEND && !supports_graphics_backend(root, version).await)
    {
        return Err(ApiError::bad_request(
            "OPTION_NOT_AVAILABLE",
            format!(
                "Option '{name}' is not available in version '{}'",
                game_version
            ),
        ));
    }
    // Minecraft 将图形后端保存为 JSON 字符串，API 与其他枚举一样使用裸值。
    let value = if name == GRAPHICS_BACKEND {
        if !definition.valid_values_raw.split(',').any(|v| v == value) {
            return Err(ApiError::bad_request(
                "INVALID_OPTION_VALUE",
                format!("Invalid value for '{name}'"),
            ));
        }
        format!("\"{value}\"")
    } else {
        value
    };
    options
        .set_option(name, &value)
        .map_err(|e| ApiError::internal(format!("写入 options.txt 失败: {e}")))
}

#[derive(Deserialize)]
struct OptionsPutBody {
    value: String,
}

// =====================================================================
// Utils / helpers
// =====================================================================

fn required_name(name: Option<String>) -> Result<String, ApiError> {
    name.ok_or_else(|| ApiError::bad_request("MISSING_NAME", "name is required"))
}

fn opt_nonempty(s: &str) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

fn positive_opt(v: i32) -> Option<i32> {
    if v > 0 {
        Some(v)
    } else {
        None
    }
}

fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn delete_file(path: &Path) {
    if path.is_file() {
        let _ = std::fs::remove_file(path);
    }
}

/// 删除期间的临时回收目录（相对 shaderpacks 目录）。删除先把 sidecar 与 pack
/// rename 进来，再从回收目录删除；中途崩溃只会留下这个目录，由下一次删除清空（#465）。
const SHADERPACK_TRASH_DIR: &str = ".qomicex-trash";

/// 同一进程内的删除串行化：回收目录清理与本次 rename 不能和另一次删除交错。
static SHADERPACK_DELETE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

/// OptiFine/Iris 把每个包的选项写在同目录的 `{包条目名}.txt`（包名含扩展名，
/// 即 `BSL.zip.txt`），只删本体会让同名重装沿用旧配置。
///
/// 用 `metadata` 而不是 `Path::is_file()`：后者把权限/元数据错误也压成 false，
/// 会让「无法判断」被当成「不是文件」静默返回 204。
///
/// pack 不存在或不是普通文件时不动 sidecar：`.txt` 可能是用户自己创建的同名
/// 文本，只有确认 pack 是普通文件才清理。
///
/// 顺序是 sidecar → pack：崩溃后留下的是「pack 还在」而不是孤儿 `.txt`。两步都
/// 走同卷 rename，失败时把已移走的移回（#464/#465）。
fn delete_shaderpack_files(dir: &Path, name: &str) -> ApiResult<()> {
    // 拒绝 `../config/foo` 这类输入：本函数会动两个路径（pack 与 `{name}.txt`），
    // 拼接前必须保证 name 是单个普通文件名，否则会碰 shaderpacks 目录外。
    validate_shaderpack_file_name(name)?;
    let _serial = SHADERPACK_DELETE_LOCK
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    cleanup_shaderpack_trash(dir);

    let pack = dir.join(name);
    match std::fs::metadata(&pack) {
        Ok(meta) if meta.is_file() => {}
        // 目录包保持原语义：成功返回且不碰 `.txt`。
        Ok(_) => return Ok(()),
        // 包已不存在（并发删除/上次已删）：`.txt` 可能是用户自建文本，不能顺手删。
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(map_delete_shaderpack_error(e)),
    }

    let sidecar = dir.join(format!("{name}.txt"));
    // 旧 sidecar 的身份：删除窗口里被同名新装/游戏重写的 `.txt` 不属于旧包（#464）。
    // shortcut: 同长度且同一时间戳粒度内的重写无法区分；运行中的游戏已被 handler
    // 拒绝（#462），剩下的是启动器内同名安装。
    let old_sidecar = file_identity(&sidecar);

    let trash = dir.join(SHADERPACK_TRASH_DIR);
    std::fs::create_dir_all(&trash).map_err(map_delete_shaderpack_error)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let stash_pack = trash.join(format!("{stamp}.pack"));
    let stash_sidecar = trash.join(format!("{stamp}.txt"));

    let moved_sidecar = if old_sidecar.is_some() && file_identity(&sidecar) == old_sidecar {
        std::fs::rename(&sidecar, &stash_sidecar).map_err(map_delete_shaderpack_error)?;
        true
    } else {
        false
    };

    if let Err(e) = std::fs::rename(&pack, &stash_pack) {
        if moved_sidecar {
            let _ = std::fs::rename(&stash_sidecar, &sidecar);
        }
        return Err(map_delete_shaderpack_error(e));
    }

    // 提交：回收目录里的条目删失败时把仍在的移回原名（移回也失败就留给下次清理）。
    let mut failure = std::fs::remove_file(&stash_pack).err();
    if failure.is_none() && moved_sidecar {
        failure = std::fs::remove_file(&stash_sidecar).err();
    }
    if let Some(e) = failure {
        if !pack.exists() {
            let _ = std::fs::rename(&stash_pack, &pack);
        }
        if moved_sidecar && !sidecar.exists() {
            let _ = std::fs::rename(&stash_sidecar, &sidecar);
        }
        return Err(map_delete_shaderpack_error(e));
    }
    Ok(())
}

/// `(长度, 修改时间)`：判断 sidecar 在删除窗口里是否已被同名新装/游戏重写。
fn file_identity(path: &Path) -> Option<(u64, Option<std::time::SystemTime>)> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    Some((meta.len(), meta.modified().ok()))
}

/// 清空回收目录。只有本模块的删除会往里写条目，且进程内删除已串行化，
/// 因此不会清掉正在进行中的删除。
fn cleanup_shaderpack_trash(dir: &Path) {
    let trash = dir.join(SHADERPACK_TRASH_DIR);
    let Ok(entries) = std::fs::read_dir(&trash) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let result = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(e) = result {
            tracing::warn!("shaderpack trash cleanup failed {}: {e}", path.display());
        }
    }
}

/// 把光影包删除的 io 错误转成对外 `ApiError`：占用 → 409，其余沿用通用映射
/// （PermissionDenied→403 / 其它→500）。不要把占用和权限错误都压成 500，
/// 前端要能区分「关掉游戏再试」和「没权限」。
fn map_delete_shaderpack_error(e: std::io::Error) -> ApiError {
    if is_file_in_use(&e) {
        let mut err = ApiError::conflict(
            "SHADERPACK_FILE_IN_USE",
            "shaderpack file is in use by another process",
        );
        err.detail = Some(e.to_string());
        return err;
    }
    ApiError::from(e)
}

/// 复制存档目录（`saves/{name}` → `saves/{new_name}`）。
///
/// 新名字先按纯文件名校验（拒绝分隔符、`..`、空串）；目标已存在 → 409，
/// 不覆盖、不合并——复制到已有存档上会静默改掉玩家数据。目录复制走 core 的
/// `copy_save`（失败会回滚本次新建的目录）。
fn copy_save_dir(
    saves: &dyn qomicex_core::api::local::SavesManager,
    saves_dir: &Path,
    name: &str,
    new_name: &str,
) -> ApiResult<()> {
    validate_plain_file_name(new_name)?;
    let src = saves_dir.join(name);
    if !src.is_dir() {
        return Err(ApiError::not_found(
            "SAVE_NOT_FOUND",
            "Save directory not found",
        ));
    }
    let dest = saves_dir.join(new_name);
    if dest.exists() {
        return Err(ApiError::conflict(
            "SAVE_ALREADY_EXISTS",
            "Save already exists",
        ));
    }
    let (Some(src), Some(dest)) = (src.to_str(), dest.to_str()) else {
        return Err(ApiError::internal("save path is not valid UTF-8"));
    };
    saves.copy_save(src, dest).map_err(|e| {
        tracing::warn!("copy save {name} -> {new_name} failed: {e}");
        let already_exists = matches!(
            &e,
            qomicex_core::error::Error::Params { source: Some(source), .. }
                if source
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::AlreadyExists)
        );
        if already_exists {
            ApiError::conflict("SAVE_ALREADY_EXISTS", "Save already exists")
        } else {
            ApiError::internal(format!("copy save failed: {e}"))
        }
    })
}

fn instance_not_found(id: &str) -> ApiError {
    ApiError::not_found("INSTANCE_NOT_FOUND", format!("Instance {id} not found"))
}

/// 实例的 `saves` 目录（按版本隔离规则解析）。供其它端点模块复用。
pub(crate) fn instance_saves_dir(id: &str, state: &crate::state::AppState) -> ApiResult<PathBuf> {
    Ok(category_dir(&resolve(id, state)?, "saves"))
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

/// Fallback remote-icon enrichment for mods without a local icon. Mirrors C#
/// FillRemoteIcons: CurseForge by mod id, then Modrinth by project id/slug.
/// CF 与 MR 反查并行（tokio::join!）。All errors are swallowed so a lookup
/// failure cannot break the metadata flow.
async fn fill_remote_icons(client: &reqwest::Client, api_key: &str, result: &mut [ModMetadataDto]) {
    let empty: Vec<usize> = result
        .iter()
        .enumerate()
        .filter(|(_, m)| m.icon_base64.is_none())
        .map(|(i, _)| i)
        .collect();
    if empty.is_empty() {
        return;
    }

    // CurseForge: POST /v1/mods with {"modIds":[...]}.
    let cf_idx: Vec<usize> = empty
        .iter()
        .copied()
        .filter(|&i| result[i].curse_forge_id.is_some())
        .collect();
    // Modrinth: GET /v2/projects?ids=[...].
    let mr_idx: Vec<usize> = empty
        .iter()
        .copied()
        .filter(|&i| result[i].icon_url.is_none() && result[i].modrinth_id.is_some())
        .collect();

    let cf_ids: Vec<i32> = cf_idx
        .iter()
        .map(|&i| result[i].curse_forge_id.unwrap_or(0))
        .collect();
    let mr_pids: Vec<String> = mr_idx
        .iter()
        .filter_map(|&i| result[i].modrinth_id.clone())
        .collect();

    let cf_fut = async {
        if cf_ids.is_empty() || api_key.is_empty() {
            return None;
        }
        let body = serde_json::json!({ "modIds": cf_ids });
        let resp = client
            .post("https://api.curseforge.com/v1/mods")
            .header("x-api-key", api_key)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await;
        if let Ok(resp) = resp {
            if resp.status().is_success() {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(array) = json.get("data").and_then(|d| d.as_array()) {
                        return Some(array.clone());
                    }
                }
            }
        }
        None
    };

    let mr_fut = async {
        if mr_pids.is_empty() {
            return None;
        }
        let resp = client
            .get("https://api.modrinth.com/v2/projects")
            .query(&[("ids", serde_json::json!(mr_pids).to_string())])
            .send()
            .await;
        if let Ok(resp) = resp {
            if resp.status().is_success() {
                if let Ok(array) = resp.json::<serde_json::Value>().await {
                    if let Some(array) = array.as_array() {
                        return Some(array.clone());
                    }
                }
            }
        }
        None
    };

    let (cf_array, mr_array) = tokio::join!(cf_fut, mr_fut);

    if let Some(array) = cf_array {
        for item in array {
            let mod_id = item.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            let name = item.get("name").and_then(|v| v.as_str());
            let url = item
                .get("logo")
                .and_then(|l| l.get("url"))
                .and_then(|u| u.as_str());
            let id = mod_id as i32;
            for &i in &cf_idx {
                if result[i].curse_forge_id == Some(id) {
                    if let Some(name) = name {
                        result[i].name = name.to_string();
                    }
                    if result[i].icon_url.is_none() {
                        if let Some(url) = url {
                            result[i].icon_url = Some(url.to_string());
                        }
                    }
                }
            }
        }
    }

    if let Some(array) = mr_array {
        for item in array {
            let url = item.get("icon_url").and_then(|u| u.as_str());
            let url = match url {
                Some(u) if !u.is_empty() => Some(u.to_string()),
                _ => None,
            };
            let title = item.get("title").and_then(|v| v.as_str());
            let pid = item.get("id").and_then(|v| v.as_str());
            let slug = item.get("slug").and_then(|v| v.as_str());
            for &i in &mr_idx {
                let mine = result[i].modrinth_id.as_deref();
                if mine.is_some() && (mine == pid || mine == slug) {
                    if let Some(title) = title {
                        result[i].name = title.to_string();
                    }
                    if result[i].icon_url.is_none() {
                        if let Some(url) = url.clone() {
                            result[i].icon_url = Some(url);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod mod_download_tests {
    use super::*;

    /// **安全回归（任意文件删除）**：`change-version` 的旧文件名会被 `dir.join` 拼接后
    /// 交给 `delete_mod_file`。只校验新文件名是不够的 —— 早期实现下
    /// `fileName: "../../x"` 能删掉 mods 目录之外的任意文件。所有用户提供的文件名
    /// 都必须先过同一道校验。
    ///
    /// **必须跨平台一致**：这条断言在 Ubuntu CI 上曾经失败 —— 当时只依赖
    /// `Path::components()`，而 `..\..\evil.jar` 在 Linux 上被当成单个普通分量放行。
    #[test]
    fn rejects_path_traversal_and_absolute_names() {
        let evil = [
            "../evil.jar",
            "../../evil.jar",
            "..\\..\\evil.jar",
            "sub/evil.jar",
            "sub\\evil.jar",
            "/etc/passwd",
            "C:\\Windows\\System32\\evil.dll",
            "\\\\server\\share\\evil.jar",
            // 冒号：Windows 盘符相对路径与备用数据流
            "C:evil.jar",
            "a.jar:ads",
            "",
            "   ",
            ".",
            "..",
            // 控制字符：NUL 会被下层 C 接口截断，`a\0b` 与 `a` 指向同一文件
            "a\0b",
            "\0",
            "evil\n.jar",
        ];
        for name in evil {
            assert!(
                validate_plain_file_name(name).is_err(),
                "该文件名必须被拒绝（否则可越出 mods 目录）: {name:?}"
            );
        }
    }

    /// 正常 mod 文件名（含中文、空格、多点）必须放行，避免过度收紧把正常用法挡掉。
    #[test]
    fn accepts_plain_mod_file_names() {
        let ok = [
            "sodium-fabric-0.5.8.jar",
            "我的模组 1.0.jar",
            "mod.name.with.dots.jar",
            "a.jar.disabled",
        ];
        for name in ok {
            assert!(
                validate_plain_file_name(name).is_ok(),
                "该文件名应被接受: {name:?}"
            );
        }
    }

    /// **正确性回归（Windows 同名原地重下）**：`commit_downloaded_file` 在目标已存在时
    /// 也必须成功。Windows 上裸 `rename` 到已存在的目标会失败，而「新版本文件名与旧版本
    /// 相同」是本端点的正常用法，不能因此白下。
    #[test]
    fn commit_replaces_existing_destination() {
        let dir = std::env::temp_dir().join(format!("qomicex-commit-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("mod.jar");
        let tmp = dir.join(".mod.jar.part");

        std::fs::write(&dest, b"OLD").unwrap();
        std::fs::write(&tmp, b"NEW").unwrap();

        commit_downloaded_file(&tmp, &dest).expect("目标已存在时也必须能就位（同名原地重下）");
        assert_eq!(std::fs::read(&dest).unwrap(), b"NEW");
        assert!(!tmp.exists(), "临时文件应已消失");

        // 目标不存在时也要正常
        let dest2 = dir.join("fresh.jar");
        let tmp2 = dir.join(".fresh.jar.part");
        std::fs::write(&tmp2, b"FRESH").unwrap();
        commit_downloaded_file(&tmp2, &dest2).unwrap();
        assert_eq!(std::fs::read(&dest2).unwrap(), b"FRESH");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use tower::ServiceExt;

    /// 临时目录，写法参考 `util/pcl_icon.rs` 的 `temp_dir(tag)`：只用 std 的
    /// `std::env::temp_dir()`，不引入 `tempfile` 依赖（与仓库现有测试保持一致）。
    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "qomicex-instance-files-test-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn graphics_backend_requires_asset_index_and_round_trips_json_strings() {
        let root = temp_dir("graphics-backend");
        let version = "custom-loader";
        let child = root.join("versions").join(version);
        let parent = root.join("versions").join("base");
        std::fs::create_dir_all(&child).unwrap();
        std::fs::create_dir_all(&parent).unwrap();
        std::fs::write(
            child.join("custom-loader.json"),
            r#"{"inheritsFrom":"base"}"#,
        )
        .unwrap();
        let metadata = parent.join("base.json");
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(
            outside.join("outside.json"),
            r#"{"assetIndex":{"id":"31"}}"#,
        )
        .unwrap();
        std::fs::write(&metadata, r#"{"inheritsFrom":"../outside"}"#).unwrap();
        assert!(!supports_graphics_backend(&root, version).await);
        std::fs::remove_file(&metadata).unwrap();
        let options = crate::services::options::create_options(
            &crate::test_support::core(),
            root.to_str().unwrap(),
            version,
            "1.20.1",
            true,
        );
        let read = async || {
            option_items(options.as_ref(), "en-US", &root, version)
                .await
                .unwrap()
                .into_iter()
                .find(|item| item.name == GRAPHICS_BACKEND)
                .unwrap()
        };
        let write = |value: &str| {
            write_option(
                options.as_ref(),
                &root,
                version,
                "1.20.1",
                GRAPHICS_BACKEND,
                value.to_string(),
            )
        };
        assert!(!read().await.is_available_in_current_version);
        for id in ["30", r#""legacy""#, r#""1.20""#, "null"] {
            std::fs::write(&metadata, format!(r#"{{"assetIndex":{{"id":{id}}}}}"#)).unwrap();
            assert!(!read().await.is_available_in_current_version);
            assert_eq!(
                write("vulkan").await.unwrap_err().code,
                "OPTION_NOT_AVAILABLE"
            );
        }
        assert!(!child.join("options.txt").exists());

        std::fs::write(&metadata, r#"{"assetIndex":{"id":"31"}}"#).unwrap();
        let item = read().await;
        assert!(item.is_available_in_current_version);
        assert_eq!(item.value_kind, "Enum");
        assert_eq!(item.valid_values_raw, "default,opengl,vulkan");
        for value in ["default", "opengl", "vulkan"] {
            write(value).await.unwrap();
            assert_eq!(read().await.current_value, value);
            assert_eq!(
                std::fs::read_to_string(child.join("options.txt"))
                    .unwrap()
                    .trim(),
                format!(r#"{GRAPHICS_BACKEND}:"{value}""#)
            );
        }
        std::fs::write(&metadata, r#"{"assetIndex":{"id":32}}"#).unwrap();
        assert_eq!(
            write("unknown").await.unwrap_err().code,
            "INVALID_OPTION_VALUE"
        );
        assert_eq!(read().await.current_value, "vulkan");
        let _ = std::fs::remove_dir_all(root);
    }

    /// 更新检查缓存必须按加载器校验（PR #258 评审指出）。
    ///
    /// 危害链：`PUT /instance/{id}` 只改 `loader` 时，mods 目录与实例 ID 都不变，
    /// 而 `refresh_mod_updates` 是按 loader 扫描本地模组、按 loader 筛选远程版本，
    /// 命中旧缓存会拿旧 loader 的 `file_name` / `download_url` / `new_file_name` 去
    /// 删旧文件、装新文件。故 loader 不一致必须判为不可用。
    #[test]
    fn update_cache_rejects_entry_written_under_other_loader() {
        let entry = |loader: Option<&str>| UpdateCacheEntry {
            fetched_at: 0,
            updates: Vec::new(),
            loader: loader.map(str::to_string),
        };

        // 同侧 → 可用（大小写/空白归一，与 ModsCacheEntry 口径一致）
        assert!(update_cache_usable(&entry(Some("forge")), Some("forge")));
        assert!(update_cache_usable(&entry(Some(" Forge ")), Some("FORGE")));
        // Cleanroom 是 Forge fork，元数据同为 mods.toml → 与 Forge 同侧
        assert!(update_cache_usable(
            &entry(Some("cleanroom")),
            Some("forge")
        ));

        // 跨侧 → 不可用（正是本评审要堵的路径）
        assert!(!update_cache_usable(&entry(Some("forge")), Some("fabric")));
        assert!(!update_cache_usable(&entry(Some("fabric")), Some("forge")));
        // NeoForge 独占一侧：与 Forge 也不同侧
        assert!(!update_cache_usable(
            &entry(Some("neoforge")),
            Some("forge")
        ));
        assert!(!update_cache_usable(
            &entry(Some("forge")),
            Some("neoforge")
        ));

        // 旧缓存（无 loader 字段）与已知加载器：Fabric 侧按等价视为可用，
        // Forge/NeoForge 侧不可用（宁可重扫，也不返回可能错侧的历史结果）
        assert!(update_cache_usable(&entry(None), Some("fabric")));
        assert!(!update_cache_usable(&entry(None), Some("forge")));
        assert!(!update_cache_usable(&entry(None), Some("neoforge")));
    }

    /// 缓存条目缺 `loader` 字段时仍可反序列化（兼容评审前写入的旧缓存文件），
    /// 且 `loader` 为 `None` → 交由 [`update_cache_usable`] 判不可用（Forge 侧）。
    #[test]
    fn update_cache_entry_deserializes_without_loader_field() {
        let json = r#"{"fetchedAt":1700000000,"updates":[]}"#;
        let cache: UpdateCacheEntry = serde_json::from_str(json).unwrap();
        assert_eq!(cache.loader, None);
        assert!(!update_cache_usable(&cache, Some("forge")));
    }

    #[test]
    fn mods_cache_is_published_only_when_directory_signature_is_stable() {
        let dir = temp_dir("mods-cache-signature");
        let entry = ModMetadataDto {
            file_name: "mod.jar".into(),
            name: "mod".into(),
            version: "1".into(),
            description: String::new(),
            authors: Vec::new(),
            icon_url: None,
            icon_base64: None,
            curse_forge_id: None,
            modrinth_id: None,
            modrinth_version_id: None,
            curse_forge_file_id: None,
            source: None,
            mcmod_id: None,
            chinese_name: None,
            active: true,
            file_size: 1,
            last_modified: String::new(),
            mod_id: "mod".into(),
            dependencies: Vec::new(),
            provides_ids: Vec::new(),
        };
        assert!(!publish_mods_cache(
            &dir,
            "test",
            vec![entry.clone()],
            MODS_CACHE_TTL_SECS,
            1,
            2,
            Some("fabric")
        ));
        assert!(read_mods_cache(&dir, "test", 2, Some("fabric")).is_none());
        assert!(publish_mods_cache(
            &dir,
            "test",
            vec![entry],
            MODS_CACHE_TTL_SECS,
            2,
            2,
            Some("fabric")
        ));
        let cached = read_mods_cache(&dir, "test", 2, Some("fabric")).unwrap();
        assert_eq!(cached.len(), 1);
        assert_eq!(cached[0].file_name, "mod.jar");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn loader_provided_ids_follow_version_thresholds_and_aliases() {
        assert_eq!(
            loader_provided_ids(Some("Fabric"), Some("0.15.0"), None),
            ["mixinextras", "com_github_llamalad7_mixinextras"]
        );
        assert!(loader_provided_ids(Some("fabric"), Some("0.14.25"), None).is_empty());
        assert!(loader_provided_ids(Some("fabric"), None, None).is_empty());
        assert!(loader_provided_ids(Some("fabric"), Some("0.15.x"), None).is_empty());
        assert!(loader_provided_ids(Some("forge"), Some("47.1.0"), None).is_empty());
        assert_eq!(
            loader_provided_ids(Some("Quilt"), Some("0.23.0"), None),
            ["mixinextras", "com_github_llamalad7_mixinextras"]
        );
        assert!(loader_provided_ids(Some("quilt"), Some("0.23.0-beta.1"), None).is_empty());
        assert_eq!(
            loader_provided_ids(Some("quilt"), Some("0.26.2-beta.1"), None),
            ["mixinextras", "com_github_llamalad7_mixinextras"]
        );
        assert_eq!(
            loader_provided_ids(Some("neoforge"), Some("20.2.84-beta"), None),
            ["mixinextras"]
        );
        assert_eq!(
            loader_provided_ids(Some("neoforge"), Some("20.2.84"), None),
            ["mixinextras"]
        );
        assert!(loader_provided_ids(Some("neoforge"), Some("20.2.83-beta"), None).is_empty());
        assert_eq!(
            loader_provided_ids(Some("neoforge"), Some("21.1.233"), None),
            ["mixinextras"]
        );
    }

    #[test]
    fn quilt_disable_flag_uses_last_command_line_value() {
        let disabled = "-Dloader.disable_builtin_mixin_extras=true";
        assert!(loader_provided_ids(Some("quilt"), Some("0.23.0"), Some(disabled)).is_empty());
        assert!(loader_provided_ids(
            Some("quilt"),
            Some("0.23.0"),
            Some(r#"-Xmx2G "-Dloader.disable_builtin_mixin_extras=true""#)
        )
        .is_empty());
        assert_eq!(
            loader_provided_ids(
                Some("quilt"),
                Some("0.23.0"),
                Some(
                    "-Dloader.disable_builtin_mixin_extras=true -Dloader.disable_builtin_mixin_extras=false"
                )
            )
            .len(),
            2
        );
        assert_eq!(
            loader_provided_ids(
                Some("quilt"),
                Some("0.23.0"),
                Some(
                    "-Dloader.disable_builtin_mixin_extras=true -Dloader.disable_builtin_mixin_extras"
                )
            )
            .len(),
            2
        );
        assert!(loader_provided_ids(
            Some("quilt"),
            Some("0.23.0"),
            Some(
                "-Dloader.disable_builtin_mixin_extras -Dloader.disable_builtin_mixin_extras=true"
            )
        )
        .is_empty());
        assert!(loader_provided_ids(
            Some("quilt"),
            Some("0.23.0"),
            Some(
                "-Dloader.disable_builtin_mixin_extras=true -Dloader.disable_builtin_mixin_extras.extra=false"
            )
        )
        .is_empty());
        assert_eq!(
            loader_provided_ids(Some("fabric"), Some("0.15.0"), Some(disabled)).len(),
            2
        );
        assert_eq!(
            loader_provided_ids(
                Some("quilt"),
                Some("0.23.0"),
                Some("-Dloader.disable_builtin_mixin_extras=TRUE")
            )
            .len(),
            0
        );
    }

    #[test]
    fn delete_mod_file_removes_existing_jar() {
        let dir = temp_dir("jar");
        let jar = dir.join("example.jar");
        std::fs::write(&jar, b"jar").unwrap();

        delete_mod_file(&jar).unwrap();
        assert!(!jar.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// OptiFine/Iris 把光影包选项写在同目录的 `{包条目名}.txt`（含扩展名，
    /// 如 `BSL.zip.txt`）。删除光影包必须一并删掉它，否则同名重装会沿用旧配置；
    /// 其他包的选项文件不能被牵连。
    #[test]
    fn delete_shaderpack_removes_sidecar_options_file() {
        let dir = temp_dir("shaderpack-options");
        let pack = dir.join("BSL.zip");
        let options = dir.join("BSL.zip.txt");
        let other = dir.join("Photon.zip");
        std::fs::write(&pack, b"zip").unwrap();
        std::fs::write(&options, b"sun=true").unwrap();
        std::fs::write(&other, b"zip").unwrap();

        delete_shaderpack_files(&dir, "BSL.zip").unwrap();

        assert!(!pack.exists(), "光影包本体应被删除");
        assert!(!options.exists(), "同名选项配置应被一并删除");
        assert!(other.exists(), "其他光影包不应受影响");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `name` 含路径分隔符或 `..` 时拒绝，避免删到 shaderpacks 目录外（含 `.txt`）。
    #[test]
    fn delete_shaderpack_rejects_path_traversal() {
        let dir = temp_dir("shaderpack-traversal");
        let shaderpacks = dir.join("shaderpacks");
        let config = dir.join("config");
        std::fs::create_dir_all(&shaderpacks).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("iris.properties"), b"shaders=BSL").unwrap();

        let err = delete_shaderpack_files(&shaderpacks, "../config/iris.properties").unwrap_err();

        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert!(
            config.join("iris.properties").exists(),
            "目录外文件不应被删除"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 目录包不是普通文件：保持原语义返回成功，且不碰 `.txt`。
    #[test]
    fn delete_shaderpack_keeps_sidecar_for_directory_pack() {
        let dir = temp_dir("shaderpack-dir-pack");
        let dir_pack = dir.join("BSL.zip");
        let dir_options = dir.join("BSL.zip.txt");
        std::fs::create_dir_all(&dir_pack).unwrap();
        std::fs::write(&dir_options, b"sun=true").unwrap();

        delete_shaderpack_files(&dir, "BSL.zip").unwrap();

        assert!(dir_pack.is_dir(), "目录条目不应被删除");
        assert!(dir_options.exists(), "目录包的选项文件不应被误删");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 包已不存在：不动 sidecar。`.txt` 可能是用户自己创建的同名文本，
    /// 不能因为「重试补删」而误删。
    #[test]
    fn delete_shaderpack_keeps_sidecar_when_pack_missing() {
        let dir = temp_dir("shaderpack-missing-pack");
        let options = dir.join("BSL.zip.txt");
        std::fs::write(&options, b"sun=true").unwrap();

        delete_shaderpack_files(&dir, "BSL.zip").unwrap();

        assert!(options.exists(), "pack 不存在时不应删除同名文本");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `.txt` 后缀把名字推出文件系统上限：视为没有 sidecar，返回成功。
    ///
    /// 用 255 字符的合法名字（`name` 能落盘、`{name}.txt` 超出单段上限）真实触发
    /// `InvalidFilename`；文件系统不支持时跳过。
    #[test]
    fn delete_shaderpack_tolerates_sidecar_name_too_long() {
        let dir = temp_dir("shaderpack-long-name");
        let name = format!("{}.zip", "a".repeat(251));
        let pack = dir.join(&name);
        if std::fs::write(&pack, b"zip").is_err() {
            eprintln!("skip: 文件系统不支持 255 字符文件名");
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }

        let sidecar = dir.join(format!("{name}.txt"));
        assert_eq!(
            std::fs::remove_file(&sidecar).unwrap_err().kind(),
            std::io::ErrorKind::InvalidFilename,
            "加 .txt 后应触发名过长错误，否则用例没覆盖到目标分支"
        );

        delete_shaderpack_files(&dir, &name).expect("加 .txt 后超长应视为无 sidecar");

        assert!(!pack.exists(), "pack 本体仍应被删除");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Unix 上 `:` 是合法文件名字符（Windows 才需要拒绝盘符/ADS）。
    #[cfg(unix)]
    #[test]
    fn delete_shaderpack_accepts_colon_on_unix() {
        let dir = temp_dir("shaderpack-colon");
        let pack = dir.join("BSL:test.zip");
        let options = dir.join("BSL:test.zip.txt");
        std::fs::write(&pack, b"zip").unwrap();
        std::fs::write(&options, b"sun=true").unwrap();

        delete_shaderpack_files(&dir, "BSL:test.zip").unwrap();

        assert!(!pack.exists(), "含冒号的光影包应可删除");
        assert!(!options.exists(), "同名选项文件应一并删除");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Windows 上逗号以外的 `:` 仍要拒绝（盘符/备用数据流）。
    #[cfg(windows)]
    #[test]
    fn delete_shaderpack_rejects_colon_on_windows() {
        let err = validate_shaderpack_file_name("C:evil.zip").unwrap_err();
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
    }

    /// 连续删除两次：第二次找不到 pack 与 `.txt`，仍应返回成功而不是 404/500。
    #[test]
    fn delete_shaderpack_twice_is_ok() {
        let dir = temp_dir("shaderpack-twice");
        let pack = dir.join("BSL.zip");
        let options = dir.join("BSL.zip.txt");
        std::fs::write(&pack, b"zip").unwrap();
        std::fs::write(&options, b"sun=true").unwrap();

        delete_shaderpack_files(&dir, "BSL.zip").unwrap();
        delete_shaderpack_files(&dir, "BSL.zip").unwrap();

        assert!(!pack.exists());
        assert!(!options.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 只装配文件端点所需状态的 router（#463）：不构造完整 `AppState`。
    fn shaderpack_test_app(tag: &str) -> (Router, PathBuf, Arc<LaunchTracker>) {
        let dir = temp_dir(tag);
        let instance = Arc::new(InstanceService::new_for_test(&dir));
        instance
            .create(crate::services::instance::GameInstance {
                id: "test".to_string(),
                name: "test".to_string(),
                game_version: "1.20.1".to_string(),
                game_dir: dir.to_string_lossy().into_owned(),
                version_isolation: Some(false),
                ..Default::default()
            })
            .unwrap();
        let launch_tracker = Arc::new(LaunchTracker::new(crate::test_support::core()));
        let app = Router::new()
            .route(
                "/instance/{id}/files/shaderpacks",
                delete(delete_shaderpack),
            )
            .with_state(FilesState {
                instance,
                launch_tracker: launch_tracker.clone(),
            });
        (app, dir, launch_tracker)
    }

    fn delete_shaderpack_request() -> Request<Body> {
        Request::builder()
            .method("DELETE")
            .uri("/instance/test/files/shaderpacks?name=BSL.zip")
            .body(Body::empty())
            .unwrap()
    }

    /// handler 接线（#463）：`delete_shaderpack` 被改回「只删 pack、不调 helper」时
    /// 本用例必须失败。
    #[tokio::test]
    async fn delete_shaderpack_handler_removes_pack_and_sidecar() {
        let (app, dir, _) = shaderpack_test_app("handler-delete");
        let shaderpacks = dir.join("shaderpacks");
        std::fs::create_dir_all(&shaderpacks).unwrap();
        let pack = shaderpacks.join("BSL.zip");
        let options = shaderpacks.join("BSL.zip.txt");
        std::fs::write(&pack, b"zip").unwrap();
        std::fs::write(&options, b"sun=true").unwrap();

        let res = app.oneshot(delete_shaderpack_request()).await.unwrap();

        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        assert!(!pack.exists(), "handler 应删除 pack 本体");
        assert!(!options.exists(), "handler 应连带删除同名 sidecar");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 运行中/启动中的实例拒绝删除（#462）：409 `SHADERPACK_FILE_IN_USE`，文件不动。
    #[tokio::test]
    async fn delete_shaderpack_handler_rejects_running_instance() {
        let (app, dir, tracker) = shaderpack_test_app("handler-running");
        let shaderpacks = dir.join("shaderpacks");
        std::fs::create_dir_all(&shaderpacks).unwrap();
        let pack = shaderpacks.join("BSL.zip");
        let options = shaderpacks.join("BSL.zip.txt");
        std::fs::write(&pack, b"zip").unwrap();
        std::fs::write(&options, b"sun=true").unwrap();

        tracker.track("test", 12345);
        let res = app
            .clone()
            .oneshot(delete_shaderpack_request())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CONFLICT);
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["code"], "SHADERPACK_FILE_IN_USE");
        assert!(pack.exists() && options.exists(), "运行中不应动任何文件");

        // 在途启动（stage=starting，states 里还没有进程）同样要拒绝。
        tracker.remove_state("test");
        assert!(tracker.try_begin_launch("test"));
        let res = app.oneshot(delete_shaderpack_request()).await.unwrap();
        assert_eq!(res.status(), StatusCode::CONFLICT);
        assert!(pack.exists() && options.exists());
        tracker.cancel_and_remove("test");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// sidecar 移走后 pack rename 失败：sidecar 移回，回收目录不留残余。
    #[cfg(windows)]
    #[test]
    fn delete_shaderpack_rolls_back_sidecar_when_pack_locked() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = temp_dir("shaderpack-rollback");
        let pack = dir.join("BSL.zip");
        let options = dir.join("BSL.zip.txt");
        std::fs::write(&pack, b"zip").unwrap();
        std::fs::write(&options, b"sun=true").unwrap();
        let _lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&pack)
            .unwrap();

        let err = delete_shaderpack_files(&dir, "BSL.zip").unwrap_err();

        assert_eq!(err.status, StatusCode::CONFLICT);
        assert_eq!(err.code, "SHADERPACK_FILE_IN_USE");
        assert!(pack.exists(), "pack 未移走");
        assert!(options.exists(), "已移走的 sidecar 应回滚");
        let trash = dir.join(SHADERPACK_TRASH_DIR);
        assert_eq!(
            std::fs::read_dir(&trash).map(|d| d.count()).unwrap_or(0),
            0,
            "回滚后回收目录应为空"
        );

        drop(_lock);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 崩溃残留：回收目录条目在下一次删除入口清空（#465）；pack 缺失时也清，
    /// 但不碰用户自建的同名 `.txt`。
    #[test]
    fn delete_shaderpack_cleans_crash_leftovers() {
        let dir = temp_dir("shaderpack-trash");
        let trash = dir.join(SHADERPACK_TRASH_DIR);
        std::fs::create_dir_all(&trash).unwrap();
        std::fs::write(trash.join("1.pack"), b"zip").unwrap();
        std::fs::write(trash.join("1.txt"), b"sun=true").unwrap();

        // 上次崩溃已把 pack 移进回收目录：本次 pack 缺失，仍要清空回收目录。
        std::fs::write(dir.join("BSL.zip.txt"), b"sun=true").unwrap();
        delete_shaderpack_files(&dir, "BSL.zip").unwrap();
        assert_eq!(std::fs::read_dir(&trash).unwrap().count(), 0);
        assert!(
            dir.join("BSL.zip.txt").exists(),
            "pack 不存在时不删同名文本"
        );

        // pack 仍在：正常删除，同时清掉更早的残留。
        std::fs::write(trash.join("2.pack"), b"zip").unwrap();
        std::fs::write(dir.join("BSL.zip"), b"zip").unwrap();
        delete_shaderpack_files(&dir, "BSL.zip").unwrap();
        assert!(!dir.join("BSL.zip").exists());
        assert!(!dir.join("BSL.zip.txt").exists());
        assert_eq!(std::fs::read_dir(&trash).unwrap().count(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// pack 被占用时返回 409，且 `.txt` 保留（包还在，配置不能先丢）。
    ///
    /// 只在 Windows 上跑：用 `share_mode(0)` 独占打开 pack，`remove_file` 会拿到
    /// `ERROR_SHARING_VIOLATION`；Unix 上删的是目录项、不理会打开句柄。
    #[cfg(windows)]
    #[test]
    fn delete_shaderpack_reports_conflict_when_pack_locked() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = temp_dir("shaderpack-locked");
        let pack = dir.join("BSL.zip");
        let options = dir.join("BSL.zip.txt");
        std::fs::write(&pack, b"zip").unwrap();
        std::fs::write(&options, b"sun=true").unwrap();
        let _lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&pack)
            .unwrap();

        let err = delete_shaderpack_files(&dir, "BSL.zip").unwrap_err();
        assert_eq!(err.status, StatusCode::CONFLICT, "占用应返回 409");
        assert_eq!(err.code, "SHADERPACK_FILE_IN_USE");
        assert!(pack.exists(), "pack 删除失败后本体应仍在");
        assert!(options.exists(), "pack 删除失败时选项文件不应被删");

        drop(_lock);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 前端禁用约定是追加后缀（`foo.jar` → `foo.jar.disabled`），传入启用态名字也要能删到。
    #[test]
    fn delete_mod_file_finds_appended_disabled_suffix() {
        let dir = temp_dir("appended");
        let enabled = dir.join("foo.jar");
        let disabled = dir.join("foo.jar.disabled");
        std::fs::write(&disabled, b"jar").unwrap();

        delete_mod_file(&enabled).unwrap();
        assert!(!disabled.exists());
        assert!(!enabled.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 直接传入禁用态文件名时走「原路径」分支。
    #[test]
    fn delete_mod_file_removes_disabled_path_directly() {
        let dir = temp_dir("direct");
        let disabled = dir.join("foo.jar.disabled");
        std::fs::write(&disabled, b"jar").unwrap();

        delete_mod_file(&disabled).unwrap();
        assert!(!disabled.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 三个候选都不存在时必须报 NotFound（→ ApiError 映射为 404），不能静默成功。
    #[test]
    fn delete_mod_file_returns_not_found_when_absent() {
        let dir = temp_dir("absent");
        let missing = dir.join("nope.jar");

        let err = delete_mod_file(&missing).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 同名目录不是文件：必须跳过候选（`Ok(_) => {}` 分支）而不是去删它，
    /// 最终报 NotFound。这同时守护「用 metadata 替代 is_file()」的改动。
    #[test]
    fn delete_mod_file_skips_non_file_candidate() {
        let dir = temp_dir("dir-candidate");
        let as_dir = dir.join("foo.jar");
        std::fs::create_dir_all(&as_dir).unwrap();

        let err = delete_mod_file(&as_dir).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
        assert!(as_dir.is_dir(), "同名目录不应被删除");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 该错误会经 ApiError 进入 HTTP 响应体，因此不得回传解析后的文件系统路径。
    #[test]
    fn delete_mod_file_not_found_message_omits_path() {
        let dir = temp_dir("no-path-leak");
        let missing = dir.join("secret-dir").join("nope.jar");

        let err = delete_mod_file(&missing).unwrap_err();
        let msg = err.to_string();
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
        assert!(
            !msg.contains("secret-dir") && !msg.contains(&dir.display().to_string()),
            "错误消息不应包含文件系统路径，实际为: {msg}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 非 Windows 上不存在「共享冲突」语义：errno 32 在 Linux 是 EPIPE，
    /// 因此 is_file_in_use 必须恒为 false，避免把无关错误误报成「文件被占用」。
    #[cfg(not(windows))]
    #[test]
    fn is_file_in_use_is_always_false_off_windows() {
        let err = std::io::Error::from_raw_os_error(32);
        assert!(!is_file_in_use(&err));
    }

    /// 占用必须映射成 409 + MOD_FILE_IN_USE（而非 500 内部错误），
    /// 前端据此展示「文件正被占用」的可操作提示。
    ///
    /// 注意：Rust 的 `File::open` 默认带 `FILE_SHARE_DELETE`，删除会成功，
    /// 因此必须用 `share_mode(0)`（独占）才能复现 `ERROR_SHARING_VIOLATION`——
    /// 这也正是 Windows 下游戏/杀软持有 jar 时的真实情形。
    #[cfg(windows)]
    #[test]
    fn in_use_error_maps_to_conflict_with_stable_code() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = temp_dir("in-use");
        let jar = dir.join("locked.jar");
        std::fs::write(&jar, b"jar").unwrap();

        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&jar)
            .unwrap();

        let io_err = delete_mod_file(&jar).unwrap_err();
        assert!(
            is_file_in_use(&io_err),
            "共享冲突应被识别为占用，实际 kind={:?} raw={:?}",
            io_err.kind(),
            io_err.raw_os_error()
        );

        let api_err = map_delete_mod_error(io_err);
        assert_eq!(api_err.code, "MOD_FILE_IN_USE");
        assert_eq!(api_err.status, StatusCode::CONFLICT);
        // 系统原文（「另一个程序正在使用此文件」）保留在 detail，便于排查
        assert!(api_err.detail.is_some());

        drop(lock);
        // 释放后应能正常删除
        delete_mod_file(&jar).unwrap();
        assert!(!jar.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 关键回归守护：占用绝不能被当成 NotFound（否则前端显示「文件不存在」，
    /// 用户会以为已经删掉了，而文件其实还在）。
    #[cfg(windows)]
    #[test]
    fn in_use_is_not_reported_as_not_found() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = temp_dir("in-use-vs-404");
        let jar = dir.join("locked.jar");
        std::fs::write(&jar, b"jar").unwrap();
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&jar)
            .unwrap();

        let io_err = delete_mod_file(&jar).unwrap_err();
        assert_ne!(io_err.kind(), std::io::ErrorKind::NotFound);
        assert_eq!(map_delete_mod_error(io_err).status, StatusCode::CONFLICT);

        drop(lock);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dedup_mod_updates_keeps_first_per_file_and_prefers_non_empty_url() {
        let entry = |file_name: &str, source: &str, download_url: &str| ModUpdateEntryDto {
            file_name: file_name.to_string(),
            name: "Create".to_string(),
            current_version: "6.0.9".to_string(),
            latest_version: format!("{source}-6.0.10"),
            project_id: "1".to_string(),
            source: source.to_string(),
            download_url: download_url.to_string(),
            new_file_name: "create-6.0.10.jar".to_string(),
            icon_url: None,
        };

        let mut list = vec![
            entry(
                "create.jar",
                "modrinth",
                "https://cdn.modrinth.com/create.jar",
            ),
            entry(
                "create.jar",
                "curseforge",
                "https://edge.forgecdn.net/create.jar",
            ),
            entry("jei.jar", "modrinth", ""),
            entry("jei.jar", "curseforge", "https://edge.forgecdn.net/jei.jar"),
        ];
        dedup_mod_updates(&mut list);

        assert_eq!(list.len(), 2);
        assert_eq!(list[0].file_name, "create.jar");
        assert_eq!(list[0].source, "modrinth");
        assert_eq!(list[1].file_name, "jei.jar");
        assert_eq!(list[1].source, "curseforge");
    }

    /// 新名字必须落在 saves 目录下：分隔符 / `..` / 空串 → 400。
    #[test]
    fn copy_save_rejects_non_plain_new_name() {
        let dir = temp_dir("save-copy-bad-name");
        std::fs::create_dir_all(dir.join("World")).unwrap();

        for new_name in ["../evil", "a/b", "a\\b", "..", "", "C:evil", "a\0b"] {
            let err = copy_save_dir(
                crate::test_support::saves().as_ref(),
                &dir,
                "World",
                new_name,
            )
            .unwrap_err();
            assert_eq!(err.status, StatusCode::BAD_REQUEST, "name={new_name}");
            assert_eq!(err.code, "INVALID_FILE_NAME", "name={new_name}");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 目标存档已存在时必须 409 且原存档内容不被改写/合并。
    #[test]
    fn copy_save_reports_conflict_and_keeps_existing_save() {
        let dir = temp_dir("save-copy-exists");
        std::fs::create_dir_all(dir.join("World")).unwrap();
        std::fs::write(dir.join("World").join("level.dat"), b"src").unwrap();
        std::fs::create_dir_all(dir.join("World Copy")).unwrap();
        std::fs::write(dir.join("World Copy").join("level.dat"), b"keep").unwrap();

        let err = copy_save_dir(
            crate::test_support::saves().as_ref(),
            &dir,
            "World",
            "World Copy",
        )
        .unwrap_err();

        assert_eq!(err.status, StatusCode::CONFLICT);
        assert_eq!(err.code, "SAVE_ALREADY_EXISTS");
        assert_eq!(
            std::fs::read(dir.join("World Copy").join("level.dat")).unwrap(),
            b"keep"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_save_copies_save_to_new_name() {
        let dir = temp_dir("save-copy-ok");
        std::fs::create_dir_all(dir.join("World").join("region")).unwrap();
        std::fs::write(dir.join("World").join("level.dat"), b"level").unwrap();
        std::fs::write(dir.join("World").join("region").join("r.0.0.mca"), b"chunk").unwrap();

        copy_save_dir(
            crate::test_support::saves().as_ref(),
            &dir,
            "World",
            "World Copy",
        )
        .unwrap();

        assert_eq!(
            std::fs::read(dir.join("World Copy").join("level.dat")).unwrap(),
            b"level"
        );
        assert_eq!(
            std::fs::read(dir.join("World Copy").join("region").join("r.0.0.mca")).unwrap(),
            b"chunk"
        );
        assert!(
            std::fs::read(dir.join("World").join("level.dat")).is_ok(),
            "源存档应保留"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
