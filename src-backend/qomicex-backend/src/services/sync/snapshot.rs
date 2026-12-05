// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 打包与解包。
//!
//! 打包：从本机读用户数据 → 投影/脱敏 → 写 zip（清单最后写，先算完所有条目）。
//! 解包：读 zip → 校验清单 → 逐条核对 SHA-256 → 落到暂存目录。
//!
//! 两条不可省略的防护：
//! 1. **解包必须走 [`crate::services::archive`]**：它已经带 zip-slip 与解压炸弹上限，
//!    自己再写一份迟早会漂移。
//! 2. **校验清单里的哈希**：包可能在传输中被截断/篡改；只解不解校验等于接受任意内容。

use std::io::Write;
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use super::config::SyncConfig;
use super::manifest::{sha256_hex, Entry, Manifest, MANIFEST_NAME};
use super::settings_projection;

/// 包内固定文件名。
pub const P_SETTINGS: &str = "settings.json";
pub const P_INSTANCES: &str = "instances.json";
pub const P_GROUPS: &str = "groups.json";
pub const P_FAVORITES: &str = "favorites/resource_favorites.json";
pub const P_FAVORITE_FOLDERS: &str = "favorites/resource_favorite_folders.json";
pub const P_PLUGIN_STATES: &str = "plugins/plugin-states.json";
pub const P_PLUGIN_PERMISSIONS: &str = "plugins/plugin-permissions.json";
pub const P_INSTANCE_CONFIG_PREFIX: &str = "instance-config/";
pub const P_SAVES_PREFIX: &str = "saves/";

/// 打包阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackStage {
    /// 读配置与清单
    Collect,
    /// 读存档文件
    Saves,
    /// 压缩写盘
    Packing,
}

/// 打包进度回调。
pub struct PackProgress {
    pub stage: PackStage,
    pub percent: f64,
    pub current_file: Option<String>,
}

/// 打包需要的本地上下文（由调用方从 AppState 取，避免本模块依赖服务单例）。
pub struct PackContext<'a> {
    /// 当前设置（已加载的最新快照）。
    pub settings: &'a crate::settings::SettingsResponse,
    /// 实例服务（读实例清单）。
    pub instances: &'a crate::services::instance::InstanceService,
    /// 运行中实例查询：命中时跳过其 `saves/`。每次打包实时查询。
    pub is_running: &'a dyn Fn(&str) -> bool,
}

/// 一次「哪些实例的存档要进包」的判定结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavesSelection {
    /// 真正会打包的实例 id。
    pub included: Vec<String>,
    /// 因运行中而跳过的实例 id（用于前端提示，不视为失败）。
    pub skipped_running: Vec<String>,
}

/// 依据配置、运行状态与 `include_saves` 计算实际参与打包的存档实例。
///
/// 抽成纯函数是为了能单测「运行中跳过」这条最不显眼、后果最重的规则。
pub fn select_saves_instances(
    cfg: &SyncConfig,
    running_ids: &[String],
    include_saves: bool,
) -> SavesSelection {
    let mut selection = SavesSelection::default();
    if !include_saves {
        return selection;
    }
    for id in cfg.save_instance_ids() {
        if cfg.schedule.skip_saves_while_running && running_ids.iter().any(|r| r == &id) {
            selection.skipped_running.push(id);
        } else {
            selection.included.push(id);
        }
    }
    selection
}

