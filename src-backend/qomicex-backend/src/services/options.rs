// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 游戏设置（options.txt）入口。
//!
//! 读写、选项定义、描述回退与版本可用性由 core 的 `OptionsProvider`（按实例构造）
//! 负责；本模块只保留启动器侧的三件事：
//! - 嵌入 `Resources/GameSettings/options.json`（选项定义）；
//! - 多语言描述合并（单一文案源：`qomicex-tauri-i18n` submodule 的
//!   `src/{lang}/game-settings-descriptions.json`，编辑翻译必须改 submodule 并在
//!   i18n 仓库提交推送）；
//! - 「仅首次启动写 lang」策略与界面语言 → Minecraft 语言码映射。

use std::collections::HashMap;
use std::sync::OnceLock;

use qomicex_core::api::options::OptionsProvider;
use qomicex_core::core::GameCore;

const OPTIONS_JSON: &str = include_str!("../../Resources/GameSettings/options.json");

// 游戏设置描述（单一文案源：qomicex-tauri-i18n submodule，每语言一个 JSON）。
// 路径从本文件（src/services/）上溯 4 级到仓库根，再进 submodule。
const DESCRIPTIONS_ZH_CN: &str =
    include_str!("../../../../qomicex-tauri-i18n/src/zh-CN/game-settings-descriptions.json");
const DESCRIPTIONS_ZH_TW: &str =
    include_str!("../../../../qomicex-tauri-i18n/src/zh-TW/game-settings-descriptions.json");
const DESCRIPTIONS_ZH_HK: &str =
    include_str!("../../../../qomicex-tauri-i18n/src/zh-HK/game-settings-descriptions.json");
const DESCRIPTIONS_EN_US: &str =
    include_str!("../../../../qomicex-tauri-i18n/src/en-US/game-settings-descriptions.json");
const DESCRIPTIONS_EN_GB: &str =
    include_str!("../../../../qomicex-tauri-i18n/src/en-GB/game-settings-descriptions.json");
const DESCRIPTIONS_JA_JP: &str =
    include_str!("../../../../qomicex-tauri-i18n/src/ja-JP/game-settings-descriptions.json");
const DESCRIPTIONS_RU_RU: &str =
    include_str!("../../../../qomicex-tauri-i18n/src/ru-RU/game-settings-descriptions.json");

/// 7 份 submodule JSON 合并为 `{lang: {key: desc}}` 后序列化一次（core 按此结构解析）。
fn descriptions_json() -> &'static str {
    static DESCRIPTIONS: OnceLock<String> = OnceLock::new();
    DESCRIPTIONS.get_or_init(|| {
        let mut map: HashMap<String, HashMap<String, String>> = HashMap::new();
        for (lang, json) in [
            ("zh-CN", DESCRIPTIONS_ZH_CN),
            ("zh-TW", DESCRIPTIONS_ZH_TW),
            ("zh-HK", DESCRIPTIONS_ZH_HK),
            ("en-US", DESCRIPTIONS_EN_US),
            ("en-GB", DESCRIPTIONS_EN_GB),
            ("ja-JP", DESCRIPTIONS_JA_JP),
            ("ru-RU", DESCRIPTIONS_RU_RU),
        ] {
            map.insert(
                lang.to_string(),
                serde_json::from_str(json)
                    .unwrap_or_else(|e| panic!("解析 {lang} 游戏设置描述失败: {e}")),
            );
        }
        serde_json::to_string(&map).expect("序列化游戏设置描述失败")
    })
}

/// 按实例构造选项提供方（`version_dir` 决定 options.txt 路径，`game_version` 决定可用性）。
pub fn create_options(
    core: &GameCore,
    game_dir: &str,
    version_dir: &str,
    game_version: &str,
    isolated: bool,
) -> Box<dyn OptionsProvider + Send + Sync> {
    core.create_options(
        OPTIONS_JSON,
        descriptions_json(),
        game_dir,
        version_dir,
        game_version,
        isolated,
    )
}

