// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 启动器注入的兼容库：为 loongarch / freebsd 等官方未覆盖的平台补上自编译的
//! lwjgl 等原生库。core 会把它们并入 classpath（同名覆盖版本 JSON 条目，其余追加），
//! 同时参与 natives 解压与启动前的缺失文件检查（同名条目以本表为准，不会被官方
//! SHA1 判成缺文件而回下官方包）。
//!
//! 需要启动器自动下载的库要带 `downloads.artifact`（url / sha1 / size）；classpath
//! 与 natives 解压按 Maven 坐标解析路径，`artifact.path` 须留空或与坐标一致。
//! 只写 `name`（无 `downloads`）的库视为手工放置：不参与缺失检查与自动下载，
//! 启动时找不到会直接失败。

use qomicex_core::models::version_metadata::Library;

/// 当前平台需要注入的额外库；没有 → 空表。
pub fn extra_libraries() -> Vec<Library> {
    Vec::new()
}

/// 当前平台需要排除的库坐标（`group:artifact`，见 `LaunchOptions::remove_libraries`）：
/// 与自定义实现冲突的官方库在此列出（如 lwjglx 与 lwjgl-util）。没有 → 空表。
pub fn remove_libraries() -> Vec<String> {
    Vec::new()
}
