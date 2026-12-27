// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 轻量模式：关闭主窗口时销毁全部 WebView 窗口停止渲染，只保留托盘与后台进程。
//!
//! Windows 上只要还留着一个 WebView，WebView2 进程就不会释放，所以子窗口要一并销毁。
//! 恢复时按 `tauri.conf.json` 的主窗口配置重建；重建必须放到后台线程，否则
//! `WebviewWindowBuilder::build` 会在主线程同步等待 WebView2 而死锁（tauri-apps/wry#583）。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewWindowBuilder};

const MAIN_LABEL: &str = "main";
const STATE_FILE: &str = "lightweight-mode.json";

static LIGHTWEIGHT: AtomicBool = AtomicBool::new(false);
static EXITING: AtomicBool = AtomicBool::new(false);
/// 托盘是否创建成功。托盘不可用时禁止销毁窗口，否则无恢复入口。
static TRAY_AVAILABLE: AtomicBool = AtomicBool::new(false);
/// 进入/退出代次：旧的后台重建任务发现代次变了就放弃。
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// 轻量模式状态转换锁：进入轻量模式与重建失败回写在同一临界区内判定+提交，
/// 避免「检查代次通过 → 用户进入轻量模式 → 旧任务再写 false」的竞态。
static TRANSITION_LOCK: Mutex<()> = Mutex::new(());
/// 前端监听器尚未就绪时到达的关闭/托盘退出请求（Tauri 事件不排队）。
static CLOSE_PENDING: AtomicBool = AtomicBool::new(false);
static TRAY_QUIT_PENDING: AtomicBool = AtomicBool::new(false);
static REBUILD_LOCK: Mutex<()> = Mutex::new(());

pub fn is_lightweight() -> bool {
    LIGHTWEIGHT.load(Ordering::Acquire)
}

pub fn is_exiting() -> bool {
    EXITING.load(Ordering::Acquire)
}

pub fn mark_exiting() {
    EXITING.store(true, Ordering::Release);
}

pub fn set_tray_available(available: bool) {
    TRAY_AVAILABLE.store(available, Ordering::Release);
}

fn tray_available() -> bool {
    TRAY_AVAILABLE.load(Ordering::Acquire)
}

fn state_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join(STATE_FILE))
}

fn persist(app: &AppHandle, enabled: bool) {
    let Some(path) = state_path(app) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let body = if enabled { "true" } else { "false" };
    if let Err(e) = std::fs::write(&path, format!("{{\"lightweight\":{body}}}")) {
        crate::tauri_log!("lightweight", "persist failed: {e}");
    }
}

fn load_persisted(app: &AppHandle) -> bool {
    let Some(path) = state_path(app) else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v.get("lightweight").and_then(|b| b.as_bool()))
        .unwrap_or(false)
}

pub fn restore_on_startup(app: &AppHandle) {
    if !load_persisted(app) {
        return;
    }
    // 冷启动带深链：前端尚未挂载，销毁主窗口会让链接没人消费。
    if crate::deep_link::has_pending(app) {
        crate::tauri_log!(
            "lightweight",
            "startup has pending deep link, keeping window"
        );
        persist(app, false);
        return;
    }
    enter_lightweight(app, false);
}

fn destroy_all_windows(app: &AppHandle) {
    for (label, win) in app.webview_windows() {
        if let Err(e) = win.destroy() {
            crate::tauri_log!("lightweight", "destroy {label} failed: {e}");
        }
    }
}

/// 进入轻量模式：销毁全部 WebView 窗口（主窗口 + 日志/插件/CF 下载等子窗口）。
pub fn enter_lightweight(app: &AppHandle, write_state: bool) {
    if !tray_available() {
        crate::tauri_log!("lightweight", "tray unavailable, refusing to hide windows");
        return;
    }
    // 判定 + 提交在锁内保持原子；托盘勾选更新必须在锁外执行（它要等主线程），
    // 否则主线程若正在托盘事件里等这把锁会互相死锁。
    {
        let _guard = TRANSITION_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if is_exiting() || LIGHTWEIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        GENERATION.fetch_add(1, Ordering::AcqRel);
        if write_state {
            persist(app, true);
        }
    }
    destroy_all_windows(app);
    set_tray_lightweight_checked(app, true);
    crate::tauri_log!("lightweight", "entered lightweight mode");
}

