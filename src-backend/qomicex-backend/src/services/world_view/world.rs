// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use qomicex_core::api::local::SavesManager;

use super::palette::{self, Palette, PlayerInfo, Waypoint};

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DimensionInfo {
    pub id: i32,
    pub name: String,
    pub region_dir: String,
    pub chunk_count: u32,
    pub has_data: bool,
    /// 该维度可能包含的最低方块 Y（含）。
    pub min_y: i32,
    /// 该维度可能包含的最高方块 Y（含）。
    pub max_y: i32,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldInfo {
    pub save_dir: String,
    pub save_name: String,
    pub level_name: String,
    pub world_seed: String,
    pub(super) seed_map: Option<super::seed_map::SeedMapInfo>,
    pub can_predict_structures: bool,
    pub(super) structure_generation: Option<super::structures::Generation>,
    pub instance_root: String,
    pub dimensions: Vec<DimensionInfo>,
    pub player: Option<PlayerInfo>,
    pub waypoints: Vec<Waypoint>,
    pub palette_entries: usize,
    pub palette_mapped_blocks: usize,
}

pub struct World {
    pub save_dir: PathBuf,
    pub instance_root: PathBuf,
    pub level_dat: PathBuf,
    pub(super) seed_map: Option<super::seed_map::SeedMap>,
    pub dimensions: Vec<DimensionInfo>,
    pub palette: Palette,
    pub waypoints: Vec<Waypoint>,
    pub player: Option<PlayerInfo>,
    pub(super) structure_generation: Option<super::structures::Generation>,
    pub saves: Arc<dyn SavesManager + Send + Sync>,
}

/// Anvil region 文件的位置表（location table）长度：1024 项 × 4 字节 = 4 KiB。
/// 每项第 4 个字节是扇区数，非 0 表示该区块存在。计数只需这 4 KiB。
const REGION_HEADER_LEN: usize = 4096;

/// 统计目录下的 `.mca` 文件数与其中的区块总数。
///
/// 只读每个文件的**头部 4 KiB**（位置表），不再整文件读入：`.mca` 单个可达数 MB
/// 至数十 MB，此前 `std::fs::read` 会把整个文件读进内存，而实际只用前 4 KiB，
/// 大存档 open 时的峰值内存与耗时都与 region 文件总大小成正比（#233）。
fn count_regions(dir: &Path) -> (u32, u32) {
    use std::io::Read;

    let mut files = 0u32;
    let mut chunks = 0u32;
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return (0, 0),
    };
    let mut header = [0u8; REGION_HEADER_LEN];
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("mca") {
            continue;
        }
        files += 1;
        // 保留旧实现的长度门槛（>= 8192：头部 4 KiB + 至少一个扇区），只把
        // 「整文件读入」换成「读头部 4 KiB」——计数只用到位置表，语义不变。
        let Ok(meta) = std::fs::metadata(&p) else {
            continue;
        };
        if meta.len() < 8192 {
            continue;
        }
        let Ok(mut f) = std::fs::File::open(&p) else {
            continue;
        };
        if f.read_exact(&mut header).is_err() {
            continue;
        }
        for i in 0..1024 {
            if header[i * 4 + 3] != 0 {
                chunks += 1;
            }
        }
    }
    (files, chunks)
}

/// Detect instance root: walk up from save dir until a `journeymap` or `mods` dir is found.
fn detect_instance_root(save_dir: &Path) -> PathBuf {
    let mut cur = save_dir.to_path_buf();
    for _ in 0..5 {
        if cur.join("journeymap").exists() || cur.join("mods").exists() {
            return cur;
        }
        match cur.parent() {
            Some(p) => cur = p.to_path_buf(),
            None => break,
        }
    }
    save_dir
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| save_dir.to_path_buf())
}

