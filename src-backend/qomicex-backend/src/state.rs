// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 应用全局状态，在启动时组装（对应 Program.cs 的 DI/Singleton 注册项）。
//!
//! 本阶段先承载：GameCore（复用 qomicex-core）、DownloadManager（复用
//! qomicex-downloader）、数据目录、HTTP 客户端与静态配置。后续各 Endpoint
//! 批次用到的服务（账号/皮肤/整合包/连接器等）再分子模块增量加入。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use arc_swap::ArcSwap;
use qomicex_core::builder::GameCoreBuilder;
use qomicex_core::core::GameCore;
use qomicex_core::models::download::DownloadMirror;
use qomicex_downloader::{DownloadManager, DownloadOptions};
use tokio::sync::RwLock;

use crate::services::account::AccountService;
use crate::services::curseforge_fetch::CurseForgeVersionFetchService;
use crate::services::export_tracker::ExportTaskManager;
use crate::services::game_log::GameLogService;
use crate::services::install_tracker::InstallTracker;
use crate::services::instance::InstanceService;
use crate::services::instance_group::InstanceGroupService;
use crate::services::launch_tracker::LaunchTracker;
use crate::services::plugin::{FileAuthService, PluginGatewayClient, PluginStore};
use crate::services::plugin_permissions::PluginPermissionStore;
use crate::services::plugin_process::PluginProcessService;
use crate::services::resource_favorite::ResourceFavoriteService;
use crate::services::resource_favorite_folder::ResourceFavoriteFolderService;
use crate::services::scan_cache::VersionScanCache;
use crate::services::trace::{LogLevelManager, TraceBufferStore, TraceDumpService};
use crate::services::world_view::WorldViewService;
use crate::settings;
use crate::settings::SettingsResponse;

pub const DEFAULT_PORT: u16 = 5000;

/// 启动器版本（联机节点服务 UA、vendor 等共用，如 `QML/1.0.0`）。
///
/// 取后端 crate 的 `Cargo.toml` 版本（`env!("CARGO_PKG_VERSION")`，编译期注入）：
/// - 开发期 = `src-backend/qomicex-backend/Cargo.toml` 的 version（当前 0.1.0）；
/// - 发布构建 = `release.yml` 先执行 `scripts/bump-version.mjs <VERSION>` 同步更新该
///   Cargo.toml 的 version，再编译 backend，故 `CARGO_PKG_VERSION` 自动跟随发布版本。
///   对应 C# 旧版 `AssemblyInformationalVersion`（构建时程序集版本）。
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 后端所有出站 HTTP 请求的统一 User-Agent（发布版本自动跟随 CARGO_PKG_VERSION）。
/// 联机节点获取（connector.rs ScaffoldingClient）的 UA 单独为 `QML/{version}`，不受此处约束。
pub const USER_AGENT: &str = concat!("Qomicex.Launcher/", env!("CARGO_PKG_VERSION"));

