// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 整合包导出服务：把已安装实例打包为 CurseForge zip 或 Modrinth mrpack。
//!
//! 两种格式都生成 `overrides/` 内容目录；mods 通过哈希反查填充清单：
//! - CurseForge：CF fingerprint（32 位 MurmurHash2，种子 1，忽略空白字节）→
//!   `POST /v1/fingerprints` 得 projectID/fileID，写入 `manifest.json` 的
//!   `files[]`（mods 同时留在 `overrides/mods`，CF 惯例双份）。
//! - Modrinth：SHA1 → `POST v2/version_files` 得下载 URL / 哈希 / 大小，写入
//!   `modrinth.index.json` 的 `files[]`；反查命中的 mods 不再进 overrides。
//!   反查不到的 mods 一律留在 `overrides/mods`（保证离线可装）。
//!
//! 反查为 best-effort：失败只影响 files[]，mods 回落 overrides，导出不中断。
//!
//! 源目录 = `{gameDir}/versions/{inst.name}`（版本隔离）或 `{gameDir}`。
//! 排除项：版本 json/jar、`libraries|versions|assets|logs|temp|crash-reports`、
//! 账户缓存（usercache/usernamecache/launcher_*）。
//!
//! 文件勾选（HMCL 风格）：`list_export_tree` 返回完整文件树供前端展示勾选；
//! 导出请求可携带 `includeFiles` 白名单（相对路径）精确控制包含内容。
//! 白名单为 None 时保持旧语义（saves/screenshots 由独立开关控制），
//! 传入时由白名单唯一决定包含（覆盖 saves/screenshots 开关）。

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use qomicex_core::core::GameCore;
use qomicex_core::models::installer::ModLoaderType;
use qomicex_core::util::murmurhash2::curse_forge_fingerprint;
use serde::Serialize;
#[cfg(test)]
use sha1::{Digest, Sha1};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::services::instance::GameInstance;
use crate::services::instance_config;

/// 导出格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    CurseForge,
    Modrinth,
    /// Qomicex 自有格式（`.qmodpack`）：结合 mrpack 与 CF zip 特点的瘦身包。
    /// mods 不打包本体（清单引用 CF/MR 下载源，安装时在线下载）；
    /// 反查失败/无来源的 mods 兜底进 overrides；非 mod 文件全打包（高压缩）。
    Qomicex,
    /// Qomicex v2（`.qmodpack2`）：外层 STORED zip + `overrides/*.7z`（LZMA2 固实）
    /// + 资源包无损优化 + 存档 SBK + 组件补丁链。
    QomicexV2,
}

/// `.qmodpack2` 导出选项（供导出对话框的高级设置与导出前选项使用）。
#[derive(Debug, Clone, Default)]
pub struct Qmodpack2Options {
    /// 存档走 SBK（默认 true）。
    pub saves_sbk: bool,
    /// 资源包无损优化（zip 重压 + oxipng + JSON/shader minify，默认 true）。
    pub optimize_resourcepacks: bool,
    /// 光影包 minify（默认 true）。
    pub minify_shaderpacks: bool,
    /// 跳过在线反查（所有 mod 直接打包，默认 false）。
    pub no_lookup: bool,
    /// 跳过导出后 verify 自检（默认 false）。
    pub skip_verify: bool,
    /// 手动指定的额外组件/补丁/库（`V2Meta` 的手工覆写部分；缺省字段由自动检测填充）。
    pub meta: Option<crate::services::modpack_v2::V2Meta>,
}

/// 导出进度回调数据（阶段 + 百分比 + 当前文件）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgress {
    /// 阶段：`lookup`（识别文件指纹）/ `manifest`（生成配置文件）/ `packing`（打包游戏文件）。
    pub stage: &'static str,
    /// 总体进度 0-100。
    pub percent: f64,
    /// 当前处理的文件相对路径（非文件级阶段为 None）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_file: Option<String>,
}

/// 取消时的统一错误文案（任务管理器据此区分 cancelled 与 failed）。
pub const EXPORT_CANCELLED_MSG: &str = "导出已取消";

/// 解析导出清单应使用的加载器与版本（按格式）。
///
/// - `Qomicex`：原样（支持 legacyfabric / babric / cleanroom 等全部加载器）。
/// - CF / MR：`legacyfabric` / `babric` 不支持 → 错误（提示改用 QML）；
///   `cleanroom` → 用该 MC 版本最新 Forge 替代（`is_recommand` 优先，否则按
///   release_time / 版本号取最新；查询失败 → 错误，避免生成装不了的包）；
///   其他（forge/fabric/neoforge/quilt）原样。
async fn resolve_export_loader(
    core: &Arc<GameCore>,
    instance: &GameInstance,
    format: ExportFormat,
) -> Result<(String, Option<String>), String> {
    let loader = instance
        .loader
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if format == ExportFormat::Qomicex || loader.is_empty() {
        return Ok((
            instance.loader.clone().unwrap_or_default(),
            instance.loader_version.clone(),
        ));
    }
    match loader.as_str() {
        "legacyfabric" | "babric" => Err(format!(
            "CF/MR 格式不支持 {loader} 加载器，请使用 Qomicex (.qmodpack) 格式导出"
        )),
        "cleanroom" => {
            let versions = core
                .installer_provider()
                .get_available_mod_loaders(&instance.game_version, ModLoaderType::Forge)
                .await
                .map_err(|e| format!("查询该版本的 Forge 版本列表失败: {e}"))?;
            let pick = versions
                .iter()
                .find(|v| v.is_recommand)
                .or_else(|| {
                    versions
                        .iter()
                        .max_by(|a, b| a.release_time.cmp(&b.release_time))
                })
                .or_else(|| versions.iter().max_by(|a, b| a.version.cmp(&b.version)));
            let ver = pick
                .map(|v| v.version.clone())
                .ok_or("未找到该游戏版本可用的 Forge 版本")?;
            Ok(("forge".to_string(), Some(ver)))
        }
        _ => Ok((
            instance.loader.clone().unwrap_or_default(),
            instance.loader_version.clone(),
        )),
    }
}

/// 导出文件树节点（`GET /modpack/export/files/{instanceId}` 返回）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportTreeNode {
    /// 文件名（不含路径）。
    pub name: String,
    /// 相对路径（`/` 分隔）；根级条目为其自身名。
    pub path: String,
    /// 节点类型：dir / file。
    #[serde(rename = "type")]
    pub kind: NodeKind,
    /// 文件大小；目录为子树累计大小。
    pub size: u64,
    /// 子树文件总数（目录含全部后代文件；文件恒为 1）。
    pub file_count: u64,
    /// 子节点（仅目录）。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<ExportTreeNode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Dir,
    File,
}

/// 反查批大小（CF fingerprint 与 Modrinth hash 接口均有请求体上限，保守分批）。
const LOOKUP_BATCH: usize = 50;

/// 内容目录中需要排除的顶层目录（大小写不敏感）。
const EXCLUDED_DIRS: &[&str] = &[
    "libraries",
    "versions",
    "assets",
    "logs",
    "temp",
    "crash-reports",
];

/// 隐私/账户缓存文件（根目录，大小写不敏感）。
///
/// `qomicex.json` 是实例独立设置（含本机的 Java 路径）：CF/MR 格式必须排除；
/// Qomicex 格式由导出流程单独写入脱敏版本（见 `write_instance_config_override`），
/// 不能把本地原文件按 overrides 原样带出去。
const EXCLUDED_ROOT_FILES: &[&str] = &[
    "usercache.json",
    "usernamecache.json",
    "launcher_accounts.json",
    "launcher_profiles.json",
    "qomicex.json",
];

