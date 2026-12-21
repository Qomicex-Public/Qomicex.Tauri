// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `.qmodpack2` (v2) 整合包格式：解析、校验、打包（导出）、解包（安装）。
//!
//! 容器布局（外层 ZIP 全部 STORED）：
//! - `qmodpack.index.json`：顶层元数据 + `components` + `files.mr/cf` + `patches[]` + `libraries[]`
//! - `icon.png`（可选，`instance.icon` 指向）
//! - `patches/{uid}.json`、`libraries/{maven 相对路径}`
//! - `overrides/index.json` + `overrides/{mods,resourcepacks,shaderpacks,saves,files}.7z`
//!
//! 设计参考 `.qmodpack` v1 导出、原型 `qmodpackv2` 的行为与规范
//! （`D:\Project\tmp\qmodpackv2\docs`），但按主仓规范重写：
//! - 补丁链合并复用 `services::multimc::build_merged_version_json`；
//! - MR/CF 反查复用 `modpack_export` 的反查；
//! - 资源包无损预处理为本仓自研（zip 重压 + `oxipng` + JSON/shader minify）。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

pub const FORMAT: &str = "qmodpack2";
pub const FORMAT_VERSION: u32 = 2;

/// 7z 压缩字典（仅记录打包参数；解包不依赖）。
const DICT_SIZE: u64 = 64 << 20;

// ===========================================================================
// 模型（serde JSON 字段对齐规范）
// ===========================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PackIndex {
    pub format: String,
    pub format_version: u32,
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<InstanceInfo>,
    pub components: Vec<Component>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patches: Vec<PatchEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub libraries: Vec<LibraryEntry>,
    pub files: Files,
    pub overrides: String,
}

