// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 启动器托管的 LWJGL 兼容库缓存：初始化下载到 `{BaseDir}/QML/Runtime/lwjgl`，
//! 启动时按实例适配清单复制到 `{gameDir}/libraries`，切换游戏目录不丢缓存。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use qomicex_core::models::version_metadata::{Artifact, Library};
use qomicex_core::util::lib_helper::maven_to_path;
use serde::Serialize;

use crate::services::compat_libraries;
use crate::services::renderers::{self, RendererFile};

pub const LWJGL_BUCKETS: [&str; 4] = ["legacy", "3.3.3", "3.4.1", "3.4.3"];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LwjglStatus {
    pub supported: bool,
    pub installed: bool,
    pub missing: usize,
    pub total: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LwjglFile {
    relative_path: String,
    url: String,
    sha1: String,
    size: i64,
}

fn runtime_dir() -> PathBuf {
    crate::settings::resolve_base_dir()
        .join("QML")
        .join("Runtime")
        .join("lwjgl")
}

fn is_safe_rel_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.contains(':')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn push_artifact(
    library: &Library,
    artifact: &Artifact,
    out: &mut Vec<LwjglFile>,
    seen: &mut HashSet<String>,
) {
    if artifact.url.trim().is_empty() {
        return;
    }
    let relative_path = artifact
        .path
        .as_deref()
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| maven_to_path(&library.name));
    if !is_safe_rel_path(&relative_path) || !seen.insert(relative_path.clone()) {
        return;
    }
    out.push(LwjglFile {
        relative_path,
        url: artifact.url.clone(),
        sha1: artifact.sha1.clone(),
        size: artifact.size,
    });
}

fn collect_library_files(
    libraries: &[Library],
    out: &mut Vec<LwjglFile>,
    seen: &mut HashSet<String>,
) {
    for library in libraries {
        let Some(downloads) = library.downloads.as_ref() else {
            continue;
        };
        if let Some(artifact) = downloads.artifact.as_ref() {
            push_artifact(library, artifact, out, seen);
        }
        if library.natives.is_some() {
            if let Some(classifiers) = downloads.classifiers.as_ref() {
                let os_name = qomicex_core::util::platform::get_current_os_name();
                let arch = qomicex_core::util::platform::get_current_arch();
                if let Some(template) = library
                    .natives
                    .as_ref()
                    .and_then(|natives| natives.get(os_name))
                {
                    let classifier = template.replace("${arch}", arch);
                    if let Some(artifact) = classifiers.get(&classifier) {
                        push_artifact(library, artifact, out, seen);
                    }
                }
            }
        }
    }
}

async fn file_ready(path: &Path, expected_size: i64) -> bool {
    let Ok(meta) = tokio::fs::metadata(path).await else {
        return false;
    };
    meta.is_file() && (expected_size <= 0 || meta.len() as i64 == expected_size)
}

async fn collect_platform_files(
    client: &reqwest::Client,
) -> Result<(Vec<LwjglFile>, (&'static str, &'static str)), String> {
    let (os, arch) = compat_libraries::target_platform()
        .ok_or_else(|| "当前平台无需 LWJGL 兼容库".to_string())?;
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut missing_buckets = Vec::new();
    for bucket in LWJGL_BUCKETS {
        match compat_libraries::bucket_libraries(client, os, arch, bucket).await {
            Some(libraries) => collect_library_files(&libraries, &mut files, &mut seen),
            None => missing_buckets.push(bucket),
        }
    }
    if !missing_buckets.is_empty() {
        return Err(format!(
            "LWJGL 兼容库清单缺少版本桶（{os}/{arch}）：{}",
            missing_buckets.join(", ")
        ));
    }
    if files.is_empty() {
        return Err(format!("LWJGL 兼容库清单为空（{os}/{arch}）"));
    }
    Ok((files, (os, arch)))
}

