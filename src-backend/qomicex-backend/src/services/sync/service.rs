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
use super::tracker::{StartSync, SyncTaskManager};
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
}

impl SyncService {
    pub fn new(user_agent: &str, proxy_url: Option<&str>, no_proxy: bool) -> Self {
        let mut builder = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .connect_timeout(Duration::from_secs(15))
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
        }
    }

    /// 是否有同步任务在跑（自动调度用：不并发推同一份数据）。
    pub fn task_running(&self) -> bool {
        self.tasks.any_running()
    }

    pub fn config(&self) -> SyncConfig {
        config::load()
    }

    pub async fn save_config<F>(&self, mutate: F) -> Result<SyncConfig, String>
    where
        F: FnOnce(&mut SyncConfig) -> Result<(), String>,
    {
        let _guard = self.write_lock.lock().await;
        let mut cfg = config::load();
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

    /// 启动一次同步任务。
    pub fn start_task(&self, input: StartSync<'_>) -> String {
        self.tasks.start(input)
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

/// 自动同步调度：`main` 用它在启动后拉一个后台循环。
///
/// 用固定 60s 的粗粒度 tick 而不是「按用户间隔 sleep」：间隔是可以随时被
/// `PUT /sync/config` 改的，长 sleep 会让改动要等到下一轮才生效。
pub async fn scheduler_loop(
    sync: Arc<SyncService>,
    state: Arc<crate::state::AppState>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    // 启动时先做一次 journal 自愈：上次被强杀的写入必须回滚。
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
                // 一次只跑一个目标：并发上传同一份存档既浪费带宽也容易互相踩。
                let Some(target) = due.first() else { continue };
                if sync.task_running() {
                    continue;
                }
                let running = state.launch_tracker.running_states();
                let running_ids: Vec<String> = running.into_iter().map(|(id, _)| id).collect();
                let provider = match sync.build_provider(target) {
                    Ok(p) => p,
                    Err(e) => {
                        tracing::warn!(provider = %target.id, error = %e, "自动同步跳过：目标无法构造");
                        continue;
                    }
                };
                sync.mark_auto_run(std::time::Instant::now());
                let input = StartSync {
                    provider_id: target.id.clone(),
                    provider: Arc::from(provider),
                    cfg: cfg.clone(),
                    direction: cfg.direction,
                    include_saves: true,
                    only_when_changed: cfg.schedule.only_when_changed,
                    keep_snapshots: cfg.schedule.keep_snapshots,
                    resolutions: Vec::new(),
                    auto: true,
                    dry_run: false,
                    instances: &state.instance,
                    running_instance_ids: running_ids,
                };
                let task_id = sync.start_task(input);
                tracing::info!(provider = %target.id, task = %task_id, "已启动自动同步");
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
}