pub struct AppState {
    /// 游戏核心（复用 qomicex-core-rust）。
    pub core: Arc<GameCore>,
    /// 下载管理器快照（管理器 + 代号）用 `ArcSwap` 支持运行时热替换
    /// （切换 HTTP/3 开关/超时/线程数等时重建并替换，旧管理器进行中的任务被取消）。
    ///
    /// 管理器与代号必须一起发布与读取：分开读取会让资源下载在热替换竞态中
    /// 拿到「新管理器 + 旧代号」，watcher 误判已订阅而直接返回。
    ///
    /// 外层再套 `Arc`：长驻服务（如 Java 下载）必须在**每次使用时**重新
    /// `load_full()`，而不能在初始化时抓一份快照 —— 否则热替换后那些链路
    /// 会永久停在旧管理器的设置上（#228）。
    pub download_manager: Arc<ArcSwap<DownloadManagerSnapshot>>,
    /// 数据目录（AppPaths.BaseDir）。
    pub data_dir: PathBuf,
    /// CurseForge API Key。
    pub curse_forge_api_key: String,
    /// 全局共享 HTTP 客户端。
    pub http_client: reqwest::Client,
    /// 启动器版本串（如 "Qomicex.Launcher/1.0.0"）。
    #[allow(dead_code)]
    pub user_agent: String,
    /// 启动器版本号（major.minor.build）。
    #[allow(dead_code)]
    pub app_version: String,
    /// 游戏实例服务（对应 Program.cs 的 InstanceService）。
    pub instance: Arc<InstanceService>,
    /// 实例自定义分组服务（独立 groups.json）。
    pub instance_groups: Arc<InstanceGroupService>,
    /// 资源收藏服务（独立 resource_favorites.json）。
    pub resource_favorites: Arc<ResourceFavoriteService>,
    /// 资源收藏夹服务（独立 resource_favorite_folders.json）。
    pub resource_favorite_folders: Arc<ResourceFavoriteFolderService>,
    /// 账号持久化服务（对应 AccountService）。
    pub account: Arc<AccountService>,
    /// 内存 trace 缓冲（对应 TraceBufferStore，容量 2000）。
    pub trace_buffer: Arc<TraceBufferStore>,
    /// trace 落盘服务（对应 TraceDumpService）。
    pub trace_dump: Arc<TraceDumpService>,
    /// 日志级别管理（对应 LogLevelManager）。
    #[allow(dead_code)]
    pub log_level: Arc<LogLevelManager>,
    /// 安装任务跟踪（对应 InstallTracker）。
    pub install_tracker: Arc<InstallTracker>,
    /// 导出任务跟踪（异步整合包导出：进度轮询 + 取消 + 产物保存）。
    pub export_tasks: Arc<ExportTaskManager>,
    /// 启动进程跟踪（对应 LaunchTracker）。
    pub launch_tracker: Arc<LaunchTracker>,
    /// 实时游戏日志服务（订阅核心输出总线，按实例缓冲 + 广播）。
    pub game_log: Arc<GameLogService>,
    /// 插件商店（对应 PluginStore）。
    pub plugin_store: Arc<PluginStore>,
    /// 插件权限的用户层覆盖（禁用项 + proxyFetch 出网策略）。
    pub plugin_permissions: Arc<PluginPermissionStore>,
    /// 插件文件授权（对应 FileAuthService）。
    pub plugin_auth: Arc<FileAuthService>,
    /// 插件常驻进程管理（spawn/stdin/kill/alive/logs，见 services/plugin_process.rs）。
    pub plugin_processes: Arc<PluginProcessService>,
    /// WASM 网关桥接客户端（对应 PluginGatewayClient）。
    pub plugin_gateway: Arc<PluginGatewayClient>,
    /// 插件 proxy 专用 HTTP 客户端（对应命名 HttpClient "PluginProxy"）。
    pub proxy_client: reqwest::Client,
    /// 插件包直链下载专用客户端（`POST /plugins/install-url`）。
    ///
    /// 相对共享客户端有**两处刻意的差异**：
    ///
    /// 1. **禁用自动重定向**：该端点的目标 URL 由外部深链提供，而唯一那道 SSRF 校验
    ///    （[`crate::endpoints::plugin::validate_target`]）只看初始主机。reqwest 默认会
    ///    跟随最多 10 跳且不重校验，于是公网 URL 可 302 到 `127.0.0.1` 把校验绕过去。
    ///    官方 `.qplugin` 分发（cdn.qomicex.top）实测是 200 直出、不依赖重定向，
    ///    故直接关掉重定向而不是逐跳重校验。
    /// 2. **不继承 `ignore_ssl_cert`**：该设置本意是给自签名/内网镜像放行，但会让 TLS
    ///    校验完全失效；而这条链路下载的是**马上要被当成代码安装的 `.qplugin`**，
    ///    继承它等于允许中间人替换正在安装的插件。代理设置仍然继承。
    pub plugin_download_client: reqwest::Client,
    /// 当前设置（内存缓存，PUT /settings 时同步更新）。
    pub settings: Arc<RwLock<SettingsResponse>>,
    /// CurseForge 版本异步拉取服务（对应 CurseForgeVersionFetchService）。
    pub curseforge_fetch: Arc<CurseForgeVersionFetchService>,
    /// 世界预览会话（存档地图瓦片渲染）。
    pub world_view: Arc<WorldViewService>,
    /// 版本扫描指纹缓存（`/versions/scan` 的 gameVersion/loader 探测结果，
    /// 按文件指纹复用，避免每次进实例页都全量解析 client jar）。
    pub scan_cache: Arc<VersionScanCache>,
    /// 配置与存档云同步（issue #403）。
    pub sync: Arc<crate::services::sync::service::SyncService>,
}