/// 构建同步包。
///
/// `cancel` 每一批文件检查一次；置位时返回 [`super::CANCELLED`]。
pub fn build_package(
    ctx: &PackContext<'_>,
    cfg: &SyncConfig,
    include_saves: bool,
    progress: &mut dyn FnMut(PackProgress),
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<Vec<u8>, String> {
    use std::sync::atomic::Ordering;

    progress(PackProgress {
        stage: PackStage::Collect,
        percent: 0.0,
        current_file: None,
    });

    // 实时查询运行状态：从排队到真正打包之间用户可能刚启动了游戏，
    // 此刻的存档可能正被写入。
    //
    // 判定按**存档目录**而不是实例 id：多个实例可能共用同一个存档目录
    // （非隔离模式都落在 `{gameDir}/saves`），只要有一个实例在运行，
    // 那个目录就不能打包。
    let instances = ctx.instances.get_all();
    let running_ids: Vec<String> = instances
        .iter()
        .filter(|i| (ctx.is_running)(&i.id))
        .map(|i| i.id.clone())
        .collect();
    let running_dirs: Vec<std::path::PathBuf> = instances
        .iter()
        .filter(|i| (ctx.is_running)(&i.id))
        .filter_map(super::snapshot::saves_dir)
        .collect();
    let mut selection = select_saves_instances(cfg, &running_ids, include_saves);
    // 再按目录过滤一遍：把「存档目录正被运行中实例占用」的实例挪到 skipped。
    // 目录级判定必须保留（共享目录下只按 id 判会漏），但同样受配置开关约束 ——
    // 用户显式关掉 `skip_saves_while_running` 就是接受「打包运行中存档」，
    // 这里不该无条件跳过让他怎么关都没用。
    if cfg.schedule.skip_saves_while_running && !running_dirs.is_empty() {
        let mut still_included = Vec::new();
        for id in std::mem::take(&mut selection.included) {
            let blocked = instances
                .iter()
                .find(|i| i.id == id)
                .and_then(super::snapshot::saves_dir)
                .is_some_and(|dir| running_dirs.iter().any(|r| r == &dir));
            if blocked {
                selection.skipped_running.push(id);
            } else {
                still_included.push(id);
            }
        }
        selection.included = still_included;
    }
    if !selection.skipped_running.is_empty() {
        tracing::info!(
            skipped = ?selection.skipped_running,
            "同步跳过运行中实例（或其存档目录）的存档"
        );
    }

    // 收集「包内路径 → 内容」，内容为 None 表示直接读磁盘文件（存档）。
    let mut entries: Vec<(String, Content)> = Vec::new();

    // 1. 设置投影
    let settings_value = settings_projection::project(ctx.settings)?;
    entries.push((
        P_SETTINGS.to_string(),
        Content::Bytes(serde_json::to_vec_pretty(&settings_value).map_err(|e| e.to_string())?),
    ));

    // 2. 实例清单投影：剥账号令牌、图标 base64、游戏目录
    let projected: Vec<serde_json::Value> = instances.iter().map(project_instance).collect();
    entries.push((
        P_INSTANCES.to_string(),
        Content::Bytes(serde_json::to_vec_pretty(&projected).map_err(|e| e.to_string())?),
    ));

    // 3. 实例独立配置（已是白名单导出，不含 javaPath/账号）
    for inst in &instances {
        let map = crate::services::instance_config::export_map(inst);
        if map.is_empty() {
            continue;
        }
        entries.push((
            format!("{P_INSTANCE_CONFIG_PREFIX}{}.json", inst.id),
            Content::Bytes(serde_json::to_vec_pretty(&map).map_err(|e| e.to_string())?),
        ));
    }

    // 4. 其余单文件数据（缺失就跳过，不算错误）
    let base = crate::settings::resolve_base_dir();
    for (path_in_pkg, disk) in [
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
        if disk.is_file() {
            entries.push((path_in_pkg.to_string(), Content::Disk(disk)));
        }
    }

    if cancelled.load(Ordering::Relaxed) {
        return Err(super::CANCELLED.to_string());
    }

    // 5. 存档
    if !selection.included.is_empty() {
        let total = selection.included.len();
        for (idx, id) in selection.included.iter().enumerate() {
            if cancelled.load(Ordering::Relaxed) {
                return Err(super::CANCELLED.to_string());
            }
            let Some(inst) = instances.iter().find(|i| &i.id == id) else {
                tracing::warn!(instance_id = %id, "参与存档同步的实例已不存在，跳过");
                continue;
            };
            let Some(dir) = saves_dir(inst) else {
                tracing::warn!(instance_id = %id, "实例存档目录解析失败，跳过");
                continue;
            };
            if !dir.is_dir() {
                continue;
            }
            progress(PackProgress {
                stage: PackStage::Saves,
                percent: (idx as f64 / total as f64) * 80.0,
                current_file: Some(inst.name.clone()),
            });
            collect_saves(&dir, id, &mut entries)?;
        }
    }

    if cancelled.load(Ordering::Relaxed) {
        return Err(super::CANCELLED.to_string());
    }

    // 6. 压缩
    progress(PackProgress {
        stage: PackStage::Packing,
        percent: 85.0,
        current_file: None,
    });
    let mut manifest = Manifest::new(
        include_saves && !selection.included.is_empty(),
        selection.included.clone(),
    );
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let total = entries.len().max(1);
    for (i, (path, content)) in entries.iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err(super::CANCELLED.to_string());
        }
        let bytes = content.read()?;
        manifest.entries.push(Entry {
            path: path.clone(),
            sha256: sha256_hex(&bytes),
            size: bytes.len() as u64,
        });
        zip.start_file(path.as_str(), opts)
            .map_err(|e| format!("写入压缩包条目 {path} 失败: {e}"))?;
        zip.write_all(&bytes)
            .map_err(|e| format!("写入压缩包条目 {path} 失败: {e}"))?;
        progress(PackProgress {
            stage: PackStage::Packing,
            percent: 85.0 + (i as f64 / total as f64) * 15.0,
            current_file: Some(path.clone()),
        });
    }

    let manifest = manifest.finish();
    manifest.validate()?;
    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    zip.start_file(MANIFEST_NAME, opts)
        .map_err(|e| format!("写入清单失败: {e}"))?;
    zip.write_all(&manifest_json)
        .map_err(|e| format!("写入清单失败: {e}"))?;

    let bytes = zip
        .finish()
        .map_err(|e| format!("生成同步包失败: {e}"))?
        .into_inner();
    progress(PackProgress {
        stage: PackStage::Packing,
        percent: 100.0,
        current_file: None,
    });
    Ok(bytes)
}

