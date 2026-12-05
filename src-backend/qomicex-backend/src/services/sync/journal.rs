// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 落盘日志与回滚（`QML/sync-journal.json` + `QML/sync-backup/<stamp>/`）。
//!
//! 恢复动作会**覆盖用户数据**（设置、实例清单、存档）。这里的规则与
//! `services/modpack_update.rs` 的 journal 一致：
//!
//! 1. 写盘前把将被覆盖的东西搬进备份目录，并在 journal 里登记；
//! 2. journal 先落盘（状态 `applying`），再动用户数据；
//! 3. 任一步失败 → 按登记逆序还原；
//! 4. 启动时发现 `applying`（上次被强杀）→ 自动回滚，不猜「也许写完了」。
//!
//! 备份用 `rename`（同卷内几乎瞬时）而不是复制：存档动辄几百 MB，复制一份
//! 会让「恢复一次存档」的磁盘占用翻倍且耗时数分钟。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::paths;

/// 单个待覆盖目标的备份记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    /// 目标绝对路径（本机路径，journal 不上云）。
    pub target: String,
    /// 备份目录内的相对名（`file-0001` / `dir-0002`）。
    pub backup_name: String,
    /// 目标原来是否存在。不存在表示「本次新增」，回滚时要删除。
    pub existed: bool,
    /// 目标是目录还是文件。
    pub is_dir: bool,
    /// 回滚时这个条目是否已还原成功。
    ///
    /// 部分失败后 journal 会保持 `Applying` 等下次启动重试。已还原的条目备份已被
    /// rename 走，重试时必须跳过 —— 否则会一直报「备份缺失」，journal 永远停在
    /// `Applying`，每次启动都重跑一遍并失败一次。同理 `existed == false` 的删除
    /// 只应在首次回滚时执行：重试时用户可能已在该位置放了新数据。
    #[serde(default)]
    pub restored: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JournalStatus {
    /// 正在写用户数据。
    Applying,
    /// 全部写成功。
    Applied,
    /// 已回滚。
    RolledBack,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Journal {
    pub version: u32,
    pub stamp: String,
    pub status: JournalStatus,
    pub created_at: String,
    pub entries: Vec<JournalEntry>,
}

pub const JOURNAL_VERSION: u32 = 1;

impl Journal {
    fn new(stamp: &str) -> Self {
        Self {
            version: JOURNAL_VERSION,
            stamp: stamp.to_string(),
            status: JournalStatus::Applying,
            created_at: chrono::Local::now().to_rfc3339(),
            entries: Vec::new(),
        }
    }
}

pub fn backup_dir(stamp: &str) -> PathBuf {
    paths::backup_root().join(stamp)
}

pub fn load() -> Option<Journal> {
    let raw = std::fs::read_to_string(paths::journal_path()).ok()?;
    match serde_json::from_str::<Journal>(&raw) {
        Ok(j) => Some(j),
        Err(e) => {
            tracing::warn!(error = %e, "同步 journal 解析失败，忽略");
            None
        }
    }
}

fn save(journal: &Journal) -> Result<(), String> {
    let path = paths::journal_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    let json = serde_json::to_string_pretty(journal).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| format!("写 journal 失败: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("替换 journal 失败: {e}"))
}

/// 清掉终态 journal（成功或已回滚）；失败必须冒泡，否则调用方会以为清理成功。
pub fn clear_journal() -> Result<(), String> {
    match std::fs::remove_file(paths::journal_path()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("删除同步 journal 失败: {e}")),
    }
}

/// 忽略错误的清理版本：仅用于「已经失败、正在收尾」的路径。
pub fn clear() {
    let _ = clear_journal();
}

/// 合法的回滚目标：必须在启动器数据目录或某个实例的游戏目录之下。
///
/// journal 是本机文件，篡改它已经需要本机写权限；这条校验是为了防止
/// 「一份从别处拷来的 journal」把文件写到你没预期的位置。
fn is_allowed_target(target: &Path, base: &Path, game_roots: &[PathBuf]) -> bool {
    if target.starts_with(base) {
        return true;
    }
    game_roots.iter().any(|root| target.starts_with(root))
}

/// 应用一组「目标 → 内容」的写入操作，全程可回滚。
///
/// 目录替换用 `rename` 把已就绪的暂存目录搬到目标位置；文件写入走
/// 「临时文件 + rename」保证目标不会出现半截内容。
#[derive(Default)]
pub struct WriteBatch {
    /// 目录替换操作：目标目录 + 已就绪的新内容目录（同一卷，可 rename）。
    pub dir_replaces: Vec<(PathBuf, PathBuf)>,
    /// 文件写入操作：目标文件 + 内容。
    pub file_writes: Vec<(PathBuf, Vec<u8>)>,
}

/// 应用写入；失败自动回滚。
pub fn apply(
    batch: WriteBatch,
    base: &Path,
    game_roots: &[PathBuf],
) -> Result<Vec<String>, String> {
    if batch.dir_replaces.is_empty() && batch.file_writes.is_empty() {
        return Ok(Vec::new());
    }

    // 0.5 上一次写入若回滚失败，journal 还停在 `Applying`：它的条目记录着
    //     哪些原件还没还原。此时开新事务会把那份 journal 整份覆盖掉，恢复记录
    //     永久丢失；紧接着 `prune_stale` 还会清掉那批备份 —— 未还原数据的唯一副本。
    //     直接拒绝并让用户重启：重启时 `recover_pending` 会先把旧事务收尾。
    if let Some(old) = load() {
        if old.status == JournalStatus::Applying {
            return Err(format!(
                "上次同步写入（{}）尚未回滚完成，请重启启动器后再试",
                old.stamp
            ));
        }
    }

    // 1. 先校验**整个计划**的所有目标。必须在任何移动/写入之前做完：
    //    若边备份边校验，一个越界目标会让原件被移走、随后又被拒绝写回，
    //    用户数据就卡在备份目录里。
    for (target, _) in &batch.dir_replaces {
        if !is_allowed_target(target, base, game_roots) {
            return Err(format!("目标越界，已拒绝整批写入：{}", target.display()));
        }
    }
    for (target, _) in &batch.file_writes {
        if !is_allowed_target(target, base, game_roots) {
            return Err(format!("目标越界，已拒绝整批写入：{}", target.display()));
        }
    }

    let stamp = paths::new_backup_stamp();
    let backup = backup_dir(&stamp);
    std::fs::create_dir_all(&backup).map_err(|e| format!("创建备份目录失败: {e}"))?;

    let mut journal = Journal::new(&stamp);

    // 1. 先把「本次要处理哪些目标、各自备份名是什么」写进 journal 并落盘，
    //    然后才开始移动原件。否则「已移动第一个目标后被强杀」会留下一个
    //    原路径空缺、又没有 journal 可恢复的洞。
    let mut idx = 0usize;
    for (target, _) in &batch.dir_replaces {
        journal.entries.push(pending_entry(target, &mut idx, true));
    }
    for (target, _) in &batch.file_writes {
        journal.entries.push(pending_entry(target, &mut idx, false));
    }
    save(&journal)?;

    // 2. 备份阶段：逐个移动原件，每移动一个就把「是否真的存在过」落盘。
    //    任一步失败都走回滚 —— 此时前面的目标已经移走了。
    for i in 0..journal.entries.len() {
        let entry = journal.entries[i].clone();
        match backup_one(&entry, &backup) {
            Ok(existed) => {
                journal.entries[i].existed = existed;
                if let Err(e) = save(&journal) {
                    let rb = rollback(&mut journal, base, game_roots);
                    return Err(match rb {
                        Ok(()) => format!("{e}（已回滚）"),
                        Err(re) => format!("{e}；回滚也失败：{re}"),
                    });
                }
            }
            Err(e) => {
                let rb = rollback(&mut journal, base, game_roots);
                return Err(match rb {
                    Ok(()) => format!("{e}（备份阶段失败，已回滚）"),
                    Err(re) => format!("{e}；回滚也失败：{re}"),
                });
            }
        }
    }

    // 3. 写入阶段：失败即回滚。
    let result = (|| -> Result<Vec<String>, String> {
        let mut warnings = Vec::new();
        for (target, staged) in &batch.dir_replaces {
            // 目标已被 backup_one 移走；把暂存目录 rename 到位。
            if let Err(e) = std::fs::rename(staged, target) {
                // 跨卷时 rename 会失败，退回递归复制。
                copy_dir_recursive(staged, target).map_err(|e2| {
                    format!(
                        "写入目录 {} 失败: {e}; 复制重试也失败: {e2}",
                        target.display()
                    )
                })?;
                let _ = std::fs::remove_dir_all(staged);
                warnings.push(format!("{} 跨卷复制完成", target.display()));
            }
        }
        for (target, data) in &batch.file_writes {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("创建目录 {} 失败: {e}", parent.display()))?;
            }
            let tmp = target.with_extension("syncpart");
            std::fs::write(&tmp, data)
                .map_err(|e| format!("写入 {} 失败: {e}", target.display()))?;
            if let Err(e) = std::fs::rename(&tmp, target) {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("替换 {} 失败: {e}", target.display()));
            }
        }
        Ok(warnings)
    })();

    match result {
        Ok(warnings) => {
            journal.status = JournalStatus::Applied;
            // 必须确认 journal 已不再是 `Applying`：否则下次启动的
            // `recover_pending` 会把这次「已成功」的写入回滚掉，而调用方
            // 已经收到成功。宁可在清理失败时报错，也不能两边说法不一致。
            save(&journal).map_err(|e| format!("写入已完成，但同步 journal 落盘失败: {e}"))?;
            if let Err(e) = clear_journal() {
                return Err(format!("写入已完成，但同步 journal 清理失败: {e}"));
            }
            prune_stale(&stamp);
            Ok(warnings)
        }
        Err(e) => {
            let rollback = rollback(&mut journal, base, game_roots);
            let message = match rollback {
                Ok(()) => format!("{e}（已回滚到同步前状态）"),
                Err(re) => format!("{e}；回滚也失败：{re}（备份在 {}）", backup.display()),
            };
            Err(message)
        }
    }
}

