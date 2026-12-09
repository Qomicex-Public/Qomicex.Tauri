// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 账号持久化服务（对应源 Services/AccountService.cs + Services/CryptHelper.cs）。
//!
//! ⚠️ 范围说明：源 `AccountService.cs` 的全部公开成员都是**账号存储的 CRUD 与默认账号
//! 管理**（登录/刷新/皮肤头像逻辑其实在 `Endpoints/AuthEndpoints.cs`，不在本文件，
//! 属后端路由层，非本次移植范围）。本文件逐字对应源 AccountService 的公开成员。
//! 源方法经 `qomicex_core::GameCore` 的 auth 提供方的调用路径本文件全部不涉及——
//! 源 AccountService 完全不引用 GameCore，仅借助 CryptHelper 对 accounts.dat 加解密。
//!
//! 持久化：写 `{BaseDir}/data/accounts.dat`，内容是 `services::crypt` 加密后的 Base64 文本
//! （与 CSAOT-legacy 的 `CryptHelper.EncryptToBase64` + `ProtectData` 同格式）。
//! 早期 Rust 版本存的是明文 `accounts.json`，读取时自动迁移并删除明文文件。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::error::{ApiError, ApiResult};
use crate::services::region;
use crate::settings::resolve_base_dir;

/// 新增账户是否要求账户库里已有 Microsoft 账户（ADR-117）。
///
/// 2026-11-29 起关闭（issue #413 一并开放离线登录）：风险期已过，恢复「未登录正版
/// 也能直接新增离线账户」。再遇合规风险时改回 `true`；
/// `account_creation_blocked` 的判定与测试保持不变，前端会退化为后端 403 提示。
const REQUIRE_OFFICIAL_ACCOUNT: bool = false;

/// 境内是否执行离线登录限制（口径与境外一致：新增离线账户前须已有 Microsoft 账户）。
///
/// `true`：境内与境外同规则，受「先有官方账户」约束。
/// `false`：境内始终允许新增离线账户，即便账户库里没有任何 Microsoft 账户。
///
/// 现为 `true`。需要给境内留口子时改这一行，判定点与测试都不用动（见 ADR-117）。
/// 注意：`REQUIRE_OFFICIAL_ACCOUNT = false` 时 `guard_account_creation` 已提前返回，
/// 本开关不生效。
const OFFLINE_DISABLED_IN_CN: bool = true;

/// 新增账户的合规判定（ADR-117）。
///
/// 返回 `Some(error_code)` 表示拒绝。只拦「新增」：更新既有账户（改默认、刷新令牌）
/// 照旧放行。Microsoft 账户任何时候都能新增——否则境内新用户连正版账户都登录不了，
/// 等于自我锁死。境外在账户库里出现 Microsoft 账户之前，离线 / Yggdrasil / 统一通行证
/// 一律不允许新增；境内仅在 `OFFLINE_DISABLED_IN_CN` 为 `true` 时套用同一规则，
/// 为 `false` 时只对离线免除（第三方仍要求先有官方账户）。
///
/// 正版凭据只认 Microsoft：Yggdrasil 与统一通行证是第三方认证服务器，不能证明
/// 账号与正版授权绑定。
fn account_creation_blocked(
    login_method: &str,
    accounts: &[StoredAccount],
    is_new: bool,
    offline_disabled_in_cn: bool,
    is_china_mainland: bool,
) -> Option<&'static str> {
    if !is_new {
        return None;
    }
    if login_method.eq_ignore_ascii_case("Microsoft") {
        return None;
    }
    let has_official = accounts
        .iter()
        .any(|a| a.login_method.eq_ignore_ascii_case("Microsoft"));
    if has_official {
        return None;
    }
    // 境内且未执行限制：离线登录放行，不受「先有官方账户」约束。
    if is_china_mainland && !offline_disabled_in_cn && login_method.eq_ignore_ascii_case("Offline")
    {
        return None;
    }
    Some("OFFICIAL_ACCOUNT_REQUIRED")
}

