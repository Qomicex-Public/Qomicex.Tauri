// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android 渲染器（NG-GL4ES 等）清单拉取与安装。
//!
//! 清单来自 Qomicex.Libraries 的 `/api/renderer`，只对 Android 请求；桌面平台
//! `list` 直接返回空（不发请求、零行为）。安装目录
//! `{BaseDir}/renderers/<renderer>/<version>/<abi>/`，先校验 SHA1 再原子移动。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::services::compat_libraries::ADAPTATION_BASE;
use crate::services::instance::GameInstance;

/// 默认 Android 渲染器 id。
pub const DEFAULT_RENDERER: &str = "ng-gl4es";
pub const MOBILEGLUES_RENDERER: &str = "mobileglues";
pub const MIN_RESOLUTION_SCALE_PERCENT: i32 = 25;
pub const MAX_RESOLUTION_SCALE_PERCENT: i32 = 100;
pub const DEFAULT_RESOLUTION_SCALE_PERCENT: i32 = 100;
pub const MIN_FRAME_RATE_CAP: i32 = 10;
pub const MAX_FRAME_RATE_CAP: i32 = 260;

const METADATA_FILE: &str = "qomicex-renderer.json";

pub fn normalize_renderer_id(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| {
            !v.is_empty()
                && *v != "."
                && *v != ".."
                && v.len() <= 64
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
        .map(str::to_string)
}

pub fn normalize_resolution_scale(value: i32) -> i32 {
    value.clamp(MIN_RESOLUTION_SCALE_PERCENT, MAX_RESOLUTION_SCALE_PERCENT)
}

pub fn normalize_frame_rate_cap(value: i32) -> i32 {
    if value <= 0 {
        0
    } else {
        value.clamp(MIN_FRAME_RATE_CAP, MAX_FRAME_RATE_CAP)
    }
}

/// 全局/实例渲染器设置合并后的生效值。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSettings {
    pub renderer: String,
    pub resolution_scale: i32,
    pub max_frame_rate: i32,
}

#[derive(Debug, Clone)]
pub struct AndroidLaunch {
    pub settings: LaunchSettings,
    pub installed: Installed,
}

/// 实例覆盖 → 全局设置 → 默认值；渲染器 id 非法回退上一层，数值越界钳位。
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub fn effective_launch_settings(
    instance: &GameInstance,
    settings: &crate::settings::SettingsResponse,
) -> LaunchSettings {
    let renderer = normalize_renderer_id(instance.android_renderer.as_deref())
        .or_else(|| normalize_renderer_id(Some(settings.android_renderer.as_str())))
        .unwrap_or_else(|| DEFAULT_RENDERER.to_string());
    let resolution_scale = normalize_resolution_scale(
        instance
            .android_resolution_scale
            .unwrap_or(settings.android_resolution_scale),
    );
    let max_frame_rate = normalize_frame_rate_cap(
        instance
            .android_max_frame_rate
            .unwrap_or(settings.android_max_frame_rate),
    );
    LaunchSettings {
        renderer,
        resolution_scale,
        max_frame_rate,
    }
}

fn resolution_scale_value(scale: i32) -> String {
    let scale = normalize_resolution_scale(scale);
    if scale == 100 {
        return "1".to_string();
    }
    let mut value = format!("{:.2}", scale as f64 / 100.0);
    while value.ends_with('0') {
        value.pop();
    }
    if value.ends_with('.') {
        value.pop();
    }
    value
}

/// 追加 Android 渲染器相关 JVM 参数（renderer 标记、库路径、分辨率缩放、帧率上限）。
pub fn append_launch_args(
    args: &mut Vec<String>,
    renderer_library: &Path,
    settings: &LaunchSettings,
) {
    args.push(format!(
        "-Dorg.lwjgl.opengl.libname={}",
        renderer_library.display()
    ));
    args.push(format!("-Dqomicex.renderer={}", settings.renderer));
    args.push(format!(
        "-Dqomicex.resolutionScale={}",
        resolution_scale_value(settings.resolution_scale)
    ));
    args.push(format!(
        "-Dqomicex.maxFrameRate={}",
        normalize_frame_rate_cap(settings.max_frame_rate)
    ));
}

/// 确保生效渲染器已安装，返回渲染器设置与安装结果。
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub async fn prepare_launch(
    client: &reqwest::Client,
    instance: &GameInstance,
    settings: &crate::settings::SettingsResponse,
) -> Result<AndroidLaunch, String> {
    let launch_settings = effective_launch_settings(instance, settings);
    let installed = ensure_installed(client, &launch_settings.renderer)
        .await
        .map_err(|e| {
            format!(
                "Android 渲染器 `{}` 不可用，无法启动：{e}",
                launch_settings.renderer
            )
        })?;
    Ok(AndroidLaunch {
        settings: launch_settings,
        installed,
    })
}

