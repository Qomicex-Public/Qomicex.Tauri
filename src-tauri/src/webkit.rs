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

#[cfg(target_os = "linux")]
const DMABUF_ENV: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

/// 用户显式设置过该变量（存在即尊重，`0` / `1` 都不覆盖）。
#[cfg(any(target_os = "linux", test))]
fn should_disable_dmabuf(user_env_present: bool) -> bool {
    !user_env_present
}

/// 值为 `0` 表示「明确要求 GPU 合成」。WebKitGTK 按变量**存在**判定禁用，所以必须真把
/// 变量撤掉，否则这个恢复命令不生效。
#[cfg(any(target_os = "linux", test))]
fn is_gpu_opt_out(value: &std::ffi::OsStr) -> bool {
    value == std::ffi::OsStr::new("0")
}

fn has_compat_flag<I: IntoIterator<Item = String>>(args: I) -> bool {
    args.into_iter().any(|a| a == "--compat")
}

/// 虚拟化厂商关键词。命中说明多半是虚拟机（DMABUF 常见不可用）；probe 只落这个类别，
/// 不落具体厂商/型号字符串——日志可能被导出上传，不应成为可读的硬件指纹。
#[cfg(any(target_os = "linux", test))]
const VM_VENDOR_HINTS: [&str; 9] = [
    "qemu",
    "kvm",
    "vmware",
    "innotek",
    "virtualbox",
    "bochs",
    "hyper-v",
    "xen",
    "parallels",
];

#[cfg(any(target_os = "linux", test))]
fn vm_class(dmi: &str) -> &'static str {
    let lower = dmi.to_lowercase();
    if lower.contains("virtualbox") || lower.contains("innotek") {
        "virtualbox"
    } else if lower.contains("vmware") {
        "vmware"
    } else if lower.contains("hyper-v") || lower.contains("virtual machine") {
        "hyper-v"
    } else if lower.contains("qemu") || lower.contains("kvm") {
        "kvm"
    } else if VM_VENDOR_HINTS.iter().any(|k| lower.contains(k)) {
        "vm"
    } else {
        "none"
    }
}

/// 采集判定所需的环境事实，一行落日志。白屏类问题只能靠用户机器上的这些事实定位：
/// 同一路径在不同 GPU / 虚拟机 / 正常 Mesa 机器上表现不同，而应用内部看不到。
#[cfg(target_os = "linux")]
fn log_probe() {
    fn read_trim(path: &str) -> String {
        std::fs::read_to_string(path)
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    }
    let dmi = ["sys_vendor", "product_name", "board_vendor"]
        .iter()
        .map(|k| read_trim(&format!("/sys/class/dmi/id/{k}")))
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
        "probe: nvidia={} nvidia_proc={} vm={} render_nodes={render_nodes} drm_drivers=[{}] session={} gdk_backend={} user_env={:?}",
        std::path::Path::new("/sys/module/nvidia").exists(),
        std::path::Path::new("/proc/driver/nvidia/version").exists(),
        vm_class(&dmi),
        drivers.join(","),
        std::env::var("XDG_SESSION_TYPE").unwrap_or_default(),
        std::env::var("GDK_BACKEND").unwrap_or_default(),
        std::env::var(DMABUF_ENV).ok(),
    );
}

#[cfg(target_os = "linux")]
fn enable(reason: &str) {
    std::env::set_var(DMABUF_ENV, "1");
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
        // --compat 也要留 probe：白屏用户每次都会带这个参数启动。
        log_probe();
        if compat_flag {
            enable("--compat 指定");
            return;
        }
        let user_value = std::env::var_os(DMABUF_ENV);
        if should_disable_dmabuf(user_value.is_some()) {
            enable("Linux 默认禁用 DMABUF 渲染器");
        } else if user_value.as_deref().is_some_and(is_gpu_opt_out) {
            std::env::remove_var(DMABUF_ENV);
            tauri_log!(
                "webkit",
                "用户设置 WEBKIT_DISABLE_DMABUF_RENDERER=0，已撤销该变量以恢复 GPU 合成"
            );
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

    #[test]
    fn dmabuf_disabled_unless_user_set_the_variable() {
        assert!(should_disable_dmabuf(false));
        assert!(!should_disable_dmabuf(true));
    }

    #[test]
    fn gpu_opt_out_only_for_zero() {
        use std::ffi::OsStr;
        assert!(is_gpu_opt_out(OsStr::new("0")));
        for value in ["1", "", "00", "false"] {
            assert!(!is_gpu_opt_out(OsStr::new(value)), "{value:?}");
        }
    }

    #[test]
    fn vm_class_recognises_hypervisor_vendors() {
        assert_eq!(vm_class("VMware, Inc. VMware20,1"), "vmware");
        assert_eq!(vm_class("innotek GmbH VirtualBox"), "virtualbox");
        assert_eq!(vm_class("QEMU Standard PC (Q35 + ICH9, 2009)"), "kvm");
        assert_eq!(vm_class("Microsoft Corporation Virtual Machine"), "hyper-v");
        assert_eq!(vm_class("Xen HVM domU"), "vm");
        assert_eq!(vm_class("ASUSTeK COMPUTER INC. PRIME B650"), "none");
        assert_eq!(vm_class(""), "none");
    }
}
