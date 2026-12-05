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

use sha2::{Digest, Sha256};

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
    /// 用户做这个裁决时看到的远端版本指纹。
    ///
    /// 必填：用户看到的是「本机 L vs 远端 R1」，如果重跑之间另一台设备推了 R2，
    /// 仅凭 `unit` 匹配就会把用户从没确认过的 R2 落地。指纹不一致时视为
    /// 「冲突已变化」，重新报冲突而不是猜。
    pub remote_sha256: String,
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

    // 只要需要做三方比较就必须读远端清单。`PushOnly` 以前跳过下载，
    // 于是用空 `remote_map` 参与比较，把所有已同步文件都判成「远端已删除」
    // 而全部报冲突 —— 定时只推的任务因此永远推进不下去。
    let need_remote_manifest = want_pull || want_push;
    if need_remote_manifest {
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
            if want_pull {
                pulled_snapshot = Some(meta.id.clone());
            }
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
        .map(|(unit, _)| build_conflict(unit, &local_map, &remote_map, want_pull))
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
            // 裁决必须对应「用户当时看到的那个远端版本」。远端在此期间变了
            // （另一台设备推了新快照）就重新报冲突，绝不套用旧决定。
            if res.remote_sha256 != item.remote_sha256 {
                tracing::info!(
                    unit = %item.path,
                    "冲突的远端版本已变化，重新请求裁决"
                );
                return Ok(RunResult::Conflicts(conflicts));
            }
            match res.choice {
                ResolutionChoice::Local => {
                    forced_local.insert(item.path.clone());
                }
                ResolutionChoice::Remote => {
                    // 只推模式无法执行「采用远端」：第 5 步整段被 `want_pull` 跳过，
                    // 裁决会被静默丢弃，随后第 6 步照样把本机版本推上去覆盖云端，
                    // 而任务报 `Completed`。用户以为采纳了云端，实际云端被毁。
                    // 这里明确拒绝并回到冲突清单，由用户改选 `Local` 或切换方向。
                    if !want_pull {
                        return Ok(RunResult::Conflicts(conflicts));
                    }
                    forced_remote.insert(item.path.clone());
                }
                ResolutionChoice::Both => {
                    // `Both` 只对存档有意义：配置文件的「都留」等于留两个设置文件，
                    // 而只有一份生效，纯属制造困惑。
                    if item.kind == "saves" {
                        // 同上：留存云端副本必须先落地远端内容，只推模式做不到。
                        if !want_pull {
                            return Ok(RunResult::Conflicts(conflicts));
                        }
                        keep_both.insert(item.path.clone());
                    } else {
                        if !want_pull {
                            return Ok(RunResult::Conflicts(conflicts));
                        }
                        forced_remote.insert(item.path.clone());
                    }
                }
            }
        }
    }

    // --- 5. 拉取：只应用「该拉」的单位 ---
    let mut pulled = None;
    // 本轮真正落地的存档单位；基线只认这些（跳过的不算同步过）。
    let mut applied_units: BTreeSet<String> = BTreeSet::new();
    // 本轮请求过但没落地的存档单位：基线必须排除它们（见第 7 步）。
    let mut skipped_units: BTreeSet<String> = BTreeSet::new();
    let mut warnings: Vec<String> = Vec::new();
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

                let applied = super::restore::execute(ctx, dir, &apply_entries)?;
                if !applied.warnings.is_empty() {
                    tracing::info!(warnings = ?applied.warnings, "同步应用阶段的提示");
                }
                warnings.extend(applied.warnings);
                applied_units.extend(applied.applied_units);
                skipped_units.extend(applied.skipped_units);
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
        //
        // 判定必须比**最终要上传的清单**与**本轮实际读到的远端清单**：
        // 只比「本机 vs 旧基线」会漏掉「用户选 Local 把远端删掉的文件恢复
        // 回去」这种情形（本机没变、但远端缺了，必须上传）。
        let manifest_ref = local_manifest
            .as_ref()
            .ok_or_else(|| "内部错误：缺少本地清单".to_string())?;
        let local_now = fingerprints(manifest_ref);
        let same_as_remote = remote_manifest
            .as_ref()
            .map(|m| fingerprints(m) == local_now)
            .unwrap_or(false);
        let skip_upload = params.only_when_changed && same_as_remote;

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
            // 先提交「已去掉淘汰项」的索引，再删对象。
            // 反过来的话：删成功而索引写失败时，索引会指向已经不存在的快照，
            // 用户既恢复不了那条，新上传的包也没有索引条目。
            let evictions = catalog::select_evictions(&index, params.keep_snapshots);
            // 用 HashSet 判存在：`Vec::contains` 是线性扫，条目多时这里会退化成
            // O(n·m) 的字符串比较。
            let evict_set: BTreeSet<&str> = evictions.iter().map(String::as_str).collect();
            index
                .snapshots
                .retain(|s| !evict_set.contains(s.id.as_str()));
            block_on(catalog::save_index(provider, &index)).map_err(|e| e.to_string())?;
            // 索引已发布，对象清理失败只影响体积，不影响正确性。
            for evict in &evictions {
                if let Err(e) = block_on(provider.delete(&catalog::snapshot_key(evict))) {
                    tracing::warn!(snapshot = %evict, error = %e, "删除过期快照失败，索引已不再引用它");
                }
            }
            pushed = Some(id);
        }
    }

    // --- 7. 更新基线 ---
    //
    // 基线记的是「这一轮确认过两边一致的内容」。真正被跳过的存档单位（实例运行中、
    // 不在本机）不能写进去：否则下次同步会把它当成「本机未变、远端变了」，把用户
    // 当时的选择反转。
    //
    // 反过来，**只推模式下一个存档都不会落地**（没有拉取阶段），但它们的基线必须
    // 照记。早先这里用「是否在 applied_units 里」当门槛，于是只推模式的存档单位
    // 永远进不了基线，每一轮都按首次同步判成冲突 —— 定时只推任务因此永远推不动。
    let new_baseline_map = if want_push {
        local_manifest
            .as_ref()
            .map(fingerprints)
            .unwrap_or_default()
    } else {
        remote_map.clone()
    };
    let new_baseline_map: std::collections::BTreeMap<String, baseline::BaselineEntry> =
        new_baseline_map
            .into_iter()
            .filter(|(path, _)| {
                let unit = super::sync_unit(path);
                if !unit.starts_with(snapshot::P_SAVES_PREFIX) {
                    return true;
                }
                !skipped_units.contains(&unit)
            })
            .collect();

    let provider = params.provider_id.to_string();
    baseline::update(|state| {
        state.set_provider(
            &provider,
            ProviderBaseline {
                entries: new_baseline_map,
                synced_at: Some(chrono::Local::now().to_rfc3339()),
            },
        );
    })
    .map_err(|e| format!("保存同步基线失败: {e}"))?;

    let nothing_moved = pushed.is_none() && pulled.is_none();
    Ok(RunResult::Done(RunOutcome {
        pushed,
        pulled,
        unchanged: unchanged || nothing_moved,
        warnings,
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
    can_adopt_remote: bool,
) -> ConflictItem {
    let kind = if unit.starts_with(snapshot::P_SAVES_PREFIX) {
        "saves"
    } else {
        "config"
    };
    // 指纹必须是**单位级聚合**，不能只取第一条分叉路径：存档单位是实例级聚合
    // （`level.dat` + 上百个 `region/*.mca`）。只报第一条时，用户看着 `level.dat`
    // 的 R1 选了「采用云端」，另一台设备只改了某个 `.mca` 并推了 R2，重跑时这条
    // 指纹仍等于 R1 → 校验通过 → 整份 R2 落地，用户从没确认过那个版本。
    //
    // 聚合该单位下全部路径的 `path + sha256`（本地与远端各一份），任一条新增、
    // 删除或修改都会改变摘要；快照不变时摘要稳定，原裁决继续有效。
    let unit_paths: BTreeSet<&String> = local
        .keys()
        .chain(remote.keys())
        .filter(|path| super::sync_unit(path) == unit)
        .collect();
    let digest = |map: &BTreeMap<String, BaselineEntry>| -> String {
        let mut hasher = Sha256::new();
        for path in &unit_paths {
            match map.get(*path) {
                Some(e) => {
                    hasher.update(path.as_bytes());
                    hasher.update(b"\0");
                    hasher.update(e.sha256.as_bytes());
                    hasher.update(b"\0");
                }
                None => {
                    hasher.update(path.as_bytes());
                    hasher.update(b"\0<absent>\0");
                }
            }
        }
        format!("{:x}", hasher.finalize())
    };
    ConflictItem {
        path: unit.to_string(),
        kind,
        local_sha256: digest(local),
        remote_sha256: digest(remote),
        can_adopt_remote,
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
        is_running: ctx.is_running,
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
///
/// 用借用的切片而不是 `bytes.to_vec()`：`Cursor<&[u8]>` 就够，复制一份
/// 几十 MB 的包只是为了读几百字节的清单不值得。
fn read_manifest_from_zip(bytes: &[u8]) -> Result<Manifest, String> {
    let cursor = std::io::Cursor::new(bytes);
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
