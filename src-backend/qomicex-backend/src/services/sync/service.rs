// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 同步子系统对外门面（挂在 `AppState.sync`）。
//!
//! 职责：
//! - 持有任务表与**独立构建**的 HTTP 客户端；
//! - 配置读写的单点（端点层不直接碰文件）；
//! - 把配置 + 凭据翻译成具体 Provider；
//! - 自动同步调度的周期检查（由 `main` 在启动后拉起）。

use std::sync::Arc;
use std::time::Duration;

use super::provider::{self as provider_registry, SyncProvider};
use super::tracker::SyncTaskManager;
use super::{config, secrets, SyncConfig, SyncProviderConfig};

/// 同步子系统门面。
pub struct SyncService {
    tasks: SyncTaskManager,
    /// 同步专用 HTTP 客户端：
    ///
    /// - **不继承 `ignore_ssl_cert`**：与 `plugin_download_client` 同口径。
    ///   同步会把整份存档与配置送出/取回，「用户为自签名镜像打开的忽略证书」
    ///   不该扩大成「任何中间人都能读写你的云端备份」。
    /// - **禁自动重定向**：WebDAV 302 会把目标换到别的主机，而我们不做逐跳校验。
    /// - 代理仍然继承：不降低安全边界，且内网环境离不开它。
    client: reqwest::Client,
    /// 串行化「同步配置读改写」，避免两个并发的 PUT 互相覆盖。
    write_lock: tokio::sync::Mutex<()>,
    /// 自动同步任务上一次运行的时间戳（毫秒），用于间隔判定。
    last_auto_run: std::sync::Mutex<Option<std::time::Instant>>,
    /// 写入许可：同步任务与直接恢复都必须先原子取得它。
    ///
    /// 只有任务表的 `Running` 状态是不够的：`task_running()` 返回 false 之后、
    /// 真正 `start` 之前有窗口，调度器与手动同步会同时进来；而直接恢复
    /// （`POST /sync/restore`）根本不经过任务表，能和任务同时写同一份 journal。
    /// 这里用同一个原子标志统一这三种写入者。
    write_busy: Arc<std::sync::atomic::AtomicBool>,
}

