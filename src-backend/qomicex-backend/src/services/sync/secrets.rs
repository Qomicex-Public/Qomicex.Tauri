// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Provider 凭据：机器绑定加密，单独落盘（`data/sync-providers.dat`）。
//!
//! 与账号文件同一套 `crypt::encrypt_to_base64`（PBKDF2-HMAC-SHA256 + AES-256-GCM，
//! 密钥由本机机器码派生）。语义是「换机即不可用」——这是刻意的：凭据不该跟着
//! 同步包走到别的机器，用户在新机器重新填一次即可。
//!
//! 对外只给掩码（[`masked`]），明文永不进 HTTP 响应，也不进日志。

use std::collections::HashMap;

use serde::Serialize;

use super::paths;
use super::provider::Secret;

/// 磁盘格式：`{ providerId: Secret }`，整体加密成 Base64 文本。
type Store = HashMap<String, Secret>;

fn read_store() -> Store {
    let path = paths::secrets_path();
    if !path.exists() {
        return HashMap::new();
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        tracing::warn!("同步凭据文件读取失败");
        return HashMap::new();
    };
    let Ok(plain) = crate::services::crypt::decrypt_from_base64(text.trim()) else {
        // 换机/被篡改：机器码变了就解不开。不静默删文件（万一用户还能找回原机），
        // 只在使用时表现为「凭据需要重填」。
        tracing::warn!("同步凭据解密失败（换机或被篡改），该文件需要重新填写");
        return HashMap::new();
    };
    serde_json::from_slice::<Store>(&plain).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "同步凭据内容解析失败");
        HashMap::new()
    })
}

fn write_store(store: &Store) -> Result<(), String> {
    let path = paths::secrets_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建凭据目录失败: {e}"))?;
    }
    let plain = serde_json::to_vec(store).map_err(|e| format!("序列化凭据失败: {e}"))?;
    let encrypted = crate::services::crypt::encrypt_to_base64(&plain)
        .map_err(|e| format!("加密凭据失败: {e}"))?;
    let tmp = path.with_extension("dat.tmp");
    std::fs::write(&tmp, encrypted).map_err(|e| format!("写凭据失败: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("替换凭据文件失败: {e}")
    })
}

/// 读出某个 Provider 的明文凭据（仅内存内使用）。
pub fn get(provider_id: &str) -> Option<Secret> {
    read_store().remove(provider_id)
}

/// 写入/替换某个 Provider 的凭据。`Secret::is_empty()` 时改为删除。
pub fn set(provider_id: &str, secret: Secret) -> Result<(), String> {
    let mut store = read_store();
    if secret.is_empty() {
        store.remove(provider_id);
    } else {
        store.insert(provider_id.to_string(), secret);
    }
    write_store(&store)
}

pub fn remove(provider_id: &str) -> Result<(), String> {
    let mut store = read_store();
    if store.remove(provider_id).is_none() {
        return Ok(());
    }
    write_store(&store)
}

/// 是否已配置凭据（不暴露内容）。
pub fn has(provider_id: &str) -> bool {
    read_store().get(provider_id).is_some_and(|s| !s.is_empty())
}

/// 掩码显示：只给「有没有」和最后一个字符，够用户确认填的是哪份凭据。
///
/// 用户名不脱敏（用户需要看到自己填的是哪个账号）；密码/令牌只透出末位。
pub fn masked(provider_id: &str) -> Option<MaskedSecret> {
    let secret = get(provider_id)?;
    if secret.is_empty() {
        return None;
    }
    let tail = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().last().map(|c| c.to_string()).unwrap_or_default())
    };
    Some(MaskedSecret {
        user: secret
            .user
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        password_tail: tail(&secret.password),
        bearer_tail: tail(&secret.bearer),
    })
}

/// 前端可见的凭据摘要。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskedSecret {
    /// 用户名原文（便于用户确认是哪个账号）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// 密码末位；有密码但末位是空白时为空串。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password_tail: Option<String>,
    /// 令牌末位。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bearer_tail: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::services::error_report::tests::ENV_LOCK;
    use std::path::Path;

    struct HomeGuard {
        old: Option<std::ffi::OsString>,
    }

    impl Drop for HomeGuard {
        fn drop(&mut self) {
            match &self.old {
                Some(v) => std::env::set_var("QOMICEX_HOME", v),
                None => std::env::remove_var("QOMICEX_HOME"),
            }
        }
    }

    fn with_home<T>(home: &Path, f: impl FnOnce() -> T) -> T {
        let _guard = ENV_LOCK.lock().unwrap();
        let old = std::env::var_os("QOMICEX_HOME");
        std::env::set_var("QOMICEX_HOME", home);
        let _restore = HomeGuard { old };
        f()
    }

    fn temp_home(tag: &str) -> std::path::PathBuf {
        let home =
            std::env::temp_dir().join(format!("qmx-sync-secret-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    #[test]
    fn secrets_roundtrip_and_mask() {
        let home = temp_home("roundtrip");
        with_home(&home, || {
            let secret = Secret {
                user: Some("alice".into()),
                password: Some("s3cret".into()),
                bearer: None,
            };
            set("p1", secret.clone()).unwrap();
            assert!(has("p1"));
            let got = get("p1").unwrap();
            assert_eq!(got.user.as_deref(), Some("alice"));
            assert_eq!(got.password.as_deref(), Some("s3cret"));

            let masked = masked("p1").unwrap();
            assert_eq!(masked.user.as_deref(), Some("alice"));
            assert_eq!(masked.password_tail.as_deref(), Some("t"));
            // 掩码里绝不能出现完整密码
            let json = serde_json::to_string(&masked).unwrap();
            assert!(!json.contains("s3cret"));

            // 空凭据 = 删除
            set("p1", Secret::default()).unwrap();
            assert!(!has("p1"));
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn stored_file_is_not_plaintext() {
        let home = temp_home("encrypted");
        with_home(&home, || {
            set(
                "p2",
                Secret {
                    user: Some("bob".into()),
                    password: Some("topsecret".into()),
                    bearer: None,
                },
            )
            .unwrap();
            let raw = std::fs::read_to_string(paths::secrets_path()).unwrap();
            assert!(!raw.contains("topsecret"));
            assert!(!raw.contains("bob"));
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn remove_is_idempotent() {
        let home = temp_home("remove");
        with_home(&home, || {
            remove("missing").unwrap();
            set(
                "p3",
                Secret {
                    bearer: Some("tok".into()),
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(has("p3"));
            remove("p3").unwrap();
            assert!(!has("p3"));
            remove("p3").unwrap();
        });
        let _ = std::fs::remove_dir_all(&home);
    }
}
