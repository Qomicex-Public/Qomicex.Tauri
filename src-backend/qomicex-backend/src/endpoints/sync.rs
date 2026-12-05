// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 同步与云备份端点。
//!
//! 端点只做三件事：校验入参、调用 `services::sync`、映射错误。
//! 所有落盘/网络/冲突逻辑都在 service 里，这样能单测且不依赖 axum。
//!
//! 凭据处理约定：**响应里永远没有明文**。新建/修改时是单向上传（`POST` 带
//! `secret`），读取时只回掩码（用户 + 末位字符）。

use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::services::sync::config::{Direction, InstanceSyncConfig, ScheduleConfig};
use crate::services::sync::provider::Secret;
use crate::services::sync::runner::Resolution;
use crate::services::sync::secrets;
use crate::services::sync::SyncProviderConfig;
use crate::state::SharedState;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/sync/providers", get(list_providers).post(create_provider))
        .route(
            "/sync/providers/{id}",
            put(update_provider).delete(delete_provider),
        )
        .route("/sync/providers/{id}/test", post(test_provider))
        .route("/sync/config", get(get_config).put(put_config))
        .route("/sync/run", post(start_run))
        .route("/sync/run/{taskId}", get(get_run))
        .route("/sync/run/{taskId}/cancel", post(cancel_run))
        .route("/sync/snapshots", get(list_snapshots))
        .route("/sync/conflicts", post(check_conflicts))
        .route("/sync/restore", post(restore_snapshot))
        .route("/sync/history", get(get_history))
        // 这些路由能读凭据掩码、读整份配置，也能把配置与存档打包外传、
        // 往任意实例目录写盘。CORS 放行任意来源，必须靠 Origin 挡住跨站页面。
        .layer(axum::middleware::from_fn(crate::util::origin::guard_origin))
}

// =====================================================================
// DTO
// =====================================================================

/// 设置页用的 Provider 视图（凭据只给掩码）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProviderView {
    id: String,
    name: String,
    kind: String,
    enabled: bool,
    order: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// 是否已配置凭据。
    has_secret: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret: Option<secrets::MaskedSecret>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_sync_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_result: Option<String>,
}

