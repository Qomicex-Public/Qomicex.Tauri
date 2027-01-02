// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

mod app;
// 开发期 `.env` 加载（issue #159 / PR #170）：`#[cfg]` 限定为 debug 专属，
// release 的凭据由 CI/发布流水线在构建期经 `CURSEFORGE_API_KEY` 注入并编译进产物，
// 不得再去读用户机器上意外存在的 `.env`（那会让发布行为依赖进程工作目录）。
#[cfg(debug_assertions)]
mod dev_env;
mod endpoints;
mod error;
mod ipc;
mod middleware;
mod models;
mod services;
#[cfg(target_os = "android")]
pub use services::plugin::EmbeddedPluginRuntime;
mod settings;
mod state;
#[cfg(test)]
mod test_support;
mod util;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;

use state::{AppState, SharedState, DEFAULT_PORT};

/// 移动宿主（ADR-146）用 `qomicex_backend::axum::serve` 自己 bind 与服务；
/// 重导出避免宿主再引入一份可能版本不同的 axum。
pub use axum;

fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    // 默认只开 info 级业务日志；tower_http 请求日志已由 TraceLayer 按 >=400 过滤，
    // 不再全局放行 debug（避免每请求两条 DEBUG 噪音）。RUST_LOG 环境变量可覆盖。
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // 格式由 `services::log_format::UnifiedFormat` 全权决定（时间戳 + 级别 + service +
    // startup_id），因此 with_ansi/with_target 这些默认格式器的选项在此不再适用；
    // 该格式器不输出任何 ANSI 转义码。
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(crate::services::trace::TraceWriter::default())
        .event_format(crate::services::log_format::UnifiedFormat)
        .try_init()
        .ok();
    // 桥接 `log` crate 事件 → tracing：connector 的 log::info/warn/error! 自动进日志体系。
    tracing_log::LogTracer::init().ok();
}

/// 本次 run_server 启动的后台任务与关闭信号。
///
/// 宿主丢弃 future 时不会执行函数尾部代码；Drop 里发 shutdown 并 abort 已登记
/// 任务，避免 TCP / 信号 / 调度器继续运行。
struct ShutdownGuard {
    tx: tokio::sync::watch::Sender<bool>,
    tasks: Vec<tokio::task::AbortHandle>,
}

impl ShutdownGuard {
    fn track(&mut self, handle: &tokio::task::JoinHandle<()>) {
        self.tasks.push(handle.abort_handle());
    }
}