impl PackIndex {
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            format: FORMAT.to_string(),
            format_version: FORMAT_VERSION,
            name: name.into(),
            version: version.into(),
            description: None,
            author: None,
            instance: None,
            components: Vec::new(),
            patches: Vec::new(),
            libraries: Vec::new(),
            files: Files::default(),
            overrides: "overrides/index.json".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct InstanceInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_memory: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jvm_args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub uid: String,
    #[serde(default)]
    pub version: String,
    pub source: ComponentSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_only: Option<bool>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ComponentSource {
    Local,
    Remote,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PatchEntry {
    pub uid: String,
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryEntry {
    pub path: String,
    pub size: u64,
    pub sha1: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Files {
    #[serde(default)]
    pub mr: Vec<MrFile>,
    #[serde(default)]
    pub cf: Vec<CfFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MrFile {
    pub path: String,
    pub file_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub hash: String,
    pub url: String,
    pub size: u64,
    pub overridden: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CfFile {
    pub path: String,
    pub file_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub file_id: u64,
    pub mod_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    pub size: u64,
    pub overridden: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct OverridesIndex {
    pub version: u32,
    #[serde(default)]
    pub excluded: Vec<ExcludedEntry>,
    #[serde(default)]
    pub archives: Archives,
}

impl OverridesIndex {
    pub fn new() -> Self {
        Self {
            version: 2,
            excluded: Vec::new(),
            archives: Archives::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedEntry {
    pub path: String,
    pub reason: ExcludeReason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recursive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ExcludeReason {
    ConnectorGenerated,
    UserRemoved,
    PlatformIgnored,
    PreprocessDropped,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Archives {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mods: Option<Archive>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resourcepacks: Option<Archive>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaderpacks: Option<Archive>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saves: Option<Archive>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Archive>,
}

impl Archives {
    /// 是否没有任何归档（空 Archives）。
    pub fn is_empty(&self) -> bool {
        self.mods.is_none()
            && self.resourcepacks.is_none()
            && self.shaderpacks.is_none()
            && self.saves.is_none()
            && self.files.is_none()
    }

    fn iter(&self) -> impl Iterator<Item = (&'static str, &Archive)> {
        [
            ("mods", self.mods.as_ref()),
            ("resourcepacks", self.resourcepacks.as_ref()),
            ("shaderpacks", self.shaderpacks.as_ref()),
            ("saves", self.saves.as_ref()),
            ("files", self.files.as_ref()),
        ]
        .into_iter()
        .filter_map(|(k, v)| v.map(|a| (k, a)))
    }

    fn set(&mut self, key: &str, val: Archive) {
        match key {
            "mods" => self.mods = Some(val),
            "resourcepacks" => self.resourcepacks = Some(val),
            "shaderpacks" => self.shaderpacks = Some(val),
            "saves" => self.saves = Some(val),
            "files" => self.files = Some(val),
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Archive {
    pub file: String,
    pub compression: String,
    pub solid: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dict_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preprocess: Option<Preprocess>,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preprocess {
    pub tool: PreprocessTool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub lossy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconstruct_equivalent: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PreprocessTool {
    Packsquash,
    Sbk,
    Qmodpack2Minify,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// 归档内成员路径。
    pub path: String,
    /// 实例内落盘路径；省略 = `path`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_path: Option<String>,
    pub size: u64,
    pub sha1: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_sha1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_sha256: Option<String>,
}

impl Entry {
    pub fn install_path(&self) -> &str {
        self.install_path.as_deref().unwrap_or(&self.path)
    }
}

// ===========================================================================
// 路径/UID 安全、哈希
// ===========================================================================

pub fn is_safe_rel_path(p: &str) -> bool {
    crate::services::modpack_manifest::is_safe_rel_path(p)
}

/// `uid` 白名单：`^[A-Za-z0-9][A-Za-z0-9._-]*[A-Za-z0-9]$`，禁 `..`。
pub fn is_safe_uid(uid: &str) -> bool {
    if uid.len() < 2 || uid.contains("..") {
        return false;
    }
    let b = uid.as_bytes();
    let ok_edge = |c: u8| c.is_ascii_alphanumeric();
    if !ok_edge(b[0]) || !ok_edge(*b.last().unwrap()) {
        return false;
    }
    b.iter()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

fn sha1_bytes(data: &[u8]) -> String {
    use sha1::Digest;
    let mut h = sha1::Sha1::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_bytes(data: &[u8]) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    let mut f = std::fs::File::open(path)?;
    let mut buf = [0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// 目录树规范化哈希（规范 §4.5）：
/// 递归枚举普通文件，按相对路径 UTF-8 字节升序：
/// `update(rel) + 0x00 + sha256(file) hex + 0x0A`。拒绝符号链接与非 UTF-8 名。
pub fn canonical_tree_sha256(root: &Path) -> std::io::Result<String> {
    canonical_tree_sha256_skipping(root, &[])
}

/// 同上，但忽略给定文件名（如 SBK 默认不打包的 `session.lock`，打包端算源哈希要与
/// 归档内容保持一致，否则还原后校验必错）。
pub fn canonical_tree_sha256_skipping(root: &Path, skip_names: &[&str]) -> std::io::Result<String> {
    use sha2::Digest;
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    fn walk(
        root: &Path,
        dir: &Path,
        skip: &[&str],
        out: &mut Vec<(String, PathBuf)>,
    ) -> std::io::Result<()> {
        for ent in std::fs::read_dir(dir)? {
            let ent = ent?;
            let ty = ent.file_type()?;
            if ty.is_symlink() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("symlink refused: {}", ent.path().display()),
                ));
            }
            let name = ent.file_name();
            let Some(name_str) = name.to_str() else {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("non-UTF-8 file name under {}", dir.display()),
                ));
            };
            if skip.contains(&name_str) {
                continue;
            }
            let abs = ent.path();
            if ty.is_dir() {
                walk(root, &abs, skip, out)?;
            } else if ty.is_file() {
                let rel = abs
                    .strip_prefix(root)
                    .unwrap_or(&abs)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, abs));
            }
        }
        Ok(())
    }
    walk(root, root, skip_names, &mut files)?;
    files.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut h = sha2::Sha256::new();
    for (rel, abs) in &files {
        let digest = sha256_file(abs)?;
        h.update(rel.as_bytes());
        h.update([0u8]);
        h.update(digest.as_bytes());
        h.update([0x0Au8]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// 仅对选中的文件计算目录树规范化哈希（排除 session.lock），口径同
/// [`canonical_tree_sha256_skipping`]。SBK 导出只压白名单子集时用它算源哈希。
fn canonical_tree_sha256_selected(files: &[&Found], world_prefix: &str) -> std::io::Result<String> {
    use sha2::Digest;
    let mut rels: Vec<(String, PathBuf)> = Vec::new();
    for f in files {
        let Some(rel) = f.rel.strip_prefix(world_prefix) else {
            continue;
        };
        if rel == "session.lock" {
            continue;
        }
        rels.push((rel.to_string(), f.abs.clone()));
    }
    rels.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut h = sha2::Sha256::new();
    for (rel, abs) in &rels {
        let digest = sha256_file(abs)?;
        h.update(rel.as_bytes());
        h.update([0u8]);
        h.update(digest.as_bytes());
        h.update([0x0Au8]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

// ===========================================================================
// 7z：LZMA2 固实打包/解包
// ===========================================================================

pub struct PackMember {
    pub path: String,
    pub data: Vec<u8>,
}

/// 7z LZMA2 固实打包（内存）。按成员顺序写入（固实压缩顺序即传入顺序）。
pub fn pack_solid(members: &[PackMember], dict_size: u64) -> Result<Vec<u8>, String> {
    let mut buf: Cursor<Vec<u8>> = Cursor::new(Vec::new());
    {
        let mut w = sevenz_rust2::ArchiveWriter::new(&mut buf)
            .map_err(|e| format!("sevenz writer: {e}"))?;
        let mut opts = sevenz_rust2::encoder_options::Lzma2Options::from_level(7);
        if dict_size > 0 {
            opts.set_dictionary_size(dict_size.min(u32::MAX as u64) as u32);
        }
        w.set_content_methods(vec![opts.into()]);
        let entries: Vec<sevenz_rust2::ArchiveEntry> = members
            .iter()
            .map(|m| sevenz_rust2::ArchiveEntry::new_file(&m.path))
            .collect();
        let readers: Vec<sevenz_rust2::SourceReader<Cursor<&[u8]>>> = members
            .iter()
            .map(|m| sevenz_rust2::SourceReader::new(Cursor::new(m.data.as_slice())))
            .collect();
        w.push_archive_entries(entries, readers)
            .map_err(|e| format!("sevenz push: {e}"))?;
        w.finish().map_err(|e| format!("sevenz finish: {e}"))?;
    }
    Ok(buf.into_inner())
}

/// 解包 7z 全部成员为 (path, data)。
pub fn unpack_all(archive: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut reader =
        sevenz_rust2::ArchiveReader::new(Cursor::new(archive), sevenz_rust2::Password::empty())
            .map_err(|e| format!("sevenz reader: {e}"))?;
    reader
        .for_each_entries(|entry, rdr| {
            let name = entry.name().to_string();
            if !seen.insert(name.clone()) {
                return Err(sevenz_rust2::Error::Other(
                    format!("duplicate 7z member: {name}").into(),
                ));
            }
            let mut data = Vec::new();
            rdr.read_to_end(&mut data)
                .map_err(|e| sevenz_rust2::Error::Io(e, "read entry".into()))?;
            out.push((name, data));
            Ok(true)
        })
        .map_err(|e| format!("sevenz iterate: {e}"))?;
    Ok(out)
}

// ===========================================================================
// SBK（存档）
// ===========================================================================

/// 压缩世界目录 → `.sbk`。`include` 非空时只打包这些相对路径（文件白名单）。
pub fn sbk_compress(
    world_dir: &Path,
    out_sbk: &Path,
    include: Option<&[String]>,
) -> Result<(), String> {
    let patterns = match include {
        Some(list) if !list.is_empty() => {
            let mut pats = Vec::with_capacity(list.len());
            for rel in list {
                let pat = glob::Pattern::new(&glob::Pattern::escape(rel))
                    .map_err(|e| format!("sbk pattern {rel}: {e}"))?;
                pats.push(pat);
            }
            sbk::filter::FilterMode::Include(pats)
        }
        _ => sbk::filter::FilterMode::None,
    };
    let opts = sbk::filter::CompressOptions {
        output: out_sbk.to_path_buf(),
        threads: std::thread::available_parallelism()
            .map(|n| n.get().max(1))
            .unwrap_or(4),
        level: 9,
        algorithm: sbk::format::header::Algorithm::Lzma2,
        max_age: None,
        since: None,
        patterns,
        // SBK 默认排除 session.lock：源哈希须同样排除（见 extract_overrides 校验）
        include_session_lock: false,
        quiet: true,
    };
    sbk::compress::compress(world_dir, &opts).map_err(|e| format!("sbk compress: {e}"))
}

/// 还原 `.sbk` 到目录。
pub fn sbk_extract(archive: &Path, out_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out_dir)
        .map_err(|e| format!("创建存档还原目录失败 {}: {e}", out_dir.display()))?;
    let patterns = vec!["**".to_string()];
    sbk::extract::extract_with_quiet(archive, &patterns, out_dir, sbk_threads(), true)
        .map(|_| ())
        .map_err(|e| format!("sbk extract: {e}"))
}

fn sbk_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().max(1))
        .unwrap_or(4)
}

// ===========================================================================
// 无损资源预处理（方案 A：zip 重压 + oxipng PNG + JSON/shader minify）
// ===========================================================================

/// 对单个文件做无损文本 minify（JSON/mcmeta/shader 注释与空白）。
/// 非文本/解析失败 → 原样返回（失败带 warning）。
pub fn minify_bytes(path: &str, data: &[u8]) -> (Vec<u8>, Option<String>) {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "vsh" | "fsh" | "glsl" | "frag" | "vert" => match std::str::from_utf8(data) {
            Ok(s) => (minify_shader(s).into_bytes(), None),
            Err(_) => (
                data.to_vec(),
                Some(format!("{path}: not UTF-8, kept verbatim")),
            ),
        },
        "json" | "mcmeta" | "mcmetac" => match serde_json::from_slice::<serde_json::Value>(data) {
            Ok(v) => (
                serde_json::to_vec(&v).unwrap_or_else(|_| data.to_vec()),
                None,
            ),
            Err(e) => (
                data.to_vec(),
                Some(format!("{path}: JSON parse failed ({e}), kept verbatim")),
            ),
        },
        _ => (data.to_vec(), None),
    }
}

fn minify_shader(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    let mut in_str: Option<char> = None;
    let mut prev_space = false;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = in_str {
            out.push(c);
            if c == q && (i == 0 || chars[i - 1] != '\\') {
                in_str = None;
            }
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            // 块注释两侧都是标识符字符时补空格，避免 `float/**/x;` 粘成 `floatx;`
            let prev_ident = out
                .chars()
                .last()
                .is_some_and(|p| p.is_ascii_alphanumeric() || p == '_');
            let next_ident = chars
                .get(i)
                .is_some_and(|n| n.is_ascii_alphanumeric() || *n == '_');
            if prev_ident && next_ident {
                out.push(' ');
            }
            continue;
        }
        if c == '"' || c == '\'' {
            in_str = Some(c);
            out.push(c);
            prev_space = false;
            i += 1;
            continue;
        }
        if c == ' ' || c == '\t' || c == '\r' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
            i += 1;
            continue;
        }
        if c == '\n' {
            while out.ends_with(' ') {
                out.pop();
            }
            if !out.ends_with('\n') {
                out.push('\n');
            }
            prev_space = true;
            i += 1;
            continue;
        }
        out.push(c);
        prev_space = false;
        i += 1;
    }
    out.trim_end().to_string()
}

/// PNG 无损优化（oxipng）。失败或未变小时返回原字节 + warning。
pub fn optimize_png(data: &[u8]) -> (Vec<u8>, Option<String>) {
    let opts = oxipng::Options::from_preset(4);
    match oxipng::optimize_from_memory(data, &opts) {
        Ok(out) if out.len() <= data.len() => (out, None),
        Ok(_) => (data.to_vec(), None),
        Err(e) => (data.to_vec(), Some(format!("oxipng: {e}"))),
    }
}

/// 无损资源包预处理：把 zip 解出 → JSON/shader minify + PNG oxipng →
/// 重新打 zip（DEFLATE，固定时间戳、按路径排序）。返回新 zip 字节与 warnings。
/// 输入非 zip 或解出失败 → `Err`，由调用方回落原样打包。
pub fn optimize_resource_zip(zip_bytes: &[u8]) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(zip_bytes)).map_err(|e| format!("invalid zip: {e}"))?;
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    for i in 0..archive.len() {
        let mut e = archive.by_index(i).map_err(|e| e.to_string())?;
        if e.is_dir() {
            continue;
        }
        let name = e.name().map_err(|e| e.to_string())?.to_string();
        if !is_safe_rel_path(&name) {
            continue;
        }
        let mut data = Vec::new();
        e.read_to_end(&mut data).map_err(|e| e.to_string())?;
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if ext == "png" {
            let (out, warn) = optimize_png(&data);
            if let Some(w) = warn {
                warnings.push(format!("{name}: {w}"));
            }
            data = out;
        } else {
            let (out, warn) = minify_bytes(&name, &data);
            if let Some(w) = warn {
                warnings.push(w);
            }
            data = out;
        }
        entries.push((name, data));
    }
    entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(9));
        for (name, data) in &entries {
            z.start_file(name.as_str(), opts)
                .map_err(|e| e.to_string())?;
            z.write_all(data).map_err(|e| e.to_string())?;
        }
        z.finish().map_err(|e| e.to_string())?;
    }
    Ok((cursor.into_inner(), warnings))
}

/// 目录型资源包：读入目录树（相对路径）并打 zip，再做无损优化。
pub fn optimize_resource_dir(
    files: &[(String, Vec<u8>)],
) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    for (name, data) in files {
        if !is_safe_rel_path(name) {
            continue;
        }
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        let data = if ext == "png" {
            let (out, warn) = optimize_png(data);
            if let Some(w) = warn {
                warnings.push(format!("{name}: {w}"));
            }
            out
        } else {
            let (out, warn) = minify_bytes(name, data);
            if let Some(w) = warn {
                warnings.push(w);
            }
            out
        };
        entries.push((name.clone(), data));
    }
    entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(9));
        for (name, data) in &entries {
            z.start_file(name.as_str(), opts)
                .map_err(|e| e.to_string())?;
            z.write_all(data).map_err(|e| e.to_string())?;
        }
        z.finish().map_err(|e| e.to_string())?;
    }
    Ok((cursor.into_inner(), warnings))
}

// ===========================================================================
// 外层容器（ZIP，全 STORED）
// ===========================================================================

pub struct ContainerMember {
    pub path: String,
    pub data: Vec<u8>,
}

pub fn write_container(members: &[ContainerMember]) -> Result<Vec<u8>, String> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .last_modified_time(
                zip::DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0).unwrap_or_default(),
            );
        for m in members {
            w.start_file(&m.path, opts)
                .map_err(|e| format!("zip start {}: {e}", m.path))?;
            w.write_all(&m.data)
                .map_err(|e| format!("zip write {}: {e}", m.path))?;
        }
        w.finish().map_err(|e| format!("zip finish: {e}"))?;
    }
    Ok(cursor.into_inner())
}

pub fn read_container(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("zip open: {e}"))?;
    let mut out = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| format!("zip entry {i}: {e}"))?;
        let name = f.name().map_err(|e| format!("zip name: {e}"))?.to_string();
        let mut data = Vec::with_capacity(f.size().min(1 << 24) as usize);
        f.read_to_end(&mut data)
            .map_err(|e| format!("zip read {name}: {e}"))?;
        out.push((name, data));
    }
    Ok(out)
}

