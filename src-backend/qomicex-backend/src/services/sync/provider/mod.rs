// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Provider 注册：把用户配置翻译成 `Box<dyn SyncProvider>`。
//!
//! `trait_def` 放 trait 与错误类型（原 `provider.rs`），`local_dir` / `webdav`
//! 是两个实现。trait 单独成文件是因为它被编排层与端点层共用，混在注册逻辑里
//! 会让「接口长什么样」淹没在构造代码里。

pub mod local_dir;
pub mod trait_def;
pub mod webdav;

pub use trait_def::{SyncError, SyncProvider};

use super::SyncProviderConfig;

/// 按类型名与凭据构造 Provider。
///
/// `client` 只给需要出网的实现用；本地实现忽略它。调用方传的是同步子系统
/// **独立构建**的客户端（不继承 `ignore_ssl_cert`、禁重定向），不是共享那个。
pub fn build(
    cfg: &SyncProviderConfig,
    secret: Option<&Secret>,
    client: &reqwest::Client,
) -> Result<Box<dyn SyncProvider>, SyncError> {
    match cfg.kind.as_str() {
        "local" => {
            let path = cfg
                .path
                .as_deref()
                .ok_or_else(|| SyncError::Config("本地备份未选择目录".to_string()))?;
            Ok(Box::new(local_dir::LocalDirProvider::new(path)?))
        }
        "webdav" => {
            let url = cfg
                .url
                .as_deref()
                .ok_or_else(|| SyncError::Config("WebDAV 未填写地址".to_string()))?;
            // 目标标记了「已保存凭据」却解不出来（换机、文件损坏）时必须报错。
            // 静默降级成匿名请求会让服务端直接 401，错误信息完全指不到根因；
            // 而「本来就没填凭据」的匿名目标是合法的，不能一起拒绝。
            match super::secrets::state(&cfg.id) {
                super::secrets::SecretState::Unreadable => {
                    return Err(SyncError::Config(
                        "已保存的 WebDAV 凭据无法读取（可能换了机器或文件损坏），请重新填写"
                            .to_string(),
                    ))
                }
                super::secrets::SecretState::Present if secret.is_none() => {
                    return Err(SyncError::Config(
                        "已保存的 WebDAV 凭据读取异常，请重新填写".to_string(),
                    ))
                }
                _ => {}
            }
            let auth = secret.and_then(|s| {
                if let Some(token) = s.bearer.as_ref().filter(|t| !t.trim().is_empty()) {
                    Some(webdav::WebDavAuth::Bearer(token.clone()))
                } else {
                    s.user
                        .as_ref()
                        .filter(|u| !u.trim().is_empty())
                        .map(|user| webdav::WebDavAuth::Basic {
                            user: user.clone(),
                            password: s.password.clone().unwrap_or_default(),
                        })
                }
            });
            Ok(Box::new(webdav::WebDavProvider::new(
                client.clone(),
                url,
                auth,
            )?))
        }
        other => Err(SyncError::Config(format!("未知的同步目标类型：{other}"))),
    }
}

/// 用户配置里出现过的类型，供设置页下拉使用。
pub fn supported_kinds() -> &'static [&'static str] {
    &["local", "webdav"]
}

/// 凭据明文（仅内存，来自解密后的 `sync-providers.dat`）。永不回传前端。
#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Secret {
    pub user: Option<String>,
    pub password: Option<String>,
    /// WebDAV 的令牌式认证；与 user/password 二选一，同时存在时优先 bearer。
    pub bearer: Option<String>,
}

impl Secret {
    pub fn is_empty(&self) -> bool {
        let blank = |v: &Option<String>| v.as_deref().map(str::trim).unwrap_or("").is_empty();
        blank(&self.user) && blank(&self.password) && blank(&self.bearer)
    }
}
