// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 启动器注入的兼容库：为 loongarch / freebsd / linux-arm64 等官方未覆盖的平台
//! 补上自编译的 lwjgl 等原生库。明细来自 Qomicex.Libraries 的
//! `/api/adaptation`（按 os/arch/LWJGL 版本返回要追加、替换、删除的条目），
//! 这里只做平台筛选、缓存与坐标归一。
//!
//! core 会把这些库并入 classpath（同名覆盖版本 JSON 条目，其余追加），同时参与
//! natives 解压与启动前的缺失文件检查（同名条目以本表为准，不会被官方 SHA1
//! 判成缺文件而回下官方包）。
//!
//! 两条必须的归一：
//! - `rules` 清空：core 把 FreeBSD 认成 `unknown`、架构比的是 32/64 位，
//!   清单里的 `os.name` / `arch` 规则会被判不匹配；平台已在请求侧筛过。
//! - `downloads.artifact.path` 清空：清单按发布目录（`lwjgl/<artifact>/...`）写
//!   path，而 classpath 与 natives 解压按 Maven 坐标拼路径，两者不一致会导致
//!   「下载了但解压找不到」。
//!
//! 非 legacy 不删除官方库：官方 x64 natives 与注入项同名，追加在后、后解压覆盖。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use qomicex_core::models::version_metadata::Library;
use serde::Deserialize;
use serde_json::Value;

/// Qomicex.Libraries 生产环境。
pub(crate) const ADAPTATION_BASE: &str = "https://libraries.qomicex.cn";
/// 清单更新频率低，进程内缓存一天，失败不缓存。
const ADAPTATION_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const ADAPTATION_TIMEOUT: Duration = Duration::from_secs(10);

/// 平台适配结果。`jvm` / `env` 桌面平台恒为空，留给后续移动端接入消费。
#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct Adaptation {
    pub libraries: Vec<Library>,
    pub remove: Vec<String>,
    pub jvm: Vec<String>,
    pub env: Vec<EnvRule>,
}

/// 按渲染器分组的启动环境变量（Android 的 GL4ES / Zink）。
#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct EnvRule {
    pub renderers: Vec<String>,
    pub value: BTreeMap<String, String>,
}

#[derive(Deserialize, Default)]
struct RawResponse {
    #[serde(default)]
    versions: HashMap<String, RawBucket>,
}

#[derive(Deserialize, Default, Clone)]
struct RawBucket {
    #[serde(default)]
    libraries: Vec<Library>,
    #[serde(default)]
    replace: Vec<Library>,
    #[serde(default)]
    remove: Option<RawRemove>,
    #[serde(default)]
    jvm: Vec<String>,
    #[serde(default)]
    env: Vec<RawEnv>,
}

#[derive(Debug, Deserialize, Default, Clone)]
struct RawRemove {
    #[serde(default)]
    group: Option<String>,
    #[serde(default, rename = "classifierKeep")]
    classifier_keep: Option<String>,
    #[serde(default)]
    coordinates: Vec<String>,
}

#[derive(Deserialize, Default, Clone)]
struct RawEnv {
    #[serde(default)]
    rules: Vec<RawEnvRule>,
    #[serde(default)]
    value: BTreeMap<String, String>,
}

#[derive(Deserialize, Default, Clone)]
struct RawEnvRule {
    #[serde(default)]
    renderer: String,
}

#[derive(Debug, Clone, Default)]
struct Converted {
    libraries: Vec<Library>,
    remove: RawRemove,
    jvm: Vec<String>,
    env: Vec<EnvRule>,
}

type CacheKey = (String, String, String);

