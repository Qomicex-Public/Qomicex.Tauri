// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Java 端点（对应源 Endpoints/JavaEndpoints.cs + Services/JavaRuntimeStore.cs + Services/JavaDownloadService.cs）。
//!
//! 挂 `/api/java`，含搜索 / 自定义运行时持久化 / 合并列表 / 校验 / 需求版本 /
//! 推荐 / 下载（目录 + 任务状态，内存实现，不真实下载）。
//!
//! 自包含切片：自定义运行时与下载服务均为本文件私有 struct。核心能力经
//! `qomicex_core::api::java::JavaProvider`（`AppState.core.java_provider()`）调用。

use std::collections::HashMap;
use std::io::{BufRead, Cursor};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use arc_swap::ArcSwap;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use qomicex_downloader::{DownloadEvent, DownloadManager, DownloadTask, TaskState};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::broadcast;

use qomicex_core::core::GameCore;
use qomicex_core::models::java::{
    JavaArchitecture, JavaDownloadSource, JavaPackageType, JavaPlatform, JavaResult,
    JavaSearchMode, JavaSearchOptions, JavaState, JavaType,
};
use qomicex_core::models::version_metadata::{CompleteVersionMetadata, JavaVersion};

use crate::error::{ApiError, ApiResult};
use crate::state::SharedState;

use super::instance::{apply_loader_java_requirement, instance_loader};

/// 模块私有聚合状态（构造时组装，替代 DI 注入）。
struct JavaStateData {
    core: Arc<GameCore>,
    store: Arc<JavaRuntimeStore>,
    download: Arc<JavaDownloadService>,
}

/// 从候选运行时里挑实例所需的大版本：剔除无效项后，Java 8 必须精确 8，其余取
/// `>= 要求` 中最小的版本（与 core `JavaRecommender` 同规则，即"刚好够用"）。
///
/// 候选集由调用方给（启动链路用 `merged_java_runtimes`，与手动选择器同源），
/// 本函数只负责按 required 选，不做扫描。
pub(crate) fn select_java_runtime(
    runtimes: impl IntoIterator<Item = JavaResult>,
    required: i32,
) -> Option<JavaResult> {
    runtimes
        .into_iter()
        .filter(|java| java.state == JavaState::Valid)
        .filter(|java| {
            if required == 8 {
                java.major_version == 8
            } else {
                java.major_version >= required
            }
        })
        .min_by_key(|java| java.major_version)
}

/// 自动选择失败时的提示：带上所需版本与可操作入口，避免只回一句"未找到"。
pub(crate) fn java_runtime_missing_message(required: i32) -> String {
    let requirement = if required == 8 {
        "Java 8".to_string()
    } else {
        format!("Java {required} 或更高版本")
    };
    format!(
        "未找到可用的 Java 运行时（需要 {requirement}）。请在实例设置中指定 Java 路径，或在 Java 管理页扫描后重试"
    )
}

/// 与 Java 管理页 / 手动选择器一致的合并运行时列表（quick 扫描 + 下载目录 +
/// 扫描缓存 + 自定义注册），启动/安装按版本选 Java 与 `/java/list` 共用这一份候选集，
/// 不再各自全盘扫描。返回 `JavaResult` 供选择逻辑使用。
///
/// `game_dir` 用于覆盖 `{gameDir}/runtime`（官方启动器/整合包自带的运行时）；
/// 传 `None` 时该来源不参与扫描。
pub(crate) async fn merged_java_runtimes(
    core: &Arc<GameCore>,
    mode: JavaSearchMode,
    game_dir: Option<&str>,
) -> Vec<JavaResult> {
    let store = JavaRuntimeStore::new(core.clone());
    let options = JavaSearchOptions {
        mode,
        game_dir: game_dir.map(str::to_string),
        ..Default::default()
    };
    store
        .get_merged(&options)
        .await
        .into_iter()
        .filter_map(dto_to_result)
        .collect()
}

/// 带时间预算的深度扫描，只返回 Valid。
///
/// 深扫结果在内部通过 `search_and_cache` 写入扫描缓存，安装完成后启动/预检能复用同一批运行时（issue #522）。
/// 全盘 BFS 在机械盘/大容量盘上可能跑很久，超时返回 `None` 让调用方继续走别的
/// 分支（扫描线程自行跑完，结果丢弃）。放在 `spawn_blocking` 里跑，避免占住
/// 异步 worker（scanner 是同步实现）。
pub(crate) async fn deep_scan_java_runtimes(
    core: &Arc<GameCore>,
    budget: std::time::Duration,
) -> Option<Vec<JavaResult>> {
    let handle = tokio::runtime::Handle::current();
    let core = core.clone();
    let scan = tokio::task::spawn_blocking(move || {
        let store = JavaRuntimeStore::new(core);
        let options = JavaSearchOptions {
            mode: JavaSearchMode::Deep,
            ..Default::default()
        };
        handle
            .block_on(store.search_and_cache(&options))
            .map(|results| {
                results
                    .into_iter()
                    .filter_map(dto_to_result)
                    .filter(|j| j.state == JavaState::Valid)
                    .collect::<Vec<_>>()
            })
            .map_err(|e| e.to_string())
    });
    match tokio::time::timeout(budget, scan).await {
        Ok(Ok(Ok(results))) => Some(results),
        Ok(Ok(Err(e))) => {
            tracing::warn!(error = %e, "深度扫描失败");
            None
        }
        // 扫描任务 panic / 被取消：与超时区分开，否则调用方只会写"超时"，
        // 把真正的失败原因埋掉。
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "深度扫描任务未正常结束");
            None
        }
        Err(_) => None,
    }
}

/// 全局设置里显式指定的默认 Java 路径；空或文件已不存在时视为未设置。
pub(crate) fn default_java_path() -> Option<String> {
    let settings = crate::settings::load_settings();
    let path = settings.default_java_path.trim();
    if path.is_empty() {
        return None;
    }
    let exe = resolve_java_executable(path)?;
    Path::new(&exe).is_file().then_some(exe)
}

/// 默认 Java 路径在满足实例所需大版本时生效；不兼容时返回 None 回落到自动选择。
pub(crate) fn default_java_path_for(core: &Arc<GameCore>, required: i32) -> Option<String> {
    let path = default_java_path()?;
    let major = core
        .java_provider()
        .java_major_from_path(Path::new(&path))?;
    let matches = if required == 8 {
        major == 8
    } else {
        major >= required
    };
    matches.then_some(path)
}

/// 安装链路兜底：本机没有满足要求的 Java 时自动下载并注册，返回注册后的 java 路径。
///
/// 复用 `/java/download/start` 的同一管线（解析 → 下载 → 解压 → add_custom），
/// 不走任务状态表：安装成败只看返回值。`required_major` 对应的包不存在时
/// （Adoptium 不保证每个大版本都有）按固定档位里更大的版本依次尝试。
///
/// 来源按 Adoptium → Zulu 依次尝试：Adoptium 包托管在 GitHub releases，
/// 部分网络下 GitHub 被中间人劫持（TLS 校验失败）而 Zulu CDN 可用。
pub(crate) async fn download_java_runtime(
    core: &Arc<GameCore>,
    manager: Arc<DownloadManager>,
    required_major: i32,
) -> Result<String, String> {
    let Some(architecture) = host_architecture() else {
        return Err(format!(
            "当前 CPU 架构（{}）没有可用的 Java 下载包",
            std::env::consts::ARCH
        ));
    };
    let store = JavaRuntimeStore::new(core.clone());
    let snapshot = crate::state::DownloadManagerSnapshot {
        manager,
        generation: crate::state::download_manager_generation()
            .load(std::sync::atomic::Ordering::SeqCst),
    };
    let service = JavaDownloadService::new(
        core.clone(),
        store,
        Arc::new(ArcSwap::from(Arc::new(snapshot))),
    );

    // 各来源的错误都保留：只留最后一条会把 Adoptium 的 TLS 失败盖掉，
    // 用户只看到 Zulu 的镜像问题就判断不出根因。
    let vendors: &[&str] = if cfg!(target_os = "freebsd") {
        &["freebsd-pkg"]
    } else {
        &["temurin", "zulu"]
    };
    let mut errors: Vec<String> = Vec::new();
    for vendor in vendors {
        let request = match resolve_java_package(core, vendor, required_major, architecture).await {
            Ok(Some(request)) => request,
            Ok(None) => {
                errors.push(format!(
                    "{vendor}: 未找到 Java {required_major} 或更高版本的下载包"
                ));
                continue;
            }
            Err(error) => {
                errors.push(format!("{vendor}: {}", error.message));
                continue;
            }
        };
        match service.download_blocking(request).await {
            Ok(path) => return Ok(path),
            Err(e) => errors.push(format!("{vendor}: {e}")),
        }
    }
    Err(errors.join("; "))
}

fn java_candidate_error_is_fatal(vendor: &str, error: &ApiError) -> bool {
    vendor == FREEBSD_JAVA_VENDOR && error.code != "JAVA_DOWNLOAD_PACKAGE_NOT_FOUND"
}

/// 解析指定来源下可用的下载请求（大版本按候选顺序降级）。
async fn resolve_java_package(
    core: &Arc<GameCore>,
    vendor: &str,
    required_major: i32,
    architecture: &str,
) -> ApiResult<Option<JavaDownloadStartRequest>> {
    let candidates = if vendor == FREEBSD_JAVA_VENDOR {
        freebsd_java_download_candidates(required_major)
    } else {
        java_download_candidates(required_major)
    };
    for version in candidates {
        let request = JavaDownloadStartRequest {
            vendor: vendor.to_string(),
            version,
            platform: host_platform(),
            architecture: architecture.to_string(),
        };
        match resolve_package(core, &request).await {
            Ok(_) => return Ok(Some(request)),
            Err(error) if java_candidate_error_is_fatal(vendor, &error) => return Err(error),
            Err(_) => {}
        }
    }
    Ok(None)
}

/// 下载候选大版本：所需版本优先，其后是更大的固定档位。
///
/// Java 8 必须精确 8（与推荐器一致），下更大的版本反而装不上，故不降级。
fn java_download_candidates(required_major: i32) -> Vec<i32> {
    if required_major == 8 {
        return vec![8];
    }
    let mut versions = vec![required_major];
    versions.extend(
        [11, 17, 21, 25, 26]
            .into_iter()
            .filter(|v| *v > required_major),
    );
    versions
}

fn freebsd_java_download_candidates(required_major: i32) -> Vec<i32> {
    if required_major == 8 {
        return vec![8];
    }
    let mut versions = vec![required_major];
    versions.extend(
        [11, 17, 21, 25, 27]
            .into_iter()
            .filter(|v| *v > required_major),
    );
    versions
}

/// `JavaRuntimeDto` → `JavaResult`（`From<JavaResult> for JavaRuntimeDto` 的逆变换）。
fn dto_to_result(dto: JavaRuntimeDto) -> Option<JavaResult> {
    Some(JavaResult {
        path: dto.path,
        major_version: dto.major_version,
        version: dto.version,
        state: match dto.state.as_str() {
            "Valid" => JavaState::Valid,
            "InvalidPath" => JavaState::InvalidPath,
            "MissingReleaseFile" => JavaState::MissingReleaseFile,
            "CorruptedReleaseFile" => JavaState::CorruptedReleaseFile,
            _ => JavaState::UnknownError,
        },
        arch: dto.arch,
        r#type: match dto.r#type.as_str() {
            "JDK" => JavaType::JDK,
            "JRE" => JavaType::JRE,
            _ => JavaType::Unknown,
        },
        discovered_by: dto.discovered_by.unwrap_or_default(),
        name: dto.name,
    })
}

/// 进程级单例（OnceLock）：Java 状态在首次 handler 触发时按 `SharedState.core` 惰性组装。
static JAVA_STATE: OnceLock<Arc<JavaStateData>> = OnceLock::new();

fn java_data(shared: &SharedState) -> Arc<JavaStateData> {
    JAVA_STATE
        .get_or_init(|| {
            let core = shared.core.clone();
            let store = JavaRuntimeStore::new(core.clone());
            Arc::new(JavaStateData {
                core: core.clone(),
                store: store.clone(),
                download: JavaDownloadService::new(core, store, shared.download_manager.clone()),
            })
        })
        .clone()
}

/// 自定义 Java 运行时持久化（对应 Services/JavaRuntimeStore.cs）。
///
/// 落盘路径：`{BaseDir}/QML/java-runtimes.json`，内容为路径列表。
/// 线程安全：文件读写用互斥锁保护；异步 search 在校验时于锁外执行。
struct JavaRuntimeStore {
    core: Arc<GameCore>,
    file_path: PathBuf,
    file_lock: Mutex<()>,
}

/// 扫描结果缓存。深扫（全盘 BFS）只在用户点「深度扫描」时跑；启动/安装没有扫描
/// 预算，只能 Quick 扫一遍固定路径。把扫描结果落盘后，启动链路读列表就能看到
/// 深扫找到的运行时，不必再为了它们扫一次盘。
const SCAN_CACHE_FILE: &str = "java-scan-cache.json";

/// 缓存条目上限：全盘扫描可能扫出 IDE/Gradle 自带的一堆 JDK，没必要全留着。
const SCAN_CACHE_LIMIT: usize = 64;

impl JavaRuntimeStore {
    fn new(core: Arc<GameCore>) -> Arc<Self> {
        let data_dir = table_base_dir();
        let _ = std::fs::create_dir_all(&data_dir);
        let file_path = data_dir.join("java-runtimes.json");
        Arc::new(Self {
            core,
            file_path,
            file_lock: Mutex::new(()),
        })
    }

    fn load_entries(&self) -> Vec<StoredJavaRuntime> {
        let _guard = self.file_lock.lock().unwrap();
        if !self.file_path.exists() {
            return Vec::new();
        }
        match std::fs::read_to_string(&self.file_path) {
            Ok(json) => match serde_json::from_str::<Vec<StoredJavaRuntime>>(&json) {
                Ok(entries) => entries
                    .into_iter()
                    .filter(|e| !e.path.trim().is_empty())
                    .map(|e| StoredJavaRuntime {
                        path: full_path(e.path.trim()),
                    })
                    .fold(Vec::new(), |mut acc, e| {
                        if !acc.iter().any(|x| path_eq(&x.path, &e.path)) {
                            acc.push(e);
                        }
                        acc
                    }),
                Err(_) => Vec::new(),
            },
            Err(_) => Vec::new(),
        }
    }