#[cfg(target_os = "android")]
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DOWNLOAD_TOTAL_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const INSTALL_LOCK_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RendererFile {
    pub name: String,
    pub url: String,
    pub sha1: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RendererLicense {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RendererPackage {
    pub renderer: String,
    pub version: String,
    pub abi: String,
    #[serde(default)]
    pub files: Vec<RendererFile>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub license: RendererLicense,
    /// 由已安装插件 APK 提供，无需下载。
    #[serde(default)]
    pub plugin: bool,
}

#[derive(Deserialize)]
struct RendererManifest {
    #[serde(default)]
    data: Vec<RendererPackage>,
}

#[derive(Debug, Clone)]
pub struct Installed {
    pub dir: PathBuf,
    pub lib_path: PathBuf,
    /// 渲染器清单声明的环境变量，供启动链路后续消费。
    #[allow(dead_code)]
    pub env: BTreeMap<String, String>,
    pub license: RendererLicense,
    pub version: String,
}

pub(crate) fn target_arch() -> Option<&'static str> {
    match std::env::consts::ARCH {
        "aarch64" => Some("arm64"),
        "arm" => Some("arm32"),
        "x86_64" => Some("x64"),
        "x86" => Some("x86"),
        _ => None,
    }
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn parse_manifest(body: &str) -> Result<Vec<RendererPackage>, String> {
    serde_json::from_str::<RendererManifest>(body)
        .map(|manifest| manifest.data)
        .map_err(|e| format!("渲染器清单解析失败：{e}"))
}

/// 公开清单：仅 Android 请求接口，其他平台返回空列表。
/// 已安装且签名校验通过的插件渲染器即使清单请求失败也会出现在列表里。
pub async fn list(client: &reqwest::Client) -> Vec<RendererPackage> {
    let mut items = match fetch_packages(client).await {
        Ok(items) => items,
        Err(e) => {
            tracing::warn!(error = %e, "渲染器清单获取失败");
            Vec::new()
        }
    };
    let plugin = crate::services::renderer_plugin::detect().and_then(plugin_package_from);
    merge_plugin_package(&mut items, plugin);
    items
}

fn mobileglues_env() -> BTreeMap<String, String> {
    [
        ("LIBGL_ES", "3"),
        ("POJAV_RENDERER", "opengles3"),
        ("FORCE_VSYNC", "false"),
        ("POJAVEXEC_EGL", "libmobileglues.so"),
        ("LIBGL_EGL", "libmobileglues.so"),
        ("MG_COUNT_LAUNCH", "1"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect()
}

fn mobileglues_license() -> RendererLicense {
    RendererLicense {
        name: "LGPL-2.1".into(),
        url: "https://github.com/MobileGL-Dev/MobileGlues".into(),
    }
}

fn plugin_package_with_abi(
    plugin: crate::services::renderer_plugin::DetectedPlugin,
    abi: Option<&str>,
) -> Option<RendererPackage> {
    let abi = abi?.to_string();
    plugin.dir()?;
    Some(RendererPackage {
        renderer: plugin.id,
        version: plugin.version,
        abi,
        files: Vec::new(),
        env: mobileglues_env(),
        license: mobileglues_license(),
        plugin: true,
    })
}

fn plugin_package_from(
    plugin: crate::services::renderer_plugin::DetectedPlugin,
) -> Option<RendererPackage> {
    plugin_package_with_abi(plugin, target_arch())
}

fn merge_plugin_package(items: &mut Vec<RendererPackage>, plugin: Option<RendererPackage>) {
    let Some(package) = plugin else { return };
    if let Some(existing) = items
        .iter_mut()
        .find(|item| item.renderer == package.renderer)
    {
        *existing = package;
    } else {
        items.push(package);
    }
}

fn plugin_installed(
    plugin: crate::services::renderer_plugin::DetectedPlugin,
) -> Result<Installed, String> {
    if plugin.id != MOBILEGLUES_RENDERER {
        return Err(format!("未知插件渲染器 id：{}", plugin.id));
    }
    let dir = plugin
        .dir()
        .ok_or_else(|| format!("渲染器插件库路径无效：{}", plugin.lib_path.display()))?
        .to_path_buf();
    if !plugin.lib_path.is_file() {
        return Err(format!(
            "MobileGlues 原生库缺失：{}；请重新安装官方 MobileGlues APK",
            plugin.lib_path.display()
        ));
    }
    Ok(Installed {
        dir,
        lib_path: plugin.lib_path,
        env: mobileglues_env(),
        license: mobileglues_license(),
        version: plugin.version,
    })
}

async fn fetch_packages(client: &reqwest::Client) -> Result<Vec<RendererPackage>, String> {
    #[cfg(target_os = "android")]
    {
        let arch = target_arch().ok_or_else(|| {
            format!(
                "当前 CPU 架构（{}）没有对应的渲染器架构标识",
                std::env::consts::ARCH
            )
        })?;
        let url = format!("{ADAPTATION_BASE}/api/renderer?os=android&arch={arch}");
        fetch_manifest(client, &url).await
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = client;
        Ok(Vec::new())
    }
}

#[cfg(target_os = "android")]
async fn fetch_manifest(
    client: &reqwest::Client,
    url: &str,
) -> Result<Vec<RendererPackage>, String> {
    let response = client
        .get(url)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("请求渲染器清单失败（{url}）：{e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "渲染器清单请求失败（{url}）：HTTP {}",
            response.status()
        ));
    }
    let body = response
        .text()
        .await
        .map_err(|e| format!("读取渲染器清单失败（{url}）：{e}"))?;
    parse_manifest(&body)
}

pub fn install_dir(base: &Path, package: &RendererPackage) -> PathBuf {
    base.join("renderers")
        .join(&package.renderer)
        .join(&package.version)
        .join(&package.abi)
}

pub(crate) fn is_safe_component(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
}

pub(crate) fn verify_sha1(name: &str, expected: &str, actual: &str) -> Result<(), String> {
    if actual.eq_ignore_ascii_case(expected.trim()) {
        Ok(())
    } else {
        Err(format!(
            "{name} SHA1 校验失败：期望 {expected}，实际 {actual}"
        ))
    }
}

async fn existing_files_match(dir: &Path, files: &[RendererFile]) -> bool {
    for file in files {
        let path = dir.join(&file.name);
        let Ok(meta) = tokio::fs::metadata(&path).await else {
            return false;
        };
        if !meta.is_file() || meta.len() != file.size {
            return false;
        }
    }
    !files.is_empty()
}

fn renderer_metadata_path(dir: &Path) -> PathBuf {
    dir.join(METADATA_FILE)
}

fn read_renderer_metadata(dir: &Path) -> Option<RendererPackage> {
    let body = std::fs::read_to_string(renderer_metadata_path(dir)).ok()?;
    serde_json::from_str(&body).ok()
}

fn write_renderer_metadata(dir: &Path, package: &RendererPackage) {
    let path = renderer_metadata_path(dir);
    let tmp = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4().simple()));
    let bytes = match serde_json::to_vec_pretty(package) {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(error = %error, "序列化渲染器元数据失败");
            return;
        }
    };
    if let Err(error) = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, &path)) {
        let _ = std::fs::remove_file(&tmp);
        tracing::warn!(error = %error, path = %path.display(), "写入渲染器元数据失败");
    }
}

