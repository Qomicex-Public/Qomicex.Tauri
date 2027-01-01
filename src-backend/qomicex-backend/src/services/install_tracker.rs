// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 安装任务跟踪服务（对应源 Services/InstallTracker.cs + InstallState.cs）。
//!
//! ⚠️ 范围说明（本批移植决策）：
//! 源 `InstallTracker.cs` 的 `RunInstallAsync` 是真实下载/安装流水线，高度依赖
//! Qomicex.Core.AOT 的 GameCoreBuilder / Locator / InstallerFactory / HttpClient 以及
//! Qomicex.Downloader 的 DownloadSession。Rust 侧：
//! - `GameCore::installer_factory()` 在 qomicex-core-rust 中为 `pub(crate)`，跨 crate 不可调用，
//!   故加载器真实安装（forge/fabric 安装、optifine 路由、CurseForge/FTB addon 解析、Modrinth 查询）
//!   无法直接复用 core 完成。
//! - 因此本模块忠实移植核心的「任务跟踪 + 状态机推进 + 广播 + 查询 + 取消/暂停/关停」闭环，
//!   并提供 `InstallHandle` 作为调用方（后续 Launch/Modpack 端点）注入真实执行进度的入口
//!   （即源通过闭包 `postInstall`/`resolveAdditionalFiles` 注入的同一形态，此处泛化为 runner 闭包）。
//!
//! 状态语义与源逐字对齐：`Status` 是自由文本（源为 string 而非严格枚举），取值如
//! `"not-started"/"queued"/"installing"/"need_download"/"downloading"/"extracting"/"finishing"`
//! `"completed"/"failed"/"cancelled"`。为便于类型化书写，提供 `InstallStatus` 枚举与其字符串互转，
//! 但对外 DTO `InstallProgress.status` 仍是字符串以保持契约一致。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use qomicex_core::core::GameCore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallStatus {
    NotStarted,
    Queued,
    Installing,
    NeedDownload,
    Downloading,
    Extracting,
    Finishing,
    Completed,
    Failed,
    Cancelled,
    /// 安装已落地，但有文件因 CurseForge 分发限制未能下载，等待用户手动补齐（issue #291）。
    /// 非终态：任务留在下载中心，补全后由端点转 completed。
    AwaitingFiles,
}

impl InstallStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            InstallStatus::NotStarted => "not-started",
            InstallStatus::Queued => "queued",
            InstallStatus::Installing => "installing",
            InstallStatus::NeedDownload => "need_download",
            InstallStatus::Downloading => "downloading",
            InstallStatus::Extracting => "extracting",
            InstallStatus::Finishing => "finishing",
            InstallStatus::Completed => "completed",
            InstallStatus::Failed => "failed",
            InstallStatus::Cancelled => "cancelled",
            InstallStatus::AwaitingFiles => "awaiting-files",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "queued" => InstallStatus::Queued,
            "installing" => InstallStatus::Installing,
            "need_download" => InstallStatus::NeedDownload,
            "downloading" => InstallStatus::Downloading,
            "extracting" => InstallStatus::Extracting,
            "finishing" => InstallStatus::Finishing,
            "completed" => InstallStatus::Completed,
            "failed" => InstallStatus::Failed,
            "cancelled" => InstallStatus::Cancelled,
            "awaiting-files" => InstallStatus::AwaitingFiles,
            _ => InstallStatus::NotStarted,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            InstallStatus::Completed | InstallStatus::Failed | InstallStatus::Cancelled
        )
    }
}

/// 安装管线分步计划项（define_steps 入参）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InstallStepSpec {
    pub id: &'static str,
    /// 权重（合成总进度用，任意正数；内部按 Σweight 归一化）
    pub weight: f64,
}

/// 安装管线分步状态（下载中心卡片渲染步骤列表的数据源）。
///
/// `id` 是稳定标识（如 "fetch-json"/"installer"），文案由前端 i18n 映射；
/// `label` 是管线自带的显示标签（可选）——插件/新管线无需改启动器 i18n 就能
/// 命名自己的步骤，渲染时优先于 i18n 词条。`percent` 仅在 active 步骤有字节级
/// 进度时由 download_batch 推进（0-100），扫描/安装等无字节进度的阶段保持 0，
/// 前端不渲染百分比。并行管线中多个步骤可同时处于 active 状态。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InstallStep {
    pub id: String,
    /// pending | active | done | failed
    pub status: String,
    pub percent: f64,
    /// 合成总进度权重
    pub weight: f64,
    /// 管线自带显示标签（可选，优先于前端 i18n 词条）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl InstallStep {
    fn pending(id: &str, weight: f64) -> Self {
        Self {
            id: id.to_string(),
            status: "pending".to_string(),
            percent: 0.0,
            weight,
            label: None,
        }
    }
}

/// 对外进度 DTO（对应源 `InstallProgressResponse` 记录，字段逐一对齐，camelCase）。
///
/// 后端唯一事实源：`/instance/{id}/install/progress` 与进度 SSE 都序列化本类型，
/// 避免再出现「端点精简副本 vs 前端类型」的静默漂移。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    pub instance_id: String,
    pub status: String,
    pub progress: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub total_files: i32,
    pub completed_files: i32,
    pub failed_files: i32,
    pub current_file: String,
    /// 因 CurseForge 作者关闭第三方分发而需用户手动补全的文件数（issue #291）。
    /// 与 `failed_files` 分开：它是**已知且可操作**的阻塞，不是下载失败。
    #[serde(default)]
    pub blocked_files: i32,
    /// 当前文件批次下载进度（0-100，按字节；非下载阶段为 0）。
    pub current_file_progress: f64,
    pub speed: f64,
    pub is_paused: bool,
    pub stage: String,
    /// 任务类型："install" / "modpack" / "modpack-update" / "resource"。
    /// 前端据此区分「安装整合包」与「更新整合包」的卡片文案与操作按钮。
    #[serde(default)]
    pub kind: String,
    /// 任务标题（如「服务端搭建 · xxx」）。前端对 SSE 里未知任务自动补卡时用它
    /// 做显示名；后端安装的任务（插件发起）没有本地卡片，没有它就只能显示 id。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 分步状态；未定义计划的旧任务/其他 kind 为空数组（序列化时省略）。
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub steps: Vec<InstallStep>,
}

/// 任务句柄（runner 与调用方读写进度的入口，对应源 `InstallState`）。
#[derive(Clone)]
pub struct InstallHandle(Arc<InstallState>);