    fn save_entries(&self, entries: &[StoredJavaRuntime]) {
        let _guard = self.file_lock.lock().unwrap();
        if let Some(parent) = self.file_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string(entries).unwrap_or_else(|_| "[]".to_string());
        let _ = std::fs::write(&self.file_path, json);
    }

    /// 校验并返回全部已存自定义运行时（对应 GetCustomAsync，DiscoveredBy="Custom"）。
    async fn get_custom(&self) -> Vec<JavaRuntimeDto> {
        let entries = self.load_entries();
        let mut results = Vec::new();
        for entry in entries {
            if let Some(runtime) = self.validate_path(&entry.path).await {
                results.push(with_discovered_by(runtime, "Custom"));
            }
        }
        results
    }

    /// 添加自定义运行时（对应 AddCustomAsync）。
    async fn add_custom(&self, path: String) -> ApiResult<JavaRuntimeDto> {
        let normalized = full_path(path.trim());
        let runtime = self.validate_path(&normalized).await.ok_or_else(|| {
            ApiError::not_found("JAVA_RUNTIME_NOT_FOUND", "无法识别该路径下的 Java 运行时")
        })?;

        let mut entries = self.load_entries();
        if !entries.iter().any(|e| path_eq(&e.path, &normalized)) {
            entries.push(StoredJavaRuntime { path: normalized });
            self.save_entries(&entries);
        }
        Ok(with_discovered_by(runtime, "Custom"))
    }

    /// 移除自定义运行时（对应 RemoveCustomAsync）。
    async fn remove_custom(&self, path: String) {
        let normalized = full_path(path.trim());
        let mut entries = self.load_entries();
        let before = entries.len();
        entries.retain(|e| !path_eq(&e.path, &normalized));
        if entries.len() != before {
            self.save_entries(&entries);
        }
    }

    /// 扫描 + 下载目录 + 自定义合并（对应 GetMergedAsync）。
    async fn get_merged(&self, options: &JavaSearchOptions) -> Vec<JavaRuntimeDto> {
        let scanned = self.search_provider(options).await;
        let mut merged: HashMap<String, JavaRuntimeDto> = HashMap::new();
        for r in scanned {
            merged.insert(full_path(&r.path), JavaRuntimeDto::from(r));
        }
        for r in self.scan_java_download_dir().await {
            merged.entry(full_path(&r.path)).or_insert(r);
        }
        // 用户显式扫描过的结果（含深扫）。启动/安装没有扫描预算，靠这份缓存复用，
        // 不再为了一个已经扫描过的 Java 重新扫盘。条目在读取时重新探测，坏运行时不会入选。
        for r in self.load_scan_cache().await {
            merged.entry(full_path(&r.path)).or_insert(r);
        }
        for r in self.get_custom().await {
            merged.insert(full_path(&r.path), r);
        }
        merged.into_values().collect()
    }

    /// 扫描并写入扫描缓存：`/java/search` 与安装链路深扫共用，保证每个扫描入口
    /// 的结果都能被后续 `/java/list`、启动选择看到（issue #522）。
    async fn search_and_cache(
        &self,
        options: &JavaSearchOptions,
    ) -> Result<Vec<JavaRuntimeDto>, qomicex_core::error::Error> {
        let results = self.core.java_provider().search(options).await?;
        // 合并启动器自带的下载目录（C# 原版只有 /list 合并；前端扫描走 /search，
        // 不加则下载安装的 Java 永远不出现在扫描结果，见 javaStore.scanRuntimes）
        let mut merged: HashMap<String, JavaRuntimeDto> = HashMap::new();
        for r in results {
            merged.insert(full_path(&r.path), JavaRuntimeDto::from(r));
        }
        for r in self.scan_java_download_dir().await {
            merged.entry(full_path(&r.path)).or_insert(r);
        }
        let list: Vec<JavaRuntimeDto> = merged.into_values().collect();
        self.save_scan_cache(&list, options.mode);
        Ok(list)
    }

    /// 扫描缓存与 `java-runtimes.json` 同目录。
    fn scan_cache_path(&self) -> PathBuf {
        self.file_path.with_file_name(SCAN_CACHE_FILE)
    }

    /// 读原始缓存条目（不做探测）。合并写回时用它：写锁内不能跑子进程。
    fn read_scan_cache_raw(&self) -> Vec<JavaRuntimeDto> {
        let Ok(json) = std::fs::read_to_string(self.scan_cache_path()) else {
            return Vec::new();
        };
        serde_json::from_str::<Vec<JavaRuntimeDto>>(&json).unwrap_or_default()
    }

    /// 缓存里真正可用的运行时。路径存在 + `release` 大版本没漂移只是廉价过滤，
    /// 文件在但 JRE 损坏只有探测才能发现——否则启动会选中一个跑不起来的 Java。
    async fn load_scan_cache(&self) -> Vec<JavaRuntimeDto> {
        let mut out = Vec::new();
        for entry in
            usable_scan_cache_entries(self.core.java_provider(), self.read_scan_cache_raw())
        {
            if let Some(rt) = self.validate_path(&entry.path).await {
                if rt.state == "Valid" {
                    out.push(with_discovered_by(rt, "ScanCache"));
                }
            }
        }
        out
    }

    /// 写扫描缓存：Deep 是全盘结果，整体替换（卸载的 Java 不会再被推荐，#436）；
    /// Quick 只覆盖本次碰到的路径，不抹掉之前深扫的结果。
    ///
    /// 与自定义列表共用 `file_lock`：并发扫描是读-改-写，不串行会互相覆盖。
    /// 写临时文件再 rename，避免读取方看到半份 JSON。
    fn save_scan_cache(&self, scanned: &[JavaRuntimeDto], mode: JavaSearchMode) {
        let _guard = self.file_lock.lock().unwrap();
        let mut merged = if mode == JavaSearchMode::Deep {
            Vec::new()
        } else {
            self.read_scan_cache_raw()
        };
        for r in scanned {
            // 本次扫描把该路径判成不可用的：旧缓存条目必须一并失效，
            // 否则它仍会以 Valid 出现在启动列表里
            merged.retain(|e| !path_eq(&e.path, &r.path));
            if r.state == "Valid" {
                merged.insert(0, r.clone());
            }
        }
        merged.truncate(SCAN_CACHE_LIMIT);
        let Ok(json) = serde_json::to_string(&merged) else {
            return;
        };
        let path = self.scan_cache_path();
        let tmp = path.with_extension("json.tmp");
        if let Err(e) = std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, &path)) {
            let _ = std::fs::remove_file(&tmp);
            // 缓存写不进去不影响本次扫描结果，但下次启动会看不到，必须留痕
            tracing::warn!(error = %e, "Java 扫描缓存写入失败");
        }
    }

    /// 扫描下载目录下的已装运行时（对应 ScanJavaDownloadDirAsync，DiscoveredBy="DownloadDir"）。
    async fn scan_java_download_dir(&self) -> Vec<JavaRuntimeDto> {
        let dir = java_download_dir();
        if !dir.exists() {
            return Vec::new();
        }
        let java_name: &str = if cfg!(windows) { "java.exe" } else { "java" };
        let mut results = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let mut found = Vec::new();
        collect_files_recursive(&dir, 0, false, &mut found);
        for file in found {
            let is_java_exe = file
                .file_name()
                .map(|n| n.to_string_lossy().as_ref() == java_name)
                .unwrap_or(false);
            if !is_java_exe {
                continue;
            }
            let Some(java_home) = file.parent().and_then(|b| b.parent()) else {
                continue;
            };
            if java_home.as_os_str().is_empty() {
                continue;
            }
            let home = java_home.to_path_buf();
            match tokio::task::spawn_blocking(move || normalize_android_jre_layout(&home)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    tracing::warn!(path = %java_home.display(), error = %error, "JRE 准备失败");
                }
                Err(error) => {
                    tracing::warn!(path = %java_home.display(), error = %error, "JRE 准备任务失败");
                }
            }
            let options = JavaSearchOptions {
                mode: JavaSearchMode::Custom,
                custom_root_path: Some(java_home.to_string_lossy().into_owned()),
                scan_hidden_folders: true,
                max_depth: 5,
                max_results: 50,
                ..Default::default()
            };
            for r in self.search_provider(&options).await {
                if !seen.iter().any(|p| path_eq(p, &r.path)) {
                    seen.push(r.path.clone());
                    results.push(with_discovered_by(JavaRuntimeDto::from(r), "DownloadDir"));
                }
            }
        }
        results
    }

    /// 校验单一路径（对应 ValidatePathAsync，Custom 模式 root=父父目录）。
    ///
    /// 兼容目录输入：传入 java 安装根目录（如 `...\jre-legacy` 或
    /// `...\.minecraft\runtime\java-runtime-alpha`）时自动定位 `bin/java(.exe)`
    /// 再校验（C# 原版仅支持 exe 文件路径；目录输入在手动添加场景常见）。
    async fn validate_path(&self, java_path: &str) -> Option<JavaRuntimeDto> {
        let java_path = full_path(java_path);
        let java_path = resolve_java_executable(&java_path)?;
        let java_home = Path::new(&java_path)
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.to_string_lossy().into_owned())?;
        if java_home.is_empty() {
            return None;
        }
        let options = JavaSearchOptions {
            mode: JavaSearchMode::Custom,
            custom_root_path: Some(java_home),
            scan_hidden_folders: true,
            max_depth: 2,
            max_results: 20,
            ..Default::default()
        };
        let results = self.search_provider(&options).await;
        results
            .into_iter()
            .map(JavaRuntimeDto::from)
            .find(|r| path_eq(&full_path(&r.path), &java_path))
    }

    /// 调用核心 JavaProvider.search，失败返回空（对应 C# `catch {}` 语义）。
    async fn search_provider(&self, options: &JavaSearchOptions) -> Vec<JavaResult> {
        let provider = self.core.java_provider();
        match provider.search(options).await {
            Ok(r) => r,
            Err(e) => {
                log_download_dir_error(&format!("Java search failed: {e}"));
                Vec::new()
            }
        }
    }
}

/// Java 下载服务（对应 Services/JavaDownloadService.cs）。
///
/// 任务状态为内存字典；落盘目录 `{BaseDir}/QML/Runtime/Java`。
/// 真实管线：queued → resolving → downloading（共享 `DownloadManager`，
/// 暂停/取消/进度与下载中心同一通道）→ extracting → registering
/// （自动写入自定义运行时列表）→ completed。
struct JavaDownloadService {
    core: Arc<GameCore>,
    store: Arc<JavaRuntimeStore>,
    /// 共享的下载管理器快照句柄：**每次使用现取**，不能在构造时抓快照。
    /// `PUT /settings` 会热替换管理器（代理 / HTTP3 / 线程数 / 超时），抓快照会让
    /// Java 下载永久沿用旧设置（#228）。
    manager: Arc<ArcSwap<crate::state::DownloadManagerSnapshot>>,
    tasks: Mutex<HashMap<String, JavaDownloadTaskState>>,
}

impl JavaDownloadService {
    fn new(
        core: Arc<GameCore>,
        store: Arc<JavaRuntimeStore>,
        manager: Arc<ArcSwap<crate::state::DownloadManagerSnapshot>>,
    ) -> Arc<Self> {
        Arc::new(Self {
            core,
            store,
            manager,
            tasks: Mutex::new(HashMap::new()),
        })
    }

    /// 当前生效的下载管理器（热替换后自动跟随）。
    fn manager(&self) -> Arc<DownloadManager> {
        self.manager.load_full().manager.clone()
    }

    fn get_catalog(&self) -> JavaDownloadCatalogResponse {
        if cfg!(target_os = "android") {
            // Android 没有 Adoptium/Zulu 构建，运行时由 Qomicex.Libraries 分发。
            return JavaDownloadCatalogResponse {
                vendors: vec![JavaDownloadVendorInfo {
                    id: "qomicex".into(),
                    name: "Qomicex Android JRE".into(),
                    platforms: vec!["android".into()],
                    architectures: host_architecture()
                        .map(|arch| vec![arch.to_string()])
                        .unwrap_or_default(),
                    versions: vec![8, 17, 21, 25],
                    is_recommended: Some(true),
                }],
            };
        }
        if cfg!(target_os = "freebsd") {
            return JavaDownloadCatalogResponse {
                vendors: vec![JavaDownloadVendorInfo {
                    id: FREEBSD_JAVA_VENDOR.into(),
                    name: "FreeBSD OpenJDK".into(),
                    platforms: vec![host_platform()],
                    architectures: freebsd_architectures(),
                    versions: FREEBSD_JAVA_VERSIONS.to_vec(),
                    is_recommended: Some(true),
                }],
            };
        }
        let host = host_platform();
        JavaDownloadCatalogResponse {
            vendors: vec![
                JavaDownloadVendorInfo {
                    id: "temurin".into(),
                    name: "Temurin".into(),
                    platforms: vec![host.clone()],
                    architectures: host_first_architectures(),
                    versions: vec![8, 11, 17, 21, 25, 26],
                    is_recommended: Some(true),
                },
                JavaDownloadVendorInfo {
                    id: "zulu".into(),
                    name: "Zulu".into(),
                    platforms: vec![host],
                    architectures: host_first_architectures(),
                    versions: vec![8, 11, 17, 21, 25, 26],
                    is_recommended: None,
                },
            ],
        }
    }