fn files_match_sync(dir: &Path, package: &RendererPackage) -> bool {
    if package.files.is_empty()
        || package
            .files
            .iter()
            .any(|file| !is_safe_component(&file.name))
    {
        return false;
    }
    package.files.iter().all(|file| {
        std::fs::metadata(dir.join(&file.name))
            .map(|meta| meta.is_file() && meta.len() == file.size)
            .unwrap_or(false)
    })
}

fn fallback_renderer_license(id: &str) -> RendererLicense {
    if id == DEFAULT_RENDERER {
        RendererLicense {
            name: "MIT".into(),
            url: "https://github.com/BZLZHH/NG-GL4ES".into(),
        }
    } else {
        RendererLicense {
            name: "Unknown".into(),
            url: String::new(),
        }
    }
}

fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |v: &str| -> Vec<u64> {
        v.split(|c: char| !c.is_ascii_digit())
            .filter_map(|part| part.parse().ok())
            .collect()
    };
    let (mut a, mut b) = (parts(a), parts(b));
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a.cmp(&b)
}

fn installed_from_metadata(base: &Path, id: &str, arch: &str) -> Option<Installed> {
    let root = base.join("renderers").join(id);
    let mut versions: Vec<(String, PathBuf)> = std::fs::read_dir(&root)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let version = entry.file_name().to_string_lossy().into_owned();
            Some((version, path))
        })
        .collect();
    versions.sort_by(|a, b| version_cmp(&b.0, &a.0));
    for (_, version_dir) in versions {
        let dir = version_dir.join(arch);
        let Some(package) = read_renderer_metadata(&dir) else {
            continue;
        };
        if package.renderer != id || package.abi != arch || !files_match_sync(&dir, &package) {
            continue;
        }
        let Some(first) = package.files.first() else {
            continue;
        };
        let absolute = std::path::absolute(&dir).unwrap_or(dir);
        return Some(installed(&package, absolute, &first.name));
    }
    None
}

fn renderer_required_libs(id: &str) -> Option<&'static [&'static str]> {
    match id {
        DEFAULT_RENDERER => Some(&["libng_gl4es.so", "libshaderconv.so"]),
        _ => None,
    }
}

