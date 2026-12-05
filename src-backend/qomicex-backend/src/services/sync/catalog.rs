// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 快照编目：远端只存两个东西 —— `index.json` 与若干 `snapshot-<id>.zip`。
//!
//! 每个 Provider 的目标目录是扁平的键空间，因此「历史版本」靠编号文件表达：
//! - `index.json`：`{ format, version, snapshots: [{id, createdAt, size, includeSaves, ...}] }`
//! - `snapshot-<id>.zip`：同步包本体
//!
//! 为什么不把历史编目塞进包内清单：拉取只需要读 `index.json`（几 KB）就能列出历史，
//! 不必下载每个包（可能几十 MB 起）。WebDAV 上没有可靠的「列目录」语义（各家
//! PROPFIND 返回差异大），自建索引比依赖服务端行为可靠得多。

use serde::{Deserialize, Serialize};

use super::manifest;
use super::provider::{SyncError, SyncProvider};

pub const INDEX_KEY: &str = "index.json";
/// 正式索引的上一份副本。WebDAV 没有可靠的原子替换，PUT 中途断网会留下截断的
/// `index.json`，此后每次同步都因「索引解析失败」被挡住，用户只能手工连上去删文件。
/// 写之前先把旧索引存一份，读到坏索引时回退到它。
pub const INDEX_BACKUP_KEY: &str = "index.json.bak";
pub const INDEX_FORMAT: &str = "qomicex-sync-index";
pub const INDEX_VERSION: u32 = 1;
pub const SNAPSHOT_PREFIX: &str = "snapshot-";
/// 索引条目数上限。远超保留策略可能需要的量级（保留上限 50），只用于挡住
/// 远端构造的超大索引。
const MAX_SNAPSHOTS: usize = 2000;
/// 单个快照 id 的长度上限（实际是 uuid hex，32 字符）。
const MAX_SNAPSHOT_ID_LEN: usize = 64;

/// 一个远端快照的元信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotMeta {
    pub id: String,
    pub created_at: String,
    /// 包字节数（前端展示体积用）。
    pub size: u64,
    pub include_saves: bool,
    /// 包内条目数（诊断用，不含清单本身）。
    pub entry_count: usize,
    /// 生成该包的启动器版本。
    #[serde(default)]
    pub launcher_version: String,
    /// 是否被标记为「自动同步保留」：`false` 表示手动快照。
    #[serde(default)]
    pub auto: bool,
}

impl SnapshotMeta {
    pub fn key(&self) -> String {
        snapshot_key(&self.id)
    }
}

pub fn snapshot_key(id: &str) -> String {
    format!("{SNAPSHOT_PREFIX}{id}.zip")
}

/// `index.json` 结构。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    pub format: String,
    pub version: u32,
    /// 按 `created_at` 降序（最新在前）。
    #[serde(default)]
    pub snapshots: Vec<SnapshotMeta>,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            format: INDEX_FORMAT.to_string(),
            version: INDEX_VERSION,
            snapshots: Vec::new(),
        }
    }
}

impl Index {
    fn validate(&self) -> Result<(), String> {
        if self.format != INDEX_FORMAT {
            return Err(format!("远端索引格式不符（format={}）", self.format));
        }
        if self.version > INDEX_VERSION {
            return Err(format!(
                "远端索引版本 {} 高于当前启动器支持的 {INDEX_VERSION}",
                self.version
            ));
        }
        // 条目数上限：远端索引是攻击者可控的输入（用户误指到公开可写目录，或
        // WebDAV 被入侵）。无上限时一份百万条记录的索引会让淘汰过滤退化成
        // O(n·m) 的字符串比较，同步线程永久占满 CPU。
        if self.snapshots.len() > MAX_SNAPSHOTS {
            return Err(format!(
                "远端索引条目数 {} 超过上限 {MAX_SNAPSHOTS}",
                self.snapshots.len()
            ));
        }
        let mut seen = std::collections::HashSet::with_capacity(self.snapshots.len());
        for s in &self.snapshots {
            // 快照 id 必须是单段：它会被拼进 `snapshot-<id>.zip` 这个**扁平**键，
            // 含 `/` 的 id 会造出子路径，而 Provider 层只接受扁平键，
            // 结果是索引里有一条永远取不到的快照。
            if s.id.is_empty() || s.id.contains('/') || s.id.contains('\\') {
                return Err(format!("远端索引含非法快照 id：{}", s.id));
            }
            if s.id.len() > MAX_SNAPSHOT_ID_LEN {
                return Err(format!(
                    "远端索引含过长的快照 id（{} 字节，上限 {MAX_SNAPSHOT_ID_LEN}）",
                    s.id.len()
                ));
            }
            if !manifest::is_safe_entry_path(&snapshot_key(&s.id)) {
                return Err(format!("远端索引含非法快照 id：{}", s.id));
            }
            // id 重复会让「最新快照」与淘汰目标变得不确定。
            if !seen.insert(s.id.as_str()) {
                return Err(format!("远端索引含重复的快照 id：{}", s.id));
            }
        }
        Ok(())
    }