impl Drop for ShutdownGuard {
    fn drop(&mut self) {
        let _ = self.tx.send(true);
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// 启动阶段跟踪：正常结束走 [`Startup::ready`]；中途 panic / 提前返回时 `Drop`
/// 补一条 `app_start_failed`，并带上当时所处的阶段 —— 否则启动卡死时无从判断卡在哪。
struct Startup {
    started: std::time::Instant,
    stage: &'static str,
    ready: bool,
}

impl Startup {
    fn begin() -> Self {
        Self {
            started: std::time::Instant::now(),
            stage: "init",
            ready: false,
        }
    }

    fn stage(&mut self, stage: &'static str) {
        self.stage = stage;
        // INFO 而非 DEBUG：启动只有 5 个阶段，日志量可忽略，但这几行是启动卡住时唯一
        // 能定位"卡在哪一步"的线索（默认级别下 DEBUG 看不见）。
        tracing::info!(
            event = "app_stage",
            stage,
            elapsed_ms = self.elapsed_ms(),
            "启动阶段"
        );
    }

    fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn ready(&mut self, listen: &str) {
        self.ready = true;
        tracing::info!(
            event = "app_ready",
            listen,
            duration_ms = self.elapsed_ms(),
            "启动完成"
        );
    }

    /// 显式失败：落一条 `app_start_failed` 并标记已收尾（避免 `Drop` 再打一条）。
    fn fail(&mut self, stage: &'static str) {
        self.stage = stage;
        self.ready = true;
        tracing::error!(
            event = "app_start_failed",
            stage,
            duration_ms = self.elapsed_ms(),
            "启动失败"
        );
    }
}

impl Drop for Startup {
    fn drop(&mut self) {
        if !self.ready {
            tracing::error!(
                event = "app_start_failed",
                stage = self.stage,
                duration_ms = self.elapsed_ms(),
                "启动失败"
            );
        }
    }
}

/// 启动环境快照：出问题时先看这一行，确认版本、路径、资源与监听方式。
fn log_app_starting(state: &AppState, port: u16, pipe: Option<&str>, tcp_enabled: bool) {
    let (total_mb, available_mb) = crate::util::sysinfo::memory();
    let settings = state.settings.try_read().ok();
    let game_dir = settings
        .as_ref()
        .map(|s| s.game_dir.clone())
        .unwrap_or_default();
    let log_level = settings
        .as_ref()
        .and_then(|s| s.log_level.clone())
        .unwrap_or_else(|| "info".to_string());
    tracing::info!(
        event = "app_starting",
        version = env!("CARGO_PKG_VERSION"),
        pid = std::process::id(),
        os = crate::util::sysinfo::os_name(),
        os_display = %crate::util::sysinfo::os_display_name(),
        arch = crate::util::sysinfo::architecture(),
        data_dir = %state.data_dir.display(),
        game_dir = %game_dir,
        home_dir = %std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        cwd = %std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default(),
        cpu = %crate::util::sysinfo::cpu_brand(),
        memory_total_mb = total_mb,
        memory_available_mb = available_mb,
        log_level = %log_level,
        tcp_enabled,
        port,
        ipc_pipe = pipe.unwrap_or(""),
        "后端启动"
    );
}

/// 启动 HTTP 后端并阻塞到 shutdown 完成。二进制入口使用这个版本：
/// 安装 tracing / 接管 stdout/stderr / 注册进程级 panic hook。
pub async fn run_server() {
    if let Err(error) = run_server_inner(true, true).await {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

/// 嵌入式入口：复用宿主已安装的 tracing subscriber，不接管 stdout/stderr，
/// 也不安装进程级 panic hook。宿主需自行处理崩溃上报与 IO；启动失败以
/// `Err` 返回，不退出宿主进程。
pub async fn run_server_embedded() -> Result<(), String> {
    run_server_inner(false, false).await
}

/// 移动端嵌入式后端挂载路由前调用：安装 tracing subscriber 与 IO 捕获，
/// 桌面 sidecar 由 `run_server_inner` 完成同一套初始化。
pub fn init_embedded_logging() {
    crate::services::trace::ensure_sinks();
    init_tracing();
    static IO_CAPTURE: std::sync::Once = std::sync::Once::new();
    IO_CAPTURE.call_once(crate::services::trace::start_io_capture);
}

/// 进程内嵌入入口（移动端 Tauri，见 ADR-146）：构建共享状态与完整路由，由宿主自行
/// bind 与 serve，后端不接管进程级生命周期（panic hook、stdout 捕获、父进程看护）。
///
/// `AppState::build()` 会 spawn 日志转发与崩溃监控等常驻任务，必须在 tokio 运行时内调用。
pub fn embedded_router() -> (SharedState, Router) {
    let state: SharedState = Arc::new(AppState::build());
    let router = app::build_router(state.clone());
    (state, router)
}

/// 移动端进程内嵌入入口（ADR-146）：路由用 CORS 白名单 + `token` 校验包住，
/// 其余与 [`embedded_router`] 相同。token 由宿主生成并交给前端，不从环境变量读。
pub fn embedded_router_with_token(token: String) -> (SharedState, Router) {
    let state: SharedState = Arc::new(AppState::build());
    let router = app::mobile_router(state.clone(), token);
    (state, router)
}

/// 嵌入宿主在 `embedded_router()` 之后调用：启动依赖 shutdown 的常驻服务
/// （当前为同步调度器）。必须在 tokio 运行时内调用。
pub fn spawn_background_services(
    state: &SharedState,
    shutdown: tokio::sync::watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    let state = state.clone();
    tokio::spawn(async move {
        crate::services::sync::service::scheduler_loop(state.sync.clone(), state, shutdown).await;
    })
}

async fn run_server_inner(capture_io: bool, install_panic_hook: bool) -> Result<(), String> {
    let mut startup = Startup::begin();

    // 控制台代码页默认 936 (GBK)，UTF-8 中文日志输出到控制台会乱码；
    // 启动即切换为 UTF-8 代码页（SetConsoleOutputCP 仅在 Windows 存在）。
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::SetConsoleOutputCP;
        const CP_UTF8: u32 = 65001;
        unsafe {
            SetConsoleOutputCP(CP_UTF8);
        }
    }

    // 开发期先从 `.env.local` / `.env` 注入环境变量（issue #159 / PR #170）：
    // `appsettings.json` 改为构建期生成后本地 dev 默认没有 CurseForge key，相关
    // 功能静默降级；`AppState::build()` 的取值顺序是「运行时环境变量非空优先，
    // 否则回退编译期嵌入值」，故必须**在它之前**加载。debug-only（见模块声明）。
    #[cfg(debug_assertions)]
    crate::dev_env::load();

    // 日志 sink 与 tracing 必须在**构建 state 之前**就位：AppState::build 里任何
    // panic 都要能落一条 app_start_failed（Startup 的 Drop）+ 原始 panic 文本
    // （stdout/stderr 捕获）。注册晚了一步，这批最早的启动事件就静默丢失。
    crate::services::trace::ensure_sinks();
    init_tracing();
    if capture_io {
        crate::services::trace::start_io_capture();
    }

    startup.stage("state");
    let state = AppState::build();
    if install_panic_hook {
        // 注册进程级 panic hook（后端崩溃 → 自动上报严重错误日志）。
        crate::services::error_report::install_panic_hook(
            state.settings.clone(),
            state.http_client.clone(),
        );
    }

    let port = std::env::var("QOMICEX_PORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(DEFAULT_PORT);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));

    // IPC 管道：QOMICEX_IPC_PIPE 设置时启用（release 由 Tauri 注入）。
    // QOMICEX_NO_TCP=1 关闭 TCP 监听（release 用，端口彻底消失）；
    // dev/CI 默认保留 TCP 兼容 curl 冒烟与测试脚本。
    let pipe_name = std::env::var("QOMICEX_IPC_PIPE").ok();
    let tcp_enabled = std::env::var("QOMICEX_NO_TCP")
        .map(|v| v != "1")
        .unwrap_or(true);
    log_app_starting(&state, port, pipe_name.as_deref(), tcp_enabled);

    // 预热 mcmod 中文名索引（首个 /mcmod/* 请求不再承担 5.5MB JSON 冷加载）。
    // 在 async 上下文里同步构建会阻塞当前 worker；这里放在 serve 之前的
    // 启动阶段执行，最坏情况只是延迟监听建立，不影响运行时请求。
    startup.stage("prewarm");
    endpoints::mcmod::prewarm();

    // 崩溃恢复：进程在「整合包原地更新」的应用阶段被杀死会留下半更新实例。
    // 扫描各实例的 update-journal.json，状态停留在 applying 的立即回滚
    // （issue #118）。必须在开始服务之前做完 —— 否则用户可能先操作到
    // 一个半更新的实例。
    startup.stage("rollback");
    let rolled_back = crate::services::modpack_update::rollback_pending_updates(&state.instance);
    if rolled_back > 0 {
        tracing::warn!(count = rolled_back, "启动时已回滚未完成的整合包更新");
    }
    // 同步写入的回滚同理：必须早于开始监听，否则用户可能读到半截的
    // 存档或配置。顺带补完上次没清掉的凭据残留。
    crate::services::sync::service::recover_startup(&state);

    // 联机中继节点：有自定义节点时，初始客户端只用「自定义 + 内建默认官方节点」
    // （`OnceLock` 初始化不能 await）。这里在 async 上下文里后台换成带**线上最新
    // 官方列表**的客户端（issue #112 评审 finding）。空闲时才换，联机中则跳过。
    endpoints::connector::spawn_startup_relay_refresh();

    // 外部管理器已拉起后端时（如 Tauri 开发期附加），可跳过自建监听逻辑的校验提示。
    startup.stage("router");
    let state = std::sync::Arc::new(state);
    let app = app::build_router(state.clone());

    // 共享 shutdown：TCP 的 graceful shutdown 与 qipc accept loop 同时退出，
    // 避免双开场景下 tcp_task 结束后 pipe_task 永久挂起（进程无法退出）。
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let shutdown_for_pipe = shutdown_rx.clone();
    let mut shutdown_guard = ShutdownGuard {
        tx: shutdown_tx.clone(),
        tasks: Vec::new(),
    };

    // 离线账户皮肤服务：独立监听 127.0.0.1 动态端口，不依赖主 TCP 监听
    // （release 用 QOMICEX_NO_TCP=1 关掉主监听）。失败只影响皮肤，不阻断启动。
    if let Err(error) = endpoints::local_yggdrasil::spawn(state.clone(), shutdown_rx.clone()).await
    {
        tracing::warn!(%error, "本地 Yggdrasil 服务启动失败，离线账户自定义皮肤不可用");
    }

    // 父进程看护：启动器崩溃 / 被任务管理器结束 / 更新器替换进程时，它来不及执行
    // RunEvent::Exit 里的 kill，后端必须自己退出。否则每遇到一次就留一个僵尸后端，
    // 堆积后新启动器连不上自己的管道，所有 API 502
    // （见 services/parent_watch.rs）。
    {
        let tx = shutdown_tx.clone();
        crate::services::parent_watch::spawn_guard_with_shutdown(
            move || {
                tracing::warn!("父进程已退出，后端随之关闭");
                let _ = tx.send(true);
            },
            shutdown_rx.clone(),
        );
    }

    // Ctrl-C 也并入同一条 shutdown 通道：无 TCP 时 main 等的是 shutdown 而不是
    // ctrl_c 本身（见下方），若这里不联动，Ctrl-C 就再也无法让后端退出。
    {
        let tx = shutdown_tx.clone();
        let task = tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                let _ = tx.send(true);
            }
        });
        shutdown_guard.track(&task);
    }

    startup.stage("listen");
    let tcp_task = if tcp_enabled {
        let listener = match tokio::net::TcpListener::bind(&addr).await {
            Ok(listener) => listener,
            Err(error) => {
                startup.fail("listen");
                return Err(format!("绑定后端监听地址 {addr} 失败: {error}"));
            }
        };
        tracing::info!("qomicex-backend listening on http://{addr}");
        let app = app.clone();
        let shutdown_for_tcp = shutdown_rx.clone();
        Some(tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let mut rx = shutdown_for_tcp;
                    if !*rx.borrow() {
                        let _ = rx.changed().await;
                    }
                })
                .await
                .expect("axum server error");
        }))
    } else {
        None
    };

    if let Some(task) = tcp_task.as_ref() {
        shutdown_guard.track(task);
    }

    let listen = match (tcp_enabled, pipe_name.as_deref()) {
        (true, Some(p)) => format!("http://{addr} + ipc:{p}"),
        (true, None) => format!("http://{addr}"),
        (false, Some(p)) => format!("ipc:{p}"),
        (false, None) => "none".to_string(),
    };

    // qipc 的 socket/管道在 task 内建立，绑定失败必须算**启动失败**：
    // 先等 task 给出「已监听」信号再报 app_ready，否则日志里会是
    // 「启动完成」紧跟一条「qipc server failed」，而 release 只有 IPC 一条通道，
    // 后端实际不可用。
    let (ipc_ready_tx, ipc_ready_rx) = tokio::sync::oneshot::channel::<()>();
    let has_ipc = pipe_name.is_some();
    let pipe_task = pipe_name.map(|name| {
        let app = app.clone();
        tokio::spawn(async move {
            match ipc::serve_with_ready(app, name, shutdown_for_pipe, Some(ipc_ready_tx)).await {
                Ok(()) => {}
                Err(e) => tracing::error!(
                    event = "qipc_server_failed",
                    err = %e,
                    "qipc server failed"
                ),
            }
        })
    });
    if let Some(task) = pipe_task.as_ref() {
        shutdown_guard.track(task);
    }
    if has_ipc && ipc_ready_rx.await.is_err() {
        startup.fail("listen");
        let _ = shutdown_tx.send(true);
        return Err("qipc server failed to bind".to_string());
    }
    startup.ready(&listen);

    // 同步调度器：读取 `QML/sync.json` 的计划，到点在后台起同步任务。
    // 启动时先做一次 journal 自愈（回滚上次被强杀的写入），
    // 因此必须在 `app_ready` 之后、进程退出之前运行。
    {
        let task = spawn_background_services(&state, shutdown_rx.clone());
        shutdown_guard.track(&task);
    }

    drop(app);

    if !tcp_enabled {
        // 无 TCP 时没有 axum 的 graceful shutdown 作为等待点，但**不能直接 await
        // ctrl_c**：父进程消失时看护发的是 shutdown 信号，Ctrl-C 永远不会来，main
        // 会滞留在这一行，进程不退出（服务已停但进程还在 —— 正是要消除的僵尸形态）。
        // 这里改为等 shutdown 通道，把 Ctrl-C 也并入同一个信号源。
        let mut rx = shutdown_rx.clone();
        if !*rx.borrow() {
            let _ = rx.changed().await;
        }
    }
    if let Some(t) = tcp_task {
        t.await.expect("axum server error");
    }
    if let Some(t) = pipe_task {
        t.await.ok();
    }
    Ok(())
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn unfinished_startup_logs_app_start_failed_with_stage() {
        let out = crate::services::log_format::test_support::capture(|| {
            let mut startup = Startup::begin();
            startup.stage("listen");
            // 未调用 ready() 即离开作用域 = 启动失败
        });
        assert!(out.contains("ERROR [backend]"), "{out}");
        assert!(out.contains("event=app_start_failed"), "{out}");
        assert!(out.contains("stage=listen"), "{out}");
        assert!(out.contains("duration_ms="), "{out}");
    }

    #[test]
    fn ready_startup_skips_the_failure_line() {
        let out = crate::services::log_format::test_support::capture(|| {
            let mut startup = Startup::begin();
            startup.stage("listen");
            startup.ready("http://127.0.0.1:5000");
        });
        assert!(out.contains("event=app_ready"), "{out}");
        assert!(!out.contains("app_start_failed"), "{out}");
    }
}