/// 构建导出 zip 字节。
///
/// `include_files`：可选包含白名单（相对路径）。`Some` 时由白名单唯一决定
/// 包含内容（saves/screenshots 是否包含也看白名单）；`None` 时保持旧语义，
/// 由 `include_saves` / `include_screenshots` 控制这两类。
///
/// `name_override` / `version_override` / `author_override`：导出元数据覆盖
/// （trim 非空时生效，覆盖实例 modpackName/modpackVersion/modpackAuthor；
/// 作者仅 CF 写入，mrpack 无此字段）。
///
/// `progress`：进度回调（阶段 `lookup`/`manifest`/`packing` + 0-100 百分比 +
/// 当前文件）；`cancelled`：取消标志，反查批次与逐文件打包处检查，置位时
/// 尽快中断并返回 [`EXPORT_CANCELLED_MSG`]。
pub async fn build_export_zip<P: FnMut(ExportProgress)>(
    core: &Arc<GameCore>,
    cf_api_key: &str,
    instance: &GameInstance,
    format: ExportFormat,
    include_saves: bool,
    include_screenshots: bool,
    include_files: Option<&HashSet<String>>,
    name_override: Option<&str>,
    version_override: Option<&str>,
    author_override: Option<&str>,
    qmodpack2: Option<&Qmodpack2Options>,
    progress: &mut P,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>, String> {
    let source_dir = instance_source_dir(instance);
    if !source_dir.is_dir() {
        return Err(format!("实例目录不存在：{}", source_dir.to_string_lossy()));
    }

    // 1. 收集内容条目（含 mods 清单）
    let mut content: Vec<ContentEntry> = Vec::new();
    collect_content(
        &source_dir,
        &instance.name,
        include_saves,
        include_screenshots,
        include_files,
        &mut content,
    )?;

    if format == ExportFormat::QomicexV2 {
        return build_export_qmodpack2(
            core,
            cf_api_key,
            instance,
            &source_dir,
            &content,
            name_override,
            version_override,
            author_override,
            qmodpack2.unwrap_or(&Qmodpack2Options {
                saves_sbk: true,
                optimize_resourcepacks: true,
                minify_shaderpacks: true,
                no_lookup: false,
                skip_verify: false,
                meta: None,
            }),
            progress,
            cancelled,
        )
        .await;
    }

    // 反查候选集：mods/*.jar + resourcepacks/shaderpacks 的顶层文件
    // （目录包与嵌套子目录无单一可哈希文件，不进候选集）。
    let lookup_candidates = lookup_candidates(&content);

    // 清单加载器解析（CF/MR 限制 legacyfabric/babric、cleanroom→forge 最新版替代）
    let (export_loader, export_loader_version) =
        resolve_export_loader(core, instance, format).await?;

    // 2. 反查 mods（best-effort：反查失败只影响 files[]，mods 回落 overrides，
    //    导出不整体失败——离线/无 API key/限流时仍可打包）
    let resolved: HashMap<String, ResolvedMod> = match format {
        ExportFormat::CurseForge => {
            match cf_reverse_lookup(core, cf_api_key, &lookup_candidates, progress, cancelled).await
            {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("[ModpackExport] CF fingerprint lookup skipped: {e}");
                    HashMap::new()
                }
            }
        }
        ExportFormat::Modrinth => {
            match mr_reverse_lookup(core, &lookup_candidates, progress, cancelled).await {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("[ModpackExport] Modrinth hash lookup skipped: {e}");
                    HashMap::new()
                }
            }
        }
        ExportFormat::Qomicex | ExportFormat::QomicexV2 => {
            // 双来源反查：Modrinth SHA1 优先（直链稳定），未命中的文件
            // 再走 CurseForge fingerprint 兜底（best-effort，失败不影响导出）。
            let mut resolved: HashMap<String, ResolvedMod> =
                match mr_reverse_lookup(core, &lookup_candidates, progress, cancelled).await {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("[ModpackExport] Modrinth hash lookup skipped: {e}");
                        HashMap::new()
                    }
                };
            let unresolved: Vec<ContentEntry> = lookup_candidates
                .iter()
                .filter(|e| !resolved.contains_key(&e.rel))
                .cloned()
                .collect();
            if !unresolved.is_empty() {
                match cf_reverse_lookup(core, cf_api_key, &unresolved, progress, cancelled).await {
                    Ok(cf) => resolved.extend(cf),
                    Err(e) => {
                        eprintln!("[ModpackExport] CF fingerprint lookup skipped: {e}");
                    }
                }
            }
            resolved
        }
    };

    if cancelled.load(Ordering::Relaxed) {
        return Err(EXPORT_CANCELLED_MSG.to_string());
    }

    // 3. 生成 zip
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    progress(ExportProgress {
        stage: "manifest",
        percent: 30.0,
        current_file: None,
    });
    match format {
        ExportFormat::QomicexV2 => unreachable!("QomicexV2 已在前面单独处理"),
        ExportFormat::CurseForge => {
            write_cf_manifest(
                &mut zip,
                &opts,
                instance,
                &resolved,
                &export_loader,
                export_loader_version.as_deref(),
                name_override,
                version_override,
                author_override,
            )?;
            write_overrides(
                &mut zip,
                &opts,
                &source_dir,
                &content,
                &HashSet::new(),
                progress,
                cancelled,
                false,
            )?;
        }
        ExportFormat::Modrinth => {
            // 反查命中的 mods 走 files[]，不再进 overrides（避免重复）。
            let resolved_rel: HashSet<&str> = resolved.keys().map(|s| s.as_str()).collect();
            write_mr_index(
                &mut zip,
                &opts,
                instance,
                &resolved,
                &export_loader,
                export_loader_version.as_deref(),
                name_override,
                version_override,
            )?;
            write_overrides(
                &mut zip,
                &opts,
                &source_dir,
                &content,
                &resolved_rel,
                progress,
                cancelled,
                false,
            )?;
        }
        ExportFormat::Qomicex => {
            // 反查命中的 mods 走 qmodpack.index.json files[]（不打包本体）；
            // 未命中的 mods 兜底进 overrides。非 mod 文件全打包（高压缩）。
            let resolved_rel: HashSet<&str> = resolved.keys().map(|s| s.as_str()).collect();
            // 为清单收集已解析文件的 sha1 + size（CF 反查结果无哈希，需读文件）
            let mut mod_sha1s: HashMap<String, String> = HashMap::new();
            let mut mod_sizes: HashMap<String, u64> = HashMap::new();
            for e in &lookup_candidates {
                if !resolved.contains_key(&e.rel) {
                    continue;
                }
                if let (Ok(hash), Ok(size)) = (
                    sha1_file_hex(&e.abs),
                    std::fs::metadata(&e.abs).map(|m| m.len()),
                ) {
                    mod_sha1s.insert(e.rel.clone(), hash);
                    mod_sizes.insert(e.rel.clone(), size);
                }
            }
            write_qml_index(
                &mut zip,
                &opts,
                instance,
                &resolved,
                &mod_sha1s,
                &mod_sizes,
                name_override,
                version_override,
                author_override,
            )?;
            write_overrides(
                &mut zip,
                &opts,
                &source_dir,
                &content,
                &resolved_rel,
                progress,
                cancelled,
                true,
            )?;
            // 实例设置随包走，但只写脱敏子集（不含 javaPath/分组/统计）。
            // 导入时释放到 `versions/{name}`，读取时会被逐键采纳。
            write_instance_config_override(&mut zip, &opts, instance)?;
        }
    }
    progress(ExportProgress {
        stage: "packing",
        percent: 100.0,
        current_file: None,
    });

    let bytes = zip
        .finish()
        .map_err(|e| format!("生成 zip 失败: {e}"))?
        .into_inner();
    Ok(bytes)
}