    async fn start(
        self: &Arc<Self>,
        request: JavaDownloadStartRequest,
    ) -> ApiResult<JavaDownloadStartResponse> {
        let host = host_platform();
        if !request.platform.eq_ignore_ascii_case(&host) {
            return Err(ApiError::bad_request(
                "JAVA_DOWNLOAD_PLATFORM_NOT_SUPPORTED",
                "首版仅支持下载当前宿主平台的 Java 包",
            ));
        }

        let (task_id, target_dir) = self.insert_task(&request);

        let this = self.clone();
        let spawn_task_id = task_id.clone();
        tokio::spawn(async move {
            this.run_task(spawn_task_id, request).await;
        });

        Ok(JavaDownloadStartResponse {
            task_id,
            status: "queued".to_string(),
            target_dir,
        })
    }

    /// 登记任务并返回 `(task_id, target_dir)`（`start` 与安装链路兜底共用）。
    fn insert_task(&self, request: &JavaDownloadStartRequest) -> (String, String) {
        let task_id = new_task_id();
        let target_dir = java_download_dir()
            .join(&request.vendor)
            .join(request.version.to_string())
            .join(format!("{}-{}", request.platform, request.architecture))
            .to_string_lossy()
            .into_owned();

        self.tasks.lock().unwrap().insert(
            task_id.clone(),
            JavaDownloadTaskState {
                task_id: task_id.clone(),
                status: "queued".into(),
                target_dir: target_dir.clone(),
                ..Default::default()
            },
        );
        (task_id, target_dir)
    }

    /// 同步下载并注册：复用任务状态机并等待完成，返回注册后的 java 可执行文件路径。
    ///
    /// shortcut: 安装取消不会中断该下载（几十 MB，注册后对后续启动仍有价值），
    /// 需要联动取消时把 `InstallHandle` 传进来。
    async fn download_blocking(
        self: &Arc<Self>,
        request: JavaDownloadStartRequest,
    ) -> Result<String, String> {
        let (task_id, target_dir) = self.insert_task(&request);
        let mut tmp_dir = None;
        let result = self.run_task_inner(&task_id, request, &mut tmp_dir).await;
        if let Some(dir) = tmp_dir {
            let _ = std::fs::remove_dir_all(&dir);
        }
        match result {
            Ok(TaskExit::Done) => find_java_executable(Path::new(&target_dir))
                .ok_or_else(|| "解压后未找到 Java 可执行文件".to_string()),
            Ok(TaskExit::Cancelled) => Err("Java 下载已取消".to_string()),
            Err(message) => Err(message),
        }
    }