/// 下载管理器快照：管理器实例与其代号一起发布、一起读取。
pub struct DownloadManagerSnapshot {
    pub manager: Arc<DownloadManager>,
    pub generation: u64,
}

impl AppState {
    pub fn build() -> Self {
        let settings_now = settings::load_settings();
        let game_root = std::path::Path::new(&settings_now.game_dir)
            .canonicalize()
            .unwrap_or_else(|_| PathBuf::from(&settings_now.game_dir));
        let app_version = APP_VERSION.to_string();
        let user_agent = USER_AGENT.to_string();
        let curse_forge_api_key = std::env::var("CURSEFORGE_API_KEY")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(embedded_cf_api_key);
        let microsoft_client_id = std::env::var("MICROSOFT_CLIENT_ID")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(embedded_ms_client_id);
        let global_mirror =
            if crate::services::source_policy::SourcePlan::load().vanilla_mirror_id() == 1 {
                DownloadMirror::Bmclapi
            } else {
                DownloadMirror::Official
            };

        // 网络设置：代理 + 忽略 SSL。共享 HTTP 客户端在启动时按此构建；
        // 下载管理器由 new_download_manager 同步携带并在 PUT /settings 时热替换。
        let (proxy_url, no_proxy) = proxy_settings(&settings_now);
        let ignore_ssl = settings_now.ignore_ssl_cert.unwrap_or(false);

        let http_client = build_http_client(
            &user_agent,
            proxy_url.as_deref(),
            no_proxy,
            ignore_ssl,
            None,
            Duration::from_secs(30),
        );

        let base_dir = settings::resolve_base_dir();
        let mods_icon_dir = base_dir.join("QML").join("mod-icons");
        let _ = std::fs::create_dir_all(&mods_icon_dir);
        // 标签等 core 侧缓存与 ftb / mods-cache 同根，便于 /settings/cache-stats 统一管理。
        let core_cache_dir = base_dir.join("QML").join("cache");

        let mut builder = GameCoreBuilder::new();
        builder
            .configure(|o| {
                o.launcher_name = "QML".to_string();
                o.game_root = game_root.to_string_lossy().into_owned();
                o.max_concurrent_downloads = 8;
                o.cache_expiry = Duration::from_secs(1800);
                o.user_agent = user_agent.clone();
                o.icon_cache_dir = Some(mods_icon_dir.to_string_lossy().into_owned());
                // 核心库自建内部 HTTP 客户端（version locator / download source /
                // completer / installers）也遵循代理与忽略 SSL 设置。
                o.proxy_url = proxy_url.clone();
                o.no_proxy = no_proxy;
                o.ignore_ssl_certs = ignore_ssl;
            })
            .use_microsoft_auth(microsoft_client_id)
            .use_download_mirror(global_mirror)
            .with_http_client(http_client.clone())
            .with_icon_cache_dir(mods_icon_dir)
            .with_cache_dir(core_cache_dir);
        let core = builder.build();

        // 下载管理器（对应 DownloadSessionManagerBuilder 的核心参数）。
        // 显式传入统一 UA，避免 fallback 到 downloader 库默认（qomicex-downloader/0.1.0）。
        // enable_http3 / http3_fallback 跟随设置：HTTP/3 开启时强制不回退（实验性）。
        let download_manager = new_download_manager(&settings_now);

        // 插件 proxy 客户端（对应命名 HttpClient "PluginProxy"）。
        // `redirect(none)`：`/plugins/proxy` 只在发起请求前对**初始** host 做一次私网
        // 校验（`validate_target`），reqwest 若自动跟随 302 则不会回调该校验，于是
        // 「公网 URL → 302 到 127.0.0.1」可绕开全部 SSRF 防护。策略必须与下方
        // `plugin_download_client` 一致；确需跟随重定向时应逐跳重校验目标。
        let proxy_client = {
            let mut b = reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .user_agent(user_agent.clone())
                .redirect(reqwest::redirect::Policy::none());
            if ignore_ssl {
                b = b.danger_accept_invalid_certs(true);
            }
            if no_proxy {
                b = b.no_proxy();
            }
            if let Some(url) = proxy_url.as_deref() {
                if let Ok(p) = reqwest::Proxy::all(url) {
                    b = b.proxy(p);
                }
            }
            b.build().expect("构建插件代理 HTTP 客户端失败")
        };

        // 插件包直链下载客户端：相对共享客户端只改两处 ——
        //   1. `redirect(none)`：见字段注释里的 SSRF 理由（唯一那道 SSRF 校验只看初始主机）；
        //   2. **不继承 `ignore_ssl`**：`danger_accept_invalid_certs` 会让 TLS 校验完全失效，
        //      而这个端点下载的是**马上要被当作代码安装的 .qplugin**。把用户的「忽略 SSL」
        //      设置（本意是给自签名/内网镜像放行）自动扩大到这条链路上，等于让中间人可以用
        //      任意包替换掉一个正在安装的插件 —— 这与本端点其余防护（SSRF 校验、禁重定向、
        //      体积上限）自相矛盾。官方分发（cdn.qomicex.top）用有效证书，正常路径不受影响；
        //      确需自签名源的场景应走「本地上传」，那条路用户能看到实际文件。
        //      同时也是 CodeQL `rust/disabled-certificate-check` 的修复：该规则对 PR 变更行
        //      报警，先前继承 ignore_ssl 正是新告警的来源。
        // 代理与 no_proxy 仍然继承：它们不降低安全边界，且不继承会破坏企业内网环境。
        let plugin_download_client = {
            let mut b = reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .user_agent(user_agent.clone())
                .redirect(reqwest::redirect::Policy::none());
            if no_proxy {
                b = b.no_proxy();
            }
            if let Some(url) = proxy_url.as_deref() {
                if let Ok(p) = reqwest::Proxy::all(url) {
                    b = b.proxy(p);
                }
            }
            b.build().expect("构建插件包下载 HTTP 客户端失败")
        };

        // 共享后端服务（对应 Program.cs 中 Singleton 注册）。
        let instance = Arc::new(InstanceService::new());
        let instance_groups = Arc::new(InstanceGroupService::new());
        let resource_favorites = Arc::new(ResourceFavoriteService::new());
        let resource_favorite_folders = Arc::new(ResourceFavoriteFolderService::new());
        let account = Arc::new(AccountService::new().unwrap_or_default());
        // 全局 trace 缓冲 + 文件日志（幂等）：main 已在 init_tracing 之前注册过，
        // 这里取同一个 Arc，保证 /diagnostics/trace 读到的就是 tracing 写入的那份。
        let trace_buffer = crate::services::trace::ensure_sinks();
        let trace_dump = Arc::new(TraceDumpService::new(trace_buffer.clone()));

        // 启动时套用已保存的日志级别（对应 Program.cs 中 levelManager.SetLevel）。
        let log_level = Arc::new(LogLevelManager::default());
        let saved_log = settings_now
            .log_level
            .clone()
            .unwrap_or_else(|| "info".to_string());
        log_level.set_level(saved_log);

        let install_tracker = Arc::new(InstallTracker::new(core.clone()));
        let launch_tracker = Arc::new(LaunchTracker::new(core.clone()));
        let game_log = Arc::new(GameLogService::new());
        GameLogService::spawn(&game_log);
        // 崩溃监控：订阅游戏进程退出事件，收集诊断并写 LaunchTracker 终态
        crate::services::crash_watcher::CrashWatcher::spawn(&launch_tracker, &instance, &game_log);
        // 上次进程被强杀时可能残留全局游戏模式/未还原的独显偏好，启动即自愈
        crate::services::hardware::recover_stale_state();
        let export_tasks = Arc::new(ExportTaskManager::new());

        let plugin_store = Arc::new(PluginStore::new());
        let plugin_permissions = Arc::new(PluginPermissionStore::new());
        let plugin_auth = Arc::new(FileAuthService::new());
        let plugin_processes = Arc::new(PluginProcessService::new());
        #[cfg(target_os = "android")]
        let plugin_gateway = Arc::new(PluginGatewayClient::new(plugin_store.clone()));
        #[cfg(not(target_os = "android"))]
        let plugin_gateway = Arc::new(PluginGatewayClient::new(http_client.clone()));
        let settings = Arc::new(RwLock::new(settings_now.clone()));
        let curseforge_fetch = CurseForgeVersionFetchService::new_with_config(
            http_client.clone(),
            curse_forge_api_key.clone(),
            settings_now.curseforge_fetch_config(),
        );
        let world_view = Arc::new(WorldViewService::new());
        let scan_cache = Arc::new(VersionScanCache::new());
        // 同步子系统：独立 HTTP 客户端（不继承 ignore_ssl_cert、禁重定向），
        // 代理与 no_proxy 仍然继承（内网 NAS 场景离不开）。
        let sync = Arc::new(crate::services::sync::service::SyncService::new(
            &user_agent,
            proxy_url.as_deref(),
            no_proxy,
        ));

        Self {
            core,
            download_manager: Arc::new(ArcSwap::from(Arc::new(DownloadManagerSnapshot {
                manager: download_manager,
                generation: download_manager_generation().load(std::sync::atomic::Ordering::SeqCst),
            }))),
            data_dir: settings::resolve_base_dir(),
            curse_forge_api_key,
            http_client,
            user_agent,
            app_version,
            instance,
            instance_groups,
            resource_favorites,
            resource_favorite_folders,
            account,
            trace_buffer,
            trace_dump,
            log_level,
            install_tracker,
            launch_tracker,
            game_log,
            export_tasks,
            plugin_store,
            plugin_permissions,
            plugin_auth,
            plugin_processes,
            plugin_gateway,
            proxy_client,
            plugin_download_client,
            settings,
            curseforge_fetch,
            world_view,
            scan_cache,
            sync,
        }
    }