/// 退出轻量模式：重建主窗口并聚焦。
pub fn exit_lightweight(app: &AppHandle) {
    if !LIGHTWEIGHT.swap(false, Ordering::AcqRel) {
        show_or_rebuild_main(app);
        return;
    }
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    persist(app, false);
    // 退出轻量模式也必须由主线程更新勾选：在后台线程直接调用会等待主线程死锁。
    let app_for_check = app.clone();
    let _ = app.run_on_main_thread(move || {
        set_tray_lightweight_checked(&app_for_check, false);
    });
    if app.get_webview_window(MAIN_LABEL).is_some() {
        focus_main(app);
        return;
    }
    rebuild_main_window(app, generation);
}

fn rebuild_main_window(app: &AppHandle, generation: u64) {
    // 重建放到后台线程，避免在主线程（事件回调/托盘点击）里 build 造成 WebView2 死锁。
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = REBUILD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if is_lightweight() || GENERATION.load(Ordering::Acquire) != generation {
            return;
        }
        if let Some(win) = handle.get_webview_window(MAIN_LABEL) {
            focus_main_window(&win);
            return;
        }
        match build_main_window(&handle) {
            Ok(win) => {
                if is_lightweight() || GENERATION.load(Ordering::Acquire) != generation {
                    // 轻量模式下不留窗口；若只是另一次显示请求改了代次，保留窗口并聚焦，
                    // 避免空注册表触发 ExitRequested 把应用带走。
                    if is_lightweight() {
                        let _ = win.destroy();
                        return;
                    }
                    focus_main_window(&win);
                    check_window_on_screen(&win);
                    return;
                }
                focus_main_window(&win);
                check_window_on_screen(&win);
                crate::tauri_log!("lightweight", "main window rebuilt");
            }
            Err(e) => {
                // 失败提交放到主线程执行：`set_tray_lightweight_checked` 会同步等待主线程任务，
                // 若在后台线程持有 TRANSITION_LOCK 调用它，而主线程正等该锁 → 互相死锁。
                // 进入临界区后再校验代次/模式，保证「判定 + 提交」仍原子。
                let handle_for_main = handle.clone();
                let error_text = e.to_string();
                if let Err(dispatch_err) = handle.run_on_main_thread(move || {
                    let _guard = TRANSITION_LOCK
                        .lock()
                        .unwrap_or_else(|err| err.into_inner());
                    if GENERATION.load(Ordering::Acquire) != generation || is_lightweight() {
                        return;
                    }
                    crate::tauri_log!("lightweight", "rebuild main window failed: {error_text}");
                    LIGHTWEIGHT.store(false, Ordering::Release);
                    persist(&handle_for_main, false);
                    set_tray_lightweight_checked(&handle_for_main, false);
                }) {
                    crate::tauri_log!(
                        "lightweight",
                        "dispatch rebuild failure failed: {dispatch_err}"
                    );
                }
            }
        }
    });
}

/// 重建后窗口若完全落在所有显示器之外（clash-verge-rev#6945），居中拉回可见区域。
fn check_window_on_screen(win: &tauri::WebviewWindow) {
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else {
        return;
    };
    let (x, y) = (pos.x as f64, pos.y as f64);
    let (w, h) = (size.width as f64, size.height as f64);
    let visible = match win.available_monitors() {
        Ok(monitors) => monitors.iter().any(|m| {
            let p = m.position();
            let s = m.size();
            x < p.x as f64 + s.width as f64
                && x + w > p.x as f64
                && y < p.y as f64 + s.height as f64
                && y + h > p.y as f64
        }),
        Err(_) => true,
    };
    if !visible {
        let _ = win.center();
    }
}

fn build_main_window(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_LABEL)
        .cloned()
        .ok_or_else(|| tauri::Error::Anyhow(anyhow::anyhow!("main window config missing")))?;
    let win = WebviewWindowBuilder::from_config(app, &config)?.build()?;
    #[cfg(target_os = "windows")]
    {
        let _ = win.set_decorations(false);
        crate::dnd::install(app, &win);
    }
    install_main_window_events(&win);
    Ok(win)
}

