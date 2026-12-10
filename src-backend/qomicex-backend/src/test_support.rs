// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 测试用真实 core 实例：trait 能力需要真实实现，不引入测试替身。
use qomicex_core::core::GameCore;
use std::sync::{Arc, OnceLock};

pub(crate) fn core() -> Arc<GameCore> {
    static CORE: OnceLock<Arc<GameCore>> = OnceLock::new();
    CORE.get_or_init(|| {
        // 唯一根目录：locator 构造会建 `<game_root>/versions`，共享临时目录会留下垃圾。
        let root = std::env::temp_dir().join(format!("qomicex-core-test-{}", std::process::id()));
        let mut b = qomicex_core::builder::GameCoreBuilder::new();
        b.configure(|o| o.game_root = root.to_string_lossy().into_owned());
        let core = b.build();
        // 测试只用 trait 的纯解析能力，不读版本目录，构建后立即清理。
        let _ = std::fs::remove_dir_all(&root);
        core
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