    /// 运行时重建并热替换下载管理器（切换 HTTP/3 开关、线程数、超时等时调用）。
    /// 旧管理器在无引用后释放，其进行中的任务被取消。
    ///
    /// 管理器与代号作为一个快照原子发布：读取方要么看到旧快照，要么看到新快照。
    pub fn replace_download_manager(&self, settings: &SettingsResponse) {
        // 递增代号：资源下载的 watcher 据此判断「当前管理器是否已有订阅者」。
        // 用单调递增而非 Arc 地址：地址会被复用。
        let generation =
            download_manager_generation().fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        self.download_manager
            .store(Arc::new(DownloadManagerSnapshot {
                manager: new_download_manager(settings),
                generation,
            }));
    }

    /// 当前下载管理器快照（管理器与代号原子成对）。
    pub fn download_manager_snapshot(&self) -> Arc<DownloadManagerSnapshot> {
        self.download_manager.load_full()
    }
}

/// 当前下载管理器代号（初值 0，每次热替换 +1）。
///
/// 供 `resource_download::ensure_watcher` 判定是否需要为新管理器重建订阅者：
/// 热替换后新实例没有订阅者，不重建的话资源下载会永远停在 `queued`。
pub fn download_manager_generation() -> &'static std::sync::atomic::AtomicU64 {
    static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    &GENERATION
}

