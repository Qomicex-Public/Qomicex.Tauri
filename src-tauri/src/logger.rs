// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tauri 主进程日志：`{BaseDir}/logs/qomicex-tauri.log` 追加写入。
//!
//! 后端有自己的 tracing + 文件日志；这里只覆盖 Tauri 主进程自身的
//! 生命周期日志（后端 spawn/杀掉/提取失败、插件网关、WASM 插件等），
//! 保证启动失败这类信息有落盘，而不是只进 eprintln 的终端。

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// 全局日志文件句柄（首次使用时惰性打开）。
static LOG_FILE: Mutex<Option<File>> = Mutex::new(None);
/// 已解析的日志目录（进程内缓存一次）。
static LOG_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// 解析数据目录：`QOMICEX_HOME` 环境变量优先，否则 `{LocalAppData}/qomicex-launcher`
/// （与后端 settings.rs 的 `resolve_base_dir` 对齐；不读 bootstrap 文件）。
///
/// 对 crate 内可见：`deep_link` 用它定位 `deep-link.json` 偏好文件。统一走这里，
/// 避免再多出一套数据目录解析逻辑。
pub(crate) fn base_dir() -> PathBuf {
    if let Ok(env) = std::env::var("QOMICEX_HOME") {
        if !env.trim().is_empty() {
            return PathBuf::from(env);
        }
    }
    let local = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").map(PathBuf::from).unwrap_or_default();
            home.join(".local/share")
        });
    local.join("qomicex-launcher")
}

fn log_dir() -> PathBuf {
    let mut guard = LOG_DIR.lock().unwrap();
    if let Some(dir) = guard.as_ref() {
        return dir.clone();
    }
    let dir = base_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    *guard = Some(dir.clone());
    dir
}

/// 让日志目录固定到应用数据目录（Android 在 `QOMICEX_HOME` 就绪前先调用过 `log_line`，
/// 否则会落到不可写的相对路径）。已打开的文件句柄关闭后重新按新目录打开。
pub fn set_base_dir(dir: PathBuf) {
    let logs = dir.join("logs");
    let _ = std::fs::create_dir_all(&logs);
    let mut file = LOG_FILE.lock().unwrap();
    let mut dir_guard = LOG_DIR.lock().unwrap();
    *file = None;
    *dir_guard = Some(logs);
}

/// 写一行到 `{BaseDir}/logs/qomicex-tauri.log`，同时回显 stderr。
pub fn log_line(tag: &str, msg: &str) {
    let line = format!(
        "{} [{tag}] {msg}",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f")
    );
    let mut guard = LOG_FILE.lock().unwrap();
    if guard.is_none() {
        let path = log_dir().join("qomicex-tauri.log");
        *guard = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
    }
    if let Some(f) = guard.as_mut() {
        let _ = writeln!(f, "{line}");
    }
    eprintln!("{line}");
}

/// 落盘当前缓冲（append 模式每行已 write，这里再做 OS 级 flush）。
/// app.exit(0) 前显式调用——run_updater 等关键路径的日志必须先于退出可见。
pub fn flush_log() {
    let mut guard = LOG_FILE.lock().unwrap();
    if let Some(f) = guard.as_mut() {
        let _ = f.flush();
        let _ = f.sync_all();
    }
}

/// 便捷宏：`tauri_log!("backend", "spawn failed: {e}")`。
#[macro_export]
macro_rules! tauri_log {
    ($tag:expr, $($arg:tt)*) => {
        $crate::logger::log_line($tag, &format!($($arg)*))
    };
}

/// `log` crate backend：把依赖库经 `log::debug!`/
/// `log::error!` 输出的日志桥接到 `log_line`，落盘 qomicex-tauri.log。
/// 不注册任何 backend 时 log crate 会静默丢弃所有日志——wasmtime/
/// reqwest 等库的失败原因此前完全不可见。
struct CrateLogger;

impl log::Log for CrateLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Debug
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let tag = record.target().split("::").next().unwrap_or("log");
        log_line(tag, &format!("{} {}", record.level(), record.args()));
    }

    fn flush(&self) {}
}

/// 注册 `log` crate 全局 backend（进程早期调用一次；已有 backend 时静默跳过）。
pub fn init_log_backend() {
    use std::sync::Once;
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = log::set_boxed_logger(Box::new(CrateLogger));
        log::set_max_level(log::LevelFilter::Debug);
    });
}
