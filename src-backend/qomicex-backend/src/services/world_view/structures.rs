// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::nbt::{Reader, Tag};
use super::{region, WorldViewService};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Era {
    Legacy,
    Classic,
    Caves,
    Modern,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Generation {
    pub era: Era,
    pub large_biomes: bool,
}

pub(super) fn generation(data: &Tag) -> Option<Generation> {
    let (minor, patch) = if let Some(version) = data.get("Version") {
        if version.get("Snapshot").and_then(Tag::as_i32) == Some(1) {
            return None;
        }
        let mut parts = version.get("Name")?.as_str()?.split('.');
        let major = parts.next()?;
        let minor = parts.next()?.parse::<u8>().ok()?;
        let patch = match parts.next() {
            Some(value) => value.parse::<u8>().ok()?,
            None => 0,
        };
        if parts.next().is_some() {
            return None;
        }
        match (major, minor) {
            ("1", 6..=21) => (minor, patch),
            ("26", 1..=3) => (26, 0),
            _ => return None,
        }
    } else if data.get("DataVersion").is_none() && data.get("RandomSeed").is_some() {
        // 1.9 之前没有 Version，结构起点保存在独立的 data/*.dat 中。
        (8, 0)
    } else {
        return None;
    };
    let era = match (minor, patch) {
        (0..=12, _) => Era::Legacy,
        (13..=17, _) => Era::Classic,
        (18, _) | (19, 0..=2) => Era::Caves,
        _ => Era::Modern,
    };
    let features = if minor < 16 {
        data.get("MapFeatures")?
    } else {
        data.get("WorldGenSettings")?.get("generate_features")?
    };
    if features.as_i32()? != 1 {
        return None;
    }
    Some(Generation {
        era,
        large_biomes: large_biomes(data, minor)?,
    })
}

pub(super) fn large_biomes(data: &Tag, minor: u8) -> Option<bool> {
    if minor < 16 {
        return Some(match data.get("generatorName")?.as_str()? {
            "default" | "amplified" => false,
            "largeBiomes" => true,
            _ => return None,
        });
    }
    let settings = data.get("WorldGenSettings")?;
    let Some(dims) = settings.get("dimensions") else {
        return Some(false);
    };
    let generator = dims.get("minecraft:overworld")?.get("generator")?;
    if generator.get("type")?.as_str()? != "minecraft:noise" {
        return None;
    }
    let mut source_large = None;
    if let Some(source) = generator.get("biome_source") {
        match source.get("type")?.as_str()? {
            "minecraft:vanilla_layered" if minor < 18 => {
                source_large = Some(
                    source
                        .get("large_biomes")
                        .and_then(Tag::as_i32)
                        .unwrap_or(0)
                        == 1,
                );
            }
            "minecraft:multi_noise" if source.get("preset")?.as_str()? == "minecraft:overworld" => {
            }
            _ => return None,
        }
    }
    let settings_large = match generator.get("settings")?.as_str()? {
        "minecraft:overworld" | "minecraft:amplified" => false,
        "minecraft:large_biomes" => true,
        _ => return None,
    };
    Some(source_large.unwrap_or(settings_large))
}

#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct StructurePoint {
    x: i32,
    z: i32,
    confirmed: bool,
}

impl WorldViewService {
    pub(crate) fn structure_batch(
        &self,
        key: &str,
        kind: &str,
        points: &[[i32; 2]],
    ) -> Result<Vec<StructurePoint>, String> {
        let (dir, generation) = {
            let mut sessions = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
            sessions.touch(key);
            let world = &sessions.map.get(key).ok_or("尚未打开任何存档")?.world;
            let dim = world.dimension(0).ok_or("主世界不存在")?;
            let generation = world.structure_generation.ok_or("不支持的世界生成设置")?;
            let dir = if generation.era == Era::Legacy {
                world.save_dir.join("data")
            } else {
                PathBuf::from(&dim.region_dir)
            };
            (dir, generation)
        };
        if generation.era == Era::Legacy {
            return legacy_starts(&dir, kind);
        }
        let mut results = Vec::new();
        let single = points.len() == 1;
        for &[x, z] in points {
            match lookup(&dir, kind, x, z) {
                Ok(Some(point)) => {
                    if point.confirmed || generation.era != Era::Classic || kind == "stronghold" {
                        results.push(point);
                    }
                }
                Ok(None) => {}
                Err(error) if single => return Err(error),
                Err(error) => tracing::warn!(%error, x, z, kind, "批量结构核对跳过无法读取的候选"),
            }
        }
        Ok(results)
    }

