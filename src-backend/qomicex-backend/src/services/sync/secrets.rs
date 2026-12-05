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

/// 解密结果缓存。
///
/// `to_view` 遍历 N 个 provider 时，每个都读同一个文件、跑同一个 100k 轮 PBKDF2
/// —— `PUT /sync/config` 因此要 N 次 KDF，同步阻塞在 tokio worker 上，勾选一个
/// 存档开关要等这串解密跑完才有反应。缓存后 N 次降为 1 次。
///
/// 按文件 `mtime + len` 失效：外部改动（另一个进程、或用户手工改）会让指纹变化，
/// 缓存自然作废；写入路径（`write_store`）在锁内落盘后主动清空。
static CACHE: std::sync::Mutex<Option<(std::time::SystemTime, u64, Store)>> =
    std::sync::Mutex::new(None);

fn cache_guard() -> std::sync::MutexGuard<'static, Option<(std::time::SystemTime, u64, Store)>> {
    CACHE.lock().unwrap_or_else(|p| p.into_inner())
}

/// 文件指纹：改动时间 + 长度。读不到时返回 `None`（不缓存）。
fn file_fingerprint(path: &std::path::Path) -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn invalidate_cache() {
    *cache_guard() = None;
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
    let Some(fingerprint) = file_fingerprint(&path) else {
        return ReadOutcome::Missing;
    };
    // 命中缓存直接返回克隆：省掉读盘 + 100k 轮 KDF。
    if let Some((mtime, len, store)) = cache_guard().as_ref() {
        if (*mtime, *len) == fingerprint {
            return ReadOutcome::Ok(store.clone());
        }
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
        Ok(s) => {
            *cache_guard() = Some((fingerprint.0, fingerprint.1, s.clone()));
            ReadOutcome::Ok(s)
        }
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
    // 凭据文件只给当前用户读：默认 umask 下可能是 0644，同机其它账户
    // 虽解不开密文，但没有理由让他们能读到。
    //
    // 权限必须在**创建时**就带上：先 `fs::write` 再 `set_permissions` 会留一个
    // 窗口，期间文件按 umask 的权限可见。`sync_all` 保证 rename 之前内容已落盘，
    // 否则断电可能留下零长度凭据。
    {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp).map_err(|e| format!("写凭据失败: {e}"))?;
        if let Err(e) = file.write_all(encrypted.as_bytes()) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("写凭据失败: {e}"));
        }
        if let Err(e) = file.sync_all() {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("写凭据失败: {e}"));
        }
    }
    // 仍显式设一次：覆盖可能遗留的同名临时文件（权限随旧文件）。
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
    })?;
    // 落盘后清缓存：mtime 精度可能不足以区分同一秒内的两次写入，靠指纹容易读到旧值。
    invalidate_cache();
    Ok(())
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

/// 按字段合并写入：只覆盖调用方**明确提供**的字段，未提供的保留原值。
///
/// 这是编辑场景的正确语义：用户只填新密码时不能丢掉已存用户名，也不该为了
/// 保留用户名而把密码明文回传给前端再送回来。合并在锁内完成，避免
/// 「读到旧值 → 另一个请求写入 → 覆盖」的丢失更新。
pub struct SecretPatch {
    pub user: Option<String>,
    pub password: Option<String>,
    pub bearer: Option<String>,
}

pub fn merge_set(provider_id: &str, patch: SecretPatch) -> Result<(), String> {
    update_store(|store| {
        let existing = store.get(provider_id).cloned().unwrap_or_default();
        let pick = |new: Option<String>, old: Option<String>| new.filter(|v| !v.is_empty()).or(old);
        let merged = Secret {
            user: pick(patch.user, existing.user),
            password: pick(patch.password, existing.password),
            bearer: pick(patch.bearer, existing.bearer),
        };
        if merged.is_empty() {
            store.remove(provider_id);
        } else {
            store.insert(provider_id.to_string(), merged);
        }
    })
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

/// 凭据状态：只回答「有没有」会分不清「本来就没有」与「有但读不出来」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretState {
    /// 没有该 provider 的记录。
    Missing,
    /// 有记录且能解开。
    Present,
    /// 有记录但解不开（换机/损坏）。
    Unreadable,
}

/// 查询凭据状态。
pub fn state(provider_id: &str) -> SecretState {
    match read_store_checked() {
        ReadOutcome::Missing => SecretState::Missing,
        ReadOutcome::Broken(_) => {
            // 整个文件都解不开，任何 id 都读不出来。
            if paths::secrets_path().exists() {
                SecretState::Unreadable
            } else {
                SecretState::Missing
            }
        }
        ReadOutcome::Ok(store) => match store.get(provider_id) {
            None => SecretState::Missing,
            Some(s) if s.is_empty() => SecretState::Missing,
            Some(_) => SecretState::Present,
        },
    }
}

/// 凭据视图：一次解密同时得到「有没有」与掩码。
///
/// `to_view` 早先分别调两个入口（一个查存在性、一个取掩码），每次都读盘 + 跑一遍
/// 100k 轮 PBKDF2。N 个 provider 的 `PUT /sync/config` 因此要 2N 次 KDF，全部同步
/// 阻塞在 tokio worker 上 —— 勾选一个存档开关要等这串解密跑完才有反应。
pub fn view(provider_id: &str) -> (bool, Option<MaskedSecret>) {
    let Some(secret) = get(provider_id) else {
        return (false, None);
    };
    if secret.is_empty() {
        return (false, None);
    }
    (true, Some(mask(&secret)))
}

