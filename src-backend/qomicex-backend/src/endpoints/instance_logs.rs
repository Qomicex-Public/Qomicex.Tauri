// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 实时游戏日志端点（对应「测试游戏」的功能：启动后另开独立日志窗口）。
//!
//! - `GET /api/instance/{id}/logs`        — 返回该实例已缓冲的历史日志 `{ lines }`。
//! - `GET /api/instance/{id}/logs/stream` — SSE 实时流：先发 `{type:"snapshot"}`（全量历史，
//!   供重连去重），随后逐行发 `{type:"line"}`。
//! - `POST /api/instance/{id}/logs/export` — 把日志窗口当前视图的正文写入用户选定路径。
//! - `GET /logs-view/{id}`                — 后端托管的独立日志页（供前端 `window.open`
//!   另开系统级浏览器窗口，直连后端 SSE，无需重载整个启动器 SPA）。

use std::convert::Infallible;
use std::path::Path;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Path as AxumPath, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc};

use crate::error::{ApiError, ApiResult};
use crate::middleware::mobile_token::MobileToken;
use crate::services::game_log::GameLogEntry;
use crate::state::SharedState;
use crate::util::origin::is_local_origin;

/// SSE 心跳间隔（保持清爽，避免链路空闲被中间层掐断）。
const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(15);
/// 内部 mpsc 通道容量。
const CHANNEL_CAP: usize = 64;
/// 导出请求体上限：前端最多带 5000 行，长堆栈日志远超 axum 默认的 2 MiB。
const EXPORT_BODY_LIMIT: usize = 16 * 1024 * 1024;

/// /api 下的路由（合并进 `/api` nest）。
pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/instance/{id}/logs", get(logs_history))
        .route("/instance/{id}/logs/stream", get(logs_stream))
        .route(
            "/instance/{id}/logs/export",
            post(export_logs).layer(DefaultBodyLimit::max(EXPORT_BODY_LIMIT)),
        )
}

/// 顶层路由（非 /api）：独立日志页。
pub fn page_router() -> Router<SharedState> {
    Router::new().route("/logs-view/{id}", get(log_view_page))
}