/// 条目内容来源。
enum Content {
    Bytes(Vec<u8>),
    Disk(PathBuf),
}

impl Content {
    fn read(&self) -> Result<Vec<u8>, String> {
        match self {
            Content::Bytes(b) => Ok(b.clone()),
            Content::Disk(p) => {
                std::fs::read(p).map_err(|e| format!("读取 {} 失败: {e}", p.display()))
            }
        }
    }
}

/// 实例清单投影：剥掉账号凭据、图标 base64、以及本机绝对路径。
///
/// `accessToken` / `accountUuid` 是**可直接登录**的凭据，`iconData` 是体积炸弹
/// （几十个整合包图标能把 instances.json 撑到 10 MB 以上），`gameDir` 换机无效，
/// `javaPath` 是另一台机器上不存在的绝对路径。前者绝不能上云，后两者跨机无意义。
fn project_instance(inst: &crate::services::instance::GameInstance) -> serde_json::Value {
    let raw = serde_json::to_value(inst).unwrap_or(serde_json::Value::Null);
    let serde_json::Value::Object(mut obj) = raw else {
        return serde_json::Value::Null;
    };
    for key in [
        "accessToken",
        "accountUuid",
        "accountName",
        "iconData",
        "gameDir",
        "resolvedGameDir",
        "javaPath",
    ] {
        obj.remove(key);
    }
    serde_json::Value::Object(obj)
}

/// 实例存档目录。与 `instance_files::category_dir` 同口径：隔离实例在版本目录下，
/// 非隔离实例在 `gameDir` 根下。
pub fn saves_dir(inst: &crate::services::instance::GameInstance) -> Option<PathBuf> {
    let root = crate::services::instance_config::resolve_game_root(&inst.game_dir);
    let isolated = inst
        .version_isolation
        .unwrap_or_else(|| crate::settings::load_settings().version_isolation);
    Some(if isolated {
        crate::services::instance_config::version_dir(&inst.game_dir, &inst.name)?.join("saves")
    } else {
        root.join("saves")
    })
}