/// 按来源自动路由：这些「按连接限速」的 CDN 主机强制走 HTTP/1.1 并行连接，其余源
///（Mojang/BMCLAPI/CurseForge 等）走 HTTP/2 多路复用。实测仅 Modrinth 的 cdn 被按
/// 连接限速（H1 并行比 H2 多路复用快 3.7 倍）。MCIM 模组镜像对未缓存文件会 302
/// 到 `cdn.modrinth.com`，也纳入列表；下载器同时按重定向落地主机动态学习未知源。
const H1_PARALLEL_HOSTS: &[&str] = &[
    "cdn.modrinth.com",
    "cdn-alt.modrinth.com",
    "mod.mcimirror.top",
];

fn max_total_segments_for_concurrency(concurrency: usize) -> u32 {
    concurrency.saturating_mul(4).clamp(64, 512) as u32
}

/// 按设置解析下载器选项（与 [new_download_manager] 共用，便于单测断言各超时映射）。
fn download_options_from_settings(settings: &SettingsResponse) -> DownloadOptions {
    let enable_http3 = settings.enable_http3.unwrap_or(false);
    let concurrency = settings.download_threads.clamp(1, 512) as usize;
    let max_total_segments = max_total_segments_for_concurrency(concurrency);
    // 「分片数」下拉框：-1=关闭（单段直传，不分片并行）、0=自动（引擎默认 16）、1-16=显式。
    let max_segments = match settings.file_chunk_threads {
        Some(v) if v < 0 => 1,
        Some(v) if v > 0 => v.clamp(1, 16) as u32,
        _ => DownloadOptions::default().max_segments,
    };
    let defaults = DownloadOptions::default();
    let (lo, hi) = settings::DOWNLOAD_TIMEOUT_RANGE;
    let timeout_secs = settings.download_timeout.clamp(lo, hi);
    let (timeout, watchdog_first_byte_timeout) = if timeout_secs > 0 {
        let timeout = Duration::from_secs(timeout_secs as u64);
        (timeout, defaults.watchdog_first_byte_timeout.min(timeout))
    } else {
        // 0 不关闭下载器看门狗：回退默认 60s TTFB / 20s 首字节守卫，避免坏源永久挂起。
        (defaults.timeout, defaults.watchdog_first_byte_timeout)
    };
    DownloadOptions {
        user_agent: USER_AGENT.to_string(),
        timeout,
        watchdog_first_byte_timeout,
        max_segments,
        max_total_segments,
        // 关闭：enable_http3=false → 只建 h2 client，完全不用 HTTP/3，强制 HTTP/2。
        // 开启：enable_http3=true → 优先 HTTP/3，http3_fallback=true → 服务器不支持
        // QUIC 时自动回退 HTTP/2（下载器默认回退行为）。
        enable_http3,
        http3_fallback: true,
        // 网络设置：代理 + 忽略 SSL，随下载管理器热替换即时生效。
        proxy: proxy_settings(settings).0,
        no_proxy: proxy_settings(settings).1,
        ignore_ssl_certs: settings.ignore_ssl_cert.unwrap_or(false),
        // 下载传输按来源自动路由：`http1_parallel` 为「强制 H1」开关（默认关，不强制）；
        // `h1_parallel_hosts` 恒含「按连接限速」CDN（Modrinth），其余源（Mojang/BMCLAPI/
        // CurseForge 等）保持 HTTP/2。实测 Modrinth CDN 上 H1 并行比 H2 多路复用快 3.7 倍。
        // （issue #366 曾测过把 CurseForge 也改走 H1：三轮结果 H1 快 1.5 倍/慢 2 倍不等，
        // 差异被 CDN 限速抖动淹没，不构成改路由的依据。）
        http1_parallel: settings.http1_parallel,
        h1_parallel_hosts: H1_PARALLEL_HOSTS.iter().map(|s| s.to_string()).collect(),
        ..defaults
    }
}