    pub(crate) fn structure_start(
        &self,
        key: &str,
        kind: &str,
        x: i32,
        z: i32,
    ) -> Result<Option<[i32; 2]>, String> {
        let dir = {
            let mut sessions = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
            sessions.touch(key);
            let session = sessions.map.get(key).ok_or("尚未打开任何存档")?;
            let dim = session.world.dimension(0).ok_or("主世界不存在")?;
            PathBuf::from(&dim.region_dir)
        };
        Ok(lookup(&dir, kind, x, z)?
            .filter(|p| p.confirmed)
            .map(|p| [p.x, p.z]))
    }
}

fn lookup(dir: &Path, kind: &str, x: i32, z: i32) -> Result<Option<StructurePoint>, String> {
    // 要塞的群系修正范围是 ±112 格。按 region 分组，未探索区域只尝试打开至多 4 个文件。
    let r = if kind == "stronghold" { 7 } else { 0 };
    let (cx, cz) = (x >> 4, z >> 4);
    let mut unknown = false;
    for rx in (cx - r) >> 5..=(cx + r) >> 5 {
        for rz in (cz - r) >> 5..=(cz + r) >> 5 {
            let path = region::region_path(dir, rx * 32, rz * 32);
            // 搜索跨越大量稀疏区域，不长期占用瓦片缓存的句柄；重复搜索需看到新增区块。
            let Some(file) = region::RegionFile::open(&path) else {
                if path.try_exists().map_err(|e| e.to_string())? {
                    return Err("无法读取区域文件头".into());
                }
                unknown = true;
                continue;
            };
            for i in (cx - r).max(rx * 32)..=(cx + r).min(rx * 32 + 31) {
                for j in (cz - r).max(rz * 32)..=(cz + r).min(rz * 32 + 31) {
                    let Some(bytes) = file.read_chunk(i, j)? else {
                        unknown = true;
                        continue;
                    };
                    match start_state(&bytes, kind)? {
                        Some(true) => {
                            return Ok(Some(StructurePoint {
                                x: i * 16 + 8,
                                z: j * 16 + 8,
                                confirmed: true,
                            }));
                        }
                        Some(false) => (),
                        None => unknown = true,
                    }
                }
            }
        }
    }
    Ok(unknown.then_some(StructurePoint {
        x: cx * 16 + 8,
        z: cz * 16 + 8,
        confirmed: false,
    }))
}

fn matches_id(id: &str, kind: &str) -> bool {
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    id.eq_ignore_ascii_case(kind)
        || (kind == "village" && (id.starts_with("village_") || id == "New_Village"))
}