/// 递归收集存档文件。跳过符号链接（避免把链接目标的大目录灌进包里）。
fn collect_saves(
    root: &Path,
    instance_id: &str,
    out: &mut Vec<(String, Content)>,
) -> Result<(), String> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        // 读不到子目录就整体失败：静默跳过会产出一个**看起来完整**的包，
        // 恢复回去等于丢掉那部分存档，而这不会有任何提示。
        let read = std::fs::read_dir(&dir)
            .map_err(|e| format!("读取存档目录 {} 失败: {e}", dir.display()))?;
        for entry in read {
            let entry =
                entry.map_err(|e| format!("读取存档目录 {} 条目失败: {e}", dir.display()))?;
            let path = entry.path();
            let meta = entry
                .metadata()
                .map_err(|e| format!("读取 {} 元信息失败: {e}", path.display()))?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .map_err(|_| format!("存档路径越界: {}", path.display()))?;
            let rel = rel.to_string_lossy().replace('\\', "/");
            out.push((
                format!("{P_SAVES_PREFIX}{instance_id}/{rel}"),
                Content::Disk(path),
            ));
        }
    }
    Ok(())
}

/// 解包结果。
#[derive(Debug)]
pub struct Unpacked {
    pub manifest: Manifest,
    /// 解出来的内容目录。
    pub dir: PathBuf,
}