/// `account_creation_blocked` 的调用封装：把错误码转成 `ApiError`。
///
/// 所有新增账户的落库口（`save_account` / `auto_set_default_on_save`）都必须先过这里，
/// 否则 `/auth/yggdrasil`、`/auth/tongyi` 这类直接写库的路径会绕过规则。
fn guard_account_creation(
    login_method: &str,
    accounts: &[StoredAccount],
    is_new: bool,
) -> ApiResult<()> {
    if !REQUIRE_OFFICIAL_ACCOUNT {
        return Ok(());
    }
    match account_creation_blocked(
        login_method,
        accounts,
        is_new,
        OFFLINE_DISABLED_IN_CN,
        region::machine_is_china_mainland(),
    ) {
        Some(code) => Err(ApiError::forbidden(
            code,
            "Sign in with a Microsoft account before adding other accounts",
        )),
        None => Ok(()),
    }
}

/// 存储的账号（源：StoredAccount，camelCase，随 accounts 列出）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoredAccount {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub login_method: String,
    #[serde(default)]
    pub last_used: i64,
    #[serde(default)]
    pub is_default: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_url: Option<String>,
    /// OAuth 提供方（如 `"LittleSkin"`）。仅 OAuth 登录的账户有值，用于区分展示
    /// 与判定续期走 OAuth 还是密码路径；密码登录的历史账户为 `None`（免迁移）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth_provider: Option<String>,
    /// OAuth 刷新令牌（`offline_access`），用于启动前自动续期。
    /// ⚠️ LittleSkin 的刷新令牌**一次性且轮换**：刷新后旧值立即失效，必须串行化。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth_refresh_token: Option<String>,
}

impl StoredAccount {
    /// 生成对外响应的 AccountInfo（源 `GetAccountsAsync` 的 Select 映射）。
    fn to_info(&self) -> AccountInfo {
        AccountInfo {
            name: self.name.clone(),
            uuid: self.uuid.clone(),
            token: self.token.clone(),
            access_token: self.access_token.clone(),
            refresh_token: self.refresh_token.clone(),
            login_method: self.login_method.clone(),
            last_used: self.last_used,
            has_token: !self.access_token.is_empty(),
            is_default: self.is_default,
            server_url: self.server_url.clone(),
            oauth_provider: self.oauth_provider.clone(),
        }
    }

    /// 脱敏后用于 HTTP 响应：清除 `oauth_refresh_token`（长期凭据不应离开后端），
    /// 其余字段与历史契约保持一致。
    ///
    /// 注意 `#[serde(skip_serializing_if = "Option::is_none")]` 只在值为 `None` 时隐藏
    /// 字段——**有值时仍会序列化**，因此每个直接返回 `StoredAccount` 的响应边界
    /// 都必须显式调用本方法，不能只依赖 serde 属性。
    ///
    /// 持久化路径（`write_file`）不经过本方法，因此磁盘上的刷新令牌保持完整。
    pub(crate) fn redacted(mut self) -> Self {
        self.oauth_refresh_token = None;
        self
    }
}

/// 对外账号信息 DTO（源：AccountInfo）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub name: String,
    pub uuid: String,
    pub token: String,
    pub access_token: String,
    pub refresh_token: String,
    pub login_method: String,
    pub last_used: i64,
    pub has_token: bool,
    pub is_default: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_url: Option<String>,
    /// OAuth 提供方（如 `"LittleSkin"`）；密码登录账户为 `None`。
    /// 注意：**不**对外暴露 `oauth_refresh_token`（凭据不应离开后端）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth_provider: Option<String>,
}

/// 内部状态：缓存 + 「账号曾丢失」标志（源字段 `_cache` / `_accountsWereLost`）。
struct Inner {
    cache: Option<Vec<StoredAccount>>,
    accounts_were_lost: bool,
}

pub struct AccountService {
    file_path: PathBuf,
    /// 源 `SemaphoreSlim(1,1)` → `tokio::sync::Mutex`（异步下 await 安全，串行化同语义）。
    lock: Mutex<Inner>,
}

impl AccountService {
    /// 构造（源无参构造）：`{BaseDir}/data/`，确保目录存在，`_filePath = {dataDir}/accounts.dat`。
    pub fn new() -> Result<Self, ApiError> {
        let data_dir = resolve_base_dir().join("data");
        std::fs::create_dir_all(&data_dir).map_err(ApiError::from)?;
        let file_path = data_dir.join("accounts.dat");
        Ok(Self {
            file_path,
            lock: Mutex::new(Inner {
                cache: None,
                accounts_were_lost: false,
            }),
        })
    }