/// 构建 `.qmodpack2` 导出字节（v2）。
///
/// 收集/排除规则沿用 `content`（调用方已按 include_files 过滤）；额外 v2 排除规则在
/// `modpack_v2::collect_v2_files` 中处理。反查复用 `mr_reverse_lookup`/`cf_reverse_lookup`。
#[allow(clippy::too_many_arguments)]
async fn build_export_qmodpack2<P: FnMut(ExportProgress)>(
    core: &Arc<GameCore>,
    cf_api_key: &str,
    instance: &GameInstance,
    source_dir: &Path,
    content: &[ContentEntry],
    name_override: Option<&str>,
    version_override: Option<&str>,
    author_override: Option<&str>,
    opts: &Qmodpack2Options,
    progress: &mut P,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>, String> {
    use crate::services::modpack_v2;

    // 1. 构建元数据（自动检测 + 手工覆写合并）
    let mut meta = modpack_v2::V2Meta::default();
    let auto = auto_v2_meta(instance, source_dir);
    meta.name = meta_override(name_override, &auto.name);
    meta.version = meta_override(version_override, &auto.version);
    let author = meta_override(author_override, &auto.raw_author);
    meta.author = if author.trim().is_empty() {
        None
    } else {
        Some(author)
    };
    meta.description = auto.description.clone();
    meta.max_memory = auto.max_memory;
    meta.jvm_args = auto.jvm_args.clone();
    meta.components = auto.components.clone();
    meta.icon = auto.icon.clone();
    meta.patches = auto.patches.clone();
    meta.libraries = auto.libraries.clone();
    if let Some(manual) = &opts.meta {
        // 手工高级设置：非空字段覆盖自动检测
        if !manual.name.trim().is_empty() {
            meta.name = manual.name.clone();
        }
        if !manual.version.trim().is_empty() {
            meta.version = manual.version.clone();
        }
        if let Some(a) = manual.author.as_deref().filter(|s| !s.trim().is_empty()) {
            meta.author = Some(a.trim().to_string());
        }
        if manual
            .description
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            meta.description = manual.description.clone();
        }
        if manual.max_memory.is_some() {
            meta.max_memory = manual.max_memory;
        }
        if !manual.jvm_args.is_empty() {
            meta.jvm_args = manual.jvm_args.clone();
        }
        if !manual.components.is_empty() {
            meta.components = manual.components.clone();
        }
        if !manual.patches.is_empty() {
            meta.patches = manual.patches.clone();
        }
        if !manual.libraries.is_empty() {
            meta.libraries = manual.libraries.clone();
        }
        if manual.icon.is_some() {
            meta.icon = manual.icon.clone();
        }
    }
    // 2. 反查适配：复用 mr/cf reverse lookup
    struct CoreLookup<'a> {
        core: &'a Arc<GameCore>,
        cf_api_key: &'a str,
        cancelled: &'a AtomicBool,
    }
    impl<'a> modpack_v2::V2Lookup for CoreLookup<'a> {
        fn lookup<'b>(
            &'b self,
            _root: &'b Path,
            units: &'b [modpack_v2::LookupUnit],
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<
                            (
                                HashMap<String, modpack_v2::V2LookupHit>,
                                HashMap<String, modpack_v2::V2LookupHit>,
                            ),
                            String,
                        >,
                    > + Send
                    + 'b,
            >,
        > {
            Box::pin(async move {
                let mut entries: Vec<ContentEntry> = Vec::new();
                for u in units {
                    entries.push(ContentEntry {
                        rel: u.rel.clone(),
                        abs: u.abs.clone(),
                        is_dir: false,
                    });
                }
                let mut noop = |_p: ExportProgress| {};
                let cancel = self.cancelled;
                let mut mr_hits: HashMap<String, modpack_v2::V2LookupHit> = HashMap::new();
                let mut cf_hits: HashMap<String, modpack_v2::V2LookupHit> = HashMap::new();
                // 反查候选过滤：mods/*.jar 与 resourcepacks/shaderpacks 单元
                let cands: Vec<ContentEntry> = entries
                    .into_iter()
                    .filter(|e| {
                        (e.rel.starts_with("mods/") && e.rel.ends_with(".jar"))
                            || e.rel.starts_with("resourcepacks/")
                            || e.rel.starts_with("shaderpacks/")
                    })
                    .collect();
                if cands.is_empty() {
                    return Ok((mr_hits, cf_hits));
                }
                let resolved_mr =
                    match mr_reverse_lookup(self.core, &cands, &mut noop, cancel).await {
                        Ok(r) => r,
                        Err(e) => {
                            eprintln!("[ModpackExport] v2 Modrinth hash lookup skipped: {e}");
                            HashMap::new()
                        }
                    };
                let mut resolved_cf_entries: Vec<ContentEntry> = Vec::new();
                for e in &cands {
                    if let Some(m) = resolved_mr.get(&e.rel) {
                        if let (Some(url), Some(sha1)) =
                            (m.mr_download_url.clone(), m.mr_sha1.clone())
                        {
                            mr_hits.insert(
                                e.rel.clone(),
                                modpack_v2::V2LookupHit::from_mr(
                                    url,
                                    sha1,
                                    m.mr_size.unwrap_or(0) as u64,
                                    None,
                                ),
                            );
                        }
                    } else {
                        resolved_cf_entries.push(e.clone());
                    }
                }
                if !resolved_cf_entries.is_empty() {
                    match cf_reverse_lookup(
                        self.core,
                        self.cf_api_key,
                        &resolved_cf_entries,
                        &mut noop,
                        cancel,
                    )
                    .await
                    {
                        Ok(cf) => {
                            for (rel, m) in cf {
                                if let (Some(pid), Some(fid)) = (m.cf_project_id, m.cf_file_id) {
                                    // CF 指纹：对命中文件按 CurseForge 算法计算（与 API 一致）；
                                    // 读文件失败则留空，写清单时省略 hash 字段（verify 要求十进制串）。
                                    let fingerprint = resolved_cf_entries
                                        .iter()
                                        .find(|e| e.rel == rel)
                                        .and_then(|e| std::fs::read(&e.abs).ok())
                                        .map(|data| {
                                            qomicex_core::util::murmurhash2::curse_forge_fingerprint(
                                                &data,
                                            )
                                            .to_string()
                                        })
                                        .unwrap_or_default();
                                    cf_hits.insert(
                                        rel,
                                        modpack_v2::V2LookupHit::from_cf(
                                            pid as u64,
                                            fid as u64,
                                            None,
                                            fingerprint,
                                            None,
                                        ),
                                    );
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!("[ModpackExport] v2 CF fingerprint lookup skipped: {e}");
                        }
                    }
                }
                Ok((mr_hits, cf_hits))
            })
        }
    }

    // 3. 准备输入文件列表（相对路径 + 绝对路径；排目录）
    let mut all_files: Vec<(String, PathBuf)> = Vec::new();
    for e in content {
        if e.is_dir {
            continue;
        }
        all_files.push((e.rel.clone(), e.abs.clone()));
    }
    all_files.sort_by(|a, b| a.0.cmp(&b.0));

    // 4. 打包
    let lookup_impl = CoreLookup {
        core,
        cf_api_key,
        cancelled,
    };
    let mut progress_cb = |stage: &'static str, action: String| {
        let percent = match stage {
            "lookup" => 10.0,
            "preprocess" => 30.0,
            "compress" => 70.0,
            _ => 50.0,
        };
        progress(ExportProgress {
            stage,
            percent,
            current_file: if action.is_empty() {
                None
            } else {
                Some(action)
            },
        });
    };
    let pack_opts = modpack_v2::PackV2Options {
        saves_sbk: opts.saves_sbk,
        optimize_resourcepacks: opts.optimize_resourcepacks,
        minify_shaderpacks: opts.minify_shaderpacks,
        no_lookup: opts.no_lookup,
    };
    let bytes = modpack_v2::pack_v2(
        source_dir,
        &instance.name,
        &all_files,
        &meta,
        &pack_opts,
        if opts.no_lookup {
            None
        } else {
            Some(&lookup_impl as &dyn modpack_v2::V2Lookup)
        },
        &mut progress_cb,
        cancelled,
    )
    .await?;

    // 5. 导出后 verify 自检（可跳过）
    if !opts.skip_verify {
        progress(ExportProgress {
            stage: "verify",
            percent: 95.0,
            current_file: Some("校验整合包".to_string()),
        });
        if let Err(e) = modpack_v2::verify_bytes(&bytes) {
            return Err(format!("导出后校验失败: {e}"));
        }
    }
    progress(ExportProgress {
        stage: "packing",
        percent: 100.0,
        current_file: None,
    });
    Ok(bytes)
}

