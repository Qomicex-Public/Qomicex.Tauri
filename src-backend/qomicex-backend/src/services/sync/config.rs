// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 用户配置（`QML/sync.json`）：同步目标、计划、每实例存档开关。
//!
//! 这里**只放非机密内容**。凭据走 [`super::secrets`]（机器绑定加密，单独落盘），
//! 于是配置文件可以被用户随手查看、复制、进 issue 而不会带出密码。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::paths;

/// 同步方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    /// 双向（默认）：按基线三方比较，逐个文件决定推/拉/冲突。
    #[default]
    TwoWay,
    /// 只推不拉：适合「把本机当权威，云端只归档」。
    PushOnly,
    /// 只拉不推：适合「新机器首次恢复」。
    PullOnly,
}

/// 一个同步目标。
///
/// 容器级 `default`：单个字段缺失/类型不对时降级成默认值，而不是让整个
/// `sync.json` 解析失败 —— 解析失败会返回空配置，随后的任意保存就把空配置
/// 写回，用户手改的一处笔误会抹掉全部同步目标。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncProviderConfig {
    pub id: String,
    /// 展示名（用户自取）。
    pub name: String,
    /// 类型：`local` / `webdav`。
    pub kind: String,
    pub enabled: bool,
    /// 参与同步的排序权重：小的先跑。用户自选顺序，代码里没有默认优先级。
    #[serde(default)]
    pub order: i32,
    /// `local` 专用：目标目录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// `webdav` 专用：集合 URL。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// 该目标最近一次成功同步时间（RFC3339），仅展示。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sync_at: Option<String>,
    /// 该目标最近一次同步结果的摘要（成功/失败原因），仅展示。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_result: Option<String>,
}

impl Default for SyncProviderConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: "local".to_string(),
            enabled: false,
            order: 0,
            path: None,
            url: None,
            last_sync_at: None,
            last_result: None,
        }
    }
}

impl SyncProviderConfig {
    pub fn new(kind: &str, name: &str) -> Self {
        Self {
            id: format!("{:x}", uuid::Uuid::new_v4()),
            name: name.to_string(),
            kind: kind.to_string(),
            enabled: true,
            order: 0,
            path: None,
            url: None,
            last_sync_at: None,
            last_result: None,
        }
    }
}

/// 自动同步计划。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScheduleConfig {
    pub enabled: bool,
    /// 间隔分钟。下限由 [`ScheduleConfig::clamp`] 兜住，避免用户填 0 打成死循环。
    pub interval_minutes: u32,
    /// 只在内容有变化时才同步（默认开）。关闭 = 到点必推。
    pub only_when_changed: bool,
    /// 实例运行中跳过存档同步（默认开）。游戏运行时 `saves/` 正在被写，
    /// 打包出来必然是半截状态，恢复回去等于毁档。
    pub skip_saves_while_running: bool,
    /// 保留多少个历史快照（每个目标各自计）。最少 1，最多 50。
    pub keep_snapshots: u32,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_minutes: 30,
            only_when_changed: true,
            skip_saves_while_running: true,
            keep_snapshots: 10,
        }
    }
}

impl ScheduleConfig {
    /// 越界值收敛（手改配置文件/旧版本残留）。
    pub fn clamp(&mut self) {
        // 5 分钟下限：再短就变成「持续压缩 + 持续上传」，对 WebDAV 不友好，
        // 而用户真正的诉求（有变化就同步）由 only_when_changed 满足。
        self.interval_minutes = self.interval_minutes.clamp(5, 24 * 60);
        self.keep_snapshots = self.keep_snapshots.clamp(1, 50);
    }
}

/// 每个实例的同步开关。
///
/// 容器级 `default` 同 [`SyncProviderConfig`]：单条坏记录不该让整份配置作废。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct InstanceSyncConfig {
    pub instance_id: String,
    /// 是否把该实例的 `saves/` 纳入同步。**默认关**：用户逐实例显式勾选。
    pub include_saves: bool,
}

/// `QML/sync.json` 的完整结构。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncConfig {
    pub providers: Vec<SyncProviderConfig>,
    pub schedule: ScheduleConfig,
    pub instances: Vec<InstanceSyncConfig>,
    /// 同步方向（全局）。单次 `POST /sync/run` 可以覆盖。
    pub direction: Direction,
}

impl SyncConfig {
    pub fn clamp(&mut self) {
        self.schedule.clamp();
        self.providers.sort_by_key(|p| p.order);
    }

    pub fn provider(&self, id: &str) -> Option<&SyncProviderConfig> {
        self.providers.iter().find(|p| p.id == id)
    }

    pub fn enabled_providers(&self) -> Vec<&SyncProviderConfig> {
        let mut list: Vec<&SyncProviderConfig> =
            self.providers.iter().filter(|p| p.enabled).collect();
        list.sort_by_key(|p| p.order);
        list
    }

    /// 参与存档同步的实例 id（保持配置顺序）。
    pub fn save_instance_ids(&self) -> Vec<String> {
        self.instances
            .iter()
            .filter(|i| i.include_saves)
            .map(|i| i.instance_id.clone())
            .collect()
    }