static CACHE: OnceLock<Mutex<HashMap<CacheKey, (Instant, Converted)>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<CacheKey, (Instant, Converted)>> {
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_get(key: &CacheKey) -> Option<Converted> {
    let guard = cache().lock().ok()?;
    let (stored_at, value) = guard.get(key)?;
    (stored_at.elapsed() < ADAPTATION_TTL).then(|| value.clone())
}

fn cache_put(key: CacheKey, value: Converted) {
    if let Ok(mut guard) = cache().lock() {
        guard.insert(key, (Instant::now(), value));
    }
}

/// 拉取并转换当前平台、当前版本所需的兼容库。
///
/// 只对官方产物不可用的平台请求；其余平台（Windows / macOS / Linux x64）直接
/// 返回空，用官方 LWJGL 即可。版本桶按 `assetIndex.id` 选：
/// 数字 ≥ 33 → 3.4.3，数字 < 33 → 3.3.3，字符串 ≤ 1.12 → legacy，其余 3.3.3。
/// 请求失败或没有对应产物时返回空，等同「不注入」，不阻断启动。
pub async fn adaptation(
    client: &reqwest::Client,
    game_dir: &str,
    version_name: &str,
) -> Adaptation {
    let Some((os, arch)) = target_platform() else {
        return Adaptation::default();
    };
    let Some(asset_id) = asset_index_id(game_dir, version_name).await else {
        tracing::warn!(version = version_name, "未找到 assetIndex，跳过兼容库注入");
        return Adaptation::default();
    };
    let Some(bucket) = bucket_for(&asset_id) else {
        tracing::warn!(
            asset_id,
            "无法从 assetIndex 判断 LWJGL 版本，跳过兼容库注入"
        );
        return Adaptation::default();
    };

    let converted = match cached_converted(client, os, arch, bucket).await {
        Some(value) => value,
        None => return Adaptation::default(),
    };
    let mut remove = converted.remove.coordinates;
    if let (Some(group), Some(classifier_keep)) = (
        converted.remove.group.as_deref(),
        converted.remove.classifier_keep.as_deref(),
    ) {
        let names = version_library_names(game_dir, version_name).await;
        remove.extend(remove_native_coordinates(group, classifier_keep, &names));
    }
    remove.sort();
    remove.dedup();
    Adaptation {
        libraries: converted.libraries,
        remove,
        jvm: converted.jvm,
        env: converted.env,
    }
}

async fn cached_converted(
    client: &reqwest::Client,
    os: &str,
    arch: &str,
    bucket: &str,
) -> Option<Converted> {
    let key = (os.to_string(), arch.to_string(), bucket.to_string());
    if let Some(hit) = cache_get(&key) {
        return Some(hit);
    }
    let path = adaptation_cache_path(os, arch, bucket);
    let cached = read_adaptation_cache(&path);
    if let Some((fresh, raw)) = cached.as_ref() {
        if *fresh {
            if let Some(value) = raw.versions.get(bucket).map(convert) {
                cache_put(key, value.clone());
                return Some(value);
            }
        }
    }
    if let Some(value) = fetch(client, os, arch, bucket).await {
        cache_put(key, value.clone());
        return Some(value);
    }
    if let Some((_, raw)) = cached {
        if let Some(value) = raw.versions.get(bucket).map(convert) {
            tracing::warn!(os, arch, bucket, "适配库清单获取失败，回退本地缓存");
            cache_put(key, value.clone());
            return Some(value);
        }
    }
    None
}

fn adaptation_cache_path(os: &str, arch: &str, bucket: &str) -> PathBuf {
    crate::settings::resolve_base_dir()
        .join("QML")
        .join("cache")
        .join(format!("adaptation-{os}-{arch}-{bucket}.json"))
}

fn read_adaptation_cache(path: &Path) -> Option<(bool, RawResponse)> {
    let metadata = std::fs::metadata(path).ok()?;
    let fresh = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .map(|age| age < ADAPTATION_TTL)
        .unwrap_or(false);
    let content = std::fs::read_to_string(path).ok()?;
    let body = serde_json::from_str::<RawResponse>(&content).ok()?;
    Some((fresh, body))
}

fn write_adaptation_cache(path: &Path, body: &str) {
    let Some(parent) = path.parent() else {
        return;
    };
    if let Err(error) = std::fs::create_dir_all(parent) {
        tracing::warn!(error = %error, path = %parent.display(), "创建适配库缓存目录失败");
        return;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4().simple()));
    if let Err(error) = std::fs::write(&tmp, body).and_then(|_| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        tracing::warn!(error = %error, path = %path.display(), "写入适配库缓存失败");
    }
}

