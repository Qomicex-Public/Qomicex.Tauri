// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 移动端进程内后端宿主（ADR-146）：token 生成、回环监听、生命周期与前端入口。
//!
//! 只在 mobile 编译；桌面 sidecar 逻辑见 `lib.rs` 的 `spawn_backend`。

use std::time::Duration;

use qomicex_backend::axum;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{watch, Mutex};

/// 健康检查窗口。bind 之后路由通常已就绪；超时即判启动失败，不返回半可用 URL。
const HEALTH_CHECK_TIMEOUT: Duration = Duration::from_millis(500);

struct RunningBackend {
    base_url: String,
    token: String,
    shutdown_tx: watch::Sender<bool>,
}

impl RunningBackend {
    fn endpoint(&self) -> BackendEndpoint {
        BackendEndpoint {
            base_url: self.base_url.clone(),
            token: self.token.clone(),
        }
    }
}

/// 懒初始化状态。`init` 只用于串行化首次启动 —— 并发 invoke 不能起两个服务。
#[derive(Default)]
pub struct MobileBackendState {
    running: std::sync::Mutex<Option<RunningBackend>>,
    init: Mutex<()>,
}

impl MobileBackendState {
    fn endpoint(&self) -> Option<BackendEndpoint> {
        self.running
            .lock()
            .unwrap()
            .as_ref()
            .map(RunningBackend::endpoint)
    }

    /// `RunEvent::Exit` 时通知 axum graceful shutdown 与后台服务。不等待完成：
    /// 进程马上就结束，这里只避免任务在退出瞬间继续写盘。
    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.running.lock() {
            if let Some(running) = guard.take() {
                let _ = running.shutdown_tx.send(true);
            }
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendEndpoint {
    base_url: String,
    token: String,
}

/// 前端 `initApiTransport` 在移动端调用：返回进程内后端的 base URL 与 token。
#[tauri::command]
pub async fn backend_base_url(
    app: tauri::AppHandle,
    state: tauri::State<'_, MobileBackendState>,
) -> Result<BackendEndpoint, String> {
    if let Some(endpoint) = state.endpoint() {
        return Ok(endpoint);
    }
    let _init = state.init.lock().await;
    if let Some(endpoint) = state.endpoint() {
        return Ok(endpoint);
    }
    let running = start(&app).await?;
    let endpoint = running.endpoint();
    *state.running.lock().unwrap() = Some(running);
    Ok(endpoint)
}

/// 后端数据目录：Android 没有 `LocalAppData`，必须显式指向应用私有目录，
/// 否则 `settings::resolve_base_dir()` 会落到不可写路径。
fn prepare_home(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    use tauri::Manager;
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("解析应用数据目录失败: {error}"))?;
    std::fs::create_dir_all(&data_dir).map_err(|error| format!("创建数据目录失败: {error}"))?;
    std::env::set_var("QOMICEX_HOME", &data_dir);
    Ok(data_dir)
}

async fn start(app: &tauri::AppHandle) -> Result<RunningBackend, String> {
    let data_dir = prepare_home(app)?;
    #[cfg(target_os = "android")]
    {
        match android_storage_access::call_string("publicGamesDir").await {
            Ok(dir) if !dir.trim().is_empty() => {
                std::env::set_var("QOMICEX_PUBLIC_GAMES_DIR", dir);
            }
            Ok(_) => {}
            Err(error) => log::warn!("[backend-host] resolve public games dir failed: {error}"),
        }
    }
    let token = uuid::Uuid::new_v4().simple().to_string();
    qomicex_backend::init_embedded_logging();
    let (state, router) = qomicex_backend::embedded_router_with_token(token.clone());
    #[cfg(all(
        target_os = "android",
        any(target_arch = "aarch64", target_arch = "x86_64")
    ))]
    match tokio::task::spawn_blocking(crate::plugin_gateway::loader::PluginRuntime::load).await {
        Ok(Ok(runtime)) => state.plugin_gateway.attach(runtime),
        Ok(Err(error)) => log::warn!("[gateway] initialization failed: {error:#}"),
        Err(error) => log::warn!("[gateway] initialization task failed: {error}"),
    }
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| format!("绑定回环端口失败: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("读取监听地址失败: {e}"))?;
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    let mut serve_rx = shutdown_rx.clone();
    let serve = tokio::spawn(async move {
        let result = axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                if !*serve_rx.borrow() {
                    let _ = serve_rx.changed().await;
                }
            })
            .await;
        if let Err(error) = result {
            log::error!("[backend-host] axum serve failed: {error}");
        }
    });
    let services = qomicex_backend::spawn_background_services(&state, shutdown_rx);

    if let Err(error) = probe_health(addr, &token).await {
        let _ = shutdown_tx.send(true);
        serve.abort();
        services.abort();
        return Err(error);
    }

    let base_url = format!("http://{addr}");
    // 主进程 Kotlin 菜单模块读取本机后端端点；只写应用私有数据目录。
    let endpoint_json = serde_json::json!({
        "baseUrl": base_url,
        "token": token,
    });
    if let Err(error) = std::fs::write(
        data_dir.join("backend_endpoint.json"),
        endpoint_json.to_string(),
    ) {
        let message = format!("写入后端端点文件失败: {error}");
        log::error!("[backend-host] {message}");
        let _ = shutdown_tx.send(true);
        serve.abort();
        services.abort();
        return Err(message);
    }

    Ok(RunningBackend {
        base_url,
        token,
        shutdown_tx,
    })
}