impl InstallHandle {
    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
    }

    pub fn is_paused(&self) -> bool {
        self.0.paused.load(Ordering::SeqCst)
    }

    /// 标记本次安装的目标目录来自上次失败的暂存区：批次下载可跳过已完整的文件。
    pub fn set_resume_existing(&self) {
        self.0.resume_existing.store(true, Ordering::SeqCst);
    }

    pub fn resume_existing(&self) -> bool {
        self.0.resume_existing.load(Ordering::SeqCst)
    }

    /// 登记暂存区里可复用的文件（绝对路径 → 期望大小）。
    pub fn set_resume_sizes(&self, sizes: std::collections::HashMap<std::path::PathBuf, u64>) {
        let mut guard = self
            .0
            .resume_sizes
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *guard = Some(sizes);
    }

    /// 该路径在暂存区记录中的期望大小；未登记返回 `None`（不可跳过）。
    pub fn resume_size_of(&self, path: &std::path::Path) -> Option<u64> {
        let guard = self
            .0
            .resume_sizes
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        guard.as_ref().and_then(|m| m.get(path).copied())
    }

    pub fn set_status(&self, status: InstallStatus) {
        self.update(|f| f.set_status(status));
    }

    pub fn set_stage(&self, stage: &str) {
        self.update(|f| f.stage = stage.to_string());
    }

    /// 设置某并行分支的 stage（按分支聚合展示，互不覆盖）。
    pub fn set_branch_stage(&self, branch: &str, stage: &str) {
        self.update(|f| f.set_branch_stage(branch, stage));
    }

    /// 更新某分支的 current_file / progress / speed。
    pub fn branch_update(&self, branch: &str, f: impl FnOnce(&mut BranchProgress)) {
        self.update(|pf| pf.update_branch(branch, f));
    }

    /// 清除分支状态（分支退出/失败/取消时由 [`BranchGuard`] 自动调用）。
    pub fn clear_branch(&self, branch: &str) {
        self.update(|f| f.clear_branch(branch));
    }

    /// 分支生命周期守卫：离开作用域（含 `?` 提前返回/取消）时清理分支。
    pub fn branch_guard(&self, branch: &str) -> BranchGuard {
        BranchGuard {
            handle: self.clone(),
            branch: branch.to_string(),
        }
    }

    /// 若分支尚不存在则创建并返回守卫（批次自有分支，退出时清理）；已存在则返回
    /// None（由外层分支守卫负责清理）。
    pub fn ensure_branch_guard(&self, branch: &str) -> Option<BranchGuard> {
        let created = {
            let mut guard = self.0.inner.lock().unwrap_or_else(|p| p.into_inner());
            if guard.branch_progress.contains_key(branch) {
                false
            } else {
                guard
                    .branch_progress
                    .insert(branch.to_string(), BranchProgress::new());
                true
            }
        };
        if created {
            self.broadcast();
            Some(BranchGuard {
                handle: self.clone(),
                branch: branch.to_string(),
            })
        } else {
            None
        }
    }

    /// 设置任务显示标题（前端自动补卡用；仅后端发起的任务需要）。
    pub fn set_title(&self, title: &str) {
        self.update(|f| f.title = Some(title.to_string()));
    }

    /// 追加分步计划（可多次调用：嵌套管线把子步骤追加进同一张表）。
    ///
    /// `budget` 为本组步骤的权重预算（顶层传 [`INSTALL_STEP_BUDGET_TOP`] = 100，
    /// 因子 1.0；整合包内层传外层分配的预算如 40 → 实际权重 = 原始权重 × 40/100，
    /// 即内层步骤合计占全局合成进度的 40%）。
    pub fn define_steps(&self, specs: &[InstallStepSpec], budget: f64) {
        let factor = budget / 100.0;
        self.update(|f| {
            for spec in specs {
                f.steps
                    .push(InstallStep::pending(spec.id, spec.weight * factor));
            }
        });
    }

    /// 同 [`Self::define_steps`]，但步骤 id 是运行时字符串（插件自报步骤用）。
    ///
    /// `InstallStepSpec.id` 是 `&'static str`（内置管线用常量，零分配）；插件传入
    /// 的步骤 id 来自 JSON，生命周期到不了 'static，故单独提供 owned 版本。
    pub fn define_steps_owned(&self, specs: &[(String, f64)], budget: f64) {
        let factor = budget / 100.0;
        self.update(|f| {
            for (id, weight) in specs {
                f.steps.push(InstallStep::pending(id, weight * factor));
            }
        });
    }

    /// 显式设置某步骤状态（active/done/failed），不影响其他步骤。
    ///
    /// 并行语义下取代旧线性 begin_step（其"前序全 done"会误杀同时活跃的兄弟分支）；
    /// done 时 percent 置 100 并重算合成总进度。
    pub fn mark_step(&self, id: &str, status: &str) {
        self.update(|f| {
            f.mark_step(id, status);
            f.recompute_progress();
        });
    }

    /// 定向更新某步骤的下载百分比并重算合成总进度（download_batch 调用）。
    pub fn set_step_percent(&self, id: &str, percent: f64) {
        self.update(|f| {
            if let Some(step) = f.steps.iter_mut().find(|s| s.id == id) {
                step.percent = percent.clamp(0.0, 100.0);
            }
            f.recompute_progress();
        });
    }

    /// 设置某步骤的显示标签（管线自带命名，渲染优先于前端 i18n 词条）。
    pub fn set_step_label(&self, id: &str, label: &str) {
        self.update(|f| {
            if let Some(step) = f.steps.iter_mut().find(|s| s.id == id) {
                step.label = Some(label.to_string());
            }
        });
    }

    /// 请求取消（并行分支快速失败时置位，其余分支在轮询点自行退出）。
    pub fn request_cancel(&self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn set_progress(&self, progress: f64) {
        self.update(|f| f.progress = progress);
    }

    pub fn set_current_file(&self, file: &str) {
        self.update(|f| f.current_file = file.to_string());
    }

    /// 登记一个下载批次，返回计数槽 id（issue #366：文件数跨批次累计，不再互相覆写）。
    pub fn begin_file_batch(&self, planned: i32) -> u64 {
        let id = self.0.next_batch_id.fetch_add(1, Ordering::SeqCst);
        self.update(|f| f.begin_file_batch(id, planned));
        id
    }

    /// 记录「分发受限、待手动补全」的文件数（issue #291）。    ///
    /// 与失败计数分开维护：这些文件不是下载出错，而是作者明确拒绝第三方分发，
    /// 属于已知且可操作的阻塞，安装仍可完成。
    pub fn set_blocked_files(&self, count: i32) {
        self.update(|f| f.blocked_files = count);
    }

    pub fn blocked_files(&self) -> i32 {
        let guard = self.0.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.blocked_files
    }

    pub fn status(&self) -> String {
        let guard = self.0.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.status.clone()
    }

    pub fn set_error(&self, error: impl Into<String>) {
        self.update(|f| f.error = Some(error.into()));
    }

    /// 批量更新（加锁改快照，再整体广播一次）。
    pub fn update(&self, f: impl FnOnce(&mut ProgressField)) {
        {
            let mut guard = self.0.inner.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut guard);
        }
        self.broadcast();
    }

    pub fn snapshot(&self) -> InstallProgress {
        let guard = self.0.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.to_progress(
            &self.0.instance_id,
            &self.0.kind,
            self.0.paused.load(Ordering::SeqCst),
        )
    }

    pub fn kind(&self) -> String {
        self.0.kind.clone()
    }

    fn broadcast(&self) {
        let snap = self.snapshot();
        let _ = self.0.tx.send(snap);
    }
}

/// 并行分支的进度切片。stage/current_file 等按分支隔离，`to_progress` 合成对外字段。
#[derive(Clone, Debug)]
pub struct BranchProgress {
    pub stage: String,
    pub current_file: String,
    pub current_file_progress: f64,
    pub speed: f64,
    pub updated_at: Instant,
}

impl BranchProgress {
    fn new() -> Self {
        Self {
            stage: String::new(),
            current_file: String::new(),
            current_file_progress: 0.0,
            speed: 0.0,
            updated_at: Instant::now(),
        }
    }
}

/// 分支生命周期守卫：Drop 时清除该分支（覆盖成功、错误、取消与 panic）。
pub struct BranchGuard {
    handle: InstallHandle,
    branch: String,
}

impl Drop for BranchGuard {
    fn drop(&mut self) {
        self.handle.clear_branch(&self.branch);
    }
}

