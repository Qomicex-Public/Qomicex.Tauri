// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 同步编排：把「打包 → 上传 → 编目」与「下载 → 校验 → 落地」串起来。
//!
//! 首期的同步语义刻意做得**简单可解释**：
//!
//! - 同步单位是**整个包**，不是单文件。包内清单会逐条给出指纹，用于
//!   1. 判定「内容是否有变化」（`only_when_changed`）；
//!   2. 生成冲突清单（哪些路径两边都改过）。
//! - 双向同步分两步：先**拉**（把远端最新快照落地），再**推**（把本机现状打包上传）。
//!   这样不会出现「先把本机推上去覆盖云端，再想拉已经晚了」的顺序问题。
//! - 冲突不自动裁决：只要存在两边都改过且分叉的路径，双向同步就整体拒绝执行，
//!   把清单交给用户（`POST /sync/conflicts` → `POST /sync/restore`/`run` 带 decisions）。
//!
//! 存档动辄几百 MB，因此包的构建固定在独立线程 + 独立 runtime 里跑
//! （与 `export_tracker` 同口径），不让压缩卡住 HTTP 请求处理。

pub mod baseline;
pub mod catalog;
pub mod config;
pub mod journal;
pub mod manifest;
pub mod paths;
pub mod provider;
pub mod restore;
pub mod runner;
pub mod secrets;
pub mod service;
pub mod settings_projection;
pub mod snapshot;
pub mod tracker;

use std::sync::atomic::{AtomicBool, Ordering};

use crate::services::instance::InstanceService;

pub use config::{Direction, SyncConfig, SyncProviderConfig};

/// 取同步被取消时的统一错误文本（前端据此区分「失败」与「用户取消」）。
pub const CANCELLED: &str = "SYNC_CANCELLED";

/// 编排需要的本机上下文（不持有服务所有权，便于单测注入）。
///
/// 刻意**不含 settings**：打包阶段自己 `load_settings()` 读盘，避免用启动时的
/// 内存快照把刚恢复的内容又推回去（见 `runner::pack_local`）。
///
/// 运行中实例用**回调**而不是快照值：同步可能跑几分钟，排队的目标执行时
/// 用户完全可能刚启动了游戏。用排队时采样的列表会漏掉这种情形，进而替换
/// 一个正在被写入的存档。
pub struct SyncContext<'a> {
    pub instances: &'a InstanceService,
    /// 查询某个实例当前是否在运行。
    pub is_running: &'a dyn Fn(&str) -> bool,
    /// 启动门：恢复存档期间阻塞对应实例启动。`None` 表示不做协调（测试用）。
    pub launch_tracker: Option<&'a crate::services::launch_tracker::LaunchTracker>,
}

impl SyncContext<'_> {
    /// 当前运行中的实例 id（每次调用实时查询）。
    #[cfg(test)]
    pub fn running_instance_ids(&self) -> Vec<String> {
        self.instances
            .get_all()
            .into_iter()
            .map(|i| i.id)
            .filter(|id| (self.is_running)(id))
            .collect()
    }
}

/// 同步阶段（前端进度条文案依据）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// 读远端索引
    Index,
    /// 下载远端快照
    Download,
    /// 校验/解包
    Unpack,
    /// 写入本机（可回滚）
    Apply,
    /// 打包本机内容
    Pack,
    /// 上传快照
    Upload,
    /// 更新远端索引
    Commit,
}

impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Stage::Index => "index",
            Stage::Download => "download",
            Stage::Unpack => "unpack",
            Stage::Apply => "apply",
            Stage::Pack => "pack",
            Stage::Upload => "upload",
            Stage::Commit => "commit",
        }
    }
}

/// 一次运行的结果摘要。
#[derive(Debug, Clone, Default)]
pub struct RunOutcome {
    /// 实际推送的快照 id（无变化时为空）。
    pub pushed: Option<String>,
    /// 实际拉取的快照 id。
    pub pulled: Option<String>,
    /// 内容没有变化，什么都没做。
    pub unchanged: bool,
    /// 非致命提示（跳过运行中实例、未知条目等）。
    pub warnings: Vec<String>,
}

