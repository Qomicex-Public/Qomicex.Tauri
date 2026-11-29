// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 单个目标的一次同步执行。
//!
//! 决策模型（刻意做得窄而明确，宁可把边角情况报成冲突也不猜）：
//!
//! 1. 同步单位 = 一个配置文件，或**一个实例的整份存档**。
//! 2. 每个单位按三方比较得出 `Push` / `Pull` / `InSync` / `Conflict`
//!    （见 [`super::baseline::decide`]）。
//! 3. 单位内混有「本地改了」和「远端改了」→ 升级为 `Conflict`：
//!    这种状态没有单一正确答案，硬合会产出半新半旧的配置或存档。
//! 4. 有未裁决的冲突 → 整次运行中止并返回冲突清单，**不动任何数据**。
//!
//! 执行顺序：先拉（只拉 `Pull` 单位）→ 再重打包 → 再推。
//! 先推后拉会把本机内容提前覆盖云端，一旦拉取失败就回不去了。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::baseline::{self, BaselineEntry, Decision, ProviderBaseline};
use super::catalog::{self, SnapshotMeta};
use super::config::Direction;
use super::manifest::Manifest;
use super::provider::{SyncError, SyncProvider};
use super::snapshot::{self, PackProgress, PackStage};
use super::{ConflictItem, RunOutcome, Stage, SyncContext, CANCELLED};

/// 用户对某个冲突单位的裁决。
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    /// 冲突单位（配置文件路径，或 `saves/<instanceId>`）。
    pub unit: String,
    pub choice: ResolutionChoice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ResolutionChoice {
    /// 保留本机：本机内容推上去。
    Local,
    /// 采用远端：远端内容落地。
    Remote,
    /// 两者都留（仅存档）：本机存档改名留底，远端内容落地。
    Both,
}

/// 进度回调：阶段 + 0-100。
pub type ProgressFn<'a> = &'a mut dyn FnMut(Stage, f64, Option<String>);

/// 运行参数。
pub struct RunParams<'a> {
    pub provider_id: &'a str,
    pub direction: Direction,
    pub include_saves: bool,
    /// 内容没变时跳过上传（`only_when_changed`）。
    pub only_when_changed: bool,
    pub keep_snapshots: u32,
    /// 冲突裁决。为空且存在冲突 → 中止并返回冲突。
    pub resolutions: Vec<Resolution>,
    /// 是否标记为自动同步产生的快照（影响保留策略）。
    pub auto: bool,
    /// 预检：只读到「比较完成」就返回 [`RunResult::Preview`]，不写本机、不上传。
    pub dry_run: bool,
}

/// 运行结果：要么完成，要么需要裁决。
pub enum RunResult {
    Done(RunOutcome),
    /// 存在未裁决冲突，什么都没写。
    Conflicts(Vec<ConflictItem>),
    /// 预检模式：只报告比较结果，不读写任何数据。
    Preview(PreviewReport),
}

/// 预检报告（`POST /sync/conflicts` 用）。
pub struct PreviewReport {
    pub conflicts: Vec<ConflictItem>,
    /// 各单位将执行的动作。
    pub actions: Vec<(String, Decision)>,
}

