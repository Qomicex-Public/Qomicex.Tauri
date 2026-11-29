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

/// 串行化「读-改-写」。没有它时两个并发 `set` 会读到同一份快照，
/// 后完成的写入把前一次改动整份覆盖掉（凭据表现为「刚填的又没了」）。
///
/// 用 `std::sync::Mutex` 而不是 tokio 的：调用方都是同步路径（端点层里做的是
/// 短小的文件 IO），锁内不做 await。
static STORE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn store_guard() -> std::sync::MutexGuard<'static, ()> {
    STORE_LOCK.lock().unwrap_or_else(|p| p.into_inner())
}

/// 读失败的种类。区分「文件本来就不存在」与「存在但读/解不开」是关键：
/// 后者若被当成空表，一次 `set` 就会把用户的全部凭据覆盖成只剩新的一条。
enum ReadOutcome {
    Missing,
    Ok(Store),
    Broken(&'static str),
}

fn read_store_checked() -> ReadOutcome {
    let path = paths::secrets_path();
    if !path.exists() {
        return ReadOutcome::Missing;
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!(error = %e, "同步凭据文件读取失败");
            return ReadOutcome::Broken("凭据文件读取失败");
        }
    };
    let plain = match crate::services::crypt::decrypt_from_base64(text.trim()) {
        Ok(p) => p,
        Err(_) => {
            // 换机/被篡改：机器码变了就解不开。不静默删文件（万一用户还能找回原机）。
            tracing::warn!("同步凭据解密失败（换机或被篡改）");
            return ReadOutcome::Broken("凭据无法解密（可能换了机器）");
        }
    };
    match serde_json::from_slice::<Store>(&plain) {
        Ok(s) => ReadOutcome::Ok(s),
        Err(e) => {
            tracing::warn!(error = %e, "同步凭据内容解析失败");
            ReadOutcome::Broken("凭据内容损坏")
        }
    }
}

fn read_store() -> Store {
    match read_store_checked() {
        ReadOutcome::Ok(s) => s,
        ReadOutcome::Missing => HashMap::new(),
        // 只读路径（掩码展示）把损坏当成「没有」即可，写入路径另行拒绝。
        ReadOutcome::Broken(_) => HashMap::new(),
    }
}

fn write_store(store: &Store) -> Result<(), String> {
    let path = paths::secrets_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建凭据目录失败: {e}"))?;
    }
    let plain = serde_json::to_vec(store).map_err(|e| format!("序列化凭据失败: {e}"))?;
    let encrypted = crate::services::crypt::encrypt_to_base64(&plain)
        .map_err(|e| format!("加密凭据失败: {e}"))?;
    // 临时名带 pid：并发进程（例如用户开了两个启动器）不会共用同一个 .tmp。
    let tmp = path.with_extension(format!("dat.{}.tmp", std::process::id()));
    std::fs::write(&tmp, encrypted).map_err(|e| format!("写凭据失败: {e}"))?;
    // 凭据文件只给当前用户读：默认 umask 下可能是 0644，同机其它账户
    // 虽解不开密文，但没有理由让他们能读到。
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("设置凭据文件权限失败: {e}"));
        }
    }
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("替换凭据文件失败: {e}")
    })
}

/// 读-改-写：在锁内读最新内容、应用 `mutate`、再落盘。
///
/// 读到的文件损坏时**拒绝写入**：否则会把用户的全部凭据覆盖掉。
fn update_store<F>(mutate: F) -> Result<(), String>
where
    F: FnOnce(&mut Store),
{
    let _guard = store_guard();
    let mut store = match read_store_checked() {
        ReadOutcome::Ok(s) => s,
        ReadOutcome::Missing => HashMap::new(),
        ReadOutcome::Broken(reason) => {
            return Err(format!(
                "{reason}，为避免覆盖已有凭据已拒绝写入；请删除 data/sync-providers.dat 后重新填写"
            ))
        }
    };
    mutate(&mut store);
    write_store(&store)
}

/// 读出某个 Provider 的明文凭据（仅内存内使用）。
pub fn get(provider_id: &str) -> Option<Secret> {
    read_store().remove(provider_id)
}

/// 写入/替换某个 Provider 的凭据。`Secret::is_empty()` 时改为删除。
pub fn set(provider_id: &str, secret: Secret) -> Result<(), String> {
    update_store(|store| {
        if secret.is_empty() {
            store.remove(provider_id);
        } else {
            store.insert(provider_id.to_string(), secret);
        }
    })
}

pub fn remove(provider_id: &str) -> Result<(), String> {
    // 删除也要走 update_store：读损坏时同样拒绝，否则会把整份凭据抹成空。
    // 文件本来就不存在时无需写盘。
    if !paths::secrets_path().exists() {
        return Ok(());
    }
    update_store(|store| {
        store.remove(provider_id);
    })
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

    /// 凭据文件不能被同机其它账户读到。
    #[cfg(unix)]
    #[test]
    fn stored_file_is_owner_readable_only() {
        use std::os::unix::fs::PermissionsExt;
        let home = temp_home("perms");
        with_home(&home, || {
            set(
                "p4",
                Secret {
                    user: Some("u".into()),
                    password: Some("p".into()),
                    bearer: None,
                },
            )
            .unwrap();
            let mode = std::fs::metadata(paths::secrets_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "凭据文件权限应为 0600，实际 {mode:o}");
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    /// 凭据文件损坏时必须拒绝写入，否则会把用户全部凭据覆盖成一条。
    #[test]
    fn broken_store_refuses_write() {
        let home = temp_home("broken");
        with_home(&home, || {
            // 先正常写一条，再把文件内容破坏成解不开的密文。
            set(
                "keep",
                Secret {
                    user: Some("u".into()),
                    password: Some("p".into()),
                    bearer: None,
                },
            )
            .unwrap();
            std::fs::write(paths::secrets_path(), b"not-a-valid-ciphertext").unwrap();

            let err = set(
                "new",
                Secret {
                    user: Some("x".into()),
                    password: Some("y".into()),
                    bearer: None,
                },
            )
            .expect_err("损坏时不得覆盖写入");
            assert!(err.contains("拒绝写入"), "实际：{err}");
            // 原文件内容必须原样保留，给用户人工恢复的机会。
            assert_eq!(
                std::fs::read(paths::secrets_path()).unwrap(),
                b"not-a-valid-ciphertext"
            );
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