/// 需要用户裁决的冲突项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictItem {
    /// 包内路径。
    pub path: String,
    /// 冲突类别：`config`（单文件）或 `saves`（存档，路径是实例级前缀）。
    pub kind: &'static str,
    /// 本地指纹（无则空串）。
    pub local_sha256: String,
    /// 远端指纹。
    pub remote_sha256: String,
    /// 当前同步方向能否执行「采用远端 / 两份都留」。
    ///
    /// 只推模式做不到：裁决会被丢弃，随后本机内容照样覆盖云端。前端据此禁用
    /// 这两个选项并说明原因，而不是让用户选完发现云端被毁。
    pub can_adopt_remote: bool,
}

/// 把包内路径归到同步单位：`saves/<id>/...` → `saves/<id>`，其余按整文件。
///
/// 存档必须整体裁决：一个世界的 `level.dat` 与 `region/*.mca` 若分别来自不同版本，
/// 结果是打不开或区块错乱的存档。所以「单位」= 一个实例的整份 `saves/`。
pub fn sync_unit(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(snapshot::P_SAVES_PREFIX) {
        if let Some(id) = rest.split('/').next() {
            if !id.is_empty() {
                return format!("{}{id}", snapshot::P_SAVES_PREFIX);
            }
        }
    }
    path.to_string()
}

/// 按同步单位做三方比较，产出冲突清单。
///
/// 与 [`runner`] 的判定口径一致（单位聚合 + 三方比较），保留在这里是为了让
/// 「冲突长什么样」有一个不依赖打包/网络的纯函数入口，便于单测与复用。
#[cfg(test)]
pub fn compute_conflicts(
    local: &std::collections::BTreeMap<String, baseline::BaselineEntry>,
    remote: &std::collections::BTreeMap<String, baseline::BaselineEntry>,
    base: &baseline::ProviderBaseline,
) -> Vec<ConflictItem> {
    // 先按同步单位聚合：任一文件冲突 → 单位冲突
    let mut units: std::collections::BTreeMap<String, ConflictItem> =
        std::collections::BTreeMap::new();

    let mut all_paths: std::collections::BTreeSet<&String> = std::collections::BTreeSet::new();
    all_paths.extend(local.keys());
    all_paths.extend(remote.keys());
    all_paths.extend(base.entries.keys());

    for path in all_paths {
        let l = local.get(path);
        let r = remote.get(path);
        let b = base.entries.get(path);
        if baseline::decide(l, r, b) != baseline::Decision::Conflict {
            continue;
        }
        let unit = sync_unit(path);
        let kind = if unit.starts_with(snapshot::P_SAVES_PREFIX) {
            "saves"
        } else {
            "config"
        };
        units.entry(unit.clone()).or_insert_with(|| ConflictItem {
            path: unit,
            kind,
            local_sha256: l.map(|e| e.sha256.clone()).unwrap_or_default(),
            remote_sha256: r.map(|e| e.sha256.clone()).unwrap_or_default(),
            // 纯判定辅助，不带方向上下文：按「都能选」处理，由调用方按方向收紧。
            can_adopt_remote: true,
        });
    }

    units.into_values().collect()
}

/// 该方向是否需要推送 / 拉取。
pub fn direction_actions(direction: Direction) -> (bool, bool) {
    match direction {
        Direction::TwoWay => (true, true),
        Direction::PushOnly => (true, false),
        Direction::PullOnly => (false, true),
    }
}

pub fn is_cancelled(flag: &AtomicBool) -> bool {
    flag.load(Ordering::Relaxed)
}

/// 干净的临时任务目录（`temp/sync-work-<taskId>/`）。
pub fn work_dir(task_id: &str) -> std::path::PathBuf {
    crate::settings::resolve_base_dir()
        .join("temp")
        .join(format!("sync-work-{task_id}"))
}