/// 兼容旧版本安装目录（没有元数据文件）的离线启动兜底。
fn installed_from_scan(base: &Path, id: &str, arch: &str) -> Option<Installed> {
    let required = renderer_required_libs(id)?;
    let main_lib = required[0];
    let root = base.join("renderers").join(id);
    let mut versions: Vec<(String, PathBuf)> = std::fs::read_dir(&root)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let version = entry.file_name().to_string_lossy().into_owned();
            Some((version, path))
        })
        .collect();
    versions.sort_by(|a, b| version_cmp(&b.0, &a.0));
    for (version, version_dir) in versions {
        let dir = version_dir.join(arch);
        if renderer_metadata_path(&dir).exists() {
            continue;
        }
        let lib_path = dir.join(main_lib);
        let mut sizes = Vec::with_capacity(required.len());
        let mut complete = true;
        for name in required {
            match std::fs::metadata(dir.join(name)) {
                Ok(meta) if meta.is_file() && meta.len() > 0 => sizes.push(meta.len()),
                _ => {
                    complete = false;
                    break;
                }
            }
        }
        if !complete {
            continue;
        }
        let files = required
            .iter()
            .zip(sizes)
            .map(|(name, size)| RendererFile {
                name: (*name).to_string(),
                url: String::new(),
                sha1: String::new(),
                size,
            })
            .collect();
        let package = RendererPackage {
            renderer: id.to_string(),
            version,
            abi: arch.to_string(),
            files,
            env: BTreeMap::new(),
            license: fallback_renderer_license(id),
            plugin: false,
        };
        let absolute = std::path::absolute(&dir).unwrap_or(dir);
        return Some(installed(&package, absolute, main_lib));
    }
    None
}

fn installed_local(base: &Path, id: &str, arch: &str) -> Option<Installed> {
    installed_from_metadata(base, id, arch).or_else(|| installed_from_scan(base, id, arch))
}

/// 确保指定渲染器已安装到本地，返回安装目录与 `lib_path`。
///
/// 启动路径本地优先：本地已有已安装渲染器时不再拉取清单。
pub async fn ensure_installed(client: &reqwest::Client, id: &str) -> Result<Installed, String> {
    ensure_local_or_online(client, id).await
}

/// 显式下载入口：读取最新清单并按需安装（force=false 时允许命中本地大小缓存）。
pub async fn ensure_installed_online(
    client: &reqwest::Client,
    id: &str,
) -> Result<Installed, String> {
    ensure_installed_online_with(client, id, false).await
}

/// 强制重新下载指定渲染器，忽略本地已有且大小匹配的文件。
pub async fn ensure_installed_force(
    client: &reqwest::Client,
    id: &str,
) -> Result<Installed, String> {
    ensure_installed_online_with(client, id, true).await
}

async fn ensure_local_or_online(client: &reqwest::Client, id: &str) -> Result<Installed, String> {
    if id == MOBILEGLUES_RENDERER {
        let Some(plugin) = crate::services::renderer_plugin::detect() else {
            return Err(
                "MobileGlues 插件未安装或签名校验失败；请安装官方 MobileGlues APK（https://github.com/MobileGL-Dev/MobileGlues）后重试"
                    .to_string(),
            );
        };
        return plugin_installed(plugin);
    }
    let base = crate::settings::resolve_base_dir();
    let arch = target_arch().ok_or_else(|| {
        format!(
            "当前 CPU 架构（{}）没有对应的渲染器架构标识",
            std::env::consts::ARCH
        )
    })?;
    if let Some(local) = installed_local(&base, id, arch) {
        return Ok(local);
    }
    ensure_installed_online_with(client, id, false).await
}

async fn ensure_installed_online_with(
    client: &reqwest::Client,
    id: &str,
    force: bool,
) -> Result<Installed, String> {
    if id == MOBILEGLUES_RENDERER {
        let Some(plugin) = crate::services::renderer_plugin::detect() else {
            return Err(
                "MobileGlues 插件未安装或签名校验失败；请安装官方 MobileGlues APK（https://github.com/MobileGL-Dev/MobileGlues）后重试"
                    .to_string(),
            );
        };
        return plugin_installed(plugin);
    }
    let base = crate::settings::resolve_base_dir();
    let packages = fetch_packages(client).await.map_err(|e| {
        format!(
            "渲染器 `{id}` 不可用：{e}；请检查网络后重试，清单地址 {ADAPTATION_BASE}/api/renderer"
        )
    })?;
    if packages.is_empty() {
        return Err(format!(
            "渲染器清单为空，无法安装 `{id}`（当前平台无可用渲染器或清单请求失败）；请检查网络或到 {ADAPTATION_BASE}/api/renderer 获取清单后重试 POST /api/renderer/{id}/download"
        ));
    }
    let arch = target_arch().ok_or_else(|| {
        format!(
            "当前 CPU 架构（{}）没有对应的渲染器架构标识",
            std::env::consts::ARCH
        )
    })?;
    let package = packages
        .into_iter()
        .find(|p| p.renderer == id && p.abi == arch)
        .ok_or_else(|| {
            format!(
                "渲染器清单中没有适用于架构 {arch} 的 `{id}`；可用项请到 {ADAPTATION_BASE}/api/renderer 查看"
            )
        })?;
    ensure_package(client, &base, &package, force).await
}

fn install_lock(dest: &Path) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let locks = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = locks.lock().unwrap_or_else(|p| p.into_inner());
    guard
        .entry(dest.to_path_buf())
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