#[cfg(test)]
mod embedded_router_tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    const TEST_TOKEN: &str = "test-token";

    /// 嵌入路由不绑定端口也能把请求走完（#478 PR1）。
    #[tokio::test]
    async fn health_is_served_without_binding_a_port() {
        let (_state, app) = super::embedded_router();
        let response = app
            .oneshot(Request::get("/api/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    /// 移动端路由：header token 与 query token 都放行，缺失/错误都 401（#478 PR2）。
    #[tokio::test]
    async fn mobile_router_requires_the_token() {
        let (_state, app) = super::embedded_router_with_token(TEST_TOKEN.to_string());
        let status = |builder: Request<Body>| {
            let app = app.clone();
            async move { app.oneshot(builder).await.unwrap().status() }
        };

        assert_eq!(
            status(
                Request::get("/api/health")
                    .header("x-qml-token", TEST_TOKEN)
                    .body(Body::empty())
                    .unwrap()
            )
            .await,
            StatusCode::OK
        );
        assert_eq!(
            status(
                Request::get(format!("/api/health?token={TEST_TOKEN}"))
                    .body(Body::empty())
                    .unwrap()
            )
            .await,
            StatusCode::OK
        );
        assert_eq!(
            status(Request::get("/api/health").body(Body::empty()).unwrap()).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            status(
                Request::get("/api/health")
                    .header("x-qml-token", "wrong")
                    .body(Body::empty())
                    .unwrap()
            )
            .await,
            StatusCode::UNAUTHORIZED
        );
        // 401 也必须带 CORS 头，否则移动端 WebView 读不到状态码。
        let response = app
            .clone()
            .oneshot(
                Request::get("/api/health")
                    .header("origin", "http://tauri.localhost")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response
                .headers()
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some("http://tauri.localhost")
        );
    }

    /// CORS 预检（无 token）必须放行并回白名单头；日志页把 token 带进 EventSource。
    #[tokio::test]
    async fn mobile_router_preflight_and_log_page_carry_the_token() {
        let (_state, app) = super::embedded_router_with_token(TEST_TOKEN.to_string());

        let preflight = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("OPTIONS")
                    .uri("/api/health")
                    .header("origin", "http://tauri.localhost")
                    .header("access-control-request-method", "GET")
                    .header("access-control-request-headers", "x-qml-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(preflight.status(), StatusCode::OK);
        let allowed_headers = preflight
            .headers()
            .get("access-control-allow-headers")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        assert!(allowed_headers.contains("x-qml-token"), "{allowed_headers}");

        let page = app
            .oneshot(
                Request::get(format!("/logs-view/demo?token={TEST_TOKEN}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(page.status(), StatusCode::OK);
        let html = axum::body::to_bytes(page.into_body(), 64 * 1024)
            .await
            .unwrap();
        let html = String::from_utf8_lossy(&html);
        assert!(
            html.contains(&format!("var token = \"{TEST_TOKEN}\"")),
            "日志页必须把 token 传给 EventSource: {html}"
        );
    }

    /// 真实 TCP 上跑一遍（等价 Tauri 宿主的 bind + serve 路径）。
    #[tokio::test]
    async fn mobile_router_serves_over_real_tcp() {
        let (_state, app) = super::embedded_router_with_token(TEST_TOKEN.to_string());
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("axum server error");
        });

        let client = reqwest::Client::new();
        let ok = client
            .get(format!("http://{addr}/api/health"))
            .header("x-qml-token", TEST_TOKEN)
            .send()
            .await
            .expect("request");
        assert_eq!(ok.status(), 200);
        let unauthorized = client
            .get(format!("http://{addr}/api/health"))
            .send()
            .await
            .expect("request");
        assert_eq!(unauthorized.status(), 401);

        server.abort();
    }
}