    /// 后台任务状态机（对应 C# RunTaskAsync）。
    async fn run_task(self: Arc<Self>, task_id: String, request: JavaDownloadStartRequest) {
        let mut tmp_dir: Option<PathBuf> = None;
        let result = self.run_task_inner(&task_id, request, &mut tmp_dir).await;
        match result {
            Ok(TaskExit::Done) => {}
            Ok(TaskExit::Cancelled) => {
                // 外部 cancel 已置状态，保留不动（防止 extracting 阶段被覆盖）。
            }
            Err(message) => {
                self.update_task(&task_id, |t| {
                    t.status = "failed".into();
                    t.error = Some(message);
                    t.speed = 0.0;
                });
            }
        }
        if let Some(dir) = tmp_dir {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    async fn run_task_inner(
        &self,
        task_id: &str,
        request: JavaDownloadStartRequest,
        tmp_dir: &mut Option<PathBuf>,
    ) -> Result<TaskExit, String> {
        if self.is_cancelled(task_id) {
            return Ok(TaskExit::Cancelled);
        }

        self.set_status(task_id, "resolving");
        let package = resolve_package(&self.core, &request)
            .await
            .map_err(|e| e.message)?;
        if self.is_cancelled(task_id) {
            return Ok(TaskExit::Cancelled);
        }
        self.update_task(task_id, |t| {
            t.file_name = package
                .parts
                .iter()
                .map(|part| part.file_name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            t.download_url = package
                .parts
                .first()
                .map(|part| part.url.clone())
                .unwrap_or_default();
        });

        self.set_status(task_id, "downloading");
        let tmp = java_download_dir().join(".tmp").join(task_id);
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        *tmp_dir = Some(tmp.clone());

        // subscribe 与 add 必须落在**同一个**管理器实例上，否则收不到该任务的
        // 事件；这里现取一次，热替换后新发起的任务即用新管理器。
        let mgr = self.manager();
        let mut rx = mgr.subscribe();
        let part_count = package.parts.len() as f64;
        let mut archives: Vec<(PathBuf, String)> = Vec::with_capacity(package.parts.len());

        for (index, part) in package.parts.iter().enumerate() {
            if self.is_cancelled(task_id) {
                return Ok(TaskExit::Cancelled);
            }
            if !self.wait_while_paused(task_id).await {
                return Ok(TaskExit::Cancelled);
            }
            let archive_path = tmp.join(&part.file_name);
            let dl_id = mgr.add(DownloadTask::new(part.url.clone(), archive_path.clone()));
            // 记下提交时用的管理器：后续 cancel/pause/resume 必须作用于它（#228 评审）。
            self.update_task(task_id, |t| {
                t.dl_task_id = Some(dl_id);
                t.manager = Some(mgr.clone());
            });

            loop {
                match rx.recv().await {
                    Ok(DownloadEvent::Progress {
                        id,
                        downloaded,
                        total,
                        speed_bps,
                        ..
                    }) if id == dl_id => {
                        let base = index as f64;
                        self.update_task(task_id, |t| {
                            let part_progress = if total > 0 {
                                downloaded as f64 / total as f64
                            } else {
                                0.0
                            };
                            t.progress = ((base + part_progress) / part_count) * 100.0;
                            t.speed = speed_bps as f64;
                        });
                    }
                    Ok(DownloadEvent::StateChanged { id, state, detail }) if id == dl_id => {
                        match state {
                            TaskState::Completed => break,
                            TaskState::Failed => {
                                return Err(detail.unwrap_or_else(|| "下载失败".into()))
                            }
                            TaskState::Cancelled => return Ok(TaskExit::Cancelled),
                            TaskState::Paused => {
                                self.update_task(task_id, |t| t.speed = 0.0);
                            }
                            TaskState::Queued | TaskState::Downloading => {}
                        }
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return Err("下载通道已关闭".into()),
                }
            }

            if let Some(expected) = &part.sha1 {
                let actual = sha1_file_hex(&archive_path)?;
                if !actual.eq_ignore_ascii_case(expected) {
                    return Err(format!("{} SHA1 校验失败", part.file_name));
                }
            }
            archives.push((archive_path, part.file_name.clone()));
        }
        if self.is_cancelled(task_id) {
            return Ok(TaskExit::Cancelled);
        }
        self.update_task(task_id, |t| {
            t.progress = 100.0;
            t.speed = 0.0;
        });

        self.set_status(task_id, "extracting");
        let target_dir = self.target_dir_of(task_id).unwrap_or_default();
        for (archive_path, file_name) in &archives {
            extract_archive(archive_path, &PathBuf::from(&target_dir), file_name)?;
        }
        let prepare_dir = PathBuf::from(&target_dir);
        tokio::task::spawn_blocking(move || normalize_android_jre_layout(&prepare_dir))
            .await
            .map_err(|error| format!("JRE 准备任务失败：{error}"))??;
        if self.is_cancelled(task_id) {
            return Ok(TaskExit::Cancelled);
        }

        self.set_status(task_id, "registering");
        let java_exe = find_java_executable(Path::new(&target_dir))
            .ok_or_else(|| "解压后未找到 Java 可执行文件".to_string())?;
        self.store
            .add_custom(java_exe)
            .await
            .map_err(|e| e.message)?;

        self.update_task(task_id, |t| {
            t.progress = 100.0;
            t.speed = 0.0;
        });
        self.set_status(task_id, "completed");
        Ok(TaskExit::Done)
    }

    fn get_progress(&self, task_id: &str) -> Option<JavaDownloadProgressResponse> {
        let guard = self.tasks.lock().unwrap();
        guard.get(task_id).map(|t| t.progress_response())
    }

    async fn cancel(&self, task_id: &str) -> bool {
        let (dl_id, mgr) = {
            let mut guard = self.tasks.lock().unwrap();
            let Some(t) = guard.get_mut(task_id) else {
                return false;
            };
            t.status = "cancelled".to_string();
            t.speed = 0.0;
            (t.dl_task_id, t.manager.clone())
        };
        if let (Some(id), Some(mgr)) = (dl_id, mgr) {
            // 用提交该任务的管理器，而不是当前管理器（热替换后两者可能不同）
            let _ = mgr.cancel(id).await;
        }
        true
    }

    async fn pause(&self, task_id: &str) -> bool {
        let (dl_id, mgr) = {
            let mut guard = self.tasks.lock().unwrap();
            let Some(t) = guard.get_mut(task_id) else {
                return false;
            };
            if t.status != "downloading" {
                return false;
            }
            t.status = "paused".to_string();
            (t.dl_task_id, t.manager.clone())
        };
        if let (Some(id), Some(mgr)) = (dl_id, mgr) {
            if let Err(e) = mgr.pause(id).await {
                eprintln!("[JavaDownloadService] pause failed: {e}");
            }
        }
        true
    }

    async fn resume(&self, task_id: &str) -> bool {
        let (dl_id, mgr) = {
            let mut guard = self.tasks.lock().unwrap();
            let Some(t) = guard.get_mut(task_id) else {
                return false;
            };
            if t.status != "paused" {
                return false;
            }
            t.status = "downloading".to_string();
            (t.dl_task_id, t.manager.clone())
        };
        if let (Some(id), Some(mgr)) = (dl_id, mgr) {
            if let Err(e) = mgr.resume(id).await {
                eprintln!("[JavaDownloadService] resume failed: {e}");
            }
        }
        true
    }

    /// 分片之间：暂停则阻塞等待恢复，取消返回 false（避免暂停后仍提交下一片）。
    async fn wait_while_paused(&self, task_id: &str) -> bool {
        loop {
            let status = self
                .tasks
                .lock()
                .unwrap()
                .get(task_id)
                .map(|task| task.status.clone());
            match status.as_deref() {
                Some("paused") => {
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
                Some("cancelled") => return false,
                _ => return true,
            }
        }
    }

    fn get_all_active(&self) -> Vec<JavaDownloadProgressResponse> {
        let guard = self.tasks.lock().unwrap();
        guard
            .values()
            .filter(|t| {
                matches!(
                    t.status.as_str(),
                    "queued"
                        | "resolving"
                        | "downloading"
                        | "paused"
                        | "extracting"
                        | "registering"
                )
            })
            .map(|t| t.progress_response())
            .collect()
    }

    /// 全部任务（含终态），供 `/progress/stream` 推送，前端才能收到 completed。
    fn get_all(&self) -> Vec<JavaDownloadProgressResponse> {
        let guard = self.tasks.lock().unwrap();
        guard.values().map(|t| t.progress_response()).collect()
    }

    // ---------------- 内部 ----------------

    fn set_status(&self, task_id: &str, status: &str) {
        self.update_task(task_id, |t| t.status = status.to_string());
    }

    fn update_task(&self, task_id: &str, f: impl FnOnce(&mut JavaDownloadTaskState)) {
        if let Ok(mut guard) = self.tasks.lock() {
            if let Some(t) = guard.get_mut(task_id) {
                f(t);
            }
        }
    }

    fn is_cancelled(&self, task_id: &str) -> bool {
        self.tasks
            .lock()
            .map(|g| {
                g.get(task_id)
                    .map(|t| t.status == "cancelled")
                    .unwrap_or(false)
            })
            .unwrap_or(false)
    }

    fn target_dir_of(&self, task_id: &str) -> Option<String> {
        self.tasks
            .lock()
            .map(|g| g.get(task_id).map(|t| t.target_dir.clone()))
            .unwrap_or(None)
    }
}

enum TaskExit {
    Done,
    Cancelled,
}

/// 任务内部状态（对应 C# JavaDownloadTaskState）。
#[derive(Default)]
struct JavaDownloadTaskState {
    task_id: String,
    status: String,
    progress: f64,
    speed: f64,
    file_name: String,
    target_dir: String,
    error: Option<String>,
    #[allow(dead_code)]
    download_url: String,
    dl_task_id: Option<u64>,
    /// 提交本任务的下载管理器。
    ///
    /// 必须记住**提交时**那个实例：`dl_task_id` 只在该管理器内有意义，热替换后
    /// 现取当前管理器会让 cancel/pause/resume 作用到错误实例上（操作失败或无法
    /// 控制原任务，而端点仍返回 true）。
    manager: Option<Arc<DownloadManager>>,
}

impl JavaDownloadTaskState {
    fn progress_response(&self) -> JavaDownloadProgressResponse {
        JavaDownloadProgressResponse {
            task_id: self.task_id.clone(),
            status: self.status.clone(),
            progress: self.progress,
            speed: self.speed,
            file_name: self.file_name.clone(),
            target_dir: self.target_dir.clone(),
            error: self.error.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/java/search", get(search))
        .route(
            "/java/custom",
            get(get_custom).post(add_custom).delete(remove_custom),
        )
        .route("/java/list", get(list))
        .route("/java/validate", post(validate))
        .route("/java/requirement", get(requirement))
        .route("/java/recommended", post(recommended))
        .route("/java/download/catalog", get(download_catalog))
        .route("/java/download/start", post(download_start))
        .route("/java/download/progress/{taskId}", get(download_progress))
        .route("/java/download/{taskId}", delete(download_cancel))
        .route("/java/download/{taskId}/pause", post(download_pause))
        .route("/java/download/{taskId}/resume", post(download_resume))
        .route("/java/download/active", get(download_active))
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

async fn search(
    State(s): State<SharedState>,
    Query(q): Query<ModeQuery>,
) -> ApiResult<Json<Vec<JavaRuntimeDto>>> {
    let mode = parse_search_mode(q.mode.as_deref())?;
    let options = JavaSearchOptions {
        mode,
        ..Default::default()
    };
    let list = java_data(&s)
        .store
        .search_and_cache(&options)
        .await
        .map_err(map_core_error)?;
    Ok(Json(list))
}

async fn get_custom(State(s): State<SharedState>) -> ApiResult<Json<Vec<JavaRuntimeDto>>> {
    Ok(Json(java_data(&s).store.get_custom().await))
}

async fn add_custom(
    State(s): State<SharedState>,
    Json(req): Json<JavaPathRequest>,
) -> ApiResult<Json<JavaRuntimeDto>> {
    Ok(Json(java_data(&s).store.add_custom(req.path).await?))
}

async fn remove_custom(
    State(s): State<SharedState>,
    Json(req): Json<JavaPathRequest>,
) -> ApiResult<StatusCode> {
    java_data(&s).store.remove_custom(req.path).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn list(
    State(s): State<SharedState>,
    Query(q): Query<ModeQuery>,
) -> ApiResult<Json<Vec<JavaRuntimeDto>>> {
    let mode = parse_search_mode(q.mode.as_deref())?;
    let options = JavaSearchOptions {
        mode,
        ..Default::default()
    };
    Ok(Json(java_data(&s).store.get_merged(&options).await))
}

async fn validate(
    State(s): State<SharedState>,
    Json(req): Json<JavaPathRequest>,
) -> ApiResult<Json<JavaRuntimeDto>> {
    let java_path = full_path(&req.path);
    let Some(java_home) = Path::new(&java_path).parent().and_then(|p| p.parent()) else {
        return Err(ApiError::not_found(
            "JAVA_RUNTIME_NOT_FOUND",
            "无法识别该路径下的 Java 运行时",
        ));
    };
    if java_home.as_os_str().is_empty() {
        return Err(ApiError::not_found(
            "JAVA_RUNTIME_NOT_FOUND",
            "无法识别该路径下的 Java 运行时",
        ));
    }

    let options = JavaSearchOptions {
        mode: JavaSearchMode::Custom,
        custom_root_path: Some(java_home.to_string_lossy().into_owned()),
        scan_hidden_folders: true,
        max_depth: 2,
        max_results: 20,
        ..Default::default()
    };
    let results = java_data(&s)
        .core
        .java_provider()
        .search(&options)
        .await
        .map_err(map_core_error)?;
    let match_path = full_path(&java_path);
    let runtime = results
        .into_iter()
        .find(|r| path_eq(&full_path(&r.path), &match_path))
        .ok_or_else(|| {
            ApiError::not_found("JAVA_RUNTIME_NOT_FOUND", "无法识别该路径下的 Java 运行时")
        })?;
    Ok(Json(JavaRuntimeDto::from(runtime)))
}

async fn requirement(
    Query(q): Query<RequirementQuery>,
) -> ApiResult<Json<JavaRequirementResponse>> {
    let path = Path::new(&q.game_dir)
        .join("versions")
        .join(&q.version)
        .join(format!("{}.json", q.version));
    let required = get_required_java_version(&path)?;
    // 与启动链路 resolve_java_path 一致：应用 Cleanroom/Babric 加载器加成，
    // 否则前端预检会误判（如 cleanroom 0.5+ 实际需要 Java 25）。
    let loader = instance_loader(&q.game_dir, &q.version).unwrap_or_default();
    let required = apply_loader_java_requirement(&loader, &q.version, required);
    Ok(Json(JavaRequirementResponse {
        required_major_version: required,
    }))
}

async fn recommended(
    State(s): State<SharedState>,
    Json(req): Json<JavaRecommendRequest>,
) -> ApiResult<Json<JavaRuntimeDto>> {
    let search_options = JavaSearchOptions {
        mode: JavaSearchMode::Quick,
        ..Default::default()
    };
    let java_list = java_data(&s)
        .core
        .java_provider()
        .search(&search_options)
        .await
        .map_err(map_core_error)?;

    let require_java = minecraft_to_java_version(&req.minecraft_version);
    let metadata = CompleteVersionMetadata {
        id: req.minecraft_version,
        r#type: "release".into(),
        main_class: String::new(),
        inherits_from: None,
        jar: None,
        arguments: None,
        libraries: Vec::new(),
        asset_index: None,
        downloads: None,
        java_version: Some(JavaVersion {
            component: "jre-legacy".into(),
            major_version: require_java,
        }),
        minimum_launcher_version: None,
        release_time: String::new(),
        time: String::new(),
    };

    let recommended = java_data(&s)
        .core
        .java_provider()
        .recommand(&java_list, &metadata)
        .await
        .map_err(map_core_error)?;
    Ok(Json(JavaRuntimeDto::from(recommended)))
}

async fn download_catalog(
    State(s): State<SharedState>,
) -> ApiResult<Json<JavaDownloadCatalogResponse>> {
    Ok(Json(java_data(&s).download.get_catalog()))
}

async fn download_start(
    State(s): State<SharedState>,
    Json(req): Json<JavaDownloadStartRequest>,
) -> ApiResult<Json<JavaDownloadStartResponse>> {
    Ok(Json(java_data(&s).download.start(req).await?))
}

async fn download_progress(
    State(s): State<SharedState>,
    AxumPath(task_id): AxumPath<String>,
) -> ApiResult<Json<JavaDownloadProgressResponse>> {
    match java_data(&s).download.get_progress(&task_id) {
        Some(p) => Ok(Json(p)),
        None => Err(ApiError::not_found(
            "JAVA_DOWNLOAD_TASK_NOT_FOUND",
            "Java 下载任务不存在",
        )),
    }
}

async fn download_cancel(
    State(s): State<SharedState>,
    AxumPath(task_id): AxumPath<String>,
) -> ApiResult<StatusCode> {
    if java_data(&s).download.cancel(&task_id).await {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(
            "JAVA_DOWNLOAD_TASK_NOT_FOUND",
            "Java 下载任务不存在",
        ))
    }
}

async fn download_pause(
    State(s): State<SharedState>,
    AxumPath(task_id): AxumPath<String>,
) -> ApiResult<StatusCode> {
    if java_data(&s).download.pause(&task_id).await {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(
            "JAVA_DOWNLOAD_TASK_NOT_FOUND",
            "Java 下载任务不存在",
        ))
    }
}

async fn download_resume(
    State(s): State<SharedState>,
    AxumPath(task_id): AxumPath<String>,
) -> ApiResult<StatusCode> {
    if java_data(&s).download.resume(&task_id).await {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(
            "JAVA_DOWNLOAD_TASK_NOT_FOUND",
            "Java 下载任务不存在",
        ))
    }
}

async fn download_active(
    State(s): State<SharedState>,
) -> ApiResult<Json<Vec<JavaDownloadProgressResponse>>> {
    Ok(Json(java_data(&s).download.get_all_active()))
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ModeQuery {
    mode: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequirementQuery {
    game_dir: String,
    version: String,
}

fn parse_search_mode(mode: Option<&str>) -> ApiResult<JavaSearchMode> {
    match mode {
        None => Ok(JavaSearchMode::Quick),
        Some(m) if m.is_empty() || m.eq_ignore_ascii_case("quick") => Ok(JavaSearchMode::Quick),
        Some(m) if m.eq_ignore_ascii_case("deep") => Ok(JavaSearchMode::Deep),
        _ => Err(ApiError::bad_request(
            "JAVA_SEARCH_MODE_INVALID",
            "无效的 Java 搜索模式",
        )),
    }
}

pub(crate) fn minecraft_to_java_version(mc_version: &str) -> i32 {
    let part = match mc_version.split('-').next() {
        Some(s) => s,
        None => return 17,
    };
    let mut segments = part.split('.');
    let major = match next_u32(&mut segments) {
        Some(v) => v,
        None => return 17,
    };
    let minor = match next_u32(&mut segments) {
        Some(v) => v,
        None => return 8,
    };
    let build = next_u32(&mut segments).unwrap_or_default();

    if major >= 26 {
        // Minecraft 26.1+ requires Java 25
        return 25;
    }
    if major >= 1 && minor >= 21 {
        return 21;
    }
    if major >= 1 && minor >= 20 && build >= 5 {
        return 21;
    }
    if major >= 1 && minor >= 18 {
        return 17;
    }
    if major >= 1 && minor >= 17 {
        return 16;
    }
    if major >= 1 && minor >= 16 {
        return 11;
    }
    8
}

fn next_u32(segments: &mut dyn Iterator<Item = &str>) -> Option<u32> {
    segments.next().and_then(|s| s.parse::<u32>().ok())
}

fn get_required_java_version(json_path: &Path) -> ApiResult<i32> {
    if !json_path.exists() {
        return Err(ApiError::not_found("VERSION_NOT_FOUND", "版本文件不存在"));
    }
    let content = std::fs::read_to_string(json_path)?;
    let node: Value =
        serde_json::from_str(&content).map_err(|e| ApiError::internal(e.to_string()))?;

    if let Some(maj) = node
        .get("javaVersion")
        .and_then(|jv| jv.get("majorVersion"))
        .and_then(Value::as_i64)
    {
        return Ok(maj as i32);
    }
    if let Some(inherits) = node.get("inheritsFrom").and_then(Value::as_str) {
        // json_path 是 `{gameDir}/versions/{ver}/{ver}.json`，parent().parent()
        // 已经是 `{gameDir}/versions`，直接拼父版本目录，不能再加一层 "versions"。
        if let Some(versions_dir) = json_path.parent().and_then(Path::parent) {
            let parent_version_path = versions_dir.join(inherits).join(format!("{inherits}.json"));
            return get_required_java_version(&parent_version_path);
        }
    }
    Ok(8)
}

/// 一个下载分片；Android JRE 由 universal + 架构 bin 两个 part 组成。
struct ResolvedPart {
    url: String,
    file_name: String,
    sha1: Option<String>,
}

struct ResolvedPackage {
    parts: Vec<ResolvedPart>,
}

const FREEBSD_JAVA_VENDOR: &str = "freebsd-pkg";
const FREEBSD_JAVA_VERSIONS: [i32; 6] = [8, 11, 17, 21, 25, 27];
const FREEBSD_PKG_METADATA_TTL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct FreeBsdPkgCache {
    base: String,
    packages: HashMap<String, String>,
}

#[derive(Deserialize)]
struct FreeBsdPackageLine {
    #[serde(default)]
    name: String,
    #[serde(default)]
    path: String,
}

fn freebsd_pkg_arch(arch: &str) -> ApiResult<&'static str> {
    match arch.to_ascii_lowercase().as_str() {
        "x64" => Ok("amd64"),
        "arm64" => Ok("aarch64"),
        _ => Err(ApiError::bad_request(
            "JAVA_DOWNLOAD_ARCH_INVALID",
            format!("FreeBSD 仓库不支持架构 {arch}"),
        )),
    }
}

fn freebsd_architectures() -> Vec<String> {
    let mut list: Vec<String> = vec!["x64".into(), "arm64".into()];
    if let Some(host) = host_architecture() {
        list.retain(|arch| arch != host);
        list.insert(0, host.to_string());
    }
    list
}

fn freebsd_major_from_release(release: &str) -> Option<String> {
    let major = release.split('-').next()?.split('.').next()?;
    (!major.is_empty() && major.chars().all(|c| c.is_ascii_digit())).then(|| major.to_string())
}

fn freebsd_repo_bases(major: &str, pkg_arch: &str) -> Vec<String> {
    let path = format!("FreeBSD:{major}:{pkg_arch}/latest");
    vec![
        format!("https://pkg.freebsd.org/{path}"),
        format!("https://mirrors.ustc.edu.cn/freebsd-pkg/{path}"),
    ]
}

#[cfg(target_os = "freebsd")]
fn freebsd_release_major() -> ApiResult<String> {
    let output = std::process::Command::new("uname")
        .arg("-r")
        .output()
        .map_err(|e| ApiError::internal(format!("执行 uname -r 失败: {e}")))?;
    if !output.status.success() {
        return Err(ApiError::internal(format!(
            "uname -r 退出码异常: {}",
            output.status
        )));
    }
    let release = String::from_utf8_lossy(&output.stdout);
    let release = release.trim();
    freebsd_major_from_release(release)
        .ok_or_else(|| ApiError::internal(format!("无法解析 FreeBSD 版本: {release}")))
}

#[cfg(not(target_os = "freebsd"))]
fn freebsd_release_major() -> ApiResult<String> {
    Err(ApiError::bad_request(
        "JAVA_DOWNLOAD_PLATFORM_NOT_SUPPORTED",
        "FreeBSD pkg 下载仅在 FreeBSD 上可用",
    ))
}

fn freebsd_pkg_cache_path(major: &str, pkg_arch: &str) -> PathBuf {
    java_download_dir()
        .join(".cache")
        .join(format!("freebsd-pkg-{major}-{pkg_arch}.json"))
}

fn read_fresh_freebsd_cache(path: &Path) -> Option<FreeBsdPkgCache> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    if age >= FREEBSD_PKG_METADATA_TTL {
        return None;
    }
    let content = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

fn write_freebsd_cache(path: &Path, cache: &FreeBsdPkgCache) {
    let Some(parent) = path.parent() else {
        return;
    };
    if let Err(error) = std::fs::create_dir_all(parent) {
        tracing::warn!(error = %error, path = %parent.display(), "创建 FreeBSD pkg 缓存目录失败");
        return;
    }
    let temp = path.with_extension("json.tmp");
    match serde_json::to_vec(cache) {
        Ok(bytes) => {
            if let Err(error) = std::fs::write(&temp, bytes) {
                tracing::warn!(error = %error, path = %temp.display(), "写入 FreeBSD pkg 缓存失败");
                return;
            }
            if let Err(error) = std::fs::rename(&temp, path) {
                tracing::warn!(error = %error, path = %path.display(), "发布 FreeBSD pkg 缓存失败");
            }
        }
        Err(error) => tracing::warn!(error = %error, "序列化 FreeBSD pkg 缓存失败"),
    }
}

fn parse_freebsd_packagesite(bytes: &[u8]) -> Result<HashMap<String, String>, String> {
    let decoder = zstd::stream::read::Decoder::new(Cursor::new(bytes))
        .map_err(|e| format!("解压 packagesite.pkg 失败: {e}"))?;
    let mut archive = tar::Archive::new(decoder);
    let entries = archive
        .entries()
        .map_err(|e| format!("读取 packagesite.pkg 失败: {e}"))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("读取 packagesite.pkg 条目失败: {e}"))?;
        let path = entry
            .path()
            .map_err(|e| format!("读取 packagesite.pkg 条目路径失败: {e}"))?;
        if path.file_name().and_then(|name| name.to_str()) != Some("packagesite.yaml") {
            continue;
        }
        let mut packages = HashMap::new();
        let reader = std::io::BufReader::new(entry);
        for line in reader.lines() {
            let line = line.map_err(|e| format!("读取 packagesite.yaml 失败: {e}"))?;
            if !line.contains("\"name\":\"openjdk") {
                continue;
            }
            let Ok(raw) = serde_json::from_str::<FreeBsdPackageLine>(&line) else {
                continue;
            };
            let Some(version) = raw.name.strip_prefix("openjdk") else {
                continue;
            };
            if version.is_empty() || !version.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if !raw.path.is_empty() {
                packages.insert(raw.name, raw.path);
            }
        }
        return Ok(packages);
    }
    Err("packagesite.pkg 中缺少 packagesite.yaml".to_string())
}

async fn freebsd_pkg_cache(major: &str, pkg_arch: &str) -> ApiResult<FreeBsdPkgCache> {
    let path = freebsd_pkg_cache_path(major, pkg_arch);
    if let Some(cache) = read_fresh_freebsd_cache(&path) {
        return Ok(cache);
    }
    let client = crate::state::build_configured_http_client(
        Duration::from_secs(15),
        Duration::from_secs(120),
    );
    let mut errors = Vec::new();
    for base in freebsd_repo_bases(major, pkg_arch) {
        let url = format!("{base}/packagesite.pkg");
        match client.get(&url).send().await {
            Ok(response) if response.status().is_success() => match response.bytes().await {
                Ok(bytes) => match parse_freebsd_packagesite(&bytes) {
                    Ok(packages) if !packages.is_empty() => {
                        let cache = FreeBsdPkgCache {
                            base: base.clone(),
                            packages,
                        };
                        write_freebsd_cache(&path, &cache);
                        return Ok(cache);
                    }
                    Ok(_) => errors.push(format!("{url}: 元数据中没有 OpenJDK 包")),
                    Err(error) => errors.push(format!("{url}: {error}")),
                },
                Err(error) => errors.push(format!("{url}: 读取响应失败: {error}")),
            },
            Ok(response) => errors.push(format!("{url}: HTTP {}", response.status())),
            Err(error) => errors.push(format!("{url}: {error}")),
        }
    }
    Err(ApiError::upstream(format!(
        "FreeBSD pkg 元数据下载失败: {}",
        errors.join("; ")
    )))
}

async fn resolve_freebsd_pkg(request: &JavaDownloadStartRequest) -> ApiResult<ResolvedPackage> {
    let pkg_arch = freebsd_pkg_arch(&request.architecture)?;
    let major = freebsd_release_major()?;
    let cache = freebsd_pkg_cache(&major, pkg_arch).await?;
    let package_name = format!("openjdk{}", request.version);
    let Some(path) = cache.packages.get(&package_name) else {
        let mut available: Vec<i32> = cache
            .packages
            .keys()
            .filter_map(|name| name.strip_prefix("openjdk")?.parse::<i32>().ok())
            .collect();
        available.sort_unstable();
        let available_text = if available.is_empty() {
            "无".to_string()
        } else {
            available
                .iter()
                .map(i32::to_string)
                .collect::<Vec<_>>()
                .join("/")
        };
        return Err(ApiError::not_found(
            "JAVA_DOWNLOAD_PACKAGE_NOT_FOUND",
            format!(
                "FreeBSD 仓库没有 Java {}（可用：{available_text}）",
                request.version
            ),
        ));
    };
    let url = format!(
        "{}/{}",
        cache.base.trim_end_matches('/'),
        path.trim_start_matches('/')
    );
    let file_name = path
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("openjdk.pkg")
        .to_string();
    Ok(ResolvedPackage {
        parts: vec![ResolvedPart {
            url,
            file_name,
            sha1: None,
        }],
    })
}

/// Android JRE：Qomicex.Libraries 的 `/api/runtime` 返回 parts 清单。
async fn resolve_android_jre(request: &JavaDownloadStartRequest) -> ApiResult<ResolvedPackage> {
    let arch = match request.architecture.to_ascii_lowercase().as_str() {
        "arm64" => "arm64",
        "x64" => "x86_64",
        other => {
            return Err(ApiError::bad_request(
                "JAVA_DOWNLOAD_ARCH_INVALID",
                format!("Android JRE 不支持架构 {other}"),
            ))
        }
    };
    let url = format!(
        "https://libraries.qomicex.cn/api/runtime?os=android&arch={arch}&java={}",
        request.version
    );
    // 总超时覆盖发送与 response.json()：上游挂起时任务不会永久停在 resolving。
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|error| ApiError::internal(format!("创建 HTTP 客户端失败: {error}")))?;
    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|error| ApiError::upstream(format!("请求 Android JRE 元数据失败: {error}")))?;
    if !response.status().is_success() {
        return Err(ApiError::upstream(format!(
            "Android JRE 元数据返回 {}",
            response.status()
        )));
    }
    let value: Value = response
        .json()
        .await
        .map_err(|error| ApiError::upstream(format!("解析 Android JRE 元数据失败: {error}")))?;

    let parts = value
        .get("parts")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| {
                    let url = part.get("url").and_then(Value::as_str)?.to_string();
                    let file_name = url.rsplit('/').next()?.to_string();
                    let sha1 = part.get("sha1").and_then(Value::as_str).map(str::to_string);
                    Some(ResolvedPart {
                        url,
                        file_name,
                        sha1,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if parts.is_empty() {
        return Err(ApiError::not_found(
            "JAVA_DOWNLOAD_PACKAGE_NOT_FOUND",
            "Android JRE 元数据中没有可下载的分片",
        ));
    }
    Ok(ResolvedPackage { parts })
}

async fn resolve_package(
    core: &Arc<GameCore>,
    request: &JavaDownloadStartRequest,
) -> ApiResult<ResolvedPackage> {
    if request.vendor == "qomicex" {
        return resolve_android_jre(request).await;
    }
    if request.vendor == FREEBSD_JAVA_VENDOR {
        return resolve_freebsd_pkg(request).await;
    }
    let (source, platform, arch, package_type) = match request.vendor.as_str() {
        "temurin" => (
            JavaDownloadSource::Adoptium,
            map_platform(&request.platform)?,
            map_architecture(&request.architecture)?,
            JavaPackageType::JDK,
        ),
        "zulu" => (
            JavaDownloadSource::Zulu,
            map_platform(&request.platform)?,
            map_architecture(&request.architecture)?,
            JavaPackageType::JDK,
        ),
        _ => {
            return Err(ApiError::not_found(
                "JAVA_DOWNLOAD_PACKAGE_NOT_FOUND",
                "未找到可用的 Java 下载包",
            ))
        }
    };

    let packages = core
        .java_provider()
        .get_packages(request.version, platform, arch, package_type, source)
        .await
        .map_err(map_core_error)?;
    let pkg = packages.into_iter().next().ok_or_else(|| {
        ApiError::not_found(
            "JAVA_DOWNLOAD_PACKAGE_NOT_FOUND",
            "未找到可用的 Java 下载包",
        )
    })?;
    Ok(ResolvedPackage {
        parts: vec![ResolvedPart {
            url: pkg.download_url,
            file_name: pkg.file_name,
            sha1: None,
        }],
    })
}

fn map_platform(platform: &str) -> ApiResult<JavaPlatform> {
    match platform.to_ascii_lowercase().as_str() {
        "windows" => Ok(JavaPlatform::Windows),
        "linux" => Ok(JavaPlatform::Linux),
        "macos" => Ok(JavaPlatform::MacOS),
        "android" => Ok(JavaPlatform::Android),
        _ => Err(ApiError::bad_request(
            "JAVA_DOWNLOAD_PLATFORM_INVALID",
            "不支持的操作系统平台",
        )),
    }
}

fn map_architecture(arch: &str) -> ApiResult<JavaArchitecture> {
    match arch.to_ascii_lowercase().as_str() {
        "x64" => Ok(JavaArchitecture::X64),
        "arm64" => Ok(JavaArchitecture::Arm64),
        _ => Err(ApiError::bad_request(
            "JAVA_DOWNLOAD_ARCH_INVALID",
            "不支持的 CPU 架构",
        )),
    }
}

fn host_platform() -> String {
    if cfg!(windows) {
        "windows".into()
    } else if cfg!(target_os = "android") {
        "android".into()
    } else if cfg!(target_os = "linux") {
        "linux".into()
    } else if cfg!(target_os = "macos") {
        "macos".into()
    } else if cfg!(target_os = "freebsd") {
        "freebsd".into()
    } else {
        "unknown".into()
    }
}

/// 宿主 CPU 架构（取值须与 `map_architecture` 支持的一致）；不支持时为 `None`，
/// 不能静默回退 —— 装错架构的 JDK 只会让安装器以一个更费解的错误退出。
fn host_architecture() -> Option<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Some("x64"),
        "aarch64" => Some("arm64"),
        _ => None,
    }
}

/// 桌面 catalog 的“支持架构”列表：宿主架构放首位，方便只取 [0] 的调用方选对包。
fn host_first_architectures() -> Vec<String> {
    let mut list: Vec<&str> = vec!["x64", "arm64", "x86"];
    if let Some(host) = host_architecture() {
        list.retain(|arch| *arch != host);
        list.insert(0, host);
    }
    list.into_iter().map(str::to_string).collect()
}

fn new_task_id() -> String {
    let n = uuid::Uuid::new_v4();
    n.to_string().replace('-', "")[..12].to_string()
}

fn map_core_error(e: qomicex_core::error::Error) -> ApiError {
    ApiError::internal(e.to_string())
}

fn with_discovered_by(mut r: JavaRuntimeDto, discovered_by: &str) -> JavaRuntimeDto {
    r.discovered_by = Some(discovered_by.to_string());
    r
}

fn full_path(p: &str) -> String {
    let path = Path::new(p.trim());
    if path.is_absolute() {
        return path.to_string_lossy().into_owned();
    }
    crate::settings::resolve_base_dir()
        .join(path)
        .to_string_lossy()
        .into_owned()
}

fn path_eq(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        // core 的 normalize_path 统一正斜杠（util/platform.rs），后端 full_path
        // 保留反斜杠 → 比较前归一化分隔符，否则 `C:/a` vs `C:\a` 恒不等（手动添加
        // Java / 下载注册均 404 JAVA_RUNTIME_NOT_FOUND）
        a.replace('\\', "/")
            .eq_ignore_ascii_case(&b.replace('\\', "/"))
    } else {
        a == b
    }
}

/// 缓存条目只有路径仍存在、且实际大版本仍与记录一致才算可用：
/// Java 被卸载后继续推荐会让启动直接失败，原地升级（25 → 21）后版本号会撒谎。
/// 读不到 `release`（部分精简 JRE）时保留记录值，不做猜测。
fn usable_scan_cache_entries(
    java: &dyn qomicex_core::api::java::JavaProvider,
    entries: Vec<JavaRuntimeDto>,
) -> Vec<JavaRuntimeDto> {
    entries
        .into_iter()
        .filter(|e| e.state == "Valid" && Path::new(&e.path).is_file())
        .filter(|e| match java.java_major_from_path(Path::new(&e.path)) {
            Some(major) => major == e.major_version,
            None => true,
        })
        .collect()
}

/// 路径归一为 java 可执行文件：已是 exe 文件 → 原样；目录 → 递归找
/// `bin/java(.exe)`（validate_path 目录输入兼容）。
fn resolve_java_executable(p: &str) -> Option<String> {
    let path = Path::new(p);
    if path.is_file() {
        return Some(p.to_string());
    }
    if !path.is_dir() {
        return None;
    }
    let java_name: &str = if cfg!(windows) { "java.exe" } else { "java" };
    let mut found = Vec::new();
    collect_files_recursive(path, 0, true, &mut found);
    found
        .into_iter()
        .find(|f| {
            let name_ok = f
                .file_name()
                .map(|n| n.to_string_lossy().as_ref() == java_name)
                .unwrap_or(false);
            let in_bin = f
                .parent()
                .and_then(|par| par.file_name())
                .map(|n| n.eq_ignore_ascii_case("bin"))
                .unwrap_or(false);
            name_ok && in_bin
        })
        .map(|f| f.to_string_lossy().into_owned())
}

/// 目录遍历深度上限。Windows 上指向自身或祖先的兼容联接（如
/// `C:\ProgramData\Application Data`）会让无界递归一直往下走，在 1MiB 主线程栈上
/// 直接爆栈并 abort（0xC0000409）。Java 家目录布局最多
/// `<root>/<vendor>/<version>/bin/java.exe`，8 层足够（深度 8 的目录仍会读取，
/// 只是不再向下递归）。
const MAX_SCAN_DEPTH: usize = 8;

fn collect_files_recursive(
    dir: &Path,
    depth: usize,
    follow_symlinks: bool,
    out: &mut Vec<PathBuf>,
) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if file_type.is_symlink() {
            if !follow_symlinks {
                continue;
            }
            if path.is_dir() {
                collect_files_recursive(&path, depth + 1, true, out);
            } else {
                out.push(path);
            }
            continue;
        }
        if file_type.is_dir() {
            collect_files_recursive(&path, depth + 1, follow_symlinks, out);
        } else {
            out.push(path);
        }
    }
}

/// `{BaseDir}/QML`（对应 AppPaths.BaseDir + "QML"）。
fn table_base_dir() -> PathBuf {
    crate::settings::resolve_base_dir().join("QML")
}

/// `{BaseDir}/QML/Runtime/Java`（对应 JavaDownloadService.GetBaseDir）。
fn java_download_dir() -> PathBuf {
    let dir = table_base_dir().join("Runtime").join("Java");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// 解压下载包（对应 C# ExtractAsync）：zip 直接解压；tar.gz 解压后补可执行位。
/// 校验下载分片（Android JRE 元数据带 SHA1）。
fn sha1_file_hex(path: &Path) -> Result<String, String> {
    use sha1::{Digest, Sha1};
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha1::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn safe_pkg_relative_path(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            // FreeBSD pkg 内条目是绝对路径（/usr/local/...），落盘时剥掉根。
            Component::RootDir | Component::Prefix(_) => {}
            Component::ParentDir => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

fn validate_pkg_link_target(
    entry_path: &Path,
    link_target: &Path,
    hard_link: bool,
) -> Result<(), String> {
    if hard_link {
        return safe_pkg_relative_path(link_target)
            .map(|_| ())
            .ok_or_else(|| format!("pkg 硬链接目标非法: {}", link_target.display()));
    }
    if link_target.is_absolute() {
        return Err(format!(
            "pkg 符号链接目标不能是绝对路径: {}",
            link_target.display()
        ));
    }
    let mut stack: Vec<std::ffi::OsString> = Vec::new();
    if let Some(parent) = entry_path.parent() {
        for component in parent.components() {
            if let Component::Normal(part) = component {
                stack.push(part.to_os_string());
            }
        }
    }
    for component in link_target.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => stack.push(part.to_os_string()),
            Component::ParentDir => {
                if stack.pop().is_none() {
                    return Err(format!("pkg 符号链接目标越界: {}", link_target.display()));
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!("pkg 符号链接目标非法: {}", link_target.display()));
            }
        }
    }
    if stack.is_empty() {
        return Err(format!("pkg 符号链接目标为空: {}", link_target.display()));
    }
    Ok(())
}

enum PkgPathPart {
    Normal(std::ffi::OsString),
    Parent,
}

fn resolve_pkg_symlink_chain(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    let mut pending: std::collections::VecDeque<PkgPathPart> = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(PkgPathPart::Normal(part.to_os_string())),
            Component::CurDir => None,
            _ => None,
        })
        .collect();
    let mut stack: Vec<std::ffi::OsString> = Vec::new();
    let mut hops = 0usize;
    while let Some(part) = pending.pop_front() {
        match part {
            PkgPathPart::Parent => {
                if stack.pop().is_none() {
                    return Err("符号链接链越出目标目录".to_string());
                }
            }
            PkgPathPart::Normal(part) => {
                stack.push(part);
                let mut candidate = root.to_path_buf();
                for item in &stack {
                    candidate.push(item);
                }
                match std::fs::symlink_metadata(&candidate) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        hops += 1;
                        if hops > 40 {
                            return Err("符号链接链层数过多".to_string());
                        }
                        let target = std::fs::read_link(&candidate).map_err(|e| e.to_string())?;
                        if target.is_absolute() {
                            return Err(format!("符号链接目标为绝对路径: {}", target.display()));
                        }
                        stack.pop();
                        let mut target_parts: Vec<PkgPathPart> = Vec::new();
                        for component in target.components() {
                            match component {
                                Component::Normal(part) => {
                                    target_parts.push(PkgPathPart::Normal(part.to_os_string()));
                                }
                                Component::ParentDir => target_parts.push(PkgPathPart::Parent),
                                Component::CurDir => {}
                                Component::RootDir | Component::Prefix(_) => {
                                    return Err(format!("符号链接目标非法: {}", target.display()));
                                }
                            }
                        }
                        for target_part in target_parts.into_iter().rev() {
                            pending.push_front(target_part);
                        }
                    }
                    Ok(meta) if meta.is_dir() => {}
                    Ok(_) => {
                        if !pending.is_empty() {
                            return Err("符号链接目标路径经过普通文件".to_string());
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(format!("检查符号链接目标失败: {error}")),
                }
            }
        }
    }
    if stack.is_empty() {
        return Err("符号链接指向目标目录根".to_string());
    }
    let mut resolved = root.to_path_buf();
    for item in stack {
        resolved.push(item);
    }
    Ok(resolved)
}

