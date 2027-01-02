// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// panic=abort 会绕过 JNI 边界的 catch_unwind，直接终止宿主进程。
#[cfg(all(target_os = "android", panic = "abort"))]
compile_error!("Android JNI requires panic=unwind for catch_unwind");

// 桌面专用：后端 sidecar 由桌面启动器解压并拉起，移动端没有内嵌后端（issue #476）。
#[cfg(desktop)]
use std::io::{BufRead, BufReader};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(desktop)]
use std::sync::Mutex;
use tauri::Manager;

#[macro_use]
mod logger;
#[cfg(desktop)]
mod curseforge_dl;
// 移动端进程内后端宿主（ADR-146）：无 sidecar，路由跑在启动器进程里。
#[cfg(target_os = "android")]
mod android_exit_hook;
#[cfg(target_os = "android")]
mod android_updater;
#[cfg(target_os = "android")]
mod backend_host;
mod deep_link;
mod dialog_cmd;
#[cfg(target_os = "windows")]
mod dnd;
// qomicex:// 协议处理器与 ipc 命令是桌面 sidecar 的传输通道；移动端无 sidecar。
#[cfg(desktop)]
mod ipc;
#[cfg(desktop)]
mod lightweight;
#[cfg(desktop)]
mod tray;
// WASM 插件网关依赖 wasmtime，而 wasmtime 在 loongarch64 上不可用：
// wasmtime-wasi 硬依赖 async feature → wasmtime-fiber，后者的栈切换是平台相关
// 汇编，cfg_if 白名单里没有 loongarch64，直接 compile_error!。上游未支持
// （bytecodealliance/wasmtime#9612 同源问题），故该架构上整体排除插件网关，
// 其余功能不受影响。
#[cfg(all(desktop, not(target_arch = "loongarch64")))]
mod plugin_gateway;
#[cfg(desktop)]
mod updater;
mod webkit;

#[cfg(all(desktop, windows, not(debug_assertions)))]
const BACKEND: &[u8] = include_bytes!("../binaries/backend.exe");
#[cfg(all(desktop, unix, not(debug_assertions)))]
const BACKEND: &[u8] = include_bytes!("../binaries/backend");

#[cfg(all(desktop, debug_assertions))]
const BACKEND: &[u8] = &[];

// easytier 的 faketcp 在 Windows 需要 npcap 的 Packet.dll，必须与后端 exe 同目录
// （缺失时 qomicex-backend.exe 以 0xC0000135 退出）。随后端一并嵌入并解压。
#[cfg(all(desktop, windows, not(debug_assertions)))]
const PACKET_DLL: &[u8] = include_bytes!("../binaries/Packet.dll");
#[cfg(all(desktop, not(all(windows, not(debug_assertions)))))]
const PACKET_DLL: &[u8] = &[];

// easytier TUN 模式（管理员运行）在 Windows 需要 wintun.dll（运行时动态加载）。
#[cfg(all(desktop, windows, not(debug_assertions)))]
const WINTUN_DLL: &[u8] = include_bytes!("../binaries/wintun.dll");
#[cfg(all(desktop, not(all(windows, not(debug_assertions)))))]
const WINTUN_DLL: &[u8] = &[];

#[cfg(all(desktop, windows))]
const BACKEND_EXE: &str = "qomicex-backend.exe";
#[cfg(all(desktop, unix))]
const BACKEND_EXE: &str = "qomicex-backend";

#[cfg(desktop)]
struct BackendChild(Mutex<Option<std::process::Child>>);

#[cfg(desktop)]
pub(crate) fn user_temp_dir() -> std::path::PathBuf {
    #[cfg(unix)]
    {
        // Prefer the per-user runtime dir (private, 0700). Falls back to a
        // username-scoped folder under the shared /tmp so a file created by one
        // user never blocks another (e.g. normal user vs. sudo/root).
        if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR") {
            if !runtime.is_empty() {
                return std::path::PathBuf::from(runtime).join("qomicex");
            }
        }
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .unwrap_or_else(|_| "default".into());
        let mut dir = std::env::temp_dir();
        dir.push(format!("qomicex-{user}"));
        dir
    }
    #[cfg(not(unix))]
    {
        let mut dir = std::env::temp_dir();
        dir.push("qomicex");
        dir
    }
}