    /// 测试用：直接指定账号文件，避免为隔离存储改进程级 `QOMICEX_HOME`
    /// （plugin / instance 等不持 `ENV_LOCK` 的测试会并发读它，改了会互相串扰）。
    #[cfg(test)]
    pub(crate) fn for_test(file_path: PathBuf) -> Self {
        Self {
            file_path,
            lock: Mutex::new(Inner {
                cache: None,
                accounts_were_lost: false,
            }),
        }
    }

    /// 列出全部账号（源 `GetAccountsAsync`）。返回 AccountInfo 列表。
    pub async fn get_accounts(&self) -> ApiResult<Vec<AccountInfo>> {
        Ok(self
            .load()
            .await?
            .iter()
            .map(StoredAccount::to_info)
            .collect())
    }

    /// 取出并清除「账号曾丢失」标志（源 `CheckAccountsLost`）。
    pub async fn check_accounts_lost(&self) -> bool {
        let mut inner = self.lock.lock().await;
        let v = inner.accounts_were_lost;
        inner.accounts_were_lost = false;
        v
    }

    /// 按 uuid 取账号（源 `GetAccountAsync`）。
    pub async fn get_account(&self, uuid: &str) -> ApiResult<Option<StoredAccount>> {
        Ok(self.load().await?.into_iter().find(|a| a.uuid == uuid))
    }

    /// 取默认账号（源 `GetDefaultAsync`）。
    pub async fn get_default(&self) -> ApiResult<Option<StoredAccount>> {
        Ok(self.load().await?.into_iter().find(|a| a.is_default))
    }

    /// 按访问令牌反查账号：validate / invalidate 只拿到令牌，得靠它找到令牌
    /// 所属的认证服务器。
    ///
    /// 精确匹配、不做 trim：实际发送的令牌必须原样比较。空令牌返回 `None`，
    /// 免得上游没给令牌时命中同样空令牌的残留账号。
    pub async fn find_by_access_token(&self, token: &str) -> ApiResult<Option<StoredAccount>> {
        if token.is_empty() {
            return Ok(None);
        }
        Ok(self
            .load()
            .await?
            .into_iter()
            .find(|a| a.access_token == token))
    }

    /// 设为默认：清掉其他账号的 IsDefault（源 `SetDefaultAsync`；uuid 不存在则空操作）。
    pub async fn set_default(&self, uuid: &str) -> ApiResult<()> {
        let mut inner = self.lock.lock().await;
        let mut accounts = read_or_cached(&mut inner, &self.file_path).await?;
        let has = accounts.iter().any(|a| a.uuid == uuid);
        if !has {
            return Ok(());
        }
        for a in accounts.iter_mut() {
            a.is_default = a.uuid == uuid;
        }
        self.write_file(&accounts).await?;
        inner.cache = Some(accounts);
        Ok(())
    }

    /// 清除所有默认标记（源 `ClearDefaultAsync`）。
    pub async fn clear_default(&self) -> ApiResult<()> {
        let mut inner = self.lock.lock().await;
        let mut accounts = read_or_cached(&mut inner, &self.file_path).await?;
        for a in accounts.iter_mut() {
            a.is_default = false;
        }
        self.write_file(&accounts).await?;
        inner.cache = Some(accounts);
        Ok(())
    }

    /// 保存并自动处理默认账号（源 `AutoSetDefaultOnSaveAsync`）。
    /// `isNew` 时：若当前无默认则置为默认，否则按 uuid 替换（同时刷新 LastUsed）。
    pub async fn auto_set_default_on_save(&self, account: &mut StoredAccount) -> ApiResult<()> {
        let mut inner = self.lock.lock().await;
        let mut accounts = read_or_cached(&mut inner, &self.file_path).await?;
        let is_new = !accounts.iter().any(|a| a.uuid == account.uuid);
        guard_account_creation(&account.login_method, &accounts, is_new)?;
        account.last_used = now_unix();
        if is_new {
            account.is_default = !accounts.iter().any(|a| a.is_default);
            accounts.push(account.clone());
        } else if let Some(idx) = accounts.iter().position(|a| a.uuid == account.uuid) {
            accounts[idx] = account.clone();
        }
        self.write_file(&accounts).await?;
        inner.cache = Some(accounts);
        Ok(())
    }