/// 供 LWJGL 初始化预下载复用的按桶清单库列表。
pub(crate) async fn bucket_libraries(
    client: &reqwest::Client,
    os: &str,
    arch: &str,
    bucket: &str,
) -> Option<Vec<Library>> {
    cached_converted(client, os, arch, bucket)
        .await
        .map(|converted| converted.libraries)
}

async fn fetch(client: &reqwest::Client, os: &str, arch: &str, bucket: &str) -> Option<Converted> {
    let url = format!("{ADAPTATION_BASE}/api/adaptation?os={os}&arch={arch}&version={bucket}");
    let response = match client.get(&url).timeout(ADAPTATION_TIMEOUT).send().await {
        Ok(response) => response,
        Err(e) => {
            tracing::warn!(error = %e, %url, "兼容库适配清单请求失败");
            return None;
        }
    };
    if !response.status().is_success() {
        // 该平台/版本没有自编译产物时服务端返回 404，属正常情况。
        tracing::info!(status = %response.status(), %url, "兼容库适配清单无可用条目");
        return None;
    }
    let body = match response.text().await {
        Ok(body) => body,
        Err(e) => {
            tracing::warn!(error = %e, %url, "兼容库适配清单读取失败");
            return None;
        }
    };
    let parsed = match serde_json::from_str::<RawResponse>(&body) {
        Ok(body) => body,
        Err(e) => {
            tracing::warn!(error = %e, %url, "兼容库适配清单解析失败");
            return None;
        }
    };
    let converted = parsed.versions.get(bucket).map(convert);
    if converted.is_some() {
        write_adaptation_cache(&adaptation_cache_path(os, arch, bucket), &body);
    }
    converted
}

fn convert(raw: &RawBucket) -> Converted {
    let libraries = raw
        .libraries
        .iter()
        .chain(raw.replace.iter())
        .map(sanitize)
        .collect();
    Converted {
        libraries,
        remove: raw.remove.clone().unwrap_or_default(),
        jvm: raw.jvm.clone(),
        env: raw
            .env
            .iter()
            .map(|env| EnvRule {
                renderers: env.rules.iter().map(|rule| rule.renderer.clone()).collect(),
                value: env.value.clone(),
            })
            .collect(),
    }
}

/// 按接口的 `{group, classifierKeep}` 规则，挑出同 group 下非目标平台的
/// natives 坐标（`natives-*` 且 classifier 不是 keep）；Java jar 与其它
/// classifier（如 26.2 的 `:unsafe`）不能误删。
fn remove_native_coordinates(group: &str, classifier_keep: &str, names: &[String]) -> Vec<String> {
    names
        .iter()
        .filter(|name| {
            let parts: Vec<&str> = name.split(':').collect();
            parts.len() >= 4
                && parts[0] == group
                && parts[3].starts_with("natives-")
                && parts[3] != classifier_keep
        })
        .cloned()
        .collect()
}

/// 清空 `rules` 与 `artifact.path`（原因见模块注释）。
fn sanitize(library: &Library) -> Library {
    let mut out = library.clone();
    out.rules = None;
    if let Some(downloads) = out.downloads.as_mut() {
        if let Some(artifact) = downloads.artifact.as_mut() {
            artifact.path = None;
        }
        if let Some(classifiers) = downloads.classifiers.as_mut() {
            for artifact in classifiers.values_mut() {
                artifact.path = None;
            }
        }
    }
    out
}