#[cfg(desktop)]
fn extract_backend() -> Option<std::path::PathBuf> {
    let base = user_temp_dir();
    let _ = std::fs::create_dir_all(&base);
    sweep_pid_copies(&base);
    let primary = base.join(BACKEND_EXE);

    match std::fs::write(&primary, BACKEND) {
        Ok(()) => {
            extract_sidecar_dlls(&base);
            return Some(primary);
        }
        Err(e) => tauri_log!("backend", "write to {} failed: {e}", primary.display()),
    }

    // Fallback: unique per-process file if the primary path is not writable.
    let unique = base.join(format!("{}-{}", std::process::id(), BACKEND_EXE));
    match std::fs::write(&unique, BACKEND) {
        Ok(()) => {
            extract_sidecar_dlls(&base);
            Some(unique)
        }
        Err(e) => {
            tauri_log!("backend", "write to {} failed: {e}", unique.display());
            None
        }
    }
}

/// 清理历史遗留的 `{pid}-{BACKEND_EXE}` 副本（每个约 38 MB）。主路径被仍在运行的
/// 旧后端占用时，每次启动都会写一个新副本且从不删除；正被占用的副本删除会失败，
/// 忽略即可（下次启动再清）。只匹配「纯数字 PID + 连字符 + 本名」，不碰主副本。
///
/// 只清「一小时内没被写过」的副本：另一个启动器可能刚写完自己的副本、还没 spawn，
/// 无条件清理会把它删掉（或把它踢回主路径，导致两个进程抢同一个 exe）。写入到
/// spawn 之间只有毫秒级，一小时足以区分。
const PID_COPY_STALE_AFTER: std::time::Duration = std::time::Duration::from_secs(3600);

