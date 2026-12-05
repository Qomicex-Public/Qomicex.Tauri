// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 把解包后的内容写回本机。
//!
//! 这是唯一会**覆盖用户数据**的地方，因此每条写入都经过 [`super::journal::apply`]：
//! 先备份、再写、失败回滚。三类写入：
//!
//! 1. **设置**：与当前设置合并（[`super::settings_projection::apply_to`]），
//!    本机路径字段永远不会被云端覆盖。
//! 2. **实例清单 / 分组 / 收藏夹 / 插件状态**：整文件替换。这些都是「云端即真相」
//!    的集合型数据，合并语义（谁赢哪一条）会把实现复杂度和出错面拉满，而收益
//!    很小 —— 用户真正在意的是切过去之后「东西都在」。
//! 3. **存档**：按实例整目录替换，冲突已由上层裁决，这里只执行。

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::journal::WriteBatch;
use super::snapshot::{
    P_FAVORITES, P_FAVORITE_FOLDERS, P_GROUPS, P_INSTANCES, P_INSTANCE_CONFIG_PREFIX,
    P_PLUGIN_PERMISSIONS, P_PLUGIN_STATES, P_SAVES_PREFIX, P_SETTINGS,
};
use super::SyncContext;
use crate::services::launch_tracker::LaunchBlockGuard;

/// 恢复结果。
#[derive(Debug, Clone, Default)]
pub struct AppliedRestore {
    /// 非致命提示（跳过的实例、未知条目等）。
    pub warnings: Vec<String>,
    /// 真正落地的存档单位（`saves/<instanceId>`）。
    pub applied_units: Vec<String>,
    /// 本轮请求过、但因实例运行中/不在本机而**没有**落地的存档单位。
    ///
    /// 调用方只应把**这些**排除出基线：运行中被跳过的存档不能记为已同步，
    /// 否则下次同步会把它判成「本机没变、远端变了」，把用户的选择反转。
    /// 反过来，只推模式下一个存档都不落地，但它们的基线必须照记 ——
    /// 否则下一轮又按首次同步判成冲突，永远推不出去。
    pub skipped_units: Vec<String>,
    /// 实际请求处理的条目路径。
    pub restored_entries: Vec<String>,
}