pub async fn status(client: &reqwest::Client) -> LwjglStatus {
    if compat_libraries::target_platform().is_none() {
        return LwjglStatus {
            supported: false,
            installed: false,
            missing: 0,
            total: 0,
            error: None,
        };
    }
    let files = match collect_platform_files(client).await {
        Ok((files, _)) => files,
        Err(error) => {
            tracing::warn!(error = %error, "LWJGL 兼容库状态查询失败");
            return LwjglStatus {
                supported: true,
                installed: false,
                missing: 0,
                total: 0,
                error: Some(error),
            };
        }
    };
    let root = runtime_dir();
    let mut missing = 0;
    for file in &files {
        if !file_ready(&root.join(&file.relative_path), file.size).await {
            missing += 1;
        }
    }
    LwjglStatus {
        supported: true,
        installed: missing == 0,
        missing,
        total: files.len(),
        error: None,
    }
}

pub async fn ensure_installed(client: &reqwest::Client) -> Result<LwjglStatus, String> {
    let (files, _) = collect_platform_files(client).await?;
    let root = runtime_dir();
    let mut missing = Vec::new();
    for file in &files {
        if !file_ready(&root.join(&file.relative_path), file.size).await {
            missing.push(RendererFile {
                name: file.relative_path.clone(),
                url: file.url.clone(),
                sha1: file.sha1.clone(),
                size: file.size.max(0) as u64,
            });
        }
    }
    if !missing.is_empty() {
        let temp_dir = root
            .join(".tmp")
            .join(format!("install-{}", uuid::Uuid::new_v4()));
        for file in &missing {
            let target = temp_dir.join(&file.name);
            if let Some(parent) = target.parent() {
                if let Err(e) = tokio::fs::create_dir_all(parent).await {
                    let _ = tokio::fs::remove_dir_all(&temp_dir).await;
                    return Err(format!(
                        "创建 LWJGL 临时目录失败（{}）：{e}",
                        parent.display()
                    ));
                }
            }
        }
        let download_result = renderers::download_files(client, &temp_dir, &missing).await;
        if let Err(e) = download_result {
            let _ = tokio::fs::remove_dir_all(&temp_dir).await;
            return Err(e);
        }
        let mut publish_error = None;
        for file in &missing {
            if let Err(e) = publish_file(&temp_dir, &root, file).await {
                publish_error = Some(e);
                break;
            }
        }
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        if let Some(e) = publish_error {
            return Err(e);
        }
    }
    Ok(LwjglStatus {
        supported: true,
        installed: true,
        missing: 0,
        total: files.len(),
        error: None,
    })
}

async fn publish_file(temp_dir: &Path, root: &Path, file: &RendererFile) -> Result<(), String> {
    let source = temp_dir.join(&file.name);
    let target = root.join(&file.name);
    let expected_size = file.size as i64;
    if file_ready(&target, expected_size).await {
        return Ok(());
    }
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("创建 LWJGL 缓存目录失败（{}）：{e}", parent.display()))?;
    }
    if tokio::fs::try_exists(&target).await.unwrap_or(false) {
        let _ = tokio::fs::remove_file(&target).await;
    }
    if let Err(e) = tokio::fs::rename(&source, &target).await {
        if file_ready(&target, expected_size).await {
            return Ok(());
        }
        return Err(format!(
            "发布 LWJGL 缓存文件失败（{}）：{e}",
            target.display()
        ));
    }
    Ok(())
}

