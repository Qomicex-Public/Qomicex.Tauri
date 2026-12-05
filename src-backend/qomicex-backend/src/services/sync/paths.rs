// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 同步子系统在数据目录里的落点。
//!
//! 全部集中在 `{BaseDir}` 下，与 `settings.json` / `instances.json` 同级或近邻：
//! - `QML/sync.json`：用户配置（Provider 列表、计划、每实例存档开关）
//! - `QML/sync-state.json`：三方比较基线（上次成功同步后的指纹）
//! - `QML/sync-journal.json`：应用/回滚日志（崩溃自愈）
//! - `QML/sync-backup/<stamp>/`：覆盖前的物理备份
//! - `data/sync-providers.dat`：Provider 凭据，机器绑定加密
//! - `temp/sync-<taskId>.zip`：打包中间产物
//!
//! 凭据单独放 `data/` 是为了让它和 `instances.json` / 收藏夹这类**会被同步**
//! 的用户数据分开：凭据永不入包，任何备份/导出流程都不该顺手带上。

use std::path::PathBuf;

use crate::settings;

fn qml_dir() -> PathBuf {
    settings::resolve_base_dir().join("QML")
}

pub fn config_path() -> PathBuf {
    qml_dir().join("sync.json")
}

pub fn state_path() -> PathBuf {
    qml_dir().join("sync-state.json")
}

pub fn journal_path() -> PathBuf {
    qml_dir().join("sync-journal.json")
}

pub fn backup_root() -> PathBuf {
    qml_dir().join("sync-backup")
}

pub fn secrets_path() -> PathBuf {
    settings::resolve_base_dir()
        .join("data")
        .join("sync-providers.dat")
}

/// 备份目录名用的时间戳：`20261129-153012-123`（到毫秒，同秒多次覆盖不冲突）。
pub fn new_backup_stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S-%3f").to_string()
}