/// 执行一次同步。
pub fn run(
    provider: &dyn SyncProvider,
    ctx: &SyncContext<'_>,
    cfg: &super::SyncConfig,
    params: RunParams<'_>,
    work: &Path,
    cancel: &std::sync::atomic::AtomicBool,
    progress: ProgressFn<'_>,
) -> Result<RunResult, String> {
    let (want_push, want_pull) = super::direction_actions(params.direction);

    // --- 1. 远端索引与最新快照 ---
    progress(Stage::Index, 2.0, None);
    let mut index =
        block_on(catalog::load_index(provider)).map_err(|e| describe_error(provider.kind(), &e))?;
    let latest = index.snapshots.first().cloned();

    let mut remote_manifest: Option<Manifest> = None;
    let mut remote_dir: Option<PathBuf> = None;
    let mut pulled_snapshot: Option<String> = None;

    if want_pull {
        if let Some(meta) = latest.as_ref() {
            if super::is_cancelled(cancel) {
                return Err(CANCELLED.to_string());
            }
            progress(Stage::Download, 10.0, Some(meta.id.clone()));
            let bytes = block_on(provider.get(&meta.key()))
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("远端索引列出的快照 {} 不存在", meta.id))?;
            let zip_path = work.join("remote.zip");
            std::fs::create_dir_all(work).map_err(|e| format!("创建暂存目录失败: {e}"))?;
            std::fs::write(&zip_path, &bytes).map_err(|e| format!("写入暂存包失败: {e}"))?;

            progress(Stage::Unpack, 20.0, None);
            let unpacked = snapshot::unpack(&zip_path, &work.join("remote"))?;
            remote_manifest = Some(unpacked.manifest);
            remote_dir = Some(unpacked.dir);
            pulled_snapshot = Some(meta.id.clone());
        }
    }

    // --- 2. 打包本机内容（需要推送或需要做冲突判定时必须） ---
    let need_local = want_push || (want_pull && remote_manifest.is_some());
    let mut local_package: Option<Vec<u8>> = None;
    let mut local_manifest: Option<Manifest> = None;
    if need_local {
        progress(Stage::Pack, 30.0, None);
        let (bytes, manifest) = pack_local(ctx, cfg, params.include_saves, cancel, progress)?;
        local_package = Some(bytes);
        local_manifest = Some(manifest);
    }

    // --- 3. 三方比较 ---
    let previous = baseline::load();
    let provider_baseline = previous
        .provider(params.provider_id)
        .cloned()
        .unwrap_or_default();

    let local_map = local_manifest
        .as_ref()
        .map(fingerprints)
        .unwrap_or_default();
    let remote_map = remote_manifest
        .as_ref()
        .map(fingerprints)
        .unwrap_or_default();

    let mut unit_decisions: BTreeMap<String, Decision> = BTreeMap::new();
    {
        // 单位 → 该单位下的全部决策集合
        let mut per_unit: BTreeMap<String, Vec<Decision>> = BTreeMap::new();
        let mut paths: BTreeSet<&String> = BTreeSet::new();
        paths.extend(local_map.keys());
        paths.extend(remote_map.keys());
        paths.extend(provider_baseline.entries.keys());
        for path in paths {
            let decision = baseline::decide(
                local_map.get(path),
                remote_map.get(path),
                provider_baseline.entries.get(path),
            );
            per_unit
                .entry(super::sync_unit(path))
                .or_default()
                .push(decision);
        }
        for (unit, decisions) in per_unit {
            unit_decisions.insert(unit, aggregate(&decisions));
        }
    }

    // --- 4. 冲突裁决 ---
    let conflicts: Vec<ConflictItem> = unit_decisions
        .iter()
        .filter(|(_, d)| **d == Decision::Conflict)
        .map(|(unit, _)| build_conflict(unit, &local_map, &remote_map))
        .collect();

    let mut forced_local: BTreeSet<String> = BTreeSet::new();
    let mut forced_remote: BTreeSet<String> = BTreeSet::new();
    let mut keep_both: BTreeSet<String> = BTreeSet::new();

    // 预检：到这里已经读完了远端与本地清单，比较结果齐全，且**尚未写任何数据**。
    if params.dry_run {
        return Ok(RunResult::Preview(PreviewReport {
            conflicts,
            actions: unit_decisions
                .iter()
                .map(|(unit, d)| (unit.clone(), *d))
                .collect(),
        }));
    }

    if !conflicts.is_empty() {
        if params.resolutions.is_empty() {
            return Ok(RunResult::Conflicts(conflicts));
        }
        for item in &conflicts {
            let Some(res) = params.resolutions.iter().find(|r| r.unit == item.path) else {
                // 有冲突没给裁决：仍然中止，不猜。
                return Ok(RunResult::Conflicts(conflicts));
            };
            match res.choice {
                ResolutionChoice::Local => {
                    forced_local.insert(item.path.clone());
                }
                ResolutionChoice::Remote => {
                    forced_remote.insert(item.path.clone());
                }
                ResolutionChoice::Both => {
                    // `Both` 只对存档有意义：配置文件的「都留」等于留两个设置文件，
                    // 而只有一份生效，纯属制造困惑。
                    if item.kind == "saves" {
                        keep_both.insert(item.path.clone());
                    } else {
                        forced_remote.insert(item.path.clone());
                    }
                }
            }
        }
    }

    // --- 5. 拉取：只应用「该拉」的单位 ---
    let mut pulled = None;
    if want_pull {
        if let (Some(dir), Some(manifest)) = (remote_dir.as_ref(), remote_manifest.as_ref()) {
            let mut apply_entries: Vec<String> = Vec::new();
            for entry in &manifest.entries {
                let unit = super::sync_unit(&entry.path);
                let decision = unit_decisions.get(&unit).copied().unwrap_or(Decision::Pull);
                let take = match decision {
                    // InSync 不写：两边内容一致，落地只会产生一次冗余的备份 + journal。
                    Decision::InSync => false,
                    Decision::Pull => !forced_local.contains(&unit),
                    Decision::Conflict => {
                        forced_remote.contains(&unit) || keep_both.contains(&unit)
                    }
                    Decision::Push => false,
                };
                if take {
                    apply_entries.push(entry.path.clone());
                }
            }

            if !apply_entries.is_empty() {
                progress(Stage::Apply, 55.0, None);
                if super::is_cancelled(cancel) {
                    return Err(CANCELLED.to_string());
                }
                // `Both`：不碰本机存档，把远端版本落到旁边的独立目录，
                // 用户自己决定保留哪一份。这样「两边都留」不产生任何破坏性操作，
                // 也就不需要在 journal 之外做 rename（那种写入回滚管不到）。
                let both_entries: Vec<String> = apply_entries
                    .iter()
                    .filter(|p| keep_both.contains(&super::sync_unit(p)))
                    .cloned()
                    .collect();
                apply_entries.retain(|p| !keep_both.contains(&super::sync_unit(p)));
                if !both_entries.is_empty() {
                    if let Err(e) = materialize_both_copies(ctx, dir, &both_entries) {
                        tracing::warn!(error = %e, "留存云端存档副本失败");
                    }
                }

                let warnings = super::restore::execute(ctx, dir, &apply_entries)?;
                if !warnings.is_empty() {
                    tracing::info!(warnings = ?warnings, "同步应用阶段的提示");
                }
                pulled = pulled_snapshot.clone();
            }
        }
    }

    // --- 6. 推送 ---
    let mut pushed: Option<String> = None;
    let mut unchanged = false;
    if want_push {
        // 拉取改变了本机内容 → 必须重打包，否则推上去的还是旧内容。
        let package = if pulled.is_some() {
            progress(Stage::Pack, 70.0, None);
            let (bytes, manifest) = pack_local(ctx, cfg, params.include_saves, cancel, progress)?;
            local_manifest = Some(manifest);
            bytes
        } else {
            local_package.ok_or_else(|| "内部错误：缺少本地包".to_string())?
        };

        if super::is_cancelled(cancel) {
            return Err(CANCELLED.to_string());
        }

        // 内容没变就跳过上传，只在「启用变化检测」且已有远端快照时生效。
        // 关掉变化检测（`only_when_changed = false`）是用户显式要求的「每次
        // 都留一份新快照」，此时即便字节完全一致也要上传。
        let manifest_ref = local_manifest
            .as_ref()
            .ok_or_else(|| "内部错误：缺少本地清单".to_string())?;
        let same_as_baseline = super::baseline_matches(&provider_baseline, &local_map);
        let skip_upload = params.only_when_changed && latest.is_some() && same_as_baseline;

        if skip_upload {
            unchanged = true;
        } else {
            progress(Stage::Upload, 80.0, None);
            let id = new_snapshot_id();
            block_on(provider.put(&catalog::snapshot_key(&id), package))
                .map_err(|e| e.to_string())?;

            progress(Stage::Commit, 92.0, None);
            catalog::upsert(
                &mut index,
                SnapshotMeta {
                    id: id.clone(),
                    created_at: chrono::Local::now().to_rfc3339(),
                    size: manifest_ref.entries.iter().map(|e| e.size).sum(),
                    include_saves: manifest_ref.include_saves,
                    entry_count: manifest_ref.entries.len(),
                    launcher_version: manifest_ref.launcher_version.clone(),
                    auto: params.auto,
                },
            );
            // 淘汰最老的自动快照（手动快照不动）
            let evictions = catalog::select_evictions(&index, params.keep_snapshots);
            for evict in &evictions {
                if let Err(e) = block_on(provider.delete(&catalog::snapshot_key(evict))) {
                    tracing::warn!(snapshot = %evict, error = %e, "删除过期快照失败");
                }
            }
            index.snapshots.retain(|s| !evictions.contains(&s.id));
            block_on(catalog::save_index(provider, &index)).map_err(|e| e.to_string())?;
            pushed = Some(id);
        }
    }

    // --- 7. 更新基线 ---
    let new_baseline_map = if want_push {
        local_manifest
            .as_ref()
            .map(fingerprints)
            .unwrap_or_default()
    } else {
        remote_map
    };
    let mut state = baseline::load();
    state.set_provider(
        params.provider_id,
        ProviderBaseline {
            entries: new_baseline_map,
            synced_at: Some(chrono::Local::now().to_rfc3339()),
        },
    );
    baseline::save(&state).map_err(|e| format!("保存同步基线失败: {e}"))?;

    let nothing_moved = pushed.is_none() && pulled.is_none();
    Ok(RunResult::Done(RunOutcome {
        pushed,
        pulled,
        unchanged: unchanged || nothing_moved,
        warnings: Vec::new(),
    }))
}