#[cfg(desktop)]
fn sweep_pid_copies(base: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(BACKEND_EXE) else {
            continue;
        };
        let Some(pid) = stem.strip_suffix('-') else {
            continue;
        };
        if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .map(|age| age > PID_COPY_STALE_AFTER)
            .unwrap_or(false);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// 记录后端退出方式：正常退出/崩溃打退出码（Windows 崩溃码高位为 1，如
/// 0xC0000409），Unix 上被信号杀死时 `code()` 为 `None`，交给 `Debug` 输出信号，
/// 不要把 `None` 伪造成 `0xFFFFFFFF`。
#[cfg(desktop)]
fn log_backend_exit(status: std::process::ExitStatus) {
    match status.code() {
        Some(code) => tauri_log!("backend", "exited: code={code} (0x{:08X})", code as u32),
        None => tauri_log!("backend", "exited: {status:?}"),
    }
}

/// 写出后端运行时需要的同目录 DLL（Windows：Packet.dll + wintun.dll）。
#[cfg(all(desktop, windows))]
fn extract_sidecar_dlls(base: &std::path::Path) {
    if !PACKET_DLL.is_empty() {
        if let Err(e) = std::fs::write(base.join("Packet.dll"), PACKET_DLL) {
            tauri_log!("backend", "write Packet.dll failed: {e}");
        }
    }
    if !WINTUN_DLL.is_empty() {
        if let Err(e) = std::fs::write(base.join("wintun.dll"), WINTUN_DLL) {
            tauri_log!("backend", "write wintun.dll failed: {e}");
        }
    }
}

#[cfg(all(desktop, unix))]
fn extract_sidecar_dlls(_base: &std::path::Path) {}

#[cfg(desktop)]
fn spawn_backend(app: &tauri::App, pipe_name: &Option<String>) {
    if std::env::var("QOMICEX_LAUNCHER_MANAGED").is_ok() {
        tauri_log!("backend", "launcher-managed, skipping spawn");
        return;
    }
    if BACKEND.len() < 1024 {
        tauri_log!("backend", "placeholder ({} bytes), skipping", BACKEND.len());
        return;
    }
    let exe_path = match extract_backend() {
        Some(p) => p,
        None => {
            tauri_log!(
                "backend",
                "failed to extract backend to a writable location"
            );
            return;
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&exe_path, std::fs::Permissions::from_mode(0o755));
    }
    let mut cmd = std::process::Command::new(&exe_path);
    // IPC 模式（纯管道）：启动器注入管道名并禁用 TCP 监听，彻底消除端口占用
    // 冲突（旧后端残留进程抢占 127.0.0.1:5000 时新后端 bind 失败 panic 退出，
    // 管道随之消失，前端 qomicex:// 探测失败回退 HTTP 连到旧后端 → 405 版本错配）。
    // release 恒为纯 IPC（性能/安全/端口冲突考量），外部调试日志不依赖 TCP——
    // 经启动器 stdout/stderr 转发 + {BaseDir}/logs/qomicex-backend.log 实时落盘。
    if let Some(name) = pipe_name {
        cmd.env("QOMICEX_IPC_PIPE", name);
        cmd.env("QOMICEX_NO_TCP", "1");
        tauri_log!("backend", "ipc pipe: {name} (tcp disabled, ipc-only)");
    }
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());
    // 让后端知道父进程是谁：启动器崩溃 / 被任务管理器结束时，RunEvent::Exit 跑不到，
    // 后端据此自行退出（services/parent_watch.rs）。此前只靠优雅退出清理，非正常退出
    // 会累积僵尸后端，堆积后新启动器连不上自己的管道（所有 API 502）。
    cmd.env("QOMICEX_PARENT_PID", std::process::id().to_string());
    // 注意：不要给 backend 注入 QOMICEX_HOME=app_data_dir()——三平台上该目录
    // （identifier 目录 / Windows Roaming）与 backend 默认解析目录（{LocalAppData}/
    // qomicex-launcher）不一致，注入会导致老用户配置"搬家"丢失，且与 Tauri 主进程
    // 自身的 logger/plugin_gateway 解析结果分裂。backend 的 resolve_base_dir 不依赖
    // cwd，无需注入即可稳定解析（51d6529 曾因此回滚）。
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            tauri_log!("backend", "spawn failed: {e}");
            let _ = std::fs::remove_file(&exe_path);
            return;
        }
    };

    // Windows：把后端放进 KILL_ON_JOB_CLOSE 的 Job Object。启动器进程无论怎么结束
    // （优雅退出、崩溃、任务管理器强杀），内核都会立刻终止 Job 内所有进程 —— 不需要
    // 依赖后端每秒一次的父进程轮询，也就不存在最长 1 秒的残留窗口。
    //
    // 失败（权限受限、旧系统）不致命：后端自身的 parent_watch 仍然生效，只是可能晚
    // 1 秒退出。
    #[cfg(windows)]
    {
        if let Err(e) = ipc::assign_to_kill_on_close_job(child.id()) {
            tauri_log!("backend", "job object 绑定失败（回退到后端自检）: {e}");
        }
    }
    let _tag = BACKEND_EXE;
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                tauri_log!("backend:out", "{line}");
            }
        });
    }
    if let Some(err) = child.stderr.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                tauri_log!("backend:err", "{line}");
            }
        });
    }
    let state = app.state::<BackendChild>();
    *state.0.lock().unwrap() = Some(child);

    // 后端崩溃（panic abort / 爆栈 / 被第三方结束）不会留下任何提示：前端只会一直
    // 等 /api/health。这里轮询退出码并落日志，用户报告时至少能看到 0xC0000409 之类。
    {
        let handle = app.handle().clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let state = handle.state::<BackendChild>();
            let mut guard = state.0.lock().unwrap();
            let Some(child) = guard.as_mut() else { return };
            match child.try_wait() {
                Ok(Some(status)) => {
                    log_backend_exit(status);
                    return;
                }
                Ok(None) => {}
                Err(e) => {
                    tauri_log!("backend", "try_wait failed: {e}");
                    return;
                }
            }
        });
    }
    tauri_log!(
        "backend",
        "spawned: {} ({} bytes)",
        exe_path.display(),
        BACKEND.len()
    );
}

