// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 实例自动内存推荐（issue #319）。
//!
//! 大型整合包此前固定拿 4096 MiB，400 mods 的包几乎无法游玩。这里按模组数
//! 估算堆需求，并受系统内存封顶：整合包用**总内存**作参考（可用内存常被
//! 启动器/后台程序压低，会让大包分不到足够堆），普通实例仍用**可用内存**，
//! 避免与其它程序争抢。
//!
//! 期望值允许「贪心」——500 模组按公式会到 23 GB——安全边界由封顶负责。

use std::path::Path;

use crate::services::instance::GameInstance;
use crate::services::instance_config;

const BASE_MEMORY_MB: i32 = 1792;
const PER_MOD_MB: i32 = 24;
/// 模组交互开销超线性增长：100 模组贡献 400 MiB，300 模组贡献 3600 MiB。
const MOD_QUADRATIC_COEFF: f64 = 0.04;
const MODPACK_EXTRA_MB: i32 = 512;
const MIN_MEMORY_MB: i32 = 2048;
const FLOOR_MEMORY_MB: i32 = 1024;
const STEP_MB: i32 = 256;
/// 标准模式绝对上限。
const STANDARD_CEILING_MB: i32 = 16384;
/// 专家模式绝对上限：再大对 MC 无意义（128 GB 机器不该分 96 GB 堆）。
const EXPERT_CEILING_MB: i32 = 32768;
/// 超过这个堆才值得切低停顿 GC。
const ZGC_MIN_HEAP_MB: i32 = 16384;

/// 推荐结果：最终堆与当前配置下的安全边界。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryRecommendation {
    pub recommended_mb: i32,
    pub ceiling_mb: i32,
}

/// 参考内存的分档比例。
fn ratio_for(reference_mb: f64) -> f64 {
    if reference_mb < 8192.0 {
        0.55
    } else if reference_mb < 16384.0 {
        0.65
    } else if reference_mb < 32768.0 {
        0.70
    } else {
        0.75
    }
}

/// 安全边界 `C_final`（MiB）。
///
/// 封顶可能低于 [`MIN_MEMORY_MB`]（如 1 GB 机器），调用方必须用
/// `max(MIN).min(cap)` 而不是 `clamp`——`clamp` 在 min > max 时会 panic。
pub fn ceiling_mb(available_mb: f64, total_mb: f64, is_modpack: bool, expert: bool) -> i32 {
    let reference = if is_modpack { total_mb } else { available_mb };
    let ratio_cap = (reference * ratio_for(reference)).max(FLOOR_MEMORY_MB as f64);
    let abs_cap = if expert {
        (total_mb * 0.75).floor().min(EXPERT_CEILING_MB as f64)
    } else {
        STANDARD_CEILING_MB as f64
    };
    (ratio_cap.min(abs_cap) as i64).clamp(FLOOR_MEMORY_MB as i64, i32::MAX as i64) as i32
}

/// 推荐最大堆内存（MiB）。
///
/// `available_mb` / `total_mb` 为系统内存；`mod_count` 统计 mods 目录下的
/// jar/zip/litemod（含 `.disabled`）。结果按 256 MiB 取整，且不超过封顶值。
pub fn recommend(
    available_mb: f64,
    total_mb: f64,
    mod_count: usize,
    is_modpack: bool,
    expert: bool,
) -> MemoryRecommendation {
    let ceiling = ceiling_mb(available_mb, total_mb, is_modpack, expert);
    let mods = mod_count as f64;
    let desired = BASE_MEMORY_MB as f64
        + PER_MOD_MB as f64 * mods
        + MOD_QUADRATIC_COEFF * mods * mods
        + if is_modpack {
            MODPACK_EXTRA_MB as f64
        } else {
            0.0
        };

    let capped = (desired.round() as i32).max(MIN_MEMORY_MB).min(ceiling);
    let rounded = ((capped + STEP_MB / 2) / STEP_MB) * STEP_MB;
    let step_cap = (ceiling / STEP_MB) * STEP_MB;
    MemoryRecommendation {
        recommended_mb: rounded.min(step_cap).max(FLOOR_MEMORY_MB),
        ceiling_mb: ceiling,
    }
}