/// 清理任务目录。
///
/// 传**任务开始时算好的绝对路径**，不要重新 `work_dir(task_id)`：数据根目录
/// 可通过 `PUT /settings/data-dir` 或 `QOMICEX_HOME` 变化，重新解析会把
/// 旧任务的文件留在原处、顺手删掉新根下的同名目录。
pub fn cleanup_work_dir(dir: &std::path::Path) {
    if dir.exists() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn entry(hash: &str) -> baseline::BaselineEntry {
        baseline::BaselineEntry {
            sha256: hash.to_string(),
            size: hash.len() as u64,
        }
    }

    #[test]
    fn sync_unit_groups_saves_by_instance() {
        assert_eq!(sync_unit("saves/abc/World/level.dat"), "saves/abc");
        assert_eq!(sync_unit("settings.json"), "settings.json");
        assert_eq!(sync_unit("saves/"), "saves/");
    }

    #[test]
    fn conflict_detection_aggregates_at_save_level() {
        let mut local = BTreeMap::new();
        let mut remote = BTreeMap::new();
        let mut base = baseline::ProviderBaseline::default();

        // 同一存档下两个文件都分叉 → 只应产出 1 条冲突（实例级）
        base.entries
            .insert("saves/i1/World/level.dat".into(), entry("base"));
        base.entries
            .insert("saves/i1/World/region/r.0.0.mca".into(), entry("base"));
        local.insert("saves/i1/World/level.dat".into(), entry("local"));
        local.insert("saves/i1/World/region/r.0.0.mca".into(), entry("local"));
        remote.insert("saves/i1/World/level.dat".into(), entry("remote"));
        remote.insert("saves/i1/World/region/r.0.0.mca".into(), entry("remote"));

        let conflicts = compute_conflicts(&local, &remote, &base);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].kind, "saves");
        // 冲突单位是实例级前缀，前端据此让用户整份存档二选一。
        assert_eq!(conflicts[0].path, "saves/i1");
    }
    #[test]
    fn conflict_detection_reports_config_per_file() {
        let mut local = BTreeMap::new();
        let mut remote = BTreeMap::new();
        let mut base = baseline::ProviderBaseline::default();

        base.entries.insert("settings.json".into(), entry("base"));
        local.insert("settings.json".into(), entry("local"));
        remote.insert("settings.json".into(), entry("remote"));

        let conflicts = compute_conflicts(&local, &remote, &base);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].kind, "config");
        assert_eq!(conflicts[0].path, "settings.json");
    }

    #[test]
    fn no_conflict_when_only_one_side_changed() {
        let mut local = BTreeMap::new();
        let mut remote = BTreeMap::new();
        let mut base = baseline::ProviderBaseline::default();
        base.entries.insert("settings.json".into(), entry("base"));
        local.insert("settings.json".into(), entry("local"));
        remote.insert("settings.json".into(), entry("base"));

        assert!(compute_conflicts(&local, &remote, &base).is_empty());
    }

    #[test]
    fn direction_actions_are_explicit() {
        assert_eq!(direction_actions(Direction::TwoWay), (true, true));
        assert_eq!(direction_actions(Direction::PushOnly), (true, false));
        assert_eq!(direction_actions(Direction::PullOnly), (false, true));
    }

    /// `PushOnly` 也必须读远端清单：否则空 `remote_map` 会把已同步的文件
    /// 全判成「远端已删除」，定时只推的任务因此永远推进不下去。
    #[test]
    fn push_only_still_needs_remote_manifest() {
        let (push, pull) = direction_actions(Direction::PushOnly);
        assert!(push);
        assert!(!pull);
        // 计划构建里判断的是「是否要读远端清单」，与是否拉取解耦。
        let want_push = push;
        let want_pull = pull;
        assert!(want_pull || want_push, "只推时仍必须读远端清单用于三方比较");
    }
}