/// 主窗口系统事件：关闭一律拦截（真正的退出由前端选「退出启动器」走 command）。
pub fn install_main_window_events(win: &tauri::WebviewWindow) {
    let handle = win.app_handle().clone();
    let win = win.clone();
    win.clone().on_window_event(move |event| match event {
        tauri::WindowEvent::CloseRequested { api, .. } => {
            if is_exiting() {
                return;
            }
            api.prevent_close();
            CLOSE_PENDING.store(true, Ordering::Release);
            let _ = handle.emit("main-close-requested", ());
        }
        tauri::WindowEvent::DragDrop(drag) => match drag {
            tauri::DragDropEvent::Enter { .. } => {
                let _ = win.emit("file-drop-hover", true);
            }
            tauri::DragDropEvent::Leave => {
                let _ = win.emit("file-drop-hover", false);
            }
            tauri::DragDropEvent::Drop { paths, .. } => {
                let _ = win.emit("file-drop-hover", false);
                let _ = win.emit("file-drop", paths);
            }
            _ => {}
        },
        _ => {}
    });
}

fn focus_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(MAIN_LABEL) {
        focus_main_window(&win);
    }
}

fn focus_main_window(win: &tauri::WebviewWindow) {
    let _ = win.unminimize();
    let _ = win.show();
    let _ = win.set_focus();
}

/// 主窗口缺失时也能重新尝试创建（重建失败 / 托盘点击后的重试路径）。
fn show_or_rebuild_main(app: &AppHandle) {
    if app.get_webview_window(MAIN_LABEL).is_some() {
        focus_main(app);
        return;
    }
    if !tray_available() {
        return;
    }
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    rebuild_main_window(app, generation);
}

/// 托盘点击 / 二次启动 / 深链唤起共用的主窗口入口。
pub fn show_main_window(app: &AppHandle) {
    if is_lightweight() {
        exit_lightweight(app);
    } else {
        show_or_rebuild_main(app);
    }
}

/// 退出应用：放行关闭/退出事件，由回调进程结束并清理后端。
pub fn quit_app(app: &AppHandle) {
    {
        let _guard = TRANSITION_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        mark_exiting();
        GENERATION.fetch_add(1, Ordering::AcqRel);
        persist(app, false);
    }
    app.exit(0);
}

pub fn on_run_event(event: &RunEvent) {
    if let RunEvent::ExitRequested { api, .. } = event {
        if is_lightweight() && !is_exiting() {
            api.prevent_exit();
        }
    }
}

/// 托盘菜单点击分发：菜单 id 与 `tray.rs` 约定。
pub fn handle_tray_action(app: &AppHandle, id: &str) {
    match id {
        "tray-show" => show_main_window(app),
        "tray-lightweight" => toggle_lightweight(app),
        "tray-quit" => request_tray_quit(app),
        _ => {}
    }
}

fn request_tray_quit(app: &AppHandle) {
    if is_lightweight() {
        quit_app(app);
        return;
    }
    TRAY_QUIT_PENDING.store(true, Ordering::Release);
    if app.get_webview_window(MAIN_LABEL).is_some() {
        focus_main(app);
        let _ = app.emit("tray-quit-requested", ());
    } else {
        show_main_window(app);
    }
}

pub fn toggle_lightweight(app: &AppHandle) {
    if is_lightweight() {
        exit_lightweight(app);
    } else {
        enter_lightweight(app, true);
    }
}

pub fn set_tray_lightweight_checked(app: &AppHandle, checked: bool) {
    if let Some(item) = app.try_state::<crate::tray::TrayLightweightItem>() {
        let _ = item.0.set_checked(checked);
    }
}

#[tauri::command]
pub fn enter_lightweight_mode(app: AppHandle) {
    enter_lightweight(&app, true);
}

#[tauri::command]
pub fn exit_launcher(app: AppHandle) {
    quit_app(&app);
}

#[tauri::command]
pub fn lightweight_status() -> bool {
    is_lightweight()
}

/// 前端挂载后取走「监听器就绪前到达的关闭请求」。
#[tauri::command]
pub fn take_main_close_request() -> bool {
    CLOSE_PENDING.swap(false, Ordering::AcqRel)
}

/// 前端挂载后取走「监听器就绪前到达的托盘退出请求」。
#[tauri::command]
pub fn take_tray_quit_request() -> bool {
    TRAY_QUIT_PENDING.swap(false, Ordering::AcqRel)
}
