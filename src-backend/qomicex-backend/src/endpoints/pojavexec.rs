// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android POJAVEXEC 原生库清单与状态端点。

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;

use crate::error::ApiResult;
use crate::services::pojavexec::{self, PojavexecPackage, Status};
use crate::state::SharedState;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/pojavexec", get(list_pojavexec))
        .route("/pojavexec/status", get(pojavexec_status))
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
