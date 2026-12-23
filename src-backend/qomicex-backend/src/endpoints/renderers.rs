// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android 渲染器清单与下载端点。

use axum::extract::{Path as AxumPath, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::services::renderers::{self, RendererLicense, RendererPackage};
use crate::state::SharedState;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/renderer", get(list_renderers))
        .route("/renderer/{id}/download", post(download_renderer))
}

#[derive(Serialize)]
struct RendererListResponse {
    data: Vec<RendererPackage>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RendererDownloadResponse {
    dir: String,
    lib_path: String,
    version: String,
    license: RendererLicense,
}

async fn list_renderers(State(state): State<SharedState>) -> ApiResult<Json<RendererListResponse>> {
    Ok(Json(RendererListResponse {
        data: renderers::list(&state.http_client).await,
    }))
}

#[derive(Deserialize, Default)]
struct RendererDownloadQuery {
    #[serde(default)]
    force: bool,
}

async fn download_renderer(
    State(state): State<SharedState>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<RendererDownloadQuery>,
) -> ApiResult<Json<RendererDownloadResponse>> {
    let id = id.trim();
    if id.is_empty() {
        return Err(ApiError::bad_request(
            "RENDERER_ID_REQUIRED",
            "渲染器 id 不能为空",
        ));
    }
    let installed = if query.force {
        renderers::ensure_installed_force(&state.http_client, id).await
    } else {
        renderers::ensure_installed_online(&state.http_client, id).await
    }
    .map_err(|e| ApiError::bad_request("RENDERER_INSTALL_FAILED", e))?;
    Ok(Json(RendererDownloadResponse {
        dir: installed.dir.to_string_lossy().into_owned(),
        lib_path: installed.lib_path.to_string_lossy().into_owned(),
        version: installed.version,
        license: installed.license,
    }))
}