/// 写入许可。`Drop` 时自动释放；忘不掉也漏不了。
pub struct WritePermit {
    busy: Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for WritePermit {
    fn drop(&mut self) {
        self.busy.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

impl SyncService {
    /// 尝试取得写入许可；已被占用时返回 `None`。
    ///
    /// 拒绝而不是排队：同步动辄几分钟，让 HTTP 请求挂几分钟等锁，前端 15s
    /// 就超时了，用户只会看到「卡住」。直接回 `SYNC_BUSY` 更清楚。
    pub fn try_acquire_write(&self) -> Option<WritePermit> {
        self.write_busy
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
            )
            .ok()
            .map(|_| WritePermit {
                busy: self.write_busy.clone(),
            })
    }

    pub fn new(user_agent: &str, proxy_url: Option<&str>, no_proxy: bool) -> Self {
        // 不用 `timeout`：它是**整请求总超时**（从连接建立到响应体读完），而同步要
        // 传几百 MB 的存档，家用宽带 20 Mbps 上行必然超过任何固定总时长，每次都
        // 在超时点被掐断，留下半截对象。改用连接超时 + **逐次读超时**：只有真的
        // 卡住不动才会断，传输慢不算。
        let mut builder = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .user_agent(user_agent.to_string())
            .redirect(reqwest::redirect::Policy::none());
        if no_proxy {
            builder = builder.no_proxy();
        }
        if let Some(url) = proxy_url {
            if let Ok(p) = reqwest::Proxy::all(url) {
                builder = builder.proxy(p);
            }
        }
        let client = builder.build().expect("构建同步 HTTP 客户端失败");
        Self {
            tasks: SyncTaskManager::new(),
            client,
            write_lock: tokio::sync::Mutex::new(()),
            last_auto_run: std::sync::Mutex::new(None),
            write_busy: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// 是否有同步任务在跑（自动调度用：不并发推同一份数据）。
    pub fn task_running(&self) -> bool {
        self.tasks.any_running()
    }

    pub fn config(&self) -> SyncConfig {
        config::load()
    }

    /// 读-改-写配置。
    ///
    /// 读必须用 `try_load`：解析失败时返回错误而不是拿默认配置继续 —— 否则这次
    /// 保存会把默认配置写进 `sync.json`，用户原有的全部同步目标被抹掉。
    pub async fn save_config<F>(&self, mutate: F) -> Result<SyncConfig, String>
    where
        F: FnOnce(&mut SyncConfig) -> Result<(), String>,
    {
        let _guard = self.write_lock.lock().await;
        let mut cfg = config::try_load()?;
        mutate(&mut cfg)?;
        cfg.clamp();
        config::save(&cfg).map_err(|e| format!("保存同步配置失败: {e}"))?;
        Ok(cfg)
    }

    /// 按配置构造 Provider。凭据缺失时 `local` 仍可用，`webdav` 会失败。
    pub fn build_provider(
        &self,
        cfg: &SyncProviderConfig,
    ) -> Result<Box<dyn SyncProvider>, String> {
        let secret = secrets::get(&cfg.id);
        provider_registry::build(cfg, secret.as_ref(), &self.client).map_err(|e| e.to_string())
    }

    /// 连通性测试。
    pub async fn test_provider(&self, cfg: &SyncProviderConfig) -> Result<(), String> {
        let provider = self.build_provider(cfg)?;
        let kind = provider.kind();
        provider
            .test()
            .await
            .map_err(|e| super::runner::describe_error(kind, &e))
    }

    /// 按顺序执行一批目标（手动同步与自动同步共用，保证同一时刻只有一个写入者）。
    ///
    /// `permit` 由调用方先 `try_acquire_write()` 取得；拿不到就该直接拒绝请求。
    #[allow(clippy::too_many_arguments)]
    pub fn start_sequence(
        &self,
        queue: Vec<super::tracker::QueuedTarget>,
        cfg: SyncConfig,
        direction: super::config::Direction,
        include_saves: bool,
        only_when_changed: bool,
        resolutions: Vec<super::runner::Resolution>,
        auto: bool,
        instances: &Arc<crate::services::instance::InstanceService>,
        launch_tracker: Arc<crate::services::launch_tracker::LaunchTracker>,
        permit: WritePermit,
    ) -> Vec<String> {
        self.tasks.start_sequence(
            queue,
            cfg,
            direction,
            include_saves,
            only_when_changed,
            resolutions,
            auto,
            instances,
            launch_tracker,
            false,
            permit,
        )
    }

    pub fn task(&self, task_id: &str) -> Option<super::tracker::TaskSnapshot> {
        self.tasks.get(task_id)
    }

    pub fn cancel_task(&self, task_id: &str) -> bool {
        self.tasks.cancel(task_id)
    }

    /// 自动同步到点判定：返回应该跑的 Provider（已启用 + 到间隔）。
    ///
    /// `only_when_changed` 的变化检测在 `runner` 里做（需要打包才知道指纹），
    /// 这里只负责「时间到了没有」。
    pub fn due_providers(
        &self,
        cfg: &SyncConfig,
        now: std::time::Instant,
    ) -> Vec<SyncProviderConfig> {
        if !cfg.schedule.enabled {
            return Vec::new();
        }
        let interval = Duration::from_secs(u64::from(cfg.schedule.interval_minutes) * 60);
        let last = *self.last_auto_run.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(last) = last {
            if now.duration_since(last) < interval {
                return Vec::new();
            }
        }
        cfg.enabled_providers().into_iter().cloned().collect()
    }

    /// 记录一次自动同步已执行。
    pub fn mark_auto_run(&self, at: std::time::Instant) {
        let mut guard = self.last_auto_run.lock().unwrap_or_else(|p| p.into_inner());
        *guard = Some(at);
    }
}

/// 启动自愈：在**开始监听之前**调用。
///
/// 两件事都必须早于服务可用，否则用户会在恢复完成前读到半截数据：
/// 1. 回滚上次被强杀的同步写入（journal 停在 `applying`）。
/// 2. 补完「删除目标时没能清掉」的凭据与基线（例如当时凭据文件损坏）。
pub fn recover_startup(state: &crate::state::AppState) {
    let base = crate::settings::resolve_base_dir();
    let game_roots: Vec<std::path::PathBuf> = state
        .instance
        .get_all()
        .iter()
        .flat_map(|i| {
            let root = crate::services::instance_config::resolve_game_root(&i.game_dir);
            let version = crate::services::instance_config::version_dir(&i.game_dir, &i.name);
            std::iter::once(root).chain(version)
        })
        .collect();
    if let Some(result) = super::journal::recover_pending(&base, &game_roots) {
        match result {
            Ok(()) => tracing::info!("上次未完成的同步写入已回滚"),
            Err(e) => tracing::error!(error = %e, "同步写入回滚失败，需要人工检查"),
        }
    }

    let still_failing = super::secrets::purge_pending();
    if still_failing > 0 {
        tracing::warn!(
            count = still_failing,
            "仍有待清理的同步凭据，可在设置页重新保存该目标后重试"
        );
    }
}

/// 自动同步调度：`main` 用它在启动后拉一个后台循环。
///
/// 用固定 60s 的粗粒度 tick 而不是「按用户间隔 sleep」：间隔是可以随时被
/// `PUT /sync/config` 改的，长 sleep 会让改动要等到下一轮才生效。
pub async fn scheduler_loop(
    sync: Arc<SyncService>,
    state: Arc<crate::state::AppState>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    let mut ticker = tokio::time::interval(Duration::from_secs(60));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    tracing::debug!("同步调度器退出");
                    return;
                }
            }
            _ = ticker.tick() => {
                let cfg = sync.config();
                if !cfg.schedule.enabled {
                    continue;
                }
                let due = sync.due_providers(&cfg, std::time::Instant::now());
                if due.is_empty() {
                    continue;
                }
                if sync.task_running() {
                    continue;
                }
                // 逐个构造；单个目标构造失败只跳过它，不影响其余目标。
                // 以前只取 `due.first()`，第一个目标一直排在最前就永远轮不到
                // 后面的目标（第一个坏掉时更是永远卡住）。
                // 排队时不再采样运行状态：任务执行时用 `launch_tracker` 实时查询。
                let mut queue: Vec<super::tracker::QueuedTarget> = Vec::new();
                for target in &due {
                    match sync.build_provider(target) {
                        Ok(p) => queue.push(super::tracker::QueuedTarget {
                            provider_id: target.id.clone(),
                            provider: Arc::from(p),
                        }),
                        Err(e) => {
                            tracing::warn!(
                                provider = %target.id,
                                error = %e,
                                "自动同步跳过：目标无法构造"
                            );
                        }
                    }
                }
                if queue.is_empty() {
                    continue;
                }
                // 取许可失败说明已有写入者，跳过本轮即可（下个 tick 再来）。
                let Some(permit) = sync.try_acquire_write() else {
                    continue;
                };
                if *shutdown.borrow() {
                    return;
                }
                sync.mark_auto_run(std::time::Instant::now());
                let ids = sync.start_sequence(
                    queue,
                    cfg.clone(),
                    cfg.direction,
                    true,
                    cfg.schedule.only_when_changed,
                    Vec::new(),
                    true,
                    &state.instance,
                    state.launch_tracker.clone(),
                    permit,
                );
                tracing::info!(count = ids.len(), "已启动自动同步");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::sync::config::ScheduleConfig;

    #[test]
    fn due_providers_respects_enabled_flag() {
        let svc = SyncService::new("test-ua", None, false);
        let mut cfg = SyncConfig {
            schedule: ScheduleConfig {
                enabled: false,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(svc
            .due_providers(&cfg, std::time::Instant::now())
            .is_empty());

        cfg.schedule.enabled = true;
        let now = std::time::Instant::now();
        svc.mark_auto_run(now);
        // 刚跑过 → 未到间隔
        assert!(svc.due_providers(&cfg, now).is_empty());
    }

    #[test]
    fn due_providers_returns_enabled_targets_after_interval() {
        let svc = SyncService::new("test-ua", None, false);
        let mut cfg = SyncConfig {
            schedule: ScheduleConfig {
                enabled: true,
                interval_minutes: 5,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut p = SyncProviderConfig::new("local", "A");
        p.enabled = true;
        cfg.providers.push(p);
        let mut disabled = SyncProviderConfig::new("webdav", "B");
        disabled.enabled = false;
        cfg.providers.push(disabled);

        let now = std::time::Instant::now();
        svc.mark_auto_run(now.checked_sub(Duration::from_secs(600)).unwrap_or(now));
        let due = svc.due_providers(&cfg, now);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].name, "A");
    }

    /// 写入许可必须是原子的：第二个持有者拿不到，释放后可再次取得。
    #[test]
    fn write_permit_is_exclusive_and_released_on_drop() {
        let svc = SyncService::new("test-ua", None, false);
        let permit = svc.try_acquire_write().expect("首次应能取得");
        assert!(svc.try_acquire_write().is_none(), "已有写入者时不得再取");
        drop(permit);
        assert!(svc.try_acquire_write().is_some(), "释放后应可再次取得");
    }
}
