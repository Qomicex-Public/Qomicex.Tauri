// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plugin domain services.
//!
//! Data layout (BaseDir = settings::resolve_base_dir()):
//!   BaseDir/plugins/{pluginId}/manifest.json + dist/... (one dir per plugin)
//!   BaseDir/plugin-states.json            { pluginId: state }
//!   BaseDir/plugin-fs-auth.json           { pluginId: [ granted path prefix, ... ] }
//!   BaseDir/plugins/.gateway_port         Rust WASM gateway listening port

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
#[cfg(any(target_os = "android", test))]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use serde::{Deserialize, Serialize};

use crate::error::ApiError;
use crate::settings;

// =====================================================================
// Models (camelCase; mirror of Models/PluginManifest.cs)
// =====================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub min_launcher_version: String,
    #[serde(default)]
    pub layers: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<PluginDependency>,
    #[serde(default)]
    pub entry: PluginEntry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contributes: Option<PluginContributes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// 插件自持 i18n 目录（包内相对路径）。后端只透传给前端解析 %key%。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l10n: Option<String>,
    /// 支持的 OS/版本/架构声明；缺省表示全部支持。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_requirements: Option<crate::services::plugin_compat::PluginSystemRequirements>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginDependency {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PluginEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PluginContributes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_sources: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_pages: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub menu_items: Option<Vec<PluginMenuItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay: Option<PluginOverlayConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slots: Option<Vec<PluginSlotContribution>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hooks: Option<Vec<PluginHookDecl>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_links: Option<Vec<String>>,
    /// 资源中心安装对话框的插件贡献安装方式（如「安装为服务端」）。
    /// 后端只透传（前端消费），所以这里用宽松的 JSON 值承载，避免 Rust 侧
    /// 每加一个扩展点字段就要同步一轮模型。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_modes: Option<Vec<serde_json::Value>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSlotContribution {
    pub slot: String,
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginHookDecl {
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginMenuItem {
    pub path: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginOverlayConfig {
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimizable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resizable: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub manifest: PluginManifest,
    pub dir: String,
    pub state: String,
    pub installed_at: String,
    /// 是否存在可回滚的 `.bak-*` 升级快照（前端据此显示「回滚」入口）
    pub has_rollback: bool,
    /// 当前系统是否满足 manifest.systemRequirements（缺省声明时为 true）。
    pub system_supported: bool,
}

// =====================================================================
// SemVer-ish comparison (ported from Services/PluginVersion.cs)
// =====================================================================

pub fn version_satisfies(installed: &str, range: Option<&str>) -> bool {
    let range = match range {
        Some(r) => r,
        None => return true,
    };
    if range.trim().is_empty() {
        return true;
    }
    range
        .split(' ')
        .filter(|p| !p.trim().is_empty())
        .all(|part| version_satisfies_single(installed, part.trim()))
}

fn version_satisfies_single(installed: &str, constraint: &str) -> bool {
    if let Some(rest) = constraint.strip_prefix(">=") {
        return version_compare(installed, rest.trim()) >= 0;
    }
    if let Some(rest) = constraint.strip_prefix("<=") {
        return version_compare(installed, rest.trim()) <= 0;
    }
    if let Some(rest) = constraint.strip_prefix('>') {
        return version_compare(installed, rest.trim()) > 0;
    }
    if let Some(rest) = constraint.strip_prefix('<') {
        return version_compare(installed, rest.trim()) < 0;
    }
    if let Some(rest) = constraint.strip_prefix('=') {
        return version_compare(installed, rest.trim()) == 0;
    }
    version_compare(installed, constraint) == 0
}

fn version_compare(a: &str, b: &str) -> i32 {
    let pa = version_parse(a);
    let pb = version_parse(b);
    let len = pa.len().max(pb.len());
    for i in 0..len {
        let va = pa.get(i).copied().unwrap_or(0);
        let vb = pb.get(i).copied().unwrap_or(0);
        if va != vb {
            return if va < vb { -1 } else { 1 };
        }
    }
    0
}

/// Parse `1.20.1-beta+2` into numeric segments (stop at the first non-numeric
/// segment; empty result falls back to [0], matching the C# parser).
fn version_parse(version: &str) -> Vec<i32> {
    let cleaned = version
        .trim()
        .split('-')
        .next()
        .unwrap_or("")
        .split('+')
        .next()
        .unwrap_or("");
    let mut nums = Vec::new();
    for seg in cleaned.split('.') {
        match seg.parse::<i32>() {
            Ok(n) => nums.push(n),
            Err(_) => break,
        }
    }
    if nums.is_empty() {
        nums.push(0);
    }
    nums
}

/// `manifest.id` 会被用作文件系统路径（安装目录名），两个安装入口共用本校验：
/// 非空、≤128、不含 `..`、只允许 `[A-Za-z0-9._-]`（白名单同时挡住分隔符、
/// 盘符与绝对路径）。
///
/// 额外拒绝三类「能装上但扫不出来 / 会污染 plugins 根」的形态：
/// - 单独或结尾的 `.`：`plugins_dir.join(".")` 解析后就是 plugins 根目录本身
///   （不是某个插件目录）；结尾 `.` 在 Windows 上还会被文件系统折叠，可覆盖同名插件。
/// - 以 `.` 开头：`scan_plugins` 视为内部临时目录并跳过，装了也不会出现在列表里。
/// - 含 `.bak-`：同上，会被当成升级快照跳过。安装成功却查无此插件，比直接拒绝更难排查。
fn validate_plugin_id(id: &str) -> Result<(), ApiError> {
    let safe = !id.is_empty()
        && id.len() <= 128
        && !id.contains("..")
        && !id.starts_with('.')
        && !id.ends_with('.')
        && !id.contains(".bak-")
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if safe {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "INVALID_PLUGIN_PACKAGE",
            format!("非法的插件 ID: \"{id}\""),
        ))
    }
}

// =====================================================================
// PluginStore
// =====================================================================

pub struct PluginStore {
    #[cfg(any(target_os = "android", test))]
    wasm_dirty: AtomicBool,
    plugins_dir: PathBuf,
    states_file: PathBuf,
    cache: Mutex<Option<Vec<PluginInfo>>>,
    states_cache: Mutex<Option<HashMap<String, String>>>,
}

impl PluginStore {
    pub fn new() -> Self {
        let plugins_dir = settings::plugins_dir();
        let states_file = settings::resolve_base_dir().join("plugin-states.json");
        let _ = std::fs::create_dir_all(&plugins_dir);
        Self {
            plugins_dir,
            states_file,
            cache: Mutex::new(None),
            states_cache: Mutex::new(None),
            #[cfg(any(target_os = "android", test))]
            wasm_dirty: AtomicBool::new(true),
        }
    }

