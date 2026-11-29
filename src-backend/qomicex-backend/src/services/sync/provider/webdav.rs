// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! WebDAV Provider。
//!
//! 只用标准动词：`GET` / `PUT` / `DELETE` / `PROPFIND`。不依赖 WebDAV 的锁
//! （`LOCK`）与属性（`PROPPATCH`）—— 坚果云、Nextcloud、Alist 对这两者的支持差异很大，
//! 而我们做的是「整文件覆盖 + 快照编号」，不需要并发锁语义。
//!
//! 归一化约定：
//! - 所有键扁平（不含 `/`），因此不需要 `MKCOL`；
//! - 目标集合（目录）由配置里的 URL 承担，必须已存在。**不自动创建目录**：
//!   路径拼错时应该立刻报错，而不是在用户服务器上悄悄造一堆空目录。
//! - 键名做百分号编码（`urlencoding`），避免 `#`/`?`/空格把 URL 截断。
//!
//! 安全：本 Provider 允许内网地址（NAS 是主场景），但**不允许**在配置里塞
//! `file://` 等非 http(s) scheme；证书校验交给共享的独立客户端（见 `state.rs`），
//! 不继承用户的「忽略 SSL」设置。

use reqwest::{Method, StatusCode, Url};

use super::trait_def::{BoxFuture, SyncError, SyncProvider};

pub struct WebDavProvider {
    client: reqwest::Client,
    /// 已确保以 `/` 结尾的集合 URL。
    base: Url,
    auth: Option<WebDavAuth>,
}

/// WebDAV 凭据。Basic 覆盖绝大多数服务；Bearer 留给用令牌的网关。
#[derive(Debug, Clone)]
pub enum WebDavAuth {
    Basic { user: String, password: String },
    Bearer(String),
}

impl WebDavProvider {
    /// `base_url` 是用户填的集合地址，如 `https://dav.jianguoyun.com/dav/qomicex/`。
    pub fn new(
        client: reqwest::Client,
        base_url: &str,
        auth: Option<WebDavAuth>,
    ) -> Result<Self, SyncError> {
        let trimmed = base_url.trim();
        if trimmed.is_empty() {
            return Err(SyncError::Config("未填写 WebDAV 地址".to_string()));
        }
        let base = Url::parse(trimmed)
            .map_err(|e| SyncError::Config(format!("WebDAV 地址无法解析: {e}")))?;
        if !matches!(base.scheme(), "http" | "https") {
            return Err(SyncError::Config(format!(
                "WebDAV 只支持 http/https，当前是 {}",
                base.scheme()
            )));
        }
        if base.host_str().is_none() {
            return Err(SyncError::Config("WebDAV 地址缺少主机名".to_string()));
        }
        // URL 里内嵌的 `user:pass@host` 同样是凭据，绕过了下面的 `auth` 判断。
        if !base.username().is_empty() || base.password().is_some() {
            return Err(SyncError::Config(
                "WebDAV 地址里不要内嵌用户名或密码；请在账号字段单独填写".to_string(),
            ));
        }
        // 明文 http 上发 Basic / Bearer 等于把云备份凭据交给链路上任何人。
        // 内网自建也走 https（自签证书由用户自行导入系统信任），不为此开洞。
        if base.scheme() == "http" && auth.is_some() {
            return Err(SyncError::Config(
                "WebDAV 地址是 http，凭据会以明文传输；请改用 https".to_string(),
            ));
        }
        if !base.path().ends_with('/') {
            let mut with_slash = base.clone();
            with_slash.set_path(&format!("{}/", base.path()));
            return Ok(Self {
                client,
                base: with_slash,
                auth,
            });
        }
        Ok(Self { client, base, auth })
    }

    fn key_url(&self, key: &str) -> Result<Url, SyncError> {
        // 键必须扁平：子路径在 WebDAV 上意味着要先 MKCOL 建目录，而本模块的
        // 约定是「目录由用户配置的集合 URL 承担，不自动创建」。
        if key.is_empty()
            || key.contains('/')
            || !crate::services::sync::manifest::is_safe_entry_path(key)
        {
            return Err(SyncError::Config(format!("非法键名：{key}")));
        }
        let encoded = urlencoding::encode(key);
        self.base
            .join(&format!("{encoded}"))
            .map_err(|e| SyncError::Config(format!("拼接 WebDAV 地址失败: {e}")))
    }

    fn request(&self, method: Method, url: Url) -> reqwest::RequestBuilder {
        let req = self.client.request(method, url);
        match &self.auth {
            Some(WebDavAuth::Basic { user, password }) => req.basic_auth(user, Some(password)),
            Some(WebDavAuth::Bearer(token)) => req.bearer_auth(token),
            None => req,
        }
    }

