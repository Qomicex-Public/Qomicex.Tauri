// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 请求来源校验。
//!
//! 后端监听 `127.0.0.1` 且 CORS 放行任意来源，只靠这一点挡不住任意网页发起的
//! 跨站请求；跨站请求必带 `Origin`，应用内请求只来自本机地址与 Tauri 自定义协议。
//! 会写用户文件（任意路径写盘、删暂存区）的端点必须先用它筛掉外来来源。

use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;

use crate::error::ApiError;

/// 浏览器同源来源白名单。
pub fn is_local_origin(origin: &str) -> bool {
    let o = origin.trim().to_ascii_lowercase();
    matches_origin(&o, "http", "localhost")
        || matches_origin(&o, "http", "127.0.0.1")
        || matches_origin(&o, "http", "tauri.localhost")
        || matches_origin(&o, "https", "tauri.localhost")
        || matches_origin(&o, "tauri", "localhost")
}

/// 整个路由树的来源守卫：带外来 `Origin` 的请求一律拒绝。
///
/// 与各端点内联的校验不同，这里不区分方法——`GET` 同样会回配置与凭据掩码，
/// 读也是泄露面。不带 `Origin` 的请求放行：非浏览器客户端（前端 `client.ts`
/// 直连、Tauri 内请求、curl）本就不受跨站约束。
pub async fn guard_origin(request: Request, next: Next) -> Result<Response, ApiError> {
    if let Some(origin) = request
        .headers()
        .get(axum::http::header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    {
        if !is_local_origin(origin) {
            return Err(ApiError::forbidden(
                "ORIGIN_REJECTED",
                "cross-origin request rejected",
            ));
        }
    }
    Ok(next.run(request).await)
}

/// scheme + 完整主机名 + 可选数字端口；前缀相似域名（`tauri.localhost.evil`）不能通过。
fn matches_origin(origin: &str, scheme: &str, host: &str) -> bool {
    let base = format!("{scheme}://{host}");
    match origin.strip_prefix(&base) {
        Some("") => true,
        Some(rest) => rest
            .strip_prefix(':')
            .map(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
            .unwrap_or(false),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_app_and_local_origins() {
        for ok in [
            "http://localhost:1420",
            "http://127.0.0.1:5000",
            "tauri://localhost",
            "http://tauri.localhost",
            "https://tauri.localhost",
        ] {
            assert!(is_local_origin(ok), "{ok} 应放行");
        }
    }

    #[test]
    fn rejects_foreign_origins() {
        for bad in [
            "https://evil.example",
            "http://localhost.evil.example",
            "http://127.0.0.1.evil.example",
            "http://tauri.localhost.evil.example",
            "http://localhost:evil",
            "null",
        ] {
            assert!(!is_local_origin(bad), "{bad} 应拒绝");
        }
    }
}