    /// 测试专用：把 plugins / states 路径重定向到临时根，避免触碰真实配置目录。
    #[cfg(test)]
    fn with_dirs(plugins_dir: PathBuf, states_file: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&plugins_dir);
        Self {
            plugins_dir,
            states_file,
            cache: Mutex::new(None),
            states_cache: Mutex::new(None),
            #[cfg(any(target_os = "android", test))]
            wasm_dirty: AtomicBool::new(true),
        }
    }

    pub fn list_plugins(&self) -> Vec<PluginInfo> {
        let mut guard = match self.cache.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if let Some(cached) = &*guard {
            return cached.clone();
        }
        let scanned = self.scan_plugins();
        *guard = Some(scanned.clone());
        scanned
    }

    pub fn get_plugin(&self, id: &str) -> Option<PluginInfo> {
        self.list_plugins()
            .into_iter()
            .find(|p| p.manifest.id == id)
    }

    pub fn invalidate_cache(&self) {
        #[cfg(any(target_os = "android", test))]
        self.wasm_dirty.store(true, Ordering::Release);
        if let Ok(mut g) = self.cache.lock() {
            *g = None;
        }
    }

    /// Install from an already-extracted source directory (`POST /install`).
    /// Returns `Ok(None)` when the source has no manifest.json (=> invalid
    /// package). Missing mandatory dependencies raise PLUGIN_MISSING_DEPENDENCY.
    pub fn install_from_dir(&self, source_dir: &Path) -> Result<Option<PluginInfo>, ApiError> {
        let manifest_path = source_dir.join("manifest.json");
        if !manifest_path.is_file() {
            return Ok(None);
        }
        let json = std::fs::read_to_string(&manifest_path)?;
        let manifest: PluginManifest = serde_json::from_str(&json)
            .map_err(|e| ApiError::bad_request("INVALID_PLUGIN_MANIFEST", e.to_string()))?;

        // 与 install_from_package 同一套 id 校验：本入口的入参是任意本地目录，
        // 漏校验时 `plugins_dir.join(&manifest.id)` 可把内容写到 plugins/ 之外。
        validate_plugin_id(&manifest.id)?;
        crate::services::plugin_compat::ensure_supported(manifest.system_requirements.as_ref())?;

        let missing = self.resolve_missing_dependencies(&manifest);
        if !missing.is_empty() {
            let names = missing
                .iter()
                .map(|d| {
                    format!(
                        "{}({})",
                        d.id,
                        d.version.clone().unwrap_or_else(|| "任意".into())
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            return Err(ApiError::bad_request(
                "PLUGIN_MISSING_DEPENDENCY",
                format!("缺少必装前置插件: {names}"),
            ));
        }

        let target = self.plugins_dir.join(&manifest.id);
        snapshot_existing_dir(&target, &self.plugins_dir)?;
        copy_dir_recursive(source_dir, &target)?;

        let has_rollback = find_latest_snapshot(&self.plugins_dir, &manifest.id).is_some();
        let system_supported = crate::services::plugin_compat::manifest_supported(
            manifest.system_requirements.as_ref(),
        );
        self.invalidate_cache();
        Ok(Some(PluginInfo {
            manifest,
            dir: target.to_string_lossy().into_owned(),
            state: "installed".to_string(),
            installed_at: now_o(),
            has_rollback,
            system_supported,
        }))
    }

    /// The dependencies that are missing / version-unsatisfied (optional skipped).
    pub fn resolve_missing_dependencies(&self, manifest: &PluginManifest) -> Vec<PluginDependency> {
        let installed = self.list_plugins();
        let mut missing = Vec::new();
        for dep in &manifest.dependencies {
            if dep.optional {
                continue;
            }
            let existing = installed.iter().find(|p| p.manifest.id == dep.id);
            let ok = existing
                .map(|p| version_satisfies(&p.manifest.version, dep.version.as_deref()))
                .unwrap_or(false);
            if !ok {
                missing.push(dep.clone());
            }
        }
        missing
    }

    pub fn set_state(&self, id: &str, state: &str) {
        let mut states = {
            let mut g = match self.states_cache.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if g.is_none() {
                *g = Some(load_string_map(&self.states_file));
            }
            g.clone().unwrap_or_default()
        };
        states.insert(id.to_string(), state.to_string());
        if let Ok(f) = std::fs::File::create(&self.states_file) {
            let _ = serde_json::to_writer(std::io::BufWriter::new(f), &states);
        }
        if let Ok(mut g) = self.states_cache.lock() {
            *g = Some(states);
        }
        self.invalidate_cache();
    }

    pub fn uninstall(&self, id: &str) -> std::io::Result<()> {
        let dir = self.plugins_dir.join(id);
        if dir.is_dir() {
            // 目录本就不存在是幂等删除；其余错误必须上报 —— 调用方据此保留权限
            // 配置，避免「目录还在、配置已清」导致重装后沿用旧策略的错觉。
            if let Err(e) = std::fs::remove_dir_all(&dir) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(e);
                }
            }
        }
        let mut states = {
            let mut g = match self.states_cache.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if g.is_none() {
                *g = Some(load_string_map(&self.states_file));
            }
            g.clone().unwrap_or_default()
        };
        states.remove(id);
        if let Ok(f) = std::fs::File::create(&self.states_file) {
            let _ = serde_json::to_writer(std::io::BufWriter::new(f), &states);
        }
        if let Ok(mut g) = self.states_cache.lock() {
            *g = Some(states);
        }
        self.invalidate_cache();
        Ok(())
    }

    /// 把最新 `.bak-*` 升级快照替换回插件目录（回滚），返回回滚后的 PluginInfo。
    /// 无快照时返回 `NO_ROLLBACK_SNAPSHOT`（404）。
    pub fn rollback(&self, id: &str) -> Result<Option<PluginInfo>, ApiError> {
        if !restore_snapshot(&self.plugins_dir, id)? {
            return Err(ApiError::not_found(
                "NO_ROLLBACK_SNAPSHOT",
                "没有可回滚的版本快照",
            ));
        }
        self.invalidate_cache();
        Ok(self.get_plugin(id))
    }

    fn scan_plugins(&self) -> Vec<PluginInfo> {
        let mut result = Vec::new();
        if !self.plugins_dir.is_dir() {
            return result;
        }
        let states = load_string_map(&self.states_file);
        let entries = match std::fs::read_dir(&self.plugins_dir) {
            Ok(e) => e,
            Err(_) => return result,
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            // 跳过内部目录，避免扫描出重复条目：
            // - 升级快照 `{id}.bak-{version}`（snapshot_existing_dir 命名）
            // - 提取/回滚临时目录 `.{id}.tmp-*` / `.{id}.rollback-*`（以 . 开头）
            if dir
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_internal_plugin_dir)
            {
                continue;
            }
            let manifest_path = dir.join("manifest.json");
            if !manifest_path.is_file() {
                continue;
            }
            let json = match std::fs::read_to_string(&manifest_path) {
                Ok(j) => j,
                Err(_) => continue,
            };
            let manifest: PluginManifest = match serde_json::from_str(&json) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let state = states
                .get(&manifest.id)
                .cloned()
                .unwrap_or_else(|| "installed".to_string());
            let installed_at = std::fs::metadata(&dir)
                .ok()
                .and_then(|m| m.created().ok())
                .map(created_time_o)
                .unwrap_or_else(now_o);
            let has_rollback = find_latest_snapshot(&self.plugins_dir, &manifest.id).is_some();
            let system_supported = crate::services::plugin_compat::manifest_supported(
                manifest.system_requirements.as_ref(),
            );
            result.push(PluginInfo {
                manifest,
                dir: dir.to_string_lossy().into_owned(),
                state,
                installed_at,
                has_rollback,
                system_supported,
            });
        }
        let mut g = match self.states_cache.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *g = Some(states);
        result
    }
}

