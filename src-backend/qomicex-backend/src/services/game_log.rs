// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 实时游戏日志服务。
//!
//! 订阅核心子模块（qomicex-core-rust）的游戏输出总线（`subscribe_game_log`，
//! 见 launch/process.rs），把每行输出按 PID 归属到对应实例，缓冲最近若干行，
//! 并提供 broadcast 通道供 SSE 实时推送。核心库本身不保留任何状态，归属逻辑
//! 完全在此服务内完成。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::Local;
use qomicex_core::services::launch::process::GameLogLine;
use serde::Serialize;
use tokio::sync::broadcast;

/// 缓冲中的一行日志（含展示时间戳）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLogEntry {
    /// 本地时间 HH:MM:SS。
    pub timestamp: String,
    /// "out" = stdout，"err" = stderr。
    pub stream: String,
    /// 去行尾换行后的文本。
    pub text: String,
}

/// 每个实例的日志缓冲 + 实时广播。
///
/// `lines` 用 `VecDeque` 而非 `Vec`：环形容量语义下每次追加都可能淘汰最旧一行，
/// `Vec::remove(0)` 需要把剩余全部元素前移一位（O(n) 搬移），而缓冲区满后**每来
/// 一行日志**都要付这个代价，且发生在游戏运行中的热路径上（#234）。
/// `VecDeque::pop_front()` 是 O(1)，语义不变（仍最多保留 `MAX_LINES` 行、仍按时间序）。
struct InstanceLogs {
    lines: std::collections::VecDeque<GameLogEntry>,
    tx: broadcast::Sender<GameLogEntry>,
}

/// 实时游戏日志服务。
pub struct GameLogService {
    /// instance_id -> 缓冲/广播。
    buffers: Mutex<HashMap<String, InstanceLogs>>,
    /// 游戏进程 PID -> instance_id。
    by_pid: Mutex<HashMap<i32, String>>,
}

/// 每个实例缓冲的最大行数（超出丢弃最旧，避免长时运行内存无限增长）。
const MAX_LINES: usize = 5000;
/// 实时广播通道容量。
const CHANNEL_CAP: usize = 256;

impl GameLogService {
    pub fn new() -> Self {
        Self {
            buffers: Mutex::new(HashMap::new()),
            by_pid: Mutex::new(HashMap::new()),
        }
    }