fn to_view(cfg: &SyncProviderConfig) -> ProviderView {
    // 一次解密同时得到「有没有」与掩码（`view`），早先分别调 `has()` + `masked()`
    // 要跑两遍 100k 轮 KDF。
    let (has_secret, secret) = secrets::view(&cfg.id);
    ProviderView {
        id: cfg.id.clone(),
        name: cfg.name.clone(),
        kind: cfg.kind.clone(),
        enabled: cfg.enabled,
        order: cfg.order,
        path: cfg.path.clone(),
        url: cfg.url.clone(),
        has_secret,
        secret,
        last_sync_at: cfg.last_sync_at.clone(),
        last_result: cfg.last_result.clone(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderRequest {
    name: String,
    kind: String,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    order: i32,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    url: Option<String>,
    /// 新建/修改时一并提交的凭据。缺省 = 保持原凭据不变。
    #[serde(default)]
    secret: Option<SecretInput>,
    #[serde(default)]
    clear_secret: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SecretInput {
    #[serde(default)]
    user: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    bearer: Option<String>,
}

impl SecretInput {
    fn into_secret(self) -> Secret {
        Secret {
            user: self.user.filter(|s| !s.trim().is_empty()),
            password: self.password.filter(|s| !s.is_empty()),
            bearer: self.bearer.filter(|s| !s.trim().is_empty()),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProvidersResponse {
    providers: Vec<ProviderView>,
    /// 支持的类型（设置页下拉）。
    kinds: Vec<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncConfigResponse {
    providers: Vec<ProviderView>,
    schedule: ScheduleConfig,
    instances: Vec<InstanceSyncConfig>,
    direction: Direction,
    kinds: Vec<&'static str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncConfigRequest {
    #[serde(default)]
    schedule: Option<ScheduleConfig>,
    #[serde(default)]
    instances: Option<Vec<InstanceSyncConfig>>,
    #[serde(default)]
    direction: Option<Direction>,
    /// 顺序调整：`[{id, order}]`，未列出的保持原值。
    #[serde(default)]
    order: Option<Vec<OrderEntry>>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct OrderEntry {
    id: String,
    order: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunRequest {
    /// 要同步的目标。省略 = 全部已启用目标（按用户顺序逐个跑）。
    #[serde(default)]
    provider_ids: Option<Vec<String>>,
    #[serde(default)]
    direction: Option<Direction>,
    /// 是否包含存档（还要受每实例开关约束）。
    #[serde(default)]
    include_saves: Option<bool>,
    /// 内容没变化时跳过上传。默认 `true`（不堆重复快照）。
    #[serde(default)]
    only_when_changed: Option<bool>,
    /// 冲突裁决。有冲突时必需，否则任务以 `conflict` 结束并返回冲突清单。
    #[serde(default)]
    resolutions: Vec<Resolution>,
    /// 是否作为自动快照记录（影响保留策略）。
    #[serde(default)]
    auto: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RunResponse {
    /// 本次启动的任务 id 列表（多目标时逐个）。
    task_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotQuery {
    provider_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotListResponse {
    provider_id: String,
    snapshots: Vec<SnapshotView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotView {
    id: String,
    created_at: String,
    size: u64,
    include_saves: bool,
    entry_count: usize,
    launcher_version: String,
    auto: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RestoreRequest {
    provider_id: String,
    /// 要恢复的快照；省略 = 最新。
    #[serde(default)]
    snapshot_id: Option<String>,
    /// 只恢复这些单位；省略 = 全部。
    #[serde(default)]
    units: Option<Vec<String>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RestoreResponse {
    /// 恢复的单位或文件。
    restored: Vec<String>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConflictResponse {
    provider_id: String,
    conflicts: Vec<crate::services::sync::tracker::ConflictSummary>,
}

// =====================================================================
// Handlers: Provider 管理
// =====================================================================

async fn list_providers(State(state): State<SharedState>) -> ApiResult<Json<ProvidersResponse>> {
    let cfg = state.sync.config();
    Ok(Json(ProvidersResponse {
        providers: cfg.providers.iter().map(to_view).collect(),
        kinds: crate::services::sync::provider::supported_kinds().to_vec(),
    }))
}

fn validate_provider_request(req: &ProviderRequest) -> ApiResult<()> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request(
            "SYNC_NAME_REQUIRED",
            "同步目标需要名称",
        ));
    }
    if !crate::services::sync::provider::supported_kinds().contains(&req.kind.as_str()) {
        return Err(ApiError::bad_request(
            "SYNC_KIND_UNSUPPORTED",
            format!("不支持的同步目标类型：{}", req.kind),
        ));
    }
    match req.kind.as_str() {
        "local" if req.path.as_deref().map(str::trim).unwrap_or("").is_empty() => {
            return Err(ApiError::bad_request(
                "SYNC_PATH_REQUIRED",
                "本地备份需要选择目录",
            ));
        }
        "local" => {
            // 相对路径会落到进程工作目录，备份位置随启动方式漂移，
            // 用户下次找不到自己的快照。这里与 Provider 层同口径提前拦。
            let path = req.path.as_deref().unwrap_or("").trim();
            if !std::path::Path::new(path).is_absolute() {
                return Err(ApiError::bad_request(
                    "SYNC_PATH_NOT_ABSOLUTE",
                    format!("备份目录必须是绝对路径：{path}"),
                ));
            }
        }
        "webdav" if req.url.as_deref().map(str::trim).unwrap_or("").is_empty() => {
            return Err(ApiError::bad_request(
                "SYNC_URL_REQUIRED",
                "WebDAV 需要填写地址",
            ));
        }
        "webdav" => {
            // 就地拒绝「http 明文 + 凭据」：等到第一次同步才报错的话，
            // 用户已经以为配好了。凭据永远不会在有 https 可选时走明文。
            let url = req.url.as_deref().unwrap_or("").trim();
            let has_secret = req.secret.as_ref().is_some_and(|s| {
                s.user
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|v| !v.is_empty())
                    || s.password.as_deref().is_some_and(|v| !v.is_empty())
                    || s.bearer
                        .as_deref()
                        .map(str::trim)
                        .is_some_and(|v| !v.is_empty())
            });
            if has_secret && url.to_ascii_lowercase().starts_with("http://") {
                return Err(ApiError::bad_request(
                    "SYNC_INSECURE_TRANSPORT",
                    "WebDAV 地址是 http，凭据会以明文传输；请改用 https",
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

async fn create_provider(
    State(state): State<SharedState>,
    Json(req): Json<ProviderRequest>,
) -> ApiResult<Json<ProviderView>> {
    validate_provider_request(&req)?;
    let secret = req.secret.map(SecretInput::into_secret);
    let mut new_cfg = SyncProviderConfig::new(&req.kind, req.name.trim());
    new_cfg.enabled = req.enabled;
    new_cfg.order = req.order;
    new_cfg.path = req.path.filter(|p| !p.trim().is_empty());
    new_cfg.url = req.url.filter(|u| !u.trim().is_empty());

    let cfg = state
        .sync
        .save_config(|cfg| {
            cfg.providers.push(new_cfg.clone());
            Ok(())
        })
        .await
        .map_err(ApiError::internal)?;

    // 配置写成功后再落凭据：保证不会出现「凭据在、目标不存在」的孤儿。
    if let Some(secret) = secret {
        if let Err(e) = secrets::set(&new_cfg.id, secret) {
            // 回滚刚插入的配置，避免留下一个连凭据都配不上的空目标。
            let _ = state
                .sync
                .save_config(|cfg| {
                    cfg.providers.retain(|p| p.id != new_cfg.id);
                    Ok(())
                })
                .await;
            return Err(ApiError::internal(format!("保存凭据失败: {e}")));
        }
    }

    let created = cfg
        .provider(&new_cfg.id)
        .ok_or_else(|| ApiError::internal("保存后未能读回同步目标"))?;
    Ok(Json(to_view(created)))
}

async fn update_provider(
    State(state): State<SharedState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<ProviderRequest>,
) -> ApiResult<Json<ProviderView>> {
    validate_provider_request(&req)?;
    let secret_update = req.secret.map(SecretInput::into_secret);
    let clear = req.clear_secret;
    let name = req.name.trim().to_string();

    let cfg = state
        .sync
        .save_config(|cfg| {
            let Some(target) = cfg.providers.iter_mut().find(|p| p.id == id) else {
                return Err("SYNC_PROVIDER_NOT_FOUND".to_string());
            };
            // 类型不可变更：凭据/目录语义完全不同，改类型等于换一个目标，
            // 应该删掉重建，避免旧凭据留在新类型的目标上。
            if target.kind != req.kind {
                return Err("SYNC_KIND_IMMUTABLE".to_string());
            }
            target.name = name;
            target.enabled = req.enabled;
            target.order = req.order;
            target.path = req.path.filter(|p| !p.trim().is_empty());
            target.url = req.url.filter(|u| !u.trim().is_empty());
            Ok(())
        })
        .await
        .map_err(|e| match e.as_str() {
            "SYNC_PROVIDER_NOT_FOUND" => {
                ApiError::not_found("SYNC_PROVIDER_NOT_FOUND", "同步目标不存在")
            }
            "SYNC_KIND_IMMUTABLE" => ApiError::bad_request(
                "SYNC_KIND_IMMUTABLE",
                "同步目标类型不可修改，请新建一个目标",
            ),
            other => ApiError::internal(other.to_string()),
        })?;

    if clear {
        secrets::remove(&id).map_err(|e| ApiError::internal(format!("删除凭据失败: {e}")))?;
    } else if let Some(secret) = secret_update {
        // 按字段合并：只覆盖本次明确提供的字段，其余保留原值。
        // 这样「只改用户名」或「只改密码」都不会把另一半抹掉，
        // 也不必把密码明文回传给前端再送回来。
        secrets::merge_set(
            &id,
            secrets::SecretPatch {
                user: secret.user,
                password: secret.password,
                bearer: secret.bearer,
            },
        )
        .map_err(|e| ApiError::internal(format!("保存凭据失败: {e}")))?;
    }

    let updated = cfg
        .provider(&id)
        .ok_or_else(|| ApiError::internal("更新后未能读回同步目标"))?;
    Ok(Json(to_view(updated)))
}

async fn delete_provider(
    State(state): State<SharedState>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<serde_json::Value>> {
    state
        .sync
        .save_config(|cfg| {
            let before = cfg.providers.len();
            cfg.providers.retain(|p| p.id != id);
            if cfg.providers.len() == before {
                return Err("SYNC_PROVIDER_NOT_FOUND".to_string());
            }
            Ok(())
        })
        .await
        .map_err(|e| match e.as_str() {
            "SYNC_PROVIDER_NOT_FOUND" => {
                ApiError::not_found("SYNC_PROVIDER_NOT_FOUND", "同步目标不存在")
            }
            other => ApiError::internal(other.to_string()),
        })?;
    // 凭据与基线一并清掉：否则下次用同一个 id 重建会继承旧密码。
    //
    // 清理失败不能让用户卡住「删不掉」，也不能静默留下凭据。做法是先把待清理
    // 的 id 落盘（崩溃/失败后仍能重试），再尝试清理；成功后销账。
    // 后续任何一次删除或启动时的 `purge_pending` 都会把它清完。
    crate::services::sync::secrets::mark_pending(&id)
        .map_err(|e| ApiError::internal(format!("记录待清理凭据失败: {e}")))?;
    let mut cleanup_errors: Vec<String> = Vec::new();
    if let Err(e) = secrets::remove(&id) {
        cleanup_errors.push(format!("凭据: {e}"));
    }
    if let Err(e) = crate::services::sync::baseline::update(|state| state.forget_provider(&id)) {
        cleanup_errors.push(format!("同步基线: {e}"));
    }
    if cleanup_errors.is_empty() {
        let _ = crate::services::sync::secrets::clear_pending(&id);
        Ok(Json(serde_json::json!({ "removed": true })))
    } else {
        // 目标已从配置里删掉（这一点是成功的），只是残留清理失败；已登记待清理，
        // 下次重试。必须返回成功：早先这里返回 500，前端按失败处理并重试，而配置
        // 已经删掉，重试只会拿到 SYNC_PROVIDER_NOT_FOUND，用户永远删不干净。
        Ok(Json(serde_json::json!({
            "removed": true,
            "cleanupPending": true,
            "detail": cleanup_errors.join("；"),
        })))
    }
}

async fn test_provider(
    State(state): State<SharedState>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let cfg = state.sync.config();
    let target = cfg
        .provider(&id)
        .ok_or_else(|| ApiError::not_found("SYNC_PROVIDER_NOT_FOUND", "同步目标不存在"))?;
    match state.sync.test_provider(target).await {
        Ok(()) => Ok(Json(serde_json::json!({ "ok": true }))),
        Err(e) => Err(ApiError::bad_request("SYNC_TEST_FAILED", e)),
    }
}

// =====================================================================
// Handlers: 配置
// =====================================================================

async fn get_config(State(state): State<SharedState>) -> ApiResult<Json<SyncConfigResponse>> {
    let cfg = state.sync.config();
    Ok(Json(SyncConfigResponse {
        providers: cfg.providers.iter().map(to_view).collect(),
        schedule: cfg.schedule,
        instances: cfg.instances,
        direction: cfg.direction,
        kinds: crate::services::sync::provider::supported_kinds().to_vec(),
    }))
}

async fn put_config(
    State(state): State<SharedState>,
    Json(req): Json<SyncConfigRequest>,
) -> ApiResult<Json<SyncConfigResponse>> {
    let cfg = state
        .sync
        .save_config(|cfg| {
            if let Some(schedule) = req.schedule.clone() {
                cfg.schedule = schedule;
            }
            if let Some(instances) = req.instances.clone() {
                cfg.instances = instances;
            }
            if let Some(direction) = req.direction {
                cfg.direction = direction;
            }
            if let Some(order) = req.order.clone() {
                for entry in order {
                    if let Some(target) = cfg.providers.iter_mut().find(|p| p.id == entry.id) {
                        target.order = entry.order;
                    }
                }
            }
            Ok(())
        })
        .await
        .map_err(ApiError::internal)?;

    Ok(Json(SyncConfigResponse {
        providers: cfg.providers.iter().map(to_view).collect(),
        schedule: cfg.schedule,
        instances: cfg.instances,
        direction: cfg.direction,
        kinds: crate::services::sync::provider::supported_kinds().to_vec(),
    }))
}

// =====================================================================
// Handlers: 运行
// =====================================================================

async fn start_run(
    State(state): State<SharedState>,
    Json(req): Json<RunRequest>,
) -> ApiResult<Json<RunResponse>> {
    let cfg = state.sync.config();
    let targets: Vec<SyncProviderConfig> = match req.provider_ids {
        Some(ids) => {
            let mut list = Vec::new();
            for id in ids {
                let target = cfg.provider(&id).ok_or_else(|| {
                    ApiError::not_found("SYNC_PROVIDER_NOT_FOUND", format!("同步目标不存在：{id}"))
                })?;
                list.push(target.clone());
            }
            list
        }
        None => cfg.enabled_providers().into_iter().cloned().collect(),
    };
    if targets.is_empty() {
        return Err(ApiError::bad_request(
            "SYNC_NO_PROVIDER",
            "没有可用的同步目标，请先添加并启用",
        ));
    }
    if state.sync.task_running() {
        return Err(ApiError::conflict(
            "SYNC_BUSY",
            "已有同步任务在运行，请等待完成或取消",
        ));
    }

    let direction = req.direction.unwrap_or(cfg.direction);
    let include_saves = req.include_saves.unwrap_or(true);

    // 先把**全部**目标的 Provider 构造出来再启动任何一个。
    // 边构造边启动的话，A 已在跑、B 构造失败直接返回错误，A 的 taskId
    // 就再也没人拿得到 —— 调用方既轮询不了也取消不了。
    let mut built = Vec::with_capacity(targets.len());
    for target in targets {
        match state.sync.build_provider(&target) {
            Ok(p) => built.push((target, p)),
            Err(e) => return Err(ApiError::bad_request("SYNC_PROVIDER_CONFIG", e)),
        }
    }

    // 顺序执行：同一时刻只允许一个任务持有写入许可。
    // 并发跑两个目标会同时改本机文件、共用同一份 journal，恢复顺序无法定义。
    let queue: Vec<crate::services::sync::tracker::QueuedTarget> = built
        .into_iter()
        .map(
            |(target, provider)| crate::services::sync::tracker::QueuedTarget {
                provider_id: target.id,
                provider: Arc::from(provider),
            },
        )
        .collect();
    if queue.is_empty() {
        return Err(ApiError::bad_request(
            "SYNC_NO_PROVIDER",
            "没有可用的同步目标，请先添加并启用",
        ));
    }

    // 取写入许可必须在这里（登记任务之前）：中间留窗口的话，调度器
    // 或另一个手动请求会挤进来同时写 journal。
    let permit = state
        .sync
        .try_acquire_write()
        .ok_or_else(|| ApiError::conflict("SYNC_BUSY", "已有同步或恢复在写入，请等待完成或取消"))?;

    let task_ids = state.sync.start_sequence(
        queue,
        cfg.clone(),
        direction,
        include_saves,
        req.only_when_changed.unwrap_or(true),
        req.resolutions.clone(),
        req.auto,
        &state.instance,
        state.launch_tracker.clone(),
        permit,
    );
    Ok(Json(RunResponse { task_ids }))
}

async fn get_run(
    State(state): State<SharedState>,
    AxumPath(task_id): AxumPath<String>,
) -> ApiResult<Json<crate::services::sync::tracker::TaskSnapshot>> {
    state
        .sync
        .task(&task_id)
        .map(Json)
        .ok_or_else(|| ApiError::not_found("SYNC_TASK_NOT_FOUND", "同步任务不存在或已过期"))
}

async fn cancel_run(
    State(state): State<SharedState>,
    AxumPath(task_id): AxumPath<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let ok = state.sync.cancel_task(&task_id);
    if !ok {
        return Err(ApiError::not_found(
            "SYNC_TASK_NOT_FOUND",
            "同步任务不存在或已过期",
        ));
    }
    Ok(Json(serde_json::json!({ "cancelled": true })))
}

// =====================================================================
// Handlers: 快照 / 冲突 / 恢复
// =====================================================================

fn build_provider_by_id(
    state: &SharedState,
    provider_id: &str,
) -> ApiResult<Box<dyn crate::services::sync::provider::SyncProvider>> {
    let cfg = state.sync.config();
    let target = cfg.provider(provider_id).ok_or_else(|| {
        ApiError::not_found(
            "SYNC_PROVIDER_NOT_FOUND",
            format!("同步目标不存在：{provider_id}"),
        )
    })?;
    state
        .sync
        .build_provider(target)
        .map_err(|e| ApiError::bad_request("SYNC_PROVIDER_CONFIG", e))
}

async fn list_snapshots(
    State(state): State<SharedState>,
    Query(query): Query<SnapshotQuery>,
) -> ApiResult<Json<SnapshotListResponse>> {
    let provider = build_provider_by_id(&state, &query.provider_id)?;
    let index = crate::services::sync::catalog::load_index(provider.as_ref())
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?;
    Ok(Json(SnapshotListResponse {
        provider_id: query.provider_id,
        snapshots: index
            .snapshots
            .into_iter()
            .map(|s| SnapshotView {
                id: s.id,
                created_at: s.created_at,
                size: s.size,
                include_saves: s.include_saves,
                entry_count: s.entry_count,
                launcher_version: s.launcher_version,
                auto: s.auto,
            })
            .collect(),
    }))
}

/// 预检：只算冲突与动作，不写任何数据。
async fn check_conflicts(
    State(state): State<SharedState>,
    Json(req): Json<RunRequest>,
) -> ApiResult<Json<ConflictResponse>> {
    let provider_id = req
        .provider_ids
        .as_ref()
        .and_then(|ids| ids.first())
        .cloned()
        .ok_or_else(|| ApiError::bad_request("SYNC_PROVIDER_REQUIRED", "缺少同步目标 id"))?;

    let cfg = state.sync.config();
    let target = cfg
        .provider(&provider_id)
        .ok_or_else(|| ApiError::not_found("SYNC_PROVIDER_NOT_FOUND", "同步目标不存在"))?;
    let provider = state
        .sync
        .build_provider(target)
        .map_err(|e| ApiError::bad_request("SYNC_PROVIDER_CONFIG", e))?;

    // 预检也要读本机存档，必须与写入任务共用许可：否则此刻 `journal::apply`
    // 可能已把某个存档目录 rename 走，`collect_saves` 读到不存在的目录直接报错，
    // 用户看到的是「读取存档目录失败」这种查不出原因的错误。
    let permit = state
        .sync
        .try_acquire_write()
        .ok_or_else(|| ApiError::conflict("SYNC_BUSY", "已有同步或恢复在写入，请等待完成或取消"))?;

    let work = std::env::temp_dir().join(format!("qmx-sync-check-{}", uuid::Uuid::new_v4()));
    let include_saves = req.include_saves.unwrap_or(true);
    let keep_snapshots = cfg.schedule.keep_snapshots;
    let provider_id_for_task = provider_id.clone();
    let launch_tracker = state.launch_tracker.clone();
    // 与真正执行同口径：早先硬编码 `TwoWay`，只推/只拉配置下预检给出的冲突与
    // 动作清单和实际要跑的完全不一样。
    let direction = req.direction.unwrap_or(cfg.direction);

    // 预检要打包 + 读远端，两条都是阻塞 IO，且 `runner::run` 内部自建 runtime
    // （不能在被 runtime 驱动的线程里 `block_on`）。因此整体丢进阻塞线程池。
    //
    // 许可跟着进闭包：blocking 任务不可取消，留在 handler future 上会在客户端
    // 断开时被提前释放，而预检还在读本机存档。
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let ctx = crate::services::sync::SyncContext {
            instances: &state.instance,
            is_running: &|id: &str| launch_tracker.get_state(id).is_some(),
            launch_tracker: Some(&launch_tracker),
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut noop = |_: crate::services::sync::Stage, _: f64, _: Option<String>| {};
        let result = crate::services::sync::runner::run(
            provider.as_ref(),
            &ctx,
            &cfg,
            crate::services::sync::runner::RunParams {
                provider_id: &provider_id_for_task,
                direction,
                include_saves,
                only_when_changed: false,
                keep_snapshots,
                resolutions: Vec::new(),
                auto: false,
                dry_run: true,
            },
            &work,
            &cancel,
            &mut noop,
        );
        let _ = std::fs::remove_dir_all(&work);
        result
    })
    .await
    .map_err(|e| ApiError::internal(format!("预检线程异常: {e}")))?;

    match result {
        Ok(crate::services::sync::runner::RunResult::Preview(report)) => {
            Ok(Json(ConflictResponse {
                provider_id,
                conflicts: report
                    .conflicts
                    .into_iter()
                    .map(|c| crate::services::sync::tracker::ConflictSummary {
                        unit: c.path,
                        kind: c.kind.to_string(),
                        local_sha256: c.local_sha256,
                        remote_sha256: c.remote_sha256,
                        can_adopt_remote: c.can_adopt_remote,
                    })
                    .collect(),
            }))
        }
        // 预检模式不会返回 Done/Conflicts；出现即内部错误，不静默当成「无冲突」。
        Ok(_) => Err(ApiError::internal("预检返回了非预期的结果")),
        Err(e) => Err(ApiError::bad_request("SYNC_CHECK_FAILED", e)),
    }
}

async fn restore_snapshot(
    State(state): State<SharedState>,
    Json(req): Json<RestoreRequest>,
) -> ApiResult<Json<RestoreResponse>> {
    let provider = build_provider_by_id(&state, &req.provider_id)?;
    let index = crate::services::sync::catalog::load_index(provider.as_ref())
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?;
    let meta =
        match req.snapshot_id.as_deref() {
            Some(id) => index
                .snapshots
                .iter()
                .find(|s| s.id == id)
                .cloned()
                .ok_or_else(|| {
                    ApiError::not_found("SYNC_SNAPSHOT_NOT_FOUND", format!("快照不存在：{id}"))
                })?,
            None => index.snapshots.first().cloned().ok_or_else(|| {
                ApiError::not_found("SYNC_SNAPSHOT_NOT_FOUND", "远端还没有任何快照")
            })?,
        };

    let bytes = provider
        .get(&meta.key())
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("SYNC_SNAPSHOT_MISSING", "索引里的快照文件不存在"))?;

    // 恢复也要写入本机，必须与同步任务共用同一份写入许可：否则恢复会和
    // 正在跑的任务同时改本机文件、共用同一份 journal。
    let permit = state
        .sync
        .try_acquire_write()
        .ok_or_else(|| ApiError::conflict("SYNC_BUSY", "已有同步或恢复在写入，请等待完成或取消"))?;

    let work = std::env::temp_dir().join(format!("qmx-sync-restore-{}", uuid::Uuid::new_v4()));

    let game_dir_for_cache = state.settings.read().await.game_dir.clone();
    // 恢复要做备份/复制/解压，全是阻塞 IO，且存档动辄上百 MB：放到阻塞线程池，
    // 不占住 tokio worker（否则恢复期间所有 HTTP 请求都会排队）。
    //
    // 许可必须**跟着进闭包**：blocking 任务不可取消，若许可留在 handler future 上，
    // 客户端超时断开（恢复大存档必然超过前端 15s）会让 future 被丢弃、许可提前释放，
    // 而 `restore::execute` 还在写同一份 journal 与存档目录。
    let state_for_task = state.clone();
    let launch_tracker = state.launch_tracker.clone();
    let requested_units = req.units.clone();
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let unpacked = (|| -> Result<_, ApiError> {
            std::fs::create_dir_all(&work).map_err(|e| ApiError::internal(e.to_string()))?;
            let zip_path = work.join("snapshot.zip");
            std::fs::write(&zip_path, &bytes).map_err(|e| ApiError::internal(e.to_string()))?;
            crate::services::sync::snapshot::unpack(&zip_path, &work.join("out"))
                .map_err(|e| ApiError::bad_request("SYNC_PACKAGE_INVALID", e))
        })();
        let unpacked = match unpacked {
            Ok(u) => u,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&work);
                return Err(e);
            }
        };

        let entries: Vec<String> = match requested_units {
            Some(units) => {
                // 存档只能整份恢复：`restore::execute` 按实例 id 聚合，传
                // `saves/i1/World/level.dat` 会被解释成「替换 i1 的整个存档目录」，
                // 用户以为只恢复一个文件、实际整份存档被换掉。这里直接拒绝子路径。
                for unit in &units {
                    if let Some(rest) =
                        unit.strip_prefix(crate::services::sync::snapshot::P_SAVES_PREFIX)
                    {
                        if rest.contains('/') {
                            let _ = std::fs::remove_dir_all(&work);
                            return Err(ApiError::bad_request(
                                "SYNC_SAVES_UNIT_REQUIRED",
                                format!("存档只能按实例整份恢复，请传 saves/<instanceId>：{unit}"),
                            ));
                        }
                    }
                }
                unpacked
                    .manifest
                    .entries
                    .iter()
                    .filter(|e| {
                        let unit = crate::services::sync::sync_unit(&e.path);
                        units.iter().any(|u| u == &unit || u == &e.path)
                    })
                    .map(|e| e.path.clone())
                    .collect()
            }
            None => unpacked
                .manifest
                .entries
                .iter()
                .map(|e| e.path.clone())
                .collect(),
        };

        let unpacked_dir = unpacked.dir.clone();
        let ctx = crate::services::sync::SyncContext {
            instances: &state_for_task.instance,
            is_running: &|id: &str| launch_tracker.get_state(id).is_some(),
            launch_tracker: Some(&launch_tracker),
        };
        let result = crate::services::sync::restore::execute(&ctx, &unpacked_dir, &entries);
        let _ = std::fs::remove_dir_all(&work);
        result.map_err(ApiError::internal)
    })
    .await
    .map_err(|e| ApiError::internal(format!("恢复线程异常: {e}")))?;
    let applied = result?;

    // 恢复后重载设置，让内存中的 AppState 与磁盘一致。
    //
    // 只在设置真的被恢复时才重载：否则会用磁盘上的旧值覆盖掉恢复期间
    // 用户刚通过 PUT /settings 做的并发修改。反过来，若有 PUT /settings
    // 恰好落在重载窗口内，结果会是「用户的新值」而非恢复值 —— 那也是
    // 正确行为：`PUT /settings` 是用户显式操作，优先于后台恢复。
    if applied
        .restored_entries
        .iter()
        .any(|p| p == "settings.json")
    {
        let fresh = crate::settings::load_settings();
        *state.settings.write().await = fresh;
        state.instance.invalidate_scan_cache(&game_dir_for_cache);
    } else if applied
        .restored_entries
        .iter()
        .any(|p| p == "instances.json")
    {
        state.instance.invalidate_scan_cache(&game_dir_for_cache);
    }
    Ok(Json(RestoreResponse {
        // 只回报实际落地的内容：运行中被跳过的存档、本机不存在的实例配置
        // 都不该出现在这里，否则前端会显示「已恢复 N 项」而实际没动。
        restored: applied.restored_entries,
        warnings: applied.warnings,
    }))
}

// =====================================================================
// Handlers: 历史
// =====================================================================

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryEntry {
    provider_id: String,
    synced_at: String,
    /// 基线里的条目数（可粗略视为「上次同步了多少个文件」）。
    entry_count: usize,
}

async fn get_history(State(_state): State<SharedState>) -> ApiResult<Json<Vec<HistoryEntry>>> {
    let baseline = crate::services::sync::baseline::load();
    let mut out: Vec<HistoryEntry> = baseline
        .providers
        .iter()
        .filter_map(|(id, b)| {
            b.synced_at.as_ref().map(|at| HistoryEntry {
                provider_id: id.clone(),
                synced_at: at.clone(),
                entry_count: b.entries.len(),
            })
        })
        .collect();
    out.sort_by(|a, b| b.synced_at.cmp(&a.synced_at));
    Ok(Json(out))
}