/// 掩码显示：只给「有没有」和最后一个字符，够用户确认填的是哪份凭据。
///
/// 用户名不脱敏（用户需要看到自己填的是哪个账号）；密码/令牌只透出末位。
fn mask(secret: &Secret) -> MaskedSecret {
    let tail = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().last().map(|c| c.to_string()).unwrap_or_default())
    };
    MaskedSecret {
        user: secret
            .user
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        password_tail: tail(&secret.password),
        bearer_tail: tail(&secret.bearer),
    }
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

/// 待清理的 provider id 文件（`data/sync-purge-pending.json`）。
///
/// 删除目标时若凭据文件损坏（换机）就读不回来，`remove` 会失败。只回错误
/// 会让用户「删不掉」；只吞掉又会留下解不开的凭据。折中是先把 id 记在这里，
/// 之后任何一次成功写入或启动清理都能把它清完。
fn pending_path() -> std::path::PathBuf {
    paths::secrets_path().with_file_name("sync-purge-pending.json")
}

fn read_pending() -> Vec<String> {
    std::fs::read_to_string(pending_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .unwrap_or_default()
}

fn write_pending(ids: &[String]) -> Result<(), String> {
    let path = pending_path();
    if ids.is_empty() {
        match std::fs::remove_file(&path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("删除待清理清单失败: {e}")),
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    let json = serde_json::to_vec(ids).map_err(|e| format!("序列化待清理清单失败: {e}"))?;
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, json).map_err(|e| format!("写待清理清单失败: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("替换待清理清单失败: {e}")
    })
}

/// 登记一个待清理的 provider id（幂等）。
pub fn mark_pending(provider_id: &str) -> Result<(), String> {
    let _guard = store_guard();
    let mut ids = read_pending();
    if ids.iter().any(|x| x == provider_id) {
        return Ok(());
    }
    ids.push(provider_id.to_string());
    write_pending(&ids)
}

/// 销账。
pub fn clear_pending(provider_id: &str) -> Result<(), String> {
    let _guard = store_guard();
    let mut ids = read_pending();
    let before = ids.len();
    ids.retain(|x| x != provider_id);
    if ids.len() == before {
        return Ok(());
    }
    write_pending(&ids)
}

/// 重试所有待清理项。返回仍失败的数量。
///
/// 由启动流程调用：用户删了目标但当时清理失败时，本次启动会把它补完。
pub fn purge_pending() -> usize {
    let pending = {
        let _guard = store_guard();
        read_pending()
    };
    let mut still_failing = 0usize;
    for id in pending {
        let secret_done = remove(&id).is_ok();
        let baseline_done =
            crate::services::sync::baseline::update(|state| state.forget_provider(&id)).is_ok();
        if secret_done && baseline_done {
            let _ = clear_pending(&id);
        } else {
            still_failing += 1;
        }
    }
    still_failing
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
            assert!(view("p1").0);
            let got = get("p1").unwrap();
            assert_eq!(got.user.as_deref(), Some("alice"));
            assert_eq!(got.password.as_deref(), Some("s3cret"));

            let masked = view("p1").1.unwrap();
            assert_eq!(masked.user.as_deref(), Some("alice"));
            assert_eq!(masked.password_tail.as_deref(), Some("t"));
            // 掩码里绝不能出现完整密码
            let json = serde_json::to_string(&masked).unwrap();
            assert!(!json.contains("s3cret"));

            // 空凭据 = 删除
            set("p1", Secret::default()).unwrap();
            assert!(!view("p1").0);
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

    /// 写入后缓存必须失效：否则 `view()` 会一直返回旧凭据。
    ///
    /// 缓存按 `mtime + len` 失效，但同一秒内的两次写入 mtime 可能相同、长度也可能
    /// 恰好一致，所以写入路径必须主动清空。
    #[test]
    fn write_invalidates_cache() {
        let home = temp_home("cache");
        with_home(&home, || {
            set(
                "p1",
                Secret {
                    user: Some("alice".into()),
                    password: Some("first".into()),
                    bearer: None,
                },
            )
            .unwrap();
            let (has, masked) = view("p1");
            assert!(has);
            assert_eq!(masked.unwrap().user.as_deref(), Some("alice"));

            set(
                "p1",
                Secret {
                    user: Some("bob".into()),
                    password: Some("second".into()),
                    bearer: None,
                },
            )
            .unwrap();
            let (has, masked) = view("p1");
            assert!(has);
            assert_eq!(
                masked.unwrap().user.as_deref(),
                Some("bob"),
                "写入后必须读到新值，不能命中旧缓存"
            );
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    /// 缓存跨 provider 复用：N 个 provider 只解密一次。
    #[test]
    fn cache_serves_multiple_providers_from_one_decrypt() {
        let home = temp_home("multicache");
        with_home(&home, || {
            for id in ["p1", "p2", "p3"] {
                set(
                    id,
                    Secret {
                        user: Some(format!("user-{id}")),
                        password: Some("pw".into()),
                        bearer: None,
                    },
                )
                .unwrap();
            }
            // 连续读三个 provider：后两次必须命中缓存（结果一致即可，
            // 命中与否由 `read_store_checked` 的指纹比对保证）。
            for id in ["p1", "p2", "p3"] {
                let (has, masked) = view(id);
                assert!(has, "{id} 应有凭据");
                assert_eq!(masked.unwrap().user, Some(format!("user-{id}")));
            }
            // 未记录的 provider 走同一条缓存路径。
            let (has, masked) = view("nope");
            assert!(!has);
            assert!(masked.is_none());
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
            assert!(view("p3").0);
            remove("p3").unwrap();
            assert!(!view("p3").0);
            remove("p3").unwrap();
        });
        let _ = std::fs::remove_dir_all(&home);
    }
}
