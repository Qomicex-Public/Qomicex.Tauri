// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android 渲染器（NG-GL4ES 等）清单拉取与安装。
//!
//! 清单来自 Qomicex.Libraries 的 `/api/renderer`，只对 Android 请求；桌面平台
//! `list` 直接返回空（不发请求、零行为）。安装目录
//! `{BaseDir}/renderers/<renderer>/<version>/<abi>/`，先校验 SHA1 再原子移动。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::services::compat_libraries::ADAPTATION_BASE;

#[cfg(target_os = "android")]
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DOWNLOAD_TOTAL_TIMEOUT: Duration = Duration::from_secs(5 * 60);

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
pub async fn list(client: &reqwest::Client) -> Vec<RendererPackage> {
    match fetch_packages(client).await {
        Ok(items) => items,
        Err(e) => {
            tracing::warn!(error = %e, "渲染器清单获取失败");
            Vec::new()
        }
    }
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

/// 确保指定渲染器已安装到本地，返回安装目录与 `lib_path`。
pub async fn ensure_installed(client: &reqwest::Client, id: &str) -> Result<Installed, String> {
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
    ensure_package(client, &base, &package).await
}

async fn ensure_package(
    client: &reqwest::Client,
    base: &Path,
    package: &RendererPackage,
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
    if existing_files_match(&dest, &package.files).await {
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
    if tokio::fs::try_exists(&dest).await.unwrap_or(false) {
        if let Err(e) = tokio::fs::remove_dir_all(&dest).await {
            let _ = tokio::fs::remove_dir_all(&temp_dir).await;
            return Err(format!(
                "清理不完整的渲染器目录失败（{}）：{e}",
                dest.display()
            ));
        }
    }
    if let Err(e) = tokio::fs::rename(&temp_dir, &dest).await {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(format!(
            "移动渲染器到目标目录失败（{}）：{e}",
            dest.display()
        ));
    }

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

    #[cfg(not(target_os = "android"))]
    #[tokio::test]
    async fn list_returns_empty_on_desktop() {
        let client = reqwest::Client::new();
        assert!(list(&client).await.is_empty());
    }
}
