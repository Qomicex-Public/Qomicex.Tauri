// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android 插件式渲染器发现（当前仅官方 MobileGlues APK）。
//!
//! Kotlin 侧 `RendererPlugins.queryJson` 按包名白名单查询并校验 APK 签名证书，
//! 通过后返回插件提供的库路径；这里只解析结果并复查路径。

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DetectedPlugin {
    pub id: String,
    pub version: String,
    pub lib_path: PathBuf,
}

impl DetectedPlugin {
    pub(crate) fn dir(&self) -> Option<&Path> {
        self.lib_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
    }
}

#[cfg(target_os = "android")]
pub(crate) fn detect() -> Option<DetectedPlugin> {
    match detect_android() {
        Ok(plugin) => plugin,
        Err(error) => {
            tracing::warn!(error = %error, "渲染器插件检测失败");
            None
        }
    }
}

#[cfg(not(target_os = "android"))]
pub(crate) fn detect() -> Option<DetectedPlugin> {
    None
}

#[cfg(target_os = "android")]
#[derive(serde::Deserialize)]
struct PluginPayload {
    id: String,
    version: String,
    #[serde(rename = "libPath")]
    lib_path: String,
}

#[cfg(target_os = "android")]
fn detect_android() -> Result<Option<DetectedPlugin>, String> {
    let json = query_plugins_json()?;
    if json.trim().is_empty() {
        return Ok(None);
    }
    let payload: PluginPayload =
        serde_json::from_str(&json).map_err(|error| format!("解析插件渲染器响应失败：{error}"))?;
    let lib_path = PathBuf::from(payload.lib_path.trim());
    if payload.id != crate::services::renderers::MOBILEGLUES_RENDERER {
        return Err(format!("未知插件渲染器 id：{}", payload.id));
    }
    if !lib_path.is_absolute() || !lib_path.is_file() {
        return Err(format!("插件渲染器库不可用：{}", lib_path.display()));
    }
    Ok(Some(DetectedPlugin {
        id: payload.id,
        version: payload.version,
        lib_path,
    }))
}

#[cfg(target_os = "android")]
fn query_plugins_json() -> Result<String, String> {
    use jni::objects::{JClass, JObject, JValue};
    use jni::JavaVM;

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
        .and_then(|value| value.l())
        .map_err(|error| format!("getClassLoader: {error}"))?;
    let name = env
        .new_string("com/tauri_app/qomicex_launcher/RendererPlugins")
        .map_err(|error| format!("class name: {error}"))?;
    let class = env
        .call_method(
            &class_loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )
        .and_then(|value| value.l())
        .map_err(|error| format!("loadClass RendererPlugins: {error}"))?;
    let class = JClass::from(class);
    let value = env
        .call_static_method(
            class,
            "queryJson",
            "(Landroid/content/Context;)Ljava/lang/String;",
            &[JValue::Object(&app_context)],
        )
        .and_then(|value| value.l())
        .map_err(|error| format!("RendererPlugins.queryJson: {error}"))?;
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return Err("RendererPlugins.queryJson threw Java exception".to_string());
    }
    let text = jni::objects::JString::from(value);
    let text = env
        .get_string(&text)
        .map_err(|error| format!("RendererPlugins.queryJson string: {error}"))?;
    Ok(String::from(text))
}