pub fn all_entries_stored(bytes: &[u8]) -> Result<bool, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("zip open: {e}"))?;
    for i in 0..zip.len() {
        let f = zip
            .by_index_raw(i)
            .map_err(|e| format!("zip raw {i}: {e}"))?;
        if f.compression() != zip::CompressionMethod::Stored {
            return Ok(false);
        }
    }
    Ok(true)
}

// ===========================================================================
// verify（规范 §7，9 条）
// ===========================================================================

pub struct VerifyReport {
    pub errors: Vec<String>,
}

impl VerifyReport {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

fn is_mr_hash(h: &str) -> bool {
    h.strip_prefix("sha1:")
        .map(|x| {
            x.len() == 40
                && x.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        })
        .unwrap_or(false)
}

/// 校验已读入内存的容器成员。
pub fn verify_container(files: &[(String, Vec<u8>)]) -> VerifyReport {
    let mut errors = Vec::new();
    let get = |p: &str| files.iter().find(|(n, _)| n == p).map(|(_, d)| d);

    let Some(index_bytes) = get("qmodpack.index.json") else {
        errors.push("missing qmodpack.index.json".into());
        return VerifyReport { errors };
    };
    let index: PackIndex = match serde_json::from_slice(index_bytes) {
        Ok(i) => i,
        Err(e) => {
            errors.push(format!("qmodpack.index.json: {e}"));
            return VerifyReport { errors };
        }
    };
    if index.format != FORMAT {
        errors.push(format!("format != {FORMAT}"));
    }
    if index.format_version != FORMAT_VERSION {
        errors.push(format!(
            "formatVersion {} != {FORMAT_VERSION}",
            index.format_version
        ));
    }

    // components
    for c in &index.components {
        if !is_safe_uid(&c.uid) {
            errors.push(format!("unsafe component uid: {}", c.uid));
        }
        if c.source == ComponentSource::Local {
            match &c.patch {
                Some(p) => {
                    if !is_safe_rel_path(p) {
                        errors.push(format!("unsafe component patch path: {p}"));
                    } else if get(p).is_none() {
                        errors.push(format!("component patch missing in container: {p}"));
                    }
                }
                None => errors.push(format!("component {} local without patch", c.uid)),
            }
        }
    }
    // patches / libraries
    for p in &index.patches {
        if !is_safe_rel_path(&p.path) {
            errors.push(format!("unsafe patch path: {}", p.path));
        } else if let Some(d) = get(&p.path) {
            if d.len() as u64 != p.size {
                errors.push(format!("patch size mismatch: {}", p.path));
            }
            if sha256_bytes(d) != p.sha256 {
                errors.push(format!("patch sha256 mismatch: {}", p.path));
            }
        } else {
            errors.push(format!("patch missing in container: {}", p.path));
        }
    }
    for l in &index.libraries {
        if !is_safe_rel_path(&l.path) {
            errors.push(format!("unsafe library path: {}", l.path));
        } else if let Some(d) = get(&format!("libraries/{}", l.path)) {
            if d.len() as u64 != l.size {
                errors.push(format!("library size mismatch: {}", l.path));
            }
            if sha1_bytes(d) != l.sha1 {
                errors.push(format!("library sha1 mismatch: {}", l.path));
            }
        } else {
            errors.push(format!("library missing in container: {}", l.path));
        }
    }
    if let Some(inst) = &index.instance {
        if let Some(icon) = &inst.icon {
            if !is_safe_rel_path(icon) {
                errors.push(format!("unsafe instance.icon: {icon}"));
            } else if get(icon).is_none() {
                errors.push(format!("instance.icon missing in container: {icon}"));
            }
        }
    }

    // files.mr / files.cf
    let mut seen: HashSet<&str> = HashSet::new();
    for f in &index.files.mr {
        if !is_safe_rel_path(&f.path) {
            errors.push(format!("unsafe mr path: {}", f.path));
        }
        if f.file_name != f.path.rsplit('/').next().unwrap_or("") {
            errors.push(format!("mr fileName != path tail: {}", f.path));
        }
        if !is_mr_hash(&f.hash) {
            errors.push(format!("mr hash not sha1:<hex>: {}", f.path));
        }
        if !seen.insert(f.path.as_str()) {
            errors.push(format!("duplicate files path: {}", f.path));
        }
    }
    for f in &index.files.cf {
        if !is_safe_rel_path(&f.path) {
            errors.push(format!("unsafe cf path: {}", f.path));
        }
        if f.file_name != f.path.rsplit('/').next().unwrap_or("") {
            errors.push(format!("cf fileName != path tail: {}", f.path));
        }
        if let Some(h) = &f.hash {
            if h.is_empty() || !h.chars().all(|c| c.is_ascii_digit()) {
                errors.push(format!("cf hash not decimal: {}", f.path));
            }
        }
        if !seen.insert(f.path.as_str()) {
            errors.push(format!("duplicate files path: {}", f.path));
        }
    }

    // overrides/index.json
    let ov = match get("overrides/index.json") {
        Some(d) => match serde_json::from_slice::<OverridesIndex>(d) {
            Ok(o) => Some(o),
            Err(e) => {
                errors.push(format!("overrides/index.json: {e}"));
                None
            }
        },
        None => {
            errors.push("missing overrides/index.json".into());
            None
        }
    };
    if let Some(ov) = ov {
        if ov.version != 2 {
            errors.push("overrides.version != 2".into());
        }
        for ex in &ov.excluded {
            if !is_safe_rel_path(&ex.path) {
                errors.push(format!("unsafe excluded path: {}", ex.path));
            }
        }
        let mut local_paths: HashSet<String> = HashSet::new();
        for (key, a) in ov.archives.iter() {
            if !is_safe_rel_path(&a.file) {
                errors.push(format!("unsafe archive file: {}", a.file));
            }
            if a.compression != "lzma2" {
                errors.push(format!("archive {key}: compression != lzma2"));
            }
            if !a.solid {
                errors.push(format!("archive {key}: solid != true"));
            }
            match get(&format!("overrides/{}", a.file)) {
                Some(d) => match unpack_all(d) {
                    Ok(members) => {
                        for m in &members {
                            local_paths.insert(m.0.clone());
                        }
                        for e in &a.entries {
                            if !is_safe_rel_path(&e.path) {
                                errors.push(format!("unsafe entry path: {}", e.path));
                            }
                            if let Some(ip) = &e.install_path {
                                if !is_safe_rel_path(ip) {
                                    errors.push(format!("unsafe installPath: {ip}"));
                                }
                            }
                            match members.iter().find(|(p, _)| p == &e.path) {
                                Some((_, data)) => {
                                    if data.len() as u64 != e.size {
                                        errors.push(format!("entry size mismatch: {}", e.path));
                                    }
                                    if sha1_bytes(data) != e.sha1 {
                                        errors.push(format!("entry sha1 mismatch: {}", e.path));
                                    }
                                    if sha256_bytes(data) != e.sha256 {
                                        errors.push(format!("entry sha256 mismatch: {}", e.path));
                                    }
                                    if let Some(pp) = &a.preprocess {
                                        // 仅 .sbk 条目需要 sourceSha256（SBK 等价重建语义）；
                                        // SBK 失败回落的 plain 条目（同归档）不受此约束。
                                        if pp.tool == PreprocessTool::Sbk
                                            && e.path.ends_with(".sbk")
                                            && e.source_sha256.is_none()
                                        {
                                            errors.push(format!(
                                                "sbk entry missing sourceSha256: {}",
                                                e.path
                                            ));
                                        }
                                    }
                                }
                                None => {
                                    errors.push(format!("entry missing in archive: {}", e.path))
                                }
                            }
                        }
                    }
                    Err(e) => errors.push(format!("archive {} unreadable: {e}", a.file)),
                },
                None => errors.push(format!("archive file missing: overrides/{}", a.file)),
            }
        }
        // overlap rules
        for f in index
            .files
            .mr
            .iter()
            .map(|f| (&f.path, f.overridden))
            .chain(index.files.cf.iter().map(|f| (&f.path, f.overridden)))
        {
            let (path, overridden) = f;
            if overridden && !local_paths.contains(path) {
                errors.push(format!("overridden file not in local archives: {path}"));
            }
            if !overridden && local_paths.contains(path) {
                errors.push(format!("online file also present in local archive: {path}"));
            }
        }
        // excluded paths must not appear in entries
        for ex in &ov.excluded {
            let prefix = format!("{}/", ex.path);
            for lp in &local_paths {
                if lp == &ex.path || (ex.recursive == Some(true) && lp.starts_with(&prefix)) {
                    errors.push(format!(
                        "excluded path present in local archive: {}",
                        ex.path
                    ));
                    break;
                }
            }
        }
    }

    VerifyReport { errors }
}

/// 校验内存字节（外层 STORED + 成员校验）。
pub fn verify_bytes_report(bytes: &[u8]) -> Result<VerifyReport, String> {
    if !all_entries_stored(bytes)? {
        return Ok(VerifyReport {
            errors: vec!["outer container has non-STORED entries".into()],
        });
    }
    let members = read_container(bytes)?;
    Ok(verify_container(&members))
}

/// 校验内存字节；失败返回错误文本（供导出后自检）。
pub fn verify_bytes(bytes: &[u8]) -> Result<(), String> {
    let report = verify_bytes_report(bytes)?;
    if report.ok() {
        Ok(())
    } else {
        Err(report.errors.join("; "))
    }
}

// ===========================================================================
// 解包/安装
// ===========================================================================

/// 解包 `.qmodpack2` 到内存成员视图 → (PackIndex, OverridesIndex, members)。
pub fn parse_and_verify(
    bytes: &[u8],
) -> Result<(PackIndex, OverridesIndex, Vec<(String, Vec<u8>)>), String> {
    if !all_entries_stored(bytes)? {
        return Err("整合包外层容器包含非 STORED 条目".to_string());
    }
    let members = read_container(bytes)?;
    let report = verify_container(&members);
    if !report.ok() {
        return Err(format!("整合包校验失败: {}", report.errors.join("; ")));
    }
    let index: PackIndex = serde_json::from_slice(
        members
            .iter()
            .find(|(n, _)| n == "qmodpack.index.json")
            .map(|(_, d)| d.as_slice())
            .ok_or("缺少 qmodpack.index.json")?,
    )
    .map_err(|e| format!("解析 qmodpack.index.json 失败: {e}"))?;
    let ov: OverridesIndex = serde_json::from_slice(
        members
            .iter()
            .find(|(n, _)| n == "overrides/index.json")
            .map(|(_, d)| d.as_slice())
            .ok_or("缺少 overrides/index.json")?,
    )
    .map_err(|e| format!("解析 overrides/index.json 失败: {e}"))?;
    Ok((index, ov, members))
}

/// 释放 overrides 归档到实例目录（按 installPath；SBK 还原 + 树哈希校验）。
pub fn extract_overrides(
    ov: &OverridesIndex,
    members: &[(String, Vec<u8>)],
    instance_dir: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    const CANCELLED_MSG: &str = "安装已取消";
    std::fs::create_dir_all(instance_dir)
        .map_err(|e| format!("创建实例目录失败 {}: {e}", instance_dir.display()))?;
    let root_real = std::fs::canonicalize(instance_dir)
        .map_err(|e| format!("解析实例目录失败 {}: {e}", instance_dir.display()))?;
    for (key, a) in ov.archives.iter() {
        if cancelled() {
            return Err(CANCELLED_MSG.to_string());
        }
        let Some((_, data)) = members
            .iter()
            .find(|(n, _)| n == &format!("overrides/{}", a.file))
        else {
            return Err(format!("归档缺失: overrides/{}", a.file));
        };
        let entries = unpack_all(data)?;
        let mut by_path: HashMap<&str, &[u8]> = HashMap::new();
        for (p, d) in &entries {
            by_path.insert(p.as_str(), d.as_slice());
        }
        for e in &a.entries {
            if cancelled() {
                return Err(CANCELLED_MSG.to_string());
            }
            let Some(d) = by_path.get(e.path.as_str()) else {
                return Err(format!("归档 {key} 缺少条目 {}", e.path));
            };
            let is_sbk = a
                .preprocess
                .as_ref()
                .is_some_and(|p| p.tool == PreprocessTool::Sbk && e.path.ends_with(".sbk"));
            if is_sbk {
                let install_rel = e
                    .install_path
                    .as_deref()
                    .ok_or("SBK 条目缺少 installPath")?;
                if !is_safe_rel_path(install_rel) {
                    return Err(format!("非法 installPath: {install_rel}"));
                }
                let dest = join_within_root(&root_real, install_rel)?;
                let tmp_sbk = std::env::temp_dir().join(format!(
                    "qmx-v2-sbk-{}-{}.sbk",
                    std::process::id(),
                    uuid::Uuid::new_v4()
                ));
                std::fs::write(&tmp_sbk, d).map_err(|e| format!("写 SBK 临时文件失败: {e}"))?;
                // 解到全新临时目录校验后再整体替换目标，避免目标目录已有文件干扰树哈希
                let parent = dest
                    .parent()
                    .ok_or_else(|| format!("非法 installPath: {install_rel}"))?;
                std::fs::create_dir_all(parent)
                    .map_err(|err| format!("创建目录失败 {}: {err}", parent.display()))?;
                let tmp_dir = parent.join(format!(".qmx-sbk-{}", uuid::Uuid::new_v4()));
                let res = (|| -> Result<(), String> {
                    sbk_extract(&tmp_sbk, &tmp_dir)?;
                    if let Some(expected) = &e.source_sha256 {
                        let got = canonical_tree_sha256(&tmp_dir)
                            .map_err(|err| format!("计算存档树哈希失败: {err}"))?;
                        if &got != expected {
                            return Err(format!(
                                "存档 {install_rel} 还原后哈希不一致: 期望 {expected} 实际 {got}"
                            ));
                        }
                    }
                    if dest.exists() {
                        if dest.is_dir() {
                            std::fs::remove_dir_all(&dest).map_err(|err| {
                                format!("替换旧存档目录失败 {}: {err}", dest.display())
                            })?;
                        } else {
                            std::fs::remove_file(&dest).map_err(|err| {
                                format!("替换旧存档文件失败 {}: {err}", dest.display())
                            })?;
                        }
                    }
                    std::fs::rename(&tmp_dir, &dest)
                        .map_err(|err| format!("移动存档目录失败 {}: {err}", dest.display()))?;
                    Ok(())
                })();
                let _ = std::fs::remove_file(&tmp_sbk);
                if res.is_err() {
                    let _ = std::fs::remove_dir_all(&tmp_dir);
                }
                res?;
            } else {
                let install_rel = e.install_path();
                if !is_safe_rel_path(install_rel) {
                    return Err(format!("非法 installPath: {install_rel}"));
                }
                let dest = join_within_root(&root_real, install_rel)?;
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|err| format!("创建目录失败 {}: {err}", parent.display()))?;
                }
                std::fs::write(&dest, d)
                    .map_err(|err| format!("写入 {} 失败: {err}", dest.display()))?;
            }
        }
    }
    Ok(())
}