/// 预登记一个目标（此时还没移动任何东西）。
fn pending_entry(target: &Path, idx: &mut usize, is_dir: bool) -> JournalEntry {
    let name = format!("{}-{idx:04}", if is_dir { "dir" } else { "file" });
    *idx += 1;
    JournalEntry {
        target: target.to_string_lossy().into_owned(),
        backup_name: name,
        // 此刻还没移动任何东西，`stat` 就是真相：登记时存在，回滚时就要负责还原；
        // 登记时不存在，回滚时删掉本次新增的内容即可。
        // 早先这里恒为 `false`，于是「journal 已落盘、备份尚未开始」时被杀，
        // 回滚会把原件当新增项删掉，而备份目录里什么都没有——数据无处可恢复。
        existed: target.exists(),
        is_dir,
        restored: false,
    }
}

/// 备份一个目标；不存在时返回 `false`（不造空文件），存在则移动并返回 `true`。
fn backup_one(entry: &JournalEntry, backup: &Path) -> Result<bool, String> {
    let target = PathBuf::from(&entry.target);
    let is_dir = entry.is_dir;
    if !target.exists() {
        return Ok(false);
    }
    let dest = backup.join(&entry.backup_name);
    // rename 优先（同卷瞬时）；跨卷退回复制 + 删除。
    if std::fs::rename(&target, &dest).is_err() {
        let copy = if is_dir {
            copy_dir_recursive(&target, &dest)
        } else {
            std::fs::create_dir_all(backup)
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    std::fs::copy(&target, &dest)
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                })
        };
        copy.map_err(|e| format!("备份 {} 失败: {e}", target.display()))?;
        let _ = if is_dir {
            std::fs::remove_dir_all(&target)
        } else {
            std::fs::remove_file(&target)
        };
    }
    Ok(true)
}

