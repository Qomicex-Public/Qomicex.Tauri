// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android 自更新：下载 APK 后经系统安装器安装，并维护待安装记录与桌面同格式。

use std::path::{Path, PathBuf};

const AUTO_INSTALL_FILE: &str = "update-auto-install.json";

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PendingUpdateInstall {
    version: String,
    package_path: String,
    signature: String,
    #[serde(default)]
    changelog: String,
    #[serde(default)]
    attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    channel: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct AutoInstallFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending: Option<PendingUpdateInstall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    abandoned_version: Option<String>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoInstallStateView {
    has_pending: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    abandoned_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pending: Option<PendingUpdateInstall>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoInstallTake {
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    install: Option<PendingUpdateInstall>,
}

fn updates_dir_of(data_dir: &str) -> Option<PathBuf> {
    let dir = data_dir.trim();
    if dir.is_empty() {
        return None;
    }
    Some(Path::new(dir).join("updates"))
}

fn auto_install_path(updates_dir: &Path) -> PathBuf {
    updates_dir.join(AUTO_INSTALL_FILE)
}

fn read_auto_install(updates_dir: &Path) -> AutoInstallFile {
    std::fs::read_to_string(auto_install_path(updates_dir))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn write_auto_install(updates_dir: &Path, state: &AutoInstallFile) -> Result<(), String> {
    let path = auto_install_path(updates_dir);
    if state.pending.is_none() && state.abandoned_version.is_none() {
        let _ = std::fs::remove_file(&path);
        return Ok(());
    }
    std::fs::create_dir_all(updates_dir).map_err(|e| format!("AUTO_INSTALL_DIR_FAILED: {e}"))?;
    let json = serde_json::to_vec_pretty(state).map_err(|e| format!("AUTO_INSTALL_ENCODE: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &json).map_err(|e| format!("AUTO_INSTALL_WRITE: {e}"))?;
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&path);
        if let Err(e) = std::fs::rename(&tmp, &path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("AUTO_INSTALL_REPLACE: {e}"));
        }
    }
    Ok(())
}

fn same_version(a: &str, b: &str) -> bool {
    let a = a.trim().trim_start_matches(['v', 'V']);
    let b = b.trim().trim_start_matches(['v', 'V']);
    !a.is_empty() && a == b
}

// 与 desktop updater.rs 的数值感知版本比较保持同口径：beta10 > beta9，跨列车不可比。
#[derive(PartialEq, Eq, Clone, Copy)]
enum Train {
    Release,
    Beta,
    Alpha,
    Dev,
    Unknown,
}

struct TrainVersion {
    major: u64,
    minor: u64,
    patch: u64,
    suffix1: u64,
    suffix2: u64,
    train: Train,
}

fn first_number_run(seg: &str) -> u64 {
    let mut digits = String::new();
    for c in seg.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else if !digits.is_empty() {
            break;
        }
    }
    digits.parse().unwrap_or(0)
}

fn parse_train_version(raw: &str) -> Option<TrainVersion> {
    let v = raw.trim().trim_start_matches('v');
    if v.is_empty() {
        return None;
    }
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    if !core
        .split('.')
        .all(|s| s.is_empty() || s.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let mut nums = core
        .split('.')
        .filter(|s| !s.is_empty())
        .map(first_number_run);
    let major = nums.next()?;
    let minor = nums.next().unwrap_or(0);
    let patch = nums.next().unwrap_or(0);
    let Some(pre) = pre else {
        return Some(TrainVersion {
            major,
            minor,
            patch,
            train: Train::Dev,
            suffix1: 0,
            suffix2: 0,
        });
    };
    let mut segs = pre.split('.');
    let lower = segs.next().unwrap_or("").to_ascii_lowercase();
    let (train, suffix1) = [
        ("release", Train::Release),
        ("beta", Train::Beta),
        ("alpha", Train::Alpha),
    ]
    .into_iter()
    .find_map(|(name, train)| {
        let rest = lower.strip_prefix(name)?;
        (rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_digit()))
            .then_some((train, first_number_run(rest)))
    })
    .unwrap_or((Train::Unknown, 0));
    let suffix2 = segs.next().map(first_number_run).unwrap_or(0);
    Some(TrainVersion {
        major,
        minor,
        patch,
        suffix1,
        suffix2,
        train,
    })
}

fn is_older_than(staged: &str, current: &str) -> bool {
    let (Some(staged), Some(current)) = (parse_train_version(staged), parse_train_version(current))
    else {
        return false;
    };
    if staged.train != current.train {
        return false;
    }
    (
        current.major,
        current.minor,
        current.patch,
        current.suffix1,
        current.suffix2,
    ) > (
        staged.major,
        staged.minor,
        staged.patch,
        staged.suffix1,
        staged.suffix2,
    )
}

fn stage_auto_install(
    data_dir: &str,
    package_path: &str,
    signature: &str,
    version: &str,
    changelog: Option<&str>,
    channel: Option<&str>,
) -> Result<(), String> {
    let updates_dir = updates_dir_of(data_dir).ok_or("AUTO_INSTALL_NO_DATA_DIR")?;
    if version.trim().is_empty() {
        return Err("AUTO_INSTALL_NO_VERSION".into());
    }
    if package_path.trim().is_empty() || !Path::new(package_path).is_file() {
        return Err("AUTO_INSTALL_PACKAGE_MISSING".into());
    }
    let state = AutoInstallFile {
        pending: Some(PendingUpdateInstall {
            version: version.trim().to_string(),
            package_path: package_path.to_string(),
            signature: signature.to_string(),
            changelog: changelog.unwrap_or("").to_string(),
            attempts: 0,
            channel: channel
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(str::to_string),
        }),
        abandoned_version: None,
    };
    write_auto_install(&updates_dir, &state)
}

fn auto_install_state(data_dir: &str) -> AutoInstallStateView {
    let Some(updates_dir) = updates_dir_of(data_dir) else {
        return AutoInstallStateView {
            has_pending: false,
            abandoned_version: None,
            pending: None,
        };
    };
    let mut state = read_auto_install(&updates_dir);
    let current = env!("CARGO_PKG_VERSION");
    let stale = state.pending.as_ref().is_some_and(|pending| {
        same_version(&pending.version, current)
            || is_older_than(&pending.version, current)
            || !Path::new(&pending.package_path).is_file()
    });
    if stale {
        state.pending = None;
        let _ = write_auto_install(&updates_dir, &state);
    }
    AutoInstallStateView {
        has_pending: state.pending.is_some(),
        abandoned_version: state.abandoned_version,
        pending: state.pending,
    }
}

fn clear_auto_install(data_dir: &str) {
    let Some(updates_dir) = updates_dir_of(data_dir) else {
        return;
    };
    if let Err(e) = write_auto_install(&updates_dir, &AutoInstallFile::default()) {
        log::warn!("[android-updater] clear auto install failed: {e}");
    }
}

#[tauri::command]
pub async fn install_android_update(package_path: String) -> Result<(), String> {
    let path = package_path.trim().to_string();
    if path.is_empty() || !Path::new(&path).is_file() {
        return Err("UPDATE_PACKAGE_NOT_FOUND".into());
    }
    tokio::task::spawn_blocking(move || bridge::launch_installer(&path))
        .await
        .map_err(|error| format!("android installer task: {error}"))?
}

#[tauri::command]
pub fn update_auto_install_state(data_dir: String) -> AutoInstallStateView {
    auto_install_state(&data_dir)
}

#[tauri::command]
pub fn stage_pending_update_install(
    data_dir: String,
    package_path: String,
    signature: String,
    version: String,
    changelog: Option<String>,
    channel: Option<String>,
) -> Result<(), String> {
    stage_auto_install(
        &data_dir,
        &package_path,
        &signature,
        &version,
        changelog.as_deref(),
        channel.as_deref(),
    )
}

#[tauri::command]
pub fn take_pending_update_install(_data_dir: String) -> AutoInstallTake {
    AutoInstallTake {
        status: "none".into(),
        version: None,
        install: None,
    }
}

#[tauri::command]
pub fn clear_pending_update_install(data_dir: String) {
    clear_auto_install(&data_dir);
}

#[tauri::command]
pub fn take_pending_update_notice(_data_dir: String) -> Option<serde_json::Value> {
    None
}

#[tauri::command]
pub fn take_pending_update_error(_data_dir: String) -> Option<serde_json::Value> {
    None
}

mod bridge {
    use jni::objects::{JClass, JObject, JValue};
    use jni::JavaVM;

    pub fn launch_installer(package_path: &str) -> Result<(), String> {
        let context = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(context.vm().cast()) }
            .map_err(|error| format!("JavaVM: {error}"))?;
        let mut env = vm
            .attach_current_thread()
            .map_err(|error| format!("attach thread: {error}"))?;
        let app_context = unsafe { JObject::from_raw(context.context().cast()) };
        let class_loader = env
            .call_method(
                &app_context,
                "getClassLoader",
                "()Ljava/lang/ClassLoader;",
                &[],
            )
            .and_then(|v| v.l())
            .map_err(|error| format!("getClassLoader: {error}"))?;
        let name = env
            .new_string("com/tauri_app/qomicex_launcher/UpdateInstaller")
            .map_err(|error| format!("class name: {error}"))?;
        let class = env
            .call_method(
                &class_loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&name)],
            )
            .and_then(|v| v.l())
            .map_err(|error| format!("loadClass UpdateInstaller: {error}"))?;
        let class = JClass::from(class);
        let path = env
            .new_string(package_path)
            .map_err(|error| format!("package path: {error}"))?;
        let result = env.call_static_method(
            class,
            "installApk",
            "(Landroid/content/Context;Ljava/lang/String;)Z",
            &[JValue::Object(&app_context), JValue::Object(&path)],
        );
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
            return Err("installApk threw Java exception".into());
        }
        let launched = result
            .and_then(|v| v.z())
            .map_err(|error| format!("installApk: {error}"))?;
        if launched {
            Ok(())
        } else {
            Err("ANDROID_INSTALLER_LAUNCH_FAILED".into())
        }
    }
}