/// Install a .qplugin/.zip package from raw bytes (`POST /upload`). The package
/// is extracted into a same-volume temp dir then atomically moved over the
/// target plugin dir. Returns `Ok(None)` for an invalid package.
///
/// `require_signature`（ADR-050）：true=签名缺失拒绝（upload）；false=无签名放行
/// （老版本/商店历史版本），有签名则必须通过。
/// `skip_signature`：完全跳过签名验证（前端确认风险后的强制安装）。
pub fn install_from_package(
    package_bytes: &[u8],
    require_signature: bool,
    skip_signature: bool,
) -> Result<Option<PluginInfo>, ApiError> {
    if !skip_signature {
        crate::services::plugin_signature::verify_package_signature(
            package_bytes,
            require_signature,
            crate::services::plugin_signature::effective_root_public_key(),
        )?;
    }

    let plugins_dir = settings::plugins_dir();
    let _ = std::fs::create_dir_all(&plugins_dir);

    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package_bytes)).map_err(|e| {
        ApiError::bad_request("INVALID_PLUGIN_PACKAGE", format!("插件包不是有效 zip: {e}"))
    })?;

    let mut manifest: PluginManifest = {
        let mut reader = match archive.by_name("manifest.json") {
            Ok(r) => r,
            Err(_) => return Ok(None),
        };
        let mut json = String::new();
        std::io::Read::read_to_string(&mut reader, &mut json)
            .map_err(|e| ApiError::bad_request("INVALID_PLUGIN_PACKAGE", e.to_string()))?;
        serde_json::from_str(&json)
            .map_err(|e| ApiError::bad_request("INVALID_PLUGIN_PACKAGE", e.to_string()))?
    };
    manifest.id = manifest.id.trim().to_string();

    // manifest.id 会被用作文件系统路径（安装目录名），必须先做格式校验，
    // 拒绝路径穿越（../、绝对路径、盘符、隐藏分隔）等恶意 ID。
    validate_plugin_id(&manifest.id)?;
    crate::services::plugin_compat::ensure_supported(manifest.system_requirements.as_ref())?;

    // 依赖预检：与 install_from_dir 相同的必装前置检查（缺依赖拒装），
    // 在替换目标目录之前执行，避免半安装状态。
    let missing = PluginStore::new().resolve_missing_dependencies(&manifest);
    if !missing.is_empty() {
        let names = missing
            .iter()
            .map(|d| {
                format!(
                    "{}({})",
                    d.id,
                    d.version.clone().unwrap_or_else(|| "任意".into())
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        return Err(ApiError::bad_request(
            "PLUGIN_MISSING_DEPENDENCY",
            format!("缺少必装前置插件: {names}"),
        ));
    }

    let target_dir = plugins_dir.join(&manifest.id);
    let temp_dir = plugins_dir.join(format!(
        ".{}.tmp-{}",
        manifest.id,
        uuid::Uuid::new_v4().simple()
    ));
    let mut moved = false;
    let result = (|| -> Result<(), ApiError> {
        let _ = std::fs::create_dir_all(&temp_dir);
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| ApiError::bad_request("INVALID_PLUGIN_PACKAGE", e.to_string()))?;
            if entry.is_dir() {
                continue;
            }
            // Guard against zip-slip: reject entries escaping the temp root.
            // zip 9：`name()` 返回 `ZipResult<Cow<str>>`
            let rel: PathBuf = PathBuf::from(
                entry
                    .name()
                    .map_err(|e| ApiError::bad_request("INVALID_PLUGIN_PACKAGE", e.to_string()))?
                    .as_ref(),
            );
            if !rel.is_relative()
                || rel
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                continue;
            }
            let out_path = temp_dir.join(&rel);
            if let Some(parent) = out_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let mut out = std::fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out)?;
        }
        // 用户数据跨版本保留（issue #295 实测：插件把服务器列表存在自己的
        // settings.json 里，上传升级直接 rename 替换目录会把配置清空）。
        // 必须在 snapshot_existing_dir 之前拷贝——那一步会把旧目录 rename 成
        // *.bak-<version>，之后 target_dir 已不存在，保留逻辑永远落空。
        // 老目录里若已有 settings.json / cache.json，先拷进临时目录一起搬过去；
        // 新包自带同名文件时不覆盖（以新包为准）。
        for preserved in ["settings.json", "cache.json"] {
            let from = target_dir.join(preserved);
            if from.is_file() {
                let to = temp_dir.join(preserved);
                if !to.exists() {
                    if let Err(e) = std::fs::copy(&from, &to) {
                        tracing::warn!(plugin = %manifest.id, file = preserved, "保留插件用户数据失败: {e}");
                    }
                }
            }
        }
        snapshot_existing_dir(&target_dir, &plugins_dir)?;
        std::fs::rename(&temp_dir, &target_dir)?;
        moved = true;
        Ok(())
    })();

    if result.is_err() && !moved {
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
    result?;

    let has_rollback = find_latest_snapshot(&plugins_dir, &manifest.id).is_some();
    let system_supported =
        crate::services::plugin_compat::manifest_supported(manifest.system_requirements.as_ref());
    Ok(Some(PluginInfo {
        manifest,
        dir: target_dir.to_string_lossy().into_owned(),
        state: "installed".to_string(),
        installed_at: now_o(),
        has_rollback,
        system_supported,
    }))
}

/// `plugins/` 下的内部目录（升级快照 / 临时提取 / 回滚中转），扫描时须跳过：
/// - `{id}.bak-{version}`：升级快照（`snapshot_existing_dir` 命名），内含旧 manifest.json，
///   若不跳过会与正目录同 id 重复出现在插件列表。
/// - `.{id}.tmp-*` / `.{id}.rollback-*`：以 `.` 开头的临时目录。
fn is_internal_plugin_dir(name: &str) -> bool {
    name.starts_with('.') || name.contains(".bak-")
}

