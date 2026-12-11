// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 插件用的实例运行时采样：实例 id → 运行状态 + CPU/内存/线程/运行时长。
//!
//! 只读 `LaunchTracker` 的运行快照与 sysinfo 进程指标；批量查询共用同一个
//! `System` 和一次采样窗口（CPU 使用率是两次刷新间的差值）。

use serde::Serialize;

use crate::services::launch_tracker::ProcessState;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRuntimeStats {
    pub id: String,
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_percent: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<u64>,
    /// sysinfo 0.30 只在 Linux 暴露线程列表，其它平台该字段省略。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uptime_secs: Option<u64>,
}

fn tracked_pid(state: &ProcessState) -> Option<i32> {
    (state.process_id > 0).then_some(state.process_id)
}

/// 批量采样。`None`/非正 PID/进程已消失一律按「未运行」返回，不报错。
pub async fn collect_runtime_stats(
    entries: Vec<(String, Option<ProcessState>)>,
) -> Vec<InstanceRuntimeStats> {
    let pids: Vec<sysinfo::Pid> = entries
        .iter()
        .filter_map(|(_, state)| {
            state
                .as_ref()
                .and_then(tracked_pid)
                .map(|pid| sysinfo::Pid::from_u32(pid as u32))
        })
        .collect();

    let mut sys = sysinfo::System::new_with_specifics(
        sysinfo::RefreshKind::new().with_cpu(sysinfo::CpuRefreshKind::everything()),
    );
    if !pids.is_empty() {
        // 建立基线 → 等待最小采样间隔 → 再刷新，cpu_usage() 才有意义
        for pid in &pids {
            sys.refresh_process(*pid);
        }
        tokio::time::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL).await;
        for pid in &pids {
            sys.refresh_process(*pid);
        }
    }
    // sysinfo 返回 0~100*ncpu（多核合计），归一化为整体占用 0~100。
    let cpu_count = sys.cpus().len().max(1) as f32;

    entries
        .into_iter()
        .map(|(id, state)| {
            let Some(pid) = state.as_ref().and_then(tracked_pid) else {
                return not_running(id);
            };
            let syspid = sysinfo::Pid::from_u32(pid as u32);
            let Some(process) = sys.process(syspid) else {
                return not_running(id);
            };
            InstanceRuntimeStats {
                id,
                running: true,
                pid: Some(pid),
                cpu_percent: Some((process.cpu_usage() / cpu_count).clamp(0.0, 100.0)),
                memory_bytes: Some(process.memory()),
                thread_count: process.tasks().map(|t| t.len()),
                uptime_secs: Some(process.run_time()),
            }
        })
        .collect()
}

fn not_running(id: String) -> InstanceRuntimeStats {
    InstanceRuntimeStats {
        id,
        running: false,
        pid: None,
        cpu_percent: None,
        memory_bytes: None,
        thread_count: None,
        uptime_secs: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn state(pid: i32) -> ProcessState {
        ProcessState {
            process_id: pid,
            started_at: Utc::now(),
        }
    }

    #[tokio::test]
    async fn absent_or_invalid_pid_reports_not_running() {
        let out = collect_runtime_stats(vec![
            ("never-started".to_string(), None),
            ("invalid-pid".to_string(), Some(state(-1))),
            ("dead-pid".to_string(), Some(state(i32::MAX))),
        ])
        .await;
        assert_eq!(out.len(), 3);
        assert!(out.iter().all(|s| !s.running));
        assert!(out.iter().all(|s| s.pid.is_none()));
    }

    #[tokio::test]
    async fn live_process_reports_metrics() {
        let me = std::process::id() as i32;
        let out = collect_runtime_stats(vec![("self".to_string(), Some(state(me)))]).await;
        assert_eq!(out.len(), 1);
        assert!(out[0].running);
        assert_eq!(out[0].pid, Some(me));
        assert!(out[0].memory_bytes.unwrap() > 0);
        assert!(out[0].cpu_percent.unwrap() <= 100.0);
    }
}