fn join_within_root(root_real: &Path, rel: &str) -> Result<PathBuf, String> {
    if !is_safe_rel_path(rel) {
        return Err(format!("非法路径: {rel}"));
    }
    let dest = root_real.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    Ok(dest)
}

// ===========================================================================
// 解析（本地/上传文件探测用）
// ===========================================================================

#[derive(Debug, Clone)]
pub struct V2ParseInfo {
    pub pack: PackIndex,
    pub overrides: OverridesIndex,
}

/// 解析 `.qmodpack2` 文件的顶层 index（轻量探测：只读 `qmodpack.index.json`）。
pub fn parse_index_from_zip(path: &Path) -> Result<V2ParseInfo, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("打开整合包失败: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("读取整合包失败: {e}"))?;
    let pack: PackIndex = {
        let mut entry = archive
            .by_name("qmodpack.index.json")
            .map_err(|_| "缺少 qmodpack.index.json".to_string())?;
        let mut text = String::new();
        entry
            .read_to_string(&mut text)
            .map_err(|e| format!("读取 qmodpack.index.json 失败: {e}"))?;
        serde_json::from_str(&text).map_err(|e| format!("解析 qmodpack.index.json 失败: {e}"))?
    };
    let overrides: OverridesIndex = {
        let mut entry = archive
            .by_name("overrides/index.json")
            .map_err(|_| "缺少 overrides/index.json".to_string())?;
        let mut text = String::new();
        entry
            .read_to_string(&mut text)
            .map_err(|e| format!("读取 overrides/index.json 失败: {e}"))?;
        serde_json::from_str(&text).map_err(|e| format!("解析 overrides/index.json 失败: {e}"))?
    };
    Ok(V2ParseInfo { pack, overrides })
}

