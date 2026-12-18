// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 应用路由组装（对应 Program.cs 中 `app.MapXxxEndpoints(...)` 系列 + CORS）。

use std::sync::Arc;

use axum::http::HeaderValue;
use axum::routing::get;
use axum::Router;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::trace::{DefaultMakeSpan, TraceLayer};
use tracing::Level;

use crate::endpoints;
use crate::middleware::{error_log, mobile_token, not_found};
use crate::state::{AppState, SharedState};

/// 移动端 WebView 的 origin（ADR-146）：Android 是 `http://tauri.localhost`，
/// iOS / 自定义 scheme 是 `tauri://localhost`；`http://localhost:1420` 供 dev 前端。
const MOBILE_ORIGINS: [&str; 4] = [
    "http://tauri.localhost",
    "https://tauri.localhost",
    "tauri://localhost",
    "http://localhost:1420",
];

/// 桌面 sidecar：保持 permissive CORS（仅监听回环，浏览器开发 origin 不受影响）。
pub fn build_router(state: Arc<AppState>) -> Router {
    finish(
        routes()
            .fallback(not_found::handler)
            .layer(CorsLayer::permissive())
            .with_state(state),
    )
}

/// 移动端进程内后端（ADR-146）：CORS 显式白名单 + token 校验。
///
/// token 中间件在 CORS 内层 —— 401 也要带 CORS 头，否则 WebView 只能拿到
/// 不透明的网络错误，前端无法区分「未授权」与「后端没起来」。
pub fn mobile_router(state: Arc<AppState>, token: String) -> Router {
    finish(
        routes()
            .fallback(not_found::handler)
            .layer(axum::middleware::from_fn_with_state(
                token,
                mobile_token::require_token,
            ))
            .layer(mobile_cors())
            .with_state(state),
    )
}

fn mobile_cors() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(
            MOBILE_ORIGINS.map(HeaderValue::from_static),
        ))
        .allow_methods(Any)
        .allow_headers([
            axum::http::header::CONTENT_TYPE,
            axum::http::header::AUTHORIZATION,
            axum::http::HeaderName::from_static(mobile_token::TOKEN_HEADER),
        ])
}

/// 业务路由（尚未挂 CORS / 日志 / state）。
fn routes() -> Router<SharedState> {
    let api = Router::new()
        .merge(endpoints::system::router())
        .merge(endpoints::version::router())
        .merge(endpoints::loader::router())
        .merge(endpoints::java::router())
        .merge(endpoints::instance::router())
        .merge(endpoints::instance_logs::router())
        .merge(endpoints::renderers::router())
        .merge(endpoints::pojavexec::router())
        .merge(endpoints::lwjgl::router())
        .merge(endpoints::resource::router())
        .merge(endpoints::resource_center::router())
        .merge(endpoints::resource_download::router())
        .merge(endpoints::instance_files::router())
        .merge(endpoints::auth::router())
        .merge(endpoints::littleskin::router())
        .merge(endpoints::account::router())
        .merge(endpoints::skin::router())
        .merge(endpoints::modpack::router())
        .merge(endpoints::modpack_update::router())
        .merge(endpoints::announcement::router())
        .merge(endpoints::sponsors::router())
        .merge(endpoints::client_logs::router())
        .merge(endpoints::update::router())
        .merge(endpoints::log::router())
        .merge(endpoints::loganalysis::router())
        .merge(endpoints::mcmod::router())
        .merge(endpoints::launch::router())
        .merge(endpoints::license::router())
        .merge(endpoints::progress_sse::router())
        .merge(endpoints::plugin::router())
        .merge(endpoints::plugin_store::router())
        .merge(endpoints::connector::router())
        .merge(endpoints::telemetry::router())
        .merge(endpoints::sync::router())
        .merge(endpoints::world_view::router())
        .merge(endpoints::widgets::router())
        .route("/ping", get(|| async { "pong" })); // 通用存活探针

    Router::new()
        .nest("/api", api)
        // 独立日志页（非 /api，供系统级浏览器窗口直连）。
        .merge(endpoints::instance_logs::page_router())
}

/// 两种宿主共用的请求日志层（业务路由已挂好 state 与 CORS）。
fn finish(app: Router) -> Router {
    app
        // fallback 在调用方已注册于 `.layer()` 之前，CORS / 日志也会包住 404。
        // 请求日志：正常请求（<400）静默；>=400 记录 ERROR（method/uri/status/latency）。
        // 用闭包实现 OnResponse（tower-http 支持 FnOnce(&Response, Duration, &Span)），
        // 避免 tower_http 默认在 DEBUG 级为每个请求打两条日志淹没业务日志。
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(DefaultMakeSpan::new().level(Level::DEBUG))
                .on_response(
                    |response: &axum::http::Response<axum::body::Body>,
                     latency: std::time::Duration,
                     span: &tracing::Span| {
                        let status = response.status();
                        // ApiError 响应由 middleware::error_log 记录（含 code/detail/traceId），
                        // 这里只兜底非 ApiError 的错误响应，避免同一请求两条错误日志。
                        if status.as_u16() >= 400
                            && response
                                .extensions()
                                .get::<crate::error::ApiErrorMeta>()
                                .is_none()
                        {
                            // span 的 debug 输出即 `request{method=GET uri=/api/...}`，
                            // 事件落在 span 上下文内，fmt 会附加字段
                            tracing::event!(
                                parent: span,
                                Level::ERROR,
                                "request failed: status={} latency={}ms",
                                status.as_u16(),
                                latency.as_millis()
                            );
                        }
                    },
                )
                // 连接级错误（无响应）也记录 ERROR
                .on_failure(
                    |error_class: tower_http::classify::ServerErrorsFailureClass,
                     latency: std::time::Duration,
                     span: &tracing::Span| {
                        tracing::event!(
                            parent: span,
                            Level::ERROR,
                            "request failed: {error_class:?} latency={}ms",
                            latency.as_millis()
                        );
                    },
                ),
        )
        // 统一记录 ApiError 响应：method/uri/status/code/message/detail/traceId/latency。
        // 放在 TraceLayer 外层，确保能看到最终响应的 ApiErrorMeta 扩展。
        .layer(axum::middleware::from_fn(error_log::log_api_errors))
}
