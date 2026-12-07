// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! WebKit 渲染兼容回退（issue #451）。
//!
//! WebKitGTK 的 DMABUF 合成器在 NVIDIA 驱动上申请 GBM 缓冲失败：窗口白屏，但页面
//! JS 照常执行、后端健康检查也正常，因此**无法从应用内部检测**。禁用该渲染器是生态
//! 通行做法，且环境变量只在 WebKit 初始化时读取一次——必须在创建 webview 前调用
//! [`apply_compat_env`]。用户显式设置过渲染相关变量时不插手。

use std::sync::atomic::{AtomicBool, Ordering};

/// 兼容模式是否由本进程启用（自动回退或 `--compat`）。前端据此提示用户。
static COMPAT_ACTIVE: AtomicBool = AtomicBool::new(false);

/// 显式接管渲染后端/选卡的环境变量：出现任意一个就不自动回退，交给用户。
#[cfg(any(target_os = "linux", test))]
const RENDER_ENV_OVERRIDES: [&str; 6] = [
    "WEBKIT_DISABLE_DMABUF_RENDERER",
    "LIBGL_ALWAYS_SOFTWARE",
    "DRI_PRIME",
    "__NV_PRIME_RENDER_OFFLOAD",
    "__GLX_VENDOR_LIBRARY_NAME",
    "MESA_LOADER_DRIVER_OVERRIDE",
];

#[cfg(any(target_os = "linux", test))]
fn should_disable_dmabuf(has_nvidia: bool, env: impl Fn(&str) -> Option<String>) -> bool {
    has_nvidia && RENDER_ENV_OVERRIDES.iter().all(|k| env(k).is_none())
}

fn has_compat_flag<I: IntoIterator<Item = String>>(args: I) -> bool {
    args.into_iter().any(|a| a == "--compat")
}

/// 采集判定所需的环境事实，一行落日志。白屏类问题只能靠用户机器上的这些事实定位：
/// 同一路径在 NVIDIA、无 GPU、虚拟机、正常 Mesa 机器上表现不同，而应用内部看不到。
#[cfg(target_os = "linux")]
fn log_probe(has_nvidia: bool) {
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
    let overrides: Vec<String> = RENDER_ENV_OVERRIDES
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| format!("{k}={v}")))
        .collect();
    tauri_log!(
        "webkit",
        "probe: nvidia={has_nvidia} nvidia_proc={} dmi[{dmi}] render_nodes={render_nodes} drm_drivers=[{}] session={} gdk_backend={} overrides=[{}]",
        std::path::Path::new("/proc/driver/nvidia/version").exists(),
        drivers.join(","),
        std::env::var("XDG_SESSION_TYPE").unwrap_or_default(),
        std::env::var("GDK_BACKEND").unwrap_or_default(),
        overrides.join(","),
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
        let has_nvidia = std::path::Path::new("/sys/module/nvidia").exists();
        log_probe(has_nvidia);
        if should_disable_dmabuf(has_nvidia, |k| std::env::var(k).ok()) {
            enable("检测到 NVIDIA 内核模块");
        } else {
            tauri_log!("webkit", "probe: 判定不回退");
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
    fn dmabuf_auto_disabled_only_without_render_overrides() {
        assert!(should_disable_dmabuf(true, no_env));
        assert!(!should_disable_dmabuf(false, no_env));
        for key in RENDER_ENV_OVERRIDES {
            let env = |k: &str| (k == key).then(|| "0".to_string());
            assert!(
                !should_disable_dmabuf(true, env),
                "{key} 被显式设置时不应回退"
            );
        }
    }
}
