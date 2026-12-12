// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 移动端进程内后端的访问令牌校验（ADR-146）。
//!
//! 回环端口对同机其它应用可见，靠随机 token 限制。token 先读 `X-QML-Token`
//! 请求头，再读 query `?token=`（`EventSource` / `<img>` / 系统浏览器打开的页面
//! 无法设置请求头）。

use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;

pub const TOKEN_HEADER: &str = "x-qml-token";
pub const TOKEN_QUERY: &str = "token";

/// 校验通过的 token 注入请求扩展，供页面 handler 拼浏览器原生 URL。
#[derive(Clone, Debug)]
pub struct MobileToken(pub String);

/// 中间件入口：`from_fn_with_state(<token>, require_token)`。
pub async fn require_token(State(token): State<String>, mut req: Request, next: Next) -> Response {
    let provided = req
        .headers()
        .get(TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .or_else(|| {
            // query token 只允许 GET（SSE / <img> / <a>）；写操作必须走 Header。
            if req.method() == Method::GET {
                req.uri().query().and_then(|q| query_param(q, TOKEN_QUERY))
            } else {
                None
            }
        });
    match provided {
        Some(provided) if constant_time_eq(provided.as_bytes(), token.as_bytes()) => {
            req.extensions_mut().insert(MobileToken(provided));
            next.run(req).await
        }
        _ => ApiError::new(
            StatusCode::UNAUTHORIZED,
            "UNAUTHORIZED",
            "缺少或无效的访问令牌",
        )
        .into_response(),
    }
}

/// 取 query 参数（token 是 uuid hex，解码失败时按原文比较即可）。
fn query_param(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        if key != name {
            return None;
        }
        Some(
            urlencoding::decode(value)
                .map(|v| v.into_owned())
                .unwrap_or_else(|_| value.to_string()),
        )
    })
}

/// 常量时间比较，避免按响应耗时逐字节猜 token。长度不同直接失败（长度不是秘密）。
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_without_early_exit() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
        assert!(!constant_time_eq(b"", b"a"));
    }

    #[test]
    fn query_param_reads_encoded_value() {
        assert_eq!(
            query_param("ymax=1&token=ab%2Dc", "token").as_deref(),
            Some("ab-c")
        );
        assert_eq!(query_param("ymax=1", "token"), None);
        assert_eq!(query_param("", "token"), None);
    }
}
