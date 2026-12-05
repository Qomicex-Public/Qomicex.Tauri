// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 三方比较基线（`QML/sync-state.json`）。
//!
//! 每个同步目标各自一份基线：记录「上次**成功**同步时，这个目标与本机都认同的
//! 内容指纹」。有了它才能区分：
//!
//! | 本地 | 远端 | 基线 | 结论 |
//! |---|---|---|---|
//! | 变 | 未变 | — | 推送 |
//! | 未变 | 变 | — | 拉取 |
//! | 变 | 变 | 与本地相同 | 拉取（远端更新，本地没动） |
//! | 变 | 变 | 与远端相同 | 推送 |
//! | 变 | 变 | 都不同 | **冲突** |
//! | 新增 | 不存在 | 不存在 | 推送 |
//!
//! 没有基线（首次同步）时无法判断「谁改的」，只能按配置的方向决策。
//! 首次同步的**两边都有且内容不同**一律报冲突 —— 这正是新机器首次接入的形态：
//! 本机有默认配置，云端有旧机器的配置。此前尝试「首次一律远端优先」，结果是
//! 任何误判都会静默覆盖一端；交给用户选一次只需要几秒，代价远小于丢数据。
//! 只有「一边有、另一边完全没有」（新增文件）才按方向自动处理。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::paths;

/// 单个目标、单个文件的基线指纹。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineEntry {
    pub sha256: String,
    pub size: u64,
}

/// 单个目标的基线。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderBaseline {
    /// 路径 → 指纹。路径与包内路径同口径（`/` 分隔）。
    pub entries: BTreeMap<String, BaselineEntry>,
    /// 该基线最后一次成功同步时间。
    pub synced_at: Option<String>,
}

/// 全部目标的基线。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StateFile {
    /// 目标 id → 基线。
    pub providers: BTreeMap<String, ProviderBaseline>,
}

impl StateFile {
    pub fn provider(&self, id: &str) -> Option<&ProviderBaseline> {
        self.providers.get(id)
    }

    pub fn set_provider(&mut self, id: &str, baseline: ProviderBaseline) {
        self.providers.insert(id.to_string(), baseline);
    }

    pub fn forget_provider(&mut self, id: &str) {
        self.providers.remove(id);
    }
}

/// 单个文件的合并判定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Decision {
    /// 本地有、远端没有（或远端未变而本地变）→ 推上去。
    Push,
    /// 远端有、本地没有（或本地未变而远端变）→ 拉下来。
    Pull,
    /// 两边一致，无需动作。
    InSync,
    /// 两边都改过且分叉 → 交给用户裁决。
    Conflict,
}

/// 纯函数：按三方指纹给出判定。抽出来单测全部 8 种组合。
///
/// `baseline` 为 `None` 表示首次同步（没有历史锚点）。
pub fn decide(
    local: Option<&BaselineEntry>,
    remote: Option<&BaselineEntry>,
    baseline: Option<&BaselineEntry>,
) -> Decision {
    match (local, remote) {
        (None, None) => Decision::InSync,
        (Some(l), Some(r)) if l.sha256 == r.sha256 => Decision::InSync,
        (Some(_), None) => match baseline {
            // 基线里本来就没有：本地新增 → 推。基线里有（远端被删）→ 视为冲突：
            // 远端删除也是用户的动作，不该被本地的旧文件静默复活。
            None => Decision::Push,
            Some(_) => Decision::Conflict,
        },
        (None, Some(_)) => match baseline {
            None => Decision::Pull,
            Some(_) => Decision::Conflict,
        },
        (Some(l), Some(r)) => {
            let Some(b) = baseline else {
                // 首次同步两边都有同路径但内容不同：无法判定谁更新，交用户裁决。
                return Decision::Conflict;
            };
            let local_changed = l.sha256 != b.sha256;
            let remote_changed = r.sha256 != b.sha256;
            match (local_changed, remote_changed) {
                (true, false) => Decision::Push,
                (false, true) => Decision::Pull,
                (false, false) => Decision::InSync,
                (true, true) => Decision::Conflict,
            }
        }
    }
}

/// 串行化「读-改-写」。多个目标并发写同一份基线时会互相覆盖：
/// A 保存后，B 用读到的旧快照整份写回，A 刚记的指纹就没了。
static STATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn state_guard() -> std::sync::MutexGuard<'static, ()> {
    STATE_LOCK.lock().unwrap_or_else(|p| p.into_inner())
}