// ===========================================================================
// 安装计划（合并版本 JSON + missing 文件清单 + 内嵌库）
// ===========================================================================

#[derive(Debug, Clone, Serialize)]
pub struct V2MissingFile {
    pub path: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct V2InstallPlan {
    pub version_json: String,
    pub jvm_args: Vec<String>,
    pub missing: Vec<V2MissingFile>,
    pub embedded_libraries: Vec<(String, String)>,
}

/// 由 `PackIndex` 构造 `MultiMcMetadata`（与原型 `to_mmc_metadata` 一致）。
pub fn to_mmc_metadata(idx: &PackIndex) -> crate::services::multimc::MultiMcMetadata {
    let game_version = idx
        .components
        .iter()
        .find(|c| c.uid == "net.minecraft")
        .map(|c| c.version.clone())
        .unwrap_or_default();
    let loader = idx
        .components
        .iter()
        .find(|c| c.uid != "net.minecraft" && c.dependency_only != Some(true))
        .map(|c| (c.uid.clone(), c.version.clone()))
        .unwrap_or_default();
    let components = idx
        .components
        .iter()
        .map(|c| crate::services::multimc::MmcpComponent {
            uid: c.uid.clone(),
            version: c.version.clone(),
            dependency_only: c.dependency_only.unwrap_or(false),
        })
        .collect();
    crate::services::multimc::MultiMcMetadata {
        name: idx
            .instance
            .as_ref()
            .and_then(|i| i.name.clone())
            .unwrap_or_else(|| idx.name.clone()),
        game_version,
        loader_uid: loader.0,
        loader_version: loader.1,
        loader_candidates: Vec::new(),
        components,
        icon_data: None,
        java_path: None,
        max_memory: idx
            .instance
            .as_ref()
            .and_then(|i| i.max_memory)
            .map(|m| m as i32),
    }
}

/// 构建安装计划：合并版本 JSON（需 `patches/` 已提取到 `root`）+ missing 列表 + 内嵌库。
pub async fn build_install_plan(
    http_client: &reqwest::Client,
    idx: &PackIndex,
    patches_root: &Path,
    version_dir_name: &str,
) -> Result<V2InstallPlan, String> {
    // 本地组件 patch 路径可能不是 patches/{uid}.json：物化一份别名给 merger 的 load_patch(uid)
    for c in &idx.components {
        if c.source == ComponentSource::Local {
            if let Some(p) = c.patch.as_deref().filter(|p| !p.is_empty()) {
                let src = patches_root.join(p);
                let alias = patches_root.join("patches").join(format!("{}.json", c.uid));
                if src.is_file() && src != alias {
                    if let Some(parent) = alias.parent() {
                        std::fs::create_dir_all(parent)
                            .map_err(|e| format!("创建补丁目录失败: {e}"))?;
                    }
                    std::fs::copy(&src, &alias)
                        .map_err(|e| format!("复制本地组件补丁 {} 失败: {e}", p))?;
                }
            }
        }
    }
    let meta = to_mmc_metadata(idx);
    let (version_json, jvm_args) = crate::services::multimc::build_merged_version_json(
        http_client,
        patches_root,
        &meta,
        version_dir_name,
    )
    .await?;
    // 内嵌库：libraries/{maven path} → {gameDir}/libraries/{maven path}
    let mut embedded = Vec::new();
    for l in &idx.libraries {
        if is_safe_rel_path(&l.path) {
            embedded.push((format!("libraries/{}", l.path), l.path.clone()));
        }
    }
    let missing = collect_missing(idx)?;
    Ok(V2InstallPlan {
        version_json,
        jvm_args,
        missing,
        embedded_libraries: embedded,
    })
}

fn collect_missing(idx: &PackIndex) -> Result<Vec<V2MissingFile>, String> {
    let mut out: Vec<V2MissingFile> = Vec::new();
    for f in &idx.files.mr {
        if !f.overridden {
            if !is_safe_rel_path(&f.path) {
                return Err(format!("非法文件路径: {}", f.path));
            }
            out.push(V2MissingFile {
                path: f.path.clone(),
                url: f.url.clone(),
                sha1: Some(f.hash.trim_start_matches("sha1:").to_string()),
                size: Some(f.size),
            });
        }
    }
    for f in &idx.files.cf {
        if !f.overridden {
            if !is_safe_rel_path(&f.path) {
                return Err(format!("非法文件路径: {}", f.path));
            }
            out.push(V2MissingFile {
                path: f.path.clone(),
                url: format!("curseforge://{}/{}", f.mod_id, f.file_id),
                sha1: None,
                size: Some(f.size),
            });
        }
    }
    Ok(out)
}

// ===========================================================================
// 打包（导出）
// ===========================================================================

pub struct PackV2Options {
    pub saves_sbk: bool,
    pub optimize_resourcepacks: bool,
    pub minify_shaderpacks: bool,
    pub no_lookup: bool,
}

impl Default for PackV2Options {
    fn default() -> Self {
        Self {
            saves_sbk: true,
            optimize_resourcepacks: true,
            minify_shaderpacks: true,
            no_lookup: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct V2Meta {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub author: Option<String>,
    pub icon: Option<(String, Vec<u8>)>,
    pub max_memory: Option<u32>,
    pub jvm_args: Vec<String>,
    pub components: Vec<Component>,
    pub patches: Vec<(String, String, Vec<u8>)>, // uid, path, data
    pub libraries: Vec<(String, Vec<u8>)>,       // maven path, data
}

struct Found {
    rel: String,
    abs: PathBuf,
}

const JUNK_DIRS: &[&str] = &[
    "logs",
    "crash-reports",
    "downloads",
    "temp",
    "simplebackups",
    "PCL",
    "screenshots",
    "dynamic-data-pack-cache",
    "dynamic-resource-pack-cache",
    "moddata",
    ".mixin.out",
    ".qomicex",
    "local",
    "libraries",
    "versions",
    "assets",
];

const JUNK_FILES: &[&str] = &[
    "usercache.json",
    "usernamecache.json",
    "launcher_profiles.json",
    "options.txt",
    "observable_announce",
];

fn archive_key(rel: &str) -> &'static str {
    if rel.starts_with("mods/") {
        "mods"
    } else if rel.starts_with("resourcepacks/") {
        "resourcepacks"
    } else if rel.starts_with("shaderpacks/") {
        "shaderpacks"
    } else if rel.starts_with("saves/") {
        "saves"
    } else {
        "files"
    }
}

fn make_entry(path: &str, data: &[u8], source: Option<(String, String)>) -> Entry {
    Entry {
        path: path.to_string(),
        install_path: None,
        size: data.len() as u64,
        sha1: sha1_bytes(data),
        sha256: sha256_bytes(data),
        source_sha1: source.as_ref().map(|s| s.0.clone()),
        source_sha256: source.map(|s| s.1),
    }
}

/// 收集导出文件（v2 排除规则；在已有 content 基础上再过滤运行垃圾/顶层版本产物）。
fn collect_v2_files(root: &Path, root_name: &str, all: &[(String, PathBuf)]) -> Vec<Found> {
    let mut out = Vec::new();
    for (rel, abs) in all {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let top = !rel.contains('/');
        let first = rel.split('/').next().unwrap_or("");
        if JUNK_DIRS.contains(&first) {
            continue;
        }
        if top {
            if rel.ends_with("-natives") && root.join(rel).is_dir() {
                continue;
            }
            if name == format!("{root_name}.jar") || name == format!("{root_name}.json") {
                // 顶层实例 jar/json 不打包
                continue;
            }
        }
        if rel.starts_with("coretweaks/cache/") || rel.starts_with("coretweaks/out/") {
            continue;
        }
        if rel.starts_with("mods/.connector/") || rel == "mods/.connector" {
            continue;
        }
        if top && JUNK_FILES.contains(&name) {
            continue;
        }
        out.push(Found {
            rel: rel.clone(),
            abs: abs.clone(),
        });
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    out
}

/// 从实例目录构建 v2 包字节（调用方提供反查结果）。
///
/// `lookup_mr`/`lookup_cf` 是 (rel → 下载/来源信息)。反查由外部（modpack_export）
/// 注入，避免本模块直接依赖 core。
#[allow(clippy::too_many_arguments)]
pub async fn pack_v2<F>(
    root: &Path,
    root_name: &str,
    all_files: &[(String, PathBuf)],
    meta: &V2Meta,
    opts: &PackV2Options,
    lookup: Option<&dyn V2Lookup>,
    progress: &mut F,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>, String>
where
    F: FnMut(&'static str, String),
{
    // 1. 收集
    let found = collect_v2_files(root, root_name, all_files);
    if cancelled.load(Ordering::Relaxed) {
        return Err(crate::services::modpack_export::EXPORT_CANCELLED_MSG.to_string());
    }

    // 2. 反查（外部注入）
    let mut mr_hits: HashMap<String, V2LookupHit> = HashMap::new();
    let mut cf_hits: HashMap<String, V2LookupHit> = HashMap::new();
    // 包单元 → 成员 rel（目录型资源包/光影包以拼装的确定性 zip 反查，命中则整单元跳过）
    let mut pack_member: HashMap<String, Vec<String>> = HashMap::new();
    let mut unit_of: HashMap<String, String> = HashMap::new();
    if !opts.no_lookup {
        if let Some(lookup) = lookup {
            progress("lookup", String::new());
            let mut units: Vec<LookupUnit> = found
                .iter()
                .filter(|f| f.rel.starts_with("mods/") && f.rel.ends_with(".jar"))
                .map(|f| LookupUnit {
                    rel: f.rel.clone(),
                    abs: f.abs.clone(),
                })
                .collect();
            let mut tmp_files: Vec<PathBuf> = Vec::new();
            for pack_root in ["resourcepacks/", "shaderpacks/"] {
                let mut groups: BTreeMap<String, Vec<&Found>> = BTreeMap::new();
                for f in found.iter().filter(|f| f.rel.starts_with(pack_root)) {
                    let rest = &f.rel[pack_root.len()..];
                    let name = rest.split('/').next().unwrap_or("pack").to_string();
                    groups.entry(name).or_default().push(f);
                }
                for (name, files) in groups {
                    let unit_rel = format!("{pack_root}{name}");
                    let is_zip = name.to_ascii_lowercase().ends_with(".zip");
                    if is_zip && files.len() == 1 {
                        units.push(LookupUnit {
                            rel: unit_rel.clone(),
                            abs: files[0].abs.clone(),
                        });
                    } else {
                        let tmp = std::env::temp_dir().join(format!(
                            "qmx-v2-look-{}-{}.zip",
                            std::process::id(),
                            uuid::Uuid::new_v4()
                        ));
                        if let Err(e) = link_dir_as_zip(&files, &tmp) {
                            eprintln!("[qmodpack2] 目录包反查 zip 失败 {name}: {e}");
                            continue;
                        }
                        tmp_files.push(tmp.clone());
                        units.push(LookupUnit {
                            rel: unit_rel.clone(),
                            abs: tmp,
                        });
                    }
                    let members: Vec<String> = files.iter().map(|f| f.rel.clone()).collect();
                    for m in &members {
                        unit_of.insert(m.clone(), unit_rel.clone());
                    }
                    pack_member.insert(unit_rel, members);
                }
            }
            let res = lookup.lookup(root, &units).await;
            for t in &tmp_files {
                let _ = std::fs::remove_file(t);
            }
            let (mr, cf) = res?;
            // 展开单元命中到成员 rel
            for (unit, hit) in mr {
                if let Some(members) = pack_member.get(&unit) {
                    for m in members {
                        mr_hits.insert(
                            m.clone(),
                            V2LookupHit::from_mr(
                                hit.url.clone(),
                                hit.sha1.clone(),
                                hit.size,
                                hit.name.clone(),
                            ),
                        );
                    }
                } else {
                    mr_hits.insert(
                        unit,
                        V2LookupHit::from_mr(hit.url, hit.sha1, hit.size, hit.name),
                    );
                }
            }
            for (unit, hit) in cf {
                let target = if let Some(members) = pack_member.get(&unit) {
                    members.clone()
                } else {
                    vec![unit]
                };
                for m in target {
                    if mr_hits.contains_key(&m) {
                        continue;
                    }
                    cf_hits.insert(
                        m,
                        V2LookupHit::from_cf(
                            hit.mod_id,
                            hit.file_id,
                            hit.cf_name.clone(),
                            hit.cf_fingerprint.clone(),
                            Some(hit.size),
                        ),
                    );
                }
            }
        }
    }

    // 3. 分组打包
    let mut groups: BTreeMap<&'static str, Vec<&Found>> = BTreeMap::new();
    for f in &found {
        if mr_hits.contains_key(&f.rel) || cf_hits.contains_key(&f.rel) {
            continue;
        }
        groups.entry(archive_key(&f.rel)).or_default().push(f);
    }
    // 命中单元在 files[] 中的元数据：用单元 rel + 任意命中成员信息
    let mut mr_units_out: HashMap<String, V2LookupHit> = HashMap::new();
    let mut cf_units_out: HashMap<String, V2LookupHit> = HashMap::new();
    for (rel, hit) in &mr_hits {
        let unit = unit_of.get(rel).cloned().unwrap_or_else(|| rel.clone());
        mr_units_out.entry(unit).or_insert_with(|| {
            V2LookupHit::from_mr(
                hit.url.clone(),
                hit.sha1.clone(),
                hit.size,
                hit.name.clone(),
            )
        });
    }
    for (rel, hit) in &cf_hits {
        let unit = unit_of.get(rel).cloned().unwrap_or_else(|| rel.clone());
        cf_units_out.entry(unit).or_insert_with(|| {
            V2LookupHit::from_cf(
                hit.mod_id,
                hit.file_id,
                hit.cf_name.clone(),
                hit.cf_fingerprint.clone(),
                Some(hit.size),
            )
        });
    }

    let mut ov = OverridesIndex::new();
    ov.excluded.push(ExcludedEntry {
        path: "mods/.connector".into(),
        reason: ExcludeReason::ConnectorGenerated,
        recursive: Some(true),
        note: None,
    });

    let mut container_members: Vec<ContainerMember> = Vec::new();
    let mut overrides_bytes: BTreeMap<&'static str, Vec<u8>> = BTreeMap::new();
    let total_groups = groups.len().max(1) as f64;
    let mut group_idx = 0usize;

    for key in ["mods", "resourcepacks", "shaderpacks", "saves", "files"] {
        let Some(items) = groups.get(key) else {
            continue;
        };
        group_idx += 1;
        if cancelled.load(Ordering::Relaxed) {
            return Err(crate::services::modpack_export::EXPORT_CANCELLED_MSG.to_string());
        }
        let mut members: Vec<PackMember> = Vec::new();
        let mut entries: Vec<Entry> = Vec::new();
        let mut pre: Option<Preprocess> = None;

        // 同组内按路径排序（稳定输出）
        let mut items_sorted: Vec<&Found> = items.to_vec();
        items_sorted.sort_by(|a, b| a.rel.cmp(&b.rel));

        match key {
            "saves" => {
                // 世界分组
                let mut worlds: BTreeMap<String, Vec<&Found>> = BTreeMap::new();
                for f in &items_sorted {
                    let rest = f.rel.strip_prefix("saves/").unwrap_or(&f.rel);
                    let world = rest.split('/').next().unwrap_or("world").to_string();
                    worlds.entry(world).or_default().push(f);
                }
                let mut sbk_ok_all = true;
                let mut world_done = 0usize;
                let world_total = worlds.len().max(1);
                for (world_name, wfiles) in &worlds {
                    if cancelled.load(Ordering::Relaxed) {
                        return Err(
                            crate::services::modpack_export::EXPORT_CANCELLED_MSG.to_string()
                        );
                    }
                    world_done += 1;
                    progress(
                        "preprocess",
                        format!("预处理世界：{world_name} ({world_done}/{world_total})"),
                    );
                    let mut handled = false;
                    let world_prefix = format!("saves/{world_name}/");
                    let selected: Vec<String> = wfiles
                        .iter()
                        .filter_map(|f| f.rel.strip_prefix(&world_prefix).map(str::to_string))
                        .collect();
                    let is_world_dir = wfiles.iter().any(|f| {
                        f.rel
                            .strip_prefix("saves/")
                            .is_some_and(|r| r.contains('/'))
                    });
                    if opts.saves_sbk && is_world_dir {
                        let wdir = world_dir_of(wfiles[0]);
                        let tmp = std::env::temp_dir().join(format!(
                            "qmx-v2-sbk-{}-{}.sbk",
                            std::process::id(),
                            uuid::Uuid::new_v4()
                        ));
                        match sbk_compress(&wdir, &tmp, Some(&selected)) {
                            Ok(()) => {
                                let data = std::fs::read(&tmp).map_err(|e| e.to_string())?;
                                let _ = std::fs::remove_file(&tmp);
                                // SBK 默认不打包 session.lock：源哈希同样排除，保证还原校验一致
                                let src_sha =
                                    canonical_tree_sha256_selected(wfiles, &world_prefix).ok();
                                let rel = format!("worlds/{world_name}.sbk");
                                let mut e = make_entry(&rel, &data, None);
                                e.install_path = Some(format!("saves/{world_name}"));
                                e.source_sha256 = src_sha;
                                entries.push(e);
                                members.push(PackMember { path: rel, data });
                                pre.get_or_insert(Preprocess {
                                    tool: PreprocessTool::Sbk,
                                    version: Some("0.4".into()),
                                    lossy: false,
                                    reconstruct_equivalent: Some(true),
                                    options: None,
                                    warnings: vec![],
                                });
                                handled = true;
                            }
                            Err(e) => {
                                let _ = std::fs::remove_file(&tmp);
                                eprintln!("[qmodpack2] sbk {world_name} 失败，回落原样: {e}");
                                sbk_ok_all = false;
                            }
                        }
                    }
                    if !handled {
                        for f in wfiles {
                            let data = std::fs::read(&f.abs).map_err(|e| e.to_string())?;
                            entries.push(make_entry(&f.rel, &data, None));
                            members.push(PackMember {
                                path: f.rel.clone(),
                                data,
                            });
                        }
                    }
                }
                let _ = sbk_ok_all;
            }
            "resourcepacks" if opts.optimize_resourcepacks => {
                // 以顶层包为单位（zip 或目录）优化
                let mut packs: BTreeMap<String, Vec<&Found>> = BTreeMap::new();
                for f in &items_sorted {
                    let rest = f.rel.strip_prefix("resourcepacks/").unwrap_or(&f.rel);
                    let name = rest.split('/').next().unwrap_or("pack").to_string();
                    packs.entry(name).or_default().push(f);
                }
                let mut idx = 0usize;
                let total = packs.len().max(1);
                for (name, pfiles) in &packs {
                    if cancelled.load(Ordering::Relaxed) {
                        return Err(
                            crate::services::modpack_export::EXPORT_CANCELLED_MSG.to_string()
                        );
                    }
                    idx += 1;
                    progress(
                        "preprocess",
                        format!("预处理资源包：{name} ({idx}/{total})"),
                    );
                    let is_zip = name.to_ascii_lowercase().ends_with(".zip");
                    let mut produced: Option<(String, Vec<u8>, (String, String), Vec<String>)> =
                        None;
                    if is_zip && pfiles.len() == 1 {
                        let data = std::fs::read(&pfiles[0].abs).map_err(|e| e.to_string())?;
                        let src = (sha1_bytes(&data), sha256_bytes(&data));
                        match optimize_resource_zip(&data) {
                            Ok((out, warns)) => {
                                produced = Some((pfiles[0].rel.clone(), out, src, warns));
                            }
                            Err(e) => {
                                eprintln!("[qmodpack2] resourcepack {name} 优化失败，原样: {e}");
                            }
                        }
                    } else {
                        let out_rel = format!("resourcepacks/{name}.zip");
                        if found.iter().any(|f| f.rel == out_rel) {
                            eprintln!(
                                "[qmodpack2] resourcepack {name}: {out_rel} 已存在，目录保持原样"
                            );
                        } else {
                            let mut files: Vec<(String, Vec<u8>)> = Vec::new();
                            let mut src_combined: Vec<u8> = Vec::new();
                            let prefix = format!("resourcepacks/{name}/");
                            for f in pfiles {
                                let sub = f.rel.strip_prefix(&prefix).unwrap_or(&f.rel).to_string();
                                let data = std::fs::read(&f.abs).map_err(|e| e.to_string())?;
                                src_combined.extend_from_slice(&data);
                                files.push((sub, data));
                            }
                            let src = (sha1_bytes(&src_combined), sha256_bytes(&src_combined));
                            match optimize_resource_dir(&files) {
                                Ok((out, warns)) => {
                                    produced = Some((out_rel, out, src, warns));
                                }
                                Err(e) => {
                                    eprintln!(
                                        "[qmodpack2] resourcepack {name} 优化失败，原样: {e}"
                                    );
                                }
                            }
                        }
                    }
                    match produced {
                        Some((rel, out, src, warns)) => {
                            let mut e = make_entry(&rel, &out, Some(src));
                            e.install_path = None;
                            entries.push(e);
                            members.push(PackMember {
                                path: rel,
                                data: out,
                            });
                            let prev = pre.get_or_insert(Preprocess {
                                tool: PreprocessTool::Packsquash,
                                version: Some("qmodpack2-resource-lossless".into()),
                                lossy: false,
                                reconstruct_equivalent: None,
                                options: None,
                                warnings: vec![],
                            });
                            prev.warnings.extend(warns);
                        }
                        None => {
                            for f in pfiles {
                                let data = std::fs::read(&f.abs).map_err(|e| e.to_string())?;
                                entries.push(make_entry(&f.rel, &data, None));
                                members.push(PackMember {
                                    path: f.rel.clone(),
                                    data,
                                });
                            }
                        }
                    }
                }
            }
            "shaderpacks" if opts.minify_shaderpacks => {
                let mut idx = 0usize;
                let total = items_sorted.len().max(1);
                let mut warns: Vec<String> = Vec::new();
                for f in &items_sorted {
                    if cancelled.load(Ordering::Relaxed) {
                        return Err(
                            crate::services::modpack_export::EXPORT_CANCELLED_MSG.to_string()
                        );
                    }
                    idx += 1;
                    progress(
                        "preprocess",
                        format!("预处理光影包：{} ({idx}/{total})", f.rel),
                    );
                    let data = std::fs::read(&f.abs).map_err(|e| e.to_string())?;
                    let src = (sha1_bytes(&data), sha256_bytes(&data));
                    let ext = f.rel.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
                    let (out, w) = if ext == "zip" {
                        match optimize_resource_zip(&data) {
                            Ok((out, mut w)) => {
                                warns.append(&mut w);
                                (out, None)
                            }
                            Err(e) => (data.clone(), Some(format!("{}: {e}", f.rel))),
                        }
                    } else {
                        minify_bytes(&f.rel, &data)
                    };
                    if let Some(w) = w {
                        warns.push(w);
                    }
                    let changed = out != data;
                    let entry = make_entry(&f.rel, &out, if changed { Some(src) } else { None });
                    entries.push(entry);
                    members.push(PackMember {
                        path: f.rel.clone(),
                        data: out,
                    });
                }
                if !warns.is_empty() {
                    pre = Some(Preprocess {
                        tool: PreprocessTool::Qmodpack2Minify,
                        version: Some(env!("CARGO_PKG_VERSION").into()),
                        lossy: false,
                        reconstruct_equivalent: None,
                        options: None,
                        warnings: warns,
                    });
                }
            }
            _ => {
                let mut idx = 0usize;
                let total = items_sorted.len().max(1);
                for f in &items_sorted {
                    if cancelled.load(Ordering::Relaxed) {
                        return Err(
                            crate::services::modpack_export::EXPORT_CANCELLED_MSG.to_string()
                        );
                    }
                    idx += 1;
                    progress("compress", format!("压缩文件：{} ({idx}/{total})", f.rel));
                    let data = std::fs::read(&f.abs).map_err(|e| e.to_string())?;
                    // 其余归档内做 JSON 文本 minify（不改二进制）? 保持无损原样，避免改变配置
                    entries.push(make_entry(&f.rel, &data, None));
                    members.push(PackMember {
                        path: f.rel.clone(),
                        data,
                    });
                }
            }
        }

        entries.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));
        progress(
            "compress",
            format!("压缩归档：{key}.7z ({group_idx}/{})", groups_len(&groups)),
        );
        let bytes = pack_solid(&members, DICT_SIZE)?;
        let archive = Archive {
            file: format!("{key}.7z"),
            compression: "lzma2".into(),
            solid: true,
            dict_size: Some(DICT_SIZE),
            block_size: None,
            preprocess: pre,
            entries,
        };
        overrides_bytes.insert(key, bytes);
        ov.archives.set(key, archive);
    }

    // 4. 顶层 index
    let mut idx = PackIndex::new(
        if meta.name.is_empty() {
            root_name.to_string()
        } else {
            meta.name.clone()
        },
        if meta.version.is_empty() {
            "1.0.0".to_string()
        } else {
            meta.version.clone()
        },
    );
    idx.description = meta.description.clone();
    idx.author = meta.author.clone();
    idx.instance = Some(InstanceInfo {
        name: Some(if meta.name.is_empty() {
            root_name.to_string()
        } else {
            meta.name.clone()
        }),
        icon: meta.icon.as_ref().map(|(n, _)| n.clone()),
        max_memory: meta.max_memory,
        jvm_args: meta.jvm_args.clone(),
    });
    idx.components = meta.components.clone();
    for (uid, path, data) in &meta.patches {
        idx.patches.push(PatchEntry {
            uid: uid.clone(),
            path: path.clone(),
            size: data.len() as u64,
            sha256: sha256_bytes(data),
        });
    }
    for (path, data) in &meta.libraries {
        idx.libraries.push(LibraryEntry {
            path: path.clone(),
            size: data.len() as u64,
            sha1: sha1_bytes(data),
            sha256: sha256_bytes(data),
        });
    }

    // 5. files.mr / files.cf（MR 优先）
    let mut seen_mr: HashSet<String> = HashSet::new();
    let mut seen_cf: HashSet<String> = HashSet::new();
    let mut mr_files: Vec<MrFile> = Vec::new();
    let mut cf_files: Vec<CfFile> = Vec::new();
    let mut mr_units: HashSet<String> = HashSet::new();
    for (rel, hit) in &mr_units_out {
        if !seen_mr.insert(rel.clone()) {
            continue;
        }
        mr_units.insert(rel.clone());
        let file_name = rel.rsplit('/').next().unwrap_or("").to_string();
        mr_files.push(MrFile {
            path: rel.clone(),
            file_name,
            name: hit.name.clone(),
            hash: format!("sha1:{}", hit.sha1),
            url: hit.url.clone(),
            size: hit.size,
            overridden: false,
        });
    }
    mr_files.sort_by(|a, b| a.path.cmp(&b.path));
    for (rel, hit) in &cf_units_out {
        if mr_units.contains(rel) {
            continue;
        }
        if !seen_cf.insert(rel.clone()) {
            continue;
        }
        let file_name = rel.rsplit('/').next().unwrap_or("").to_string();
        cf_files.push(CfFile {
            path: rel.clone(),
            file_name,
            name: hit.cf_name.clone(),
            file_id: hit.file_id,
            mod_id: hit.mod_id,
            hash: if hit.cf_fingerprint.is_empty() {
                None
            } else {
                Some(hit.cf_fingerprint.clone())
            },
            size: hit.size,
            overridden: false,
        });
    }
    cf_files.sort_by(|a, b| a.path.cmp(&b.path));
    idx.files = Files {
        mr: mr_files,
        cf: cf_files,
    };

    // 6. 容器组装（顺序：index 最先）
    container_members.push(ContainerMember {
        path: "qmodpack.index.json".into(),
        data: serde_json::to_vec_pretty(&idx).map_err(|e| e.to_string())?,
    });
    if let Some((icon_name, icon_data)) = &meta.icon {
        container_members.push(ContainerMember {
            path: icon_name.clone(),
            data: icon_data.clone(),
        });
    }
    for (_, path, data) in &meta.patches {
        container_members.push(ContainerMember {
            path: path.clone(),
            data: data.clone(),
        });
    }
    for (path, data) in &meta.libraries {
        container_members.push(ContainerMember {
            path: format!("libraries/{path}"),
            data: data.clone(),
        });
    }
    container_members.push(ContainerMember {
        path: "overrides/index.json".into(),
        data: serde_json::to_vec_pretty(&ov).map_err(|e| e.to_string())?,
    });
    for (key, bytes) in &overrides_bytes {
        container_members.push(ContainerMember {
            path: format!("overrides/{key}.7z"),
            data: bytes.clone(),
        });
    }

    let bytes = write_container(&container_members)?;
    let _ = total_groups;
    Ok(bytes)
}

fn groups_len(groups: &BTreeMap<&'static str, Vec<&Found>>) -> usize {
    groups.len().max(1)
}

/// 世界目录：`saves/<world>/.../<file>` → `<root>/saves/<world>`。
fn world_dir_of(f: &Found) -> PathBuf {
    let rest = f.rel.strip_prefix("saves/").unwrap_or(&f.rel);
    let pops = rest.split('/').count().saturating_sub(2);
    let mut cur = f.abs.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    for _ in 0..pops {
        cur.pop();
    }
    cur
}

/// 目录型包拼装成确定性 zip（相对路径相对 `pack_root/<name>/`），供反查整包哈希。
fn link_dir_as_zip(files: &[&Found], dst: &Path) -> Result<(), String> {
    let mut members: Vec<(String, &Path)> = Vec::with_capacity(files.len());
    for f in files {
        // rel 形如 resourcepacks/<name>/<sub>；取 pack 名之后的部分
        let parts: Vec<&str> = f.rel.splitn(3, '/').collect();
        if parts.len() < 3 {
            continue;
        }
        members.push((parts[2].to_string(), f.abs.as_path()));
    }
    members.sort_by(|a, b| a.0.cmp(&b.0));
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut cursor);
        let deflate = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(6))
            .last_modified_time(
                zip::DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0).unwrap_or_default(),
            );
        for (sub, abs) in &members {
            z.start_file(sub.as_str(), deflate)
                .map_err(|e| e.to_string())?;
            let data = std::fs::read(abs).map_err(|e| e.to_string())?;
            z.write_all(&data).map_err(|e| e.to_string())?;
        }
        z.finish().map_err(|e| e.to_string())?;
    }
    std::fs::write(dst, cursor.into_inner()).map_err(|e| e.to_string())
}

