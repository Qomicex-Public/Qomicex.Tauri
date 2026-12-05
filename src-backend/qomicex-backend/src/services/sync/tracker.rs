// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 同步任务表：`POST /sync/run` 立即返回 `taskId`，前端轮询进度。
//!
//! 与 `services/export_tracker.rs` 同口径：
//! - 任务跑在**独立线程 + 独立 tokio runtime** 上：打包（Deflated 压缩）与
//!   存档 IO 都是阻塞操作，跑在主 runtime 的 worker 上会冻结 HTTP 处理。
//! - 终态任务只保留最近 N 个（超出淘汰最老）。
//! - 取消用 `AtomicBool`，在阶段边界与逐文件处检查。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::Serialize;

use crate::services::instance::InstanceService;
use crate::services::sync::provider::SyncProvider;
use crate::services::sync::runner::{self, Resolution, RunParams, RunResult};
use crate::services::sync::{config, SyncConfig, SyncContext};

/// 保留的最多终态任务数。
const MAX_RETAINED_TASKS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Running,
    Completed,
    /// 有未裁决冲突：任务结束，等用户裁决后再跑一次。
    Conflict,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSnapshot {
    pub task_id: String,
    pub provider_id: String,
    pub status: TaskStatus,
    /// 阶段：index / download / unpack / apply / pack / upload / commit。
    pub stage: String,
    pub percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pushed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pulled: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unchanged: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// 有冲突时的冲突单位列表（`path` 即裁决用的 `unit`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<ConflictSummary>,
    /// 预检模式下的逐单位动作清单。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<ActionSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionSummary {
    pub unit: String,
    /// `push` / `pull` / `inSync` / `conflict`。
    pub action: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictSummary {
    pub unit: String,
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub local_sha256: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub remote_sha256: String,
    /// 只推模式下为 false：前端据此禁用「采用云端 / 两份都留」。
    pub can_adopt_remote: bool,
}

struct Task {
    task_id: String,
    provider_id: String,
    status: TaskStatus,
    stage: String,
    percent: f64,
    current_file: Option<String>,
    error: Option<String>,
    pushed: Option<String>,
    pulled: Option<String>,
    unchanged: Option<bool>,
    warnings: Vec<String>,
    conflicts: Vec<ConflictSummary>,
    actions: Vec<ActionSummary>,
    created_at: Instant,
    cancel: Arc<AtomicBool>,
}

impl Task {
    fn snapshot(&self) -> TaskSnapshot {
        TaskSnapshot {
            task_id: self.task_id.clone(),
            provider_id: self.provider_id.clone(),
            status: self.status,
            stage: self.stage.clone(),
            percent: self.percent,
            current_file: self.current_file.clone(),
            error: self.error.clone(),
            pushed: self.pushed.clone(),
            pulled: self.pulled.clone(),
            unchanged: self.unchanged,
            warnings: self.warnings.clone(),
            conflicts: self.conflicts.clone(),
            actions: self.actions.clone(),
        }
    }
}

#[derive(Default)]
pub struct SyncTaskManager {
    tasks: Arc<Mutex<HashMap<String, Arc<Mutex<Task>>>>>,
}

/// 顺序队列里的一个目标：Provider 已经在启动前构造好（构造失败就不入队）。
pub struct QueuedTarget {
    pub provider_id: String,
    pub provider: Arc<dyn SyncProvider>,
}

impl SyncTaskManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// 按顺序执行一批目标，返回各自的 taskId。
    ///
    /// `permit`：写入许可，由调用方在启动前取得，随线程存活到期（线程结束时
    /// 自动释放）。这样「取许可」与「登记任务」之间没有窗口。
    #[allow(clippy::too_many_arguments)]
    pub fn start_sequence(
        &self,
        queue: Vec<QueuedTarget>,
        cfg: SyncConfig,
        direction: config::Direction,
        include_saves: bool,
        only_when_changed: bool,
        resolutions: Vec<Resolution>,
        auto: bool,
        instances: &Arc<InstanceService>,
        launch_tracker: Arc<crate::services::launch_tracker::LaunchTracker>,
        dry_run: bool,
        permit: crate::services::sync::service::WritePermit,
    ) -> Vec<String> {
        let mut task_ids = Vec::with_capacity(queue.len());
        let mut prepared: Vec<(String, Arc<Mutex<Task>>, QueuedTarget)> =
            Vec::with_capacity(queue.len());
        for target in queue {
            let task_id = format!("{:x}", uuid::Uuid::new_v4());
            let task = Arc::new(Mutex::new(Task {
                task_id: task_id.clone(),
                provider_id: target.provider_id.clone(),
                // 排在后面的目标先登记为 Running 更直观（前端已拿到 id），
                // 但只有轮到它时才写 stage。
                status: TaskStatus::Running,
                stage: "queued".to_string(),
                percent: 0.0,
                current_file: None,
                error: None,
                pushed: None,
                pulled: None,
                unchanged: None,
                warnings: Vec::new(),
                conflicts: Vec::new(),
                actions: Vec::new(),
                created_at: Instant::now(),
                cancel: Arc::new(AtomicBool::new(false)),
            }));
            {
                let mut map = self.tasks.lock().unwrap_or_else(|p| p.into_inner());
                map.insert(task_id.clone(), task.clone());
                trim(&mut map);
            }
            task_ids.push(task_id.clone());
            prepared.push((task_id, task, target));
        }

        let instances = instances.clone();
        let keep_snapshots = cfg.schedule.keep_snapshots;
        // 线程需要一份任务表引用：任务进入终态时裁剪超额的历史任务。
        let tasks_for_thread = self.tasks.clone();
        let prepared_ids: Vec<String> = task_ids.clone();
        // spawn 失败时闭包会被原样退回（任务未被消费），这里另留一份句柄用于兜底置终态。
        let task_handles: Vec<Arc<Mutex<Task>>> =
            prepared.iter().map(|(_, t, _)| t.clone()).collect();
        let prepared_ids_for_fail = prepared_ids.clone();

        // 用 `Builder::spawn` 而非 `thread::spawn`：后者在 OS 拒绝创建线程时直接
        // panic，任务表里那批已登记为 Running 的任务就永远停在那里，`any_running()`
        // 恒为真，此后所有同步都被 SYNC_BUSY 挡死，只能重启后端。
        let spawn = std::thread::Builder::new()
            .name("qmx-sync".to_string())
            .spawn(move || {
                // 许可随线程存活；线程结束（含 panic）时 `Drop` 释放。
                let _permit = permit;
                for (task_id, worker_task, target) in prepared {
                    let cancel = worker_task
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .cancel
                        .clone();
                    let work = crate::services::sync::work_dir(&task_id);
                    let ctx = SyncContext {
                        instances: &instances,
                        is_running: &|id: &str| launch_tracker.get_state(id).is_some(),
                        launch_tracker: Some(&launch_tracker),
                    };
                    let mut progress =
                        |stage: crate::services::sync::Stage, pct: f64, file: Option<String>| {
                            let mut t = worker_task.lock().unwrap_or_else(|p| p.into_inner());
                            t.stage = stage.as_str().to_string();
                            t.percent = pct.clamp(0.0, 100.0);
                            t.current_file = file;
                        };
                    let params = RunParams {
                        provider_id: &target.provider_id,
                        direction,
                        include_saves,
                        only_when_changed,
                        keep_snapshots,
                        resolutions: resolutions.clone(),
                        auto,
                        dry_run,
                    };

                    // catch_unwind：`runner` 内部会自建 runtime，极端环境下 `expect`
                    // 会 panic。线程静默死掉会让任务永远停在 Running，之后所有
                    // 同步都被 `SYNC_BUSY` 挡死。
                    let provider = target.provider;
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        runner::run(
                            provider.as_ref(),
                            &ctx,
                            &cfg,
                            params,
                            &work,
                            &cancel,
                            &mut progress,
                        )
                    }));
                    let result = match result {
                        Ok(r) => r,
                        Err(_) => Err("同步线程异常退出".to_string()),
                    };

                    let mut t = worker_task.lock().unwrap_or_else(|p| p.into_inner());
                    // 展示用的结果摘要：写回配置后，设置页才能显示「上次同步」的状态。
                    let mut last_result = String::new();
                    match result {
                        Ok(RunResult::Done(outcome)) => {
                            t.status = TaskStatus::Completed;
                            t.stage = "done".to_string();
                            t.percent = 100.0;
                            t.pushed = outcome.pushed;
                            t.pulled = outcome.pulled;
                            t.unchanged = Some(outcome.unchanged);
                            t.warnings = outcome.warnings;
                            last_result = if outcome.unchanged {
                                "unchanged".to_string()
                            } else {
                                "ok".to_string()
                            };
                        }
                        Ok(RunResult::Conflicts(items)) => {
                            t.status = TaskStatus::Conflict;
                            t.stage = "conflict".to_string();
                            t.percent = 100.0;
                            t.conflicts = items
                                .into_iter()
                                .map(|c| ConflictSummary {
                                    unit: c.path,
                                    kind: c.kind.to_string(),
                                    local_sha256: c.local_sha256,
                                    remote_sha256: c.remote_sha256,
                                    can_adopt_remote: c.can_adopt_remote,
                                })
                                .collect();
                            last_result = "conflict".to_string();
                        }
                        Ok(RunResult::Preview(report)) => {
                            t.status = TaskStatus::Completed;
                            t.stage = "preview".to_string();
                            t.percent = 100.0;
                            t.conflicts = report
                                .conflicts
                                .into_iter()
                                .map(|c| ConflictSummary {
                                    unit: c.path,
                                    kind: c.kind.to_string(),
                                    local_sha256: c.local_sha256,
                                    remote_sha256: c.remote_sha256,
                                    can_adopt_remote: c.can_adopt_remote,
                                })
                                .collect();
                            t.actions = report
                                .actions
                                .into_iter()
                                .map(|(unit, d)| ActionSummary {
                                    unit,
                                    action: match d {
                                        crate::services::sync::baseline::Decision::Push => "push",
                                        crate::services::sync::baseline::Decision::Pull => "pull",
                                        crate::services::sync::baseline::Decision::InSync => {
                                            "inSync"
                                        }
                                        crate::services::sync::baseline::Decision::Conflict => {
                                            "conflict"
                                        }
                                    }
                                    .to_string(),
                                })
                                .collect();
                        }
                        Err(e) if e == crate::services::sync::CANCELLED => {
                            t.status = TaskStatus::Cancelled;
                            t.stage = "cancelled".to_string();
                            last_result = "cancelled".to_string();
                        }
                        Err(e) => {
                            t.status = TaskStatus::Failed;
                            t.error = Some(e.clone());
                            last_result = format!("failed: {e}");
                        }
                    }
                    drop(t);
                    // 回写展示用的结果：设置页靠它显示「上次同步」状态。此前这两个字段
                    // 只有默认值与读取、没有写入点，界面永远空白。失败只记日志，
                    // 不影响本次任务的结果。
                    //
                    // 读必须用 `try_load`：配置损坏时 `load()` 返回默认值，拿它写回会
                    // 抹掉用户原有的全部同步目标。
                    if !last_result.is_empty() {
                        match crate::services::sync::config::try_load() {
                            Ok(mut cfg) => {
                                if let Some(p) = cfg
                                    .providers
                                    .iter_mut()
                                    .find(|p| p.id == target.provider_id)
                                {
                                    p.last_result = Some(last_result);
                                    p.last_sync_at = Some(chrono::Local::now().to_rfc3339());
                                    if let Err(e) = crate::services::sync::config::save(&cfg) {
                                        tracing::warn!(error = %e, "回写同步结果摘要失败");
                                    }
                                }
                            }
                            Err(e) => {
                                tracing::warn!(error = %e, "同步配置损坏，跳过回写结果摘要");
                            }
                        }
                    }
                    crate::services::sync::cleanup_work_dir(&work);
                    // 终态时再剪一次：任务在跑期间 `trim` 不会淘汰它。
                    // 但**不能淘汰本队列刚产生的任务**：同一批里后面的目标还在跑，
                    // 用户正拿它们的 taskId 轮询；被剪掉就会得到 404。
                    if let Ok(mut map) = tasks_for_thread.lock() {
                        let protect: std::collections::HashSet<String> =
                            prepared_ids.iter().cloned().collect();
                        trim_except(&mut map, &protect);
                    }
                }
            });

        if let Err(e) = spawn {
            // 线程没起来：已登记的任务必须落到终态，否则 `any_running()` 恒为真，
            // 同步功能被永久 SYNC_BUSY 锁死。许可随 `permit` 析构释放。
            for task in &task_handles {
                let mut t = task.lock().unwrap_or_else(|p| p.into_inner());
                t.status = TaskStatus::Failed;
                t.stage = "failed".to_string();
                t.error = Some(format!("无法创建同步线程: {e}"));
            }
            if let Ok(mut map) = self.tasks.lock() {
                let protect: std::collections::HashSet<String> =
                    prepared_ids_for_fail.iter().cloned().collect();
                trim_except(&mut map, &protect);
            }
        }

        task_ids
    }

    pub fn get(&self, task_id: &str) -> Option<TaskSnapshot> {
        let map = self.tasks.lock().unwrap_or_else(|p| p.into_inner());
        map.get(task_id)
            .map(|t| t.lock().unwrap_or_else(|p| p.into_inner()).snapshot())
    }

    /// 取消；任务不存在返回 false。
    pub fn cancel(&self, task_id: &str) -> bool {
        let map = self.tasks.lock().unwrap_or_else(|p| p.into_inner());
        match map.get(task_id) {
            Some(t) => {
                t.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .cancel
                    .store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// 是否有任务在跑。
    pub fn any_running(&self) -> bool {
        let map = self.tasks.lock().unwrap_or_else(|p| p.into_inner());
        map.values()
            .any(|t| t.lock().unwrap_or_else(|p| p.into_inner()).status == TaskStatus::Running)
    }
}

/// 淘汰最老终态任务（运行中的不动）。
fn trim(map: &mut HashMap<String, Arc<Mutex<Task>>>) {
    trim_except(map, &std::collections::HashSet::new())
}

/// 同 [`trim`]，但保留 `protect` 里的任务。
///
/// 用于「一批任务正在顺序执行」的收尾：前面的目标已进入终态，后面的还在跑，
/// 此时若把前面的剪掉，用户正持有的 taskId 会 404，界面上一批里只剩下部分结果。
fn trim_except(
    map: &mut HashMap<String, Arc<Mutex<Task>>>,
    protect: &std::collections::HashSet<String>,
) {
    while map.len() > MAX_RETAINED_TASKS {
        let oldest = map
            .iter()
            .filter(|(k, t)| {
                !protect.contains(*k)
                    && t.lock().unwrap_or_else(|p| p.into_inner()).status != TaskStatus::Running
            })
            .min_by_key(|(_, t)| t.lock().unwrap_or_else(|p| p.into_inner()).created_at)
            .map(|(k, _)| k.clone());
        match oldest {
            Some(key) => {
                map.remove(&key);
            }
            None => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_keeps_running_tasks_and_limits_terminal() {
        let mut map: HashMap<String, Arc<Mutex<Task>>> = HashMap::new();
        let make = |id: &str, status: TaskStatus| {
            Arc::new(Mutex::new(Task {
                task_id: id.to_string(),
                provider_id: "p".into(),
                status,
                stage: "index".into(),
                percent: 0.0,
                current_file: None,
                error: None,
                pushed: None,
                pulled: None,
                unchanged: None,
                warnings: vec![],
                conflicts: vec![],
                actions: vec![],
                created_at: Instant::now(),
                cancel: Arc::new(AtomicBool::new(false)),
            }))
        };
        map.insert("running".into(), make("running", TaskStatus::Running));
        for i in 0..MAX_RETAINED_TASKS {
            map.insert(
                format!("t{i}"),
                make(&format!("t{i}"), TaskStatus::Completed),
            );
        }
        assert_eq!(map.len(), MAX_RETAINED_TASKS + 1);

        trim(&mut map);
        assert!(map.len() <= MAX_RETAINED_TASKS);
        assert!(map.contains_key("running"), "运行中的任务不得被淘汰");
    }
}