pub fn open_world(
    save_dir: &Path,
    instance_root_override: Option<PathBuf>,
    saves: Arc<dyn SavesManager + Send + Sync>,
) -> Result<World, String> {
    if !save_dir.is_dir() {
        return Err(format!("存档目录不存在: {}", save_dir.display()));
    }
    let level_dat = palette::find_level_dat(save_dir);
    if !level_dat.is_file() {
        return Err(format!("找不到 level.dat: {}", level_dat.display()));
    }
    let instance_root = instance_root_override.unwrap_or_else(|| detect_instance_root(save_dir));

    let palette = Palette::load(&instance_root, &level_dat)?;
    let save_name = read_level_name(&level_dat, saves.as_ref()).unwrap_or_else(|| {
        save_dir
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    });

    let mut dimensions = Vec::new();
    // Overworld (legacy layout: <save>/region).
    // Only listed when it actually has chunks; 26.1+ saves keep the overworld
    // under dimensions/minecraft/overworld/ instead.
    let (files, chunks) = count_regions(&save_dir.join("region"));
    if files > 0 {
        let region_dir = save_dir.join("region");
        let (min_y, max_y) = detect_height_range(&region_dir);
        dimensions.push(DimensionInfo {
            id: 0,
            name: palette::dimension_name(0, &instance_root.join("config"))
                .unwrap_or_else(|| "主世界".into()),
            region_dir: region_dir.to_string_lossy().into_owned(),
            chunk_count: chunks,
            has_data: true,
            min_y,
            max_y,
        });
    }

    // DIM* dirs (1.7 - 1.21)
    let mut dim_ids: Vec<i32> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(save_dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(rest) = name.strip_prefix("DIM") {
                if let Ok(id) = rest.parse::<i32>() {
                    dim_ids.push(id);
                }
            }
        }
    }
    dim_ids.sort();
    for id in dim_ids {
        let dir = save_dir.join(format!("DIM{}", id)).join("region");
        let (files, chunks) = count_regions(&dir);
        if files == 0 {
            continue;
        }
        let (min_y, max_y) = detect_height_range(&dir);
        dimensions.push(DimensionInfo {
            id,
            name: palette::dimension_name(id, &instance_root.join("config"))
                .unwrap_or_else(|| format!("DIM{}", id)),
            region_dir: dir.to_string_lossy().into_owned(),
            chunk_count: chunks,
            has_data: true,
            min_y,
            max_y,
        });
    }

    // dimensions/<namespace>/<name>/region (26.1+)
    //
    // From 26.1 snapshot 6 every dimension lives under a namespace folder;
    // the overworld is no longer `region/` and the nether/end are no longer
    // `DIM-1/`/`DIM1/`.
    scan_namespaced_dimensions(save_dir, &instance_root, &mut dimensions);

    let waypoints = palette::load_waypoints(&instance_root, &save_name);
    let preview = palette::load_level_preview(&level_dat).unwrap_or_default();

    Ok(World {
        save_dir: save_dir.to_path_buf(),
        instance_root,
        level_dat,
        dimensions,
        palette,
        waypoints,
        player: preview.player,
        structure_generation: preview.structures,
        seed_map: preview.seed_map,
        saves,
    })
}

/// Scan the 26.1+ `dimensions/<namespace>/<name>/region` layout.
///
/// Dimension ids are not stored on disk in this layout, so the three vanilla
/// dimensions are mapped to their conventional ids and any other dimension
/// gets a stable id derived from its name (negative, to avoid clashing with
/// the vanilla ids and with legacy `DIM<n>` folders).
fn scan_namespaced_dimensions(
    save_dir: &Path,
    instance_root: &Path,
    dimensions: &mut Vec<DimensionInfo>,
) {
    let root = save_dir.join("dimensions");
    let Ok(namespaces) = std::fs::read_dir(&root) else {
        return;
    };
    let mut found: Vec<(i32, String, PathBuf, u32, u32)> = Vec::new();

    for ns_entry in namespaces.flatten() {
        if !ns_entry.path().is_dir() {
            continue;
        }
        let ns = ns_entry.file_name().to_string_lossy().into_owned();
        let Ok(names) = std::fs::read_dir(ns_entry.path()) else {
            continue;
        };
        for name_entry in names.flatten() {
            if !name_entry.path().is_dir() {
                continue;
            }
            let name = name_entry.file_name().to_string_lossy().into_owned();
            let region_dir = name_entry.path().join("region");
            let (files, chunks) = count_regions(&region_dir);
            if files == 0 {
                continue;
            }
            let full = format!("{}:{}", ns, name);
            let id = stable_dimension_id(&full);
            found.push((id, full, region_dir, files, chunks));
        }
    }

    found.sort_by_key(|(id, _, _, _, _)| *id);
    for (id, full, region_dir, _files, chunks) in found {
        // Skip anything already listed (a converted save may have both
        // layouts, and the legacy scan runs first).
        if dimensions.iter().any(|d| d.id == id && d.has_data) {
            continue;
        }
        let name = palette::dimension_name(id, &instance_root.join("config"))
            .unwrap_or_else(|| full.clone());
        let (min_y, max_y) = detect_height_range(&region_dir);
        dimensions.push(DimensionInfo {
            id,
            name,
            region_dir: region_dir.to_string_lossy().into_owned(),
            chunk_count: chunks,
            has_data: true,
            min_y,
            max_y,
        });
    }
}