/// 执行恢复。
///
/// `unpacked_dir`：解包暂存目录；`entries`：要应用的条目路径（按用户裁决裁剪后）。
pub fn execute(
    ctx: &SyncContext<'_>,
    unpacked_dir: &Path,
    entries: &[String],
) -> Result<AppliedRestore, String> {
    let base = crate::settings::resolve_base_dir();
    let mut batch = WriteBatch::default();
    let mut notes: Vec<String> = Vec::new();
    // 实际会被写入的条目（用于回报 restored，不含被跳过的）。
    let mut written_entries: Vec<String> = Vec::new();

    // 0. 先挑出本版本不认识的条目：这些既不写盘也要提示，
    //    否则「包里多了一个新字段」会静默丢掉，用户完全不知道同步少做了什么。
    for path in entries {
        let known = matches!(
            path.as_str(),
            P_SETTINGS
                | P_INSTANCES
                | P_GROUPS
                | P_FAVORITES
                | P_FAVORITE_FOLDERS
                | P_PLUGIN_STATES
                | P_PLUGIN_PERMISSIONS
        ) || path.starts_with(P_INSTANCE_CONFIG_PREFIX)
            || path.starts_with(P_SAVES_PREFIX);
        if !known {
            notes.push(format!("未知条目已忽略：{path}"));
        }
    }

    // 1. 设置：合并而不是整文件替换
    if entries.iter().any(|e| e == P_SETTINGS) {
        let remote_raw = std::fs::read(unpacked_dir.join(P_SETTINGS))
            .map_err(|e| format!("读取包内设置失败: {e}"))?;
        let remote: Value = serde_json::from_slice(&remote_raw)
            .map_err(|e| format!("包内设置不是合法 JSON: {e}"))?;
        let local = crate::settings::load_settings();
        let merged = super::settings_projection::apply_to(&local, &remote)?;
        let merged_json =
            serde_json::to_vec_pretty(&merged).map_err(|e| format!("序列化设置失败: {e}"))?;
        batch
            .file_writes
            .push((base.join("QML").join("settings.json"), merged_json));
        written_entries.push(P_SETTINGS.to_string());
    }

    // 2. 单文件替换
    for (pkg_path, target) in [
        (P_INSTANCES, base.join("data").join("instances.json")),
        (P_GROUPS, base.join("data").join("groups.json")),
        (
            P_FAVORITES,
            base.join("data").join("resource_favorites.json"),
        ),
        (
            P_FAVORITE_FOLDERS,
            base.join("data").join("resource_favorite_folders.json"),
        ),
        (P_PLUGIN_STATES, base.join("plugin-states.json")),
        (P_PLUGIN_PERMISSIONS, base.join("plugin-permissions.json")),
    ] {
        if !entries.iter().any(|e| e == pkg_path) {
            continue;
        }
        let data = std::fs::read(unpacked_dir.join(pkg_path))
            .map_err(|e| format!("读取包内 {pkg_path} 失败: {e}"))?;
        // 先校验能解析：把损坏的 JSON 写进本机等于制造一次数据丢失。
        if serde_json::from_slice::<Value>(&data).is_err() {
            notes.push(format!("包内 {pkg_path} 不是合法 JSON，已跳过"));
            continue;
        }
        // `instances.json` 必须能反序列化成完整的实例列表：只判「是数组」
        // 挡不住字段错位（如 `maxMemory` 是字符串），那种文件写进去后
        // `load_from_file` 会整份解析失败退回空表 —— 用户全部实例消失。
        if pkg_path == P_INSTANCES {
            match serde_json::from_slice::<Vec<crate::services::instance::GameInstance>>(&data) {
                Ok(list) => {
                    // 空列表是合法的（用户确实没有实例），照常恢复。
                    if list.is_empty() {
                        tracing::info!("同步包里的实例列表为空");
                    }
                }
                Err(e) => {
                    notes.push(format!("包内 {pkg_path} 不是合法的实例列表，已跳过: {e}"));
                    continue;
                }
            }
        }
        batch.file_writes.push((target, data));
        written_entries.push(pkg_path.to_string());
    }

    // 3. 实例独立配置：只采纳白名单键（instance_config 的导入规则）
    for pkg_path in entries
        .iter()
        .filter(|p| p.starts_with(P_INSTANCE_CONFIG_PREFIX))
    {
        let id = pkg_path
            .trim_start_matches(P_INSTANCE_CONFIG_PREFIX)
            .trim_end_matches(".json");
        let Some(inst) = ctx.instances.get_by_id(id) else {
            notes.push(format!("实例 {id} 不在本机，跳过配置"));
            continue;
        };
        let data = std::fs::read(unpacked_dir.join(pkg_path))
            .map_err(|e| format!("读取包内 {pkg_path} 失败: {e}"))?;
        let value: Value = match serde_json::from_slice(&data) {
            Ok(v) => v,
            Err(e) => {
                notes.push(format!("包内 {pkg_path} 解析失败，跳过: {e}"));
                continue;
            }
        };
        let sanitized = crate::services::instance_config::sanitize_import_map(&value);
        if sanitized.is_empty() {
            continue;
        }
        // `merge_imported` 在版本目录不存在时返回 `Ok(false)`（什么都没写）。
        // 只判 `Err` 会把它当成成功，前端显示「已恢复 N 项」而实际没动。
        match crate::services::instance_config::merge_imported(
            &inst.game_dir,
            &inst.name,
            &sanitized,
        ) {
            Ok(true) => written_entries.push(pkg_path.clone()),
            Ok(false) => notes.push(format!(
                "实例 {} 的版本目录不存在，跳过配置 {}",
                inst.name, pkg_path
            )),
            Err(e) => notes.push(format!("写入实例 {} 配置失败: {e}", inst.name)),
        }
    }

    // 4. 存档：整目录替换（冲突已在上层裁决）
    let save_ids: Vec<String> = entries
        .iter()
        .filter_map(|p| p.strip_prefix(P_SAVES_PREFIX))
        .filter_map(|rest| rest.split('/').next())
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut applied_saves: Vec<String> = Vec::new();
    // 本轮请求过但没落地的存档：调用方据此把它们排除出基线。
    let mut skipped_saves: Vec<String> = Vec::new();
    // 运行中实例的存档目录：共享目录模式下，一个目录可能被多个实例引用，
    // 只要其中一个在运行，整个目录都不能被替换（打包侧 `build_package` 同口径）。
    let running_dirs: Vec<PathBuf> = ctx
        .instances
        .get_all()
        .iter()
        .filter(|i| (ctx.is_running)(&i.id))
        .filter_map(super::snapshot::saves_dir)
        .collect();
    // 目标目录 → 首次命中的实例 id。共享目录只保留一条，否则同一个 target 会进两次
    // `dir_replaces`：第二条的 rename 在 Windows 上对非空目录必然失败，退回复制后
    // 会把第二个实例的文件逐个覆盖进第一个的目录，产出混合两个存档的损坏结果。
    let mut claimed_targets: std::collections::BTreeMap<PathBuf, String> =
        std::collections::BTreeMap::new();
    for id in save_ids {
        let unit = format!("{P_SAVES_PREFIX}{id}");
        let Some(inst) = ctx.instances.get_by_id(&id) else {
            notes.push(format!("实例 {id} 不在本机，跳过存档"));
            skipped_saves.push(unit);
            continue;
        };
        let Some(target) = super::snapshot::saves_dir(&inst) else {
            notes.push(format!("实例 {} 的存档目录无法解析，跳过", inst.name));
            skipped_saves.push(unit);
            continue;
        };
        let staged = unpacked_dir.join(P_SAVES_PREFIX).join(&id);
        if !staged.is_dir() {
            skipped_saves.push(unit);
            continue;
        }
        // 运行中实例（含共用同一目录的其他实例）一律跳过，否则会抽走
        // 正在读写的存档目录。
        if (ctx.is_running)(&id) || running_dirs.contains(&target) {
            notes.push(format!(
                "实例 {} 或共用其存档目录的实例正在运行，跳过存档恢复",
                inst.name
            ));
            skipped_saves.push(unit);
            continue;
        }
        if let Some(first) = claimed_targets.get(&target) {
            // 同一个磁盘目录已被另一个实例的条目认领：包内两份内容指向同一批文件，
            // 落地一份即可，另一份跳过并告知用户。
            notes.push(format!(
                "实例 {} 与 {first} 共用存档目录，只恢复其中一份",
                inst.name
            ));
            skipped_saves.push(unit);
            continue;
        }
        claimed_targets.insert(target.clone(), id.clone());
        batch.dir_replaces.push((target, staged));
        applied_saves.push(id);
    }

    // 取得这些实例的启动门，覆盖「最后一次运行状态检查 → 写入完成」整段。
    //
    // `try_block_launch` 在同一把锁内完成「确认没在运行也没在启动准备中 → 设门」，
    // 与启动侧的 `try_begin_launch`（查门 → 登记准备中）互为对偶，两边不会同时
    // 判定可以。早先这里是「查运行状态 + 设门」两步，中间有窗口：
    // 检查通过后用户点启动，同步照样替换存档，游戏随后跑在刚被换掉的目录上。
    let gate_tracker = ctx.launch_tracker;
    let mut _guards: Vec<LaunchBlockGuard> = Vec::new();
    if let Some(t) = gate_tracker {
        let mut blocked: Vec<String> = Vec::new();
        for id in &applied_saves {
            match t.try_block_launch(id) {
                Some(guard) => _guards.push(guard),
                None => {
                    notes.push(format!("实例 {id} 在恢复过程中启动，跳过其存档"));
                    skipped_saves.push(format!("{P_SAVES_PREFIX}{id}"));
                    blocked.push(id.clone());
                }
            }
        }
        if !blocked.is_empty() {
            applied_saves.retain(|id| !blocked.contains(id));
            batch.dir_replaces.retain(|(target, _)| {
                !blocked.iter().any(|id| {
                    ctx.instances
                        .get_by_id(id)
                        .and_then(|i| super::snapshot::saves_dir(&i))
                        .is_some_and(|p| &p == target)
                })
            });
        }
    }

    // 目标根：允许写本机数据目录与各实例游戏目录
    let game_roots: Vec<PathBuf> = ctx
        .instances
        .get_all()
        .iter()
        .flat_map(|i| {
            let root = crate::services::instance_config::resolve_game_root(&i.game_dir);
            let version = crate::services::instance_config::version_dir(&i.game_dir, &i.name);
            std::iter::once(root).chain(version)
        })
        .collect();

    let mut warnings = super::journal::apply(batch, &base, &game_roots)?;
    warnings.extend(notes);
    let mut restored_entries = written_entries;
    restored_entries.extend(
        applied_saves
            .iter()
            .map(|id| format!("{P_SAVES_PREFIX}{id}")),
    );
    Ok(AppliedRestore {
        warnings,
        applied_units: applied_saves
            .into_iter()
            .map(|id| format!("{P_SAVES_PREFIX}{id}"))
            .collect(),
        skipped_units: skipped_saves,
        // 只回报真正写进去的：被跳过的实例配置、损坏的 JSON、运行中的存档
        // 都不算恢复成功，前端不该把它们算进「已恢复 N 项」。
        restored_entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 包内出现未知条目时必须只提示、不当作错误，也不能把它写进本机。
    #[test]
    fn unknown_entries_are_skipped_with_a_note() {
        let dir = std::env::temp_dir().join(format!("qmx-sync-plan-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let instances = crate::services::instance::InstanceService::new_for_test(&dir);
        let ctx = SyncContext {
            instances: &instances,
            is_running: &|_: &str| false,
            launch_tracker: None,
        };
        // 包里只有未知条目：不应产生任何写入，也不应报错。
        let result = execute(&ctx, &dir, &["mystery/thing.json".to_string()]);
        let applied = result.expect("未知条目不应让整次恢复失败");
        assert!(
            applied.warnings.iter().any(|w| w.contains("未知条目")),
            "应给出未知条目提示，实际：{:?}",
            applied.warnings
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