    /// 设置某实例是否参与存档同步（`PUT /sync/config` 只替换整个列表，
    /// 这里给测试与将来的单实例开关端点复用）。
    #[cfg(test)]
    pub fn set_instance_saves(&mut self, instance_id: &str, include: bool) {
        match self
            .instances
            .iter_mut()
            .find(|i| i.instance_id == instance_id)
        {
            Some(item) => item.include_saves = include,
            None if include => self.instances.push(InstanceSyncConfig {
                instance_id: instance_id.to_string(),
                include_saves: true,
            }),
            // include=false 且本来就没有记录：无需插入一条「关」的记录。
            None => {}
        }
    }

    /// 该实例是否参与存档同步。
    #[cfg(test)]
    pub fn saves_enabled(&self, instance_id: &str) -> bool {
        self.instances
            .iter()
            .any(|i| i.instance_id == instance_id && i.include_saves)
    }
}

/// 读配置。文件缺失/损坏 → 默认值（与 `settings.json` 同口径：坏配置不该让
/// 启动器起不来，只是回到「没配同步」）。
///
/// 解析失败时把原文件改名成 `sync.json.corrupt-<时间戳>` 留底：返回的默认配置
/// 一旦被保存就会覆盖原文件，那时用户的手改内容已经无处可寻。留底后至少还能
/// 手工找回。
pub fn load() -> SyncConfig {
    match try_load() {
        Ok(cfg) => cfg,
        Err(e) => {
            tracing::warn!(
                error = %e,
                "同步配置解析失败，按默认值处理；原文件已改名留底"
            );
            SyncConfig::default()
        }
    }
}

pub fn try_load() -> Result<SyncConfig, String> {
    let path = paths::config_path();
    let Ok(content) = std::fs::read_to_string(&path) else {
        return Ok(SyncConfig::default());
    };
    match serde_json::from_str::<SyncConfig>(&content) {
        Ok(mut cfg) => {
            cfg.clamp();
            Ok(cfg)
        }
        Err(e) => {
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
            let keep = path.with_extension(format!("json.corrupt-{stamp}"));
            let _ = std::fs::rename(&path, &keep);
            Err(format!("{}: {e}", path.display()))
        }
    }
}

/// 写配置。原子替换：与 `instances.json` 同样先写 tmp 再 rename，
/// 避免进程被杀时留下半截 JSON 导致下次读到默认值（用户会以为配置丢了）。
pub fn save(cfg: &SyncConfig) -> std::io::Result<()> {
    let path = paths::config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(cfg)?;
    // 临时名带 pid：用户开两个启动器时不会共用同一个 .tmp（与 `secrets.rs` 同口径）。
    // 否则 A 写完后 B 覆盖同名文件，A 的 rename 搬走的是 B 的内容，B 再 rename 就 NotFound。
    let tmp: PathBuf = path.with_extension(format!("json.{}.tmp", std::process::id()));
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

    #[test]
    fn defaults_are_conservative() {
        let cfg = SyncConfig::default();
        assert!(cfg.providers.is_empty());
        assert!(!cfg.schedule.enabled, "自动同步默认关闭");
        assert_eq!(cfg.direction, Direction::TwoWay);
        // 存档默认不参与
        assert!(cfg.save_instance_ids().is_empty());
        assert!(!cfg.saves_enabled("anything"));
    }

    #[test]
    fn schedule_clamps_out_of_range_values() {
        let mut s = ScheduleConfig {
            interval_minutes: 0,
            keep_snapshots: 0,
            ..Default::default()
        };
        s.clamp();
        assert_eq!(s.interval_minutes, 5);
        assert_eq!(s.keep_snapshots, 1);

        let mut s = ScheduleConfig {
            interval_minutes: u32::MAX,
            keep_snapshots: 9999,
            ..Default::default()
        };
        s.clamp();
        assert_eq!(s.interval_minutes, 24 * 60);
        assert_eq!(s.keep_snapshots, 50);
    }

    #[test]
    fn enabled_providers_follow_user_order() {
        let mut cfg = SyncConfig::default();
        let mut a = SyncProviderConfig::new("local", "A");
        a.order = 20;
        let mut b = SyncProviderConfig::new("webdav", "B");
        b.order = 10;
        let mut c = SyncProviderConfig::new("webdav", "C");
        c.order = 0;
        c.enabled = false;
        cfg.providers = vec![a, b, c];

        let ids: Vec<&str> = cfg
            .enabled_providers()
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(ids, vec!["B", "A"], "按 order 升序且跳过已禁用");
    }

    #[test]
    fn instance_saves_toggle_only_creates_entries_when_enabling() {
        let mut cfg = SyncConfig::default();
        cfg.set_instance_saves("i1", true);
        assert!(cfg.saves_enabled("i1"));
        assert_eq!(cfg.instances.len(), 1);
        cfg.set_instance_saves("i1", false);
        assert!(!cfg.saves_enabled("i1"));
        // 关闭不再新增重复记录
        cfg.set_instance_saves("i1", false);
        assert_eq!(cfg.instances.len(), 1);
        // 从未记录的实例关闭时不插入
        cfg.set_instance_saves("i2", false);
        assert_eq!(cfg.instances.len(), 1);
    }
}