fn legacy_starts(dir: &Path, kind: &str) -> Result<Vec<StructurePoint>, String> {
    use qomicex_core::util::nbt_full::{self, NbtValue};
    let name = match kind {
        "village" => "Village.dat",
        "monument" => "Monument.dat",
        "mansion" => "Mansion.dat",
        "stronghold" => "Stronghold.dat",
        _ => return Err("无效的结构".into()),
    };
    let bytes = match std::fs::read(dir.join(name)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let root = nbt_full::read(&bytes).map_err(|e| e.to_string())?;
    let Some(NbtValue::Compound(data)) = root.get("data") else {
        return Err("缺少结构数据".into());
    };
    let Some(NbtValue::Compound(features)) = data.get("Features") else {
        return Err("缺少结构起点".into());
    };
    let mut results = Vec::new();
    for (_, feature) in features.iter() {
        let NbtValue::Compound(start) = feature else {
            continue;
        };
        let (Some(NbtValue::String(id)), Some(NbtValue::Int(x)), Some(NbtValue::Int(z))) =
            (start.get("id"), start.get("ChunkX"), start.get("ChunkZ"))
        else {
            continue;
        };
        if matches_id(id, kind)
            && !matches!(start.get("Valid"), Some(NbtValue::Byte(0)))
            && (-1_875_000..1_875_000).contains(x)
            && (-1_875_000..1_875_000).contains(z)
        {
            results.push(StructurePoint {
                x: x * 16 + 8,
                z: z * 16 + 8,
                confirmed: true,
            });
        }
    }
    Ok(results)
}

// 未写入起点表与已生成但没有有效起点是两种不同状态。References 不代表当前区块有起点。
fn start_state(bytes: &[u8], kind: &str) -> Result<Option<bool>, String> {
    fn visit(r: &mut Reader<'_>, kind: &str, depth: u32) -> Result<Option<bool>, String> {
        let mut state = (depth == 3).then_some(false);
        let mut empty = false;
        loop {
            let tag = r.u8()?;
            if tag == 0 {
                return Ok(if empty { None } else { state });
            }
            let name = r.string()?;
            match (depth, name.as_str(), tag) {
                (0, "Level", 10) => state = visit(r, kind, 1)?,
                (0 | 1, "structures" | "Structures", 10) => state = visit(r, kind, 2)?,
                (2, "starts" | "Starts", 10) => state = visit(r, kind, 3)?,
                (3, _, 10) => {
                    if visit(r, kind, 4)? == Some(true) {
                        state = Some(true);
                    }
                }
                (4, "id", 8) => state = Some(matches_id(&r.string()?, kind)),
                (0 | 1, "Status", 8) => {
                    empty = matches!(r.string()?.as_str(), "empty" | "minecraft:empty");
                }
                _ => r.skip(tag, depth)?,
            }
        }
    }
    let mut r = Reader::new(bytes);
    if r.u8()? != 10 {
        return Err("chunk root is not a compound".into());
    }
    r.string()?;
    visit(&mut r, kind, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRONGHOLD: &[u8] = b"\x0a\0\0\x0a\0\x0astructures\x0a\0\x06starts\x0a\0\x01s\x08\0\x02id\0\x14minecraft:stronghold\0\0\0\0";
    const VILLAGE: &[u8] = b"\x0a\0\0\x0a\0\x0astructures\x0a\0\x06starts\x0a\0\x01v\x08\0\x02id\0\x18minecraft:village_plains\0\0\0\0";

    #[test]
    fn checks_across_negative_region_boundaries_within_seven_chunks() {
        use qomicex_core::util::nbt_full::{write_gzip, NbtCompound};
        use std::fs;

        let dir = std::env::temp_dir().join(format!("qmx-structure-{}", uuid::Uuid::new_v4()));
        let region_dir = dir.join("region");
        fs::create_dir_all(&region_dir).unwrap();
        use qomicex_core::util::nbt_full::NbtValue;
        let mut version = NbtCompound::new();
        version.insert("Name".into(), NbtValue::String("1.20.1".into()));
        let mut settings = NbtCompound::new();
        settings.insert("generate_features".into(), NbtValue::Byte(1));
        let mut data = NbtCompound::new();
        data.insert("Version".into(), NbtValue::Compound(version));
        data.insert("WorldGenSettings".into(), NbtValue::Compound(settings));
        let mut root = NbtCompound::new();
        root.insert("Data".into(), NbtValue::Compound(data));
        fs::write(dir.join("level.dat"), write_gzip(&root).unwrap()).unwrap();
        // (-1, -1) 是 r.-1.-1 的最后一个区块，原始 NBT 放在第 2 号扇区。
        let mut file = vec![0u8; 8192];
        file[4092..4096].copy_from_slice(&[0, 0, 2, 1]);
        file.extend_from_slice(&(STRONGHOLD.len() as u32 + 1).to_be_bytes());
        file.push(3);
        file.extend_from_slice(STRONGHOLD);
        file.resize(12288, 0);
        fs::write(region_dir.join("r.-1.-1.mca"), file).unwrap();

        let svc = WorldViewService::new();
        svc.open("w".into(), &dir, crate::test_support::saves())
            .unwrap();
        assert_eq!(
            svc.structure_start("w", "stronghold", 104, 104),
            Ok(Some([-8, -8]))
        );
        assert_eq!(svc.structure_start("w", "stronghold", 120, 104), Ok(None));
        assert_eq!(
            svc.structure_batch("w", "stronghold", &[[104, 104]])
                .unwrap(),
            vec![StructurePoint {
                x: -8,
                z: -8,
                confirmed: true,
            }]
        );
        // (-1,-1) 的起点表只有要塞；未生成的 (0,0) 才需要预测村庄。
        assert_eq!(
            svc.structure_batch("w", "village", &[[-8, -8], [8, 8]])
                .unwrap(),
            vec![StructurePoint {
                x: 8,
                z: 8,
                confirmed: false,
            }]
        );
        svc.close(Some("w"));
        assert!(svc.structure_start("w", "stronghold", 0, 0).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn batch_skips_corrupt_regions_and_keeps_valid_results() {
        use qomicex_core::util::nbt_full::{write_gzip, NbtCompound, NbtValue};
        use std::fs;

        let dir =
            std::env::temp_dir().join(format!("qmx-structure-batch-{}", uuid::Uuid::new_v4()));
        let region_dir = dir.join("region");
        fs::create_dir_all(&region_dir).unwrap();
        let mut version = NbtCompound::new();
        version.insert("Name".into(), NbtValue::String("1.20.1".into()));
        let mut settings = NbtCompound::new();
        settings.insert("generate_features".into(), NbtValue::Byte(1));
        let mut data = NbtCompound::new();
        data.insert("Version".into(), NbtValue::Compound(version));
        data.insert("WorldGenSettings".into(), NbtValue::Compound(settings));
        let mut root = NbtCompound::new();
        root.insert("Data".into(), NbtValue::Compound(data));
        fs::write(dir.join("level.dat"), write_gzip(&root).unwrap()).unwrap();

        let mut corrupt = vec![0u8; 8192];
        corrupt[0..4].copy_from_slice(&[0, 0, 2, 1]);
        corrupt.extend_from_slice(&2u32.to_be_bytes());
        corrupt.push(5);
        corrupt.push(0);
        corrupt.resize(12288, 0);
        fs::write(region_dir.join("r.0.0.mca"), corrupt).unwrap();

        let mut valid = vec![0u8; 8192];
        valid[0..4].copy_from_slice(&[0, 0, 2, 1]);
        valid.extend_from_slice(&(VILLAGE.len() as u32 + 1).to_be_bytes());
        valid.push(3);
        valid.extend_from_slice(VILLAGE);
        valid.resize(12288, 0);
        fs::write(region_dir.join("r.1.0.mca"), valid).unwrap();

        let svc = WorldViewService::new();
        svc.open("w".into(), &dir, crate::test_support::saves())
            .unwrap();
        assert!(svc.structure_start("w", "village", 8, 8).is_err());
        assert!(svc.structure_batch("w", "village", &[[8, 8]]).is_err());
        assert_eq!(
            svc.structure_batch("w", "village", &[[8, 8], [520, 8]])
                .unwrap(),
            vec![StructurePoint {
                x: 520,
                z: 8,
                confirmed: true,
            }]
        );
        svc.close(Some("w"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn generation_checks_the_overworld_preset() {
        fn compound(entries: impl IntoIterator<Item = (&'static str, Tag)>) -> Tag {
            Tag::Compound(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
        }
        let string = |s: &str| Tag::String(s.into());
        for (source, preset, expected) in [
            (
                "minecraft:multi_noise",
                "minecraft:large_biomes",
                Some(true),
            ),
            ("minecraft:multi_noise", "minecraft:overworld", Some(false)),
            ("minecraft:multi_noise", "mod:custom", None),
            ("minecraft:fixed", "minecraft:overworld", None),
        ] {
            let generator = compound([
                ("type", string("minecraft:noise")),
                ("settings", string(preset)),
                (
                    "biome_source",
                    compound([
                        ("type", string(source)),
                        ("preset", string("minecraft:overworld")),
                    ]),
                ),
            ]);
            let dims = compound([("minecraft:overworld", compound([("generator", generator)]))]);
            let settings = compound([("dimensions", dims), ("generate_features", Tag::Byte(1))]);
            let data = compound([
                ("Version", compound([("Name", string("1.21.4"))])),
                ("WorldGenSettings", settings),
            ]);
            assert_eq!(generation(&data).map(|g| g.large_biomes), expected);
            assert_eq!(
                super::super::seed_map::SeedMap::from_data(&data).is_some(),
                expected.is_some()
            );
        }
    }

    #[test]
    fn generation_reads_layered_large_biomes() {
        fn compound(entries: impl IntoIterator<Item = (&'static str, Tag)>) -> Tag {
            Tag::Compound(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
        }
        let string = |s: &str| Tag::String(s.into());
        for (flag, settings, expected) in [
            (None, "minecraft:overworld", false),
            (None, "minecraft:large_biomes", false),
            (Some(0), "minecraft:large_biomes", false),
            (Some(1), "minecraft:overworld", true),
        ] {
            let mut source = vec![("type", string("minecraft:vanilla_layered"))];
            if let Some(flag) = flag {
                source.push(("large_biomes", Tag::Byte(flag)));
            }
            let generator = compound([
                ("type", string("minecraft:noise")),
                ("settings", string(settings)),
                ("biome_source", compound(source)),
            ]);
            let dims = compound([("minecraft:overworld", compound([("generator", generator)]))]);
            let settings = compound([("dimensions", dims), ("generate_features", Tag::Byte(1))]);
            let data = compound([
                ("Version", compound([("Name", string("1.17.1"))])),
                ("WorldGenSettings", settings),
            ]);
            assert_eq!(generation(&data).map(|g| g.large_biomes), Some(expected));
        }
    }

    #[test]
    fn generation_keeps_1_19_patch_for_strongholds() {
        fn compound(entries: impl IntoIterator<Item = (&'static str, Tag)>) -> Tag {
            Tag::Compound(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
        }
        let string = |s: &str| Tag::String(s.into());
        for (name, expected) in [("1.19.2", Era::Caves), ("1.19.3", Era::Modern)] {
            let settings = compound([("generate_features", Tag::Byte(1))]);
            let data = compound([
                ("Version", compound([("Name", string(name))])),
                ("WorldGenSettings", settings),
            ]);
            assert_eq!(generation(&data).unwrap().era, expected);
        }
    }

    #[test]
    fn reads_legacy_features_without_a_version_tag() {
        use qomicex_core::util::nbt_full::{write_gzip, NbtCompound, NbtValue};
        let data = Tag::Compound(std::collections::HashMap::from([
            ("RandomSeed".into(), Tag::Long(0)),
            ("MapFeatures".into(), Tag::Byte(1)),
            ("generatorName".into(), Tag::String("default".into())),
        ]));
        assert_eq!(generation(&data).unwrap().era, Era::Legacy);
        let dir = std::env::temp_dir().join(format!("qmx-legacy-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut start = NbtCompound::new();
        start.insert("id".into(), NbtValue::String("Village".into()));
        start.insert("ChunkX".into(), NbtValue::Int(-1));
        start.insert("ChunkZ".into(), NbtValue::Int(4));
        let mut features = NbtCompound::new();
        features.insert("[-1,4]".into(), NbtValue::Compound(start.clone()));
        start.insert("Valid".into(), NbtValue::Byte(0));
        features.insert("invalid".into(), NbtValue::Compound(start));
        let mut data = NbtCompound::new();
        data.insert("Features".into(), NbtValue::Compound(features));
        let mut root = NbtCompound::new();
        root.insert("data".into(), NbtValue::Compound(data));
        std::fs::write(dir.join("Village.dat"), write_gzip(&root).unwrap()).unwrap();
        assert_eq!(
            legacy_starts(&dir, "village").unwrap(),
            vec![StructurePoint {
                x: -8,
                z: 72,
                confirmed: true,
            }]
        );
        assert!(legacy_starts(&dir, "mansion").unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_only_valid_structure_starts() {
        assert_eq!(start_state(STRONGHOLD, "stronghold"), Ok(Some(true)));
        assert_eq!(start_state(STRONGHOLD, "village"), Ok(Some(false)));
        assert_eq!(start_state(VILLAGE, "village"), Ok(Some(true)));
        let legacy = b"\x0a\0\0\x0a\0\x05Level\x0a\0\x0aStructures\x0a\0\x06Starts\x0a\0\x07Village\x08\0\x02id\0\x07Village\0\0\0\0\0";
        assert_eq!(start_state(legacy, "village"), Ok(Some(true)));
        assert_eq!(start_state(legacy, "mansion"), Ok(Some(false)));
        let invalid = b"\x0a\0\0\x0a\0\x0astructures\x0a\0\x06starts\x0a\0\x0astronghold\x08\0\x02id\0\x07INVALID\0\0\0\0";
        assert_eq!(start_state(invalid, "stronghold"), Ok(Some(false)));
        let reference = b"\x0a\0\0\x0a\0\x0astructures\x0a\0\x0aReferences\x0c\0\x14minecraft:stronghold\0\0\0\x01\0\0\0\0\0\0\0\x01\0\0\0";
        assert_eq!(start_state(reference, "stronghold"), Ok(None));
        let empty = b"\x0a\0\0\x0a\0\x0astructures\x0a\0\x06starts\0\0\x08\0\x06Status\0\x0fminecraft:empty\0";
        assert_eq!(start_state(empty, "village"), Ok(None));
        assert!(start_state(&STRONGHOLD[..15], "stronghold").is_err());
    }
}