/// 按设置构造下载管理器，并挂接 downloader 日志转发到 trace 体系。
fn new_download_manager(settings: &SettingsResponse) -> Arc<DownloadManager> {
    // 「下载线程数」= 全局同时下载的文件数上限（DownloadManager worker 级并发）。
    // UI 允许 1-512，这里钳位免越界（Semaphore::new 负数会 panic）。
    let concurrency = settings.download_threads.clamp(1, 512) as usize;
    let options = download_options_from_settings(settings);
    let max_segments = options.max_segments;
    let max_total_segments = options.max_total_segments;
    let enable_http3 = options.enable_http3;
    let timeout_s = options.timeout.as_secs();
    let first_byte_timeout_s = options.watchdog_first_byte_timeout.as_secs();
    let dm = Arc::new(DownloadManager::new(options, concurrency));
    tracing::info!(
        concurrency,
        max_segments,
        max_total_segments,
        enable_http3,
        timeout_s,
        first_byte_timeout_s,
        http1_parallel = settings.http1_parallel,
        proxy_mode = %settings.proxy_mode,
        ignore_ssl_certs = settings.ignore_ssl_cert.unwrap_or(false),
        h1_parallel_hosts = ?H1_PARALLEL_HOSTS,
        "下载管理器配置"
    );
    spawn_downloader_log_forward(&dm);
    dm
}