/// 可写进度字段（`update` 闭包的自变量）。
pub struct ProgressField {
    pub status: String,
    pub progress: f64,
    pub error: Option<String>,
    pub stage: String,
    pub current_file: String,
    pub total_files: i32,
    pub completed_files: i32,
    pub failed_files: i32,
    /// 分发受限、待用户手动补全的文件数（issue #291）。
    pub blocked_files: i32,
    pub current_file_progress: f64,
    pub speed: f64,
    pub steps: Vec<InstallStep>,
    /// 任务显示标题（见 InstallProgress.title）。
    pub title: Option<String>,
    /// 进入终态（completed/failed/cancelled）的时刻，用于 SSE 时效过滤。
    /// 非终态为 `None`；状态被重置回非终态时清空。
    pub terminal_at: Option<std::time::Instant>,
    /// 各下载批次的文件计数（issue #366）。
    ///
    /// 一条安装管线会串行/并行跑多个 `download_batch`（game-files、loader-libs、
    /// modpack-files、overrides…），它们共用同一个 `ProgressField`。旧实现每批次
    /// 直接覆写 `total_files/completed_files`，UI 上表现为 23/199 → 0/1 来回跳。
    /// 改为按批次登记、汇总展示：分母只增，已完成数只增。
    file_batches: std::collections::HashMap<u64, FileBatchCount>,
    /// 并行分支进度表（键为既有 step_id）。空表时沿用上面的 legacy 字段。
    branch_progress: HashMap<String, BranchProgress>,
}

/// 单个下载批次的文件计数（计划数 / 已完成数）。
#[derive(Clone, Copy, Default)]
struct FileBatchCount {
    planned: i32,
    done: i32,
}

/// 终态任务在进度 SSE 中的保留时长。
///
/// `get_all_active` 只要有终态就永久保留，会让 `/progress/stream` 每 300ms
/// 重新序列化推送全部历史失败/取消任务（长期会话下 SSE 负载单调增长）。
/// 这里给一个保留窗口：窗口内失败原因照常可见，窗口后不再推送；
/// 失败详情仍可由 `/instance/{id}/install/progress` 取到（该端点不受本过滤影响）。
const TERMINAL_RETENTION: std::time::Duration = std::time::Duration::from_secs(300);

/// 终态句柄在 `InstallTracker.states` 里的回收窗口（必须 > [`TERMINAL_RETENTION`]）。
///
/// `completed` 任务会立刻退出 SSE，前端随即回查 `get_state` 把卡片补正为已完成
/// （见 `get_all_active` 注释），因此句柄必须比 SSE 保留期活得更久。用 30 分钟：
/// 足以覆盖那次回查，又让长期运行会话的注册表有确定上界。
const REGISTRY_RETENTION: std::time::Duration = std::time::Duration::from_secs(1800);

impl ProgressField {
    fn to_progress(&self, instance_id: &str, kind: &str, is_paused: bool) -> InstallProgress {
        let now = Instant::now();
        let fresh = std::time::Duration::from_secs(3);
        let mut stage = self.stage.clone();
        let mut current_file = self.current_file.clone();
        let mut current_file_progress = self.current_file_progress;
        let mut speed = self.speed;
        if !self.branch_progress.is_empty() {
            let effective = |bp: &BranchProgress| {
                if now.saturating_duration_since(bp.updated_at) <= fresh {
                    bp.speed.max(0.0)
                } else {
                    0.0
                }
            };
            speed = self.branch_progress.values().map(effective).sum();

            let mut best_file: Option<&BranchProgress> = None;
            for bp in self.branch_progress.values() {
                if bp.current_file.is_empty() {
                    continue;
                }
                let better = match best_file {
                    None => true,
                    Some(cur) => {
                        let (a, b) = (effective(bp), effective(cur));
                        a > b || (a == b && bp.updated_at > cur.updated_at)
                    }
                };
                if better {
                    best_file = Some(bp);
                }
            }
            if let Some(bp) = best_file {
                current_file = bp.current_file.clone();
                current_file_progress = bp.current_file_progress;
            }
            // 无分支当前文件时保留 legacy current_file/current_file_progress，
            // 让插件任务通过任务更新接口提交的提示仍能进入快照。

            // 活跃分支中步骤顺序最靠前者决定 stage；legacy finishing/completed
            // 仅在全部下载分支清空（branch_progress 为空）后才会被采用。
            let mut best_stage: Option<(&str, &BranchProgress, usize)> = None;
            for (key, bp) in &self.branch_progress {
                if bp.stage.is_empty() {
                    continue;
                }
                let rank = self
                    .steps
                    .iter()
                    .position(|s| s.id == *key)
                    .unwrap_or(usize::MAX);
                let better = match best_stage {
                    None => true,
                    Some((_, cur, cur_rank)) => {
                        rank < cur_rank || (rank == cur_rank && bp.updated_at > cur.updated_at)
                    }
                };
                if better {
                    best_stage = Some((key.as_str(), bp, rank));
                }
            }
            if let Some((_, bp, _)) = best_stage {
                stage = bp.stage.clone();
            }
        }
        if is_paused {
            speed = 0.0;
            stage = "paused".to_string();
        }
        InstallProgress {
            instance_id: instance_id.to_string(),
            status: self.status.clone(),
            progress: self.progress,
            error: self.error.clone(),
            total_files: self.total_files,
            completed_files: self.completed_files,
            failed_files: self.failed_files,
            current_file,
            blocked_files: self.blocked_files,
            current_file_progress,
            speed,
            is_paused,
            stage,
            kind: kind.to_string(),
            title: self.title.clone(),
            steps: self.steps.clone(),
        }
    }

    pub fn set_branch_stage(&mut self, branch: &str, stage: &str) {
        let now = Instant::now();
        let entry = self
            .branch_progress
            .entry(branch.to_string())
            .or_insert_with(BranchProgress::new);
        entry.stage = stage.to_string();
        entry.updated_at = now;
    }

    pub fn update_branch(&mut self, branch: &str, f: impl FnOnce(&mut BranchProgress)) {
        let now = Instant::now();
        let entry = self
            .branch_progress
            .entry(branch.to_string())
            .or_insert_with(BranchProgress::new);
        f(entry);
        entry.updated_at = now;
    }

    pub fn clear_branch(&mut self, branch: &str) {
        if self.branch_progress.remove(branch).is_some() && self.branch_progress.is_empty() {
            self.current_file.clear();
            self.current_file_progress = 0.0;
            self.speed = 0.0;
        }
    }

    pub fn set_status(&mut self, status: InstallStatus) {
        // 终态时刻由唯一的状态入口维护：进入终态打点，回到非终态清空。
        // 集中在这里，调用点无需各自记得维护 terminal_at。
        if status.is_terminal() {
            if self.terminal_at.is_none() {
                self.terminal_at = Some(std::time::Instant::now());
            }
        } else {
            self.terminal_at = None;
        }
        self.status = status.as_str().to_string();
    }

    /// 登记一个下载批次并返回其计数槽 id（issue #366：文件数跨批次累计）。
    pub fn begin_file_batch(&mut self, id: u64, planned: i32) {
        self.file_batches
            .insert(id, FileBatchCount { planned, done: 0 });
        self.refresh_file_counts();
    }

    /// 更新某批次已完成文件数（只增；终态由调用方传 planned 收尾）。
    pub fn set_file_batch_done(&mut self, id: u64, done: i32) {
        if let Some(slot) = self.file_batches.get_mut(&id) {
            slot.done = slot.done.max(done).min(slot.planned);
        }
        self.refresh_file_counts();
    }

    fn refresh_file_counts(&mut self) {
        self.total_files = self.file_batches.values().map(|b| b.planned).sum();
        self.completed_files = self.file_batches.values().map(|b| b.done).sum();
    }

