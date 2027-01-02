// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{nbt::Tag, structures, WorldViewService};
use cubiomes_rs::biomes::mc;
use cubiomes_rs::generator::{
    alloc_cache, apply_seed, gen_biomes, setup_generator, Generator, LARGE_BIOMES,
};
use cubiomes_rs::range::Range;
use cubiomes_rs::util::{biome2str, init_biome_colors, str2mc};
use serde::Serialize;

#[derive(Clone)]
pub(super) struct SeedMap {
    version: String,
    mc: i32,
    large: bool,
    dimensions: Vec<i32>,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct SeedMapInfo {
    version: String,
    dimensions: Vec<i32>,
    palette: std::collections::BTreeMap<u8, (&'static str, [u8; 3])>,
}

impl SeedMap {
    pub(super) fn from_data(data: &Tag) -> Option<Self> {
        let version = data.get("Version")?;
        if version.get("Snapshot").and_then(Tag::as_i32) == Some(1) {
            return None;
        }
        let name = version.get("Name")?.as_str()?;
        let mut parts = name.split('.');
        let major = parts.next()?;
        let minor = parts.next()?.parse::<u8>().ok()?;
        let patch = parts.next().unwrap_or("0").parse::<u8>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        // 生成器按世界生成规则变更划分版本。同一组补丁使用该组最后一版。
        let mc = match (major, minor, patch) {
            ("1", 16, 0..=1) => mc::MC_1_16_1,
            ("1", 19, 0..=2) => mc::MC_1_19_2,
            ("1", 21, 0..=1) => mc::MC_1_21_1,
            ("1", 21, 6..=8) => mc::MC_1_21_6,
            ("1", 21, 9..=10) => mc::MC_1_21_9,
            ("1", 21, _) => str2mc(name),
            ("1", 9..=20, _) | ("26", 1..=4, _) => str2mc(&format!("{major}.{minor}")),
            _ => return None,
        };
        if mc == mc::UNDEF {
            return None;
        }
        let large = structures::large_biomes(data, if major == "26" { 26 } else { minor })?;
        let mut dimensions = vec![0];
        let dims = data
            .get("WorldGenSettings")
            .and_then(|s| s.get("dimensions"));
        for (id, key, preset) in [
            (-1, "minecraft:the_nether", "minecraft:nether"),
            (1, "minecraft:the_end", "minecraft:end"),
        ] {
            if let Some(dims) = dims {
                let Some(generator) = dims.get(key).and_then(|d| d.get("generator")) else {
                    continue;
                };
                if generator.get("type").and_then(Tag::as_str) != Some("minecraft:noise")
                    || generator.get("settings").and_then(Tag::as_str) != Some(preset)
                {
                    continue;
                }
                if let Some(source) = generator.get("biome_source") {
                    let vanilla = if id == 1 {
                        source.get("type").and_then(Tag::as_str) == Some("minecraft:the_end")
                    } else {
                        source.get("type").and_then(Tag::as_str) == Some("minecraft:multi_noise")
                            && source.get("preset").and_then(Tag::as_str)
                                == Some("minecraft:nether")
                    };
                    if !vanilla {
                        continue;
                    }
                }
            }
            dimensions.push(id);
        }
        Some(Self {
            version: name.into(),
            mc,
            large,
            dimensions,
        })
    }

    pub(super) fn info(&self) -> SeedMapInfo {
        let mut colors = [[0; 3]; 256];
        init_biome_colors(&mut colors);
        let palette = (0..=u8::MAX)
            .filter_map(|id| {
                biome2str(self.mc, i32::from(id)).map(|name| (id, (name, colors[id as usize])))
            })
            .collect();
        SeedMapInfo {
            version: self.version.clone(),
            dimensions: self.dimensions.clone(),
            palette,
        }
    }

    fn tile(
        &self,
        seed: i64,
        dim: i32,
        zoom: i32,
        col: i32,
        row: i32,
        height: i32,
    ) -> Result<Vec<u8>, String> {
        if !self.dimensions.contains(&dim) {
            return Err("不支持此维度的种子地图".into());
        }
        let range = tile_range(zoom, col, row, height).ok_or("无效的种子地图范围")?;
        let mut generator = Generator::default();
        setup_generator(
            &mut generator,
            self.mc,
            if self.large { LARGE_BIOMES } else { 0 },
        );
        apply_seed(&mut generator, dim, seed as u64);
        let mut ids = alloc_cache(&generator, range);
        if gen_biomes(&generator, &mut ids, range) != 0 {
            return Err("无法生成生物群系".into());
        }
        ids[..(range.sx * range.sz) as usize]
            .iter()
            .map(|&id| u8::try_from(id).map_err(|_| "无效的生物群系".into()))
            .collect()
    }
}

fn tile_range(zoom: i32, col: i32, row: i32, height: i32) -> Option<Range> {
    let scale = match zoom {
        -4 | -3 => 64,
        -2 | -1 => 16,
        0 => 4,
        1..=4 => 1,
        _ => return None,
    };
    let width = 1 << (8 - zoom);
    let side = width / scale;
    let origin = |i: i32| {
        let start = i.checked_mul(width)?;
        (start < 30_000_000 && start > -30_000_000 - width).then(|| start / scale)
    };
    Some(Range {
        y: if scale == 1 {
            height
        } else {
            height.div_euclid(4)
        },
        sy: 1,
        ..Range::new(scale, origin(col)?, origin(row)?, side, side)
    })
}

impl WorldViewService {
    pub(crate) fn biome_tile(
        &self,
        key: &str,
        dim: i32,
        zoom: i32,
        col: i32,
        row: i32,
        height: i32,
    ) -> Result<Vec<u8>, String> {
        let (map, seed) = {
            let mut sessions = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
            sessions.touch(key);
            let session = sessions.map.get(key).ok_or("尚未打开任何存档")?;
            let bounds = session.world.dimension(dim).ok_or("维度不存在")?;
            if !(bounds.min_y..=bounds.max_y).contains(&height) {
                return Err("无效的取样高度".into());
            }
            (
                session
                    .world
                    .seed_map
                    .clone()
                    .ok_or("不支持此存档的种子地图")?,
                session.seed.ok_or("存档未记录种子")?,
            )
        };
        map.tile(seed, dim, zoom, col, row, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_coordinates_use_block_and_quart_units() {
        for zoom in -4..=4 {
            let r = tile_range(zoom, -1, 2, -1).unwrap();
            assert_eq!(r.x, -r.sx);
            assert_eq!(r.z, 2 * r.sz);
            assert_eq!(r.y, -1);
            assert_eq!(r.sx * r.scale, 1 << (8 - zoom));
        }
        assert!(tile_range(-5, 0, 0, 64).is_none());
        assert!(tile_range(5, 0, 0, 64).is_none());
        assert!(tile_range(0, i32::MIN, 0, 64).is_none());
        assert!(tile_range(4, 0, 1_875_000, 64).is_none());
        assert_eq!(tile_range(-4, 0, 0, 64).unwrap().y, 16);
        assert_eq!(tile_range(0, 0, 0, 64).unwrap().y, 16);
        assert_eq!(tile_range(4, 0, 0, 64).unwrap().y, 64);
        assert_eq!(tile_range(-1, 0, 0, -61).unwrap().y, -16);
    }

    #[test]
    fn seed_tiles_match_block_samples_in_all_vanilla_dimensions() {
        let seed = -9123456789012345678;
        for mc in [
            mc::MC_1_12,
            mc::MC_1_16,
            mc::MC_1_18,
            mc::MC_1_21_4,
            mc::MC_26_3,
        ] {
            let map = SeedMap {
                version: String::new(),
                mc,
                large: false,
                dimensions: vec![0, -1, 1],
            };
            let palette = map.info().palette;
            for dim in [-1, 0, 1] {
                let mut generator = Generator::default();
                setup_generator(&mut generator, mc, 0);
                apply_seed(&mut generator, dim, seed as u64);
                for zoom in [-4, -1, 0, 4] {
                    let r = tile_range(zoom, -11, 88, 64).unwrap();
                    let ids = map.tile(seed, dim, zoom, -11, 88, 64).unwrap();
                    assert_eq!(ids.len(), (r.sx * r.sz) as usize);
                    assert!(ids.iter().all(|id| palette.contains_key(id)));
                    if zoom == 4 {
                        let expected = cubiomes_rs::generator::get_biome_at(
                            &generator,
                            1,
                            r.x + 7,
                            64,
                            r.z + 5,
                        );
                        assert_eq!(i32::from(ids[5 * 16 + 7]), expected, "mc={mc} dim={dim}");
                    }
                }
                for height in [-61, 65] {
                    let r = tile_range(0, -11, 88, height).unwrap();
                    let ids = map.tile(seed, dim, 0, -11, 88, height).unwrap();
                    let expected = cubiomes_rs::generator::get_biome_at(
                        &generator,
                        r.scale,
                        r.x + 7,
                        r.y,
                        r.z + 5,
                    );
                    assert_eq!(
                        i32::from(ids[5 * 64 + 7]),
                        expected,
                        "mc={mc} dim={dim} y={height}"
                    );
                }
            }
        }
    }
}