    /// 删除后自动重指派默认（源 `AutoReassignDefaultOnDeleteAsync`）。
    /// 删除 uuid；若删除后无默认且仍存在账号，则把第一个置为默认。
    pub async fn auto_reassign_default_on_delete(&self, deleted_uuid: &str) -> ApiResult<()> {
        let mut inner = self.lock.lock().await;
        let mut accounts = read_or_cached(&mut inner, &self.file_path).await?;
        accounts.retain(|a| a.uuid != deleted_uuid);
        if !accounts.iter().any(|a| a.is_default) && !accounts.is_empty() {
            accounts[0].is_default = true;
        }
        self.write_file(&accounts).await?;
        inner.cache = Some(accounts);
        Ok(())
    }

    /// 保存账号：存在则替换，否则追加；刷新 LastUsed（源 `SaveAccountAsync`）。
    pub async fn save_account(&self, account: &mut StoredAccount) -> ApiResult<()> {
        let mut inner = self.lock.lock().await;
        let mut accounts = read_or_cached(&mut inner, &self.file_path).await?;
        let is_new = !accounts.iter().any(|a| a.uuid == account.uuid);
        guard_account_creation(&account.login_method, &accounts, is_new)?;
        account.last_used = now_unix();
        if let Some(idx) = accounts.iter().position(|a| a.uuid == account.uuid) {
            accounts[idx] = account.clone();
        } else {
            accounts.push(account.clone());
        }
        self.write_file(&accounts).await?;
        inner.cache = Some(accounts);
        Ok(())
    }

    /// 删除账号（源 `DeleteAccountAsync`）。
    pub async fn delete_account(&self, uuid: &str) -> ApiResult<()> {
        let mut inner = self.lock.lock().await;
        let mut accounts = read_or_cached(&mut inner, &self.file_path).await?;
        accounts.retain(|a| a.uuid != uuid);
        self.write_file(&accounts).await?;
        inner.cache = Some(accounts);
        Ok(())
    }

    /// 把一个 OAuth 刷新令牌同步到「仍持有旧值」的同源账户（issue #145）。
    ///
    /// 背景：一次 LittleSkin OAuth 授权可签发**多个角色**的账户，它们共享同一个
    /// OAuth 刷新令牌。而该刷新令牌**一次性且轮换**——任一角色续期成功后旧值立即
    /// 失效。若不同步，其余角色下次续期会拿着已作废的旧值，得到 `TOKEN_EXPIRED`。
    ///
    /// 这里按 `(oauth_provider, server_url, 旧刷新令牌值)` 匹配并替换为 `new_token`。
    /// 调用方必须已持有账户刷新锁（见 `refresh_littleskin_oauth_locked`）。
    ///
    /// 返回被更新的账户数（不含 `skip_uuid` 自身，它由调用方自行保存）。
    pub async fn propagate_oauth_refresh_token(
        &self,
        oauth_provider: &str,
        old_token: &str,
        new_token: &str,
        skip_uuid: &str,
    ) -> ApiResult<usize> {
        if old_token.is_empty() || old_token == new_token {
            return Ok(0);
        }
        let mut inner = self.lock.lock().await;
        let mut accounts = read_or_cached(&mut inner, &self.file_path).await?;
        let mut updated = 0usize;
        for a in accounts.iter_mut() {
            if a.uuid == skip_uuid {
                continue;
            }
            let same_provider = a
                .oauth_provider
                .as_deref()
                .map(|p| p.eq_ignore_ascii_case(oauth_provider))
                .unwrap_or(false);
            if same_provider && a.oauth_refresh_token.as_deref() == Some(old_token) {
                a.oauth_refresh_token = Some(new_token.to_string());
                updated += 1;
            }
        }
        if updated > 0 {
            self.write_file(&accounts).await?;
            inner.cache = Some(accounts);
        }
        Ok(updated)
    }