/// 解析 `--debug <port>`（或 `-d <port>`）启动参数，返回端口。非法端口提示并返回 None。
fn parse_debug_port() -> Option<u16> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--debug" || a == "-d" {
            match args.next().and_then(|v| v.parse::<u16>().ok()) {
                Some(port) if port > 0 => return Some(port),
                _ => {
                    eprintln!("[debug] --debug 需要有效端口号（1-65535），如 --debug 9223");
                    return None;
                }
            }
        }
    }
    None
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 桌面尽早注册 log crate backend；Android 需先确定数据目录，
    // 在 setup 里设置 QOMICEX_HOME 并重绑日志目录后再注册，避免落到不可写路径。
    #[cfg(not(target_os = "android"))]
    {
        logger::init_log_backend();
        tauri_log!("log", "log backend registered (level=debug)");
    }

    // WebKit 渲染回退必须早于 webview 创建（环境变量只在初始化时读取一次）。
    webkit::apply_compat_env();

    // --debug <port>：显式调试模式（第三方开发者无需源码/CLI 即可用）——开放 CDP
    // 调试端口，日志经 stderr 实时推送（logger::log_line 回显 + backend 转发）。
    // release 默认行为不变（纯 IPC），仅显式传参才启用。
    let debug_port = parse_debug_port();
    if let Some(port) = debug_port {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            format!("--remote-debugging-port={port}"),
        );
        #[cfg(target_os = "macos")]
        std::env::set_var("WEBKIT_INSPECTOR_HTTP_SERVER", format!("127.0.0.1:{port}"));
        #[cfg(target_os = "linux")]
        std::env::set_var("WEBKIT_INSPECTOR_SERVER", format!("127.0.0.1:{port}"));
        tauri_log!("debug", "CDP 调试端口开放: {port}（--debug 模式）");
    }
    // 管道名来源优先级：显式 env > release 内嵌后端默认启用；debug 占位/外部管理回落 None（前端走 HTTP）
    #[cfg(desktop)]
    let pipe_name: Option<String> = std::env::var("QOMICEX_IPC_PIPE").ok().or_else(|| {
        if BACKEND.len() >= 1024 {
            Some(ipc::pipe_name_for_pid(std::process::id()))
        } else {
            None
        }
    });
    #[cfg(desktop)]
    let pipe_shared = std::sync::Arc::new(std::sync::Mutex::new(pipe_name.clone()));

    let mut builder = tauri::Builder::default();

    // single-instance 必须是**第一个**注册的插件：插件按注册顺序执行，第二次启动
    // 必须在其余 setup 跑起来之前就被拦下并转交 argv（否则新进程会先 spawn 一个
    // 后端、再被判定为重复实例退出，留下孤儿后端与抢占的管道名）。
    // `deep-link` feature 使插件在回调前先把 argv 转交给 deep-link 插件，
    // 于是已有窗口会收到 `deep-link://new-url`，与冷启动路径汇合。
    //
    // **显式 `--debug <port>` 时不注册单实例**：那个模式的意义就是每次开新进程并把
    // CDP 端口暴露给 `qomicex debug` / Playwright（ADR-063）。CDP 端口在进程启动时
    // 由环境变量决定，无法转交给已在跑的实例——若被单实例吞掉，第二次调试会静默
    // 拿不到端口。故调试模式退化为「无单实例」，与本次改动之前的行为一致。
    #[cfg(all(desktop, not(target_os = "freebsd")))]
    if debug_port.is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            deep_link::handle_second_instance(app, &argv)
        }));
    }

    let mut builder = builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init());

    #[cfg(desktop)]
    {
        builder = builder
            .manage(BackendChild(Mutex::new(None)))
            .manage(ipc::IpcPipe(pipe_shared.clone()))
            .manage(ipc::StreamRegistry::default())
            .register_asynchronous_uri_scheme_protocol(
                "qomicex",
                ipc::make_protocol_handler(pipe_shared),
            );
    }

    #[cfg(target_os = "android")]
    {
        builder = builder.manage(backend_host::MobileBackendState::default());
    }

    let app = builder
        .manage(deep_link::PendingDeepLink::default())
        .manage(deep_link::DeepLinkRegistration::default())
        .setup(move |app| {
            #[cfg(target_os = "android")]
            {
                if let Ok(data_dir) = app.path().app_data_dir() {
                    if std::fs::create_dir_all(&data_dir).is_ok() {
                        std::env::set_var("QOMICEX_HOME", &data_dir);
                        crate::logger::set_base_dir(data_dir);
                    }
                }
                crate::logger::init_log_backend();
                tauri_log!("android", "android log backend initialized");
            }
            // 深链监听必须早于前端挂载：冷启动 URL 在此处取走并存入 PendingDeepLink，
            // 前端挂载时经 take_pending_deep_link 消费（事件在无接收方时会丢）。
            deep_link::init(app.handle());
            if let Some(w) = app.get_webview_window("main") {
                #[cfg(target_os = "windows")]
                let _ = w.set_decorations(false);
                // Windows：接管拖放，让「文本拖拽」（authlib-injector 卡片）也能进来。
                // tauri/wry 的处理器只认 CF_HDROP 文件，拖文本直接丢弃不发事件（issue #136）。
                // 由本模块同时读 CF_HDROP 与 CF_UNICODETEXT 并自行派发事件，
                // 因此下面基于 `WindowEvent::DragDrop` 的转发在 Windows 上不再触发
                // （其余平台仍走该分支）。
                #[cfg(target_os = "windows")]
                dnd::install(app.handle(), &w);
                #[cfg(desktop)]
                lightweight::install_main_window_events(&w);
            }
            #[cfg(desktop)]
            {
                if cfg!(target_os = "freebsd") {
                    tauri_log!(
                        "tray",
                        "skipped: appindicator tray is not supported on FreeBSD"
                    );
                } else {
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        tray::setup(app.handle())
                    })) {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => tauri_log!("tray", "setup failed: {e}"),
                        Err(_) => tauri_log!("tray", "setup panicked, running without tray"),
                    }
                }
                // 上次停在轻量模式：销毁启动阶段创建的 WebView，保持后台与托盘运行。
                lightweight::restore_on_startup(app.handle());
            }
            #[cfg(desktop)]
            spawn_backend(app, &pipe_name);
            // 插件网关在 loongarch64 上不编译（见文件顶部 mod 声明处的说明）。
            #[cfg(all(desktop, not(target_arch = "loongarch64")))]
            {
                let mut runtime = plugin_gateway::loader::PluginRuntime::new().unwrap();
                if let Err(e) = runtime.scan_and_load() {
                    tauri_log!("gateway", "plugin scan failed: {e:#}");
                }
                tauri::async_runtime::spawn(async move {
                    match plugin_gateway::server::start_gateway(runtime).await {
                        Ok(port) => tauri_log!("gateway", "ready on 127.0.0.1:{port}"),
                        Err(e) => tauri_log!("gateway", "start failed: {e}"),
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            webkit::webkit_compat_active,
            #[cfg(target_os = "android")]
            backend_host::backend_base_url,
            #[cfg(target_os = "android")]
            backend_host::has_public_storage_access,
            #[cfg(target_os = "android")]
            backend_host::request_public_storage_access,
            #[cfg(all(target_os = "android", debug_assertions))]
            backend_host::android_jvm_probe,
            #[cfg(target_os = "android")]
            android_updater::install_android_update,
            #[cfg(target_os = "android")]
            android_updater::update_auto_install_state,
            #[cfg(target_os = "android")]
            android_updater::stage_pending_update_install,
            #[cfg(target_os = "android")]
            android_updater::take_pending_update_install,
            #[cfg(target_os = "android")]
            android_updater::clear_pending_update_install,
            #[cfg(target_os = "android")]
            android_updater::take_pending_update_notice,
            #[cfg(target_os = "android")]
            android_updater::take_pending_update_error,
            #[cfg(desktop)]
            curseforge_dl::open_blocked_download_window,
            #[cfg(desktop)]
            curseforge_dl::close_blocked_download_window,
            dialog_cmd::pick_dialog,
            dialog_cmd::read_widget_file,
            dialog_cmd::write_widget_file,
            dialog_cmd::read_widget_data_text,
            dialog_cmd::read_widget_binary,
            dialog_cmd::run_widget_command,
            #[cfg(desktop)]
            ipc::ipc_ping,
            #[cfg(desktop)]
            ipc::ipc_stream,
            #[cfg(desktop)]
            ipc::ipc_stream_abort,
            #[cfg(desktop)]
            updater::run_updater,
            #[cfg(desktop)]
            updater::take_pending_update_notice,
            #[cfg(desktop)]
            updater::take_pending_update_error,
            #[cfg(desktop)]
            updater::update_auto_install_state,
            #[cfg(desktop)]
            updater::stage_pending_update_install,
            #[cfg(desktop)]
            updater::take_pending_update_install,
            #[cfg(desktop)]
            updater::clear_pending_update_install,
            deep_link::take_pending_deep_link,
            deep_link::complete_deep_link,
            deep_link::deep_link_status,
            deep_link::set_deep_link_enabled,
            #[cfg(desktop)]
            lightweight::enter_lightweight_mode,
            #[cfg(desktop)]
            lightweight::exit_launcher,
            #[cfg(desktop)]
            lightweight::lightweight_status,
            #[cfg(desktop)]
            lightweight::take_main_close_request,
            #[cfg(desktop)]
            lightweight::take_tray_quit_request
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        #[cfg(desktop)]
        lightweight::on_run_event(&event);
        #[cfg(desktop)]
        {
            if let tauri::RunEvent::Exit = event {
                let state = app_handle.state::<BackendChild>();
                let mut guard = state.0.lock().unwrap();
                let child = guard.take();
                drop(guard);
                if let Some(mut child) = child {
                    // 启动器退出前一刻后端已自行崩溃：状态已可取，先记退出码，别只写 killed。
                    match child.try_wait() {
                        Ok(Some(status)) => log_backend_exit(status),
                        _ => {
                            let _ = child.kill();
                            let _ = child.wait();
                            tauri_log!("backend", "killed");
                        }
                    }
                }
            }
        }
        // 移动端：后端在本进程内，退出时发 shutdown，让 axum 与同步调度器收尾。
        #[cfg(target_os = "android")]
        {
            if let tauri::RunEvent::Exit = event {
                app_handle
                    .state::<backend_host::MobileBackendState>()
                    .shutdown();
            }
        }
    });
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;

    #[test]
    fn sweep_pid_copies_removes_only_stale_pid_variants() {
        let base = std::env::temp_dir().join(format!("qomicex-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        for name in [
            "11492-qomicex-backend.exe", // 陈旧副本：应删
            "11493-qomicex-backend.exe", // 刚写入、可能尚未 spawn：应留
            "qomicex-backend.exe",
            "Packet.dll",
        ] {
            std::fs::write(base.join(name), b"x").unwrap();
        }
        let stale = std::fs::OpenOptions::new()
            .write(true)
            .open(base.join("11492-qomicex-backend.exe"))
            .unwrap();
        stale
            .set_modified(std::time::SystemTime::now() - 2 * PID_COPY_STALE_AFTER)
            .unwrap();
        drop(stale);

        sweep_pid_copies(&base);

        let left: Vec<String> = std::fs::read_dir(&base)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(!left.iter().any(|n| n.starts_with("11492-")), "{left:?}");
        assert!(left.iter().any(|n| n.starts_with("11493-")), "{left:?}");
        assert!(left.iter().any(|n| n == "qomicex-backend.exe"), "{left:?}");
        assert!(left.iter().any(|n| n == "Packet.dll"), "{left:?}");
        let _ = std::fs::remove_dir_all(&base);
    }
}