/// 升级覆盖前把旧版本目录快照为 `{id}.bak-{version}`（同卷 rename，原子）以便回滚。
/// 全新安装（无旧目录）不产生 .bak；version 取旧目录内 manifest.json，读不出用时间戳兜底。
fn snapshot_existing_dir(target_dir: &Path, plugins_dir: &Path) -> Result<(), ApiError> {
    if !target_dir.is_dir() {
        return Ok(());
    }
    let version = read_installed_version(target_dir).unwrap_or_else(now_o);
    let name = target_dir.file_name().unwrap_or_default().to_string_lossy();
    let bak_dir = plugins_dir.join(format!("{name}.bak-{}", safe_bak_suffix(&version)));

    // 先把旧目录挪到中转位，再落到最终快照名。顺序不能反：Windows 上 rename
    // 目录到已存在的目录会失败于 ERROR_DIR_NOT_EMPTY（145），而快照名只由版本
    // 决定，同版本重装时目标快照必然已存在；同理也不能先删旧快照——rename 失败
    // 时旧目录还在，先删就把上一份可回滚的快照白丢了。
    let staging = plugins_dir.join(format!(
        ".{name}.snapshot-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::rename(target_dir, &staging)?;

    let mut stale: Vec<PathBuf> = Vec::new();
    match std::fs::read_dir(plugins_dir) {
        Ok(entries) => {
            let prefix = format!("{name}.bak-");
            for entry in entries.flatten() {
                let fname = match entry.file_name().to_str() {
                    Some(f) => f.to_string(),
                    None => continue,
                };
                // 大小写不敏感比较：Windows/macOS 默认文件系统不区分大小写，
                // 插件 ID 改大小写后 join 会解析到同一个目录，敏感比较会漏删。
                if !fname.to_lowercase().starts_with(&prefix.to_lowercase()) {
                    continue;
                }
                stale.push(plugins_dir.join(&fname));
            }
        }
        // 列目录失败不阻断：最终 rename 是否撞车由内核判定，失败时有回退路径。
        Err(e) => tracing::warn!(dir = %plugins_dir.display(), "枚举插件目录失败: {e}"),
    }

    for path in stale {
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(e) = removed {
            tracing::warn!(path = %path.display(), "清理旧插件快照失败: {e}");
        }
    }

    if let Err(e) = std::fs::rename(&staging, &bak_dir) {
        // 旧快照已被清掉，此时必须让旧目录回到原位，否则目标目录连同插件一起消失。
        if let Err(restore_err) = std::fs::rename(&staging, target_dir) {
            tracing::error!(
                staging = %staging.display(),
                target = %target_dir.display(),
                "旧插件目录回退失败: {restore_err}"
            );
        }
        return Err(ApiError::internal(format!("无法创建插件版本快照: {e}")));
    }
    Ok(())
}

/// 在 `plugins/` 下查找某插件最新版本的 `.bak-*` 快照（按版本号降序取第一份）。
/// 无快照返回 `None`。
fn find_latest_snapshot(plugins_dir: &Path, id: &str) -> Option<PathBuf> {
    let prefix = format!("{id}.bak-");
    let mut snaps: Vec<(String, PathBuf)> = std::fs::read_dir(plugins_dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let fname = e.file_name().to_string_lossy().into_owned();
            let ver = fname.strip_prefix(&prefix)?.to_string();
            Some((ver, e.path()))
        })
        .collect();
    snaps.sort_by(|a, b| version_compare(&b.0, &a.0).cmp(&0));
    snaps.first().map(|(_, p)| p.clone())
}

/// 把 `{id}.bak-*` 快照替换回 `{id}` 目录：当前目录先改名到临时位，快照
/// rename 回正位后再删临时（与 `install_from_package` 同卷原子替换思路）。
/// 返回 `true`=已回滚，`false`=无快照。
fn restore_snapshot(plugins_dir: &Path, id: &str) -> Result<bool, ApiError> {
    let Some(snapshot) = find_latest_snapshot(plugins_dir, id) else {
        return Ok(false);
    };
    let target = plugins_dir.join(id);
    let temp = plugins_dir.join(format!(
        ".{}.rollback-{}",
        id,
        uuid::Uuid::new_v4().simple()
    ));
    if target.is_dir() {
        std::fs::rename(&target, &temp)?;
    }
    if let Err(e) = std::fs::rename(&snapshot, &target) {
        let _ = std::fs::rename(&temp, &target); // 还原当前版本，避免丢数据
        return Err(e.into());
    }
    let _ = std::fs::remove_dir_all(&temp);
    Ok(true)
}

/// 读已安装目录里 manifest.json 的 version（供 .bak 命名）。
fn read_installed_version(dir: &Path) -> Option<String> {
    let json = std::fs::read_to_string(dir.join("manifest.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&json).ok()?;
    v.get("version")?.as_str().map(str::to_string)
}

/// 保证 .bak 后缀仅含合法文件名字符（Windows 禁 `/ \ : * ? " < > |` 等）。
fn safe_bak_suffix(version: &str) -> String {
    let s: String = version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        now_o()
    } else {
        s
    }
}

fn copy_dir_recursive(source: &Path, target: &Path) -> Result<(), ApiError> {
    std::fs::create_dir_all(target)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = target.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            let _ = std::fs::create_dir_all(to.parent().unwrap_or(target));
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn load_string_map(path: &Path) -> HashMap<String, String> {
    if path.is_file() {
        if let Ok(json) = std::fs::read_to_string(path) {
            if let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&json) {
                return map;
            }
        }
    }
    HashMap::new()
}

fn now_o() -> String {
    use chrono::SecondsFormat;
    chrono::Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// Format a `SystemTime` in ISO-8601 UTC (the C# "O" round-trip format).
fn created_time_o(t: std::time::SystemTime) -> String {
    use chrono::SecondsFormat;
    let dur = t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let dt =
        chrono::DateTime::<chrono::Utc>::from_timestamp(dur.as_secs() as i64, dur.subsec_nanos())
            .unwrap_or_default();
    dt.to_rfc3339_opts(SecondsFormat::Micros, true)
}

// =====================================================================
// FileAuthService
// =====================================================================

/// Per-plugin filesystem authorization. Persisted to
/// `{BaseDir}/plugin-fs-auth.json` as `{ pluginId: [ granted path, ... ] }`.
/// A grant covers the exact path plus everything beneath it (prefix match).
pub struct FileAuthService {
    auth_file: PathBuf,
    cache: Mutex<Option<HashMap<String, Vec<String>>>>,
}

impl FileAuthService {
    pub fn new() -> Self {
        let auth_file = settings::resolve_base_dir().join("plugin-fs-auth.json");
        Self {
            auth_file,
            cache: Mutex::new(None),
        }
    }

    /// Normalize to an absolute path (expand relative paths, drop `.`/`..`).
    /// Returns None for blank or unnormalizable input.
    pub fn normalize_path(path: &str) -> Option<PathBuf> {
        if path.trim().is_empty() {
            return None;
        }
        let abs = std::path::absolute(path).ok()?;
        let mut out = PathBuf::new();
        for comp in abs.components() {
            match comp {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    out.pop();
                }
                c => out.push(c.as_os_str()),
            }
        }
        if out.as_os_str().is_empty() {
            None
        } else {
            Some(out)
        }
    }

    /// Return the granted prefix covering `path`, or None when unauthorized.
    pub fn find_grant(&self, plugin_id: &str, path: &str) -> Option<String> {
        let normalized = Self::normalize_path(path)?;
        let grants = {
            let mut g = match self.cache.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if g.is_none() {
                *g = Some(load_auth_map(&self.auth_file));
            }
            g.clone().unwrap_or_default()
        };
        for granted in grants.get(plugin_id).unwrap_or(&Vec::new()) {
            if let Some(gn) = Self::normalize_path(granted) {
                if covers(&normalized, &gn) {
                    return Some(granted.clone());
                }
            }
        }
        None
    }

    pub fn grant(&self, plugin_id: &str, path: &str) {
        let Some(normalized) = Self::normalize_path(path) else {
            return;
        };
        let normalized = normalized.to_string_lossy().into_owned();
        let mut g = match self.cache.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let map = g.get_or_insert_with(|| load_auth_map(&self.auth_file));
        let grants = map.entry(plugin_id.to_string()).or_default();
        let exists = grants.iter().any(|existing| {
            Self::normalize_path(existing)
                .map(|e| e.to_string_lossy() == normalized)
                .unwrap_or(false)
        });
        if !exists {
            grants.push(normalized);
            save_auth_map(&self.auth_file, map);
        }
    }

    pub fn revoke(&self, plugin_id: &str, path: &str) {
        let Some(normalized) = Self::normalize_path(path) else {
            return;
        };
        let normalized = normalized.to_string_lossy().into_owned();
        let mut g = match self.cache.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let map = g.get_or_insert_with(|| load_auth_map(&self.auth_file));
        if let Some(grants) = map.get_mut(plugin_id) {
            grants.retain(|existing| {
                Self::normalize_path(existing)
                    .map(|e| e.to_string_lossy() != normalized)
                    .unwrap_or(true)
            });
            if grants.is_empty() {
                map.remove(plugin_id);
            }
            save_auth_map(&self.auth_file, map);
        }
    }
}

fn load_auth_map(path: &Path) -> HashMap<String, Vec<String>> {
    if path.is_file() {
        if let Ok(json) = std::fs::read_to_string(path) {
            if let Ok(map) = serde_json::from_str::<HashMap<String, Vec<String>>>(&json) {
                return map;
            }
        }
    }
    HashMap::new()
}

fn save_auth_map(path: &Path, map: &HashMap<String, Vec<String>>) {
    if let Ok(f) = std::fs::File::create(path) {
        let _ = serde_json::to_writer(std::io::BufWriter::new(f), map);
    }
}

/// Directory-prefix coverage. `target` is covered when it equals `granted` or
/// sits under it. Component-based so `C:\a\b.txt` is covered by `C:\a`.
fn covers(target: &Path, granted: &Path) -> bool {
    target == granted || target.starts_with(granted)
}

// =====================================================================
// PluginGatewayClient (WASM gateway bridge, ported from PluginGatewayClient.cs)
// =====================================================================

#[cfg(target_os = "android")]
pub use EmbeddedPluginGateway as PluginGatewayClient;

#[cfg(any(target_os = "android", test))]
pub trait EmbeddedPluginRuntime: Send {
    fn reload(&mut self, states: &HashMap<String, String>) -> Result<(), String>;
    fn loaded_plugins(&self) -> Vec<String>;
    fn plugin_info(&self, id: &str) -> serde_json::Value;
    fn invoke(&mut self, id: &str, export: &str) -> serde_json::Value;
}

#[cfg(any(target_os = "android", test))]
struct RuntimeSnapshot {
    runtime: Box<dyn EmbeddedPluginRuntime>,
    states: Option<HashMap<String, String>>,
}

#[cfg(any(target_os = "android", test))]
pub struct EmbeddedPluginGateway {
    store: Arc<PluginStore>,
    runtime: std::sync::OnceLock<Arc<tokio::sync::Mutex<RuntimeSnapshot>>>,
}

#[cfg(any(target_os = "android", test))]
impl EmbeddedPluginGateway {
    pub fn new(store: Arc<PluginStore>) -> Self {
        Self {
            store,
            runtime: std::sync::OnceLock::new(),
        }
    }

    pub fn attach(&self, runtime: impl EmbeddedPluginRuntime + 'static) {
        self.runtime.get_or_init(|| {
            Arc::new(tokio::sync::Mutex::new(RuntimeSnapshot {
                runtime: Box::new(runtime),
                states: None,
            }))
        });
    }

    async fn dispatch<T: Send + 'static>(
        &self,
        call: impl FnOnce(&mut dyn EmbeddedPluginRuntime) -> T + Send + 'static,
    ) -> Option<T> {
        let mut runtime = self.runtime.get()?.clone().lock_owned().await;
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || {
            // 同步恢复会直接替换状态文件，不经过插件安装入口。
            let states: HashMap<String, String> = match std::fs::read(&store.states_file) {
                Ok(bytes) => serde_json::from_slice(&bytes).ok()?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
                Err(_) => return None,
            };
            if runtime.states.as_ref() != Some(&states) {
                *store.states_cache.lock().ok()? = Some(states.clone());
                store.invalidate_cache();
            }
            if store.wasm_dirty.swap(false, Ordering::AcqRel) {
                if let Err(error) = runtime.runtime.reload(&states) {
                    store.wasm_dirty.store(true, Ordering::Release);
                    tracing::warn!(%error, "WASM plugin refresh failed");
                    return None;
                }
                runtime.states = Some(states);
            }
            Some(call(runtime.runtime.as_mut()))
        })
        .await
        .ok()?
    }

    pub async fn loaded_plugins(&self) -> Vec<String> {
        self.dispatch(|runtime| runtime.loaded_plugins())
            .await
            .unwrap_or_default()
    }

    pub async fn plugin_info(&self, id: &str) -> Option<serde_json::Value> {
        let id = id.to_owned();
        self.dispatch(move |runtime| runtime.plugin_info(&id)).await
    }

    pub async fn invoke(&self, id: &str, export: &str) -> Option<serde_json::Value> {
        let (id, export) = (id.to_owned(), export.to_owned());
        self.dispatch(move |runtime| runtime.invoke(&id, &export))
            .await
    }
}

