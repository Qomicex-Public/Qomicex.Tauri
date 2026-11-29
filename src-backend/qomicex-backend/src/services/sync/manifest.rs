// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 同步包格式与指纹。
//!
//! 包就是一个 zip：
//!
//! ```text
//! qomicex-sync.zip
//! ├── manifest.json       本文件描述的清单（必须最后写，大小写敏感）
//! ├── settings.json                    脱敏投影，不是原 settings.json
//! ├── instances.json                   投影：剥 accessToken / account* / iconData / gameDir
//! ├── groups.json
//! ├── favorites/resource_favorites.json
//! ├── favorites/resource_favorite_folders.json
//! ├── plugins/plugin-states.json
//! ├── plugins/plugin-permissions.json
//! ├── instance-config/<instanceId>.json
//! └── saves/<instanceId>/<相对路径>    仅参与同步的实例
//! ```
//!
//! 路径统一用 `/`（zip 规范），读端再按平台拆；这是跨平台唯一安全的写法。
//! 拒绝 `..`、绝对路径、盘符、UNC —— 由 [`is_safe_entry_path`] 统一兜住。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const FORMAT: &str = "qomicex-sync";
pub const SCHEMA_VERSION: u32 = 1;

/// 清单文件在包内的固定名字。
pub const MANIFEST_NAME: &str = "manifest.json";

/// 同步包内单个文件的描述。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// 包内相对路径，`/` 分隔。
    pub path: String,
    /// 内容 SHA-256 的十六进制小写。
    pub sha256: String,
    pub size: u64,
}

/// 同步包清单。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    pub created_at: String,
    /// 生成该包的启动器版本，仅用于诊断。
    #[serde(default)]
    pub launcher_version: String,
    /// 是否包含存档。`false` 时包里不会出现 `saves/` 前缀条目。
    pub include_saves: bool,
    /// 参与本次同步的实例 id（`instance-config/` 与 `saves/` 都按此过滤）。
    #[serde(default)]
    pub instance_ids: Vec<String>,
    /// 除 manifest 之外的全部条目，按 `path` 升序。
    pub entries: Vec<Entry>,
}

impl Manifest {
    pub fn new(include_saves: bool, instance_ids: Vec<String>) -> Self {
        Self {
            format: FORMAT.to_string(),
            version: SCHEMA_VERSION,
            created_at: chrono::Local::now().to_rfc3339(),
            launcher_version: crate::state::APP_VERSION.to_string(),
            include_saves,
            instance_ids,
            entries: Vec::new(),
        }
    }

    /// 收尾：按路径排序后固化，保证同一份内容产出的清单字节稳定
    /// （否则「内容没变」的判定会因顺序抖动而误报变更）。
    pub fn finish(mut self) -> Self {
        self.entries.sort_by(|a, b| a.path.cmp(&b.path));
        self
    }

    /// 按路径查条目（诊断/测试用）。
    #[cfg(test)]
    pub fn entry(&self, path: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.path == path)
    }
    /// 结构自检：格式名、版本、路径安全性、重名。
    pub fn validate(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!("不是 Qomicex 同步包（format={}）", self.format));
        }
        if self.version > SCHEMA_VERSION {
            return Err(format!(
                "同步包版本 {} 高于当前启动器支持的 {SCHEMA_VERSION}，请升级启动器",
                self.version
            ));
        }
        let mut seen = std::collections::HashSet::with_capacity(self.entries.len());
        for e in &self.entries {
            if e.path == MANIFEST_NAME {
                return Err("清单不得把自身列为条目".to_string());
            }
            if !is_safe_entry_path(&e.path) {
                return Err(format!("同步包含非法路径：{}", e.path));
            }
            if !seen.insert(e.path.as_str()) {
                return Err(format!("同步包含重复条目：{}", e.path));
            }
        }
        Ok(())
    }
}

/// 包内路径是否安全：必须是相对路径、`/` 分隔、无 `..`、无盘符、无 UNC、无空段。
pub fn is_safe_entry_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 1024 {
        return false;
    }
    if path.starts_with('/') || path.contains('\\') || path.contains(':') {
        return false;
    }
    // 控制字符 / NUL 一律拒绝（Windows 文件名合法字符之外的东西不该出现在包里）。
    if path.chars().any(|c| c.is_control()) {
        return false;
    }
    path.split('/').all(|seg| {
        !seg.is_empty() && seg != "." && seg != ".." && !seg.ends_with(' ') && !seg.ends_with('.')
    })
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex_lower(&Sha256::digest(data))
}

/// 流式摘要，避免把大文件整份读进内存。
pub fn sha256_file_hex(path: &std::path::Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

fn hex_lower(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_paths_reject_traversal_and_absolute() {
        assert!(is_safe_entry_path("saves/World/level.dat"));
        assert!(is_safe_entry_path("settings.json"));
        assert!(!is_safe_entry_path("../escape.json"));
        assert!(!is_safe_entry_path("saves/../../escape.json"));
        assert!(!is_safe_entry_path("/abs/path"));
        assert!(!is_safe_entry_path("C:/Windows/x"));
        assert!(!is_safe_entry_path(r"saves\World\level.dat"));
        assert!(!is_safe_entry_path("a//b"));
        assert!(!is_safe_entry_path("./a"));
        assert!(!is_safe_entry_path(""));
        assert!(!is_safe_entry_path("dir/"));
        assert!(!is_safe_entry_path("a\u{0}b"));
    }

    #[test]
    fn manifest_finish_sorts_and_validate_rejects_duplicates() {
        let mut m = Manifest::new(false, vec!["i1".into()]);
        m.entries = vec![
            Entry {
                path: "z.json".into(),
                sha256: sha256_hex(b"z"),
                size: 1,
            },
            Entry {
                path: "a.json".into(),
                sha256: sha256_hex(b"a"),
                size: 1,
            },
        ];
        let m = m.finish();
        assert_eq!(m.entries[0].path, "a.json");
        assert!(m.validate().is_ok());

        let mut dup = m.clone();
        dup.entries.push(dup.entries[0].clone());
        assert!(dup.validate().is_err());
    }

    #[test]
    fn manifest_rejects_unknown_format_and_newer_version() {
        let mut m = Manifest::new(false, vec![]);
        m.format = "other".into();
        assert!(m.validate().is_err());

        let mut m = Manifest::new(false, vec![]);
        m.version = SCHEMA_VERSION + 1;
        assert!(m.validate().is_err());
    }

    #[test]
    fn sha256_matches_known_vector() {
        // "abc" 的 SHA-256（NIST 向量）。
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