/// Qomicex.Libraries 分发的 Android JRE 8（FCL 构建）把原生库放在
/// `lib/<abi>/{jli,server}`，平台层按 JDK 17 布局查找 `lib/libjli.so`、
/// `lib/server/libjvm.so`。两种布局都接受，缺失目标时补齐。
fn normalize_android_jre_layout(dir: &Path) -> Result<(), String> {
    if !cfg!(any(target_os = "android", test)) {
        return Ok(());
    }
    let lib = dir.join("lib");
    let Ok(entries) = std::fs::read_dir(&lib) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let abi = entry.path();
        if !abi.is_dir() {
            continue;
        }
        let Some(abi_name) = abi.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !matches!(
            abi_name,
            "aarch64" | "arm" | "arm64" | "i686" | "x86" | "x86_64"
        ) {
            continue;
        }
        let server = abi.join("server");
        if server.is_dir() && !lib.join("server").join("libjvm.so").exists() {
            let _ = std::fs::create_dir_all(lib.join("server"));
            for entry in std::fs::read_dir(&server).into_iter().flatten().flatten() {
                let target = lib.join("server").join(entry.file_name());
                if !target.exists() {
                    publish_file(&entry.path(), &target);
                }
            }
        }
        let jli = abi.join("jli").join("libjli.so");
        if jli.is_file() && !lib.join("libjli.so").exists() {
            publish_file(&jli, &lib.join("libjli.so"));
        }
        for entry in std::fs::read_dir(&abi).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.extension().and_then(|ext| ext.to_str()) != Some("so")
                && name != "jvm.cfg"
                && !name.ends_with(".properties")
            {
                continue;
            }
            let target = lib.join(&name);
            if !target.exists() {
                publish_file(&path, &target);
            }
        }
    }
    crate::services::android_pack200::prepare_jre_pack200(dir)
}

