// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;

use serde_json::Value;

/// 沿 `inheritsFrom` 找第一个 `assetIndex.id`（最多 5 层）。
pub(crate) async fn asset_index_id(game_dir: &Path, version_name: &str) -> Option<String> {
    let root = tokio::fs::canonicalize(game_dir).await.ok()?;
    let versions = root.join("versions");
    let mut current = version_name.to_string();
    for _ in 0..5 {
        if !super::instance_config::is_safe_instance_name(&current) {
            return None;
        }
        let path = tokio::fs::canonicalize(versions.join(&current).join(format!("{current}.json")))
            .await
            .ok()?;
        if !path.starts_with(&versions) {
            return None;
        }
        let content = tokio::fs::read_to_string(&path).await.ok()?;
        let json: Value = serde_json::from_str(&content).ok()?;
        if let Some(id) = json.get("assetIndex").and_then(|index| index.get("id")) {
            return match id {
                Value::String(value) => Some(value.clone()),
                Value::Number(value) => Some(value.to_string()),
                _ => None,
            };
        }
        current = json.get("inheritsFrom")?.as_str()?.to_string();
    }
    None
}
