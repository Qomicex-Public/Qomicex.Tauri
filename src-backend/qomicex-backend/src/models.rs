// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! System/Diagnostics 域 DTO（对应源 JsonContext 中相关 record）。

use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub status: String,
    pub timestamp: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PingResult {
    pub ok: bool,
    pub latency: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsHealthResponse {
    pub backend: bool,
    pub modrinth: PingResult,
    pub curseforge: PingResult,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfoResponse {
    pub os: String,
    pub architecture: String,
    pub os_name: String,
    pub os_version: String,
    pub os_version_id: String,
    pub os_display_name: String,
    pub git_commit: String,
    pub memory: i64,
    pub available_memory: i64,
    /// 启动器版本（CARGO_PKG_VERSION，与发布流程同步）。
    pub app_version: String,
    /// 启动器数据目录（插件默认工作区定位用；等价 GET /settings/data-dir）。
    pub data_dir: String,
    /// 官方启动器（Mojang）的默认游戏目录：Windows `%APPDATA%\.minecraft`、
    /// macOS `~/Library/Application Support/minecraft`、Linux `~/.minecraft`。
    /// 也是启动器的默认 `gameDir`。
    pub official_game_dir: String,
    /// Android 私有默认游戏目录（应用私有存储），默认目录。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private_game_dir: Option<String>,
    /// Android 公有游戏目录（`/storage/emulated/0/QML/games`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_game_dir: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataDirResponse {
    pub path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataDirRequest {
    pub path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPathResponse {
    pub path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListDirRequest {
    pub path: String,
    #[serde(default)]
    pub create: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirEntryInfo {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirListResponse {
    pub path: String,
    pub parent: Option<String>,
    pub entries: Vec<DirEntryInfo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionResponse {
    /// 本机时区是否属于中国大陆（见 `services::region`）。
    pub china_mainland: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPathRequest {
    pub path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenUrlRequest {
    pub url: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSourcePing {
    pub id: i32,
    pub name: String,
    pub url: String,
    pub latency: i64,
    pub ok: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSourcePing {
    pub id: i32,
    pub name: String,
    pub url: String,
    pub ok: bool,
    pub latency: i64,
    pub can_connect: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoSelectResponse {
    pub id: i32,
    pub latency_ms: i64,
}