/// 单位内决策聚合：任一冲突 → 冲突；混有推和拉 → 冲突；否则取多数。
fn aggregate(decisions: &[Decision]) -> Decision {
    if decisions.contains(&Decision::Conflict) {
        return Decision::Conflict;
    }
    let has_push = decisions.contains(&Decision::Push);
    let has_pull = decisions.contains(&Decision::Pull);
    match (has_push, has_pull) {
        (true, true) => Decision::Conflict,
        (true, false) => Decision::Push,
        (false, true) => Decision::Pull,
        (false, false) => Decision::InSync,
    }
}

fn build_conflict(
    unit: &str,
    local: &BTreeMap<String, BaselineEntry>,
    remote: &BTreeMap<String, BaselineEntry>,
) -> ConflictItem {
    let kind = if unit.starts_with(snapshot::P_SAVES_PREFIX) {
        "saves"
    } else {
        "config"
    };
    // 报该单位下第一条分叉路径的指纹，便于前端展示与诊断。
    let (local_sha, remote_sha) = local
        .iter()
        .filter(|(path, _)| super::sync_unit(path) == unit)
        .find_map(|(path, l)| {
            let r = remote.get(path);
            if r.is_some_and(|r| r.sha256 != l.sha256) {
                Some((
                    l.sha256.clone(),
                    r.map(|r| r.sha256.clone()).unwrap_or_default(),
                ))
            } else {
                None
            }
        })
        .or_else(|| {
            // 本地删了/远端有 —— 也该报出来
            remote
                .iter()
                .find(|(path, _)| super::sync_unit(path) == unit)
                .map(|(_, r)| (String::new(), r.sha256.clone()))
        })
        .unwrap_or_default();
    ConflictItem {
        path: unit.to_string(),
        kind,
        local_sha256: local_sha,
        remote_sha256: remote_sha,
    }
}