/// 自动检测的 v2 元数据（从 `qomicex.json` + 实例目录 + 版本 JSON）。
struct AutoV2Meta {
    name: String,
    version: String,
    raw_author: String,
    description: Option<String>,
    max_memory: Option<u32>,
    jvm_args: Vec<String>,
    components: Vec<crate::services::modpack_v2::Component>,
    icon: Option<(String, Vec<u8>)>,
    patches: Vec<(String, String, Vec<u8>)>,
    libraries: Vec<(String, Vec<u8>)>,
}

fn auto_v2_meta(instance: &GameInstance, source_dir: &Path) -> AutoV2Meta {
    use crate::services::modpack_v2::{Component, ComponentSource};
    let name = instance
        .modpack_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&instance.name)
        .to_string();
    let version = instance
        .modpack_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("1.0.0")
        .to_string();
    let raw_author = instance.modpack_author.clone().unwrap_or_default();
    let description = instance
        .modpack_summary
        .clone()
        .filter(|s| !s.trim().is_empty());

    // 读 qomicex.json 的 jvmArgs / maxMemory（可能不存在）
    let mut jvm_args: Vec<String> = Vec::new();
    let mut max_memory: Option<u32> = None;
    if let Ok(text) =
        std::fs::read_to_string(source_dir.join(crate::services::instance_config::CONFIG_FILE))
    {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(arr) = v.get("jvmArgs").and_then(|a| a.as_array()) {
                jvm_args = arr
                    .iter()
                    .filter_map(|x| x.as_str())
                    .map(str::to_string)
                    .collect();
            } else if let Some(s) = v.get("jvmArgs").and_then(|a| a.as_str()) {
                jvm_args = split_jvm_args(s);
            }
            if let Some(m) = v.get("maxMemory").and_then(|m| m.as_u64()) {
                max_memory = Some(m as u32);
            }
        }
    }
    if max_memory.is_none() && instance.max_memory > 0 {
        max_memory = Some(instance.max_memory as u32);
    }
    if jvm_args.is_empty() {
        if let Some(s) = instance
            .jvm_args
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            jvm_args = split_jvm_args(s);
        }
    }

    // icon：实例目录下的 icon.png（若有）
    let mut icon: Option<(String, Vec<u8>)> = None;
    let icon_path = source_dir.join("icon.png");
    if let Ok(data) = std::fs::read(&icon_path) {
        if !data.is_empty() {
            icon = Some(("icon.png".to_string(), data));
        }
    }

    // components：按实例 loader/gameVersion 生成
    let mut components: Vec<Component> = Vec::new();
    let gv = instance.game_version.trim();
    if !gv.is_empty() {
        components.push(Component {
            uid: "net.minecraft".to_string(),
            version: gv.to_string(),
            source: ComponentSource::Remote,
            patch: None,
            dependency_only: None,
        });
    }
    if let Some(lv) = instance
        .loader
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let lower = lv.to_ascii_lowercase();
        let uid = match lower.as_str() {
            "neoforge" => "net.neoforged",
            "forge" => "net.minecraftforge",
            "fabric" => "net.fabricmc.fabric-loader",
            "quilt" => "org.quiltmc.quilt-loader",
            "liteloader" => "net.minecraft.liteloader",
            "optifine" => "net.optifine",
            other => other,
        };
        components.push(Component {
            uid: uid.to_string(),
            version: instance.loader_version.clone().unwrap_or_default(),
            source: ComponentSource::Remote,
            patch: None,
            dependency_only: None,
        });
    }

    // patches：实例目录下的 patches/*.json（作为 local 组件补丁）——仅收集，不自动挂组件
    let mut patches: Vec<(String, String, Vec<u8>)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(source_dir.join("patches")) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") || !p.is_file() {
                continue;
            }
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Ok(data) = std::fs::read(&p) {
                patches.push((stem.to_string(), format!("patches/{stem}.json"), data));
            }
        }
    }

    // libraries：实例版本 JSON 里 url 为空的库（启动器无法下载 → 内嵌）
    // 版本 JSON 恒在 {gameDir}/versions/{name}/{name}.json；共享库恒在 {gameDir}/libraries
    let mut libraries: Vec<(String, Vec<u8>)> = Vec::new();
    let isolation = instance
        .version_isolation
        .unwrap_or_else(crate::settings::get_global_version_isolation);
    let game_root = if isolation {
        source_dir
            .parent()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
    } else {
        Some(source_dir.to_path_buf())
    };
    let shared_libraries = game_root.as_ref().map(|p| p.join("libraries"));
    let version_json_path = game_root.as_ref().map(|p| {
        p.join("versions")
            .join(&instance.name)
            .join(format!("{}.json", instance.name))
    });
    let mut seen_lib: HashSet<String> = HashSet::new();
    if let (Some(shared), Some(version_json_path)) = (shared_libraries, version_json_path) {
        if let Ok(text) = std::fs::read_to_string(&version_json_path) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(libs) = v.get("libraries").and_then(|l| l.as_array()) {
                    for l in libs {
                        let Some(maven_name) = l.get("name").and_then(|n| n.as_str()) else {
                            continue;
                        };
                        let art_url = l
                            .get("downloads")
                            .and_then(|d| d.get("artifact"))
                            .and_then(|a| a.get("url"))
                            .and_then(|u| u.as_str())
                            .unwrap_or("");
                        if !art_url.is_empty() {
                            continue;
                        }
                        let art_path = l
                            .get("downloads")
                            .and_then(|d| d.get("artifact"))
                            .and_then(|a| a.get("path"))
                            .and_then(|p| p.as_str())
                            .map(String::from)
                            .unwrap_or_else(|| {
                                qomicex_core::util::lib_helper::maven_to_path(maven_name)
                            });
                        if art_path.is_empty() || !seen_lib.insert(art_path.clone()) {
                            continue;
                        }
                        let cand =
                            shared.join(art_path.replace('/', std::path::MAIN_SEPARATOR_STR));
                        if let Ok(data) = std::fs::read(&cand) {
                            libraries.push((art_path, data));
                        }
                    }
                }
            }
        }
    }

    AutoV2Meta {
        name,
        version,
        raw_author,
        description,
        max_memory,
        jvm_args,
        components,
        icon,
        patches,
        libraries,
    }
}

