// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android SAF `content://` 输出目标支持。
//!
//! `@tauri-apps/plugin-dialog` 的 `save()` 在 Android 返回 SAF 文档 URI，不是文件系统路径；
//! 后端写文件前需要经 `ContentResolver.openOutputStream` 落到用户选择的文档。

use std::path::Path;

/// 是否为 Android SAF 文档 URI。
pub(crate) fn is_content_uri(dest: &str) -> bool {
    dest.trim_start().starts_with("content://")
}

/// 将内存字节写入 Android `content://` 目标；先落临时文件再交给 Kotlin 流式复制。
pub(crate) async fn write_bytes_to_uri(dest: &str, bytes: &[u8]) -> Result<(), String> {
    let temp_dir = crate::settings::resolve_base_dir().join("temp");
    tokio::fs::create_dir_all(&temp_dir)
        .await
        .map_err(|error| format!("创建导出临时目录失败：{error}"))?;
    let temp_path = temp_dir.join(format!("android-uri-{}.tmp", uuid::Uuid::new_v4()));
    let result = match tokio::fs::write(&temp_path, bytes).await {
        Ok(()) => copy_file_to_uri(&temp_path, dest).await,
        Err(error) => Err(format!("写入导出临时文件失败：{error}")),
    };
    let _ = tokio::fs::remove_file(&temp_path).await;
    result
}

pub(crate) async fn copy_file_to_uri(source: &Path, dest: &str) -> Result<(), String> {
    let source = source.to_path_buf();
    let dest = dest.to_string();
    tokio::task::spawn_blocking(move || copy_file_to_uri_blocking(&source, &dest))
        .await
        .map_err(|error| format!("Android URI 写入任务失败：{error}"))?
}

#[cfg(target_os = "android")]
fn copy_file_to_uri_blocking(source: &Path, uri: &str) -> Result<(), String> {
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
    let class_name = env
        .new_string("com/tauri_app/qomicex_launcher/StorageAccess")
        .map_err(|error| format!("class name: {error}"))?;
    let class = env
        .call_method(
            &class_loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&class_name)],
        )
        .and_then(|value| value.l())
        .map_err(|error| format!("loadClass StorageAccess: {error}"))?;
    let uri_arg = env
        .new_string(uri)
        .map_err(|error| format!("uri argument: {error}"))?;
    let source_arg = env
        .new_string(source.to_string_lossy())
        .map_err(|error| format!("source argument: {error}"))?;
    let value = env
        .call_static_method(
            JClass::from(class),
            "copyToUri",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[
                JValue::Object(&app_context),
                JValue::Object(&uri_arg),
                JValue::Object(&source_arg),
            ],
        )
        .and_then(|value| value.l())
        .map_err(|error| format!("StorageAccess.copyToUri: {error}"))?;
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return Err("StorageAccess.copyToUri threw Java exception".to_string());
    }
    let text = jni::objects::JString::from(value);
    let text = env
        .get_string(&text)
        .map_err(|error| format!("StorageAccess.copyToUri string: {error}"))?;
    let message = String::from(text);
    if message.is_empty() {
        Ok(())
    } else {
        Err(message)
    }
}

#[cfg(not(target_os = "android"))]
fn copy_file_to_uri_blocking(_source: &Path, _uri: &str) -> Result<(), String> {
    Err("content:// 目标仅在 Android 平台支持".to_string())
}

#[cfg(test)]
mod tests {
    use super::is_content_uri;

    #[test]
    fn detects_content_uri() {
        assert!(is_content_uri(
            "content://com.android.externalstorage.documents/document/a"
        ));
        assert!(is_content_uri("  content://provider/doc"));
        assert!(!is_content_uri("/storage/emulated/0/logs.zip"));
        assert!(!is_content_uri("C:\\logs.zip"));
        assert!(!is_content_uri(""));
    }
}
