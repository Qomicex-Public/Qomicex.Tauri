// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 启动进程跟踪服务（对应源 Services/LaunchTracker.cs + ProcessState）。
//!
//! 维护三类 map：
//! - `progress`：`instanceId -> LaunchProgressState`（阶段/消息/进度百分比）。
//! - `states`：`instanceId -> ProcessState`（运行中游戏进程的 PID / 启动时间）。
//! - `cancels`：`instanceId -> Arc<AtomicBool>`（取消信号，对应 C# CancellationToken）。
//!
//! 语义与源逐字对齐：`GetProgress` 查进度快照；`GetState` 纯读 `states` 映射
//! （不含存活过滤/摘除；终态写入与结算统一由 `crash_watcher` 处理）；
//! `Stop` 取消 + 杀进程 + 清进度；`CancelAndRemove` 置取消信号并清进度。

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use qomicex_core::core::GameCore;
use serde::Serialize;

/// 运行中游戏进程状态（对应源 `ProcessState`）。
#[derive(Debug, Clone)]
pub struct ProcessState {
    pub process_id: i32,
    pub started_at: DateTime<Utc>,
}

impl ProcessState {
    pub fn new(process_id: i32) -> Self {
        Self {
            process_id,
            started_at: Utc::now(),
        }
    }
}

/// 启动进度快照（对应源 `LaunchProgressState` / `LaunchProgressDto`，camelCase）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchProgress {
    pub stage: String,
    pub message: String,
    pub progress: f64,
    pub is_running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crash_report: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_files: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_file: Option<String>,
    #[serde(default)]
    pub total_files: i32,
    #[serde(default)]
    pub completed_files: i32,
}

impl Default for LaunchProgress {
    fn default() -> Self {
        Self {
            stage: String::new(),
            message: String::new(),
            progress: 0.0,
            is_running: false,
            process_id: None,
            exit_code: None,
            error: None,
            crash_report: None,
            missing_files: None,
            current_file: None,
            total_files: 0,
            completed_files: 0,
        }
    }
}

/// 启动跟踪器（对应源 `LaunchTracker`）。
pub struct LaunchTracker {
    /// 进度 / 运行状态 / 启动门共用一把锁。
    ///
    /// 三者必须原子：同步侧要「确认没在运行也没在启动 → 设门」，启动侧要
    /// 「确认门开着 → 登记准备中」。任何两两组合都会留下窗口 ——
    /// 启动侧检查完门之后、同步侧设门之前落进来的启动，会让游戏跑在刚被替换的
    /// 存档上。`cancels` 与门无关，保持独立。
    inner: Mutex<LaunchState>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    core: Arc<GameCore>,
}

#[derive(Default)]
struct LaunchState {
    progress: HashMap<String, LaunchProgress>,
    states: HashMap<String, ProcessState>,
    /// 启动门：同步在替换某个实例的存档期间持有它，阻止该实例启动。
    ///
    /// 逐实例而不是全局：同步一个实例不该拦住用户启动另一个。
    launch_gate: HashSet<String>,
    /// 当前 `starting` 进度由哪个启动请求写入（守卫按 token 清理，避免旧请求删掉新请求的进度）。
    starting_owner: HashMap<String, u64>,
    next_start_token: u64,
}