    /// 显式设置某步骤状态（done 时 percent=100），不影响其他步骤。
    pub fn mark_step(&mut self, id: &str, status: &str) {
        if let Some(step) = self.steps.iter_mut().find(|s| s.id == id) {
            step.status = status.to_string();
            if status == "done" {
                step.percent = 100.0;
            }
        }
    }

    /// 定向更新某步骤百分比并重算合成总进度（update 闭包内使用，避免重锁）。
    pub fn set_step_percent(&mut self, id: &str, percent: f64) {
        if let Some(step) = self.steps.iter_mut().find(|s| s.id == id) {
            step.percent = percent.clamp(0.0, 100.0);
        }
        self.recompute_progress();
    }

    /// 设置步骤的显示标签（插件自带文案，免改启动器 i18n）。
    pub fn set_step_label(&mut self, id: &str, label: &str) {
        if let Some(step) = self.steps.iter_mut().find(|s| s.id == id) {
            step.label = Some(label.to_string());
        }
    }

    /// 合成总进度：Σ(done?w : active?w×pct/100 : 0) / Σw × 100。
    /// pending/failed 计 0；全部 done 时恰为 100。
    pub fn recompute_progress(&mut self) {
        let total_w: f64 = self.steps.iter().map(|s| s.weight).sum();
        if total_w <= 0.0 {
            return;
        }
        let earned: f64 = self
            .steps
            .iter()
            .map(|s| match s.status.as_str() {
                "done" => s.weight,
                "active" => s.weight * s.percent / 100.0,
                _ => 0.0,
            })
            .sum();
        self.progress = (earned / total_w * 100.0).clamp(0.0, 100.0);
    }

    /// 任务终态收尾：成功 → 全部 done；失败 → 活跃/未完成步置 failed。
    pub fn finish_steps(&mut self, success: bool) {
        for step in self.steps.iter_mut() {
            if success {
                step.status = "done".to_string();
                step.percent = 100.0;
            } else if step.status == "active" || step.status == "pending" {
                step.status = "failed".to_string();
            }
        }
        self.recompute_progress();
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self.status.as_str(), "completed" | "failed" | "cancelled")
    }
}

struct InstallState {
    instance_id: String,
    kind: String,
    inner: Mutex<ProgressField>,
    cancelled: AtomicBool,
    paused: AtomicBool,
    /// 本次安装的目标目录来自上次失败的暂存区：目录里已存在的完整文件可直接复用。
    resume_existing: AtomicBool,
    /// 暂存区记录的可复用文件（绝对路径 → 期望大小）。缺失的路径一律重下。
    resume_sizes: Mutex<Option<std::collections::HashMap<std::path::PathBuf, u64>>>,
    /// 下载批次计数槽的自增 id（issue #366）。
    next_batch_id: AtomicU64,
    tx: broadcast::Sender<InstallProgress>,
}

impl InstallState {
    fn new(
        instance_id: String,
        kind: String,
        initial_status: InstallStatus,
        initial_stage: &str,
        tx: broadcast::Sender<InstallProgress>,
    ) -> Self {
        Self {
            instance_id,
            kind,
            inner: Mutex::new(ProgressField {
                status: initial_status.as_str().to_string(),
                progress: 0.0,
                error: None,
                stage: initial_stage.to_string(),
                current_file: String::new(),
                total_files: 0,
                completed_files: 0,
                failed_files: 0,
                blocked_files: 0,
                current_file_progress: 0.0,
                speed: 0.0,
                steps: Vec::new(),
                title: None,
                terminal_at: None,
                file_batches: std::collections::HashMap::new(),
                branch_progress: HashMap::new(),
            }),
            cancelled: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            resume_existing: AtomicBool::new(false),
            resume_sizes: Mutex::new(None),
            next_batch_id: AtomicU64::new(1),
            tx,
        }
    }
}

/// runner 结果：`Ok(())` 成功 → 置 completed；`Err(msg)` = 失败/取消 → 置 failed。
pub type InstallOutcome = Result<(), String>;

/// 根据取消标志与 runner 结果判定任务终态。
///
/// 并行分支快速失败会 `request_cancel()` 置位取消标志，但此时 `outcome` 携带真实错误
/// （非取消哨兵 `"安装已取消"`）——若仅凭取消标志就判 cancelled，会吞掉真实失败原因。
/// 因此只有「取消标志置位 **且** outcome 为取消哨兵」才视为用户取消。
fn classify_outcome(cancelled: bool, outcome: &InstallOutcome) -> InstallStatus {
    if cancelled && matches!(outcome, Err(m) if m == "安装已取消") {
        InstallStatus::Cancelled
    } else {
        match outcome {
            Ok(()) => InstallStatus::Completed,
            Err(_) => InstallStatus::Failed,
        }
    }
}

/// 是否应把该任务继续放进进度 SSE 的 `installs` 载荷。
///
/// - `completed`：排除（前端靠端点回查补正终态）。
/// - `failed` / `cancelled`：只在 [`TERMINAL_RETENTION`] 窗口内保留，
///   让失败原因可见；超窗剔除，使 SSE 载荷不随历史任务数增长（#229）。
/// - 其余（进行中）：保留。`age` 为进入终态后的时长，非终态传 `None`。
fn should_keep_in_active(status: &str, age: Option<std::time::Duration>) -> bool {
    match status {
        "completed" => false,
        "failed" | "cancelled" => age.is_some_and(|a| a <= TERMINAL_RETENTION),
        _ => true,
    }
}

/// 安装任务跟踪器（对应源 `InstallTracker`）。
///
/// 以 `HashMap<instanceId, InstallHandle>` 维护全部任务，持有一个全局
/// `broadcast::Sender<InstallProgress>` 供 SSE/轮询订阅进度变化。
pub struct InstallTracker {
    states: Mutex<HashMap<String, InstallHandle>>,
    tx: broadcast::Sender<InstallProgress>,
    /// 游戏核心（供后续端点经 tracker 复用于真实安装/下载）。
    core: Arc<GameCore>,
}

impl InstallTracker {
    /// 构造（对应源 `InstallTracker(JavaRuntimeStore, DownloadSessionManager, apiKey)`；
    /// Rust 侧现阶段仅接收 GameCore，下载会话/Java 运行时后续注入）。
    pub fn new(core: Arc<GameCore>) -> Self {
        let (tx, _) = broadcast::channel(128);
        Self {
            states: Mutex::new(HashMap::new()),
            tx,
            core,
        }
    }

    pub fn core(&self) -> &Arc<GameCore> {
        &self.core
    }

    /// 注册任务并立即返回（对应源 `Start` 的不阻塞语义）。
    ///
    /// - `kind`：任务类型（"install"/"modpack"/"resource"，对应源 session.Type）。
    /// - `runner`：真实执行闭包，接收 `InstallHandle` 推进进度，返回 `InstallOutcome`。
    pub fn start<F, Fut>(&self, instance_id: String, kind: &str, runner: F)
    where
        F: FnOnce(InstallHandle) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = InstallOutcome> + Send + 'static,
    {
        let handle = InstallHandle(Arc::new(InstallState::new(
            instance_id.clone(),
            kind.to_string(),
            InstallStatus::Queued,
            "queued",
            self.tx.clone(),
        )));
        {
            let mut guard = self.states.lock().unwrap_or_else(|p| p.into_inner());
            guard.insert(instance_id.clone(), handle.clone());
        }
        handle.broadcast();
        self.spawn_runner(instance_id, kind.to_string(), handle, runner);
    }