    /// 把响应转成错误，同时保证错误文本里不含凭据。
    fn http_error(status: StatusCode, body: &str) -> SyncError {
        let message = body.chars().take(200).collect::<String>();
        SyncError::Http {
            status: status.as_u16(),
            message: if message.trim().is_empty() {
                status
                    .canonical_reason()
                    .unwrap_or("服务端返回空响应")
                    .to_string()
            } else {
                message
            },
        }
    }
}

/// WebDAV 目标目录是否需要存在、以及「404 视为没有这个文件」的语义，
/// 让 `get` 与 `delete` 对缺失键保持幂等。
impl SyncProvider for WebDavProvider {
    fn kind(&self) -> &'static str {
        "webdav"
    }

    fn put<'a>(&'a self, key: &'a str, data: Vec<u8>) -> BoxFuture<'a, Result<(), SyncError>> {
        Box::pin(async move {
            let url = self.key_url(key)?;
            let resp = self
                .request(Method::PUT, url)
                .header("Content-Type", "application/octet-stream")
                .body(data)
                .send()
                .await
                .map_err(|e| SyncError::Transport(e.to_string()))?;
            let status = resp.status();
            if status.is_success() {
                return Ok(());
            }
            let body = resp.text().await.unwrap_or_default();
            Err(Self::http_error(status, &body))
        })
    }

    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>, SyncError>> {
        Box::pin(async move {
            let url = self.key_url(key)?;
            let resp = self
                .request(Method::GET, url)
                .send()
                .await
                .map_err(|e| SyncError::Transport(e.to_string()))?;
            let status = resp.status();
            if status == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                return Err(Self::http_error(status, &body));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| SyncError::Transport(e.to_string()))?;
            Ok(Some(bytes.to_vec()))
        })
    }

    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), SyncError>> {
        Box::pin(async move {
            let url = self.key_url(key)?;
            let resp = self
                .request(Method::DELETE, url)
                .send()
                .await
                .map_err(|e| SyncError::Transport(e.to_string()))?;
            let status = resp.status();
            // 404 视为已删除：delete 的幂等契约由 trait 明确规定。
            if status.is_success() || status == StatusCode::NOT_FOUND {
                return Ok(());
            }
            let body = resp.text().await.unwrap_or_default();
            Err(Self::http_error(status, &body))
        })
    }

    fn test(&self) -> BoxFuture<'_, Result<(), SyncError>> {
        Box::pin(async move {
            // PROPFIND depth=0 对目标集合本身：这是判断「目录存在且凭据有效」的标准做法，
            // 不写任何文件，也不会因为目录只读而误判成配置错误。
            let resp = self
                .request(
                    Method::from_bytes(b"PROPFIND").expect("static method"),
                    self.base.clone(),
                )
                .header("Depth", "0")
                .send()
                .await
                .map_err(|e| SyncError::Transport(e.to_string()))?;
            let status = resp.status();
            if status.is_success() {
                return Ok(());
            }
            let body = resp.text().await.unwrap_or_default();
            Err(Self::http_error(status, &body))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(url: &str) -> Result<WebDavProvider, SyncError> {
        WebDavProvider::new(
            reqwest::Client::new(),
            url,
            Some(WebDavAuth::Basic {
                user: "u".into(),
                password: "p".into(),
            }),
        )
    }

    #[test]
    fn base_url_is_normalized_with_trailing_slash() {
        let p = provider("https://dav.example.com/dav/qomicex").unwrap();
        assert_eq!(p.base.path(), "/dav/qomicex/");
    }

    #[test]
    fn key_url_encodes_and_stays_inside_base() {
        let p = provider("https://dav.example.com/dav/qomicex/").unwrap();
        let url = p.key_url("snapshot-1.zip").unwrap();
        assert_eq!(url.path(), "/dav/qomicex/snapshot-1.zip");

        // `#` 必须被编码，否则它之后的内容会被当成 fragment 丢掉。
        let url = p.key_url("a#b.zip").unwrap();
        assert_eq!(
            url.as_str(),
            "https://dav.example.com/dav/qomicex/a%23b.zip"
        );

        assert!(p.key_url("../x").is_err());
        assert!(p.key_url("sub/x.zip").is_err());
    }

    #[test]
    fn rejects_non_http_schemes_and_empty_url() {
        assert!(provider("file:///tmp/x").is_err());
        assert!(provider("   ").is_err());
        assert!(provider("not a url").is_err());
    }
}
