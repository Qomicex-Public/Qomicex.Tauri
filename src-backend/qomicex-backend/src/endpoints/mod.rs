// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod account;
pub mod announcement;
pub mod auth;
pub mod client_logs;
#[cfg(feature = "connector")]
pub mod connector;
// 无 connector 构建（移动端进程内后端，见 ADR-146）：联机中继整体不编译，路由与启动钩子
// 退化为空实现，调用方（app::build_router、lib.rs 启动流程）因此不必各自 cfg。
#[cfg(not(feature = "connector"))]
pub mod connector {
    use axum::Router;

    use crate::state::SharedState;

    pub fn router() -> Router<SharedState> {
        Router::new()
    }

    pub fn spawn_startup_relay_refresh() {}
}
pub mod instance;
pub mod instance_files;
pub mod instance_logs;
pub mod java;
pub mod launch;
pub mod license;
pub mod littleskin;
pub mod loader;
pub mod local_yggdrasil;
pub mod log;
pub mod loganalysis;
pub mod mcmod;
pub mod modpack;
pub mod modpack_update;
pub mod plugin;
pub mod plugin_store;
pub mod progress_sse;
pub mod resource;
pub mod resource_center;
pub mod resource_download;
pub mod skin;
pub mod sponsors;
pub mod sync;
pub mod system;
pub mod telemetry;
pub mod update;
pub mod version;
pub mod widgets;
pub mod world_view;