fn fingerprints(manifest: &Manifest) -> BTreeMap<String, BaselineEntry> {
    manifest
        .entries
        .iter()
        .map(|e| {
            (
                e.path.clone(),
                BaselineEntry {
                    sha256: e.sha256.clone(),
                    size: e.size,
                },
            )
        })
        .collect()
}

fn pack_local(
    ctx: &SyncContext<'_>,
    cfg: &super::SyncConfig,
    include_saves: bool,
    cancel: &std::sync::atomic::AtomicBool,
    progress: ProgressFn<'_>,
) -> Result<(Vec<u8>, Manifest), String> {
    // 每次打包都重新读盘，不用 `ctx.settings` 那份快照：
    // 1. 拉取之后重打包时，本机 settings.json 已被恢复流程改写，用旧快照
    //    会把刚拉下来的值又推回去，形成「拉完立刻覆盖云端」的循环；
    // 2. 用户在同步过程中改设置也不该被忽略。
    let settings_now = crate::settings::load_settings();
    let pack_ctx = snapshot::PackContext {
        settings: &settings_now,
        instances: ctx.instances,
        running_instance_ids: ctx.running_instance_ids,
    };
    let mut last_stage = PackStage::Collect;
    let mut emit = |p: PackProgress| {
        last_stage = p.stage;
        let base = match p.stage {
            PackStage::Collect => 30.0,
            PackStage::Saves => 35.0,
            PackStage::Packing => 55.0,
        };
        progress(Stage::Pack, base + p.percent * 0.15, p.current_file.clone());
    };
    let package = snapshot::build_package(&pack_ctx, cfg, include_saves, &mut emit, cancel)?;
    let _ = last_stage;
    // 清单从包里读回来，保证「基线」与「实际上传内容」由同一份数据得出。
    let manifest = read_manifest_from_zip(&package)?;
    Ok((package, manifest))
}