/// GET /api/instance/{id}/logs — 历史日志（JSON `{ instanceId, running, lines }`）。
async fn logs_history(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<Json<LogsHistoryResponse>> {
    let lines = state.game_log.history(&instance_id);
    let running = state
        .launch_tracker
        .get_progress(&instance_id)
        .map(|p| p.stage == "running")
        .unwrap_or(false);
    Ok(Json(LogsHistoryResponse {
        instance_id,
        running,
        lines,
    }))
}

/// POST /api/instance/{id}/logs/export — 把日志正文写入用户经保存对话框选定的路径。
///
/// 导出范围（搜索词 + 等级筛选）只存在于前端窗口状态，后端无法复刻，
/// 故正文由前端拼好后传回，这里只负责落盘。
async fn export_logs(
    headers: axum::http::HeaderMap,
    AxumPath(instance_id): AxumPath<String>,
    Json(body): Json<ExportLogsRequest>,
) -> ApiResult<Json<ExportLogsResponse>> {
    if instance_id.trim().is_empty() {
        return Err(ApiError::bad_request("BAD_REQUEST", "instance id required"));
    }
    // 该端点能写任意路径，必须挡掉外部网页的跨站请求（Tauri 内请求不带 Origin 或是本机来源）。
    if let Some(origin) = headers
        .get(axum::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok())
    {
        if !is_local_origin(origin) {
            return Err(ApiError::forbidden(
                "EXPORT_ORIGIN_REJECTED",
                "该操作仅允许在启动器内调用",
            ));
        }
    }
    if crate::services::android_uri::is_content_uri(&body.dest) {
        crate::services::android_uri::write_bytes_to_uri(&body.dest, body.content.as_bytes())
            .await
            .map_err(|e| ApiError::bad_request("COPY_FAILED", e))?;
        return Ok(Json(ExportLogsResponse { path: body.dest }));
    }
    // 目标可能是慢盘/网络盘：同步 IO 放阻塞线程池，避免占住 Tokio worker。
    let dest = body.dest.clone();
    tokio::task::spawn_blocking(move || write_log_file(&dest, &body.content))
        .await
        .map_err(|e| ApiError::internal(format!("log export task failed: {e}")))??;
    Ok(Json(ExportLogsResponse { path: body.dest }))
}

/// 写导出文件；保存对话框可能给出尚不存在的子目录，先建父目录。
///
/// 先写同目录临时文件再 rename：`File::create` 会先截断，写一半失败就毁掉
/// 用户已有的同名文件。
fn write_log_file(dest: &str, content: &str) -> std::io::Result<()> {
    let dest_path = Path::new(dest);
    if let Some(parent) = dest_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let tmp = dest_path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
    std::fs::write(&tmp, content)?;
    if let Err(e) = std::fs::rename(&tmp, dest_path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// GET /api/instance/{id}/logs/stream — SSE 实时日志。
async fn logs_stream(
    State(state): State<SharedState>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<impl IntoResponse> {
    let game_log = state.game_log.clone();

    // 订阅实时通道（按需创建缓冲，启动早期打开窗口也合法）。
    let mut rx = game_log.subscribe(&instance_id);

    let (tx, channel_rx) = mpsc::channel::<Option<Result<Event, Infallible>>>(CHANNEL_CAP);

    tokio::spawn(async move {
        // 1) 先发快照（全量历史），供页面初始回显 / 重连去重。
        let snapshot = serde_json::json!({
            "type": "snapshot",
            "lines": game_log.history(&instance_id),
        });
        let snapshot_event = Event::default().data(snapshot.to_string());
        if tx.send(Some(Ok(snapshot_event))).await.is_err() {
            return;
        }
        // 2) 实时转发逐行输出。
        loop {
            match rx.recv().await {
                Ok(entry) => {
                    let payload = serde_json::json!({
                        "type": "line",
                        "entry": entry,
                    });
                    let event = Event::default().data(payload.to_string());
                    if tx.send(Some(Ok(event))).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
            // sender 被丢弃（客户端断开）时结束。
            if tx.is_closed() {
                break;
            }
        }
        let _ = tx.send(None).await;
    });

    let stream = mpsc_stream(channel_rx);
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(KEEP_ALIVE_INTERVAL)))
}

/// 把 mpsc 可选事件序列转成 SSE `Stream`（`None` 结束）。
fn mpsc_stream(
    rx: mpsc::Receiver<Option<Result<Event, Infallible>>>,
) -> impl futures::stream::Stream<Item = Result<Event, Infallible>> + Send + 'static {
    futures::stream::unfold(rx, |mut rx| async move {
        match rx.recv().await {
            Some(Some(item)) => Some((item, rx)),
            Some(None) | None => None,
        }
    })
}

/// GET /logs-view/{id} — 独立日志页（自包含 HTML，直连后端 SSE）。
///
/// 移动端该页面本身也受 token 保护：页面用 `?token=` 打开，内联脚本里的
/// `EventSource` 必须带上同一个 token（`EventSource` 不能设置请求头）。
async fn log_view_page(
    token: Option<axum::Extension<MobileToken>>,
    AxumPath(instance_id): AxumPath<String>,
) -> ApiResult<Html<String>> {
    let id = instance_id.trim().to_string();
    if id.is_empty() {
        return Err(ApiError::bad_request("BAD_REQUEST", "instance id required"));
    }
    let page = log_page_html(&id, token.map(|axum::Extension(MobileToken(t))| t));
    Ok(Html(page))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LogsHistoryResponse {
    instance_id: String,
    running: bool,
    lines: Vec<GameLogEntry>,
}

#[derive(Deserialize)]
struct ExportLogsRequest {
    /// 用户经系统保存对话框选定的绝对路径。
    dest: String,
    /// 前端格式化好的日志正文（UTF-8 纯文本）。
    content: String,
}

#[derive(Serialize)]
struct ExportLogsResponse {
    path: String,
}

/// 构建自包含的日志页 HTML。使用 `textContent` 渲染日志行以避免注入。
///
/// `token` 是中间件校验通过的值（本进程自己生成的随机串），仍按 JSON 字面量
/// 转义后嵌进脚本，避免以后 token 形态变化时破坏 `<script>`。
fn log_page_html(instance_id: &str, token: Option<String>) -> String {
    format!(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>实时游戏日志</title>
<style>
  * {{ box-sizing: border-box; }}
  html, body {{ margin: 0; height: 100%; background: #0d1117; color: #c9d1d9;
    font: 13px/1.5 Consolas, Menlo, "Courier New", monospace; }}
  body {{ display: flex; flex-direction: column; }}
  .bar {{ display: flex; align-items: center; gap: 12px; padding: 8px 14px;
    border-bottom: 1px solid #30363d; background: #161b22; flex: 0 0 auto; }}
  .title {{ font-size: 14px; font-weight: 600; }}
  .status {{ font-size: 12px; color: #8b949e; }}
  .status.ok {{ color: #3fb950; }}
  .spacer {{ flex: 1; }}
  button {{ background: #21262d; border: 1px solid #30363d; color: #c9d1d9;
    border-radius: 6px; padding: 4px 12px; font-size: 12px; cursor: pointer; }}
  button:hover {{ background: #30363d; }}
  #log {{ flex: 1; overflow: auto; padding: 10px 14px; white-space: pre-wrap;
    word-break: break-all; }}
  .line.err {{ color: #f85149; }}
</style>
</head>
<body>
  <div class="bar">
    <span class="title">实时游戏日志</span>
    <span class="status" id="status">连接中...</span>
    <span class="spacer"></span>
    <button id="close">关闭窗口</button>
  </div>
  <div id="log"></div>
<script>
  var id = {id_json};
  var token = {token_json};
  var logEl = document.getElementById('log');
  var statusEl = document.getElementById('status');
  function append(stream, ts, text) {{
    var div = document.createElement('div');
    div.className = 'line' + (stream === 'err' ? ' err' : '');
    div.textContent = '[' + ts + '] [' + (stream === 'err' ? 'ERR' : 'OUT') + '] ' + text;
    logEl.appendChild(div);
    requestAnimationFrame(function () {{ logEl.scrollTop = logEl.scrollHeight; }});
  }}
  function reset() {{ logEl.textContent = ''; }}
  var es = new EventSource('/api/instance/' + encodeURIComponent(id) + '/logs/stream'
    + (token ? '?token=' + encodeURIComponent(token) : ''));
  es.onopen = function () {{ statusEl.textContent = '● 已连接'; statusEl.className = 'status ok'; }};
  es.onmessage = function (e) {{
    try {{
      var d = JSON.parse(e.data);
      if (d.type === 'snapshot') {{
        reset();
        (d.lines || []).forEach(function (l) {{ append(l.stream, l.timestamp, l.text); }});
      }} else if (d.type === 'line') {{
        append(d.entry.stream, d.entry.timestamp, d.entry.text);
      }}
    }} catch (_) {{}}
  }};
  es.onerror = function () {{ statusEl.textContent = '○ 连接断开（自动重连）'; statusEl.className = 'status'; }};
  document.getElementById('close').addEventListener('click', function () {{
    es.close(); window.close();
  }});
</script>
</body>
</html>"#,
        id_json = serde_json::to_string(instance_id).unwrap_or_else(|_| "\"\"".to_string()),
        token_json = serde_json::to_string(&token).unwrap_or_else(|_| "null".to_string()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_log_file_creates_parent_dirs_and_keeps_utf8() {
        let dir = std::env::temp_dir().join(format!("qomicex-log-export-{}", uuid::Uuid::new_v4()));
        let dest = dir.join("nested").join("game.log");
        let content = "[12:00:00] INFO  中文日志\n";

        write_log_file(&dest.to_string_lossy(), content).expect("写入成功");

        assert_eq!(std::fs::read_to_string(&dest).unwrap(), content);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 覆盖已有文件不能留下半截内容或临时文件（先写临时文件再 rename）。
    #[test]
    fn write_log_file_replaces_existing_and_leaves_no_temp() {
        let dir = std::env::temp_dir().join(format!("qomicex-log-export-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("game.log");
        std::fs::write(&dest, "old").unwrap();

        write_log_file(&dest.to_string_lossy(), "new").expect("覆盖成功");

        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "new");
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["game.log".to_string()], "不应残留临时文件");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
