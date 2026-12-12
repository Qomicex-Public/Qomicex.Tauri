// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 年度总结端点：读取本地活动日志，按年过滤后返回原始记录。
//!
//! 只做按年过滤与简单汇总；详细聚合在前端纯函数里做，便于测试。

use axum::extract::Query;
use axum::routing::{delete, get};
use axum::{Json, Router};
use chrono::Datelike;
use serde::{Deserialize, Serialize};

use crate::error::ApiResult;
use crate::services::activity_log::{self, DownloadRecord, SessionRecord};
use crate::state::SharedState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct YearQuery {
    year: Option<i32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct YearReview {
    year: i32,
    sessions: Vec<SessionRecord>,
    downloads: Vec<DownloadRecord>,
    /// 该年最早一条记录的日期（`YYYY-MM-DD`），页面据此说明统计区间。
    collected_from: Option<String>,
}

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/year-review", get(get_year_review))
        .route("/year-review/years", get(get_years))
        .route("/year-review/data", delete(clear_data))
}

fn record_year(ts: &str) -> Option<i32> {
    chrono::DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|t| t.with_timezone(&chrono::Utc).date_naive().year())
}

fn record_date(ts: &str) -> Option<chrono::NaiveDate> {
    chrono::DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|t| t.with_timezone(&chrono::Utc).date_naive())
}

async fn get_year_review(Query(q): Query<YearQuery>) -> ApiResult<Json<YearReview>> {
    let year = q
        .year
        .unwrap_or_else(|| chrono::Utc::now().date_naive().year());

    let sessions: Vec<SessionRecord> = activity_log::read_sessions()
        .into_iter()
        .filter(|s| record_year(&s.started_at) == Some(year))
        .collect();
    let downloads: Vec<DownloadRecord> = activity_log::read_downloads()
        .into_iter()
        .filter(|d| record_year(&d.completed_at) == Some(year))
        .collect();

    let earliest = sessions
        .iter()
        .filter_map(|s| record_date(&s.started_at))
        .chain(
            downloads
                .iter()
                .filter_map(|d| record_date(&d.completed_at)),
        )
        .min()
        .map(|d| d.format("%Y-%m-%d").to_string());

    Ok(Json(YearReview {
        year,
        sessions,
        downloads,
        collected_from: earliest,
    }))
}

async fn get_years() -> ApiResult<Json<Vec<i32>>> {
    let mut years: Vec<i32> = activity_log::read_sessions()
        .iter()
        .filter_map(|s| record_year(&s.started_at))
        .chain(
            activity_log::read_downloads()
                .iter()
                .filter_map(|d| record_year(&d.completed_at)),
        )
        .collect();
    years.sort_unstable();
    years.dedup();
    years.reverse();
    Ok(Json(years))
}

async fn clear_data() -> ApiResult<Json<serde_json::Value>> {
    activity_log::clear_all();
    Ok(Json(serde_json::json!({ "cleared": true })))
}
