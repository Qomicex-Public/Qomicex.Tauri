// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 初始化预下载 LWJGL 兼容库的状态与下载端点。

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::error::{ApiError, ApiResult};
use crate::services::lwjgl::{self, LwjglStatus};
use crate::state::SharedState;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/lwjgl/status", get(lwjgl_status))
        .route("/lwjgl/download", post(download_lwjgl))
}

async fn lwjgl_status(State(state): State<SharedState>) -> ApiResult<Json<LwjglStatus>> {
    Ok(Json(lwjgl::status(&state.http_client).await))
}

async fn download_lwjgl(State(state): State<SharedState>) -> ApiResult<Json<LwjglStatus>> {
    lwjgl::ensure_installed(&state.http_client)
        .await
        .map(Json)
        .map_err(|e| ApiError::bad_request("LWJGL_INSTALL_FAILED", e))
}