    /// 仅当该实例**没有非终态任务**时注册新任务，否则返回 `Err(现有任务 kind)`。
    ///
    /// 与 [`Self::start`] 的关键区别：`start` 会静默覆盖同 instanceId 的既有任务
    /// —— 对安装尚可接受，但**更新**绝不允许覆盖进行中的任务（会丢掉进度、留下
    /// 半更新的实例）。本方法把「检查 + 插入」放在同一把锁内完成，消除 TOCTOU。
    pub fn try_start<F, Fut>(
        &self,
        instance_id: String,
        kind: &str,
        runner: F,
    ) -> Result<(), String>
    where
        F: FnOnce(InstallHandle) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = InstallOutcome> + Send + 'static,
    {
        let handle = InstallHandle(Arc::new(InstallState::new(
            instance_id.clone(),
            kind.to_string(),
            InstallStatus::Queued,
            "queued",
            self.tx.clone(),
        )));
        {
            let mut guard = self.states.lock().unwrap_or_else(|p| p.into_inner());
            // 占用判定与插入必须同锁内完成，否则两个并发请求都能通过检查。
            if let Some(existing) = guard.get(&instance_id) {
                if !existing.snapshot_terminal() {
                    return Err(existing.kind());
                }
            }
            guard.insert(instance_id.clone(), handle.clone());
        }
        handle.broadcast();
        self.spawn_runner(instance_id, kind.to_string(), handle, runner);
        Ok(())
    }

    /// 该实例当前是否存在非终态任务；返回其 kind。
    pub fn active_kind(&self, instance_id: &str) -> Option<String> {
        let handle = self.get_handle(instance_id)?;
        if handle.snapshot_terminal() {
            None
        } else {
            Some(handle.kind())
        }
    }

    /// 订阅广播并驱动一个 runner 直到终态（`start` / `try_start` 共用）。
    fn spawn_runner<F, Fut>(
        &self,
        instance_id: String,
        kind: String,
        handle: InstallHandle,
        runner: F,
    ) where
        F: FnOnce(InstallHandle) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = InstallOutcome> + Send + 'static,
    {
        let kind_owned = kind;
        let id_owned = instance_id;

        // runner 放进独立任务：runner 内部任何 panic（计时下溢、下载器断言……）只会
        // 终结那个任务，本任务经 JoinHandle 的 `Err` 照常收尾成 failed 终态。#497：
        // 直接 `runner(..).await` 时 panic 让任务静默消失、tracker 记录停在非终态，
        // SSE 永远推这张卡，cancel 只置标志已无人读取——前端删一次复活一次。
        let runner_handle = handle.clone();
        let inner = tokio::spawn(async move { runner(runner_handle).await });
        tokio::spawn(async move {
            let outcome = match inner.await {
                Ok(outcome) => outcome,
                Err(e) => {
                    tracing::error!(
                        instance = %id_owned,
                        kind = %kind_owned,
                        error = %e,
                        "install: runner 异常终止"
                    );
                    Err(format!("安装任务异常终止：{e}"))
                }
            };
            // 区分「用户主动取消」与「真实失败」：并行分支快速失败时会 request_cancel
            // 置位让其余分支退出，此时 outcome 携带真实错误——不能因 is_cancelled 被置位
            // 就吞掉真实原因误报为 cancelled。仅当 outcome 为取消哨兵（"安装已取消"）
            // 时才视为用户取消；其余一律按结果报 completed/failed。
            let status = classify_outcome(handle.is_cancelled(), &outcome);
            // 整合包：文件已装完，但有条目因 CurseForge 分发限制取不到（issue #291）。
            // 不能落 completed（下载中心会认为无需处理），改为非终态的 awaiting-files，
            // 等用户手动补齐后由 `/modpack/blocked/*` 端点转 completed。
            if status == InstallStatus::Completed && handle.blocked_files() > 0 {
                handle.update(|f| {
                    f.set_status(InstallStatus::AwaitingFiles);
                    f.stage = InstallStatus::AwaitingFiles.as_str().to_string();
                    f.progress = 100.0;
                    f.current_file.clear();
                    f.finish_steps(true);
                });
                tracing::info!(
                    instance = %id_owned,
                    kind = %kind_owned,
                    blocked = handle.blocked_files(),
                    "install: awaiting manual mod files"
                );
                return;
            }
            match status {
                InstallStatus::Cancelled => {
                    handle.update(|f| {
                        f.set_status(InstallStatus::Cancelled);
                        f.error = Some("安装已取消".to_string());
                    });
                    tracing::warn!(instance = %id_owned, kind = %kind_owned, "install: cancelled");
                }
                InstallStatus::Completed => {
                    handle.update(|f| {
                        f.set_status(InstallStatus::Completed);
                        f.stage = InstallStatus::Completed.as_str().to_string();
                        f.progress = 100.0;
                        f.current_file.clear();
                        f.finish_steps(true);
                    });
                    tracing::info!(instance = %id_owned, kind = %kind_owned, "install: completed");
                }
                _ => {
                    let msg = match &outcome {
                        Err(m) => m.clone(),
                        Ok(()) => String::new(),
                    };
                    handle.update(|f| {
                        f.set_status(InstallStatus::Failed);
                        f.error = Some(msg.clone());
                        f.finish_steps(false);
                    });
                    tracing::error!(instance = %id_owned, kind = %kind_owned, error = %msg, "install: failed");
                }
            }
        });
    }

    pub fn start_version_install<F, Fut>(&self, instance_id: String, runner: F)
    where
        F: FnOnce(InstallHandle) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = InstallOutcome> + Send + 'static,
    {
        self.start(instance_id, "install", runner);
    }

    pub fn start_modpack_install<F, Fut>(&self, instance_id: String, runner: F)
    where
        F: FnOnce(InstallHandle) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = InstallOutcome> + Send + 'static,
    {
        self.start(instance_id, "modpack", runner);
    }

    pub fn start_resource_completion<F, Fut>(&self, instance_id: String, runner: F)
    where
        F: FnOnce(InstallHandle) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = InstallOutcome> + Send + 'static,
    {
        self.start(instance_id, "resource", runner);
    }

    /// 注册一个**由调用方外部驱动**的任务（插件管线等），不跑 runner 闭包。
    ///
    /// 与 `start`/`try_start` 的区别：那两个方法会 `tokio::spawn` 一个 runner 并在
    /// 其结束时自动落终态；本方法只建句柄、发首帧广播，进度与终态完全由调用方通过
    /// 返回的 [`InstallHandle`] 推进（配合 `update_progress` / `finish_external`）。
    ///
    /// 用途：插件在自己的 JS 侧编排管线（下载、解压、跑安装器），只需要「下载中心
    /// 有张卡片 + 分步进度」这一展示能力，不需要把逻辑搬进后端。
    ///
    /// 同 `task_id` 已有非终态任务时返回 `Err(现有 kind)`，避免两个插件管线共用
    /// 同一个 id 互相覆盖进度。
    pub fn register_external(
        &self,
        task_id: String,
        kind: &str,
        title: Option<String>,
        steps: &[(String, f64)],
        budget: f64,
    ) -> Result<InstallHandle, String> {
        let handle = InstallHandle(Arc::new(InstallState::new(
            task_id.clone(),
            kind.to_string(),
            InstallStatus::Queued,
            "queued",
            self.tx.clone(),
        )));
        {
            let mut guard = self.states.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(existing) = guard.get(&task_id) {
                if !existing.snapshot_terminal() {
                    return Err(existing.kind());
                }
            }
            guard.insert(task_id.clone(), handle.clone());
        }
        if let Some(t) = title {
            handle.set_title(&t);
        }
        handle.define_steps_owned(steps, budget);
        handle.broadcast();
        Ok(handle)
    }