    /// 启动消费任务：订阅核心游戏输出总线并把逐行输出转发到对应实例。
    pub fn spawn(svc: &Arc<Self>) {
        let svc = Arc::clone(svc);
        tokio::spawn(async move {
            let mut rx = qomicex_core::services::launch::process::subscribe_game_log();
            loop {
                match rx.recv().await {
                    Ok(line) => svc.forward(line),
                    // 消费者过慢丢弃旧数据：跳过续读即可。
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    fn ensure_buffer(&self, instance_id: &str) {
        let mut guard = self.buffers.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .entry(instance_id.to_string())
            .or_insert_with(|| InstanceLogs {
                lines: std::collections::VecDeque::new(),
                tx: broadcast::channel(CHANNEL_CAP).0,
            });
    }

    /// 记录游戏进程 PID 归属到某实例（启动成功后调用），并确保缓冲存在。
    pub fn register(&self, instance_id: &str, pid: i32) {
        self.by_pid
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(pid, instance_id.to_string());
        self.ensure_buffer(instance_id);
    }

    /// 启动前登记日志映射：返回 true 表示本次新建了映射（失败时由本次请求释放）。
    /// 同一实例已有映射返回 Ok(false) 且不覆盖；PID 已被其它实例占用返回 Err。
    pub fn try_register(&self, instance_id: &str, pid: i32) -> Result<bool, String> {
        let mut map = self.by_pid.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(existing) = map.get(&pid) {
            if existing == instance_id {
                drop(map);
                self.ensure_buffer(instance_id);
                return Ok(false);
            }
            return Err(format!("日志身份 {pid} 已被运行中实例 {existing} 占用"));
        }
        map.insert(pid, instance_id.to_string());
        drop(map);
        self.ensure_buffer(instance_id);
        Ok(true)
    }

    /// 订阅某实例的实时日志；缓冲不存在时按需创建（启动早期也可订阅）。
    pub fn subscribe(&self, instance_id: &str) -> broadcast::Receiver<GameLogEntry> {
        let mut guard = self.buffers.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(logs) = guard.get(instance_id) {
            return logs.tx.subscribe();
        }
        let (tx, rx) = broadcast::channel(CHANNEL_CAP);
        guard.insert(
            instance_id.to_string(),
            InstanceLogs {
                lines: std::collections::VecDeque::new(),
                tx,
            },
        );
        rx
    }

    /// 返回某实例已缓冲的全部历史行（供日志窗口/页面初始回显），按时间顺序。
    pub fn history(&self, instance_id: &str) -> Vec<GameLogEntry> {
        self.buffers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(instance_id)
            .map(|l| l.lines.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// 释放一个实例的全部日志状态：清缓冲 + 清除所有指向该实例的 PID 归属。
    ///
    /// 仅清 buffers 会留下 by_pid 条目：OS 复用 PID 后，无关进程的输出会被
    /// 路由进旧实例（串扰）；跨启动不清缓冲则会累积过期日志。退出结算与
    /// 停止/取消时都应调用本方法。
    pub fn release(&self, instance_id: &str) {
        self.by_pid
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|_, v| v != instance_id);
        self.buffers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(instance_id);
    }

    /// 消费核心总线的一行输出：按 PID 归属到实例后写入缓冲并广播。
    fn forward(&self, line: GameLogLine) {
        let instance_id = {
            let guard = self.by_pid.lock().unwrap_or_else(|p| p.into_inner());
            guard.get(&line.pid).cloned()
        };
        let Some(instance_id) = instance_id else {
            return; // 尚无归属（PID 未知时启动初期的若干行），丢弃。
        };
        let entry = GameLogEntry {
            timestamp: Local::now().format("%H:%M:%S").to_string(),
            stream: if line.is_stdout { "out" } else { "err" }.to_string(),
            text: line.text,
        };
        let mut guard = self.buffers.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(logs) = guard.get_mut(&instance_id) {
            logs.lines.push_back(entry.clone());
            if logs.lines.len() > MAX_LINES {
                // O(1)：VecDeque 淘汰队首，避免 Vec::remove(0) 的 O(n) 搬移（#234）
                logs.lines.pop_front();
            }
            let _ = logs.tx.send(entry);
        }
    }
}

impl Default for GameLogService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_clears_pid_mapping_and_buffer() {
        let svc = GameLogService::new();
        svc.register("inst-a", 111);
        svc.register("inst-b", 222);
        svc.subscribe("inst-a");

        // 经 forward 写入缓冲（直接构造总线行）
        svc.forward(GameLogLine {
            pid: 111,
            is_stdout: true,
            text: "hello".to_string(),
        });
        assert_eq!(svc.history("inst-a").len(), 1);

        // 同一 PID 换绑到另一实例（模拟 register 覆盖）后释放 inst-b：
        // 只有指向该实例的 PID 归属被清，不影响其他实例
        svc.release("inst-b");
        svc.forward(GameLogLine {
            pid: 222,
            is_stdout: true,
            text: "orphan".to_string(),
        });
        // by_pid 已无 222 → 行被丢弃，不会串入任何实例
        assert_eq!(svc.history("inst-a").len(), 1);
        assert_eq!(svc.history("inst-b").len(), 0);

        // 释放 inst-a 后缓冲与归属均清空
        svc.release("inst-a");
        assert_eq!(svc.history("inst-a").len(), 0);
        svc.forward(GameLogLine {
            pid: 111,
            is_stdout: false,
            text: "dropped-after-release".to_string(),
        });
        assert_eq!(svc.history("inst-a").len(), 0);
    }

    #[test]
    fn register_rebinds_pid_to_new_instance() {
        let svc = GameLogService::new();
        svc.register("old", 42);
        svc.register("new", 42);
        svc.forward(GameLogLine {
            pid: 42,
            is_stdout: true,
            text: "line".to_string(),
        });
        assert_eq!(svc.history("new").len(), 1);
        assert_eq!(svc.history("old").len(), 0);
    }

    #[test]
    fn try_register_tracks_ownership_and_rejects_pid_conflict() {
        let svc = GameLogService::new();
        assert_eq!(svc.try_register("inst-a", 0), Ok(true));
        assert_eq!(svc.try_register("inst-a", 0), Ok(false));
        assert!(svc.try_register("inst-b", 0).is_err());
        svc.forward(GameLogLine {
            pid: 0,
            is_stdout: true,
            text: "early".to_string(),
        });
        assert_eq!(svc.history("inst-a").len(), 1);
        assert!(svc.history("inst-b").is_empty());
        svc.release("inst-a");
        assert_eq!(svc.try_register("inst-b", 0), Ok(true));
    }

    /// 回归（#234）：换 `VecDeque` 后容量语义与顺序都必须不变。
    ///
    /// 旧实现是 `Vec` + `remove(0)`：容量语义相同但每次淘汰都要 O(n) 搬移。
    /// 本测试钉住「最多 MAX_LINES 行 + 淘汰最旧 + 保持时间序」，防止优化改错语义。
    #[test]
    fn buffer_keeps_capacity_and_order_after_overflow() {
        let svc = GameLogService::new();
        svc.register("inst", 7);

        // 多灌入 100 行，确保越过容量边界
        let extra = 100;
        let total = MAX_LINES + extra;
        for i in 0..total {
            svc.forward(GameLogLine {
                pid: 7,
                is_stdout: true,
                text: format!("line-{i}"),
            });
        }

        let hist = svc.history("inst");
        // 容量不变
        assert_eq!(hist.len(), MAX_LINES, "必须恰好保留 MAX_LINES 行");
        // 淘汰最旧：首行应是第 extra 行
        assert_eq!(hist.first().unwrap().text, format!("line-{extra}"));
        // 保留最新
        assert_eq!(hist.last().unwrap().text, format!("line-{}", total - 1));
        // 顺序仍为时间序（按行号数值严格递增；不能用字符串比较，line-999 > line-1000）
        let idx = |e: &GameLogEntry| -> usize {
            e.text
                .strip_prefix("line-")
                .and_then(|s| s.parse().ok())
                .expect("行号可解析")
        };
        for w in hist.windows(2) {
            assert!(
                idx(&w[0]) < idx(&w[1]),
                "顺序被破坏: {} 应早于 {}",
                w[0].text,
                w[1].text
            );
        }
    }
}