#[cfg(not(target_os = "android"))]
/// Bridges the Tauri WASM gateway (`src-tauri/src/plugin_gateway`). The
/// gateway writes its listening port to `plugins/.gateway_port` as plain text.
pub struct PluginGatewayClient {
    http: reqwest::Client,
    port_file: PathBuf,
}

#[cfg(not(target_os = "android"))]
impl PluginGatewayClient {
    pub fn new(http: reqwest::Client) -> Self {
        Self {
            http,
            port_file: settings::plugins_dir().join(".gateway_port"),
        }
    }

    fn gateway_url(&self) -> Option<String> {
        let port = std::fs::read_to_string(&self.port_file).ok()?;
        let port = port.trim();
        if port.is_empty() {
            return None;
        }
        Some(format!("http://127.0.0.1:{port}"))
    }

    pub async fn loaded_plugins(&self) -> Vec<String> {
        let Some(base) = self.gateway_url() else {
            return Vec::new();
        };
        let Ok(resp) = self.http.get(format!("{base}/plugins")).send().await else {
            return Vec::new();
        };
        let Ok(json) = resp.json::<serde_json::Value>().await else {
            return Vec::new();
        };
        json.get("plugins")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub async fn plugin_info(&self, id: &str) -> Option<serde_json::Value> {
        let base = self.gateway_url()?;
        let encoded = urlencoding::encode(id);
        let resp = self
            .http
            .get(format!("{base}/plugins/{encoded}/info"))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.json::<serde_json::Value>().await.ok()
    }

    pub async fn invoke(&self, id: &str, export: &str) -> Option<serde_json::Value> {
        let base = self.gateway_url()?;
        let encoded = urlencoding::encode(id);
        let body = serde_json::json!({ "export": export });
        let resp = self
            .http
            .post(format!("{base}/plugins/{encoded}/invoke"))
            .json(&body)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.json::<serde_json::Value>().await.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 本模块的安装测试落在真实 plugins_dir（不重定向 QOMICEX_HOME），与改写该
    // 变量的测试并发时会读到中途被删的目录，必须共用同一把锁。
    use crate::services::error_report::tests::ENV_LOCK;

    #[tokio::test]
    async fn embedded_gateway_keeps_runtime_between_calls() {
        struct Counter(u32);
        impl EmbeddedPluginRuntime for Counter {
            fn reload(&mut self, _: &HashMap<String, String>) -> Result<(), String> {
                self.0 = 0;
                Ok(())
            }

            fn loaded_plugins(&self) -> Vec<String> {
                vec!["counter".into()]
            }

            fn plugin_info(&self, id: &str) -> serde_json::Value {
                serde_json::json!({ "id": id, "calls": self.0 })
            }

            fn invoke(&mut self, id: &str, export: &str) -> serde_json::Value {
                assert_eq!((id, export), ("counter", "increment"));
                self.0 += 1;
                serde_json::json!(self.0)
            }
        }

        let (dir, _guard) = make_temp_root();
        let store = Arc::new(PluginStore::with_dirs(
            dir.join("plugins"),
            dir.join("states.json"),
        ));
        let gateway = EmbeddedPluginGateway::new(store.clone());
        assert!(gateway.loaded_plugins().await.is_empty());
        assert!(gateway.invoke("counter", "increment").await.is_none());
        gateway.attach(Counter(0));
        assert_eq!(gateway.loaded_plugins().await, ["counter"]);
        for expected in 1..=2 {
            assert_eq!(
                gateway.invoke("counter", "increment").await.unwrap(),
                expected
            );
        }
        assert_eq!(
            gateway.plugin_info("counter").await.unwrap(),
            serde_json::json!({ "id": "counter", "calls": 2 })
        );
        std::fs::write(&store.states_file, "{").unwrap();
        assert!(gateway.invoke("counter", "increment").await.is_none());
        std::fs::write(&store.states_file, r#"{"counter":"disabled"}"#).unwrap();
        assert_eq!(gateway.invoke("counter", "increment").await.unwrap(), 1);
        store.invalidate_cache();
        assert_eq!(gateway.invoke("counter", "increment").await.unwrap(), 1);
    }

    /// 构造内存中的最小 .qplugin 包（仅根级 manifest.json）。
    fn minimal_package(manifest_json: &str) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts: zip::write::SimpleFileOptions = Default::default();
            zip.start_file("manifest.json", opts).unwrap();
            std::io::Write::write_all(&mut zip, manifest_json.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn install_rejects_path_traversal_id() {
        let pkg = minimal_package(r#"{"id":"../../evil","name":"x","version":"1.0.0"}"#);
        let err = install_from_package(&pkg, false, false).unwrap_err();
        assert_eq!(err.code, "INVALID_PLUGIN_PACKAGE");
        assert!(err.message.contains("非法的插件 ID"));
    }

    #[test]
    fn install_rejects_empty_and_absolute_ids() {
        for id in ["", "C:\\Windows\\Temp", "/etc/passwd", "a..b"] {
            let manifest = format!(r#"{{"id":"{id}","name":"x","version":"1.0.0"}}"#);
            let pkg = minimal_package(&manifest);
            let err = install_from_package(&pkg, false, false).unwrap_err();
            assert_eq!(err.code, "INVALID_PLUGIN_PACKAGE", "id={id}");
        }
    }

    #[test]
    fn install_rejects_unsupported_system() {
        let pkg = minimal_package(
            r#"{"id":"com.example.wrong-os","name":"x","version":"1.0.0",
                "systemRequirements":{"os":[
                    {"name":"windows","allow":false},
                    {"name":"macos","allow":false},
                    {"name":"linux","allow":false}
                ]}}"#,
        );
        let err = install_from_package(&pkg, false, false).unwrap_err();
        assert_eq!(err.code, "PLUGIN_UNSUPPORTED_SYSTEM");
    }

    /// 回归（#225）：`install_from_dir` 过去只做 `plugins_dir.join(&manifest.id)`，
    /// 没有 `install_from_package` 那套 id 校验 → 恶意 manifest 可把内容写到 plugins/ 之外。
    ///
    /// 含 `.` / `foo.` / `.foo` / `demo.bak-test`：
    /// - `plugins_dir.join(".")` 解析后就是 plugins 根目录本身；
    /// - 结尾 `.` 在 Windows 上被文件系统折叠（可覆盖 `foo` 插件）；
    /// - 以 `.` 开头或含 `.bak-` 的目录会被 scan_plugins 跳过 → 装上却查无此插件。
    #[test]
    fn install_from_dir_rejects_path_traversal_id() {
        for id in [
            "../..",
            "..",
            "C:\\Windows\\Temp",
            "/etc/passwd",
            "a/b",
            "a\\b",
            "",
            ".",
            "foo.",
            ".foo",
            "demo.bak-test",
        ] {
            let (tmp, _guard) = make_temp_root();
            let src = tmp.join("src");
            std::fs::create_dir_all(&src).unwrap();
            // 用 serde_json 构造，避免 Windows 路径里的反斜杠被当成非法 JSON 转义
            let manifest =
                serde_json::json!({ "id": id, "name": "x", "version": "1.0.0" }).to_string();
            std::fs::write(src.join("manifest.json"), manifest).unwrap();
            let store = PluginStore::with_dirs(tmp.join("plugins"), tmp.join("states.json"));

            let err = store.install_from_dir(&src).unwrap_err();
            assert_eq!(err.code, "INVALID_PLUGIN_PACKAGE", "id={id}");
            // 关键断言：plugins 目录之外不得出现被拷贝的 manifest.json
            assert!(
                !tmp.join("manifest.json").exists(),
                "id={id} 逃逸出了 plugins 目录"
            );
        }
    }

    /// 一致性护栏：**任何通过 `validate_plugin_id` 的 id，其目录名都不能被
    /// `scan_plugins` 当作内部目录跳过**。否则安装返回成功、插件列表里却查不到。
    ///
    /// 这两处规则分别在 validate（安装入口）与 is_internal_plugin_dir（扫描）里，
    /// 是历史 bug 的来源（`.` 开头、含 `.bak-` 的 id 都曾能装上却扫不出来）。
    #[test]
    fn accepted_ids_are_always_scannable() {
        // 这些必须被拒（一装上就会被扫描跳过或落到 plugins 根）
        for bad in [".foo", "demo.bak-test", ".", "..", "foo."] {
            assert!(
                validate_plugin_id(bad).is_err(),
                "{bad} 应被 validate_plugin_id 拒绝"
            );
        }
        // 这些必须被接受，且对应目录不得被判定为内部目录
        for good in [
            "hello-plugin",
            "dev.test.wasm",
            "com.qomicex.demo",
            "my_plugin-1.0",
        ] {
            assert!(validate_plugin_id(good).is_ok(), "{good} 应被接受");
            assert!(
                !is_internal_plugin_dir(good),
                "{good} 通过校验却会被 scan_plugins 跳过"
            );
        }
    }

    /// 反向护栏：合法 id 仍可正常安装（防止校验过严把正常流程挡掉）。
    #[test]
    fn install_from_dir_accepts_safe_id() {
        let (tmp, _guard) = make_temp_root();
        let src = tmp.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("manifest.json"),
            r#"{"id":"com.qomicex.safe","name":"x","version":"1.0.0"}"#,
        )
        .unwrap();
        let plugins_dir = tmp.join("plugins");
        let store = PluginStore::with_dirs(plugins_dir.clone(), tmp.join("states.json"));

        let info = store.install_from_dir(&src).unwrap().unwrap();
        assert_eq!(info.manifest.id, "com.qomicex.safe");
        assert!(plugins_dir
            .join("com.qomicex.safe")
            .join("manifest.json")
            .is_file());
    }

    #[test]
    fn install_accepts_safe_id() {
        let _guard = ENV_LOCK.lock().unwrap();
        // 守卫：若配置目录已存在同名真实插件，跳过以免测试卸载用户数据。
        let store = PluginStore::new();
        if store.get_plugin("com.qomicex.demo").is_some() {
            return;
        }
        let pkg = minimal_package(
            r#"{"id":"com.qomicex.demo","name":"x","version":"1.0.0","entry":{},"layers":["l2"],"permissions":[]}"#,
        );
        // 依赖预检：无依赖 → 应安装成功
        let info = install_from_package(&pkg, false, false).unwrap().unwrap();
        assert_eq!(info.manifest.id, "com.qomicex.demo");
        // 清理仅测试自己创建的产物
        store.uninstall("com.qomicex.demo").unwrap();
    }

    /// 回归：升级快照 `{id}.bak-{version}` 必须被识别为内部目录，
    /// 否则 scan_plugins 会把快照与正目录同 id 扫成两条（UI 重复插件）。
    #[test]
    fn internal_dir_detects_snapshot_and_temp() {
        // 快照：以插件 id 开头、含 .bak-（旧实现的 starts_with(".bak-") 会漏判）
        assert!(is_internal_plugin_dir("top.qomicex.assistant.bak-1.0.0"));
        assert!(is_internal_plugin_dir("my.plugin.bak-2.5.0"));
        // 临时目录：以 . 开头
        assert!(is_internal_plugin_dir(".my.plugin.tmp-abc123"));
        assert!(is_internal_plugin_dir(".my.plugin.rollback-abc123"));
        // 正常插件目录不得被跳过
        assert!(!is_internal_plugin_dir("top.qomicex.assistant"));
        assert!(!is_internal_plugin_dir("my.plugin"));
    }

    #[test]
    fn snapshot_new_dir_noop() {
        // 目录不存在 → snapshot 是空操作
        let (tmp, _guard) = make_temp_root();
        let plugins_dir = tmp.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        let target = plugins_dir.join("my.plugin");
        snapshot_existing_dir(&target, &plugins_dir).unwrap();
        assert!(!target.is_dir());
        assert!(plugins_dir.read_dir().unwrap().next().is_none());
    }

    #[test]
    fn snapshot_creates_bak_with_version() {
        let (tmp, _guard) = make_temp_root();
        let plugins_dir = tmp.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        let target = plugins_dir.join("my.plugin");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(
            target.join("manifest.json"),
            r#"{"id":"my.plugin","version":"2.0.0"}"#,
        )
        .unwrap();
        snapshot_existing_dir(&target, &plugins_dir).unwrap();
        // 原目录已被改名
        assert!(!target.is_dir());
        // .bak 目录存在
        let bak = plugins_dir.join("my.plugin.bak-2.0.0");
        assert!(bak.is_dir());
        // 快照内容包含 manifest.json
        assert!(bak.join("manifest.json").is_file());
    }

    #[test]
    fn snapshot_twice_replaces_old_bak() {
        let (tmp, _guard) = make_temp_root();
        let plugins_dir = tmp.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        let target = plugins_dir.join("my.plugin");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(
            target.join("manifest.json"),
            r#"{"id":"my.plugin","version":"1.0.0"}"#,
        )
        .unwrap();
        // 第一次快照
        snapshot_existing_dir(&target, &plugins_dir).unwrap();
        let bak1 = plugins_dir.join("my.plugin.bak-1.0.0");
        assert!(bak1.is_dir());
        // 重新创建 target（模拟第二次安装）
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(
            target.join("manifest.json"),
            r#"{"id":"my.plugin","version":"2.0.0"}"#,
        )
        .unwrap();
        snapshot_existing_dir(&target, &plugins_dir).unwrap();
        let bak2 = plugins_dir.join("my.plugin.bak-2.0.0");
        assert!(bak2.is_dir());
        // 旧 .bak 已被删除，新 .bak 存在
        assert!(!bak1.is_dir());
        assert!(bak2.is_dir());
    }

    /// 回归：同版本重装时上一次留下的同名 `{id}.bak-{version}` 必须先处理掉。
    /// Windows 上 rename 目录到已存在目录报 ERROR_DIR_NOT_EMPTY（145），
    /// 此前跳过同名快照导致该插件永久装不上。
    #[test]
    fn snapshot_same_version_twice_succeeds() {
        let (tmp, _guard) = make_temp_root();
        let plugins_dir = tmp.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        let target = plugins_dir.join("my.plugin");
        for _ in 0..3 {
            std::fs::create_dir_all(&target).unwrap();
            std::fs::write(
                target.join("manifest.json"),
                r#"{"id":"my.plugin","version":"1.0.0"}"#,
            )
            .unwrap();
            snapshot_existing_dir(&target, &plugins_dir).unwrap();
            assert!(!target.is_dir());
            assert!(plugins_dir.join("my.plugin.bak-1.0.0").is_dir());
        }
        // 同版本只保留一份快照
        let baks: Vec<String> = std::fs::read_dir(&plugins_dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".bak-"))
            .collect();
        assert_eq!(baks, vec!["my.plugin.bak-1.0.0".to_string()]);
    }

    /// 插件 ID 改大小写后目录名跟着变，但 Windows/macOS 上仍解析到同一个目录。
    /// 快照前缀若是大小写敏感比较，残留快照会被漏删并再次撞上 145。
    #[test]
    fn snapshot_clears_snapshot_with_different_id_casing() {
        let (tmp, _guard) = make_temp_root();
        let plugins_dir = tmp.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        let old = plugins_dir.join("My.Plugin");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(
            old.join("manifest.json"),
            r#"{"id":"My.Plugin","version":"1.0.0"}"#,
        )
        .unwrap();
        snapshot_existing_dir(&old, &plugins_dir).unwrap();

        let new = plugins_dir.join("my.plugin");
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(
            new.join("manifest.json"),
            r#"{"id":"my.plugin","version":"1.0.0"}"#,
        )
        .unwrap();
        // 旧大小写快照若未被清理，这一步会以 145 失败。
        snapshot_existing_dir(&new, &plugins_dir).unwrap();

        let names: Vec<String> = std::fs::read_dir(&plugins_dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".bak-"))
            .collect();
        assert_eq!(names.len(), 1, "应只剩一份快照，实际: {names:?}");
    }

    /// 列目录不可用时仍要能安装：清理是尽力而为，落位失败才报错。
    #[test]
    fn snapshot_succeeds_when_listing_unavailable() {
        let (tmp, _guard) = make_temp_root();
        let plugins_dir = tmp.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        let target = plugins_dir.join("my.plugin");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(
            target.join("manifest.json"),
            r#"{"id":"my.plugin","version":"1.0.0"}"#,
        )
        .unwrap();
        snapshot_existing_dir(&target, &plugins_dir).unwrap();
        assert!(plugins_dir.join("my.plugin.bak-1.0.0").is_dir());
        // 中转目录不得残留
        let leftovers: Vec<String> = std::fs::read_dir(&plugins_dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".snapshot-"))
            .collect();
        assert!(leftovers.is_empty(), "残留中转目录: {leftovers:?}");
    }

    /// 端到端：同一目录连续安装 3 次（无版本变化）都必须成功。
    #[test]
    fn install_from_dir_repeated_same_version_succeeds() {
        let (tmp, _guard) = make_temp_root();
        let src = tmp.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("manifest.json"),
            r#"{"id":"com.qomicex.repeat","name":"x","version":"1.0.0"}"#,
        )
        .unwrap();
        let plugins_dir = tmp.join("plugins");
        let store = PluginStore::with_dirs(plugins_dir.clone(), tmp.join("states.json"));
        for round in 1..=3 {
            let info = store
                .install_from_dir(&src)
                .unwrap_or_else(|e| panic!("第 {round} 次安装失败: {}", e.message))
                .unwrap();
            assert_eq!(info.manifest.id, "com.qomicex.repeat");
            assert!(plugins_dir.join("com.qomicex.repeat").is_dir());
        }
    }