    /// 加载账号（源 `LoadAsync`）：缓存命中直接用，否则按锁内读文件并回填缓存。
    async fn load(&self) -> ApiResult<Vec<StoredAccount>> {
        let mut inner = self.lock.lock().await;
        if let Some(cache) = &inner.cache {
            return Ok(cache.clone());
        }
        let accounts = read_or_cached(&mut inner, &self.file_path).await?;
        Ok(accounts)
    }

    /// 备份：把全部账号用口令加密成可跨机器还原的文件（Base64 文本），返回账号数。
    pub async fn export_backup(&self, path: &std::path::Path, password: &str) -> ApiResult<usize> {
        let mut inner = self.lock.lock().await;
        let accounts = read_or_cached(&mut inner, &self.file_path).await?;
        let json = serde_json::to_vec(&accounts).map_err(|e| ApiError::internal(e.to_string()))?;
        let blob = crate::services::crypt::encrypt_with_password(&json, password)
            .map_err(|e| ApiError::internal(e.to_string()))?;
        tokio::fs::write(path, blob).await?;
        Ok(accounts.len())
    }

    /// 还原：口令解密备份并**整体替换**当前账号，返回导入的账号数。
    pub async fn import_backup(&self, path: &std::path::Path, password: &str) -> ApiResult<usize> {
        let text = tokio::fs::read_to_string(path).await?;
        let plain = crate::services::crypt::decrypt_with_password(&text, password)
            .map_err(|e| ApiError::bad_request("BACKUP_DECRYPT_FAILED", e.to_string()))?;
        let accounts: Vec<StoredAccount> = serde_json::from_slice(&plain)
            .map_err(|_| ApiError::bad_request("BACKUP_INVALID", "备份内容不是账号列表"))?;

        let mut inner = self.lock.lock().await;
        inner.cache = Some(accounts.clone());
        self.write_file(&accounts).await?;
        Ok(accounts.len())
    }

    /// 写文件（源 `WriteFileAsync`）：JSON 序列化 → 加密 → Base64 文本 → accounts.dat。
    async fn write_file(&self, accounts: &[StoredAccount]) -> ApiResult<()> {
        let json = serde_json::to_vec(accounts).map_err(|e| ApiError::internal(e.to_string()))?;
        let encrypted = crate::services::crypt::encrypt_to_base64(&json)
            .map_err(|e| ApiError::internal(e.to_string()))?;
        tokio::fs::write(&self.file_path, encrypted).await?;
        Ok(())
    }
}

/// 读文件（源 `ReadFileAsync`，须调用方已持有 `self.lock`）。文件缺失返回空表。
///
/// 源区分「解密失败 → 置 lost + 删除 + 重建」与「其他异常 → 仅返回空表」，这里保持一致：
/// Base64/解密/JSON 任一失败都按「密文不可用」处理。
///
/// 升级路径上可能同时存在两份数据：C# 版留下的加密 `accounts.dat`，和早期 Rust 版写的明文
/// `accounts.json`。两份都按修改时间比较，取较新的那份（时间相同优先明文，因为那是上一个
/// 发布版写出来的最新状态），避免把旧数据当成当前状态。
async fn read_file(file_path: &std::path::Path) -> ApiResult<(Vec<StoredAccount>, bool)> {
    let plain_path = file_path.with_file_name("accounts.json");

    if prefer_plaintext(file_path, &plain_path).await {
        if let Some(result) = migrate_plaintext(file_path, &plain_path).await {
            return Ok(result);
        }
    }

    let result = read_encrypted(file_path).await;
    if result.is_ok() {
        // 明文令牌不该长期留在磁盘上。
        let _ = tokio::fs::remove_file(&plain_path).await;
    }
    result
}

async fn modified_at(path: &std::path::Path) -> Option<std::time::SystemTime> {
    tokio::fs::metadata(path).await.ok()?.modified().ok()
}

async fn prefer_plaintext(file_path: &std::path::Path, plain_path: &std::path::Path) -> bool {
    match (modified_at(file_path).await, modified_at(plain_path).await) {
        (None, None) => false,
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (Some(encrypted), Some(plain)) => plain >= encrypted,
    }
}