    fn sort(&mut self) {
        // 按**解析后的时间点**排序，不能比字符串：两台机器时区不同时
        // `2026-11-29T13:00:00+08:00` 与 `2026-11-29T06:00:00+00:00` 是同一时刻，
        // 但字符串比较会把后者排在前面，"最新快照"就会选错。
        self.snapshots.sort_by(|a, b| {
            let ta = parse_time(&a.created_at);
            let tb = parse_time(&b.created_at);
            match (ta, tb) {
                (Some(ta), Some(tb)) => tb.cmp(&ta),
                // 解析不出来的排后面，至少不干扰正常值。
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => b.created_at.cmp(&a.created_at),
            }
        });
    }
}

/// 解析 RFC3339 时间；失败返回 `None`。
fn parse_time(raw: &str) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(raw).ok()
}

/// 读远端索引。不存在 → 空索引（首次同步是正常路径，不是错误）。
///
/// 索引损坏（能读到但不是合法 JSON）时**报错而不是当空**：当作空会导致
/// 下次推送把索引覆盖成一条新记录，历史快照文件变成孤儿（还能靠人工找回，
/// 但用户看不到）。宁可让用户看到一条明确的「索引损坏」提示。
///
/// 先尝试 [`INDEX_BACKUP_KEY`]：正式索引被写坏（PUT 中途断网/取消）时回退到上一份，
/// 否则用户只能手工连上 WebDAV 删文件才能恢复同步。
pub async fn load_index(provider: &dyn SyncProvider) -> Result<Index, SyncError> {
    match read_index(provider, INDEX_KEY).await {
        Ok(Some(index)) => Ok(index),
        Ok(None) => Ok(Index::default()),
        Err(primary) => {
            match read_index(provider, INDEX_BACKUP_KEY).await {
                Ok(Some(index)) => {
                    tracing::warn!(error = %primary, "远端索引损坏，回退到上一份副本");
                    Ok(index)
                }
                // 备份也没有/也坏了：报原始错误，不要把「损坏」伪装成「首次同步」。
                _ => Err(primary),
            }
        }
    }
}

/// 读并校验一个索引键；不存在返回 `Ok(None)`。
async fn read_index(provider: &dyn SyncProvider, key: &str) -> Result<Option<Index>, SyncError> {
    let Some(bytes) = provider.get(key).await? else {
        return Ok(None);
    };
    let text = String::from_utf8(bytes)
        .map_err(|e| SyncError::Config(format!("远端索引不是 UTF-8: {e}")))?;
    let mut index: Index = serde_json::from_str(&text)
        .map_err(|e| SyncError::Config(format!("远端索引解析失败: {e}")))?;
    index
        .validate()
        .map_err(|e| SyncError::Config(format!("远端索引校验失败: {e}")))?;
    index.sort();
    Ok(Some(index))
}

pub async fn save_index(provider: &dyn SyncProvider, index: &Index) -> Result<(), SyncError> {
    let mut sorted = index.clone();
    sorted.sort();
    let json = serde_json::to_vec_pretty(&sorted)
        .map_err(|e| SyncError::Config(format!("序列化远端索引失败: {e}")))?;
    // 先把现有索引备份一份再覆盖：WebDAV 的 PUT 不是原子的，中途失败会留下截断的
    // `index.json`，`load_index` 就能靠这份副本自愈。备份失败不阻塞本次写入 ——
    // 首次同步时它本来就不存在。
    if let Ok(Some(old)) = provider.get(INDEX_KEY).await {
        if let Err(e) = provider.put(INDEX_BACKUP_KEY, old).await {
            tracing::warn!(error = %e, "备份远端索引失败，继续写入正式索引");
        }
    }
    provider.put(INDEX_KEY, json).await
}

