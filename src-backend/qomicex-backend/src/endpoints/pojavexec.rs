// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android POJAVEXEC 原生库清单与状态端点。

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Serialize;

use crate::error::{ApiError, ApiResult};
use crate::services::pojavexec::{self, PojavexecPackage, Status};
use crate::state::SharedState;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/pojavexec", get(list_pojavexec))
        .route("/pojavexec/status", get(pojavexec_status))
        .route("/pojavexec/download", post(download_pojavexec))
}

#[derive(Serialize)]
struct PojavexecListResponse {
    data: Vec<PojavexecPackage>,
}

async fn list_pojavexec(
    State(state): State<SharedState>,
) -> ApiResult<Json<PojavexecListResponse>> {
    Ok(Json(PojavexecListResponse {
        data: pojavexec::list(&state.http_client).await,
    }))
}

async fn pojavexec_status(State(state): State<SharedState>) -> ApiResult<Json<Status>> {
    Ok(Json(pojavexec::status(&state.http_client).await))
}

async fn download_pojavexec(State(state): State<SharedState>) -> ApiResult<Json<Status>> {
    let installed = pojavexec::ensure_installed_online(&state.http_client)
        .await
        .map_err(|e| ApiError::bad_request("POJAVEXEC_INSTALL_FAILED", e))?
        .ok_or_else(|| {
            ApiError::bad_request("POJAVEXEC_UNAVAILABLE", "当前平台不需要 POJAVEXEC")
        })?;
    Ok(Json(Status {
        installed: true,
        version: Some(installed.version),
        path: Some(installed.path.to_string_lossy().into_owned()),
        license: Some(installed.license),
    }))
}