/// 逆序还原。幂等：重复调用不会损坏数据（已还原的条目跳过）。
pub fn rollback(journal: &mut Journal, base: &Path, game_roots: &[PathBuf]) -> Result<(), String> {
    let backup = backup_dir(&journal.stamp);
    let mut errors: Vec<String> = Vec::new();
    for idx in (0..journal.entries.len()).rev() {
        let entry = journal.entries[idx].clone();
        // 上一次回滚已还原成功：跳过。备份此刻已被 rename 走，再走一遍只会报
        // 「备份缺失」，让 journal 永远停在 Applying、每次启动都失败一次。
        if entry.restored {
            continue;
        }
        let target = PathBuf::from(&entry.target);
        if !is_allowed_target(&target, base, game_roots) {
            errors.push(format!("回滚目标越界，已跳过：{}", entry.target));
            continue;
        }
        if !entry.existed {
            // 本次新增的：删掉就还原了。
            let removed = if entry.is_dir {
                std::fs::remove_dir_all(&target)
            } else {
                std::fs::remove_file(&target)
            };
            match removed {
                Ok(()) => journal.entries[idx].restored = true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    journal.entries[idx].restored = true
                }
                Err(e) => errors.push(format!("删除 {} 失败: {e}", entry.target)),
            }
            continue;
        }
        let source = backup.join(&entry.backup_name);
        if !source.exists() {
            errors.push(format!("备份缺失，无法还原：{}", entry.target));
            continue;
        }
        if let Some(parent) = target.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                errors.push(format!("创建 {} 失败: {e}", parent.display()));
                continue;
            }
        }
        // 先清掉半截写入，再放回备份。
        let _ = if entry.is_dir {
            std::fs::remove_dir_all(&target)
        } else {
            std::fs::remove_file(&target)
        };
        let moved = std::fs::rename(&source, &target).or_else(|_| {
            if entry.is_dir {
                copy_dir_recursive(&source, &target)
            } else {
                std::fs::copy(&source, &target)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
        });
        match moved {
            Ok(()) => {
                journal.entries[idx].restored = true;
                // 逐条落盘：中途被强杀后重启，已还原的条目不会被重做。
                if let Err(e) = save(journal) {
                    tracing::warn!(error = %e, "回滚进度落盘失败");
                }
            }
            Err(e) => errors.push(format!("还原 {} 失败: {e}", entry.target)),
        }
    }

    if errors.is_empty() {
        journal.status = JournalStatus::RolledBack;
        save(journal)?;
        clear_journal()?;
        Ok(())
    } else {
        // 还有条目没还原：**保持 `Applying`**，让下次启动继续重试。
        // 已还原的条目记了 `restored`，重试时跳过（备份文件已被移走，
        // 不跳过会一直误报「备份缺失」）。
        // 只有全部成功才写终态，否则会永久丢掉未还原条目的恢复机会。
        let _ = save(journal);
        Err(errors.join("; "))
    }
}

