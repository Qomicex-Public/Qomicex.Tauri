// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 测试用真实 core 实例：trait 能力需要真实实现，不引入测试替身。
use qomicex_core::core::GameCore;
use std::sync::{Arc, OnceLock};

pub(crate) fn core() -> Arc<GameCore> {
    static CORE: OnceLock<Arc<GameCore>> = OnceLock::new();
    CORE.get_or_init(|| {
        let mut b = qomicex_core::builder::GameCoreBuilder::new();
        b.configure(|o| o.game_root = std::env::temp_dir().to_string_lossy().into_owned());
        b.build()
    })
    .clone()
}

pub(crate) fn saves() -> Arc<dyn qomicex_core::api::local::SavesManager + Send + Sync> {
    Arc::from(
        core()
            .local_resource_provider()
            .create_saves("", "", false, ""),
    )
}