/// 新增一条快照记录（幂等：同 id 覆盖）。
pub fn upsert(index: &mut Index, meta: SnapshotMeta) {
    match index.snapshots.iter_mut().find(|s| s.id == meta.id) {
        Some(slot) => *slot = meta,
        None => index.snapshots.push(meta),
    }
    index.sort();
}

/// 按保留策略求要淘汰的快照 id。
///
/// 返回「保留 `keep` 个最新之后仍有」的那些 id。只淘汰自动快照：
/// 手动快照（`auto=false`）是用户显式创建的，不能被轮转悄悄删掉。
pub fn select_evictions(index: &Index, keep: u32) -> Vec<String> {
    let keep = keep.max(1) as usize;
    let auto: Vec<&SnapshotMeta> = index.snapshots.iter().filter(|s| s.auto).collect();
    if auto.len() <= keep {
        return Vec::new();
    }
    // `snapshots` 已按时间降序，末尾的是最老的自动快照。
    auto.iter().skip(keep).map(|s| s.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(id: &str, created: &str, auto: bool) -> SnapshotMeta {
        SnapshotMeta {
            id: id.to_string(),
            created_at: created.to_string(),
            size: 1,
            include_saves: false,
            entry_count: 1,
            launcher_version: "0.1.0".to_string(),
            auto,
        }
    }

    #[test]
    fn upsert_keeps_newest_first() {
        let mut index = Index::default();
        upsert(&mut index, meta("a", "2026-11-01T00:00:00Z", true));
        upsert(&mut index, meta("b", "2026-11-03T00:00:00Z", true));
        upsert(&mut index, meta("c", "2026-11-02T00:00:00Z", true));
        let ids: Vec<&str> = index.snapshots.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["b", "c", "a"]);

        // 同 id 覆盖而不是追加
        upsert(&mut index, meta("a", "2026-11-09T00:00:00Z", true));
        assert_eq!(index.snapshots.len(), 3);
        assert_eq!(index.snapshots[0].id, "a");
    }

    #[test]
    fn eviction_keeps_newest_n_and_spares_manual_snapshots() {
        let mut index = Index::default();
        upsert(&mut index, meta("s1", "2026-11-01T00:00:00Z", true));
        upsert(&mut index, meta("s2", "2026-11-02T00:00:00Z", true));
        upsert(&mut index, meta("s3", "2026-11-03T00:00:00Z", true));
        upsert(&mut index, meta("manual", "2026-10-01T00:00:00Z", false));

        let evict = select_evictions(&index, 2);
        assert_eq!(evict, vec!["s1"], "应淘汰最老的自动快照");
        assert!(!evict.contains(&"manual".to_string()));

        // keep=0 也会收敛到 1，不会把全部历史删光
        assert_eq!(select_evictions(&index, 0), vec!["s2", "s1"]);
    }

    #[test]
    fn eviction_noop_when_under_limit() {
        let mut index = Index::default();
        upsert(&mut index, meta("s1", "2026-11-01T00:00:00Z", true));
        assert!(select_evictions(&index, 5).is_empty());
    }

    #[test]
    fn index_validate_rejects_bad_snapshot_ids() {
        let mut index = Index::default();
        index
            .snapshots
            .push(meta("../evil", "2026-11-01T00:00:00Z", true));
        assert!(index.validate().is_err());

        // 含 `/` 的 id 会拼出子路径，而 Provider 只接受扁平键 ——
        // 这条快照会永远取不到，必须在索引校验阶段就拒绝。
        let mut nested = Index::default();
        nested
            .snapshots
            .push(meta("a/b", "2026-11-01T00:00:00Z", true));
        assert!(nested.validate().is_err());

        let mut empty = Index::default();
        empty.snapshots.push(meta("", "2026-11-01T00:00:00Z", true));
        assert!(empty.validate().is_err());
    }

    #[test]
    fn snapshot_key_format() {
        assert_eq!(snapshot_key("abc"), "snapshot-abc.zip");
    }

    #[test]
    fn sort_compares_instants_not_strings() {
        let mut index = Index::default();
        // 同一时刻的两种写法：字符串比较会把 `+00:00` 那份排在前面，
        // 但它其实是更早的（06:00Z = 14:00+08:00 > 13:00+08:00）。
        index
            .snapshots
            .push(meta("older", "2026-11-29T13:00:00+08:00", true));
        index
            .snapshots
            .push(meta("newer", "2026-11-29T06:00:00+00:00", true));
        index.sort();
        assert_eq!(index.snapshots[0].id, "newer", "应选真正更晚的时刻");
    }
}