/// 启动自愈：上次进程被杀时可能停在 `Applying`。
///
/// 返回是否做过回滚。**只有** `Applying` 会被处理：`Applied` 残留的 journal
/// 说明写盘成功了，只是没来得及清文件，直接清掉即可。
pub fn recover_pending(base: &Path, game_roots: &[PathBuf]) -> Option<Result<(), String>> {
    let mut journal = load()?;
    match journal.status {
        JournalStatus::Applying => {
            tracing::warn!(
                stamp = %journal.stamp,
                entries = journal.entries.len(),
                "发现未完成的同步写入，开始回滚"
            );
            Some(rollback(&mut journal, base, game_roots))
        }
        JournalStatus::Applied | JournalStatus::RolledBack => {
            clear();
            None
        }
    }
}

/// 只保留最近 5 次备份目录，避免每次同步都留一份陈旧副本。
fn prune_stale(current_stamp: &str) {
    const KEEP: usize = 5;
    let root = paths::backup_root();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return;
    };
    // 未收尾的 journal 引用的备份不能删：那是尚未还原数据的唯一副本。
    let pending_stamp = load()
        .filter(|j| j.status == JournalStatus::Applying)
        .map(|j| j.stamp);
    // 目录名是 `YYYYMMDD-HHMMSS-mmm`，字典序即时间序；降序后保留最新 KEEP 个。
    let mut dirs: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            (name, e.path())
        })
        .collect();
    dirs.sort_by(|a, b| b.0.cmp(&a.0));
    for (name, path) in dirs.into_iter().skip(KEEP) {
        if name == current_stamp {
            continue;
        }
        if pending_stamp.as_deref() == Some(name.as_str()) {
            continue;
        }
        let _ = std::fs::remove_dir_all(&path);
    }
}

/// 递归复制目录（跨卷 rename 失败时的退路）。
///
/// 逐条传播错误：`read_dir` 的迭代项可以是 `Err`（磁盘故障、权限中途变化），
/// 用 `flatten()` 丢弃它会让「不完整的副本」被当成成功，随后原件被删除。
pub fn copy_dir_recursive(source: &Path, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| format!("创建 {} 失败: {e}", dest.display()))?;
    let read =
        std::fs::read_dir(source).map_err(|e| format!("读取 {} 失败: {e}", source.display()))?;
    for entry in read {
        let entry = entry.map_err(|e| format!("读取 {} 条目失败: {e}", source.display()))?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        let meta = entry
            .metadata()
            .map_err(|e| format!("读取 {} 元信息失败: {e}", from.display()))?;
        // 符号链接按链接本身复制，不要跟随：跟随会把链接目标（可能是存档外的
        // 大文件、也可能是循环链接）复制成普通文件，回滚时就变成了另一份内容。
        if meta.file_type().is_symlink() {
            copy_symlink(&from, &to)?;
            continue;
        }
        if meta.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)
                .map_err(|e| format!("复制 {} → {} 失败: {e}", from.display(), to.display()))?;
        }
    }
    Ok(())
}