/// 启动器界面语言 → Minecraft 语言代码（如 zh-CN → zh_cn、en → en_us）。
/// 未识别时按 小写 + `-`→`_` 兜底。
pub fn to_minecraft_lang(language: &str) -> String {
    match language {
        "zh-CN" => "zh_cn".to_string(),
        "zh-TW" => "zh_tw".to_string(),
        "zh-HK" => "zh_tw".to_string(),
        "en" | "en-US" => "en_us".to_string(),
        "en-GB" => "en_gb".to_string(),
        "ja" | "ja-JP" => "ja_jp".to_string(),
        "ru" | "ru-RU" => "ru_ru".to_string(),
        other => other.to_lowercase().replace('-', "_"),
    }
}

/// 仅当 options.txt 尚未设置 `lang` 时写入语言（尊重游戏内已设语言）。
/// `system`（跟随系统）时跳过，避免写入错误的语言码。
pub fn ensure_lang(
    core: &GameCore,
    game_dir: &str,
    version_dir: &str,
    game_version: &str,
    isolated: bool,
    language: &str,
) {
    if language == "system" {
        return;
    }
    // 值会原样写进 options.txt 的一行；只接受 MC 语言码字符集，
    // 否则换行/冒号可注入任意选项行。
    let minecraft_lang = to_minecraft_lang(language);
    if !minecraft_lang
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        tracing::warn!(language, "非法游戏语言码，跳过 options.txt 写入");
        return;
    }
    let options = create_options(core, game_dir, version_dir, game_version, isolated);
    // 读不到现有语言就无法判断是否已设置；语言是尽力而为，不能阻断启动。
    match options.get_current_value("lang") {
        Ok(value) if !value.is_empty() => return,
        Ok(_) => {}
        Err(error) => {
            tracing::warn!(
                game_dir,
                version_dir,
                %error,
                "读取 options.txt 游戏语言失败，跳过写入"
            );
            return;
        }
    }
    if let Err(error) = options.set_option("lang", &minecraft_lang) {
        tracing::warn!(
            game_dir,
            version_dir,
            %error,
            "写入 options.txt 游戏语言失败"
        );
    }
}

fn options_file_path(game_dir: &str, version_dir: &str, isolated: bool) -> std::path::PathBuf {
    let root = std::path::Path::new(game_dir);
    if isolated {
        root.join("versions").join(version_dir).join("options.txt")
    } else {
        root.join("options.txt")
    }
}

fn option_line_key(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let colon = trimmed.find(':');
    let equals = trimmed.find('=');
    let split = match (colon, equals) {
        (Some(a), Some(b)) => a.min(b),
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => return None,
    };
    Some(trimmed[..split].trim())
}

fn replace_option_value(existing: &str, name: &str, value: &str) -> String {
    let mut lines: Vec<String> = existing.lines().map(str::to_string).collect();
    let mut replaced = false;
    for line in &mut lines {
        if option_line_key(line) == Some(name) {
            *line = format!("{name}:{value}");
            replaced = true;
            break;
        }
    }
    if !replaced {
        lines.push(format!("{name}:{value}"));
    }
    let mut content = lines.join("\n");
    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content
}

fn write_options_atomic(path: &std::path::Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("options.txt");
    let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    if let Err(error) = std::fs::write(&tmp, content) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("写入临时文件失败：{error}"));
    }
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(first_error) => {
            // Windows std::fs::rename 不覆盖已存在文件；该写入仅 Android 启动路径使用，
            // 桌面单测走删除后重试，Android 上 rename 为原子替换。
            #[cfg(windows)]
            {
                if path.exists() && std::fs::remove_file(path).is_ok() {
                    if std::fs::rename(&tmp, path).is_ok() {
                        return Ok(());
                    }
                }
            }
            let _ = std::fs::remove_file(&tmp);
            Err(format!("替换 options.txt 失败：{first_error}"))
        }
    }
}