async fn read_encrypted(file_path: &std::path::Path) -> ApiResult<(Vec<StoredAccount>, bool)> {
    let content = match tokio::fs::read_to_string(file_path).await {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Vec::new(), false)),
        Err(_) => {
            let _ = tokio::fs::remove_file(file_path).await;
            return Ok((Vec::new(), true));
        }
    };

    match crate::services::crypt::decrypt_from_base64(&content)
        .ok()
        .and_then(|plain| serde_json::from_slice::<Vec<StoredAccount>>(&plain).ok())
    {
        Some(accounts) => Ok((accounts, false)),
        None => {
            let _ = tokio::fs::remove_file(file_path).await;
            Ok((Vec::new(), true))
        }
    }
}

/// 早期 Rust 版本把账号明文写成 `accounts.json`，这里一次性加密迁移并删除明文。
/// 明文缺失或解析失败时返回 `None`，让调用方回落到加密文件。
async fn migrate_plaintext(
    file_path: &std::path::Path,
    plain_path: &std::path::Path,
) -> Option<(Vec<StoredAccount>, bool)> {
    let content = tokio::fs::read_to_string(plain_path).await.ok()?;
    let accounts = serde_json::from_str::<Vec<StoredAccount>>(&content).ok()?;

    if let Ok(encrypted) = crate::services::crypt::encrypt_to_base64(content.as_bytes()) {
        if tokio::fs::write(file_path, encrypted).await.is_ok() {
            let _ = tokio::fs::remove_file(plain_path).await;
        }
    }

    Some((accounts, false))
}

/// 取缓存，命中则克隆；否则读文件并在缓存/ lost 标志上做记录（`source._cache ?? ReadFileAsync`）。
async fn read_or_cached(
    inner: &mut Inner,
    file_path: &std::path::Path,
) -> ApiResult<Vec<StoredAccount>> {
    if let Some(cache) = &inner.cache {
        return Ok(cache.clone());
    }
    let (accounts, lost) = read_file(file_path).await?;
    if lost {
        inner.accounts_were_lost = true;
    }
    inner.cache = Some(accounts.clone());
    Ok(accounts)
}

impl Default for AccountService {
    fn default() -> Self {
        // 无失败路径兜底：走 new()，失败时用临时文件路径（实际会被后续读写覆盖/报错）。
        Self::new().unwrap_or_else(|_| Self {
            file_path: std::env::temp_dir().join("accounts-fallback.json"),
            lock: Mutex::new(Inner {
                cache: None,
                accounts_were_lost: false,
            }),
        })
    }
}