/// 手写一次 HTTP/1.1 GET：只验证路由在服务，不值得为此引入 HTTP 客户端依赖。
async fn probe_health(addr: std::net::SocketAddr, token: &str) -> Result<(), String> {
    let attempt = async {
        let mut stream = TcpStream::connect(addr)
            .await
            .map_err(|e| format!("健康检查连接失败: {e}"))?;
        let request = format!(
            "GET /api/health HTTP/1.1\r\nHost: {addr}\r\nX-QML-Token: {token}\r\nConnection: close\r\n\r\n"
        );
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|e| format!("健康检查写入失败: {e}"))?;
        let mut response = Vec::new();
        stream
            .read_to_end(&mut response)
            .await
            .map_err(|e| format!("健康检查读取失败: {e}"))?;
        let text = String::from_utf8_lossy(&response);
        if text.split_whitespace().nth(1) == Some("200") {
            Ok(())
        } else {
            Err(format!(
                "健康检查返回: {}",
                text.lines().next().unwrap_or("")
            ))
        }
    };
    tokio::time::timeout(HEALTH_CHECK_TIMEOUT, attempt)
        .await
        .map_err(|_| "健康检查超时".to_string())?
}

/// Android 公有目录需要“所有文件访问权限”；桌面无此概念，永远返回 true。
#[tauri::command]
pub async fn has_public_storage_access() -> Result<bool, String> {
    #[cfg(target_os = "android")]
    {
        android_storage_access::call_bool("hasAllFilesAccess").await
    }
    #[cfg(not(target_os = "android"))]
    {
        Ok(true)
    }
}

#[tauri::command]
pub async fn request_public_storage_access() -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        android_storage_access::call_void("requestAllFilesAccess").await
    }
    #[cfg(not(target_os = "android"))]
    {
        Ok(())
    }
}

#[cfg(target_os = "android")]
mod android_storage_access {
    use jni::objects::{JClass, JObject, JValue};
    use jni::JavaVM;