/// 启动前应用 Android 帧率上限：`>0` 时写入 `maxFps`；`0`（不限）不覆盖游戏内设置。
///
/// 直接按行替换 `maxFps` 并原子替换文件，避免 OptionsProvider 截断写入失败时
/// 丢失其它游戏设置；`options.json` 定义仍用于确认该版本支持 `maxFps`。
pub fn apply_max_fps(
    core: &GameCore,
    game_dir: &str,
    version_dir: &str,
    game_version: &str,
    isolated: bool,
    max_frame_rate: i32,
) {
    let value = crate::services::renderers::normalize_frame_rate_cap(max_frame_rate);
    if value <= 0 {
        return;
    }
    let options = create_options(core, game_dir, version_dir, game_version, isolated);
    match options.get_definition("maxFps") {
        Ok(Some(definition)) if definition.is_available_in_current_version => {}
        Ok(_) => return,
        Err(error) => {
            tracing::warn!(
                game_dir,
                version_dir,
                %error,
                "读取 maxFps 选项定义失败，跳过帧率上限写入"
            );
            return;
        }
    }
    let path = options_file_path(game_dir, version_dir, isolated);
    let existing = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            tracing::warn!(
                game_dir,
                version_dir,
                %error,
                "读取 options.txt 帧率上限失败"
            );
            return;
        }
    };
    let content = replace_option_value(&existing, "maxFps", &value.to_string());
    if let Err(error) = write_options_atomic(&path, &content) {
        tracing::warn!(
            game_dir,
            version_dir,
            %error,
            "写入 options.txt 帧率上限失败"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minecraft_lang_mapping() {
        assert_eq!(to_minecraft_lang("zh-CN"), "zh_cn");
        assert_eq!(to_minecraft_lang("zh-TW"), "zh_tw");
        assert_eq!(to_minecraft_lang("zh-HK"), "zh_tw");
        assert_eq!(to_minecraft_lang("en"), "en_us");
        assert_eq!(to_minecraft_lang("en-US"), "en_us");
        assert_eq!(to_minecraft_lang("en-GB"), "en_gb");
        assert_eq!(to_minecraft_lang("ja"), "ja_jp");
        assert_eq!(to_minecraft_lang("ja-JP"), "ja_jp");
        assert_eq!(to_minecraft_lang("ru"), "ru_ru");
        assert_eq!(to_minecraft_lang("ru-RU"), "ru_ru");
    }

    #[test]
    fn lang_mapping() {
        assert_eq!(to_minecraft_lang("zh-CN"), "zh_cn");
        assert_eq!(to_minecraft_lang("zh-TW"), "zh_tw");
        assert_eq!(to_minecraft_lang("en"), "en_us");
        assert_eq!(to_minecraft_lang("ja-JP"), "ja_jp");
    }

    fn temp_game_dir() -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("qomicex-ensure-lang-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn availability_pads_missing_version_segments() {
        let dir = temp_game_dir();
        let core = crate::test_support::core();
        // game_version 少一段、引入版本多一段：1.13 与 1.13.0 应判定相等。
        let options = create_options(&core, dir.to_str().unwrap(), "1.13", "1.13", false);
        let definition = options
            .get_definition("mp_psn_visible")
            .unwrap()
            .expect("mp_psn_visible 应在选项定义中");
        assert!(definition.is_available_in_current_version);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_lang_creates_options_with_lang() {
        let dir = temp_game_dir();
        // 真实启动路径上版本目录由安装阶段建好；core 的写回不建父目录。
        std::fs::create_dir_all(dir.join("versions").join("1.20.1")).unwrap();
        let core = crate::test_support::core();
        ensure_lang(
            &core,
            dir.to_str().unwrap(),
            "1.20.1",
            "1.20.1",
            true,
            "zh-CN",
        );
        let options = dir.join("versions").join("1.20.1").join("options.txt");
        assert_eq!(std::fs::read_to_string(&options).unwrap(), "lang:zh_cn\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_lang_keeps_existing_lang() {
        let dir = temp_game_dir();
        let options = dir.join("versions").join("1.20.1").join("options.txt");
        std::fs::create_dir_all(options.parent().unwrap()).unwrap();
        std::fs::write(&options, "fov:0.5\nlang:en_gb\n").unwrap();
        let core = crate::test_support::core();
        ensure_lang(
            &core,
            dir.to_str().unwrap(),
            "1.20.1",
            "1.20.1",
            true,
            "zh-CN",
        );
        assert_eq!(
            std::fs::read_to_string(&options).unwrap(),
            "fov:0.5\nlang:en_gb\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_lang_appends_without_overwriting_existing_keys() {
        let dir = temp_game_dir();
        let options = dir.join("options.txt");
        std::fs::write(&options, "fov:0.5\n").unwrap();
        let core = crate::test_support::core();
        ensure_lang(
            &core,
            dir.to_str().unwrap(),
            "1.20.1",
            "1.20.1",
            false,
            "ja-JP",
        );
        assert_eq!(
            std::fs::read_to_string(&options).unwrap(),
            "fov:0.5\nlang:ja_jp\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_lang_skips_system() {
        let dir = temp_game_dir();
        let core = crate::test_support::core();
        ensure_lang(
            &core,
            dir.to_str().unwrap(),
            "1.20.1",
            "1.20.1",
            true,
            "system",
        );
        assert!(!dir
            .join("versions")
            .join("1.20.1")
            .join("options.txt")
            .exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_lang_rejects_injected_value() {
        let dir = temp_game_dir();
        let core = crate::test_support::core();
        ensure_lang(
            &core,
            dir.to_str().unwrap(),
            "1.20.1",
            "1.20.1",
            true,
            "zh-CN\nfov:2.0\nlang:en_us",
        );
        assert!(!dir
            .join("versions")
            .join("1.20.1")
            .join("options.txt")
            .exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_lang_preserves_values_containing_separators() {
        let dir = temp_game_dir();
        let options = dir.join("options.txt");
        std::fs::write(&options, "resourcePacks:[\"a:b.zip\"]\n").unwrap();
        let core = crate::test_support::core();
        ensure_lang(
            &core,
            dir.to_str().unwrap(),
            "1.20.1",
            "1.20.1",
            false,
            "zh-CN",
        );
        assert_eq!(
            std::fs::read_to_string(&options).unwrap(),
            "resourcePacks:[\"a:b.zip\"]\nlang:zh_cn\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_max_fps_writes_limit_and_skips_unlimited() {
        let dir = temp_game_dir();
        std::fs::create_dir_all(dir.join("versions").join("1.20.1")).unwrap();
        let core = crate::test_support::core();
        apply_max_fps(&core, dir.to_str().unwrap(), "1.20.1", "1.20.1", true, 60);
        let options = dir.join("versions").join("1.20.1").join("options.txt");
        assert_eq!(std::fs::read_to_string(&options).unwrap(), "maxFps:60\n");

        std::fs::write(
            &options,
            "fov:0.5\nmaxFps:120\nresourcePacks:[\"a:b.zip\"]\n",
        )
        .unwrap();
        apply_max_fps(&core, dir.to_str().unwrap(), "1.20.1", "1.20.1", true, 90);
        assert_eq!(
            std::fs::read_to_string(&options).unwrap(),
            "fov:0.5\nmaxFps:90\nresourcePacks:[\"a:b.zip\"]\n"
        );

        let unlimited_dir = temp_game_dir();
        std::fs::create_dir_all(unlimited_dir.join("versions").join("1.20.1")).unwrap();
        apply_max_fps(
            &core,
            unlimited_dir.to_str().unwrap(),
            "1.20.1",
            "1.20.1",
            true,
            0,
        );
        assert!(!unlimited_dir
            .join("versions")
            .join("1.20.1")
            .join("options.txt")
            .exists());

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&unlimited_dir);
    }
}