pub(super) fn stable_dimension_id(name: &str) -> i32 {
    match name {
        "minecraft:overworld" => return 0,
        "minecraft:the_nether" => return -1,
        "minecraft:the_end" => return 1,
        _ => {}
    }
    let mut h: u32 = 2166136261;
    for b in name.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(16777619);
    }
    // Map into -2_000_000..=-1_000_001 to stay clear of -1 (nether).
    -1_000_001 - (h % 1_000_000) as i32
}

/// 维度在垂直方向可能包含的方块坐标范围。
pub const LEGACY_MIN_Y: i32 = 0;
pub const LEGACY_MAX_Y: i32 = 255;

/// 采样一个已生成区块，推断该维度的方块 Y 范围。
///
/// 1.13+ 的区块携带**完整** section 列表（含空 section），因此极值就是维度的
/// 真实上下限：1.20 主世界报 section -4..19，即方块 Y -64..319。模组数据包
/// 还能进一步改动两端，采样会跟随世界实际使用的范围。
///
/// 1.13 之前的区块只存非空 section（GTNH 只有 Y=0..4），极值无法代表世界
/// 高度，这类回退到原版旧范围 0..255。
///
/// 返回 `(min_y, max_y)`。
fn detect_height_range(region_dir: &Path) -> (i32, i32) {
    let Some((min_sec, max_sec)) = sample_section_range(region_dir) else {
        return (LEGACY_MIN_Y, LEGACY_MAX_Y);
    };
    (min_sec * 16, max_sec * 16 + 15)
}

/// region 目录下第一个可读的 1.13+ 区块的 section-Y 极值。
///
/// 旧格式区块返回 `None`：它们的 section 列表是稀疏的，不能用来推导维度范围。
fn sample_section_range(region_dir: &Path) -> Option<(i32, i32)> {
    let entries = std::fs::read_dir(region_dir).ok()?;
    let mut regions: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("mca"))
        .collect();
    regions.sort();

    for region in regions.iter().take(2) {
        let Ok(data) = std::fs::read(region) else {
            continue;
        };
        if data.len() < 8192 {
            continue;
        }
        for i in 0..1024 {
            if data[i * 4 + 3] == 0 {
                continue;
            }
            let cx = (i % 32) as i32 + region_coord(region, true) * 32;
            let cz = (i / 32) as i32 + region_coord(region, false) * 32;
            let Ok(Some(chunk)) = super::render::load_chunk(region_dir, cx, cz) else {
                continue;
            };
            // `block_states` 只存在于 1.13+ 扁平化格式，而那正是会存完整
            // section 列表的格式。
            if !chunk.sections.iter().any(|s| s.block_states.is_some()) {
                return None;
            }
            let min = chunk.sections.iter().map(|s| s.y).min()?;
            let max = chunk.sections.iter().map(|s| s.y).max()?;
            return Some((min, max));
        }
    }
    None
}

/// 从 `r.<x>.<z>.mca` 文件名解析 region 的 X 或 Z 坐标。
fn region_coord(path: &Path, x: bool) -> i32 {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return 0;
    };
    let mut parts = stem.split('.');
    if parts.next() != Some("r") {
        return 0;
    }
    let first = parts
        .next()
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    let second = parts
        .next()
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    if x {
        first
    } else {
        second
    }
}