/// Android 只使用根级 `.so` natives；旧启动失败残留的桌面布局子目录会遮蔽
/// `java.library.path` 中的同名库，启动前清掉这些子目录。
#[cfg(any(target_os = "android", test))]
pub fn cleanup_stale_native_layouts(game_dir: &str, version: &str) {
    let dir = Path::new(game_dir)
        .join("versions")
        .join(version)
        .join(format!("{version}-natives"));
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let is_desktop_layout = ["linux", "macos", "windows"]
            .iter()
            .any(|os| name == *os || name.starts_with(&format!("{os}-")));
        if is_desktop_layout {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

pub async fn materialize_into_game_dir(libraries: &[Library], game_dir: &str) -> usize {
    let cache_root = runtime_dir();
    let game_libraries = Path::new(game_dir).join("libraries");
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    collect_library_files(libraries, &mut files, &mut seen);
    let mut copied = 0;
    for file in files {
        let source = cache_root.join(&file.relative_path);
        if !file_ready(&source, file.size).await {
            continue;
        }
        let target = game_libraries.join(&file.relative_path);
        if file_ready(&target, file.size).await {
            continue;
        }
        if let Some(parent) = target.parent() {
            if let Err(error) = tokio::fs::create_dir_all(parent).await {
                tracing::warn!(error = %error, path = %parent.display(), "创建游戏 libraries 目录失败");
                continue;
            }
        }
        match tokio::fs::copy(&source, &target).await {
            Ok(_) => copied += 1,
            Err(error) => {
                tracing::warn!(error = %error, source = %source.display(), target = %target.display(), "复制 LWJGL 缓存失败");
            }
        }
    }
    copied
}

#[cfg(test)]
mod tests {
    use super::*;
    use qomicex_core::models::version_metadata::LibraryDownloads;

    fn lib(name: &str, url: &str, path: Option<&str>) -> Library {
        Library {
            name: name.to_string(),
            downloads: Some(LibraryDownloads {
                artifact: Some(Artifact {
                    path: path.map(str::to_string),
                    url: url.to_string(),
                    sha1: "00".to_string(),
                    size: 12,
                }),
                classifiers: None,
            }),
            rules: None,
            natives: None,
            extract: None,
        }
    }

    #[test]
    fn cleanup_removes_desktop_native_layouts_only() {
        let root = std::env::temp_dir().join(format!("qmx-natives-clean-{}", uuid::Uuid::new_v4()));
        let natives = root.join("versions/v1/v1-natives");
        for rel in [
            "linux/x64/org/lwjgl/a.so",
            "linux-old-1/x64/a.so",
            "macos/a.dylib",
            "windows/a.dll",
            "META-INF/MANIFEST.MF",
        ] {
            let path = natives.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"x").unwrap();
        }
        cleanup_stale_native_layouts(&root.to_string_lossy(), "v1");
        assert!(!natives.join("linux").exists());
        assert!(!natives.join("linux-old-1").exists());
        assert!(!natives.join("macos").exists());
        assert!(!natives.join("windows").exists());
        assert!(natives.join("META-INF/MANIFEST.MF").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn lwjgl_has_four_buckets() {
        assert_eq!(LWJGL_BUCKETS, ["legacy", "3.3.3", "3.4.1", "3.4.3"]);
    }

    #[test]
    fn collect_uses_maven_path_and_dedupes() {
        let libraries = vec![
            lib("org.lwjgl:lwjgl:3.3.3", "https://cdn/a.jar", None),
            lib("org.lwjgl:lwjgl:3.3.3", "https://cdn/b.jar", None),
            lib(
                "org.lwjgl:lwjgl-stb:3.3.3",
                "https://cdn/c.jar",
                Some("custom/stb.jar"),
            ),
        ];
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        collect_library_files(&libraries, &mut files, &mut seen);
        assert_eq!(files.len(), 2);
        assert_eq!(
            files[0].relative_path,
            "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar"
        );
        assert_eq!(files[0].url, "https://cdn/a.jar");
        assert_eq!(files[1].relative_path, "custom/stb.jar");
    }

    #[test]
    fn collect_rejects_traversal_and_empty_url() {
        let libraries = vec![
            lib(
                "org.lwjgl:lwjgl:3.3.3",
                "https://cdn/a.jar",
                Some("../evil.jar"),
            ),
            lib("org.lwjgl:lwjgl:3.3.3", "", Some("ok.jar")),
        ];
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        collect_library_files(&libraries, &mut files, &mut seen);
        assert!(files.is_empty());
    }

    #[tokio::test]
    async fn publish_replaces_stale_cache_file() {
        let root = std::env::temp_dir().join(format!("qmx-lwjgl-{}", uuid::Uuid::new_v4()));
        let temp = root.join(".tmp").join("install-test");
        let file = RendererFile {
            name: "org/lwjgl/lwjgl/3.4.1/lwjgl-3.4.1.jar".into(),
            url: "https://example.invalid/a.jar".into(),
            sha1: "00".into(),
            size: 3,
        };
        let source = temp.join(&file.name);
        let target = root.join(&file.name);
        tokio::fs::create_dir_all(source.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(&source, b"new").await.unwrap();
        tokio::fs::create_dir_all(target.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(&target, b"x").await.unwrap();
        publish_file(&temp, &root, &file).await.unwrap();
        assert_eq!(tokio::fs::read(&target).await.unwrap(), b"new");
        let _ = tokio::fs::remove_dir_all(&root).await;
    }
}