/// 读基线。
///
/// 只有**文件不存在**才算首次同步（返回空）。文件存在但解析失败是数据损坏，
/// 不能当成「没有基线」——那会让下一次同步把所有路径判成「新增/冲突」，
/// 甚至按首次同步的语义覆盖一端。
///
/// 这里保留错误并让调用方看到。读路径（判定阶段）容忍损坏：判成「无基线」最多
/// 多报几次冲突，不会丢数据。写路径必须用 `try_load`，见 `update`。
pub fn load() -> StateFile {
    match try_load() {
        Ok(state) => state,
        Err(e) => {
            tracing::error!(error = %e, "同步基线损坏，本次按「无基线」继续；写入路径会拒绝覆盖");
            StateFile::default()
        }
    }
}

fn try_load() -> Result<StateFile, String> {
    let path = paths::state_path();
    if !path.exists() {
        return Ok(StateFile::default());
    }
    let content =
        std::fs::read_to_string(&path).map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
    if content.trim().is_empty() {
        // 空文件通常是被强杀后的残留：等同「没有基线」。
        return Ok(StateFile::default());
    }
    serde_json::from_str(&content).map_err(|e| format!("解析 {} 失败: {e}", path.display()))
}

/// 在临界区内读最新基线、应用修改、原子写回。
///
/// 读必须用 `try_load`：解析失败时**不能**基于空基线写回 —— 那会用本次一个目标的
/// 指纹覆盖掉损坏文件，连带抹掉其余所有目标的基线。
pub fn update<F>(mutate: F) -> std::io::Result<()>
where
    F: FnOnce(&mut StateFile),
{
    let _guard = state_guard();
    let mut state = try_load().map_err(std::io::Error::other)?;
    mutate(&mut state);
    save_unlocked(&state)
}

fn save_unlocked(state: &StateFile) -> std::io::Result<()> {
    let path = paths::state_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(state)?;
    // 临时名带 pid：并发进程不会共用同一个 .tmp。
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, json)?;
    match std::fs::rename(&tmp, &path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(hash: &str) -> BaselineEntry {
        BaselineEntry {
            sha256: hash.to_string(),
            size: hash.len() as u64,
        }
    }

    #[test]
    fn identical_content_is_in_sync() {
        let a = entry("aaa");
        assert_eq!(decide(Some(&a), Some(&a), None), Decision::InSync);
    }

    #[test]
    fn absent_on_both_sides_is_in_sync() {
        assert_eq!(decide(None, None, None), Decision::InSync);
    }

    #[test]
    fn new_local_file_pushes() {
        let l = entry("aaa");
        assert_eq!(decide(Some(&l), None, None), Decision::Push);
    }

    #[test]
    fn new_remote_file_pulls() {
        let r = entry("bbb");
        assert_eq!(decide(None, Some(&r), None), Decision::Pull);
    }

    #[test]
    fn local_only_change_pushes() {
        let base = entry("old");
        let l = entry("new");
        let r = entry("old");
        assert_eq!(decide(Some(&l), Some(&r), Some(&base)), Decision::Push);
    }

    #[test]
    fn remote_only_change_pulls() {
        let base = entry("old");
        let l = entry("old");
        let r = entry("new");
        assert_eq!(decide(Some(&l), Some(&r), Some(&base)), Decision::Pull);
    }

    #[test]
    fn both_changed_diverging_is_conflict() {
        let base = entry("old");
        let l = entry("new-l");
        let r = entry("new-r");
        assert_eq!(decide(Some(&l), Some(&r), Some(&base)), Decision::Conflict);
    }

    #[test]
    fn first_sync_with_different_content_is_conflict() {
        let l = entry("aaa");
        let r = entry("bbb");
        assert_eq!(decide(Some(&l), Some(&r), None), Decision::Conflict);
    }

    #[test]
    fn remote_deletion_while_local_changed_is_conflict() {
        // 远端删了、本地有内容且基线里有该文件：不能静默复活远端删除的项。
        let base = entry("aaa");
        let l = entry("aaa");
        assert_eq!(decide(Some(&l), None, Some(&base)), Decision::Conflict);
    }

    #[test]
    fn local_deletion_while_remote_untouched_is_conflict() {
        let base = entry("aaa");
        let r = entry("aaa");
        assert_eq!(decide(None, Some(&r), Some(&base)), Decision::Conflict);
    }
}