/// 复制符号链接本身（不跟随）。
#[cfg(unix)]
fn copy_symlink(from: &Path, to: &Path) -> Result<(), String> {
    let target =
        std::fs::read_link(from).map_err(|e| format!("读取链接 {} 失败: {e}", from.display()))?;
    std::os::unix::fs::symlink(&target, to)
        .map_err(|e| format!("创建链接 {} 失败: {e}", to.display()))
}

/// Windows 上创建符号链接需要额外权限；退化为复制目标内容。
///
/// **只展开文件链接**：目录链接可能回指祖先（形成环），也可能指向存档之外
/// 的大目录。这两种情况展开都是错的 —— 前者无限递归，后者复制出用户没预期的
/// 内容。目录链接在这里直接报错，让调用方看见并留在备份目录里。
#[cfg(windows)]
fn copy_symlink(from: &Path, to: &Path) -> Result<(), String> {
    let resolved = std::fs::canonicalize(from)
        .map_err(|e| format!("解析链接 {} 失败: {e}", from.display()))?;
    if resolved.is_dir() {
        return Err(format!(
            "跨卷备份无法安全复制目录链接 {}（目标 {}）",
            from.display(),
            resolved.display()
        ));
    }
    tracing::warn!(
        link = %from.display(),
        "跨卷备份时文件符号链接被展开为普通文件"
    );
    std::fs::copy(&resolved, to)
        .map(|_| ())
        .map_err(|e| format!("复制 {} → {} 失败: {e}", resolved.display(), to.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::services::error_report::tests::ENV_LOCK;

    struct HomeGuard {
        old: Option<std::ffi::OsString>,
    }

    impl Drop for HomeGuard {
        fn drop(&mut self) {
            match &self.old {
                Some(v) => std::env::set_var("QOMICEX_HOME", v),
                None => std::env::remove_var("QOMICEX_HOME"),
            }
        }
    }

    fn with_home<T>(home: &Path, f: impl FnOnce() -> T) -> T {
        let _guard = ENV_LOCK.lock().unwrap();
        let old = std::env::var_os("QOMICEX_HOME");
        std::env::set_var("QOMICEX_HOME", home);
        let _restore = HomeGuard { old };
        f()
    }

    fn temp_home(tag: &str) -> PathBuf {
        let home =
            std::env::temp_dir().join(format!("qmx-sync-journal-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    #[test]
    fn apply_then_success_keeps_new_content() {
        let home = temp_home("apply");
        with_home(&home, || {
            let target = home.join("QML").join("settings.json");
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, b"old").unwrap();

            let batch = WriteBatch {
                dir_replaces: vec![],
                file_writes: vec![(target.clone(), b"new".to_vec())],
            };
            let warnings = apply(batch, &home, &[]).unwrap();
            assert!(warnings.is_empty());
            assert_eq!(std::fs::read(&target).unwrap(), b"new");
            // 成功后 journal 应被清掉
            assert!(load().is_none());
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn rollback_restores_file_content() {
        let home = temp_home("rollback");
        with_home(&home, || {
            let target = home.join("QML").join("settings.json");
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, b"original").unwrap();

            // 手工构造一次「写入后失败」的状态
            let stamp = paths::new_backup_stamp();
            let backup = backup_dir(&stamp);
            std::fs::create_dir_all(&backup).unwrap();
            std::fs::write(backup.join("file-0000"), b"original").unwrap();
            let mut journal = Journal::new(&stamp);
            journal.entries.push(JournalEntry {
                target: target.to_string_lossy().into_owned(),
                backup_name: "file-0000".to_string(),
                existed: true,
                is_dir: false,
                restored: false,
            });
            save(&journal).unwrap();
            std::fs::write(&target, b"half-written").unwrap();

            rollback(&mut journal, &home, &[]).unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), b"original");
            assert!(load().is_none());
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn rollback_removes_newly_created_targets() {
        let home = temp_home("newfile");
        with_home(&home, || {
            let target = home.join("data").join("added.json");
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, b"created").unwrap();

            let stamp = paths::new_backup_stamp();
            std::fs::create_dir_all(backup_dir(&stamp)).unwrap();
            let mut journal = Journal::new(&stamp);
            journal.entries.push(JournalEntry {
                target: target.to_string_lossy().into_owned(),
                backup_name: "file-0000".to_string(),
                existed: false,
                is_dir: false,
                restored: false,
            });
            rollback(&mut journal, &home, &[]).unwrap();
            assert!(!target.exists(), "本次新增的文件应被删除");
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn rollback_refuses_targets_outside_allowed_roots() {
        let home = temp_home("escape");
        with_home(&home, || {
            let outside = std::env::temp_dir().join("qmx-sync-should-not-exist.txt");
            let stamp = paths::new_backup_stamp();
            let backup = backup_dir(&stamp);
            std::fs::create_dir_all(&backup).unwrap();
            std::fs::write(backup.join("file-0000"), b"x").unwrap();

            let mut journal = Journal::new(&stamp);
            journal.entries.push(JournalEntry {
                target: outside.to_string_lossy().into_owned(),
                backup_name: "file-0000".to_string(),
                existed: true,
                is_dir: false,
                restored: false,
            });
            let err = rollback(&mut journal, &home, &[]).unwrap_err();
            assert!(err.contains("越界"));
            assert!(!outside.exists());
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn recover_pending_rolls_back_applying_journal() {
        let home = temp_home("recover");
        with_home(&home, || {
            let target = home.join("QML").join("x.json");
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, b"good").unwrap();

            let stamp = paths::new_backup_stamp();
            let backup = backup_dir(&stamp);
            std::fs::create_dir_all(&backup).unwrap();
            std::fs::write(backup.join("file-0000"), b"good").unwrap();
            let mut journal = Journal::new(&stamp);
            journal.entries.push(JournalEntry {
                target: target.to_string_lossy().into_owned(),
                backup_name: "file-0000".to_string(),
                existed: true,
                is_dir: false,
                restored: false,
            });
            save(&journal).unwrap();
            std::fs::write(&target, b"bad").unwrap();

            let outcome = recover_pending(&home, &[]).expect("应发现待回滚 journal");
            outcome.unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), b"good");
            assert!(load().is_none());
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn applied_journal_is_discarded_not_rolled_back() {
        let home = temp_home("applied");
        with_home(&home, || {
            let stamp = paths::new_backup_stamp();
            std::fs::create_dir_all(backup_dir(&stamp)).unwrap();
            let mut journal = Journal::new(&stamp);
            journal.status = JournalStatus::Applied;
            save(&journal).unwrap();

            assert!(recover_pending(&home, &[]).is_none());
            assert!(load().is_none());
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    /// 部分失败后重试必须收敛：已还原的条目不能报「备份缺失」。
    ///
    /// 早先没有 `restored` 标志，重试时备份已被 rename 走，于是每轮都失败一次，
    /// journal 永远停在 `Applying`，每次启动都重跑一遍。
    #[test]
    fn retry_after_partial_rollback_converges() {
        let home = temp_home("retry");
        with_home(&home, || {
            let ok_target = home.join("QML").join("ok.json");
            let bad_target = home.join("QML").join("bad.json");
            std::fs::create_dir_all(ok_target.parent().unwrap()).unwrap();
            std::fs::write(&ok_target, b"good").unwrap();
            std::fs::write(&bad_target, b"will-fail").unwrap();

            let stamp = paths::new_backup_stamp();
            let backup = backup_dir(&stamp);
            std::fs::create_dir_all(&backup).unwrap();
            // 只有 ok 的备份；bad 的备份缺失 → 首次回滚必然部分失败。
            std::fs::write(backup.join("file-0000"), b"good").unwrap();

            let mut journal = Journal::new(&stamp);
            journal.entries.push(JournalEntry {
                target: ok_target.to_string_lossy().into_owned(),
                backup_name: "file-0000".to_string(),
                existed: true,
                is_dir: false,
                restored: false,
            });
            journal.entries.push(JournalEntry {
                target: bad_target.to_string_lossy().into_owned(),
                backup_name: "file-0001".to_string(),
                existed: true,
                is_dir: false,
                restored: false,
            });
            save(&journal).unwrap();

            // 首次：ok 还原成功，bad 报备份缺失 → 保持 Applying。
            let first = rollback(&mut journal, &home, &[]).unwrap_err();
            assert!(first.contains("备份缺失"), "首次应部分失败：{first}");
            assert_eq!(std::fs::read(&ok_target).unwrap(), b"good");

            // 重试：已还原的 ok 必须被跳过，只剩 bad 一个错误。
            let second = rollback(&mut journal, &home, &[]).unwrap_err();
            assert!(second.contains("备份缺失"));
            assert!(
                !second.contains("ok.json"),
                "已还原的条目不该在重试时再报错：{second}"
            );
        });
        let _ = std::fs::remove_dir_all(&home);
    }
}
