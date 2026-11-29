// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 同步目标抽象。
//!
//! 首期只有「本地目录」与「WebDAV」两个实现，但接口按可扩展写：
//! 后续 Gist / S3 / OneDrive 只需实现同一组动词。
//!
//! 刻意**保持动词极简**（put/get/delete/test），不做「目录」抽象：
//! Gist 这类目标没有真目录，硬造目录语义会逼出一个谁都不合适的中间层。
//! 快照编目放在 [`super::catalog`]，对 Provider 而言只是再多一个键值。
//!
//! 所有键都是**扁平相对路径**（`index.json`、`snapshot-<id>.zip`），不含 `/`。
//!
//! 用返回 `BoxFuture` 的手写 trait 而不是 `async fn in trait`：后者在 MSRV 上
//! 不能做 `dyn`，而 Provider 必须能放进 `Box<dyn SyncProvider>` 里按用户配置切换。

use std::future::Future;
use std::pin::Pin;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Provider 操作失败。
///
/// 分成「配置/凭据错」与「网络/服务端错」两类：前者要让用户在设置页改配置，
/// 后者重试即可。前端据此决定是否弹出「检查配置」而不是笼统的「同步失败」。
#[derive(Debug, Clone, thiserror::Error)]
pub enum SyncError {
    #[error("目标不可用：{0}")]
    Config(String),
    #[error("网络请求失败：{0}")]
    Transport(String),
    #[error("服务端拒绝（{status}）：{message}")]
    Http { status: u16, message: String },
    #[error("本地文件操作失败：{0}")]
    Io(String),
}

impl SyncError {
    /// 是否属于「用户改配置能解决」的错误。
    pub fn is_config_error(&self) -> bool {
        matches!(self, SyncError::Config(_))
            || matches!(self, SyncError::Http { status, .. } if *status == 401 || *status == 403 || *status == 404)
    }
}

impl From<std::io::Error> for SyncError {
    fn from(e: std::io::Error) -> Self {
        SyncError::Io(e.to_string())
    }
}

pub trait SyncProvider: Send + Sync {
    /// 人类可读的类型名（`local` / `webdav`），用于错误信息与日志。
    fn kind(&self) -> &'static str;

    /// 写入（覆盖）一个键。
    fn put<'a>(&'a self, key: &'a str, data: Vec<u8>) -> BoxFuture<'a, Result<(), SyncError>>;

    /// 读取一个键；不存在返回 `Ok(None)`（不是错误）。
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>, SyncError>>;

    /// 删除一个键；不存在也返回 `Ok(())`。
    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), SyncError>>;

    /// 连通性与凭据校验。
    fn test(&self) -> BoxFuture<'_, Result<(), SyncError>>;
}