    fn with_storage_class<T>(
        method: &str,
        signature: &str,
        call: impl FnOnce(&mut jni::JNIEnv, JClass, JObject) -> Result<T, String>,
    ) -> Result<T, String> {
        let context = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(context.vm().cast()) }
            .map_err(|error| format!("JavaVM: {error}"))?;
        let mut env = vm
            .attach_current_thread()
            .map_err(|error| format!("attach thread: {error}"))?;
        let app_context = unsafe { JObject::from_raw(context.context().cast()) };
        let class_loader = env
            .call_method(
                &app_context,
                "getClassLoader",
                "()Ljava/lang/ClassLoader;",
                &[],
            )
            .and_then(|v| v.l())
            .map_err(|error| format!("getClassLoader: {error}"))?;
        let name = env
            .new_string("com/tauri_app/qomicex_launcher/StorageAccess")
            .map_err(|error| format!("class name: {error}"))?;
        let class = env
            .call_method(
                &class_loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&name)],
            )
            .and_then(|v| v.l())
            .map_err(|error| format!("loadClass {method}: {error}"))?;
        let class = JClass::from(class);
        let value = call(&mut env, class, app_context)?;
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
            return Err(format!("{method} threw Java exception"));
        }
        let _ = signature;
        Ok(value)
    }

    pub async fn call_bool(method: &'static str) -> Result<bool, String> {
        tokio::task::spawn_blocking(move || {
            with_storage_class(
                method,
                "(Landroid/content/Context;)Z",
                |env, class, context| {
                    env.call_static_method(
                        class,
                        method,
                        "(Landroid/content/Context;)Z",
                        &[JValue::Object(&context)],
                    )
                    .and_then(|v| v.z())
                    .map_err(|error| format!("{method}: {error}"))
                },
            )
        })
        .await
        .map_err(|error| format!("storage access task: {error}"))?
    }

    pub async fn call_void(method: &'static str) -> Result<(), String> {
        tokio::task::spawn_blocking(move || {
            with_storage_class(
                method,
                "(Landroid/content/Context;)V",
                |env, class, context| {
                    env.call_static_method(
                        class,
                        method,
                        "(Landroid/content/Context;)V",
                        &[JValue::Object(&context)],
                    )
                    .map(|_| ())
                    .map_err(|error| format!("{method}: {error}"))
                },
            )
        })
        .await
        .map_err(|error| format!("storage access task: {error}"))?
    }

    pub async fn call_string(method: &'static str) -> Result<String, String> {
        tokio::task::spawn_blocking(move || {
            with_storage_class(
                method,
                "(Landroid/content/Context;)Ljava/lang/String;",
                |env, class, context| {
                    let value = env
                        .call_static_method(
                            class,
                            method,
                            "(Landroid/content/Context;)Ljava/lang/String;",
                            &[JValue::Object(&context)],
                        )
                        .and_then(|value| value.l())
                        .map_err(|error| format!("{method}: {error}"))?;
                    let text = jni::objects::JString::from(value);
                    let text = env
                        .get_string(&text)
                        .map_err(|error| format!("{method} string: {error}"))?;
                    Ok(String::from(text))
                },
            )
        })
        .await
        .map_err(|error| format!("storage access task: {error}"))?
    }
}

/// 调试期 JVM 自检：用下载好的 Android JRE 跑一个 jar，返回退出码与 stdout/stderr。
/// 仅 debug 构建注册，发布包不暴露该命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub async fn android_jvm_probe(java_home: String, jar: String) -> Result<String, String> {
    use std::sync::{Arc, Mutex};

    let platform = qomicex_platform::Platform::current().map_err(|error| error.to_string())?;
    let logs: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = {
        let logs = logs.clone();
        Arc::new(move |line: qomicex_platform::LogLine| {
            logs.lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(format!("{:?}: {}", line.stream, line.text));
        })
    };
    let plan = qomicex_platform::JvmLaunchPlan {
        java_home: std::path::PathBuf::from(java_home),
        target: qomicex_platform::LaunchTarget::Jar {
            path: std::path::PathBuf::from(jar),
            classpath: Vec::new(),
            program_args: Vec::new(),
        },
        jvm_args: Vec::new(),
        env: Vec::new(),
        cwd: None,
        renderer_library: None,
    };
    let handle = platform
        .jvm
        .launch(plan, sink)
        .map_err(|error| error.to_string())?;
    let exit = tauri::async_runtime::spawn_blocking(move || handle.wait())
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    let output = logs
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .join("\n");
    Ok(format!(
        "exit={} success={}\n{}",
        exit.code, exit.success, output
    ))
}