fn split_jvm_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote: Option<char> = None;
    for c in s.chars() {
        if let Some(q) = in_quote {
            if c == q {
                in_quote = None;
            } else {
                cur.push(c);
            }
            continue;
        }
        match c {
            '"' | '\'' => in_quote = Some(c),
            ' ' | '\t' | '\n' | '\r' => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

// ---------------------------------------------------------------------------
// 内容收集
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ContentEntry {
    /// 相对路径（`/` 分隔）。
    rel: String,
    /// 绝对路径。
    abs: PathBuf,
    is_dir: bool,
}

/// 实例内容源目录（版本隔离 → `{gameDir}/versions/{name}`，否则 `{gameDir}`）。
fn instance_source_dir(instance: &GameInstance) -> PathBuf {
    let game_dir = Path::new(&instance.game_dir);
    if instance
        .version_isolation
        .unwrap_or_else(crate::settings::get_global_version_isolation)
    {
        game_dir.join("versions").join(&instance.name)
    } else {
        game_dir.to_path_buf()
    }
}

/// 列出实例可导出的完整文件树（供前端勾选展示）。
///
/// 与导出共用同一收集逻辑：排除版本 json/jar、`EXCLUDED_DIRS`、
/// 账户缓存。saves/screenshots 保留（是否导出由前端勾选/白名单决定）。
pub fn list_export_tree(instance: &GameInstance) -> Result<Vec<ExportTreeNode>, String> {
    let source_dir = instance_source_dir(instance);
    if !source_dir.is_dir() {
        return Err(format!("实例目录不存在：{}", source_dir.to_string_lossy()));
    }
    collect_export_tree(&source_dir, &instance.name)
}

/// 递归收集文件树。目录节点累计 `size`/`file_count`，排除项不进入树。
fn collect_export_tree(root: &Path, version_dir_name: &str) -> Result<Vec<ExportTreeNode>, String> {
    let version_json = format!("{version_dir_name}.json");
    let version_jar = format!("{version_dir_name}.jar");

    fn walk(
        dir: &Path,
        rel_dir: &str,
        version_json: &str,
        version_jar: &str,
    ) -> Result<Vec<ExportTreeNode>, String> {
        let entries = std::fs::read_dir(dir).map_err(|e| format!("读取目录失败 {dir:?}: {e}"))?;
        let mut nodes = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let rel = if rel_dir.is_empty() {
                name.clone()
            } else {
                format!("{rel_dir}/{name}")
            };
            let file_type = entry
                .file_type()
                .map_err(|e| format!("读取文件类型失败 {path:?}: {e}"))?;
            if file_type.is_dir() {
                let lower = name.to_ascii_lowercase();
                if EXCLUDED_DIRS.iter().any(|d| lower == *d) {
                    continue;
                }
                // 信雅互联（Sinytra Connector）生成的临时目录：不是正式模组文件，
                // 所有导出格式与文件树一律跳过（其子树也不再递归）。
                if lower == ".connector" && rel_dir.eq_ignore_ascii_case("mods") {
                    continue;
                }
                let children = walk(&path, &rel, version_json, version_jar)?;
                let size: u64 = children.iter().map(|c| c.size).sum();
                let file_count: u64 = children.iter().map(|c| c.file_count).sum();
                nodes.push(ExportTreeNode {
                    name,
                    path: rel,
                    kind: NodeKind::Dir,
                    size,
                    file_count,
                    children,
                });
            } else if file_type.is_file() {
                // 实例独立配置可能位于 `versions/{name}/`（非隔离开实例导出根目录时
                // 是嵌套的），必须全树排除；Qomicex 格式随后单独写脱敏 override。
                if name.eq_ignore_ascii_case(instance_config::CONFIG_FILE) {
                    continue;
                }
                // 排除版本 json/jar（仅根目录）与账户缓存
                if rel_dir.is_empty() {
                    if name == version_json || name == version_jar {
                        continue;
                    }
                    if EXCLUDED_ROOT_FILES
                        .iter()
                        .any(|f| name.eq_ignore_ascii_case(f))
                    {
                        continue;
                    }
                }
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                nodes.push(ExportTreeNode {
                    name,
                    path: rel,
                    kind: NodeKind::File,
                    size,
                    file_count: 1,
                    children: Vec::new(),
                });
            }
        }
        Ok(nodes)
    }

    walk(root, "", &version_json, &version_jar)
}

/// 树先序展平为内容条目（目录在前，文件在后；父目录先于子文件）。
fn flatten_tree(root: &Path, nodes: &[ExportTreeNode], out: &mut Vec<ContentEntry>) {
    for n in nodes {
        let abs = root.join(&n.path);
        if n.kind == NodeKind::Dir {
            out.push(ContentEntry {
                rel: n.path.clone(),
                abs: abs.clone(),
                is_dir: true,
            });
            flatten_tree(root, &n.children, out);
        } else {
            out.push(ContentEntry {
                rel: n.path.clone(),
                abs,
                is_dir: false,
            });
        }
    }
}

/// 反查候选集：`mods/*.jar` 与 `resourcepacks/`、`shaderpacks/` 的顶层文件。
///
/// 目录包（`resourcepacks/MyPack/...`）与嵌套子目录没有单一可哈希文件，
/// 不进候选集，导出时整体落入 overrides。顺序与 `content` 一致。
fn lookup_candidates(content: &[ContentEntry]) -> Vec<ContentEntry> {
    const PACK_DIRS: &[&str] = &["resourcepacks/", "shaderpacks/"];
    content
        .iter()
        .filter(|e| {
            if e.is_dir {
                return false;
            }
            if e.rel.starts_with("mods/") {
                // 只认 mods 目录下的直接 .jar（嵌套子目录不算 mod）
                return e.rel.ends_with(".jar") && !e.rel["mods/".len()..].contains('/');
            }
            PACK_DIRS.iter().any(|prefix| {
                e.rel
                    .strip_prefix(prefix)
                    .is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))
            })
        })
        .cloned()
        .collect()
}

/// 按包含白名单过滤内容条目：文件必须命中白名单；目录仅当其子树
/// 存在命中文件时保留（保证 zip 路径完整）。
fn filter_by_include(content: Vec<ContentEntry>, include: &HashSet<String>) -> Vec<ContentEntry> {
    content
        .into_iter()
        .filter(|e| {
            if e.is_dir {
                let prefix = format!("{}/", e.rel);
                include.iter().any(|p| p.starts_with(&prefix))
            } else {
                include.contains(&e.rel)
            }
        })
        .collect()
}

fn collect_content(
    root: &Path,
    version_dir_name: &str,
    include_saves: bool,
    include_screenshots: bool,
    include_files: Option<&HashSet<String>>,
    out: &mut Vec<ContentEntry>,
) -> Result<(), String> {
    let tree = collect_export_tree(root, version_dir_name)?;
    flatten_tree(root, &tree, out);

    if let Some(include) = include_files {
        // 白名单模式：包含内容由白名单唯一决定
        let filtered = filter_by_include(std::mem::take(out), include);
        *out = filtered;
        return Ok(());
    }

    // 旧语义（无白名单）：saves/screenshots 由独立开关控制（默认排除）
    out.retain(|e| {
        let top = e.rel.split('/').next().unwrap_or("");
        if top.eq_ignore_ascii_case("saves") {
            return include_saves;
        }
        if top.eq_ignore_ascii_case("screenshots") {
            return include_screenshots;
        }
        true
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// 反查
// ---------------------------------------------------------------------------

/// 反查结果：相对路径 → 源信息。
struct ResolvedMod {
    /// CurseForge：projectID/fileID；Modrinth：下载 URL 等（见字段）。
    cf_project_id: Option<i32>,
    cf_file_id: Option<i32>,
    mr_sha1: Option<String>,
    mr_download_url: Option<String>,
    mr_size: Option<i64>,
}

async fn cf_reverse_lookup<P: FnMut(ExportProgress)>(
    core: &Arc<GameCore>,
    cf_api_key: &str,
    mod_jars: &[ContentEntry],
    progress: &mut P,
    cancelled: &AtomicBool,
) -> Result<HashMap<String, ResolvedMod>, String> {
    let cf = core.create_curseforge_source(cf_api_key);
    let n = mod_jars.len().max(1) as f64;
    let mut fingerprints: Vec<i64> = Vec::with_capacity(mod_jars.len());
    // 阶段 1a：计算指纹（0-15）
    for (i, e) in mod_jars.iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err(EXPORT_CANCELLED_MSG.to_string());
        }
        let bytes =
            std::fs::read(&e.abs).map_err(|err| format!("读取 mod 失败 {}: {err}", e.rel))?;
        fingerprints.push(curse_forge_fingerprint(&bytes));
        progress(ExportProgress {
            stage: "lookup",
            percent: 15.0 * (i as f64 + 1.0) / n,
            current_file: Some(e.rel.clone()),
        });
    }

    let mut found: HashMap<i64, (i32, i32)> = HashMap::new();
    // 阶段 1b：分批反查（15-30）
    let chunks: Vec<&[i64]> = fingerprints.chunks(LOOKUP_BATCH).collect();
    let cn = chunks.len().max(1) as f64;
    for (i, chunk) in chunks.iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err(EXPORT_CANCELLED_MSG.to_string());
        }
        let matches = cf
            .get_fingerprint_matches(chunk)
            .await
            .map_err(|e| format!("CurseForge 指纹反查失败: {e}"))?;
        for m in matches {
            if let Some(file) = m.file {
                if file.is_available {
                    found.insert(m.fingerprint, (file.mod_id as i32, file.file_id as i32));
                }
            }
        }
        progress(ExportProgress {
            stage: "lookup",
            percent: 15.0 + 15.0 * (i as f64 + 1.0) / cn,
            current_file: None,
        });
    }

    let mut resolved = HashMap::new();
    for (e, fp) in mod_jars.iter().zip(fingerprints) {
        if let Some((pid, fid)) = found.get(&fp) {
            resolved.insert(
                e.rel.clone(),
                ResolvedMod {
                    cf_project_id: Some(*pid),
                    cf_file_id: Some(*fid),
                    mr_sha1: None,
                    mr_download_url: None,
                    mr_size: None,
                },
            );
        }
    }
    Ok(resolved)
}

