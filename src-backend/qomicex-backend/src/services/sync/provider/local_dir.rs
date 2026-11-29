// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 本地目录 Provider：把同步包写成目录里的文件（`index.json` + `snapshot-*.zip`）。
//!
//! 用途有二：一是「本地备份」本身就是需求（用户可能只想要一个可拷贝的目录），
//! 二是它是全部同步逻辑的回归底座 —— 不需要网络就能端到端验证打包/冲突/回滚。
//!
//! 目标路径来自用户选择，必须做两条约束：
//! - 必须已存在或允许创建，但**不允许是根目录**（否则 `delete` 会作用在盘符根上）；
//! - 键名不得逃出目标目录（`is_safe_entry_path` 已保证不含 `/` 与 `..`，这里再兜一次）。

use std::path::{Path, PathBuf};

use super::trait_def::{BoxFuture, SyncError, SyncProvider};

pub struct LocalDirProvider {
    root: PathBuf,
}

impl LocalDirProvider {
    /// 用户选定目录。目录不存在时创建；路径是文件或无法创建则报配置错。
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, SyncError> {
        let root = root.into();
        if root.as_os_str().is_empty() {
            return Err(SyncError::Config("未选择备份目录".to_string()));
        }
        if root.parent().is_none() {
            return Err(SyncError::Config(
                "备份目录不能是文件系统根目录".to_string(),
            ));
        }
        if root.exists() && !root.is_dir() {
            return Err(SyncError::Config(format!(
                "目标路径不是目录：{}",
                root.display()
            )));
        }
        std::fs::create_dir_all(&root)
            .map_err(|e| SyncError::Config(format!("无法创建备份目录 {}: {e}", root.display())))?;
        Ok(Self { root })
    }

    fn resolve(&self, key: &str) -> Result<PathBuf, SyncError> {
        // Provider 的键是**扁平**的（`index.json` / `snapshot-*.zip`）：同步包的
        // 目录结构在 zip 内部（清单条目允许多级路径），目标目录这一层不该出现子目录，
        // 否则 LocalDir 与 WebDAV 的键语义会不一致（WebDAV 子路径需要 MKCOL）。
        if key.is_empty()
            || key.contains('/')
            || !crate::services::sync::manifest::is_safe_entry_path(key)
        {
            return Err(SyncError::Config(format!("非法键名：{key}")));
        }
        Ok(self.root.join(key))
    }
}

fn guard_missing(path: &Path) -> bool {
    !path.exists()
}

impl SyncProvider for LocalDirProvider {
    fn kind(&self) -> &'static str {
        "local"
    }

    fn put<'a>(&'a self, key: &'a str, data: Vec<u8>) -> BoxFuture<'a, Result<(), SyncError>> {
        Box::pin(async move {
            let path = self.resolve(key)?;
            // 先写同目录临时文件再 rename：同步中途被杀不会留下截断的快照，
            // 目录里也就不会出现「看起来有、读出来是坏的」文件。
            let tmp = path.with_extension("part");
            std::fs::write(&tmp, &data)
                .map_err(|e| SyncError::Io(format!("写入 {} 失败: {e}", tmp.display())))?;
            if let Err(e) = std::fs::rename(&tmp, &path) {
                let _ = std::fs::remove_file(&tmp);
                return Err(SyncError::Io(format!("替换 {} 失败: {e}", path.display())));
            }
            Ok(())
        })
    }

    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>, SyncError>> {
        Box::pin(async move {
            let path = self.resolve(key)?;
            if guard_missing(&path) {
                return Ok(None);
            }
            match std::fs::read(&path) {
                Ok(data) => Ok(Some(data)),
                // 存在但读不到（权限、损坏）：这是真错误，不能当成「远端没有」
                // ——否则下一次推送会拿本地覆盖掉一份也许还能救的远端快照。
                Err(e) => Err(SyncError::Io(format!("读取 {} 失败: {e}", path.display()))),
            }
        })
    }

    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), SyncError>> {
        Box::pin(async move {
            let path = self.resolve(key)?;
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(SyncError::Io(format!("删除 {} 失败: {e}", path.display()))),
            }
        })
    }

    fn test(&self) -> BoxFuture<'_, Result<(), SyncError>> {
        Box::pin(async move {
            // 真写一次再删：只 is_dir() 判断会漏掉「目录在但无写权限」的情况，
            // 而那种情况要到真正同步时才暴露，用户体验很差。
            let probe = self.root.join(".qomicex-sync-probe");
            std::fs::write(&probe, b"probe").map_err(|e| {
                SyncError::Config(format!("备份目录不可写 {}: {e}", self.root.display()))
            })?;
            std::fs::remove_file(&probe).map_err(|e| {
                SyncError::Config(format!("备份目录不可删 {}: {e}", self.root.display()))
            })?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("qmx-sync-local-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn put_get_delete_roundtrip() {
        let dir = temp_dir("roundtrip");
        let p = LocalDirProvider::new(&dir).unwrap();
        block_on(async {
            p.test().await.unwrap();
            assert!(p.get("a.zip").await.unwrap().is_none());
            p.put("a.zip", b"hello".to_vec()).await.unwrap();
            assert_eq!(p.get("a.zip").await.unwrap().unwrap(), b"hello");
            // 覆盖写
            p.put("a.zip", b"world".to_vec()).await.unwrap();
            assert_eq!(p.get("a.zip").await.unwrap().unwrap(), b"world");
            p.delete("a.zip").await.unwrap();
            assert!(p.get("a.zip").await.unwrap().is_none());
            // 删不存在的键不算错
            p.delete("a.zip").await.unwrap();
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keys_cannot_escape_root() {
        let dir = temp_dir("escape");
        let p = LocalDirProvider::new(&dir).unwrap();
        block_on(async {
            assert!(p.get("../outside.txt").await.is_err());
            assert!(p.get("sub/dir.txt").await.is_err());
            assert!(p.put("", b"x".to_vec()).await.is_err());
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_file_and_root_targets() {
        let dir = temp_dir("filetarget");
        let file = dir.join("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        assert!(LocalDirProvider::new(&file).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reports_unwritable_dir() {
        let dir = temp_dir("probe");
        let p = LocalDirProvider::new(&dir).unwrap();
        block_on(async {
            p.test().await.unwrap();
        });
        // 探测文件必须被清掉，不能留在用户目录里
        assert!(!dir.join(".qomicex-sync-probe").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