async fn ensure_package(
    client: &reqwest::Client,
    base: &Path,
    package: &RendererPackage,
    force: bool,
) -> Result<Installed, String> {
    let id = &package.renderer;
    let Some(first_file) = package.files.first() else {
        return Err(format!("渲染器 `{id}` 的清单没有文件"));
    };
    if !is_safe_component(&package.renderer)
        || !is_safe_component(&package.version)
        || !is_safe_component(&package.abi)
    {
        return Err(format!("渲染器 `{id}` 的清单包含非法路径字段"));
    }
    if package.files.iter().any(|f| !is_safe_component(&f.name)) {
        return Err(format!("渲染器 `{id}` 的清单包含非法文件名"));
    }

    let dest = install_dir(base, package);
    let lock = install_lock(&dest);
    let _guard = tokio::time::timeout(INSTALL_LOCK_TIMEOUT, lock.lock())
        .await
        .map_err(|_| {
            format!(
                "等待渲染器 `{id}` 安装锁超时（{} 秒），请稍后重试",
                INSTALL_LOCK_TIMEOUT.as_secs()
            )
        })?;
    if !force && existing_files_match(&dest, &package.files).await {
        write_renderer_metadata(&dest, package);
        let dir = std::path::absolute(&dest).unwrap_or(dest);
        return Ok(installed(package, dir, &first_file.name));
    }

    let tmp_root = base.join("renderers").join(".tmp");
    tokio::fs::create_dir_all(&tmp_root)
        .await
        .map_err(|e| format!("创建渲染器临时目录失败（{}）：{e}", tmp_root.display()))?;
    let temp_dir = tmp_root.join(format!(
        "{}-{}-{}-{}",
        package.renderer,
        package.version,
        package.abi,
        uuid::Uuid::new_v4()
    ));
    tokio::fs::create_dir_all(&temp_dir)
        .await
        .map_err(|e| format!("创建渲染器临时目录失败（{}）：{e}", temp_dir.display()))?;

    let download = download_files(client, &temp_dir, &package.files).await;
    if let Err(e) = download {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(e);
    }

    let parent = dest
        .parent()
        .ok_or_else(|| format!("渲染器目标目录无效：{}", dest.display()))?;
    if let Err(e) = tokio::fs::create_dir_all(parent).await {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(format!(
            "创建渲染器目标目录失败（{}）：{e}",
            parent.display()
        ));
    }
    let mut backup = None;
    if tokio::fs::try_exists(&dest).await.unwrap_or(false) {
        let name = dest
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| package.version.clone());
        let backup_path = parent.join(format!(".{name}.backup-{}", uuid::Uuid::new_v4()));
        if let Err(e) = tokio::fs::rename(&dest, &backup_path).await {
            let _ = tokio::fs::remove_dir_all(&temp_dir).await;
            return Err(format!("备份已有渲染器目录失败（{}）：{e}", dest.display()));
        }
        backup = Some(backup_path);
    }
    if let Err(e) = tokio::fs::rename(&temp_dir, &dest).await {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        if let Some(backup_path) = backup {
            if let Err(restore_error) = tokio::fs::rename(&backup_path, &dest).await {
                return Err(format!(
                    "移动渲染器到目标目录失败（{}）：{e}；恢复旧安装失败（{}）：{restore_error}",
                    dest.display(),
                    backup_path.display()
                ));
            }
        }
        return Err(format!(
            "移动渲染器到目标目录失败（{}）：{e}",
            dest.display()
        ));
    }
    if let Some(backup_path) = backup {
        let _ = tokio::fs::remove_dir_all(&backup_path).await;
    }
    write_renderer_metadata(&dest, package);

    let dir = std::path::absolute(&dest).unwrap_or(dest);
    Ok(installed(package, dir, &first_file.name))
}

fn installed(package: &RendererPackage, dir: PathBuf, lib_name: &str) -> Installed {
    let lib_path = dir.join(lib_name);
    Installed {
        dir,
        lib_path,
        env: package.env.clone(),
        license: package.license.clone(),
        version: package.version.clone(),
    }
}

pub(crate) async fn download_files(
    client: &reqwest::Client,
    dir: &Path,
    files: &[RendererFile],
) -> Result<(), String> {
    let work = async {
        let downloads = files.iter().map(|file| download_one(client, dir, file));
        let results = futures::future::join_all(downloads).await;
        for result in results {
            result?;
        }
        Ok(())
    };
    match tokio::time::timeout(DOWNLOAD_TOTAL_TIMEOUT, work).await {
        Ok(result) => result,
        Err(_) => Err(format!(
            "文件下载超时（{} 分钟）",
            DOWNLOAD_TOTAL_TIMEOUT.as_secs() / 60
        )),
    }
}

