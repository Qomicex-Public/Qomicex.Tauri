// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! WebKit 渲染兼容回退（issue #451）。
//!
//! WebKitGTK 的 DMABUF 合成器在多种 Linux 环境（NVIDIA、Intel/Mesa、虚拟机、WSL）上
//! 申请 GBM 缓冲失败：窗口白屏，但页面 JS 照常执行、后端健康检查也正常，因此**无法从
//! 应用内部检测**，也没有可用于预先判定的机器特征（上游 webkit#180739 仍未修）。
//! 环境变量只在 WebKit 初始化时读取一次——必须在创建 webview 前调用
//! [`apply_compat_env`]。Linux 默认禁用该渲染器，用户显式设置该变量时不插手。

use std::sync::atomic::{AtomicBool, Ordering};

/// 兼容模式是否由本进程启用（自动回退或 `--compat`）。前端据此提示用户。
static COMPAT_ACTIVE: AtomicBool = AtomicBool::new(false);

/// 用户显式设置 `WEBKIT_DISABLE_DMABUF_RENDERER`（无论 0 还是 1）时不自动回退。
#[cfg(any(target_os = "linux", test))]
fn should_disable_dmabuf(env: impl Fn(&str) -> Option<String>) -> bool {
    env("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
}

fn has_compat_flag<I: IntoIterator<Item = String>>(args: I) -> bool {
    args.into_iter().any(|a| a == "--compat")
}

/// 采集判定所需的环境事实，一行落日志。白屏类问题只能靠用户机器上的这些事实定位：
/// 同一路径在不同 GPU / 虚拟机 / 正常 Mesa 机器上表现不同，而应用内部看不到。
#[cfg(target_os = "linux")]
fn log_probe() {
    fn read_trim(path: &str) -> String {
        std::fs::read_to_string(path)
            .map(|s| s.trim().replace('\n', " "))
            .unwrap_or_default()
    }
    let dmi = ["sys_vendor", "product_name", "board_vendor"]
        .iter()
        .map(|k| format!("{k}={}", read_trim(&format!("/sys/class/dmi/id/{k}"))))
        .collect::<Vec<_>>()
        .join(" ");
    let render_nodes = std::fs::read_dir("/dev/dri")
        .map(|dir| {
            dir.flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("renderD"))
                .count()
        })
        .unwrap_or(0);
    let mut drivers: Vec<String> = std::fs::read_dir("/sys/class/drm")
        .map(|dir| {
            dir.flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("card"))
                .filter_map(|e| std::fs::read_to_string(e.path().join("device/uevent")).ok())
                .filter_map(|uevent| {
                    uevent
                        .lines()
                        .find_map(|l| l.strip_prefix("DRIVER=").map(str::to_string))
                })
                .collect()
        })
        .unwrap_or_default();
    drivers.sort();
    drivers.dedup();
    tauri_log!(
        "webkit",
        "probe: nvidia={} nvidia_proc={} dmi[{dmi}] render_nodes={render_nodes} drm_drivers=[{}] session={} gdk_backend={} user_env={:?}",
        std::path::Path::new("/sys/module/nvidia").exists(),
        std::path::Path::new("/proc/driver/nvidia/version").exists(),
        drivers.join(","),
        std::env::var("XDG_SESSION_TYPE").unwrap_or_default(),
        std::env::var("GDK_BACKEND").unwrap_or_default(),
        std::env::var("WEBKIT_DISABLE_DMABUF_RENDERER").ok(),
    );
}

#[cfg(target_os = "linux")]
fn enable(reason: &str) {
    std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    COMPAT_ACTIVE.store(true, Ordering::Relaxed);
    tauri_log!(
        "webkit",
        "{reason}，已禁用 DMABUF 渲染器（WEBKIT_DISABLE_DMABUF_RENDERER=1）"
    );
}

pub fn apply_compat_env() {
    let compat_flag = has_compat_flag(std::env::args());
    #[cfg(not(target_os = "linux"))]
    {
        if compat_flag {
            tauri_log!("webkit", "--compat 仅在 Linux 生效，已忽略");
        }
    }
    #[cfg(target_os = "linux")]
    {
        if compat_flag {
            enable("--compat 指定");
            return;
        }
        log_probe();
        if should_disable_dmabuf(|k| std::env::var(k).ok()) {
            enable("Linux 默认禁用 DMABUF 渲染器");
        } else {
            tauri_log!(
                "webkit",
                "probe: 用户已显式设置 WEBKIT_DISABLE_DMABUF_RENDERER，尊重"
            );
        }
    }
}

#[tauri::command]
pub fn webkit_compat_active() -> bool {
    COMPAT_ACTIVE.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn compat_flag_matches_only_exact_argument() {
        assert!(has_compat_flag(args(&["--compat"])));
        assert!(has_compat_flag(args(&["--debug", "9223", "--compat"])));
        assert!(!has_compat_flag(args(&["--debug", "9223"])));
        assert!(!has_compat_flag(args(&["--compat-mode"])));
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn dmabuf_disabled_unless_user_set_the_variable() {
        assert!(should_disable_dmabuf(no_env));
        for value in ["0", "1", ""] {
            let env = |_: &str| Some(value.to_string());
            assert!(!should_disable_dmabuf(env), "用户设置 {value:?} 时不应覆盖");
        }
    }
}