/// 表示「不做高度过滤」的 `ymax` 值。
///
/// 沿用历史上的 `u32::MAX` 数值，但参数本身是有符号的：1.18+ 的世界最低到
/// Y=-64，过滤器必须能表达负高度，而 `u32` 解析会拒绝负值并静默回退到全高。
pub const YMAX_FULL: i64 = 4294967295;

/// 把 `ymax` 解析到某个维度的真实高度范围。
///
/// `YMAX_FULL` 必须解析为该维度自身的天花板——而不是固定的 255，那会在
/// 1.20+ 的世界里静默隐藏所有 Y>255 的方块。
pub fn resolve_ymax(ymax: i64, dim: &DimensionInfo) -> i32 {
    if ymax == YMAX_FULL {
        dim.max_y
    } else {
        ymax.clamp(dim.min_y as i64, dim.max_y as i64) as i32
    }
}

pub fn read_level_name(level_dat: &Path, saves: &dyn SavesManager) -> Option<String> {
    let save_dir = level_dat.parent()?.to_str()?;
    saves.read_level_info(save_dir)?.name
}

pub fn read_world_seed(level_dat: &Path, saves: &dyn SavesManager) -> Option<String> {
    let save_dir = level_dat.parent()?.to_str()?;
    saves.read_level_info(save_dir)?.seed.map(|v| v.to_string())
}

impl World {
    pub fn info(&self) -> WorldInfo {
        let name = read_level_name(&self.level_dat, self.saves.as_ref()).unwrap_or_default();
        WorldInfo {
            save_dir: self.save_dir.to_string_lossy().into_owned(),
            save_name: name.clone(),
            level_name: name,
            world_seed: read_world_seed(&self.level_dat, self.saves.as_ref()).unwrap_or_default(),
            seed_map: self.seed_map.as_ref().map(|map| map.info()),
            can_predict_structures: self.structure_generation.is_some(),
            structure_generation: self.structure_generation,
            instance_root: self.instance_root.to_string_lossy().into_owned(),
            dimensions: self.dimensions.clone(),
            player: self.player.clone(),
            waypoints: self.waypoints.clone(),
            palette_entries: self.palette.by_uid_len(),
            palette_mapped_blocks: self.palette.block_names.len(),
        }
    }

    pub fn dimension(&self, id: i32) -> Option<&DimensionInfo> {
        self.dimensions.iter().find(|d| d.id == id)
    }
}

