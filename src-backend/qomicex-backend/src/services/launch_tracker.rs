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
}

#[derive(Default)]
struct LaunchState {
    progress: HashMap<String, LaunchProgress>,
    states: HashMap<String, ProcessState>,
    /// 启动门：同步在替换某个实例的存档期间持有它，阻止该实例启动。
    ///
    /// 逐实例而不是全局：同步一个实例不该拦住用户启动另一个。
    launch_gate: HashSet<String>,
}

impl Default for LaunchTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl LaunchTracker {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(LaunchState::default()),
            cancels: Mutex::new(HashMap::new()),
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
        let mut inner = self.lock();
        if inner.launch_gate.contains(instance_id) {
            return false;
        }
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
        true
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

    /// 停止：取消信号 + 杀进程 + 清进度（对应源 `Stop`）。
    pub fn stop(&self, instance_id: &str) -> Option<ProcessState> {
        self.cancel_and_remove(instance_id);
        let removed = self.lock().states.remove(instance_id);
        if let Some(state) = &removed {
            kill_process(state.process_id);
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

/// 终止进程树（对应源 `ProcessState.Kill`，尽力而为）。
///
/// 必须杀**整个进程树**：Minecraft 的 Java 主进程常派生 JVM 子进程（部分 mod /
/// 启动器包装），只杀主进程会留下 `javaw.exe` 残留继续占用内存与文件句柄，
/// 用户点了「取消启动」却仍看得见它，重装/改实例文件时还会撞上文件占用。
/// 语义与 `POST /api/launch/{pid}/kill`（core `kill`：Windows `taskkill /T /F`、
/// Unix 从叶子到根 `kill -9`）保持一致，两条路径不再各有一套实现。
///
/// 注意：本函数是**同步**的（走 `std::process::Command`），与 core 的 async 版
/// 各自独立实现但语义相同；调用点分布在同步上下文（`LaunchTracker::stop`）与
/// 异步 handler 中，故不改为 async。
pub fn kill_process(pid: i32) {
    if pid <= 0 {
        return;
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(unix)]
    {
        // 先收集后代（含孙进程），从叶子到根 kill -9，再杀主进程。
        // `ps` 不可用/输出异常时降级为只杀主进程（保守，不误杀无关进程）。
        for child in collect_descendants(pid) {
            let _ = std::process::Command::new("kill")
                .args(["-9", &child.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        let _ = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// Unix 进程树收集：解析 `ps -eo pid=,ppid=`，返回目标进程的全部后代
/// （深度降序 == 叶子优先，先杀子进程再杀父进程）。
///
/// 解析失败返回空列表，调用方退化为「只杀主进程」。
#[cfg(unix)]
fn collect_descendants(root_pid: i32) -> Vec<i32> {
    let out = std::process::Command::new("ps")
        .args(["-eo", "pid=,ppid="])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for line in out.lines() {
        let mut it = line.split_whitespace();
        if let (Some(child), Some(parent)) = (
            it.next().and_then(|v| v.parse::<i32>().ok()),
            it.next().and_then(|v| v.parse::<i32>().ok()),
        ) {
            children.entry(parent).or_default().push(child);
        }
    }

    // BFS 收集全部后代，并记录深度；按深度降序输出（叶子优先）
    let mut with_depth: Vec<(i32, usize)> = Vec::new();
    let mut queue: Vec<(i32, usize)> = children
        .get(&root_pid)
        .map(|v| v.iter().map(|c| (*c, 1usize)).collect())
        .unwrap_or_default();
    let mut seen: std::collections::HashSet<i32> = std::collections::HashSet::new();
    while let Some((pid, depth)) = queue.pop() {
        if !seen.insert(pid) {
            continue; // 防御 ps 输出异常造成的环
        }
        with_depth.push((pid, depth));
        if let Some(kids) = children.get(&pid) {
            for k in kids {
                queue.push((*k, depth + 1));
            }
        }
    }
    with_depth.sort_by(|a, b| b.1.cmp(&a.1));
    with_depth.into_iter().map(|(pid, _)| pid).collect()
}