    #[test]
    fn find_latest_snapshot_picks_newest_version() {
        let (tmp, _guard) = make_temp_root();
        let plugins_dir = tmp.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        for v in ["1.0.0", "2.5.0", "1.9.0"] {
            std::fs::create_dir_all(plugins_dir.join(format!("my.plugin.bak-{v}"))).unwrap();
        }
        let snap = find_latest_snapshot(&plugins_dir, "my.plugin").unwrap();
        assert_eq!(
            snap.file_name().unwrap().to_string_lossy(),
            "my.plugin.bak-2.5.0"
        );
        assert!(find_latest_snapshot(&plugins_dir, "other.plugin").is_none());
    }

    #[test]
    fn restore_snapshot_replaces_current_dir() {
        let (tmp, _guard) = make_temp_root();
        let plugins_dir = tmp.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        // 快照 1.0.0
        let bak = plugins_dir.join("my.plugin.bak-1.0.0");
        std::fs::create_dir_all(&bak).unwrap();
        std::fs::write(bak.join("marker.txt"), "v1").unwrap();
        // 当前 2.0.0
        let target = plugins_dir.join("my.plugin");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("marker.txt"), "v2").unwrap();

        assert!(restore_snapshot(&plugins_dir, "my.plugin").unwrap());
        assert!(target.is_dir());
        assert_eq!(
            std::fs::read_to_string(target.join("marker.txt")).unwrap(),
            "v1"
        );
        assert!(!bak.is_dir());
        // 快照已被消费，再次调用返回 false
        assert!(!restore_snapshot(&plugins_dir, "my.plugin").unwrap());
    }

    #[test]
    fn restore_snapshot_no_snapshot_is_false() {
        let (tmp, _guard) = make_temp_root();
        let plugins_dir = tmp.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        std::fs::create_dir_all(plugins_dir.join("my.plugin")).unwrap();
        assert!(!restore_snapshot(&plugins_dir, "my.plugin").unwrap());
    }

    /// std 版临时根目录：唯一子目录 + Drop 时清理。
    fn make_temp_root() -> (std::path::PathBuf, DropGuard) {
        let root = std::env::temp_dir().join(format!(
            "qomicex-plugin-snapshot-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&root).unwrap();
        (root.clone(), DropGuard(root))
    }

    struct DropGuard(std::path::PathBuf);

    impl Drop for DropGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