/// 启动前补齐 Android JRE 布局与 JRE 8 的 `.pack` 解包（桌面无操作）。
pub(crate) async fn prepare_android_jre(java_path: &str) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let path = java_path.to_string();
        tokio::task::spawn_blocking(move || {
            let Some(home) = Path::new(&path).parent().and_then(Path::parent) else {
                return Ok(());
            };
            normalize_android_jre_layout(home)
        })
        .await
        .map_err(|error| format!("JRE 准备任务失败：{error}"))?
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = java_path;
        Ok(())
    }
}

/// 复制到同目录临时文件后再发布，失败时删除临时文件，避免半成品被后续
/// `exists()` 当作已完成目标；目标已存在时放弃发布，不覆盖已有文件。
fn publish_file(source: &Path, target: &Path) {
    let Some(file_name) = target.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let tmp = target.with_file_name(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    let copied = std::fs::copy(source, &tmp).is_ok();
    if copied && !target.exists() && std::fs::rename(&tmp, target).is_ok() {
        return;
    }
    let _ = std::fs::remove_file(&tmp);
}

fn extract_archive(archive_path: &Path, target_dir: &Path, file_name: &str) -> Result<(), String> {
    std::fs::create_dir_all(target_dir).map_err(|e| e.to_string())?;
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        let file = std::fs::File::open(archive_path).map_err(|e| e.to_string())?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        archive.extract(target_dir).map_err(|e| e.to_string())
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let file = std::fs::File::open(archive_path).map_err(|e| e.to_string())?;
        let decoder = flate2::read::GzDecoder::new(file);
        let mut archive = tar::Archive::new(decoder);
        archive.unpack(target_dir).map_err(|e| e.to_string())?;
        set_executable_permissions(target_dir);
        Ok(())
    } else if lower.ends_with(".tar.xz") {
        // 先流式解到临时 tar，再按普通 tar 解包，避免整包驻留内存。
        let tar_path = archive_path.with_extension("tar");
        {
            let file = std::fs::File::open(archive_path).map_err(|e| e.to_string())?;
            let mut input = std::io::BufReader::new(file);
            let output = std::fs::File::create(&tar_path).map_err(|e| e.to_string())?;
            let mut output = std::io::BufWriter::new(output);
            lzma_rs::xz_decompress(&mut input, &mut output).map_err(|e| e.to_string())?;
            use std::io::Write;
            output.flush().map_err(|e| e.to_string())?;
        }
        let file = std::fs::File::open(&tar_path).map_err(|e| e.to_string())?;
        let mut archive = tar::Archive::new(file);
        let unpacked = archive.unpack(target_dir).map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&tar_path);
        unpacked?;
        set_executable_permissions(target_dir);
        Ok(())
    } else if lower.ends_with(".pkg") {
        let file = std::fs::File::open(archive_path).map_err(|e| e.to_string())?;
        let decoder = zstd::stream::read::Decoder::new(file).map_err(|e| e.to_string())?;
        let mut archive = tar::Archive::new(decoder);
        let entries = archive.entries().map_err(|e| e.to_string())?;
        for entry in entries {
            let mut entry = entry.map_err(|e| e.to_string())?;
            let raw_path = entry.path().map_err(|e| e.to_string())?.into_owned();
            let Some(relative) = safe_pkg_relative_path(&raw_path) else {
                return Err(format!("pkg 条目路径非法: {}", raw_path.display()));
            };
            let entry_type = entry.header().entry_type();
            if matches!(entry_type, tar::EntryType::Symlink | tar::EntryType::Link) {
                let link_target = entry
                    .link_name()
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| format!("pkg 链接条目缺少目标: {}", raw_path.display()))?;
                validate_pkg_link_target(
                    &relative,
                    &link_target,
                    entry_type == tar::EntryType::Link,
                )?;
            }
            let unpacked = entry.unpack_in(target_dir).map_err(|e| e.to_string())?;
            if !unpacked {
                return Err(format!("pkg 条目被拒绝解包: {}", raw_path.display()));
            }
            if entry_type == tar::EntryType::Symlink {
                if let Err(error) = resolve_pkg_symlink_chain(target_dir, &relative) {
                    let _ = std::fs::remove_file(target_dir.join(&relative));
                    return Err(format!(
                        "pkg 符号链接解析后越界（{}）: {error}",
                        raw_path.display()
                    ));
                }
            }
        }
        set_executable_permissions(target_dir);
        Ok(())
    } else {
        Err("当前仅支持 zip / tar.gz / tar.xz / pkg 自动解压".to_string())
    }
}

#[cfg(unix)]
fn collect_regular_files_recursive(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            collect_regular_files_recursive(&path, depth + 1, out);
        } else if file_type.is_file() {
            out.push(path);
        }
    }
}

/// unix 下恢复 `bin/java` 的可执行位（tar 解压不保留权限，对应 C# SetExecutablePermissions）。
#[cfg(unix)]
fn set_executable_permissions(root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut found = Vec::new();
    collect_regular_files_recursive(root, 0, &mut found);
    for f in found {
        let in_bin = f
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.eq_ignore_ascii_case("bin"))
            .unwrap_or(false);
        if in_bin {
            let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755));
        }
    }
}

#[cfg(not(unix))]
fn set_executable_permissions(_root: &Path) {}

/// 解压结果中定位 `bin/java(.exe)`（对应 C# FindJavaExecutable）。
fn find_java_executable(root: &Path) -> Option<String> {
    let java_name: &str = if cfg!(windows) { "java.exe" } else { "java" };
    let mut found = Vec::new();
    collect_files_recursive(root, 0, false, &mut found);
    found
        .into_iter()
        .find(|p| {
            let name_ok = p
                .file_name()
                .map(|n| n.to_string_lossy().as_ref() == java_name)
                .unwrap_or(false);
            let in_bin = p
                .parent()
                .and_then(|par| par.file_name())
                .map(|n| n.eq_ignore_ascii_case("bin"))
                .unwrap_or(false);
            name_ok && in_bin
        })
        .map(|p| p.to_string_lossy().into_owned())
}

/// 全部 Java 下载任务快照（含终态），供 `/progress/stream` 推送
/// `javaDownloads` 通道（前端下载中心依赖它推进任务状态）。
pub(crate) fn active_java_download_snapshots() -> Vec<Value> {
    let Some(state) = JAVA_STATE.get() else {
        return Vec::new();
    };
    state
        .download
        .get_all()
        .into_iter()
        .map(|p| {
            serde_json::json!({
                "taskId": p.task_id,
                "status": p.status,
                "progress": p.progress,
                "speed": p.speed,
                "fileName": p.file_name,
                "targetDir": p.target_dir,
                "error": p.error,
            })
        })
        .collect()
}

/// 下载管线未实现时的错误占位（对应 C# Trace.WriteLine 语义）。
fn log_download_dir_error(msg: &str) {
    eprintln!("[JavaEndpoints] {msg}");
}

// ---------------------------------------------------------------------------
// DTOs
// ---------------------------------------------------------------------------

/// Java 探测结果响应（复制 core `JavaResult`，但 `state`/`type` 按 C# 后端
/// 全局 `UseStringEnumConverter` 序列化为字符串，`majorVersion` 保持数字），
/// 与前端 `JavaRuntime` 期望一致（`type`/`state` 为 string）。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct JavaRuntimeDto {
    path: String,
    major_version: i32,
    version: String,
    state: String,
    arch: String,
    #[serde(rename = "type")]
    r#type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    discovered_by: Option<String>,
    name: String,
}

impl From<JavaResult> for JavaRuntimeDto {
    fn from(r: JavaResult) -> Self {
        Self {
            path: r.path,
            major_version: r.major_version,
            version: r.version,
            state: java_state_to_string(r.state),
            arch: r.arch,
            r#type: java_type_to_string(r.r#type),
            discovered_by: Some(r.discovered_by).filter(|s| !s.is_empty()),
            name: r.name,
        }
    }
}

fn java_state_to_string(s: JavaState) -> String {
    match s {
        JavaState::Valid => "Valid".into(),
        JavaState::InvalidPath => "InvalidPath".into(),
        JavaState::MissingReleaseFile => "MissingReleaseFile".into(),
        JavaState::CorruptedReleaseFile => "CorruptedReleaseFile".into(),
        JavaState::UnknownError => "UnknownError".into(),
    }
}

fn java_type_to_string(t: JavaType) -> String {
    match t {
        JavaType::Unknown => "Unknown".into(),
        JavaType::JDK => "JDK".into(),
        JavaType::JRE => "JRE".into(),
    }
}