async fn download_one(
    client: &reqwest::Client,
    dir: &Path,
    file: &RendererFile,
) -> Result<(), String> {
    let response = tokio::time::timeout(CONNECT_TIMEOUT, async {
        client
            .get(&file.url)
            .timeout(DOWNLOAD_TOTAL_TIMEOUT)
            .send()
            .await
    })
    .await
    .map_err(|_| {
        format!(
            "下载 {} 失败：连接超时（{} 秒）",
            file.name,
            CONNECT_TIMEOUT.as_secs()
        )
    })?
    .map_err(|e| format!("下载 {} 失败：{e}", file.name))?;
    if !response.status().is_success() {
        return Err(format!(
            "下载 {} 失败：HTTP {}",
            file.name,
            response.status()
        ));
    }

    let part_path = dir.join(format!("{}.part", file.name));
    let mut out = tokio::fs::File::create(&part_path)
        .await
        .map_err(|e| format!("创建临时文件 {} 失败：{e}", part_path.display()))?;
    let mut response = response;
    let mut hasher = Sha1::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("读取 {} 响应失败：{e}", file.name))?
    {
        hasher.update(&chunk);
        tokio::io::AsyncWriteExt::write_all(&mut out, &chunk)
            .await
            .map_err(|e| format!("写入 {} 失败：{e}", part_path.display()))?;
    }
    tokio::io::AsyncWriteExt::flush(&mut out)
        .await
        .map_err(|e| format!("刷新 {} 失败：{e}", part_path.display()))?;
    drop(out);

    let actual: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    verify_sha1(&file.name, &file.sha1, &actual)?;

    tokio::fs::rename(&part_path, dir.join(&file.name))
        .await
        .map_err(|e| format!("重命名 {} 失败：{e}", file.name))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "data": [
        {
          "renderer": "ng-gl4es",
          "version": "0.4.5",
          "abi": "arm64",
          "files": [
            {"name":"libng_gl4es.so","url":"https://cdn.example.invalid/libng_gl4es.so","sha1":"0123456789012345678901234567890123456789","size":2300000},
            {"name":"libshaderconv.so","url":"https://cdn.example.invalid/libshaderconv.so","sha1":"abcdefabcdefabcdefabcdefabcdefabcdefabcd","size":8000000}
          ],
          "env": {"LIBGL_ES":"3","LIBGL_GL":"31","LIBGL_NORMALIZE":"1"},
          "license": {"name":"MIT","url":"https://github.com/BZLZHH/NG-GL4ES"}
        }
      ]
    }"#;

    #[test]
    fn parses_manifest_sample() {
        let items = parse_manifest(SAMPLE).expect("样例清单应可解析");
        assert_eq!(items.len(), 1);
        let pkg = &items[0];
        assert_eq!(pkg.renderer, "ng-gl4es");
        assert_eq!(pkg.version, "0.4.5");
        assert_eq!(pkg.abi, "arm64");
        assert_eq!(pkg.files.len(), 2);
        assert_eq!(pkg.files[0].name, "libng_gl4es.so");
        assert_eq!(pkg.files[1].size, 8000000);
        assert_eq!(pkg.env.get("LIBGL_ES").map(String::as_str), Some("3"));
        assert_eq!(pkg.license.name, "MIT");
        assert_eq!(pkg.license.url, "https://github.com/BZLZHH/NG-GL4ES");
    }

    #[test]
    fn install_dir_joins_renderer_version_abi() {
        let package = parse_manifest(SAMPLE).unwrap().remove(0);
        let dir = install_dir(Path::new("/data/qomicex"), &package);
        assert_eq!(
            dir,
            PathBuf::from("/data/qomicex/renderers/ng-gl4es/0.4.5/arm64")
        );
    }

    #[test]
    fn sha1_mismatch_reports_name_and_hashes() {
        let err = verify_sha1("libng_gl4es.so", "aaaa", "bbbb").unwrap_err();
        assert!(err.contains("libng_gl4es.so"), "错误应包含文件名: {err}");
        assert!(err.contains("aaaa"), "错误应包含期望值: {err}");
        assert!(err.contains("bbbb"), "错误应包含实际值: {err}");
        assert!(verify_sha1("lib.so", "ABCD", "abcd").is_ok());
    }

    #[test]
    fn versions_sort_numerically() {
        assert_eq!(version_cmp("0.10.0", "0.9.0"), std::cmp::Ordering::Greater);
        let mut versions = vec!["0.9.0", "0.10.0", "0.4.5"];
        versions.sort_by(|a, b| version_cmp(b, a));
        assert_eq!(versions, vec!["0.10.0", "0.9.0", "0.4.5"]);
    }

    #[test]
    fn old_install_scan_requires_known_main_lib() {
        let base = std::env::temp_dir().join(format!("qmx-renderer-scan-{}", uuid::Uuid::new_v4()));
        let dir = base
            .join("renderers")
            .join("ng-gl4es")
            .join("0.4.5")
            .join("arm64");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("libother.so"), b"x").unwrap();
        assert!(installed_from_scan(&base, "ng-gl4es", "arm64").is_none());
        std::fs::write(dir.join("libng_gl4es.so"), b"lib").unwrap();
        assert!(
            installed_from_scan(&base, "ng-gl4es", "arm64").is_none(),
            "缺少必需辅助库时不应视为完整安装"
        );
        std::fs::write(dir.join("libshaderconv.so"), b"conv").unwrap();
        let hit = installed_from_scan(&base, "ng-gl4es", "arm64").expect("应识别主库");
        assert_eq!(
            hit.lib_path.file_name().and_then(|n| n.to_str()),
            Some("libng_gl4es.so")
        );
        assert!(installed_from_scan(&base, "unknown-renderer", "arm64").is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(not(target_os = "android"))]
    #[tokio::test]
    async fn list_returns_empty_on_desktop() {
        let client = reqwest::Client::new();
        assert!(list(&client).await.is_empty());
    }

    #[test]
    fn renderer_settings_merge_instance_over_global() {
        let mut global = crate::settings::SettingsResponse::default();
        global.android_renderer = "global-renderer".into();
        global.android_resolution_scale = 75;
        global.android_max_frame_rate = 60;
        let instance = GameInstance::default();
        let launch = effective_launch_settings(&instance, &global);
        assert_eq!(launch.renderer, "global-renderer");
        assert_eq!(launch.resolution_scale, 75);
        assert_eq!(launch.max_frame_rate, 60);

        let mut override_instance = GameInstance::default();
        override_instance.android_renderer = Some("  zink-1  ".into());
        override_instance.android_resolution_scale = Some(50);
        override_instance.android_max_frame_rate = Some(0);
        let launch = effective_launch_settings(&override_instance, &global);
        assert_eq!(launch.renderer, "zink-1");
        assert_eq!(launch.resolution_scale, 50);
        assert_eq!(launch.max_frame_rate, 0, "实例显式不限应覆盖全局上限");
    }

    #[test]
    fn renderer_settings_dirty_values_fall_back_to_defaults() {
        let mut global = crate::settings::SettingsResponse::default();
        global.android_renderer = "../bad".into();
        let mut instance = GameInstance::default();
        instance.android_renderer = Some("bad/id".into());
        instance.android_resolution_scale = Some(1);
        instance.android_max_frame_rate = Some(999);
        let launch = effective_launch_settings(&instance, &global);
        assert_eq!(launch.renderer, DEFAULT_RENDERER);
        assert_eq!(launch.resolution_scale, MIN_RESOLUTION_SCALE_PERCENT);
        assert_eq!(launch.max_frame_rate, MAX_FRAME_RATE_CAP);
        assert_eq!(normalize_frame_rate_cap(-1), 0);
    }

    #[test]
    fn renderer_launch_args_include_lib_and_tunables() {
        let settings = LaunchSettings {
            renderer: "ng-gl4es".into(),
            resolution_scale: 75,
            max_frame_rate: 120,
        };
        let mut args = Vec::new();
        append_launch_args(
            &mut args,
            Path::new("/data/renderers/ng-gl4es/libng_gl4es.so"),
            &settings,
        );
        assert_eq!(
            args,
            vec![
                "-Dorg.lwjgl.opengl.libname=/data/renderers/ng-gl4es/libng_gl4es.so".to_string(),
                "-Dqomicex.renderer=ng-gl4es".to_string(),
                "-Dqomicex.resolutionScale=0.75".to_string(),
                "-Dqomicex.maxFrameRate=120".to_string(),
            ]
        );

        assert_eq!(resolution_scale_value(100), "1");
        assert_eq!(resolution_scale_value(50), "0.5");
        assert_eq!(resolution_scale_value(25), "0.25");
    }

    #[test]
    fn plugin_package_marks_plugin_and_replaces_manifest_entry() {
        let detected = crate::services::renderer_plugin::DetectedPlugin {
            id: MOBILEGLUES_RENDERER.into(),
            version: "2.0.1.1".into(),
            lib_path: PathBuf::from("/data/app/mg/lib/arm64/libmobileglues.so"),
        };
        assert!(
            plugin_package_with_abi(detected.clone(), None).is_none(),
            "不支持 ABI 的架构应返回 None"
        );
        let plugin = plugin_package_with_abi(detected.clone(), Some("arm64"))
            .expect("受支持 ABI 的插件包应可构造");
        assert_eq!(plugin.abi, "arm64");
        assert!(plugin.plugin);
        assert!(plugin.files.is_empty());
        assert_eq!(
            plugin.env.get("POJAV_RENDERER").map(String::as_str),
            Some("opengles3")
        );
        assert_eq!(plugin.license.name, "LGPL-2.1");

        let mut items = parse_manifest(SAMPLE).unwrap();
        items.push(RendererPackage {
            version: "0.0.1".into(),
            ..plugin.clone()
        });
        merge_plugin_package(&mut items, Some(plugin));
        let merged = items
            .iter()
            .find(|item| item.renderer == MOBILEGLUES_RENDERER)
            .expect("插件条目应保留");
        assert_eq!(merged.version, "2.0.1.1");
        assert!(merged.plugin);
        assert_eq!(
            items
                .iter()
                .filter(|item| item.renderer == MOBILEGLUES_RENDERER)
                .count(),
            1
        );
    }

    #[test]
    fn plugin_installed_requires_existing_library() {
        let missing = crate::services::renderer_plugin::DetectedPlugin {
            id: MOBILEGLUES_RENDERER.into(),
            version: "2.0.1.1".into(),
            lib_path: std::env::temp_dir()
                .join(format!("qomicex-mg-missing-{}", uuid::Uuid::new_v4()))
                .join("libmobileglues.so"),
        };
        assert!(plugin_installed(missing).is_err());

        let dir = std::env::temp_dir().join(format!("qomicex-mg-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let lib = dir.join("libmobileglues.so");
        std::fs::write(&lib, b"").unwrap();
        let installed = plugin_installed(crate::services::renderer_plugin::DetectedPlugin {
            id: MOBILEGLUES_RENDERER.into(),
            version: "2.0.1.1".into(),
            lib_path: lib.clone(),
        })
        .expect("库存在时应返回安装结果");
        assert_eq!(installed.lib_path, lib);
        assert_eq!(installed.dir, dir);
        assert_eq!(installed.version, "2.0.1.1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mobileglues_without_plugin_reports_install_hint() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let client = reqwest::Client::new();
        let err = rt
            .block_on(ensure_installed(&client, MOBILEGLUES_RENDERER))
            .unwrap_err();
        assert!(err.contains("MobileGlues 插件未安装"), "{err}");
    }

    #[test]
    fn install_lock_is_per_destination() {
        let a = install_lock(Path::new("/data/renderers/a"));
        let b = install_lock(Path::new("/data/renderers/a"));
        let c = install_lock(Path::new("/data/renderers/b"));
        assert!(Arc::ptr_eq(&a, &b));
        assert!(!Arc::ptr_eq(&a, &c));
    }

    #[test]
    fn local_renderer_scan_finds_legacy_install_without_metadata() {
        let base =
            std::env::temp_dir().join(format!("qomicex-renderers-local-{}", uuid::Uuid::new_v4()));
        let dir = base.join("renderers/ng-gl4es/0.4.5/arm64");
        std::fs::create_dir_all(&dir).unwrap();
        let lib = dir.join("libng_gl4es.so");
        std::fs::write(&lib, b"lib").unwrap();
        std::fs::write(dir.join("libshaderconv.so"), b"conv").unwrap();
        let installed =
            installed_local(&base, DEFAULT_RENDERER, "arm64").expect("应识别无元数据的旧安装");
        assert_eq!(installed.lib_path, lib);
        assert_eq!(installed.version, "0.4.5");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn local_renderer_metadata_checks_file_size() {
        let base =
            std::env::temp_dir().join(format!("qomicex-renderers-meta-{}", uuid::Uuid::new_v4()));
        let dir = base.join("renderers/ng-gl4es/0.4.5/arm64");
        std::fs::create_dir_all(&dir).unwrap();
        let lib = dir.join("libng_gl4es.so");
        std::fs::write(&lib, b"abc").unwrap();
        let package = RendererPackage {
            renderer: "ng-gl4es".into(),
            version: "0.4.5".into(),
            abi: "arm64".into(),
            files: vec![RendererFile {
                name: "libng_gl4es.so".into(),
                url: "https://example.invalid/libng_gl4es.so".into(),
                sha1: "0123456789012345678901234567890123456789".into(),
                size: 3,
            }],
            env: BTreeMap::new(),
            license: fallback_renderer_license(DEFAULT_RENDERER),
            plugin: false,
        };
        write_renderer_metadata(&dir, &package);
        let installed = installed_local(&base, DEFAULT_RENDERER, "arm64").expect("元数据应命中");
        assert_eq!(installed.lib_path, lib);

        std::fs::write(&lib, b"abcde").unwrap();
        assert!(
            installed_local(&base, DEFAULT_RENDERER, "arm64").is_none(),
            "大小不匹配不应回退扫描接受损坏文件"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn force_download_skips_matching_cache() {
        let base =
            std::env::temp_dir().join(format!("qomicex-renderers-force-{}", uuid::Uuid::new_v4()));
        let package = RendererPackage {
            renderer: "ng-gl4es".into(),
            version: "1.0.0".into(),
            abi: "arm64".into(),
            files: vec![RendererFile {
                name: "libtest.so".into(),
                url: "http://127.0.0.1:1/libtest.so".into(),
                sha1: "0123456789012345678901234567890123456789".into(),
                size: 3,
            }],
            env: BTreeMap::new(),
            license: RendererLicense {
                name: "MIT".into(),
                url: "https://example.invalid".into(),
            },
            plugin: false,
        };
        let dest = install_dir(&base, &package);
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("libtest.so"), b"abc").unwrap();
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(200))
            .build()
            .unwrap();

        assert!(ensure_package(&client, &base, &package, false)
            .await
            .is_ok());
        assert!(ensure_package(&client, &base, &package, true)
            .await
            .is_err());
        assert!(
            dest.join("libtest.so").exists(),
            "强制下载失败不应破坏已有文件"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