/// 当前平台是否需要兼容库；返回 `(os, arch)` 供接口查询。
///
/// 默认平台用官方 LWJGL 即可，不发请求。Android 分支留给后端 lib 化后复用。
pub(crate) fn target_platform() -> Option<(&'static str, &'static str)> {
    let arch = std::env::consts::ARCH;
    if cfg!(target_os = "freebsd") {
        return match arch {
            "x86_64" => Some(("freebsd", "x64")),
            "aarch64" => Some(("freebsd", "arm64")),
            "loongarch64" => Some(("freebsd", "loongarch64")),
            _ => None,
        };
    }
    if cfg!(target_os = "linux") {
        return match arch {
            "aarch64" => Some(("linux", "arm64")),
            "loongarch64" => Some(("linux", "loongarch64")),
            _ => None,
        };
    }
    if cfg!(target_os = "android") {
        return android_platform_arch(arch).map(|arch| ("android", arch));
    }
    None
}

fn android_platform_arch(arch: &str) -> Option<&'static str> {
    match arch {
        "aarch64" => Some("arm64"),
        "arm" => Some("arm32"),
        "x86_64" => Some("x64"),
        _ => None,
    }
}

/// 沿 `inheritsFrom` 收集版本 JSON 链上的全部 library 坐标（用于展开 remove 规则）。
async fn version_library_names(game_dir: &str, version_name: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut current = version_name.to_string();
    for _ in 0..5 {
        let path = Path::new(game_dir)
            .join("versions")
            .join(&current)
            .join(format!("{current}.json"));
        let Ok(content) = tokio::fs::read_to_string(&path).await else {
            break;
        };
        let Ok(json) = serde_json::from_str::<Value>(&content) else {
            break;
        };
        if let Some(libraries) = json.get("libraries").and_then(Value::as_array) {
            for library in libraries {
                if let Some(name) = library.get("name").and_then(Value::as_str) {
                    names.push(name.to_string());
                }
            }
        }
        match json.get("inheritsFrom").and_then(Value::as_str) {
            Some(parent) if !parent.is_empty() => current = parent.to_string(),
            _ => break,
        }
    }
    names
}

/// 沿 `inheritsFrom` 找第一个 `assetIndex.id`（最多 5 层）。
async fn asset_index_id(game_dir: &str, version_name: &str) -> Option<String> {
    let mut current = version_name.to_string();
    for _ in 0..5 {
        let path = Path::new(game_dir)
            .join("versions")
            .join(&current)
            .join(format!("{current}.json"));
        let content = tokio::fs::read_to_string(&path).await.ok()?;
        let json: Value = serde_json::from_str(&content).ok()?;
        if let Some(id) = json.get("assetIndex").and_then(|index| index.get("id")) {
            return match id {
                Value::String(value) => Some(value.clone()),
                Value::Number(value) => Some(value.to_string()),
                _ => None,
            };
        }
        current = json.get("inheritsFrom")?.as_str()?.to_string();
    }
    None
}

fn bucket_for(asset_id: &str) -> Option<&'static str> {
    if let Ok(id) = asset_id.parse::<u32>() {
        return Some(if id >= 33 { "3.4.3" } else { "3.3.3" });
    }
    if matches!(asset_id, "legacy" | "pre-1.6") {
        return Some("legacy");
    }
    let (major, minor) = parse_major_minor(asset_id)?;
    Some(if (major, minor) <= (1, 12) {
        "legacy"
    } else {
        "3.3.3"
    })
}