/// 一次性（整包在内存）计算 SHA-1 的小写十六进制串。
///
/// 只保留给测试当参照物：两条导出哈希路径都已换成流式的 [`sha1_file_hex`]，
/// 保留它整天价 `fs::read` 会诱使后人再走一遍"先读整个 jar 再哈希"的老路。
#[cfg(test)]
fn sha1_hex(data: &[u8]) -> String {
    let digest = Sha1::digest(data);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// 流式计算文件 SHA-1 的小写十六进制串。
///
/// 实现已收敛到 `qomicex_core::util::file_helper::sha1_file_hex`（64KiB 流式）；
/// 这里保留同名导出，整合包导出/更新清单的调用点不变。
pub(crate) use qomicex_core::util::file_helper::sha1_file_hex;

async fn mr_reverse_lookup<P: FnMut(ExportProgress)>(
    core: &Arc<GameCore>,
    mod_jars: &[ContentEntry],
    progress: &mut P,
    cancelled: &AtomicBool,
) -> Result<HashMap<String, ResolvedMod>, String> {
    let mr = core.create_modrinth_source();
    let n = mod_jars.len().max(1) as f64;
    let mut sha1s: Vec<String> = Vec::with_capacity(mod_jars.len());
    // 阶段 1a：计算哈希（0-15）
    for (i, e) in mod_jars.iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err(EXPORT_CANCELLED_MSG.to_string());
        }
        let hash =
            sha1_file_hex(&e.abs).map_err(|err| format!("读取 mod 失败 {}: {err}", e.rel))?;
        sha1s.push(hash);
        progress(ExportProgress {
            stage: "lookup",
            percent: 15.0 * (i as f64 + 1.0) / n,
            current_file: Some(e.rel.clone()),
        });
    }

    let mut resolved = HashMap::new();
    // 阶段 1b：分批反查（15-30）
    let chunks: Vec<&[String]> = sha1s.chunks(LOOKUP_BATCH).collect();
    let cn = chunks.len().max(1) as f64;
    for (i, chunk) in chunks.iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err(EXPORT_CANCELLED_MSG.to_string());
        }
        let dict = mr
            .get_project_versions_from_hashes_dict(chunk)
            .await
            .map_err(|e| format!("Modrinth 哈希反查失败: {e}"))?;
        for (hash, version) in dict {
            // 在版本文件里挑 sha1 与本次哈希一致的文件（优先 primary）。
            let matched = version.files.as_deref().and_then(|files| {
                files
                    .iter()
                    .find(|f| {
                        f.hashes.as_ref().and_then(|h| h.sha1.as_deref()) == Some(hash.as_str())
                    })
                    .or_else(|| files.iter().find(|f| f.is_primary))
            });
            if let Some(f) = matched {
                resolved.insert(
                    hash.clone(),
                    ResolvedMod {
                        cf_project_id: None,
                        cf_file_id: None,
                        mr_sha1: Some(hash.clone()),
                        mr_download_url: Some(f.download_url.clone()),
                        mr_size: Some(f.size),
                    },
                );
            }
        }
        progress(ExportProgress {
            stage: "lookup",
            percent: 15.0 + 15.0 * (i as f64 + 1.0) / cn,
            current_file: None,
        });
    }

    // 反查结果按文件名归位（dict 键为哈希，需回填到 mod 相对路径）。
    let mut by_path: HashMap<String, ResolvedMod> = HashMap::new();
    for (e, sha) in mod_jars.iter().zip(sha1s) {
        if let Some(m) = resolved.get(&sha) {
            by_path.insert(
                e.rel.clone(),
                ResolvedMod {
                    cf_project_id: None,
                    cf_file_id: None,
                    mr_sha1: m.mr_sha1.clone(),
                    mr_download_url: m.mr_download_url.clone(),
                    mr_size: m.mr_size,
                },
            );
        }
    }
    Ok(by_path)
}

// ---------------------------------------------------------------------------
// 清单与 zip 写入
// ---------------------------------------------------------------------------

/// 元数据覆盖解析：请求值 trim 非空时优先，否则回退实例值。
fn meta_override(value: Option<&str>, fallback: &str) -> String {
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => v.to_string(),
        None => fallback.to_string(),
    }
}

fn write_cf_manifest<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    opts: &SimpleFileOptions,
    instance: &GameInstance,
    resolved: &HashMap<String, ResolvedMod>,
    loader: &str,
    loader_version: Option<&str>,
    name_override: Option<&str>,
    version_override: Option<&str>,
    author_override: Option<&str>,
) -> Result<(), String> {
    let loader_id = match loader_version {
        Some(v) if !loader.is_empty() && !v.is_empty() => format!("{loader}-{v}"),
        _ if !loader.is_empty() => loader.to_string(),
        _ => String::new(),
    };
    let mut mod_loaders = serde_json::Map::new();
    if !loader_id.is_empty() {
        mod_loaders.insert("id".to_string(), serde_json::Value::String(loader_id));
        mod_loaders.insert("primary".to_string(), serde_json::Value::Bool(true));
    }

    let files: Vec<serde_json::Value> = resolved
        .iter()
        .filter_map(|(rel, m)| {
            let pid = m.cf_project_id?;
            let fid = m.cf_file_id?;
            let mut entry = serde_json::json!({
                "projectID": pid,
                "fileID": fid,
                "required": true,
            });
            // 非 mods 目标（resourcepacks/shaderpacks）附带本地相对路径；CF 规范无此字段，
            // 其他启动器忽略，本启动器按它还原落盘位置。
            if !rel.starts_with("mods/") {
                entry["path"] = serde_json::Value::String(rel.clone());
            }
            Some(entry)
        })
        .collect();

    let default_name = instance
        .modpack_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(&instance.name);
    let default_version = instance
        .modpack_version
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("1.0.0");
    let default_author = instance.modpack_author.as_deref().unwrap_or("");

    let manifest = serde_json::json!({
        "minecraft": {
            "version": instance.game_version,
            "modLoaders": [mod_loaders],
        },
        "manifestType": "minecraftModpack",
        "manifestVersion": 1,
        "name": meta_override(name_override, default_name),
        "version": meta_override(version_override, default_version),
        "author": meta_override(author_override, default_author),
        "files": files,
        "overrides": "overrides",
    });

    zip.start_file("manifest.json", *opts)
        .map_err(|e| format!("写入 manifest.json 失败: {e}"))?;
    zip.write_all(
        serde_json::to_string_pretty(&manifest)
            .unwrap_or_default()
            .as_bytes(),
    )
    .map_err(|e| format!("写入 manifest.json 失败: {e}"))?;
    Ok(())
}