/// 实例实际使用的堆（MiB）：auto 模式按当前模组数重算，custom 用用户值。
///
/// 联机建房等不经过普通启动链路的入口用它，避免沿用上次落盘的旧值。
pub fn effective_heap_mb(instance: &GameInstance) -> i32 {
    if !is_auto_mode(instance) {
        return instance.max_memory;
    }
    let (total_mb, available_mb) = crate::util::sysinfo::memory();
    match count_mods(instance) {
        Ok(mod_count) => {
            recommend(
                available_mb as f64,
                total_mb as f64,
                mod_count,
                is_modpack(instance),
                is_expert(instance),
            )
            .recommended_mb
        }
        Err(_) => instance.max_memory,
    }
}

/// 垃圾回收器选择（实例设置项，缺失/null = `Auto`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gc {
    Auto,
    G1,
    Zgc,
    Parallel,
    Serial,
    Cms,
}

impl Gc {
    pub fn parse(value: Option<&str>) -> Gc {
        match value.map(str::trim) {
            Some("g1") => Gc::G1,
            Some("zgc") => Gc::Zgc,
            Some("parallel") => Gc::Parallel,
            Some("serial") => Gc::Serial,
            Some("cms") => Gc::Cms,
            _ => Gc::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Gc::Auto => "auto",
            Gc::G1 => "g1",
            Gc::Zgc => "zgc",
            Gc::Parallel => "parallel",
            Gc::Serial => "serial",
            Gc::Cms => "cms",
        }
    }

    fn min_java(self) -> i32 {
        match self {
            Gc::Auto | Gc::G1 | Gc::Parallel | Gc::Serial => 8,
            Gc::Zgc => 15,
            // Java 9 弃用、14 移除，只保留给 Java 8 的 1.12 老包。
            Gc::Cms => 8,
        }
    }

    fn max_java(self) -> Option<i32> {
        match self {
            Gc::Cms => Some(8),
            _ => None,
        }
    }
}

/// 该 GC 能否在指定 Java 大版本上运行。
pub fn gc_supported(gc: Gc, java_major: i32) -> bool {
    java_major >= gc.min_java() && gc.max_java().is_none_or(|max| java_major <= max)
}

/// 设置页下拉可选项（按 Java 大版本过滤）。`auto` 永远可选。
pub fn supported_gcs(java_major: i32) -> Vec<&'static str> {
    [Gc::Auto, Gc::G1, Gc::Zgc, Gc::Parallel, Gc::Serial, Gc::Cms]
        .into_iter()
        .filter(|gc| gc_supported(*gc, java_major))
        .map(Gc::as_str)
        .collect()
}

/// 实际注入的 GC 参数。
///
/// `Auto` 在堆 ≤ 16 GB 时返回空（走 core 默认的 G1），避免重复注入。
/// 调用方需先用 [`gc_supported`] 校验（自动模式除外），否则 ZGC/CMS 会在
/// 不支持的 JVM 上直接启动失败。
pub fn gc_args(gc: Gc, java_major: i32, heap_mb: i32) -> Vec<String> {
    let resolved = match gc {
        Gc::Auto if heap_mb > ZGC_MIN_HEAP_MB && java_major >= 21 => Gc::Zgc,
        Gc::Auto => return Vec::new(),
        other => other,
    };
    let arg = |s: &str| s.to_string();
    match resolved {
        Gc::G1 => vec![arg("-XX:+UseG1GC")],
        Gc::Parallel => vec![arg("-XX:+UseParallelGC")],
        Gc::Serial => vec![arg("-XX:+UseSerialGC")],
        Gc::Cms => vec![arg("-XX:+UseConcMarkSweepGC")],
        Gc::Zgc => {
            let mut args = Vec::new();
            // 15–20 的 ZGC 与 21–22 的 ZGenerational 都是实验特性；23 起分代默认、
            // 24 起 ZGenerational 被移除，传了会 Unrecognized VM option 直接失败。
            if java_major <= 22 {
                args.push(arg("-XX:+UnlockExperimentalVMOptions"));
            }
            args.push(arg("-XX:+UseZGC"));
            if (21..=22).contains(&java_major) {
                args.push(arg("-XX:+ZGenerational"));
            }
            args
        }
        Gc::Auto => Vec::new(),
    }
}

