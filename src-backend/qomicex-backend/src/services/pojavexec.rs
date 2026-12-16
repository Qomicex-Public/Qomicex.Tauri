// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android POJAVEXEC 原生库清单拉取与安装。
//!
//! 清单来自 Qomicex.Libraries 的 `/api/pojavexec`，只对 Android 请求；桌面平台
//! 直接跳过。安装路径固定为 `{BaseDir}/exec/libpojavexec.so`，版本变化时覆盖，
//! 下载、SHA1 校验与临时文件原子改名复用渲染器模块实现。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::services::renderers::RendererFile;

#[cfg(target_os = "android")]
use crate::services::compat_libraries::ADAPTATION_BASE;
#[cfg(target_os = "android")]
use sha1::{Digest, Sha1};
#[cfg(target_os = "android")]
use std::time::Duration;

#[cfg(target_os = "android")]
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Android 端 Kotlin `System.load` 使用的固定文件名。
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub const LIB_NAME: &str = "libpojavexec.so";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PojavexecLicense {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PojavexecPackage {
    pub abi: String,
    pub version: String,
    #[serde(default)]
    pub files: Vec<RendererFile>,
    pub license: PojavexecLicense,
    #[serde(default)]
    pub source: String,
}

#[derive(Deserialize)]
struct PojavexecManifest {
    #[serde(default)]
    data: Vec<PojavexecPackage>,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub struct Installed {
    pub path: PathBuf,
    pub version: String,
    pub license: PojavexecLicense,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub installed: bool,
    pub version: Option<String>,
    pub path: Option<String>,
    pub license: Option<PojavexecLicense>,
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn parse_manifest(body: &str) -> Result<Vec<PojavexecPackage>, String> {
    serde_json::from_str::<PojavexecManifest>(body)
        .map(|manifest| manifest.data)
        .map_err(|e| format!("POJAVEXEC 清单解析失败：{e}"))
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn install_dir(base: &Path) -> PathBuf {
    base.join("exec")
}

/// 固定落盘路径：`<BaseDir>/exec/libpojavexec.so`。
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn dest_path(base: &Path) -> PathBuf {
    install_dir(base).join(LIB_NAME)
}

/// 把 libpojavexec.so 以符号链接暴露到实例 natives 目录（`java.library.path`）。
///
/// 游戏 JVM 里的 GLFW 替身会 `System.loadLibrary("pojavexec")`，需要 JNI_OnLoad
/// 以游戏 JVM 再执行一次；符号链接指向 ART 已加载的同一文件，避免 bionic 载入两份
/// 独立静态状态（那样 runtimeJavaVMPtr 永远为空）。仅在 Android 启动前调用。
#[cfg(target_os = "android")]
pub fn link_into_natives(
    installed: &Installed,
    game_dir: &str,
    version_name: &str,
) -> Result<PathBuf, String> {
    let natives_dir = Path::new(game_dir)
        .join("versions")
        .join(version_name)
        .join(format!("{version_name}-natives"));
    std::fs::create_dir_all(&natives_dir)
        .map_err(|e| format!("创建 natives 目录失败 {}: {e}", natives_dir.display()))?;
    let link = natives_dir.join(LIB_NAME);
    match std::fs::remove_file(&link) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("清理旧 {} 失败: {e}", link.display())),
    }
    std::os::unix::fs::symlink(&installed.path, &link)
        .map_err(|e| format!("创建 {} 符号链接失败: {e}", link.display()))?;
    Ok(link)
}

/// 公开清单：仅 Android 请求接口，其他平台返回空列表。
pub async fn list(client: &reqwest::Client) -> Vec<PojavexecPackage> {
    match fetch_packages(client).await {
        Ok(items) => items,
        Err(e) => {
            tracing::warn!(error = %e, "POJAVEXEC 清单获取失败");
            Vec::new()
        }
    }
}

async fn fetch_packages(client: &reqwest::Client) -> Result<Vec<PojavexecPackage>, String> {
    #[cfg(target_os = "android")]
    {
        let arch = crate::services::renderers::target_arch().ok_or_else(|| {
            format!(
                "当前 CPU 架构（{}）没有对应的 POJAVEXEC 架构标识",
                std::env::consts::ARCH
            )
        })?;
        let url = format!("{ADAPTATION_BASE}/api/pojavexec?os=android&arch={arch}");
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
) -> Result<Vec<PojavexecPackage>, String> {
    let response = client
        .get(url)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("请求 POJAVEXEC 清单失败（{url}）：{e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "POJAVEXEC 清单请求失败（{url}）：HTTP {}",
            response.status()
        ));
    }
    let body = response
        .text()
        .await
        .map_err(|e| format!("读取 POJAVEXEC 清单失败（{url}）：{e}"))?;
    parse_manifest(&body)
}

/// 确保 POJAVEXEC 原生库已安装到固定路径。桌面平台返回 `Ok(None)`。
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub async fn ensure_installed(client: &reqwest::Client) -> Result<Option<Installed>, String> {
    #[cfg(not(target_os = "android"))]
    {
        let _ = client;
        Ok(None)
    }
    #[cfg(target_os = "android")]
    {
        let base = crate::settings::resolve_base_dir();
        let packages = fetch_packages(client).await.map_err(|e| {
            format!(
                "POJAVEXEC 不可用：{e}；请检查网络后重试，清单地址 {ADAPTATION_BASE}/api/pojavexec"
            )
        })?;
        if packages.is_empty() {
            return Err(format!(
                "POJAVEXEC 清单为空（当前平台无可用条目或清单请求失败）；请检查网络或到 {ADAPTATION_BASE}/api/pojavexec 获取清单"
            ));
        }
        let arch = crate::services::renderers::target_arch().ok_or_else(|| {
            format!(
                "当前 CPU 架构（{}）没有对应的 POJAVEXEC 架构标识",
                std::env::consts::ARCH
            )
        })?;
        let package = packages
            .into_iter()
            .find(|p| p.abi == arch)
            .ok_or_else(|| {
                format!(
                    "POJAVEXEC 清单中没有适用于架构 {arch} 的条目；可用项请到 {ADAPTATION_BASE}/api/pojavexec 查看"
                )
            })?;
        ensure_package(client, &base, &package).await.map(Some)
    }
}

/// 只读状态：桌面恒为未安装；Android 检查固定路径并尝试从清单补全版本与许可。
pub async fn status(client: &reqwest::Client) -> Status {
    #[cfg(target_os = "android")]
    {
        let path = dest_path(&crate::settings::resolve_base_dir());
        let exists = tokio::fs::metadata(&path)
            .await
            .map(|meta| meta.is_file())
            .unwrap_or(false);
        if !exists {
            return Status {
                installed: false,
                version: None,
                path: None,
                license: None,
            };
        }
        let mut version = None;
        let mut license = None;
        if let Ok(packages) = fetch_packages(client).await {
            if let Some(arch) = crate::services::renderers::target_arch() {
                if let Some(package) = packages.iter().find(|p| p.abi == arch) {
                    if let Some(file) = package.files.iter().find(|f| f.name == LIB_NAME) {
                        if file_matches(&path, file).await {
                            version = Some(package.version.clone());
                            license = Some(package.license.clone());
                        }
                    }
                }
            }
        }
        Status {
            installed: true,
            version,
            path: Some(path.to_string_lossy().into_owned()),
            license,
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = client;
        Status {
            installed: false,
            version: None,
            path: None,
            license: None,
        }
    }
}

#[cfg(target_os = "android")]
async fn ensure_package(
    client: &reqwest::Client,
    base: &Path,
    package: &PojavexecPackage,
) -> Result<Installed, String> {
    if !crate::services::renderers::is_safe_component(&package.version)
        || !crate::services::renderers::is_safe_component(&package.abi)
    {
        return Err("POJAVEXEC 清单包含非法路径字段".to_string());
    }
    if package
        .files
        .iter()
        .any(|f| !crate::services::renderers::is_safe_component(&f.name))
    {
        return Err("POJAVEXEC 清单包含非法文件名".to_string());
    }
    let file = package
        .files
        .iter()
        .find(|f| f.name == LIB_NAME)
        .ok_or_else(|| format!("POJAVEXEC 清单缺少 {LIB_NAME}"))?;

    let dest = dest_path(base);
    if file_matches(&dest, file).await {
        let path = std::path::absolute(&dest).unwrap_or(dest);
        return Ok(installed(package, path));
    }

    let tmp_root = install_dir(base).join(".tmp");
    tokio::fs::create_dir_all(&tmp_root)
        .await
        .map_err(|e| format!("创建 POJAVEXEC 临时目录失败（{}）：{e}", tmp_root.display()))?;
    let temp_dir = tmp_root.join(format!("pojavexec-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir_all(&temp_dir)
        .await
        .map_err(|e| format!("创建 POJAVEXEC 临时目录失败（{}）：{e}", temp_dir.display()))?;

    if let Err(e) =
        crate::services::renderers::download_files(client, &temp_dir, &package.files).await
    {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(e);
    }

    let staged = temp_dir.join(LIB_NAME);
    let parent = dest
        .parent()
        .ok_or_else(|| format!("POJAVEXEC 目标路径无效：{}", dest.display()))?;
    if let Err(e) = tokio::fs::create_dir_all(parent).await {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(format!(
            "创建 POJAVEXEC 目标目录失败（{}）：{e}",
            parent.display()
        ));
    }
    if tokio::fs::try_exists(&dest).await.unwrap_or(false) {
        if let Err(e) = tokio::fs::remove_file(&dest).await {
            let _ = tokio::fs::remove_dir_all(&temp_dir).await;
            return Err(format!(
                "清理旧 POJAVEXEC 库失败（{}）：{e}",
                dest.display()
            ));
        }
    }
    if let Err(e) = tokio::fs::rename(&staged, &dest).await {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(format!(
            "移动 POJAVEXEC 库到目标路径失败（{}）：{e}",
            dest.display()
        ));
    }
    let _ = tokio::fs::remove_dir_all(&temp_dir).await;

    let path = std::path::absolute(&dest).unwrap_or(dest);
    Ok(installed(package, path))
}

#[cfg(target_os = "android")]
fn installed(package: &PojavexecPackage, path: PathBuf) -> Installed {
    Installed {
        path,
        version: package.version.clone(),
        license: package.license.clone(),
    }
}

#[cfg(target_os = "android")]
fn sha1_hex(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(target_os = "android")]
async fn file_matches(path: &Path, file: &RendererFile) -> bool {
    let Ok(meta) = tokio::fs::metadata(path).await else {
        return false;
    };
    if !meta.is_file() || meta.len() != file.size {
        return false;
    }
    let Ok(bytes) = tokio::fs::read(path).await else {
        return false;
    };
    sha1_hex(&bytes).eq_ignore_ascii_case(file.sha1.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "data": [
        {
          "abi": "arm64",
          "version": "1.0.0",
          "files": [
            {
              "name": "libpojavexec.so",
              "url": "https://libraries.qomicex.cn/file/pojavexec/1.0.0/arm64/libpojavexec.so",
              "sha1": "0123456789012345678901234567890123456789",
              "size": 68376
            }
          ],
          "license": {"name": "LGPL-3.0-only", "url": "https://www.gnu.org/licenses/lgpl-3.0.html"},
          "source": "https://example.invalid/pojav"
        }
      ]
    }"#;

    #[test]
    fn parses_manifest_sample() {
        let items = parse_manifest(SAMPLE).expect("样例清单应可解析");
        assert_eq!(items.len(), 1);
        let pkg = &items[0];
        assert_eq!(pkg.abi, "arm64");
        assert_eq!(pkg.version, "1.0.0");
        assert_eq!(pkg.files.len(), 1);
        assert_eq!(pkg.files[0].name, LIB_NAME);
        assert_eq!(pkg.files[0].size, 68376);
        assert_eq!(pkg.license.name, "LGPL-3.0-only");
        assert_eq!(pkg.source, "https://example.invalid/pojav");
    }

    #[test]
    fn parses_empty_manifest() {
        let items = parse_manifest(r#"{"data":[]}"#).expect("空清单应可解析");
        assert!(items.is_empty());
    }

    #[test]
    fn sha1_mismatch_reports_name_and_hashes() {
        let err = crate::services::renderers::verify_sha1(LIB_NAME, "aaaa", "bbbb").unwrap_err();
        assert!(err.contains(LIB_NAME), "错误应包含文件名: {err}");
        assert!(err.contains("aaaa"), "错误应包含期望值: {err}");
        assert!(err.contains("bbbb"), "错误应包含实际值: {err}");
    }

    #[test]
    fn dest_path_is_fixed_under_exec() {
        let path = dest_path(Path::new("/data/qomicex"));
        assert_eq!(path, PathBuf::from("/data/qomicex/exec/libpojavexec.so"));
    }

    #[cfg(not(target_os = "android"))]
    #[tokio::test]
    async fn ensure_installed_skips_on_desktop() {
        let client = reqwest::Client::new();
        let installed = ensure_installed(&client).await.expect("桌面平台应直接跳过");
        assert!(installed.is_none());
    }
}