fn write_mr_index<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    opts: &SimpleFileOptions,
    instance: &GameInstance,
    resolved: &HashMap<String, ResolvedMod>,
    loader: &str,
    loader_version: Option<&str>,
    name_override: Option<&str>,
    version_override: Option<&str>,
) -> Result<(), String> {
    // dependencies：minecraft + 加载器（mrpack 键：fabric-loader/quilt-loader/forge/neoforge）
    let mut deps = serde_json::Map::new();
    deps.insert(
        "minecraft".to_string(),
        serde_json::Value::String(instance.game_version.clone()),
    );
    if !loader.is_empty() {
        let loader_lower = loader.to_ascii_lowercase();
        let key = match loader_lower.as_str() {
            "fabric" => "fabric-loader",
            "quilt" => "quilt-loader",
            other => other,
        };
        if let Some(lv) = loader_version.filter(|v| !v.is_empty()) {
            deps.insert(key.to_string(), serde_json::Value::String(lv.to_string()));
        }
    }

    let files: Vec<serde_json::Value> = resolved
        .iter()
        .filter_map(|(path, m)| {
            let sha1 = m.mr_sha1.clone()?;
            let url = m.mr_download_url.clone()?;
            Some(serde_json::json!({
                "path": path,
                "hashes": { "sha1": sha1 },
                "env": { "client": "required", "server": "optional" },
                "downloads": [url],
                "fileSize": m.mr_size.unwrap_or(0),
            }))
        })
        .collect();

    let default_name = instance
        .modpack_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(&instance.name);
    let default_version = instance
        .modpack_version
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("1.0.0");

    let index = serde_json::json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": meta_override(version_override, default_version),
        "name": meta_override(name_override, default_name),
        "summary": instance.modpack_summary.clone().unwrap_or_default(),
        "files": files,
        "dependencies": deps,
        "overrides": "overrides",
    });

    zip.start_file("modrinth.index.json", *opts)
        .map_err(|e| format!("写入 modrinth.index.json 失败: {e}"))?;
    zip.write_all(
        serde_json::to_string_pretty(&index)
            .unwrap_or_default()
            .as_bytes(),
    )
    .map_err(|e| format!("写入 modrinth.index.json 失败: {e}"))?;
    Ok(())
}

/// 写入 Qomicex 格式清单 `qmodpack.index.json`。
///
/// 与 mrpack 同思路但来源更宽：resolved mods 只记录引用（Modrinth 直链
/// 或 CurseForge projectID:fileID），不打包本体；`mod_sha1s`/`mod_sizes`
/// 供完整性校验与显示。
fn write_qml_index<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    opts: &SimpleFileOptions,
    instance: &GameInstance,
    resolved: &HashMap<String, ResolvedMod>,
    mod_sha1s: &HashMap<String, String>,
    mod_sizes: &HashMap<String, u64>,
    name_override: Option<&str>,
    version_override: Option<&str>,
    author_override: Option<&str>,
) -> Result<(), String> {
    let default_name = instance
        .modpack_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(&instance.name);
    let default_version = instance
        .modpack_version
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("1.0.0");
    let default_author = instance.modpack_author.as_deref().unwrap_or("");

    let mut files = Vec::new();
    for (path, m) in resolved {
        let mut entry = serde_json::Map::new();
        entry.insert("path".to_string(), serde_json::Value::String(path.clone()));
        if let Some(sha1) = mod_sha1s.get(path) {
            entry.insert("sha1".to_string(), serde_json::Value::String(sha1.clone()));
        }
        if let Some(size) = mod_sizes.get(path) {
            entry.insert("size".to_string(), serde_json::Value::from(*size as i64));
        }
        if let (Some(url), Some(_sha1)) = (m.mr_download_url.as_deref(), m.mr_sha1.as_deref()) {
            entry.insert(
                "source".to_string(),
                serde_json::Value::String("modrinth".into()),
            );
            entry.insert("downloads".to_string(), serde_json::json!([url]));
        } else if let (Some(pid), Some(fid)) = (m.cf_project_id, m.cf_file_id) {
            entry.insert(
                "source".to_string(),
                serde_json::Value::String("curseforge".into()),
            );
            entry.insert("projectId".to_string(), serde_json::Value::from(pid));
            entry.insert("fileId".to_string(), serde_json::Value::from(fid));
            // 旧读取器只认 path = projectId:fileId 占位；本地目标路径写进 sourcePath
            entry.insert(
                "path".to_string(),
                serde_json::Value::String(format!("{pid}:{fid}")),
            );
            entry.insert(
                "sourcePath".to_string(),
                serde_json::Value::String(path.clone()),
            );
        } else {
            // 反查信息不全（理论不可达：resolved 必有其一）——跳过该条，文件已在 overrides
            continue;
        }
        files.push(serde_json::Value::Object(entry));
    }

    let index = serde_json::json!({
        "formatVersion": 1,
        "game": "minecraft",
        "gameVersion": instance.game_version,
        "loader": instance.loader.clone().unwrap_or_default(),
        "loaderVersion": instance.loader_version.clone().unwrap_or_default(),
        "name": meta_override(name_override, default_name),
        "version": meta_override(version_override, default_version),
        "author": meta_override(author_override, default_author),
        "summary": instance.modpack_summary.clone().unwrap_or_default(),
        "files": files,
    });

    zip.start_file("qmodpack.index.json", *opts)
        .map_err(|e| format!("写入 qmodpack.index.json 失败: {e}"))?;
    zip.write_all(
        serde_json::to_string_pretty(&index)
            .unwrap_or_default()
            .as_bytes(),
    )
    .map_err(|e| format!("写入 qmodpack.index.json 失败: {e}"))?;
    Ok(())
}

/// 写入 `overrides/` 内容目录；`skip_rels` 内的是已入 files[] 的相对路径，跳过。
/// 逐文件回调进度（阶段 `packing`，35→100）并在每个文件前检查取消标志。
///
/// Qomicex 格式（`level9`）统一用 Deflated level 9：已压缩格式（png/zip 等）
/// 也参与 deflate，不再用 Stored。
fn write_instance_config_override<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    opts: &SimpleFileOptions,
    instance: &GameInstance,
) -> Result<(), String> {
    let map = instance_config::export_map(instance);
    if map.is_empty() {
        return Ok(());
    }
    let json = serde_json::to_string_pretty(&serde_json::Value::Object(map))
        .map_err(|e| format!("序列化实例设置失败: {e}"))?;
    zip.start_file(format!("overrides/{}", instance_config::CONFIG_FILE), *opts)
        .map_err(|e| format!("写入实例设置失败: {e}"))?;
    zip.write_all(json.as_bytes())
        .map_err(|e| format!("写入实例设置失败: {e}"))
}