/// 用户 `jvmArgs` 是否已自行指定 GC（此时实例的 GC 设置让位）。
pub fn jvm_args_pick_gc(jvm_args: Option<&str>) -> bool {
    jvm_args.is_some_and(|args| {
        args.split_whitespace()
            .any(|arg| arg.starts_with("-XX:+Use") && arg.ends_with("GC"))
    })
}

/// 实例是否为整合包（有非空 `modpackName`）。
pub fn is_modpack(instance: &GameInstance) -> bool {
    instance
        .modpack_name
        .as_deref()
        .is_some_and(|name| !name.trim().is_empty())
}

/// 内存模式是否为自动。缺失/null 视为 auto（旧实例首次启动即用新算法）。
pub fn is_auto_mode(instance: &GameInstance) -> bool {
    !matches!(instance.memory_mode.as_deref(), Some("custom"))
}

/// 实例是否开启内存专家模式（允许堆超过 16 GB，上限 32 GB）。
pub fn is_expert(instance: &GameInstance) -> bool {
    instance.memory_expert_mode.unwrap_or(false)
}

/// 实例 mods 目录。版本隔离时在 `versions/{name}/mods`，否则在游戏根目录。
pub fn mods_dir(instance: &GameInstance) -> Option<std::path::PathBuf> {
    let isolated = instance
        .version_isolation
        .unwrap_or_else(crate::settings::get_global_version_isolation);
    let base = if isolated {
        instance_config::version_dir(&instance.game_dir, &instance.name)?
    } else {
        // 启动链路只使用 game_dir + version_isolation 定位游戏根目录；
        // resolved_game_dir 不参与启动，不能拿来决定要统计哪个 mods 目录。
        instance_config::resolve_game_root(&instance.game_dir)
    };
    Some(base.join("mods"))
}

/// 统计 mods 目录下的模组文件数。
///
/// 目录不存在视为空目录（新实例尚未创建 mods）；其它读取错误返回 `Err`，
/// 避免把暂时不可读的目录误判为 0 个模组。
pub fn count_mods(instance: &GameInstance) -> Result<usize, String> {
    let Some(dir) = mods_dir(instance) else {
        return Ok(0);
    };
    count_mod_files(&dir)
}

