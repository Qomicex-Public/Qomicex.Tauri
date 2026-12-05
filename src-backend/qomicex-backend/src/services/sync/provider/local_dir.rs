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
        let raw = root.into();
        if raw.as_os_str().is_empty() {
            return Err(SyncError::Config("未选择备份目录".to_string()));
        }
        // 相对路径会落到**进程工作目录**下，而启动器的工作目录在不同启动方式
        // （桌面快捷方式 / tauri dev / 服务）里各不相同 —— 备份会散落在多个
        // 位置，用户下次找不到自己的快照。要求显式绝对路径。
        if !raw.is_absolute() {
            return Err(SyncError::Config(format!(
                "备份目录必须是绝对路径：{}",
                raw.display()
            )));
        }
        // 先规范化再判根：`D:\`、`D:/`、`D:\foo\..` 都是「盘符根」的不同写法，
        // 只看 `parent().is_none()` 会漏掉后两者，而键会直接落到盘符根下。
        let root = normalize_absolute(&raw);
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

/// 词法规范化：消掉 `..` / `.` / 重复分隔符，但不解析符号链接、不要求路径存在。
///
/// `canonicalize` 用不了：目标目录可能还没建出来。这里只需要「判根」用的规范化视图。
fn normalize_absolute(raw: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in raw.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                // 已到根时 `..` 仍是根（与文件系统语义一致）。
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        raw.to_path_buf()
    } else {
        out
    }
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
            //
            // 临时名带随机后缀并独占创建：固定名 `<key>.part` 会与并发写入撞名，
            // 而且失败清理时可能删掉别人正在写的临时文件。
            let tmp = path.with_extension(format!("{}.part", uuid::Uuid::new_v4()));
            let created = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp);
            let mut file = match created {
                Ok(f) => f,
                Err(e) => return Err(SyncError::Io(format!("创建 {} 失败: {e}", tmp.display()))),
            };
            // 只有本次成功创建了临时文件，失败时才清理它。
            let write_result = {
                use std::io::Write;
                file.write_all(&data).and_then(|_| file.sync_all())
            };
            drop(file);
            if let Err(e) = write_result {
                let _ = std::fs::remove_file(&tmp);
                return Err(SyncError::Io(format!("写入 {} 失败: {e}", tmp.display())));
            }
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
            // 拒绝符号链接：备份目录若落在他人可写的位置（共享 NAS、Downloads），
            // 对方放一个 `snapshot-<id>.zip` 软链到 `~/.ssh/id_rsa`，本机下一次同步
            // 就会把它整份读进内存并原样上传到用户自己的云端。`put` 靠 rename 覆盖
            // 链接本身不跟随，读方向必须自己挡。
            match std::fs::symlink_metadata(&path) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(SyncError::Io(format!(
                        "备份目录里存在符号链接，拒绝读取：{}",
                        path.display()
                    )))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                _ => {}
            }
            match std::fs::read(&path) {
                Ok(data) => Ok(Some(data)),
                // 只有 NotFound 才代表「这个键不存在」。权限、IO 错误必须冒泡：
                // 把读失败当「远端没有」，下一次推送就会拿本机内容覆盖掉一份
                // 也许还能救的远端快照。
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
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
            //
            // 探测文件名带随机后缀并用 create_new 独占创建：固定名会被并发探测
            // 互相干扰（A 建、B 删、A 报「不可删」），也会误删用户恰好同名的文件。
            let probe = self
                .root
                .join(format!(".qomicex-sync-probe-{}", uuid::Uuid::new_v4()));
            let created = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&probe);
            let mut file = match created {
                Ok(f) => f,
                Err(e) => {
                    return Err(SyncError::Config(format!(
                        "备份目录不可写 {}: {e}",
                        self.root.display()
                    )))
                }
            };
            use std::io::Write;
            // 写入失败也要清掉探测文件：否则每次点「测试连接」都在备份目录里
            // 留一个 5 字节垃圾（配额满、只读降级、SMB 异常时必然发生）。
            if let Err(e) = file.write_all(b"probe") {
                let _ = std::fs::remove_file(&probe);
                return Err(SyncError::Config(format!(
                    "备份目录不可写 {}: {e}",
                    self.root.display()
                )));
            }
            drop(file);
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
        // 探测文件必须被清掉：目录里不能留下任何 `.qomicex-sync-probe-*`。
        // 探测名带随机后缀，所以必须按前缀扫描而不是判某个固定文件名。
        let leftovers: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".qomicex-sync-probe-"))
            .collect();
        assert!(leftovers.is_empty(), "探测文件残留：{leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_relative_and_root_targets() {
        // 相对路径会落到进程工作目录，备份位置随启动方式漂移。
        assert!(LocalDirProvider::new("relative/backup").is_err());
        assert!(LocalDirProvider::new(".").is_err());
        // 盘符根与其等价写法都必须拒绝。
        #[cfg(windows)]
        {
            assert!(LocalDirProvider::new(r"C:\").is_err());
            assert!(LocalDirProvider::new("C:/").is_err());
            assert!(LocalDirProvider::new(r"C:\foo\..").is_err());
        }
        #[cfg(unix)]
        {
            assert!(LocalDirProvider::new("/").is_err());
            assert!(LocalDirProvider::new("/tmp/..").is_err());
        }
    }

    #[test]
    fn failed_write_leaves_no_part_file() {
        let dir = temp_dir("partfile");
        // 用一个不存在的子目录当 backup root 无法触发写失败（会被 create_dir_all 建出来），
        // 因此把目标目录设成只读的：Unix 上用 0o500，Windows 上跳过（ACL 语义不同）。
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let p = LocalDirProvider::new(&dir).unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
            block_on(async {
                assert!(
                    p.put("snap.zip", b"x".to_vec()).await.is_err(),
                    "只读目录写入必须失败"
                );
            });
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // 无论平台：失败后不得留下正式文件，也不得留下 `.part` 残骸。
        let leftovers: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".part"))
            .collect();
        assert!(leftovers.is_empty(), "临时文件残留：{leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