/// `high_compression`（Qomicex 格式）：文本类文件用 Deflated level 9，
/// 已压缩格式（png/zip 等）用 Stored 避免二次压缩。
fn write_overrides<W: Write + std::io::Seek, P: FnMut(ExportProgress)>(
    zip: &mut ZipWriter<W>,
    opts: &SimpleFileOptions,
    _source_dir: &Path,
    content: &[ContentEntry],
    skip_rels: &HashSet<&str>,
    progress: &mut P,
    cancelled: &AtomicBool,
    level9: bool,
) -> Result<(), String> {
    let n = content.len().max(1) as f64;
    for (i, e) in content.iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err(EXPORT_CANCELLED_MSG.to_string());
        }
        let entry_name = format!("overrides/{}", e.rel);
        if skip_rels.contains(e.rel.as_str()) {
            continue;
        }
        let file_opts = if level9 && !e.is_dir {
            SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .compression_level(Some(9))
        } else {
            *opts
        };
        if e.is_dir {
            zip.add_directory(entry_name, *opts)
                .map_err(|err| format!("写入目录失败 {}: {err}", e.rel))?;
        } else {
            zip.start_file(entry_name, file_opts)
                .map_err(|err| format!("写入文件失败 {}: {err}", e.rel))?;
            let mut file = std::fs::File::open(&e.abs)
                .map_err(|err| format!("打开文件失败 {}: {err}", e.rel))?;
            std::io::copy(&mut file, zip)
                .map_err(|err| format!("写入文件失败 {}: {err}", e.rel))?;
        }
        progress(ExportProgress {
            stage: "packing",
            percent: 35.0 + 65.0 * (i as f64 + 1.0) / n,
            current_file: Some(e.rel.clone()),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use qomicex_core::util::murmurhash2::curse_forge_fingerprint;

    use super::{
        collect_export_tree, filter_by_include, flatten_tree, meta_override, sha1_file_hex,
        sha1_hex, ExportTreeNode,
    };

    /// 流式 `sha1_file_hex` 必须与整包 `sha1_hex` 逐字节一致。
    /// 这是整合包导出把反查阶段改成流式读取的正确性底线：Modrinth 按 sha1
    /// 反查版本，摘要差一个字符就会整个 mod 匹配不上、被降级打进 overrides。
    #[test]
    fn sha1_file_hex_matches_oneshot_digest() {
        let root = temp_root("sha1-stream");
        // 覆盖 0 字节、小于缓冲、跨多个 64KiB 缓冲、非对齐边界
        let cases: [(usize, u8); 4] = [
            (0, 0),
            (1024, 0x5A),
            (64 * 1024 * 3 + 7, 0x33),
            (65_537, 0x11),
        ];
        for (idx, (len, fill)) in cases.into_iter().enumerate() {
            let path = root.join(format!("blob-{idx}.bin"));
            std::fs::write(&path, vec![fill; len]).unwrap();
            let streaming = sha1_file_hex(&path).expect("streaming hash");
            let oneshot = sha1_hex(&std::fs::read(&path).unwrap());
            assert_eq!(
                streaming, oneshot,
                "size {len} fill {fill:#04x}: streaming {streaming} != oneshot {oneshot}"
            );
            assert_eq!(streaming.len(), 40, "sha1 hex must be 40 chars");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 空文件与不存在文件的语义：空文件仍是合法摘要，不存在则报错。
    #[test]
    fn sha1_file_hex_empty_and_missing() {
        let root = temp_root("sha1-edge");
        let empty = root.join("empty.bin");
        std::fs::write(&empty, b"").unwrap();
        // SHA-1("") = da39a3ee5e6b4b0d3255bfef95601890afd80709
        assert_eq!(
            sha1_file_hex(&empty).unwrap(),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );
        assert!(sha1_file_hex(&root.join("nope.bin")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
    /// 测试用临时根目录（按进程 id 隔离，避免并行测试冲突）。
    fn temp_root(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("qomicex-export-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &std::path::Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, bytes).unwrap();
    }

    fn find<'a>(nodes: &'a [ExportTreeNode], path: &str) -> Option<&'a ExportTreeNode> {
        for n in nodes {
            if n.path == path {
                return Some(n);
            }
            if let Some(found) = find(&n.children, path) {
                return Some(found);
            }
        }
        None
    }

    /// 构造典型实例目录并验证：排除项不出现、size/file_count 累计正确。
    #[test]
    fn collect_tree_excludes_and_aggregates() {
        let root = temp_root("tree");
        write(&root.join("1.20.1-Forge-47.1.0.json"), b"{}");
        write(&root.join("1.20.1-Forge-47.1.0.jar"), b"jar");
        write(&root.join("usercache.json"), b"[]");
        write(
            &root.join("qomicex.json"),
            br#"{"javaPath":"C:/local/javaw.exe"}"#,
        );
        write(
            &root.join("versions/Other/qomicex.json"),
            br#"{"javaPath":"C:/other/javaw.exe"}"#,
        );
        write(&root.join("mods/jei.jar"), &[0u8; 100]);
        write(&root.join("mods/sub/another.jar"), &[0u8; 50]);
        write(&root.join("resourcepacks/rp.zip"), &[0u8; 10]);
        write(&root.join("config/toml.toml"), b"x");
        write(&root.join("saves/world1/level.dat"), &[0u8; 7]);
        write(&root.join("screenshots/s.png"), &[0u8; 3]);
        write(&root.join("libraries/lib.jar"), &[0u8; 999]);

        let tree = collect_export_tree(&root, "1.20.1-Forge-47.1.0").unwrap();

        // 排除项不进入树
        assert!(find(&tree, "libraries").is_none(), "libraries 应被排除");
        assert!(find(&tree, "1.20.1-Forge-47.1.0.json").is_none());
        assert!(find(&tree, "1.20.1-Forge-47.1.0.jar").is_none());
        assert!(find(&tree, "usercache.json").is_none());
        assert!(
            find(&tree, "qomicex.json").is_none(),
            "实例独立配置不得原样进入 CF/MR/Qomicex overrides"
        );
        assert!(
            find(&tree, "versions/Other/qomicex.json").is_none(),
            "非隔离开实例导出根目录时，嵌套的其他实例配置也必须排除"
        );

        // saves/screenshots 保留（由前端勾选决定）
        let saves = find(&tree, "saves").expect("saves 应保留");
        assert_eq!(saves.file_count, 1);
        assert_eq!(saves.size, 7);
        assert!(find(&tree, "screenshots").is_some());

        // 目录累计 size/file_count 含子目录
        let mods = find(&tree, "mods").expect("mods 应存在");
        assert_eq!(mods.file_count, 2);
        assert_eq!(mods.size, 150);
        assert!(find(&tree, "mods/sub").is_some());
    }

    /// 白名单过滤：只保留命中的文件及其父目录链。
    #[test]
    fn filter_by_include_keeps_selected_and_ancestors() {
        let root = temp_root("filter");
        write(&root.join("mods/jei.jar"), &[0u8; 10]);
        write(&root.join("mods/sub/another.jar"), &[0u8; 20]);
        write(&root.join("config/x.toml"), b"x");
        write(&root.join("saves/world1/level.dat"), &[0u8; 5]);

        let tree = collect_export_tree(&root, "v").unwrap();
        let mut content = Vec::new();
        flatten_tree(&root, &tree, &mut content);

        let mut include = std::collections::HashSet::new();
        include.insert("mods/jei.jar".to_string());
        include.insert("saves/world1/level.dat".to_string());
        let filtered = filter_by_include(content, &include);

        let rels: Vec<&str> = filtered.iter().map(|e| e.rel.as_str()).collect();
        // 命中的文件 + 父目录链存在
        assert!(rels.contains(&"mods/jei.jar"));
        assert!(rels.contains(&"mods"));
        assert!(rels.contains(&"saves/world1/level.dat"));
        assert!(rels.contains(&"saves/world1"));
        assert!(rels.contains(&"saves"));
        // 未命中的子树不出现
        assert!(!rels.contains(&"mods/sub/another.jar"));
        assert!(!rels.contains(&"mods/sub"));
        assert!(!rels.contains(&"config/x.toml"));

        // 文件条目都带绝对路径
        for e in &filtered {
            if !e.is_dir {
                assert!(e.abs.is_file(), "{} 应为真实文件", e.rel);
            }
        }
    }

    /// 元数据覆盖：请求值 trim 非空优先，否则回退实例默认。
    #[test]
    fn meta_override_prefers_non_blank_request_value() {
        assert_eq!(meta_override(Some("  My Pack  "), "Fallback"), "My Pack");
        assert_eq!(meta_override(Some(""), "Fallback"), "Fallback");
        assert_eq!(meta_override(Some("   "), "Fallback"), "Fallback");
        assert_eq!(meta_override(None, "Fallback"), "Fallback");
        assert_eq!(meta_override(Some("1.2.3"), "1.0.0"), "1.2.3");
    }

    #[test]
    fn curse_forge_fingerprint_matches_reference_vectors() {
        assert_eq!(curse_forge_fingerprint(&[0x41; 1024]), 1_458_723_592);
        let range: Vec<u8> = (0u8..=255).collect();
        let mut data = Vec::new();
        for _ in 0..4 {
            data.extend_from_slice(&range);
        }
        assert_eq!(curse_forge_fingerprint(&data), 3_164_413_637);
        // 空白字节（9/10/13/32）被忽略
        assert_eq!(curse_forge_fingerprint(b"hello world\n"), 2_824_650_221);
    }

    #[test]
    fn curse_forge_fingerprint_is_uint32_range() {
        // CF API 的 fingerprints 字段为 UInt32（实测 400：超出 2^32-1 报错）。
        // core 返回 i64，但取值域仍是 [0, 2^32)；这里验证上界、非零，
        // 以及不同输入给出不同指纹。
        let fp = curse_forge_fingerprint(&[0xAB; 777]);
        assert!(fp > 0);
        assert!(fp <= u32::MAX as i64);
        assert_ne!(fp, curse_forge_fingerprint(&[0xAB; 778]));
    }
}