/// 统计目录中的模组文件（大小写不敏感）：`.jar` / `.zip` / `.litemod`，
/// 以及它们的 `.disabled` 变体。
fn count_mod_files(dir: &Path) -> Result<usize, String> {
    const SUFFIXES: [&str; 6] = [
        ".jar",
        ".jar.disabled",
        ".zip",
        ".zip.disabled",
        ".litemod",
        ".litemod.disabled",
    ];
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(format!("读取模组目录失败 {}: {error}", dir.display())),
    };
    Ok(entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_type()
                .map(|file_type| file_type.is_file())
                .unwrap_or(false)
        })
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
        })
        .count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_uses_available_memory_cap() {
        let plan = recommend(8192.0, 16384.0, 0, false, false);
        assert_eq!(plan.recommended_mb, 2048);
        assert_eq!(plan.ceiling_mb, 5324);
    }

    #[test]
    fn large_modpack_uses_total_memory_cap() {
        // 1792 + 400*24 + 0.04*400² + 512 = 18304，16 GiB 总内存的 70% 构成限制。
        let plan = recommend(2048.0, 16384.0, 400, true, false);
        assert_eq!(plan.recommended_mb, 11264);
        assert_eq!(plan.ceiling_mb, 11468);
    }

    #[test]
    fn modpack_is_capped_by_total_memory() {
        // 8 GiB 的 65% = 5324，按 256 向下取整为 5120。
        let plan = recommend(1024.0, 8192.0, 400, true, false);
        assert_eq!(plan.recommended_mb, 5120);
    }

    #[test]
    fn tiny_machine_keeps_floor() {
        assert_eq!(
            recommend(512.0, 1024.0, 0, false, false).recommended_mb,
            1024
        );
    }

    #[test]
    fn non_modpack_ignores_total_memory() {
        // 可用内存 2 GiB 时即使总内存很大，普通实例也只按可用内存封顶。
        let plan = recommend(2048.0, 32768.0, 0, false, false);
        assert_eq!(plan.recommended_mb, 1024);
        assert_eq!(plan.ceiling_mb, 1126);
    }

    #[test]
    fn expert_mode_raises_ceiling_but_never_past_32g() {
        let standard = recommend(32768.0, 65536.0, 500, true, false);
        assert_eq!(standard.ceiling_mb, STANDARD_CEILING_MB);
        assert_eq!(standard.recommended_mb, STANDARD_CEILING_MB);

        let expert = recommend(32768.0, 65536.0, 500, true, true);
        assert_eq!(expert.ceiling_mb, EXPERT_CEILING_MB);
        // 1792 + 12000 + 10000 + 512 = 24304，按 256 取整 24320。
        assert_eq!(expert.recommended_mb, 24320);

        // 128 GiB 机器：专家模式仍封在 32 GiB。
        assert_eq!(
            recommend(32768.0, 131072.0, 800, true, true).ceiling_mb,
            32768
        );
    }

    #[test]
    fn gc_options_follow_java_version() {
        assert_eq!(
            supported_gcs(8),
            vec!["auto", "g1", "parallel", "serial", "cms"]
        );
        assert_eq!(
            supported_gcs(17),
            vec!["auto", "g1", "zgc", "parallel", "serial"]
        );
        assert_eq!(
            supported_gcs(21),
            vec!["auto", "g1", "zgc", "parallel", "serial"]
        );
        assert!(!gc_supported(Gc::Cms, 11));
        assert!(!gc_supported(Gc::Zgc, 14));
    }

    #[test]
    fn gc_args_match_jvm_version_requirements() {
        assert_eq!(gc_args(Gc::G1, 17, 8192), vec!["-XX:+UseG1GC"]);
        assert_eq!(
            gc_args(Gc::Zgc, 17, 20480),
            vec!["-XX:+UnlockExperimentalVMOptions", "-XX:+UseZGC"]
        );
        assert_eq!(
            gc_args(Gc::Zgc, 21, 20480),
            vec![
                "-XX:+UnlockExperimentalVMOptions",
                "-XX:+UseZGC",
                "-XX:+ZGenerational"
            ]
        );
        assert_eq!(gc_args(Gc::Zgc, 23, 20480), vec!["-XX:+UseZGC"]);
    }

    #[test]
    fn auto_gc_only_switches_to_zgc_on_big_heaps() {
        assert!(gc_args(Gc::Auto, 21, 16384).is_empty());
        assert_eq!(gc_args(Gc::Auto, 21, 16385), gc_args(Gc::Zgc, 21, 16385));
        assert!(gc_args(Gc::Auto, 17, 24576).is_empty());
    }

    fn temp_instance(name: &str, isolated: bool) -> GameInstance {
        let game_dir = std::env::temp_dir().join(format!("qomicex-mem-{}", uuid::Uuid::new_v4()));
        let mut inst = GameInstance::default();
        inst.name = name.to_string();
        inst.game_dir = game_dir.to_string_lossy().into_owned();
        inst.version_isolation = Some(isolated);
        inst
    }

    fn touch(path: &std::path::Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"jar").unwrap();
    }

    #[test]
    fn count_mods_handles_isolated_and_shared_layouts() {
        let isolated = temp_instance("Pack", true);
        let mods = mods_dir(&isolated).unwrap();
        assert_eq!(
            mods,
            std::path::Path::new(&isolated.game_dir)
                .join("versions")
                .join("Pack")
                .join("mods")
        );
        touch(&mods.join("a.jar"));
        touch(&mods.join("b.jar.disabled"));
        touch(&mods.join("c.zip"));
        touch(&mods.join("d.litemod"));
        touch(&mods.join("e.litemod.disabled"));
        touch(&mods.join("readme.txt"));
        touch(&mods.join("readme.txt.disabled"));
        assert_eq!(count_mods(&isolated).unwrap(), 5);

        let shared = temp_instance("Vanilla", false);
        let mods = mods_dir(&shared).unwrap();
        assert_eq!(mods, std::path::Path::new(&shared.game_dir).join("mods"));
        touch(&mods.join("c.jar"));
        assert_eq!(count_mods(&shared).unwrap(), 1);

        let _ = std::fs::remove_dir_all(&isolated.game_dir);
        let _ = std::fs::remove_dir_all(&shared.game_dir);
    }

    #[test]
    fn missing_mods_dir_counts_as_empty() {
        let instance = temp_instance("Empty", true);
        assert_eq!(count_mods(&instance).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&instance.game_dir);
    }
}