/// 当前 Unix 时间戳（源 `DateTimeOffset.UtcNow.ToUnixTimeSeconds()`）。
fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(login_method: &str) -> StoredAccount {
        StoredAccount {
            name: "p".to_string(),
            uuid: "u".to_string(),
            token: String::new(),
            access_token: String::new(),
            refresh_token: String::new(),
            login_method: login_method.to_string(),
            last_used: 0,
            is_default: false,
            server_url: None,
            oauth_provider: None,
            oauth_refresh_token: None,
        }
    }

    #[tokio::test]
    async fn accounts_file_is_encrypted_and_roundtrips() {
        let dir = std::env::temp_dir().join(format!("qenc-accounts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("accounts.dat");
        let service = AccountService {
            file_path: file.clone(),
            lock: Mutex::new(Inner {
                cache: None,
                accounts_were_lost: false,
            }),
        };

        let mut stored = account("Offline");
        stored.access_token = "access-token-should-not-leak".to_string();
        service
            .write_file(std::slice::from_ref(&stored))
            .await
            .unwrap();

        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(
            !raw.contains("access-token-should-not-leak"),
            "账号令牌不应以明文落盘"
        );

        let (loaded, lost) = read_file(&file).await.unwrap();
        assert!(!lost);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].access_token, "access-token-should-not-leak");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn find_by_access_token_matches_exactly() {
        let dir = std::env::temp_dir().join(format!("qenc-accounts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let service = AccountService {
            file_path: dir.join("accounts.dat"),
            lock: Mutex::new(Inner {
                cache: None,
                accounts_were_lost: false,
            }),
        };

        let mut stored = account("Yggdrasil");
        stored.access_token = "token-a".to_string();
        service
            .write_file(std::slice::from_ref(&stored))
            .await
            .unwrap();

        let hit = service.find_by_access_token("token-a").await.unwrap();
        assert_eq!(hit.map(|a| a.access_token), Some("token-a".to_string()));
        assert!(service
            .find_by_access_token("token")
            .await
            .unwrap()
            .is_none());
        assert!(service.find_by_access_token("").await.unwrap().is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn legacy_plaintext_json_is_migrated_and_removed() {
        let dir = std::env::temp_dir().join(format!("qenc-accounts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("accounts.dat");
        let plain = dir.join("accounts.json");
        let stored = account("Offline");
        std::fs::write(&plain, serde_json::to_vec(&[stored]).unwrap()).unwrap();

        let (loaded, lost) = read_file(&file).await.unwrap();
        assert!(!lost);
        assert_eq!(loaded.len(), 1);
        assert!(file.exists(), "迁移后应生成加密文件");
        assert!(!plain.exists(), "迁移后应删除明文文件");

        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(!raw.contains("\"loginMethod\""));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn newer_plaintext_wins_over_older_encrypted() {
        let dir = std::env::temp_dir().join(format!("qenc-accounts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("accounts.dat");
        let plain = dir.join("accounts.json");

        let mut old = account("Offline");
        old.access_token = "from-csharp-era".to_string();
        std::fs::write(
            &file,
            crate::services::crypt::encrypt_to_base64(&serde_json::to_vec(&[old]).unwrap())
                .unwrap(),
        )
        .unwrap();

        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        let mut fresh = account("Offline");
        fresh.access_token = "from-rust-era".to_string();
        std::fs::write(&plain, serde_json::to_vec(&[fresh]).unwrap()).unwrap();

        let (loaded, lost) = read_file(&file).await.unwrap();
        assert!(!lost);
        assert_eq!(loaded[0].access_token, "from-rust-era");
        assert!(!plain.exists(), "迁移后应删除明文");
        assert_eq!(
            read_file(&file).await.unwrap().0[0].access_token,
            "from-rust-era"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn newer_encrypted_wins_and_stale_plaintext_is_removed() {
        let dir = std::env::temp_dir().join(format!("qenc-accounts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("accounts.dat");
        let plain = dir.join("accounts.json");

        let mut stale = account("Offline");
        stale.access_token = "stale-plaintext".to_string();
        std::fs::write(&plain, serde_json::to_vec(&[stale]).unwrap()).unwrap();

        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        let mut fresh = account("Offline");
        fresh.access_token = "current-encrypted".to_string();
        std::fs::write(
            &file,
            crate::services::crypt::encrypt_to_base64(&serde_json::to_vec(&[fresh]).unwrap())
                .unwrap(),
        )
        .unwrap();

        let (loaded, lost) = read_file(&file).await.unwrap();
        assert!(!lost);
        assert_eq!(loaded[0].access_token, "current-encrypted");
        assert!(!plain.exists(), "过期的明文令牌应被清掉");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn backup_export_and_import_roundtrip() {
        let dir = std::env::temp_dir().join(format!("qenc-backup-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let service = AccountService {
            file_path: dir.join("accounts.dat"),
            lock: Mutex::new(Inner {
                cache: None,
                accounts_were_lost: false,
            }),
        };

        let mut stored = account("Microsoft");
        stored.refresh_token = "refresh-token-secret".to_string();
        service
            .write_file(std::slice::from_ref(&stored))
            .await
            .unwrap();

        let backup = dir.join("backup.qenc");
        assert_eq!(
            service.export_backup(&backup, "backup-pass").await.unwrap(),
            1
        );

        let raw = std::fs::read_to_string(&backup).unwrap();
        assert!(!raw.contains("refresh-token-secret"), "备份必须是密文");

        std::fs::remove_file(&service.file_path).unwrap();
        assert!(read_file(&service.file_path).await.unwrap().0.is_empty());

        assert_eq!(
            service.import_backup(&backup, "backup-pass").await.unwrap(),
            1
        );
        let (restored, lost) = read_file(&service.file_path).await.unwrap();
        assert!(!lost);
        assert_eq!(restored[0].refresh_token, "refresh-token-secret");

        assert!(service.import_backup(&backup, "wrong-pass").await.is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn account_creation_gate_is_disabled() {
        assert!(
            !REQUIRE_OFFICIAL_ACCOUNT,
            "门禁重新打开后请同步更新本测试与 ADR-117 v1.3"
        );
        assert!(guard_account_creation("Offline", &[], true).is_ok());
        assert!(guard_account_creation("Yggdrasil", &[], true).is_ok());
        assert!(guard_account_creation("统一通行证", &[], true).is_ok());
    }

    #[test]
    fn account_creation_blocked_without_official_account() {
        assert_eq!(
            account_creation_blocked("Offline", &[], true, false, false),
            Some("OFFICIAL_ACCOUNT_REQUIRED")
        );
        let others = [
            account("Offline"),
            account("Yggdrasil"),
            account("统一通行证"),
        ];
        assert_eq!(
            account_creation_blocked("Offline", &others, true, false, false),
            Some("OFFICIAL_ACCOUNT_REQUIRED")
        );
        // Yggdrasil / 统一通行证同样是绕过正版前置的入口。
        assert_eq!(
            account_creation_blocked("Yggdrasil", &[], true, false, false),
            Some("OFFICIAL_ACCOUNT_REQUIRED")
        );
        assert_eq!(
            account_creation_blocked("统一通行证", &[], true, false, false),
            Some("OFFICIAL_ACCOUNT_REQUIRED")
        );
    }

    #[test]
    fn account_creation_allowed_with_official_account() {
        let accounts = [account("Offline"), account("Microsoft")];
        assert_eq!(
            account_creation_blocked("Offline", &accounts, true, false, false),
            None
        );
    }

    #[test]
    fn account_creation_guard_ignores_updates_and_official_logins() {
        // 更新既有离线账户（is_new=false）不受限，存量玩家照常玩。
        assert_eq!(
            account_creation_blocked("Offline", &[], false, false, false),
            None
        );
        // 首个账户是 Microsoft：不受「必须先有官方账户」影响。
        assert_eq!(
            account_creation_blocked("Microsoft", &[], true, false, false),
            None
        );
    }

    #[test]
    fn account_creation_cn_follows_global_rule_when_restriction_on() {
        // 开关为 true：境内与境外一致，没有官方账户则离线也拒绝。
        assert_eq!(
            account_creation_blocked("Offline", &[], true, true, true),
            Some("OFFICIAL_ACCOUNT_REQUIRED")
        );
        // 已有官方账户时境内境外都放行。
        let accounts = [account("Microsoft")];
        assert_eq!(
            account_creation_blocked("Offline", &accounts, true, true, true),
            None
        );
    }

    #[test]
    fn account_creation_cn_offline_exempt_when_restriction_off() {
        // 开关为 false：境内无任何官方账户也允许新增离线账户。
        assert_eq!(
            account_creation_blocked("Offline", &[], true, false, true),
            None
        );
        // 只免除离线；第三方仍要求先有官方账户。
        assert_eq!(
            account_creation_blocked("Yggdrasil", &[], true, false, true),
            Some("OFFICIAL_ACCOUNT_REQUIRED")
        );
        assert_eq!(
            account_creation_blocked("统一通行证", &[], true, false, true),
            Some("OFFICIAL_ACCOUNT_REQUIRED")
        );
        // 境外不受该开关影响。
        assert_eq!(
            account_creation_blocked("Offline", &[], true, false, false),
            Some("OFFICIAL_ACCOUNT_REQUIRED")
        );
    }

    #[test]
    fn account_creation_never_blocks_microsoft() {
        // 境内开关任意取值，首个 Microsoft 账户都可新增：否则新用户无法登录正版。
        for flag in [true, false] {
            for cn in [true, false] {
                assert_eq!(
                    account_creation_blocked("Microsoft", &[], true, flag, cn),
                    None
                );
                assert_eq!(
                    account_creation_blocked("microsoft", &[], true, flag, cn),
                    None
                );
            }
        }
    }
}
