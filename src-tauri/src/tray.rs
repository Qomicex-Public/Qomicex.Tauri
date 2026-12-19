// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 系统托盘：左键恢复主窗口，右键菜单打开主窗口 / 轻量模式开关 / 退出启动器。

use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::lightweight;

const TRAY_ID: &str = "qomicex-tray";

/// 托盘菜单里「轻量模式」勾选项，供 lightweight 模块切换勾选态。
pub struct TrayLightweightItem(pub CheckMenuItem<tauri::Wry>);

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "tray-show", "打开主窗口", true, None::<&str>)?;
    let light = CheckMenuItem::with_id(
        app,
        "tray-lightweight",
        "轻量模式",
        true,
        lightweight::is_lightweight(),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "tray-quit", "退出", true, None::<&str>)?;
    app.manage(TrayLightweightItem(light.clone()));
    let menu = Menu::with_items(app, &[&open, &light, &quit])?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("Qomicex Launcher")
        .on_menu_event(|app, event| {
            lightweight::handle_tray_action(app, event.id().as_ref());
        })
        .on_tray_icon_event(|tray, event| match event {
            // Windows 默认左键点击托盘只弹菜单；这里左键直接恢复主窗口。
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => lightweight::handle_tray_action(tray.app_handle(), "tray-show"),
            TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => lightweight::handle_tray_action(tray.app_handle(), "tray-show"),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    lightweight::set_tray_available(true);
    Ok(())
}
