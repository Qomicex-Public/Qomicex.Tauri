// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 请求来源校验。
//!
//! 后端监听 `127.0.0.1` 且 CORS 放行任意来源，只靠这一点挡不住任意网页发起的
//! 跨站请求；跨站请求必带 `Origin`，应用内请求只来自本机地址与 Tauri 自定义协议。
//! 会写用户文件（任意路径写盘、删暂存区）的端点必须先用它筛掉外来来源。

/// 浏览器同源来源白名单。
pub fn is_local_origin(origin: &str) -> bool {
    let o = origin.trim().to_ascii_lowercase();
    matches_origin(&o, "http", "localhost")
        || matches_origin(&o, "http", "127.0.0.1")
        || matches_origin(&o, "http", "tauri.localhost")
        || matches_origin(&o, "https", "tauri.localhost")
        || matches_origin(&o, "tauri", "localhost")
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
