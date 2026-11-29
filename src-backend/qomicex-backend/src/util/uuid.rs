// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 32 位十六进制 UUID 的解析与格式化。
//!
//! 账户、皮肤文件与本地 Yggdrasil 共用同一套规则：连字符可有可无、大小写不敏感；
//! 文件路径与 URL 内部统一使用无连字符小写形式。

/// 去掉连字符并转小写；不是 32 位十六进制返回 `None`。
pub(crate) fn parse(raw: &str) -> Option<String> {
    let compact = raw.replace('-', "").to_ascii_lowercase();
    if compact.len() == 32 && compact.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(compact)
    } else {
        None
    }
}

/// 32 位无连字符 → 8-4-4-4-12；长度不是 32 返回 `None`。
pub(crate) fn to_dashed(compact: &str) -> Option<String> {
    if compact.len() != 32 {
        return None;
    }
    Some(format!(
        "{}-{}-{}-{}-{}",
        &compact[0..8],
        &compact[8..12],
        &compact[12..16],
        &compact[16..20],
        &compact[20..32]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_forms_and_normalizes_case() {
        assert_eq!(
            parse("83E638E6-7AE3-C54C-A7E1-82AAEC2E41D2").as_deref(),
            Some("83e638e67ae3c54ca7e182aaec2e41d2")
        );
        assert_eq!(
            parse("83e638e67ae3c54ca7e182aaec2e41d2").as_deref(),
            Some("83e638e67ae3c54ca7e182aaec2e41d2")
        );
        assert!(parse("../private").is_none());
        assert!(parse("83e638e6").is_none());
    }

    #[test]
    fn formats_dashed_form() {
        let compact = "83e638e67ae3c54ca7e182aaec2e41d2";
        assert_eq!(
            to_dashed(compact).as_deref(),
            Some("83e638e6-7ae3-c54c-a7e1-82aaec2e41d2")
        );
        assert!(to_dashed("short").is_none());
    }
}