#[derive(Deserialize)]
struct JavaPathRequest {
    path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JavaRecommendRequest {
    minecraft_version: String,
    #[allow(dead_code)]
    game_dir: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JavaRequirementResponse {
    required_major_version: i32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredJavaRuntime {
    path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JavaDownloadStartRequest {
    vendor: String,
    version: i32,
    platform: String,
    architecture: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JavaDownloadStartResponse {
    task_id: String,
    status: String,
    target_dir: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JavaDownloadProgressResponse {
    task_id: String,
    status: String,
    progress: f64,
    speed: f64,
    file_name: String,
    target_dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JavaDownloadVendorInfo {
    id: String,
    name: String,
    platforms: Vec<String>,
    architectures: Vec<String>,
    versions: Vec<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_recommended: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JavaDownloadCatalogResponse {
    vendors: Vec<JavaDownloadVendorInfo>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_jre_layout_aliases_jli_server_and_native_libs() {
        let root =
            std::env::temp_dir().join(format!("qomicex-android-jre-{}", uuid::Uuid::new_v4()));
        let lib = root.join("lib");
        let abi = lib.join("aarch64");
        std::fs::create_dir_all(abi.join("jli")).unwrap();
        std::fs::create_dir_all(abi.join("server")).unwrap();
        std::fs::write(abi.join("jli/libjli.so"), b"jli").unwrap();
        std::fs::write(abi.join("server/libjvm.so"), b"jvm").unwrap();
        std::fs::write(abi.join("libjava.so"), b"java").unwrap();
        std::fs::write(abi.join("jvm.cfg"), b"-server KNOWN").unwrap();
        normalize_android_jre_layout(&root).unwrap();
        assert_eq!(std::fs::read(lib.join("libjli.so")).unwrap(), b"jli");
        assert_eq!(std::fs::read(lib.join("server/libjvm.so")).unwrap(), b"jvm");
        assert_eq!(std::fs::read(lib.join("libjava.so")).unwrap(), b"java");
        assert_eq!(
            std::fs::read(lib.join("jvm.cfg")).unwrap(),
            b"-server KNOWN"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn android_jre_layout_walks_nested_download_dir() {
        let root = std::env::temp_dir().join(format!(
            "qomicex-android-jre-nested-{}",
            uuid::Uuid::new_v4()
        ));
        let home = root.join("qomicex/8/android-arm64");
        let lib = home.join("lib");
        let abi = lib.join("aarch64");
        std::fs::create_dir_all(abi.join("jli")).unwrap();
        std::fs::create_dir_all(abi.join("server")).unwrap();
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(abi.join("jli/libjli.so"), b"jli").unwrap();
        std::fs::write(abi.join("server/libjvm.so"), b"jvm").unwrap();
        std::fs::write(home.join("bin/java"), b"#!/bin/sh\n").unwrap();
        normalize_android_jre_layout(&home).unwrap();
        assert!(lib.join("libjli.so").is_file());
        assert!(lib.join("server/libjvm.so").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn publish_file_does_not_overwrite_existing_target() {
        let root = std::env::temp_dir().join(format!("qomicex-publish-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.so");
        let target = root.join("target.so");
        std::fs::write(&source, b"new").unwrap();
        std::fs::write(&target, b"old").unwrap();
        publish_file(&source, &target);
        assert_eq!(std::fs::read(&target).unwrap(), b"old");
        let leftovers: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temporary files must be cleaned up");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn java_major_is_read_from_release_file() {
        let core = crate::test_support::core();
        let java = core.java_provider();
        let root = std::env::temp_dir().join(format!("qomicex-java-major-{}", std::process::id()));
        // 目录名故意不带版本号：版本只能来自 release 文件内容。
        let home = root.join("runtime-a");
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(
            home.join("release"),
            "IMPLEMENTOR=\"Temurin\"\nJAVA_VERSION=\"21.0.1\"\n",
        )
        .unwrap();
        let exe = home.join("bin").join("java.exe");
        std::fs::write(&exe, b"").unwrap();
        assert_eq!(java.java_major_from_path(&exe), Some(21));

        // 同一目录结构、不同 release 内容 → 必须跟着内容走。
        let other = root.join("runtime-b");
        std::fs::create_dir_all(other.join("bin")).unwrap();
        std::fs::write(other.join("release"), "JAVA_VERSION=\"17.0.9\"\n").unwrap();
        let other_exe = other.join("bin").join("java.exe");
        std::fs::write(&other_exe, b"").unwrap();
        assert_eq!(java.java_major_from_path(&other_exe), Some(17));

        // 1.x 形态（Java 8）取次段。
        let legacy = root.join("runtime-c");
        std::fs::create_dir_all(legacy.join("bin")).unwrap();
        std::fs::write(legacy.join("release"), "JAVA_VERSION=\"1.8.0_392\"\n").unwrap();
        let legacy_exe = legacy.join("bin").join("java.exe");
        std::fs::write(&legacy_exe, b"").unwrap();
        assert_eq!(java.java_major_from_path(&legacy_exe), Some(8));
        assert_eq!(
            java.java_major_from_path(&root.join("missing").join("java")),
            None
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn download_candidates_try_required_first_then_larger() {
        assert_eq!(java_download_candidates(21), vec![21, 25, 26]);
        // Java 8 必须精确 8，不降级到更高版本（装了也用不上）
        assert_eq!(java_download_candidates(8), vec![8]);
        // 已不在固定档位里的版本：自身优先，其后是更大的档位
        assert_eq!(java_download_candidates(22), vec![22, 25, 26]);
    }

    #[test]
    fn freebsd_java_candidates_use_freebsd_package_versions() {
        assert_eq!(freebsd_java_download_candidates(21), vec![21, 25, 27]);
        assert_eq!(freebsd_java_download_candidates(8), vec![8]);
        assert_eq!(freebsd_java_download_candidates(26), vec![26, 27]);
    }

    #[test]
    fn freebsd_platform_and_repo_helpers() {
        assert_eq!(freebsd_pkg_arch("x64").unwrap(), "amd64");
        assert_eq!(freebsd_pkg_arch("arm64").unwrap(), "aarch64");
        assert!(freebsd_pkg_arch("x86").is_err());
        assert_eq!(
            freebsd_major_from_release("15.1-RELEASE-p8").as_deref(),
            Some("15")
        );
        assert_eq!(freebsd_major_from_release("15").as_deref(), Some("15"));
        assert_eq!(freebsd_major_from_release("unknown"), None);
        let bases = freebsd_repo_bases("15", "amd64");
        assert_eq!(
            bases,
            vec![
                "https://pkg.freebsd.org/FreeBSD:15:amd64/latest".to_string(),
                "https://mirrors.ustc.edu.cn/freebsd-pkg/FreeBSD:15:amd64/latest".to_string(),
            ]
        );
    }

    fn build_tar_zst(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            for (path, content) in entries {
                let mut header = tar::Header::new_gnu();
                let path_bytes = path.as_bytes();
                assert!(path_bytes.len() < 100, "test tar path too long: {path}");
                header.as_gnu_mut().unwrap().name[..path_bytes.len()].copy_from_slice(path_bytes);
                header.set_size(content.len() as u64);
                header.set_mode(0o755);
                header.set_entry_type(tar::EntryType::Regular);
                header.set_cksum();
                builder.append(&header, *content).unwrap();
            }
            builder.finish().unwrap();
        }
        zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
    }

    #[test]
    fn parse_freebsd_packagesite_keeps_openjdk_jdk_entries() {
        let yaml = concat!(
            "{\"name\":\"openjdk17\",\"version\":\"17.0.21\",\"path\":\"All/Hashed/openjdk17.pkg\"}\n",
            "{\"name\":\"openjdk17-jre\",\"path\":\"All/Hashed/openjdk17-jre.pkg\"}\n",
            "{\"name\":\"openjdk8\",\"version\":\"8.514\",\"path\":\"All/Hashed/openjdk8.pkg\"}\n",
            "{\"name\":\"other\",\"path\":\"All/Hashed/other.pkg\"}\n",
        );
        let archive = build_tar_zst(&[("packagesite.yaml", yaml.as_bytes())]);
        let packages = parse_freebsd_packagesite(&archive).unwrap();
        assert_eq!(
            packages.get("openjdk17").map(String::as_str),
            Some("All/Hashed/openjdk17.pkg")
        );
        assert_eq!(
            packages.get("openjdk8").map(String::as_str),
            Some("All/Hashed/openjdk8.pkg")
        );
        assert!(!packages.contains_key("openjdk17-jre"));
        assert!(!packages.contains_key("other"));
    }

    #[test]
    fn safe_pkg_path_strips_root_and_rejects_parent() {
        let stripped = safe_pkg_relative_path(Path::new("/usr/local/openjdk17/bin/java")).unwrap();
        assert_eq!(
            stripped.to_string_lossy().replace('\\', "/"),
            "usr/local/openjdk17/bin/java"
        );
        assert!(safe_pkg_relative_path(Path::new("../evil")).is_none());
        assert!(safe_pkg_relative_path(Path::new("")).is_none());
    }

    #[test]
    fn freebsd_candidate_errors_only_retry_when_package_missing() {
        let not_found = ApiError::not_found(
            "JAVA_DOWNLOAD_PACKAGE_NOT_FOUND",
            "FreeBSD 仓库没有 Java 26",
        );
        assert!(!java_candidate_error_is_fatal(
            FREEBSD_JAVA_VENDOR,
            &not_found
        ));
        let upstream = ApiError::upstream("FreeBSD pkg 元数据下载失败");
        assert!(java_candidate_error_is_fatal(
            FREEBSD_JAVA_VENDOR,
            &upstream
        ));
        assert!(!java_candidate_error_is_fatal("temurin", &upstream));
    }

    #[test]
    fn validate_pkg_link_target_allows_internal_and_rejects_escape() {
        assert!(validate_pkg_link_target(
            Path::new("usr/local/openjdk17/bin/java"),
            Path::new("../lib/server/libjvm.so"),
            false
        )
        .is_ok());
        assert!(
            validate_pkg_link_target(Path::new("bridge"), Path::new("../outside"), false).is_err()
        );
        assert!(
            validate_pkg_link_target(Path::new("bridge"), Path::new("/etc/passwd"), false).is_err()
        );
        assert!(validate_pkg_link_target(
            Path::new("usr/local/openjdk17/bin/java"),
            Path::new("../../../../../../etc/passwd"),
            false
        )
        .is_err());
        assert!(validate_pkg_link_target(
            Path::new("usr/local/lib/libx.so.1"),
            Path::new("/usr/local/lib/libx.so.1"),
            true
        )
        .is_ok());
    }

    fn build_tar_zst_entry(entries: &[(&str, &[u8], tar::EntryType, Option<&str>)]) -> Vec<u8> {
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            for (path, content, entry_type, link_target) in entries {
                let mut header = tar::Header::new_gnu();
                let path_bytes = path.as_bytes();
                assert!(path_bytes.len() < 100, "test tar path too long: {path}");
                header.as_gnu_mut().unwrap().name[..path_bytes.len()].copy_from_slice(path_bytes);
                header.set_size(content.len() as u64);
                header.set_mode(0o755);
                header.set_entry_type(*entry_type);
                if let Some(target) = link_target {
                    header.set_link_name(target).unwrap();
                }
                header.set_cksum();
                builder.append(&header, *content).unwrap();
            }
            builder.finish().unwrap();
        }
        zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
    }

    #[test]
    fn extract_freebsd_pkg_rejects_escaping_symlink() {
        let root =
            std::env::temp_dir().join(format!("qomicex-java-pkg-link-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        let archive_path = root.join("evil.pkg");
        let archive = build_tar_zst_entry(&[
            ("/bridge", b"", tar::EntryType::Symlink, Some("../outside")),
            (
                "/bridge/proof",
                b"overwritten",
                tar::EntryType::Regular,
                None,
            ),
        ]);
        std::fs::write(&archive_path, archive).unwrap();
        let target = root.join("extract");
        let result = extract_archive(&archive_path, &target, "evil.pkg");
        assert!(result.is_err(), "escaping symlink must be rejected");
        assert!(!outside.join("proof").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn extract_freebsd_pkg_rejects_symlink_chain_escape() {
        let root =
            std::env::temp_dir().join(format!("qomicex-java-pkg-chain-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let archive_path = root.join("evil-chain.pkg");
        let archive = build_tar_zst_entry(&[
            ("/a/b", b"", tar::EntryType::Symlink, Some("../c")),
            (
                "/escape",
                b"",
                tar::EntryType::Symlink,
                Some("a/b/../../outside"),
            ),
        ]);
        std::fs::write(&archive_path, archive).unwrap();
        let target = root.join("extract");
        let result = extract_archive(&archive_path, &target, "evil-chain.pkg");
        assert!(result.is_err(), "symlink chain escape must be rejected");
        assert!(
            !target.join("escape").exists(),
            "escaping link must be removed"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn resolve_java_executable_follows_bin_java_symlink() {
        use std::os::unix::fs::symlink;
        let root =
            std::env::temp_dir().join(format!("qomicex-java-link-input-{}", uuid::Uuid::new_v4()));
        let java_home = root.join("jdk");
        let bin = java_home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let real_java = root.join("real-java");
        std::fs::write(&real_java, b"#!/bin/sh\n").unwrap();
        let link = bin.join("java");
        symlink(&real_java, &link).unwrap();
        let found = resolve_java_executable(java_home.to_str().unwrap()).unwrap();
        assert_eq!(Path::new(&found), link.as_path());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn set_executable_permissions_skips_escaping_symlinks() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let parent =
            std::env::temp_dir().join(format!("qomicex-java-perm-{}", uuid::Uuid::new_v4()));
        let root = parent.join("extract");
        let outside_bin = parent.join("outside").join("bin");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside_bin).unwrap();
        let outside_java = outside_bin.join("java");
        std::fs::write(&outside_java, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&outside_java, std::fs::Permissions::from_mode(0o644)).unwrap();
        symlink(&outside_bin, root.join("bin")).unwrap();
        set_executable_permissions(&root);
        let mode = std::fs::metadata(&outside_java)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            mode, 0o644,
            "symlinked bin outside target must not be chmodded"
        );
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn extract_freebsd_pkg_strips_absolute_paths() {
        let root = std::env::temp_dir().join(format!("qomicex-java-pkg-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let archive_path = root.join("openjdk17-test.pkg");
        let archive = build_tar_zst(&[
            ("+MANIFEST", b"name: openjdk17\n"),
            (
                "/usr/local/openjdk17/release",
                b"JAVA_VERSION=\"17.0.21\"\n",
            ),
            ("/usr/local/openjdk17/bin/java", b"#!/bin/sh\n"),
        ]);
        std::fs::write(&archive_path, archive).unwrap();
        let target = root.join("extract");
        extract_archive(&archive_path, &target, "openjdk17-test.pkg").unwrap();
        let java = target
            .join("usr")
            .join("local")
            .join("openjdk17")
            .join("bin")
            .join("java");
        assert!(
            java.is_file(),
            "java binary should be extracted at {}",
            java.display()
        );
        assert!(target.join("usr/local/openjdk17/release").is_file());
        assert!(!root.join("usr/local/openjdk17/bin/java").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dto_round_trips_back_to_result() {
        // merged_java_runtimes 依赖 DTO → JavaResult 逆变换；字段必须无损。
        let r = JavaResult {
            path: "/tmp/java17/bin/java".to_string(),
            major_version: 17,
            version: "17.0.11".to_string(),
            state: JavaState::Valid,
            arch: "x64".to_string(),
            r#type: JavaType::JDK,
            discovered_by: "Custom".to_string(),
            name: "Java 17.0.11".to_string(),
        };
        let dto = JavaRuntimeDto::from(r.clone());
        let back = dto_to_result(dto).unwrap();
        assert_eq!(back, r);
    }

    #[test]
    fn collect_files_recursive_stops_at_depth_cap() {
        // 无界递归会在 Windows 1MiB 主线程栈上爆栈 abort（0xC0000409），
        // 这里用一个 20 层目录确认超过上限的层不再被遍历。
        let root =
            std::env::temp_dir().join(format!("qomicex-java-depth-{}", uuid::Uuid::new_v4()));
        let mut dir = root.clone();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("shallow.txt"), b"").unwrap();
        for i in 0..20 {
            dir = dir.join(format!("d{i}"));
            std::fs::create_dir_all(&dir).unwrap();
            if i == MAX_SCAN_DEPTH - 1 {
                // 深度上限内的最深层目录仍要被读取
                std::fs::write(dir.join("boundary.txt"), b"").unwrap();
            }
        }
        std::fs::write(dir.join("deep.txt"), b"").unwrap();

        let mut found = Vec::new();
        collect_files_recursive(&root, 0, false, &mut found);
        let names: Vec<String> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().any(|n| n == "shallow.txt"), "{names:?}");
        assert!(names.iter().any(|n| n == "boundary.txt"), "{names:?}");
        assert!(
            !names.iter().any(|n| n == "deep.txt"),
            "深度超限的目录仍被遍历: {names:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dto_state_and_type_strings_map_back() {
        let r = JavaRuntimeDto {
            path: "/tmp/java8/bin/java".to_string(),
            major_version: 8,
            version: "1.8.0_502".to_string(),
            state: "Valid".to_string(),
            arch: "x64".to_string(),
            r#type: "JRE".to_string(),
            discovered_by: Some("DownloadDir".to_string()),
            name: "Java 1.8.0_502".to_string(),
        };
        let back = dto_to_result(r).unwrap();
        assert_eq!(back.state, JavaState::Valid);
        assert_eq!(back.r#type, JavaType::JRE);
        assert_eq!(back.discovered_by, "DownloadDir");
    }

    fn cached_dto(path: &str, state: &str) -> JavaRuntimeDto {
        JavaRuntimeDto {
            path: path.to_string(),
            major_version: 21,
            version: "21.0.1".to_string(),
            state: state.to_string(),
            arch: "x64".to_string(),
            r#type: "JDK".to_string(),
            discovered_by: Some("Scan".to_string()),
            name: "Java 21.0.1".to_string(),
        }
    }

    #[test]
    fn scan_cache_drops_missing_paths_and_invalid_states() {
        let root = std::env::temp_dir().join(format!("qomicex-java-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let live = root.join("java");
        std::fs::write(&live, b"").unwrap();
        let live_path = live.to_string_lossy().into_owned();
        let gone_path = root.join("gone").to_string_lossy().into_owned();

        let kept = usable_scan_cache_entries(
            crate::test_support::core().java_provider(),
            vec![
                cached_dto(&live_path, "Valid"),
                cached_dto(&gone_path, "Valid"),
                cached_dto(&live_path, "InvalidPath"),
            ],
        );
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(kept[0].path, live_path);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_cache_round_trips_json() {
        // 缓存靠 serde 落盘再读回，字段必须能反序列化（DTO 原本只 derive Serialize）。
        let json = serde_json::to_string(&vec![cached_dto("/opt/jdk/bin/java", "Valid")]).unwrap();
        let back: Vec<JavaRuntimeDto> = serde_json::from_str(&json).unwrap();
        assert_eq!(back[0].path, "/opt/jdk/bin/java");
        assert_eq!(back[0].major_version, 21);
        assert_eq!(back[0].discovered_by.as_deref(), Some("Scan"));
    }

    #[test]
    fn scan_cache_deep_replaces_quick_merges() {
        // #436：深扫是全盘结果，旧缓存里已卸载的路径必须消失；quick 只覆盖碰到的路径。
        let root =
            std::env::temp_dir().join(format!("qomicex-java-cache-mode-{}", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let store = JavaRuntimeStore {
            core: crate::test_support::core(),
            file_path: root.join("java-runtimes.json"),
            file_lock: Mutex::new(()),
        };
        std::fs::write(
            store.scan_cache_path(),
            serde_json::to_string(&vec![cached_dto("/old/bin/java", "Valid")]).unwrap(),
        )
        .unwrap();

        store.save_scan_cache(
            &[cached_dto("/quick/bin/java", "Valid")],
            JavaSearchMode::Quick,
        );
        let mut quick_paths: Vec<String> = store
            .read_scan_cache_raw()
            .into_iter()
            .map(|e| e.path)
            .collect();
        quick_paths.sort();
        assert_eq!(quick_paths, vec!["/old/bin/java", "/quick/bin/java"]);

        store.save_scan_cache(
            &[
                cached_dto("/deep/bin/java", "Valid"),
                cached_dto("/broken/bin/java", "InvalidPath"),
            ],
            JavaSearchMode::Deep,
        );
        let deep_paths: Vec<String> = store
            .read_scan_cache_raw()
            .into_iter()
            .map(|e| e.path)
            .collect();
        assert_eq!(
            deep_paths,
            vec!["/deep/bin/java"],
            "深扫必须整体替换缓存: {deep_paths:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_cache_drops_entries_whose_actual_major_changed() {
        // 原地替换 JDK（25 → 21）后路径不变、缓存里的 majorVersion 会撒谎。
        let root =
            std::env::temp_dir().join(format!("qomicex-java-cache-major-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let exe = root.join("bin").join("java");
        std::fs::write(&exe, b"").unwrap();
        std::fs::write(root.join("release"), "JAVA_VERSION=\"17.0.9\"\n").unwrap();

        // cached_dto 记录的是 21，实际 release 已是 17
        let entries = usable_scan_cache_entries(
            crate::test_support::core().java_provider(),
            vec![cached_dto(&exe.to_string_lossy(), "Valid")],
        );
        assert!(
            entries.is_empty(),
            "版本已变的缓存条目仍在推荐: {entries:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn runtime_with(major: i32, state: JavaState) -> JavaResult {
        JavaResult {
            path: format!("/opt/jdk{major}/bin/java"),
            major_version: major,
            version: format!("{major}.0.1"),
            state,
            arch: "x64".to_string(),
            r#type: JavaType::JDK,
            discovered_by: "test".to_string(),
            name: format!("Java {major}"),
        }
    }

    #[test]
    fn select_java_picks_required_major_over_older_runtimes() {
        let runtimes = vec![
            runtime_with(8, JavaState::Valid),
            runtime_with(17, JavaState::Valid),
            runtime_with(21, JavaState::Valid),
            runtime_with(25, JavaState::Valid),
        ];
        let picked = select_java_runtime(runtimes, 21).unwrap();
        assert_eq!(picked.major_version, 21);
    }

    #[test]
    fn select_java_reports_requirement_when_none_matches() {
        let runtimes = vec![
            runtime_with(8, JavaState::Valid),
            runtime_with(17, JavaState::Valid),
        ];
        assert!(select_java_runtime(runtimes, 21).is_none());
        let message = java_runtime_missing_message(21);
        assert!(message.contains("Java 21"), "{message}");
        assert!(message.contains("实例设置"), "{message}");
    }

    #[test]
    fn select_java_java8_requires_exact_match() {
        // required=8 时 Java 21 不能顶替，必须精确 8
        assert!(select_java_runtime(vec![runtime_with(21, JavaState::Valid)], 8).is_none());
        let picked = select_java_runtime(vec![runtime_with(8, JavaState::Valid)], 8).unwrap();
        assert_eq!(picked.major_version, 8);
    }

    #[test]
    fn select_java_never_uses_invalid_runtime() {
        // 路径损坏/探测失败的条目不能因为大版本刚好匹配就被选中。
        let runtimes = vec![
            runtime_with(17, JavaState::Valid),
            runtime_with(21, JavaState::InvalidPath),
        ];
        assert!(select_java_runtime(runtimes, 21).is_none());
    }

    fn write_version_json(root: &Path, version: &str, content: &str) -> PathBuf {
        let dir = root.join("versions").join(version);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{version}.json"));
        std::fs::write(&path, content).unwrap();
        path
    }

    async fn requirement_for(root: &Path, version: &str) -> ApiResult<JavaRequirementResponse> {
        requirement(Query(RequirementQuery {
            game_dir: root.to_string_lossy().into_owned(),
            version: version.to_string(),
        }))
        .await
        .map(|Json(response)| response)
    }

    /// `inheritsFrom` 的父版本目录在 `{gameDir}/versions` 下，不能再多拼一层
    /// "versions"（否则恒 404）。用实例版本目录名（modded 实例）走通接口。
    #[tokio::test]
    async fn requirement_resolves_java_version_through_inherits_from() {
        let root = std::env::temp_dir().join(format!("qomicex-java-req-{}", uuid::Uuid::new_v4()));
        write_version_json(&root, "1.20.1", r#"{"javaVersion":{"majorVersion":17}}"#);
        write_version_json(&root, "1.20.1-Forge-47.1.0", r#"{"inheritsFrom":"1.20.1"}"#);

        let got = requirement_for(&root, "1.20.1-Forge-47.1.0").await.unwrap();
        assert_eq!(got.required_major_version, 17);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn requirement_keeps_direct_java_version() {
        let root = std::env::temp_dir().join(format!("qomicex-java-req-{}", uuid::Uuid::new_v4()));
        write_version_json(&root, "1.21.1", r#"{"javaVersion":{"majorVersion":21}}"#);

        let got = requirement_for(&root, "1.21.1").await.unwrap();
        assert_eq!(got.required_major_version, 21);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn requirement_follows_deep_inherits_chain() {
        let root = std::env::temp_dir().join(format!("qomicex-java-req-{}", uuid::Uuid::new_v4()));
        write_version_json(&root, "1.20.1", r#"{"javaVersion":{"majorVersion":17}}"#);
        write_version_json(&root, "1.20.1-Forge", r#"{"inheritsFrom":"1.20.1"}"#);
        write_version_json(
            &root,
            "1.20.1-Forge-47.1.0",
            r#"{"inheritsFrom":"1.20.1-Forge"}"#,
        );

        let got = requirement_for(&root, "1.20.1-Forge-47.1.0").await.unwrap();
        assert_eq!(got.required_major_version, 17);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn search_and_cache_persists_scan_result() {
        let _lock = crate::services::error_report::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let root = std::env::temp_dir().join(format!(
            "qomicex-java-search-cache-{}",
            uuid::Uuid::new_v4()
        ));
        let home = root.join("jdk17");
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::create_dir_all(root.join("QML")).unwrap();
        let exe = home
            .join("bin")
            .join(if cfg!(windows) { "java.exe" } else { "java" });
        std::fs::write(&exe, b"").unwrap();
        std::fs::write(
            home.join("release"),
            "JAVA_VERSION=\"17.0.1\"\nOS_ARCH=\"x86_64\"\n",
        )
        .unwrap();

        let old_home = std::env::var_os("QOMICEX_HOME");
        std::env::set_var("QOMICEX_HOME", &root);
        let core = crate::test_support::core();
        let store = JavaRuntimeStore {
            core,
            file_path: root.join("QML").join("java-runtimes.json"),
            file_lock: Mutex::new(()),
        };
        let options = JavaSearchOptions {
            mode: JavaSearchMode::Custom,
            custom_root_path: Some(home.to_string_lossy().into_owned()),
            scan_hidden_folders: true,
            max_depth: 2,
            max_results: 20,
            ..Default::default()
        };
        let found = store.search_and_cache(&options).await.unwrap();
        let cached = store.read_scan_cache_raw();
        match old_home {
            Some(v) => std::env::set_var("QOMICEX_HOME", v),
            None => std::env::remove_var("QOMICEX_HOME"),
        }
        let _ = std::fs::remove_dir_all(&root);

        let exe_path = exe.to_string_lossy().into_owned();
        assert!(
            found
                .iter()
                .any(|r| path_eq(&full_path(&r.path), &exe_path)),
            "扫描结果缺少 {exe_path}: {found:?}"
        );
        assert!(
            cached
                .iter()
                .any(|r| path_eq(&full_path(&r.path), &exe_path)),
            "扫描结果未写入缓存: {cached:?}"
        );
    }
}