/// 下载器日志事件（重试/看门狗/降级等）转发进日志体系：qomicex-downloader
/// 不直接输出，事件只发给订阅者；这里对每个 manager 订阅一次，`DownloadEvent::Log`
/// 按级别写入 trace 缓冲 + 落盘。
fn spawn_downloader_log_forward(dm: &Arc<DownloadManager>) {
    let dm = dm.clone();
    tokio::spawn(async move {
        let mut rx = dm.subscribe();
        loop {
            match rx.recv().await {
                Ok(qomicex_downloader::DownloadEvent::Log { level, message }) => {
                    crate::services::trace::trace_event(
                        "downloader",
                        &format!("{level:?}"),
                        &message,
                    );
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    });
}

/// 根据设置解析代理配置，返回 `(自定义代理 URL, 是否禁用所有代理)`：
/// - `off` → `(None, true)`：不使用代理（连系统代理也禁用）
/// - `system` → `(None, false)`：使用系统代理（reqwest 默认行为）
/// - `http`/`socks5` → `(Some(url), false)`：使用自定义代理（`proxy()` 会自动禁掉系统代理）
pub(crate) fn proxy_settings(settings: &SettingsResponse) -> (Option<String>, bool) {
    let host = settings.proxy_host.trim();
    let custom = match settings.proxy_mode.as_str() {
        "http" if !host.is_empty() => Some(format!("http://{host}")),
        "socks5" if !host.is_empty() => Some(format!("socks5://{host}")),
        _ => None,
    };
    let no_proxy = settings.proxy_mode.as_str() == "off";
    (custom, no_proxy)
}

/// 构建一个带可选代理 + 可选禁用系统代理 + 可选忽略 SSL 的 reqwest 客户端。
/// 代理 URL 非法时静默跳过代理。
fn build_http_client(
    user_agent: &str,
    proxy_url: Option<&str>,
    no_proxy: bool,
    ignore_ssl: bool,
    connect_timeout: Option<Duration>,
    timeout: Duration,
) -> reqwest::Client {
    let mut b = reqwest::Client::builder()
        .timeout(timeout)
        .user_agent(user_agent);
    if let Some(connect_timeout) = connect_timeout {
        b = b.connect_timeout(connect_timeout);
    }
    if ignore_ssl {
        b = b.danger_accept_invalid_certs(true);
    }
    if no_proxy {
        b = b.no_proxy();
    }
    if let Some(url) = proxy_url {
        if let Ok(p) = reqwest::Proxy::all(url) {
            b = b.proxy(p);
        }
    }
    b.build().expect("构建共享 HTTP 客户端失败")
}

/// 按当前保存的代理/SSL 设置构建指定超时的 HTTP 客户端（供拿不到 SharedState 的启动链路复用）。
pub(crate) fn build_configured_http_client(
    connect_timeout: Duration,
    timeout: Duration,
) -> reqwest::Client {
    let settings_now = settings::load_settings();
    let (proxy_url, no_proxy) = proxy_settings(&settings_now);
    let ignore_ssl = settings_now.ignore_ssl_cert.unwrap_or(false);
    build_http_client(
        USER_AGENT,
        proxy_url.as_deref(),
        no_proxy,
        ignore_ssl,
        Some(connect_timeout),
        timeout,
    )
}

/// Fallback CurseForge API key read from the generated `appsettings.json`
/// `CurseForge:ApiKey` (matches the previous C# backend's configuration source).
///
/// 该文件**不再入库**（issue #159）：由 `build.rs` 以 `appsettings.example.json`
/// 为模板 + `CURSEFORGE_API_KEY` 环境变量生成，见 crate 根 build.rs 头注释。
/// 因此这里的值通常来自 `CURSEFORGE_API_KEY`（见 `AppState::build`），本函数只在
/// 构建期未注入时回退到模板里的空值。
///
/// 注意：历史注释曾称「仓库默认值是占位符，CurseForge 会拒绝」——**这是错的**，
/// 当时入库的值实测有效（`GET /v1/games/432` → 200，对照非法 key → 403），
/// 这正是本次改为构建期注入的原因。
fn embedded_cf_api_key() -> String {
    const APP_SETTINGS: &str = include_str!("../appsettings.json");
    serde_json::from_str::<serde_json::Value>(APP_SETTINGS)
        .ok()
        .and_then(|v| {
            v.get("CurseForge")
                .and_then(|c| c.get("ApiKey"))
                .and_then(|k| k.as_str())
                .map(String::from)
        })
        .unwrap_or_default()
}

/// Fallback Microsoft OAuth client id from the embedded `appsettings.json`
/// `Microsoft:ClientId` (matches the previous C# `Microsoft:ClientId`, required
/// for the device-code login flow). Overridable via `MICROSOFT_CLIENT_ID`.
fn embedded_ms_client_id() -> String {
    const APP_SETTINGS: &str = include_str!("../appsettings.json");
    serde_json::from_str::<serde_json::Value>(APP_SETTINGS)
        .ok()
        .and_then(|v| {
            v.get("Microsoft")
                .and_then(|c| c.get("ClientId"))
                .and_then(|k| k.as_str())
                .map(String::from)
        })
        .unwrap_or_default()
}

pub type SharedState = Arc<AppState>;

#[cfg(test)]
mod tests {
    use super::*;

    /// 回归（#228）：下载管理器句柄必须是**共享**的，长驻服务每次使用都要能
    /// 看到热替换后的新实例。
    ///
    /// 旧实现让服务（Java 下载 / 整合包）在初始化时 `load_full()` 抓一份快照，
    /// 热替换后那些链路永久沿用旧管理器的代理 / HTTP3 / 线程数设置。
    #[tokio::test]
    async fn shared_download_manager_handle_follows_hot_swap() {
        let settings = SettingsResponse::default();
        let generation = download_manager_generation().load(std::sync::atomic::Ordering::SeqCst);
        let shared: Arc<ArcSwap<DownloadManagerSnapshot>> =
            Arc::new(ArcSwap::from(Arc::new(DownloadManagerSnapshot {
                manager: new_download_manager(&settings),
                generation,
            })));

        // 模拟长驻服务持有共享句柄（修复后的形态）
        let service_handle = shared.clone();
        let before = service_handle.load_full();

        // 热替换（管理器与代号同一快照）
        let replacement = Arc::new(DownloadManagerSnapshot {
            manager: new_download_manager(&settings),
            generation: generation + 1,
        });
        let replacement_ptr = Arc::as_ptr(&replacement.manager) as usize;
        shared.store(replacement);

        let after = service_handle.load_full();
        assert_eq!(
            Arc::as_ptr(&after.manager) as usize,
            replacement_ptr,
            "持有共享句柄的服务必须看到热替换后的新实例"
        );
        assert_eq!(after.generation, generation + 1);
        assert_ne!(
            Arc::as_ptr(&before.manager) as usize,
            Arc::as_ptr(&after.manager) as usize,
            "替换前后应为不同实例"
        );

        // 对照：旧形态（初始化时抓快照）永远停在旧实例 —— 这正是被修的 bug
        let captured_snapshot = before.clone();
        assert_ne!(
            Arc::as_ptr(&captured_snapshot.manager) as usize,
            replacement_ptr,
            "抓快照的形态看不到热替换（旧 bug 的机制）"
        );
    }

    #[test]
    fn h1_parallel_hosts_include_modrinth_and_mcimirror() {
        assert!(H1_PARALLEL_HOSTS.contains(&"cdn.modrinth.com"));
        assert!(H1_PARALLEL_HOSTS.contains(&"cdn-alt.modrinth.com"));
        assert!(H1_PARALLEL_HOSTS.contains(&"mod.mcimirror.top"));
        let options = download_options_from_settings(&SettingsResponse::default());
        assert!(options.host_needs_h1("cdn.modrinth.com"));
        assert!(options.host_needs_h1("cdn-alt.modrinth.com"));
        assert!(options.host_needs_h1("mod.mcimirror.top"));
        assert!(!options.host_needs_h1("libraries.minecraft.net"));
    }

    #[test]
    fn download_timeout_maps_to_engine_timeouts() {
        let mut settings = SettingsResponse::default();
        settings.download_timeout = 0;
        let opts = download_options_from_settings(&settings);
        assert_eq!(opts.timeout, Duration::from_secs(60));
        assert_eq!(opts.watchdog_first_byte_timeout, Duration::from_secs(20));
        assert_eq!(opts.watchdog_idle_timeout, Duration::from_secs(60));

        settings.download_timeout = 15;
        let opts = download_options_from_settings(&settings);
        assert_eq!(opts.timeout, Duration::from_secs(15));
        assert_eq!(opts.watchdog_first_byte_timeout, Duration::from_secs(15));
        assert_eq!(opts.watchdog_idle_timeout, Duration::from_secs(60));

        settings.download_timeout = 120;
        let opts = download_options_from_settings(&settings);
        assert_eq!(opts.timeout, Duration::from_secs(120));
        assert_eq!(opts.watchdog_first_byte_timeout, Duration::from_secs(20));
        assert_eq!(opts.watchdog_idle_timeout, Duration::from_secs(60));
    }

    #[test]
    fn max_total_segments_scales_with_concurrency() {
        assert_eq!(max_total_segments_for_concurrency(1), 64);
        assert_eq!(max_total_segments_for_concurrency(16), 64);
        assert_eq!(max_total_segments_for_concurrency(64), 256);
        assert_eq!(max_total_segments_for_concurrency(512), 512);
    }
}