    /// 外部驱动任务的终态收尾（对应 `spawn_runner` 里 runner 结束后的那段逻辑）。
    ///
    /// `error` 为 `None` → completed；`Some(msg)` → failed。取消状态优先：调用方
    /// 已 `request_cancel` 且传 `None` 时落 cancelled。
    ///
    /// 与 runner 路径同样处理 `blocked_files > 0`：有受限文件时不落 completed，
    /// 改 `awaiting-files` 等调用方补全后自行收尾。
    pub fn finish_external(&self, task_id: &str, error: Option<String>) -> bool {
        let Some(handle) = self.get_handle(task_id) else {
            return false;
        };
        let cancelled = handle.is_cancelled();
        match error {
            None if cancelled => {
                handle.update(|f| {
                    f.set_status(InstallStatus::Cancelled);
                    f.error = Some("安装已取消".to_string());
                });
            }
            None if handle.blocked_files() > 0 => {
                handle.update(|f| {
                    f.set_status(InstallStatus::AwaitingFiles);
                    f.stage = InstallStatus::AwaitingFiles.as_str().to_string();
                    f.progress = 100.0;
                    f.current_file.clear();
                    f.finish_steps(true);
                });
            }
            None => {
                handle.update(|f| {
                    f.set_status(InstallStatus::Completed);
                    f.stage = InstallStatus::Completed.as_str().to_string();
                    f.progress = 100.0;
                    f.current_file.clear();
                    f.finish_steps(true);
                });
            }
            Some(msg) => {
                handle.update(|f| {
                    f.set_status(InstallStatus::Failed);
                    f.error = Some(msg);
                    f.finish_steps(false);
                });
            }
        }
        true
    }

    /// 新订阅者（接收所有任务进度广播）。
    pub fn subscribe(&self) -> broadcast::Receiver<InstallProgress> {
        self.tx.subscribe()
    }

    /// 后续端点向已注册任务注入/更新进度。
    pub fn update_progress(&self, instance_id: &str, f: impl FnOnce(&mut ProgressField)) -> bool {
        if let Some(h) = self.get_handle(instance_id) {
            h.update(f);
            true
        } else {
            false
        }
    }

    /// 取单个任务进度（对应源 `GetState` → `ToResponse`；可能为终态）。
    pub fn get_state(&self, instance_id: &str) -> Option<InstallProgress> {
        self.get_handle(instance_id).map(|h| h.snapshot())
    }

    /// 列出全部活动任务进度（对应源 `GetAllActiveStates`）。
    ///
    /// 剔除 `completed`；failed/cancelled 在 [`TERMINAL_RETENTION`] 窗口内保留
    /// （否则失败任务会立刻从 SSE 消失、前端看不到失败原因），窗口后一并剔除。
    /// 这样 SSE 载荷不再随历史任务数单调增长。
    ///
    /// 失败详情在窗口后仍可查：`/instance/{id}/install/progress` 直接用
    /// `get_state`，不经过本过滤。
    ///
    /// 终态退出 SSE 后仍保留至 REGISTRY_RETENTION，供前端回查。
    pub fn get_all_active(&self) -> Vec<InstallProgress> {
        let now = std::time::Instant::now();
        let mut guard = self.states.lock().unwrap_or_else(|p| p.into_inner());
        let mut active = Vec::new();
        guard.retain(|_, h| {
            let field = h.0.inner.lock().unwrap_or_else(|p| p.into_inner());
            let age = field.terminal_at.map(|t| now.saturating_duration_since(t));
            if should_keep_in_active(&field.status, age) {
                active.push(field.to_progress(
                    &h.0.instance_id,
                    &h.0.kind,
                    h.0.paused.load(Ordering::SeqCst),
                ));
                return true;
            }
            age.is_some_and(|elapsed| elapsed <= REGISTRY_RETENTION)
        });
        active
    }

    /// 列出全部任务（含终态）。
    pub fn get_all(&self) -> Vec<InstallProgress> {
        self.clone_handles()
            .into_iter()
            .map(|h| h.snapshot())
            .collect()
    }

    pub fn get_handle(&self, instance_id: &str) -> Option<InstallHandle> {
        let guard = self.states.lock().unwrap_or_else(|p| p.into_inner());
        guard.get(instance_id).cloned()
    }

    /// 取消（对应源 `Cancel`：置标志；实际取消由 runner 经 `is_cancelled()` 协作）。
    pub fn cancel(&self, instance_id: &str) {
        if let Some(h) = self.get_handle(instance_id) {
            h.0.cancelled.store(true, Ordering::SeqCst);
        }
    }

    /// 等待补全的任务：文件已齐 → 转 completed。
    ///
    /// 只对 `awaiting-files` 生效，避免误改正在安装/已结束的任务。
    pub fn finish_awaiting(&self, instance_id: &str) -> bool {
        let Some(h) = self.get_handle(instance_id) else {
            return false;
        };
        if h.status() != InstallStatus::AwaitingFiles.as_str() {
            return false;
        }
        h.update(|f| {
            f.blocked_files = 0;
            f.set_status(InstallStatus::Completed);
            f.stage = InstallStatus::Completed.as_str().to_string();
            f.progress = 100.0;
            f.current_file.clear();
            f.finish_steps(true);
        });
        tracing::info!(instance = %instance_id, "install: manual mod files complete");
        true
    }

    /// 用户放弃补全 → cancelled（实例保留，不回收目录）。
    pub fn skip_awaiting(&self, instance_id: &str) -> bool {
        let Some(h) = self.get_handle(instance_id) else {
            return false;
        };
        if h.status() != InstallStatus::AwaitingFiles.as_str() {
            return false;
        }
        h.update(|f| {
            f.blocked_files = 0;
            f.set_status(InstallStatus::Cancelled);
            f.stage = InstallStatus::Cancelled.as_str().to_string();
            f.current_file.clear();
        });
        true
    }

    /// 暂停（对应源 `Pause`）。
    pub fn pause(&self, instance_id: &str) {
        if let Some(h) = self.get_handle(instance_id) {
            h.0.paused.store(true, Ordering::SeqCst);
            h.broadcast();
        }
    }

    /// 恢复（对应源 `Resume`）。
    pub fn resume(&self, instance_id: &str) {
        if let Some(h) = self.get_handle(instance_id) {
            h.0.paused.store(false, Ordering::SeqCst);
            h.broadcast();
        }
    }

    /// 关停（对应源 `ShutdownAsync`）：取消全部并清空列表。
    pub fn shutdown(&self) {
        for h in self.clone_handles() {
            h.0.cancelled.store(true, Ordering::SeqCst);
        }
        let mut guard = self.states.lock().unwrap_or_else(|p| p.into_inner());
        guard.clear();
    }

    fn clone_handles(&self) -> Vec<InstallHandle> {
        let guard = self.states.lock().unwrap_or_else(|p| p.into_inner());
        guard.values().cloned().collect()
    }
}

impl InstallHandle {
    fn snapshot_terminal(&self) -> bool {
        let guard = self.0.inner.lock().unwrap_or_else(|p| p.into_inner());
        matches!(guard.status.as_str(), "completed" | "failed" | "cancelled")
    }
}

