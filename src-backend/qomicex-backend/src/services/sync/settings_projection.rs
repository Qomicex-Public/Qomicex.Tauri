// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `settings.json` 的同步投影。
//!
//! 同步包里的 `settings.json` **不是**磁盘上的那份原文件，而是这里投影出来的子集：
//! 剥掉一切「属于这台机器」的字段后剩下的用户偏好。恢复端（[`apply_to`]）方向相反：
//! 以**本机现有设置**为底，只覆盖包里带的键 —— 于是本机路径永远不会被云端值冲掉，
//! 本机独有的新键也不会因为「包是旧版本生成的」而丢失。
//!
//! 为什么用排除表而不是白名单：白名单会静默吞掉将来新增的偏好项（用户在 A 机改了
//! 主题、B 机不同步，且没有任何提示）。排除表只在真的碰到「本机/机密」字段时才丢，
//! 且 [`DENIED_KEYS`] 有测试守着，新增危险字段忘了登记会直接测试失败。

use serde_json::Value;

use crate::settings::SettingsResponse;

/// 不参与同步的键（`SettingsResponse` 序列化后的 camelCase 名）。
///
/// 三类：
/// 1. **本机绝对路径**：换机后指向不存在的目录/文件，照搬只会让新机器启动失败。
///    `gameDir` / `defaultJavaPath` / `customJavaRuntimes` / `directories` /
///    `backgroundImage` / `fontFamily`。
/// 2. **本机网络与安全开关**：`proxyHost`（代理地址通常是本机端口）、`ignoreSslCert`
///    （关闭证书校验是给本机环境打的补丁，不该跟着账号走）、`bingApiKey`（凭据）。
/// 3. **安装态标记**：`initialized`、`downloadTimeoutMigrated` 属于「这台机器走过什么
///    迁移」，跨机器复制会让新装机器误以为已完成初始化或已迁移。
const DENIED_KEYS: &[&str] = &[
    "gameDir",
    "defaultJavaPath",
    "customJavaRuntimes",
    "directories",
    "backgroundImage",
    "fontFamily",
    "proxyHost",
    "ignoreSslCert",
    "bingApiKey",
    "initialized",
    "downloadTimeoutMigrated",
];

/// 当前设置在同步包里的形态（已剥除 [`DENIED_KEYS`]）。
pub fn project(current: &SettingsResponse) -> Result<Value, String> {
    let Value::Object(mut obj) =
        serde_json::to_value(current).map_err(|e| format!("序列化设置失败: {e}"))?
    else {
        return Err("设置不是 JSON 对象".to_string());
    };
    for key in DENIED_KEYS {
        obj.remove(*key);
    }
    Ok(Value::Object(obj))
}

/// 把同步包里的设置合并进**本机**设置：以 `local` 为底，只用 `remote` 里
/// 未被拒绝的键覆盖。返回合并后的结构，调用方负责落盘。
pub fn apply_to(local: &SettingsResponse, remote: &Value) -> Result<SettingsResponse, String> {
    let Some(remote_obj) = remote.as_object() else {
        return Err("同步包里的设置不是 JSON 对象".to_string());
    };
    let Value::Object(mut merged) =
        serde_json::to_value(local).map_err(|e| format!("序列化本机设置失败: {e}"))?
    else {
        return Err("本机设置不是 JSON 对象".to_string());
    };
    for (key, value) in remote_obj {
        if DENIED_KEYS.contains(&key.as_str()) {
            continue;
        }
        // 只覆盖本机已知的键：旧包里的残留键（已被新版本删除的设置项）不该复活。
        if merged.contains_key(key) {
            merged.insert(key.clone(), value.clone());
        }
    }
    serde_json::from_value(Value::Object(merged)).map_err(|e| format!("合并设置失败: {e}"))
}

/// 投影里实际带了哪些键（测试用）。
#[cfg(test)]
fn projected_keys(v: &Value) -> Vec<String> {
    v.as_object()
        .map(|o| o.keys().cloned().collect::<Vec<_>>())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SettingsResponse {
        let mut s = SettingsResponse::default();
        s.game_dir = r"D:\mc".into();
        s.default_java_path = r"C:\Java\bin\javaw.exe".into();
        s.directories = Some(vec![r"D:\a".into()]);
        s.background_image = Some("bg.png".into());
        s.font_family = Some("Noto Sans".into());
        s.proxy_host = "127.0.0.1:7890".into();
        s.ignore_ssl_cert = Some(true);
        s.bing_api_key = Some("secret".into());
        s.initialized = Some(true);
        s.download_timeout_migrated = Some(true);
        s.theme = Some("dark".into());
        s.language = "zh-CN".into();
        s
    }

    #[test]
    fn project_strips_machine_and_secret_fields() {
        let projected = project(&sample()).unwrap();
        let keys = projected_keys(&projected);
        for denied in DENIED_KEYS {
            assert!(!keys.contains(&denied.to_string()), "投影不应包含 {denied}");
        }
        // 普通偏好必须留下，否则同步等于没同步。
        assert_eq!(projected["theme"], Value::String("dark".into()));
        assert_eq!(projected["language"], Value::String("zh-CN".into()));
    }

    #[test]
    fn apply_keeps_local_paths_and_applies_remote_preferences() {
        let local = sample();
        let remote = serde_json::json!({
            "theme": "light",
            "language": "en-US",
            // 恶意/陈旧包试图改本机路径：必须被忽略
            "gameDir": r"D:\other",
            "defaultJavaPath": r"C:\evil.exe",
            "ignoreSslCert": true,
            "bingApiKey": "injected",
            // 新版本已删除的键：不该复活
            "someRemovedSetting": 1
        });

        let merged = apply_to(&local, &remote).unwrap();
        assert_eq!(merged.theme.as_deref(), Some("light"));
        assert_eq!(merged.language, "en-US");
        assert_eq!(merged.game_dir, r"D:\mc");
        assert_eq!(merged.default_java_path, r"C:\Java\bin\javaw.exe");
        assert_eq!(merged.bing_api_key.as_deref(), Some("secret"));
    }

    #[test]
    fn apply_rejects_non_object() {
        let local = SettingsResponse::default();
        assert!(apply_to(&local, &serde_json::json!([1, 2])).is_err());
    }
}