impl LaunchTracker {
    pub fn new(core: Arc<GameCore>) -> Self {
        Self {
            inner: Mutex::new(LaunchState::default()),
            cancels: Mutex::new(HashMap::new()),
            core,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, LaunchState> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// 原子地「确认没在运行、也没在启动准备中」并设门。
    ///
    /// 同步替换存档前必须用它，而不是「先查运行状态、再设门」：
    /// 后者读状态与写门之间有窗口 —— 用户点启动恰好落在窗口里时，同步会判定
    /// 「没在运行」并替换存档，而游戏随后启动在刚被换掉的目录上。
    ///
    /// 「在途启动」也要挡住：`launch_instance` 在 spawn 异步任务**之前**就写
    /// `progress`（stage `starting`），而 `states` 要等进程真正起来（`track`）才有；
    /// 两者之间是完整性校验、选 Java、组装参数的长链条。
    ///
    /// 已在运行或正在启动则返回 `None`（不设门、不阻塞）。
    pub fn try_block_launch(&self, instance_id: &str) -> Option<LaunchBlockGuard<'_>> {
        let mut inner = self.lock();
        if inner.states.contains_key(instance_id) {
            return None;
        }
        if inner
            .progress
            .get(instance_id)
            .is_some_and(|p| p.is_running || p.stage == "starting" || p.stage == "checking")
        {
            return None;
        }
        inner.launch_gate.insert(instance_id.to_string());
        drop(inner);
        Some(LaunchBlockGuard {
            tracker: self,
            instance_id: instance_id.to_string(),
        })
    }

    /// 启动侧入口：门开着才登记「准备中」，并返回是否放行。
    ///
    /// 与 [`Self::try_block_launch`] 互为对偶：两边都在同一把锁内完成
    /// 「检查对方 + 写自己」，因此不存在「双方都判定可以」的交错。
    pub fn try_begin_launch(&self, instance_id: &str) -> bool {
        self.begin_launch_inner(instance_id).is_some()
    }

    fn begin_launch_inner(&self, instance_id: &str) -> Option<u64> {
        let mut inner = self.lock();
        if inner.launch_gate.contains(instance_id) {
            return None;
        }
        inner.next_start_token += 1;
        let token = inner.next_start_token;
        inner.progress.insert(
            instance_id.to_string(),
            LaunchProgress {
                stage: "starting".to_string(),
                message: "准备启动...".to_string(),
                progress: 0.0,
                is_running: false,
                ..Default::default()
            },
        );
        inner.starting_owner.insert(instance_id.to_string(), token);
        Some(token)
    }

    /// 启动入口 + 失败清理守卫（同一把锁内登记 token，避免并发启动互相清进度）。
    pub fn try_begin_launch_guarded(self: &Arc<Self>, instance_id: &str) -> Option<StartingGuard> {
        let token = self.begin_launch_inner(instance_id)?;
        Some(StartingGuard {
            tracker: Arc::clone(self),
            instance_id: instance_id.to_string(),
            token,
            armed: true,
        })
    }

    /// 记录运行中的进程（对应源 `Track`）。
    pub fn track(&self, instance_id: &str, process_id: i32) {
        self.lock()
            .states
            .insert(instance_id.to_string(), ProcessState::new(process_id));
    }

    /// 查询进程状态（对应源 `GetState`）。纯读：存活摘除与终态结算由
    /// `crash_watcher` 在进程退出事件后统一处理，查询路径不再竞争摘除。
    pub fn get_state(&self, instance_id: &str) -> Option<ProcessState> {
        self.lock().states.get(instance_id).cloned()
    }

    /// 按 PID 反查运行中实例（供崩溃监控定位退出进程的归属实例）。
    pub fn find_by_pid(&self, pid: i32) -> Option<(String, ProcessState)> {
        self.lock()
            .states
            .iter()
            .find(|(_, s)| s.process_id == pid)
            .map(|(id, s)| (id.clone(), s.clone()))
    }

    /// 移除运行状态记录（崩溃监控写完终态后调用，避免残留）。
    pub fn remove_state(&self, instance_id: &str) {
        self.lock().states.remove(instance_id);
    }

    /// 全部运行状态快照（供广播 Lagged 后的对账扫描）。
    pub fn running_states(&self) -> Vec<(String, ProcessState)> {
        self.lock()
            .states
            .iter()
            .map(|(id, s)| (id.clone(), s.clone()))
            .collect()
    }

    /// 尚未终结的启动进度（进程创建前的 checking/repairing/natives/params/launching 等）。
    /// 窗口重建后据此接回启动轮询，避免启动中的实例在恢复后丢失。
    pub fn pending_progress(&self) -> Vec<(String, LaunchProgress)> {
        self.lock()
            .progress
            .iter()
            .filter(|(_, p)| !is_terminal_stage(&p.stage))
            .map(|(id, p)| (id.clone(), p.clone()))
            .collect()
    }

    /// 同一把锁内取运行状态与未终结启动进度（避免两次快照之间实例转态导致两边都漏掉）。
    pub fn resume_snapshot(&self) -> ResumeSnapshot {
        let inner = self.lock();
        let running = inner
            .states
            .iter()
            .map(|(id, s)| (id.clone(), s.clone()))
            .collect();
        let pending = inner
            .progress
            .iter()
            .filter(|(id, p)| {
                !is_terminal_stage(&p.stage) && !inner.states.contains_key(id.as_str())
            })
            .map(|(id, p)| (id.clone(), p.clone()))
            .collect();
        ResumeSnapshot { running, pending }
    }

    /// 清理启动前失败的 `starting` 进度（不碰已进入后续阶段的记录，也不碰其它请求的进度）。
    pub fn clear_starting(&self, instance_id: &str, token: u64) {
        let mut guard = self.lock();
        if guard.starting_owner.get(instance_id) != Some(&token) {
            return;
        }
        guard.starting_owner.remove(instance_id);
        if guard
            .progress
            .get(instance_id)
            .is_some_and(|p| p.stage == "starting")
        {
            guard.progress.remove(instance_id);
        }
    }

    /// spawn 前成功交接：只解除 owner 绑定，保留进度（后续阶段会覆盖）。
    pub fn finish_starting(&self, instance_id: &str, token: u64) {
        let mut guard = self.lock();
        if guard.starting_owner.get(instance_id) == Some(&token) {
            guard.starting_owner.remove(instance_id);
        }
    }

    /// 停止：取消信号 + 杀进程 + 清进度（对应源 `Stop`）。
    pub fn stop(&self, instance_id: &str) -> Option<ProcessState> {
        self.cancel_and_remove(instance_id);
        let removed = self.lock().states.remove(instance_id);
        if let Some(state) = &removed {
            self.core.launch().kill_blocking(state.process_id);
        }
        removed
    }

    /// 查询进度快照（对应源 `GetProgress`）。
    pub fn get_progress(&self, instance_id: &str) -> Option<LaunchProgress> {
        self.lock().progress.get(instance_id).cloned()
    }

    /// 写入进度快照（对应源 `SetProgress`）。
    pub fn set_progress(&self, instance_id: &str, state: LaunchProgress) {
        self.lock().progress.insert(instance_id.to_string(), state);
    }

    /// 仅当该实例进度仍处于 `running` 阶段时才原子写入快照，返回是否写入。
    ///
    /// 供崩溃监控写终态前声明有效性：若期间用户 stop/cancel 已清掉进度，
    /// 写入被拒绝（否则已取消的流程会被复活成崩溃弹窗并多记游玩时长）。
    pub fn set_progress_if_running(&self, instance_id: &str, state: LaunchProgress) -> bool {
        let mut guard = self.lock();
        match guard.progress.get(instance_id) {
            Some(p) if p.stage == "running" => {
                guard.progress.insert(instance_id.to_string(), state);
                true
            }
            _ => false,
        }
    }

    /// 获取/创建取消信号（对应源 `GetOrCreateCts`）。
    pub fn get_or_create_cancel(&self, instance_id: &str) -> Arc<AtomicBool> {
        let mut guard = self.cancels.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .entry(instance_id.to_string())
            .or_insert_with(|| Arc::new(AtomicBool::new(false)))
            .clone()
    }

    /// 置取消信号并清进度（对应源 `CancelAndRemove`）。
    pub fn cancel_and_remove(&self, instance_id: &str) {
        if let Some(flag) = self
            .cancels
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(instance_id)
        {
            flag.store(true, Ordering::SeqCst);
        }
        self.lock().progress.remove(instance_id);
    }
}

/// `resume_snapshot` 的结果：运行中的进程状态 + 未终结的启动进度。
pub struct ResumeSnapshot {
    pub running: Vec<(String, ProcessState)>,
    pub pending: Vec<(String, LaunchProgress)>,
}

fn is_terminal_stage(stage: &str) -> bool {
    matches!(stage, "running" | "completed" | "failed" | "crashed")
}

/// 启动前失败时清理残留 `starting` 进度的守卫；spawn 前调用 [`Self::disarm`]。
pub struct StartingGuard {
    tracker: Arc<LaunchTracker>,
    instance_id: String,
    token: u64,
    armed: bool,
}

impl StartingGuard {
    pub fn disarm(mut self) {
        self.armed = false;
        self.tracker.finish_starting(&self.instance_id, self.token);
    }
}

impl Drop for StartingGuard {
    fn drop(&mut self) {
        if self.armed {
            self.tracker.clear_starting(&self.instance_id, self.token);
        }
    }
}

/// `try_block_launch` 返回的守卫：丢弃时解除对该实例的启动阻塞。
pub struct LaunchBlockGuard<'a> {
    tracker: &'a LaunchTracker,
    instance_id: String,
}

impl Drop for LaunchBlockGuard<'_> {
    fn drop(&mut self) {
        self.tracker.lock().launch_gate.remove(&self.instance_id);
    }
}

/// 判断 PID 对应的进程是否存活（对应源 `ProcessState.Refresh`，sysinfo 实现）。
pub fn process_alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    let mut sys = sysinfo::System::new();
    let syspid = sysinfo::Pid::from_u32(pid as u32);
    sys.refresh_process(syspid);
    sys.process(syspid).is_some()
}