fn parse_major_minor(id: &str) -> Option<(u32, u32)> {
    let mut parts = id.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    Some((major, minor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use qomicex_core::models::version_metadata::{Artifact, LibraryDownloads};

    fn library(name: &str) -> Library {
        Library {
            name: name.to_string(),
            downloads: Some(LibraryDownloads {
                artifact: Some(Artifact {
                    path: Some("lwjgl/release/path.jar".to_string()),
                    url: "https://example.invalid/lib.jar".to_string(),
                    sha1: "00".to_string(),
                    size: 1,
                }),
                classifiers: None,
            }),
            rules: Some(vec![qomicex_core::models::version_metadata::Rule {
                action: "allow".to_string(),
                os: Some(qomicex_core::models::version_metadata::OsRequirement {
                    name: Some("freebsd".to_string()),
                    version: None,
                    arch: Some("x64".to_string()),
                }),
                features: None,
            }]),
            natives: None,
            extract: None,
        }
    }

    #[test]
    fn asset_index_buckets_follow_lwjgl_versions() {
        assert_eq!(bucket_for("36"), Some("3.4.3"));
        assert_eq!(bucket_for("33"), Some("3.4.3"));
        assert_eq!(bucket_for("32"), Some("3.3.3"));
        assert_eq!(bucket_for("24"), Some("3.3.3"));
        assert_eq!(bucket_for("1.12"), Some("legacy"));
        assert_eq!(bucket_for("1.7.10"), Some("legacy"));
        assert_eq!(bucket_for("1.16"), Some("3.3.3"));
        assert_eq!(bucket_for("1.21"), Some("3.3.3"));
        assert_eq!(bucket_for("legacy"), Some("legacy"));
        assert_eq!(bucket_for("pre-1.6"), Some("legacy"));
        assert_eq!(bucket_for("unknown"), None);
    }

    #[test]
    fn sanitize_clears_rules_and_artifact_path() {
        let out = sanitize(&library("org.lwjgl:lwjgl:3.3.3:natives-freebsd-x64"));
        assert!(out.rules.is_none());
        let artifact = out
            .downloads
            .as_ref()
            .and_then(|downloads| downloads.artifact.as_ref())
            .expect("artifact");
        assert!(artifact.path.is_none(), "path 必须清空，走 Maven 坐标");
    }

    #[test]
    fn convert_merges_replace_and_keeps_legacy_coordinates() {
        let raw = RawBucket {
            libraries: vec![library("org.lwjgl:lwjgl:3.3.3:natives-freebsd-x64")],
            replace: vec![library("org.lwjgl:lwjgl:3.3.3")],
            remove: Some(RawRemove {
                coordinates: vec!["org.lwjgl.lwjgl:lwjgl:2.9.3".to_string()],
                ..Default::default()
            }),
            jvm: Vec::new(),
            env: Vec::new(),
        };
        let out = convert(&raw);
        assert_eq!(out.libraries.len(), 2);
        assert_eq!(out.remove.coordinates, vec!["org.lwjgl.lwjgl:lwjgl:2.9.3"]);
        assert!(out.libraries.iter().all(|lib| lib.rules.is_none()));
    }

    #[test]
    fn convert_without_coordinates_removes_nothing() {
        let out = convert(&RawBucket {
            libraries: vec![library("org.lwjgl:lwjgl:3.4.3:natives-freebsd-x64")],
            remove: Some(RawRemove::default()),
            ..Default::default()
        });
        assert!(out.remove.coordinates.is_empty(), "非 legacy 不删官方库");
    }

    #[test]
    fn remove_rule_only_drops_non_kept_natives() {
        let names = [
            "org.lwjgl:lwjgl:3.3.1",
            "org.lwjgl:lwjgl:3.3.1:natives-linux",
            "org.lwjgl:lwjgl:3.3.1:natives-windows",
            "org.lwjgl:lwjgl:3.3.3:natives-android-x64",
            "org.lwjgl:lwjgl-glfw:3.3.1",
            "org.lwjgl:lwjgl:3.4.1:unsafe",
            "org.lwjgl.lwjgl:lwjgl:2.9.3:natives-linux",
            "com.other:art:1:natives-linux",
        ]
        .map(String::from);
        let out = remove_native_coordinates("org.lwjgl", "natives-android-x64", &names);
        assert_eq!(
            out,
            vec![
                "org.lwjgl:lwjgl:3.3.1:natives-linux".to_string(),
                "org.lwjgl:lwjgl:3.3.1:natives-windows".to_string(),
            ]
        );
    }

    #[test]
    fn android_arch_covers_x64() {
        assert_eq!(android_platform_arch("aarch64"), Some("arm64"));
        assert_eq!(android_platform_arch("arm"), Some("arm32"));
        assert_eq!(android_platform_arch("x86_64"), Some("x64"));
        assert_eq!(android_platform_arch("x86"), None);
    }

    #[test]
    fn adaptation_disk_cache_roundtrip() {
        let path = std::env::temp_dir().join(format!(
            "qmx-adaptation-cache-{}/adaptation-android-x64-3.3.3.json",
            uuid::Uuid::new_v4()
        ));
        let body = r#"{"versions":{"3.3.3":{"libraries":[{"name":"org.lwjgl:lwjgl:3.3.3:natives-android-x64"}]}}}"#;
        write_adaptation_cache(&path, body);
        let (fresh, raw) = read_adaptation_cache(&path).expect("缓存应可读回");
        assert!(fresh);
        assert!(raw.versions.contains_key("3.3.3"));
        let tmp_files: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(tmp_files.is_empty(), "写入后不应残留临时文件");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn raw_remove_parses_group_classifier_keep() {
        let raw: RawRemove =
            serde_json::from_str(r#"{"group":"org.lwjgl","classifierKeep":"natives-android-x64"}"#)
                .unwrap();
        assert_eq!(raw.group.as_deref(), Some("org.lwjgl"));
        assert_eq!(raw.classifier_keep.as_deref(), Some("natives-android-x64"));
        assert!(raw.coordinates.is_empty());
    }

    #[cfg(any(
        windows,
        target_os = "macos",
        all(target_os = "linux", target_arch = "x86_64")
    ))]
    #[test]
    fn default_platform_does_not_request_adaptation() {
        assert_eq!(target_platform(), None);
    }

    #[tokio::test]
    async fn asset_index_follows_inherits_from() {
        let root = std::env::temp_dir().join(format!("qmx-compat-{}", uuid::Uuid::new_v4()));
        let child_dir = root.join("versions").join("1.20.1-Fabric-0.15.0");
        let parent_dir = root.join("versions").join("1.20.1");
        std::fs::create_dir_all(&child_dir).unwrap();
        std::fs::create_dir_all(&parent_dir).unwrap();
        std::fs::write(
            child_dir.join("1.20.1-Fabric-0.15.0.json"),
            r#"{"id":"1.20.1-Fabric-0.15.0","inheritsFrom":"1.20.1"}"#,
        )
        .unwrap();
        std::fs::write(
            parent_dir.join("1.20.1.json"),
            r#"{"id":"1.20.1","assetIndex":{"id":"1.20"}}"#,
        )
        .unwrap();

        let id = asset_index_id(&root.to_string_lossy(), "1.20.1-Fabric-0.15.0").await;
        assert_eq!(id.as_deref(), Some("1.20"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn version_library_names_follows_inherits_from() {
        let root = std::env::temp_dir().join(format!("qmx-compat-{}", uuid::Uuid::new_v4()));
        let child_dir = root.join("versions").join("1.20.1-Fabric-0.15.0");
        let parent_dir = root.join("versions").join("1.20.1");
        std::fs::create_dir_all(&child_dir).unwrap();
        std::fs::create_dir_all(&parent_dir).unwrap();
        std::fs::write(
            child_dir.join("1.20.1-Fabric-0.15.0.json"),
            r#"{"id":"1.20.1-Fabric-0.15.0","inheritsFrom":"1.20.1","libraries":[{"name":"net.fabricmc:fabric-loader:0.15.0"}]}"#,
        )
        .unwrap();
        std::fs::write(
            parent_dir.join("1.20.1.json"),
            r#"{"id":"1.20.1","libraries":[{"name":"org.lwjgl:lwjgl:3.3.1:natives-linux"}]}"#,
        )
        .unwrap();

        let names = version_library_names(&root.to_string_lossy(), "1.20.1-Fabric-0.15.0").await;
        assert_eq!(
            names,
            vec![
                "net.fabricmc:fabric-loader:0.15.0".to_string(),
                "org.lwjgl:lwjgl:3.3.1:natives-linux".to_string(),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