/// 外部注入的 v2 反查能力（由 `modpack_export` 适配 core 提供）。
pub struct V2LookupHit {
    pub url: String,
    pub sha1: String,
    pub size: u64,
    pub name: Option<String>,
    // CF 侧
    pub file_id: u64,
    pub mod_id: u64,
    pub cf_name: Option<String>,
    pub cf_fingerprint: String,
}

impl V2LookupHit {
    pub fn from_mr(url: String, sha1: String, size: u64, name: Option<String>) -> Self {
        Self {
            url,
            sha1,
            size,
            name,
            file_id: 0,
            mod_id: 0,
            cf_name: None,
            cf_fingerprint: String::new(),
        }
    }
    pub fn from_cf(
        mod_id: u64,
        file_id: u64,
        file_name: Option<String>,
        fingerprint: String,
        size: Option<u64>,
    ) -> Self {
        Self {
            url: String::new(),
            sha1: String::new(),
            size: size.unwrap_or(0),
            name: None,
            file_id,
            mod_id,
            cf_name: file_name,
            cf_fingerprint: fingerprint,
        }
    }
}

pub struct LookupUnit {
    pub rel: String,
    pub abs: PathBuf,
}

/// 反查结果对：(MR 命中, CF 命中)。
pub type V2LookupResult =
    Result<(HashMap<String, V2LookupHit>, HashMap<String, V2LookupHit>), String>;

/// 反查接口：实现方（modpack_export）调用 core 的 MR/CF 反查。
pub trait V2Lookup {
    fn lookup<'a>(
        &'a self,
        root: &'a Path,
        units: &'a [LookupUnit],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = V2LookupResult> + Send + 'a>>;
}