/// 解包到 `dest`，并逐条校验哈希。
///
/// 校验失败会返回错误，调用方必须在**写入本机数据之前**失败 —— 半截包绝不能落盘。
pub fn unpack(zip_path: &Path, dest: &Path) -> Result<Unpacked, String> {
    if dest.exists() {
        std::fs::remove_dir_all(dest)
            .map_err(|e| format!("清理暂存目录 {} 失败: {e}", dest.display()))?;
    }
    std::fs::create_dir_all(dest).map_err(|e| format!("创建暂存目录失败: {e}"))?;

    crate::services::archive::extract_zip_file(zip_path, dest)?;

    let manifest_path = dest.join(MANIFEST_NAME);
    let raw = std::fs::read(&manifest_path)
        .map_err(|e| format!("同步包缺少清单 {MANIFEST_NAME}: {e}"))?;
    let manifest: Manifest =
        serde_json::from_slice(&raw).map_err(|e| format!("清单解析失败: {e}"))?;
    manifest.validate()?;

    for entry in &manifest.entries {
        let path = dest.join(entry.path.replace('/', std::path::MAIN_SEPARATOR_STR));
        if !path.is_file() {
            return Err(format!("同步包缺少条目：{}", entry.path));
        }
        let actual = super::manifest::sha256_file_hex(&path)
            .map_err(|e| format!("校验 {} 失败: {e}", entry.path))?;
        if actual != entry.sha256 {
            return Err(format!("同步包条目校验失败（可能已损坏）：{}", entry.path));
        }
        let size = path
            .metadata()
            .map(|m| m.len())
            .map_err(|e| format!("读取 {} 大小失败: {e}", entry.path))?;
        if size != entry.size {
            return Err(format!("同步包条目大小不符：{}", entry.path));
        }
    }

    // 清单之外的条目一律拒绝：只校验「清单里有的都在」是不够的，包里可以
    // 夹带任意额外文件，而恢复流程按清单挑路径时会把它们留在暂存目录里
    // （当前不会写入本机，但留着等于一份未被校验过的数据躺在磁盘上）。
    let declared: std::collections::HashSet<&str> =
        manifest.entries.iter().map(|e| e.path.as_str()).collect();
    let mut stack = vec![dest.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let read = std::fs::read_dir(&dir)
            .map_err(|e| format!("读取解包目录 {} 失败: {e}", dir.display()))?;
        for entry in read {
            let entry = entry.map_err(|e| format!("读取解包条目失败: {e}"))?;
            let path = entry.path();
            let meta = entry
                .metadata()
                .map_err(|e| format!("读取 {} 元信息失败: {e}", path.display()))?;
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let rel = path
                .strip_prefix(dest)
                .map_err(|_| format!("解包路径越界: {}", path.display()))?;
            let rel = rel.to_string_lossy().replace('\\', "/");
            if rel == MANIFEST_NAME {
                continue;
            }
            if !declared.contains(rel.as_str()) {
                return Err(format!("同步包含清单之外的条目：{rel}"));
            }
        }
    }

    Ok(Unpacked {
        manifest,
        dir: dest.to_path_buf(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn cfg_with_saves(ids: &[&str]) -> SyncConfig {
        let mut cfg = SyncConfig::default();
        for id in ids {
            cfg.set_instance_saves(id, true);
        }
        cfg
    }

    #[test]
    fn running_instances_are_skipped_only_when_configured() {
        let cfg = cfg_with_saves(&["a", "b"]);
        let running = vec!["b".to_string()];

        let sel = select_saves_instances(&cfg, &running, true);
        assert_eq!(sel.included, vec!["a"]);
        assert_eq!(sel.skipped_running, vec!["b"]);

        let mut cfg2 = cfg.clone();
        cfg2.schedule.skip_saves_while_running = false;
        let sel = select_saves_instances(&cfg2, &running, true);
        assert_eq!(sel.included, vec!["a", "b"]);
        assert!(sel.skipped_running.is_empty());
    }

    #[test]
    fn include_saves_false_includes_nothing() {
        let cfg = cfg_with_saves(&["a"]);
        let sel = select_saves_instances(&cfg, &[], false);
        assert!(sel.included.is_empty());
        assert!(sel.skipped_running.is_empty());
    }

    #[test]
    fn instance_projection_drops_credentials_and_paths() {
        let inst = crate::services::instance::GameInstance {
            id: "i1".into(),
            name: "1.20.1".into(),
            game_version: "1.20.1".into(),
            loader: Some("fabric".into()),
            loader_version: Some("0.15".into()),
            java_path: Some(r"C:\Java\bin\javaw.exe".into()),
            max_memory: 4096,
            memory_mode: Some("custom".into()),
            game_dir: r"D:\mc".into(),
            resolved_game_dir: Some(r"D:\mc".into()),
            account_name: Some("alice".into()),
            account_uuid: Some("uuid".into()),
            access_token: Some("tok".into()),
            icon_data: Some("data:image/png;base64,xxx".into()),
            ..Default::default()
        };
        let v = project_instance(&inst);
        for key in [
            "accessToken",
            "accountUuid",
            "accountName",
            "iconData",
            "gameDir",
            "resolvedGameDir",
            "javaPath",
        ] {
            assert!(v.get(key).is_none(), "{key} 不应进同步包");
        }
        assert_eq!(v["gameVersion"], serde_json::json!("1.20.1"));
        assert_eq!(v["maxMemory"], serde_json::json!(4096));
    }

    #[test]
    fn unpack_rejects_tampered_entry() {
        // 先造一个只有 settings.json 的最小包
        let dir = std::env::temp_dir().join(format!("qmx-sync-unpack-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("pkg.zip");
        let mut manifest = Manifest::new(false, vec![]);
        manifest.entries.push(Entry {
            path: P_SETTINGS.to_string(),
            sha256: sha256_hex(b"{\"a\":1}"),
            size: 7,
        });
        manifest = manifest.finish();
        {
            let f = std::fs::File::create(&zip_path).unwrap();
            let mut zip = ZipWriter::new(f);
            let opts =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            zip.start_file(P_SETTINGS, opts).unwrap();
            zip.write_all(b"{\"a\":2}").unwrap(); // 内容与哈希不符
            zip.start_file(MANIFEST_NAME, opts).unwrap();
            zip.write_all(&serde_json::to_vec(&manifest).unwrap())
                .unwrap();
            zip.finish().unwrap();
        }
        let err = unpack(&zip_path, &dir.join("out")).unwrap_err();
        assert!(err.contains("校验失败"), "实际错误：{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_flag_aborts_packing() {
        let dir = std::env::temp_dir().join(format!("qmx-sync-cancel-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let instances = crate::services::instance::InstanceService::new_for_test(&dir);
        let settings = crate::settings::SettingsResponse::default();
        let ctx = PackContext {
            settings: &settings,
            instances: &instances,
            is_running: &|_: &str| false,
        };
        let cancelled = AtomicBool::new(true);
        let cfg = SyncConfig::default();
        let mut noop = |_: PackProgress| {};
        let err = build_package(&ctx, &cfg, false, &mut noop, &cancelled).unwrap_err();
        assert_eq!(err, super::super::CANCELLED);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