/// 从内存里的 zip 读清单。
fn read_manifest_from_zip(bytes: &[u8]) -> Result<Manifest, String> {
    let cursor = std::io::Cursor::new(bytes.to_vec());
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| format!("读取同步包失败: {e}"))?;
    let file = archive
        .by_name(super::manifest::MANIFEST_NAME)
        .map_err(|e| format!("同步包缺少清单: {e}"))?;
    let manifest: Manifest =
        serde_json::from_reader(file).map_err(|e| format!("清单解析失败: {e}"))?;
    manifest.validate()?;
    Ok(manifest)
}

/// 把远端包里的存档内容落到「本机存档旁边」的独立目录，不覆盖任何现有数据。
///
/// 目标名：`saves (云端 YYYY-MM-DD HHmmss)`。与游戏内的存档目录同级，
/// 玩家能在启动器/文件管理器里直接看到并拷回。
fn materialize_both_copies(
    ctx: &SyncContext<'_>,
    remote_dir: &Path,
    entries: &[String],
) -> Result<(), String> {
    let stamp = chrono::Local::now().format("%Y-%m-%d %H%M%S").to_string();
    let mut done: BTreeSet<String> = BTreeSet::new();
    for path in entries {
        let Some(rest) = path.strip_prefix(snapshot::P_SAVES_PREFIX) else {
            continue;
        };
        let Some(id) = rest.split('/').next().filter(|s| !s.is_empty()) else {
            continue;
        };
        if !done.insert(id.to_string()) {
            continue;
        }
        let Some(inst) = ctx.instances.get_by_id(id) else {
            continue;
        };
        let Some(saves) = snapshot::saves_dir(&inst) else {
            continue;
        };
        let parent = saves
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| saves.clone());
        let dest = parent.join(format!("saves (云端 {stamp})"));
        let source = remote_dir.join(snapshot::P_SAVES_PREFIX).join(id);
        if !source.is_dir() {
            continue;
        }
        if dest.exists() {
            // 同一秒内重复执行：不覆盖已有副本，直接跳过。
            continue;
        }
        super::journal::copy_dir_recursive(&source, &dest)?;
        tracing::info!(dest = %dest.display(), "云端存档已另存副本");
    }
    Ok(())
}

fn new_snapshot_id() -> String {
    // 时间前缀便于人工排序，随机后缀避免同一毫秒撞号。
    format!(
        "{}-{}",
        chrono::Local::now().format("%Y%m%d%H%M%S"),
        &uuid::Uuid::new_v4().to_string()[..8]
    )
}

/// 在独立 runtime 上跑一个 future（本函数本身在阻塞线程里被调用）。
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("创建同步 runtime 失败")
        .block_on(f)
}

/// 把 `SyncError` 归成前端友好的文本（含「改配置」提示）。
pub fn describe_error(provider_kind: &str, e: &SyncError) -> String {
    if e.is_config_error() {
        format!("[{provider_kind}] {e}（请检查同步目标配置）")
    } else {
        format!("[{provider_kind}] {e}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregate_promotes_mixed_to_conflict() {
        assert_eq!(aggregate(&[Decision::Push, Decision::Push]), Decision::Push);
        assert_eq!(aggregate(&[Decision::Pull]), Decision::Pull);
        assert_eq!(aggregate(&[Decision::InSync]), Decision::InSync);
        assert_eq!(
            aggregate(&[Decision::Push, Decision::Pull]),
            Decision::Conflict
        );
        assert_eq!(
            aggregate(&[Decision::Push, Decision::Conflict]),
            Decision::Conflict
        );
    }

    #[test]
    fn snapshot_id_is_sortable_and_unique() {
        let a = new_snapshot_id();
        let b = new_snapshot_id();
        assert_ne!(a, b);
        assert!(a.len() > 15);
        assert!(crate::services::sync::manifest::is_safe_entry_path(
            &catalog::snapshot_key(&a)
        ));
    }
}