/// Map of dim id -> palette lookups used by the renderer.
pub fn dims_by_id(world: &World) -> HashMap<i32, String> {
    world
        .dimensions
        .iter()
        .map(|d| (d.id, d.name.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use qomicex_core::util::nbt_full::{self, NbtCompound, NbtValue};

    fn write_save(name: &str, data: NbtCompound) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("qomicex_world_view_test_{}", std::process::id()))
            .join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let mut root = NbtCompound::new();
        root.insert("Data".to_string(), NbtValue::Compound(data));
        std::fs::write(dir.join("level.dat"), nbt_full::write_gzip(&root).unwrap()).unwrap();
        dir
    }

    #[test]
    fn seed_map_uses_the_open_session_even_when_structures_are_disabled() {
        let mut data = NbtCompound::new();
        let mut version = NbtCompound::new();
        version.insert("Name".into(), NbtValue::String("1.21.8".into()));
        data.insert("Version".into(), NbtValue::Compound(version));
        let mut settings = NbtCompound::new();
        settings.insert("seed".into(), NbtValue::Long(-9123456789012345678));
        settings.insert("generate_features".into(), NbtValue::Byte(0));
        data.insert("WorldGenSettings".into(), NbtValue::Compound(settings));
        let dir = write_save("seed_map", data);
        let region = dir.join("region");
        std::fs::create_dir_all(&region).unwrap();
        std::fs::write(region.join("r.0.0.mca"), [0u8; 8192]).unwrap();

        let service = super::super::WorldViewService::new();
        let info = service
            .open("map".into(), &dir, crate::test_support::saves())
            .unwrap();
        assert!(!info.can_predict_structures);
        assert_eq!(info.world_seed, "-9123456789012345678");
        let json = serde_json::to_value(&info).unwrap();
        assert_eq!(json["seedMap"]["version"], "1.21.8");
        assert_eq!(json["seedMap"]["palette"]["1"][0], "plains");
        let ids = service.biome_tile("map", 0, 0, -1, 0, 64).unwrap();
        assert_eq!(ids.len(), 64 * 64);
        assert!(service.biome_tile("map", 0, 0, 0, 0, 500).is_err());
        assert!(service.biome_tile("map", -1, 0, 0, 0, 64).is_err());
        service.close(Some("map"));
        assert!(service.biome_tile("map", 0, 0, -1, 0, 64).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn prediction_requires_supported_worldgen_even_without_a_player() {
        for (version, features, expected) in [
            ("1.20.1", 1, true),
            ("1.21", 0, false),
            ("1.16.5", 1, true),
            ("1.17.1", 0, false),
            ("1.18.2", 1, true),
            ("1.21.2-pre1", 1, false),
            ("26.1", 1, true),
            ("26.3", 1, true),
            ("26.4", 1, false),
        ] {
            let mut data = NbtCompound::new();
            let mut v = NbtCompound::new();
            v.insert("Name".into(), NbtValue::String(version.into()));
            data.insert("Version".into(), NbtValue::Compound(v));
            let mut settings = NbtCompound::new();
            settings.insert("generate_features".into(), NbtValue::Byte(features));
            data.insert("WorldGenSettings".into(), NbtValue::Compound(settings));
            let dir = write_save("prediction", data);
            let preview = palette::load_level_preview(&dir.join("level.dat")).unwrap();
            assert!(preview.player.is_none());
            assert_eq!(preview.structures.is_some(), expected, "{version}");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn level_name_and_seed_follow_level_dat() {
        let mut data = NbtCompound::new();
        data.insert(
            "LevelName".to_string(),
            NbtValue::String("Seed World".to_string()),
        );
        data.insert("RandomSeed".to_string(), NbtValue::Long(111));
        let mut wgs = NbtCompound::new();
        wgs.insert("seed".to_string(), NbtValue::Long(-9000));
        data.insert("WorldGenSettings".to_string(), NbtValue::Compound(wgs));
        let dir = write_save("wgs", data);
        let level_dat = dir.join("level.dat");
        let saves = crate::test_support::saves();

        assert_eq!(
            read_level_name(&level_dat, saves.as_ref()).as_deref(),
            Some("Seed World")
        );
        // WorldGenSettings.seed 优先于 RandomSeed
        assert_eq!(
            read_world_seed(&level_dat, saves.as_ref()).as_deref(),
            Some("-9000")
        );
        let _ = std::fs::remove_dir_all(&dir);

        // 旧格式：只有 RandomSeed
        let mut data = NbtCompound::new();
        data.insert(
            "LevelName".to_string(),
            NbtValue::String("Old World".to_string()),
        );
        data.insert("RandomSeed".to_string(), NbtValue::Long(987_654_321));
        let dir = write_save("legacy", data);
        let level_dat = dir.join("level.dat");

        assert_eq!(
            read_world_seed(&level_dat, saves.as_ref()).as_deref(),
            Some("987654321")
        );
        let world = World {
            save_dir: dir.clone(),
            instance_root: dir.clone(),
            level_dat: level_dat.clone(),
            dimensions: Vec::new(),
            palette: palette::Palette::empty(),
            waypoints: Vec::new(),
            player: None,
            structure_generation: None,
            seed_map: None,
            saves: saves.clone(),
        };
        let info = world.info();
        assert_eq!(info.save_name, "Old World");
        assert_eq!(info.level_name, "Old World");
        assert_eq!(info.world_seed, "987654321");
        let _ = std::fs::remove_dir_all(&dir);

        // 文件缺失 → None / 空串
        let missing = std::env::temp_dir()
            .join(format!("qomicex_world_view_missing_{}", std::process::id()))
            .join("level.dat");
        assert_eq!(read_level_name(&missing, saves.as_ref()), None);
        assert_eq!(read_world_seed(&missing, saves.as_ref()), None);
    }
}