impl std::fmt::Debug for InstallTracker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstallTracker")
            .field("states", &"<map>")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造一个仅含 ProgressField 的最小环境（绕过 tokio broadcast）。
    fn field() -> ProgressField {
        ProgressField {
            status: "downloading".to_string(),
            progress: 0.0,
            error: None,
            stage: String::new(),
            current_file: String::new(),
            total_files: 0,
            completed_files: 0,
            failed_files: 0,
            blocked_files: 0,
            current_file_progress: 0.0,
            speed: 0.0,
            steps: Vec::new(),
            title: None,
            terminal_at: None,
            file_batches: std::collections::HashMap::new(),
            branch_progress: HashMap::new(),
        }
    }

    fn spec(id: &'static str, weight: f64) -> InstallStepSpec {
        InstallStepSpec { id, weight }
    }

    #[test]
    fn define_steps_appends_and_scales_weights() {
        let (tx, _rx) = broadcast::channel(8);
        let state = InstallState::new(
            "t".to_string(),
            "install".to_string(),
            InstallStatus::Downloading,
            "",
            tx,
        );
        let handle = InstallHandle(std::sync::Arc::new(state));
        handle.define_steps(&[spec("a", 10.0), spec("b", 30.0)], 100.0);
        // 嵌套管线以预算缩放追加子步骤（40/100 → 因子 0.4）
        handle.define_steps(&[spec("c", 50.0), spec("d", 50.0)], 40.0);
        let snap = handle.snapshot();
        let ids: Vec<&str> = snap.steps.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b", "c", "d"]);
        assert_eq!(snap.steps[0].weight, 10.0);
        assert_eq!(snap.steps[2].weight, 20.0);
        assert_eq!(snap.steps[3].weight, 20.0);
    }

    #[test]
    fn mark_step_supports_parallel_actives_without_clobbering_siblings() {
        let mut f = field();
        f.steps = [spec("a", 25.0), spec("b", 25.0), spec("c", 50.0)]
            .iter()
            .map(|s| InstallStep::pending(s.id, s.weight))
            .collect();
        f.mark_step("a", "active");
        f.mark_step("b", "active");
        // b done 不得影响同时活跃的 a
        f.mark_step("b", "done");
        assert_eq!(f.steps[0].status, "active");
        assert_eq!(f.steps[1].status, "done");
        assert_eq!(f.steps[1].percent, 100.0);
        assert_eq!(f.steps[2].status, "pending");

        // 合成进度：a 活跃 40% + b 完成 = (25×0.4 + 25) / 100 × 100 = 35
        f.set_step_percent("a", 40.0);
        assert!((f.progress - 35.0).abs() < 1e-9, "progress={}", f.progress);
    }

    #[test]
    fn mark_step_unknown_id_is_noop() {
        let mut f = field();
        f.steps = vec![InstallStep::pending("install-game", 100.0)];
        f.mark_step("game-files", "active");
        assert!(f.steps.iter().all(|s| s.status == "pending"));
    }

    #[test]
    fn finish_steps_terminal_states() {
        let mut f = field();
        f.steps = [spec("a", 50.0), spec("b", 50.0)]
            .iter()
            .map(|s| InstallStep::pending(s.id, s.weight))
            .collect();
        f.mark_step("b", "active");
        f.finish_steps(true);
        assert!(f
            .steps
            .iter()
            .all(|s| s.status == "done" && s.percent == 100.0));
        assert!((f.progress - 100.0).abs() < 1e-9);

        let mut f = field();
        f.steps = [spec("a", 50.0), spec("b", 50.0)]
            .iter()
            .map(|s| InstallStep::pending(s.id, s.weight))
            .collect();
        f.mark_step("a", "done");
        f.mark_step("b", "active");
        f.finish_steps(false);
        assert_eq!(f.steps[0].status, "done");
        assert_eq!(f.steps[1].status, "failed");
    }

    #[test]
    fn request_cancel_sets_flag() {
        let (tx, _rx) = broadcast::channel(8);
        let state = InstallState::new(
            "t".to_string(),
            "install".to_string(),
            InstallStatus::Downloading,
            "",
            tx,
        );
        let handle = InstallHandle(std::sync::Arc::new(state));
        assert!(!handle.is_cancelled());
        handle.request_cancel();
        assert!(handle.is_cancelled());
    }

    #[test]
    fn classify_outcome_real_failure_is_failed_not_cancelled() {
        // 回归（issue #59）：并行分支快速失败 request_cancel 置位后，真实错误必须报 failed
        // 并保留真实原因，不得因取消标志误报为 cancelled。修复前此用例 FAILED（误判 Cancelled）。
        let status = classify_outcome(true, &Err("下载文件校验失败".to_string()));
        assert_eq!(status, InstallStatus::Failed);

        // 用户主动取消：取消标志置位且 outcome 为取消哨兵 → cancelled
        let status = classify_outcome(true, &Err("安装已取消".to_string()));
        assert_eq!(status, InstallStatus::Cancelled);

        // 未取消时的常规结果
        assert_eq!(classify_outcome(false, &Ok(())), InstallStatus::Completed);
        assert_eq!(
            classify_outcome(false, &Err("boom".to_string())),
            InstallStatus::Failed
        );
    }

    #[test]
    fn awaiting_files_is_non_terminal_and_roundtrips() {
        // issue #291：等待补全期间任务必须留在下载中心，不能被当成终态清掉，
        // 也不能让 try_start 放行新的安装/更新把它覆盖掉。
        let status = InstallStatus::AwaitingFiles;
        assert_eq!(status.as_str(), "awaiting-files");
        assert_eq!(InstallStatus::from_str("awaiting-files"), status);
        assert!(!status.is_terminal());
        assert!(InstallStatus::Completed.is_terminal());
    }

    #[test]
    fn file_counts_accumulate_across_batches() {
        let mut f = field();
        // 串行批次：第二个批次不得把第一个批次的计数清零（issue #366）。
        f.begin_file_batch(1, 199);
        f.set_file_batch_done(1, 23);
        assert_eq!((f.completed_files, f.total_files), (23, 199));
        f.set_file_batch_done(1, 199);
        f.begin_file_batch(2, 1);
        assert_eq!((f.completed_files, f.total_files), (199, 200));
        f.set_file_batch_done(2, 1);
        assert_eq!((f.completed_files, f.total_files), (200, 200));
        // 并行批次：各自推进，不回退、不重复计数。
        f.begin_file_batch(3, 10);
        f.begin_file_batch(4, 20);
        f.set_file_batch_done(3, 4);
        f.set_file_batch_done(4, 6);
        assert_eq!((f.completed_files, f.total_files), (210, 230));
        // 已完成数单调：重复上报较小值被忽略，且不超过本批次计划数。
        f.set_file_batch_done(3, 1);
        assert_eq!((f.completed_files, f.total_files), (210, 230));
        f.set_file_batch_done(3, 99);
        assert_eq!(f.completed_files, 216);
    }

    #[test]
    fn ensure_branch_guard_cleans_only_owned_branch() {
        let (tx, _rx) = broadcast::channel(8);
        let handle = InstallHandle(Arc::new(InstallState::new(
            "t".to_string(),
            "install".to_string(),
            InstallStatus::Downloading,
            "",
            tx,
        )));
        {
            let guard = handle.ensure_branch_guard("download");
            assert!(guard.is_some(), "首次应创建分支");
            handle.branch_update("download", |bp| bp.current_file = "a.jar".to_string());
            let snapshot = handle.snapshot();
            assert_eq!(snapshot.current_file, "a.jar");
        }
        assert_eq!(handle.snapshot().current_file, "", "守卫离开后分支应清理");

        // 已有外层分支守卫（外层已写入阶段创建分支）时不重复接管。
        let outer = handle.branch_guard("download-files");
        handle.set_branch_stage("download-files", "modpack-files");
        assert!(handle.ensure_branch_guard("download-files").is_none());
        drop(outer);
    }

    #[test]
    fn branch_progress_aggregates_speed_stage_and_clears() {
        let mut f = field();
        f.steps = [
            spec("download-files", 30.0),
            spec("game-files", 20.0),
            spec("finalize", 8.0),
        ]
        .iter()
        .map(|s| InstallStep::pending(s.id, s.weight))
        .collect();
        f.stage = "finishing".to_string();
        f.set_branch_stage("download-files", "modpack-files");
        f.set_branch_stage("game-files", "downloading-base");
        f.update_branch("download-files", |bp| {
            bp.speed = 100_000.0;
            bp.current_file = "mod.jar".to_string();
            bp.current_file_progress = 40.0;
        });
        f.update_branch("game-files", |bp| {
            bp.speed = 200_000.0;
            bp.current_file = "lib.jar".to_string();
            bp.current_file_progress = 60.0;
        });

        let p = f.to_progress("i", "modpack", false);
        assert!((p.speed - 300_000.0).abs() < 0.1, "speed={}", p.speed);
        assert_eq!(p.current_file, "lib.jar");
        assert_eq!(p.current_file_progress, 60.0);
        assert_eq!(p.stage, "modpack-files", "不应显示 legacy finishing");
        assert_ne!(p.stage, "finishing");

        f.clear_branch("download-files");
        let p = f.to_progress("i", "modpack", false);
        assert!((p.speed - 200_000.0).abs() < 0.1);
        assert_eq!(p.current_file, "lib.jar");
        assert_eq!(p.stage, "downloading-base");

        f.clear_branch("game-files");
        let p = f.to_progress("i", "modpack", false);
        assert_eq!(p.speed, 0.0);
        assert_eq!(p.current_file, "");
        assert_eq!(p.stage, "finishing");
    }

    #[test]
    fn install_progress_serialization_omits_empty_steps() {
        let p = InstallProgress {
            instance_id: "x".to_string(),
            status: "downloading".to_string(),
            title: None,
            progress: 10.0,
            error: None,
            total_files: 0,
            completed_files: 0,
            failed_files: 0,
            current_file: String::new(),
            blocked_files: 0,
            current_file_progress: 0.0,
            speed: 0.0,
            is_paused: false,
            stage: "queued".to_string(),
            kind: "modpack-update".to_string(),
            steps: Vec::new(),
        };
        let json = serde_json::to_value(&p).unwrap();
        assert!(json.get("steps").is_none());
        // kind 必须始终透出：前端靠它区分「安装」与「更新整合包」的卡片。
        assert_eq!(json["kind"], "modpack-update");

        let mut p2 = p.clone();
        p2.steps = vec![InstallStep {
            id: "fetch-json".to_string(),
            status: "active".to_string(),
            percent: 30.0,
            weight: 5.0,
            label: None,
        }];
        let json2 = serde_json::to_value(&p2).unwrap();
        assert_eq!(json2["steps"][0]["id"], "fetch-json");
        assert_eq!(json2["steps"][0]["status"], "active");
        assert_eq!(json2["steps"][0]["percent"], 30.0);
    }

    /// 回归（#229）：终态必须打点 `terminal_at`，供 SSE 时效过滤；
    /// 回到非终态则清空（避免任务被复用后带着旧时刻被立刻剪掉）。
    #[test]
    fn terminal_at_is_set_and_cleared_by_set_status() {
        let mut f = field();
        assert!(f.terminal_at.is_none(), "非终态不应有时刻");

        f.set_status(InstallStatus::Failed);
        let first = f.terminal_at.expect("失败必须打点终态时刻");

        // 已是终态时重复 set 不刷新时刻（保留首次进入终态的时间）
        f.set_status(InstallStatus::Failed);
        assert_eq!(f.terminal_at, Some(first), "重复置终态不应刷新时刻");

        // 回到非终态必须清空
        f.set_status(InstallStatus::Downloading);
        assert!(f.terminal_at.is_none(), "回到非终态必须清空时刻");

        // completed / cancelled 同样打点
        f.set_status(InstallStatus::Completed);
        assert!(f.terminal_at.is_some());
        f.set_status(InstallStatus::Cancelled);
        assert!(f.terminal_at.is_some());
    }

    #[tokio::test]
    async fn active_list_filters_terminal_tasks_before_registry_cleanup() {
        let tracker = InstallTracker::new(crate::test_support::core());
        let handle = tracker
            .register_external("task".into(), "install", None, &[], 1.0)
            .unwrap();
        assert_eq!(tracker.get_all_active().len(), 1);
        assert!(tracker.finish_external("task", None));
        assert!(tracker.get_all_active().is_empty());
        assert_eq!(tracker.get_state("task").unwrap().status, "completed");

        handle.update(|f| f.set_status(InstallStatus::Failed));
        assert_eq!(tracker.get_all_active().len(), 1);
        for window in [TERMINAL_RETENTION, REGISTRY_RETENTION] {
            handle.update(|f| {
                f.terminal_at = Some(Instant::now() - window - std::time::Duration::from_secs(1))
            });
            assert!(tracker.get_all_active().is_empty());
            assert_eq!(
                tracker.get_state("task").is_some(),
                window == TERMINAL_RETENTION
            );
        }
    }

    /// 回归（#229）：`should_keep_in_active` 是 `get_all_active` 的唯一判据。
    /// 覆盖三种终态与进行中，以及窗口边界的取舍。
    #[test]
    fn active_filter_prunes_terminal_states() {
        let fresh = Some(std::time::Duration::from_secs(1));
        let stale = Some(TERMINAL_RETENTION + std::time::Duration::from_secs(1));

        // completed 恒排除
        assert!(!should_keep_in_active("completed", fresh));
        assert!(!should_keep_in_active("completed", None));

        // failed / cancelled：窗口内保留（失败原因可见），超窗剔除
        assert!(should_keep_in_active("failed", fresh));
        assert!(should_keep_in_active("cancelled", fresh));
        assert!(!should_keep_in_active("failed", stale));
        assert!(!should_keep_in_active("cancelled", stale));
        // 边界：恰好等于窗口仍保留
        assert!(should_keep_in_active("failed", Some(TERMINAL_RETENTION)));
        // 终态却拿不到时刻（不应发生）：保守按超窗处理，避免永久滞留
        assert!(!should_keep_in_active("failed", None));

        // 进行中一律保留
        for s in [
            "queued",
            "installing",
            "downloading",
            "extracting",
            "finishing",
        ] {
            assert!(should_keep_in_active(s, None), "{s} 应在 SSE 中保留");
        }
    }

    /// #497 回归：runner panic 后任务必须落终态。旧实现直接 `runner(..).await`，
    /// panic 让任务消失而记录停在 queued/downloading：SSE 永远推这张卡，
    /// cancel 只置标志再没人读，前端删一次复活一次。
    #[tokio::test]
    async fn runner_panic_leaves_terminal_state() {
        let tracker = InstallTracker::new(crate::test_support::core());
        let id = "panic-zombie".to_string();
        tracker.start_modpack_install(id.clone(), |_handle| async {
            panic!("batch watchdog exploded");
        });

        let mut last = String::from("<no state>");
        for _ in 0..500 {
            let Some(p) = tracker.get_state(&id) else {
                panic!("runner panic 后任务记录不应消失");
            };
            if matches!(p.status.as_str(), "failed" | "cancelled" | "completed") {
                assert_eq!(p.status, "failed", "runner panic 应落 failed 而非取消/完成");
                assert!(
                    p.error.unwrap_or_default().contains("异常终止"),
                    "failed 终态必须带上异常原因，供下载中心展示"
                );
                assert_eq!(tracker.active_kind(&id), None, "终态任务不得再占用实例");
                return;
            }
            last = p.status;
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("runner panic 后任务仍是非终态（{last}）：该僵尸卡片无法取消、无法删除");
    }
}
