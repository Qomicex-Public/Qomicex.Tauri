// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 本地活动日志：游玩会话与下载数量，供年度总结聚合。
//!
//! 纯本地文件，不上报；`telemetry_enabled` 关闭时同样写入（这是本地功能，不是遥测）。
//! 写入失败只 `tracing::warn`，绝不影响调用方主流程（游戏退出 / 下载完成）。

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, Duration, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::settings::resolve_base_dir;

const SESSIONS_FILE: &str = "sessions.jsonl";
const DOWNLOADS_FILE: &str = "downloads.jsonl";

/// 保留窗口：早于该时长的记录在启动轮转时丢弃。
const RETENTION_DAYS: i64 = 730;
/// 单文件条数上限，超出时保留最新。
const MAX_ENTRIES: usize = 20_000;

/// 一次游戏启动到退出的会话。条数即启动次数。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    pub started_at: String,
    pub ended_at: String,
    pub instance_id: String,
    pub instance_name: String,
    pub game_version: String,
    pub loader: Option<String>,
    pub loader_version: Option<String>,
    pub modpack_name: Option<String>,
    /// `instance` = 普通启动；`connector` = 联机建房。
    pub launch_via: String,
    /// `normal` / `crash` / `killed`。
    pub exit_kind: String,
    pub duration_sec: i64,
}

/// 一次资源或实例安装完成。只记数量，不记字节 / 名称 / 来源。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRecord {
    pub completed_at: String,
    /// `mod` / `resourcepack` / `shaderpack` / `datapack` / `save` / `screenshot` / `instance`。
    pub kind: String,
    pub count: i64,
}

static DIR: OnceLock<PathBuf> = OnceLock::new();
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// 运行中实例的启动来源（`instance` / `connector`），结算会话时读取并移除。
///
/// 落盘点 `settle_play_time` 位于 crash_watcher，拿不到启动入口信息；而两条启动路径
/// （`endpoints/instance.rs` 普通启动、`endpoints/connector.rs` 联机建房）共用同一个
/// `LaunchTracker`，无法从 tracker 状态反推来源，故在启动点显式登记。
static LAUNCH_VIA: Mutex<Option<std::collections::HashMap<String, String>>> = Mutex::new(None);

/// 登记某实例本次启动的来源；`settle_play_time` 结算时取走。
pub fn mark_launch_via(instance_id: &str, via: &str) {
    let mut guard = LAUNCH_VIA.lock().unwrap_or_else(|p| p.into_inner());
    guard
        .get_or_insert_with(std::collections::HashMap::new)
        .insert(instance_id.to_string(), via.to_string());
}

/// 取走某实例登记的启动来源；未登记（进程在登记前就退出）按普通启动计。
pub fn take_launch_via(instance_id: &str) -> String {
    let mut guard = LAUNCH_VIA.lock().unwrap_or_else(|p| p.into_inner());
    guard
        .as_mut()
        .and_then(|m| m.remove(instance_id))
        .unwrap_or_else(|| "instance".to_string())
}

/// `resolve_base_dir()` 每次调用都读 env + bootstrap 文件，热路径上只在首次解析一次。
fn activity_dir() -> &'static Path {
    DIR.get_or_init(|| {
        let dir = resolve_base_dir().join("activity");
        let _ = std::fs::create_dir_all(&dir);
        dir
    })
    .as_path()
}

/// 追加一行。持 `WRITE_LOCK`：与读取、轮转互斥，否则 `prune_file` 的 rename
/// 会让已打开的 append fd 指向被 unlink 的旧 inode，新记录静默丢失。
fn append_line(path: &Path, line: &str) {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut file = match OpenOptions::new().create(true).append(true).open(path) {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!(error = %e, path = %path.display(), "活动日志打开失败");
            return;
        }
    };
    let written = file
        .write_all(line.as_bytes())
        .and_then(|()| file.write_all(b"\n"))
        .and_then(|()| file.flush());
    if let Err(e) = written {
        tracing::warn!(error = %e, path = %path.display(), "活动日志写入失败");
    }
}

/// 读全部非空行。持 `WRITE_LOCK` 避免读到 append 写了一半的行。
fn read_lines(path: &Path) -> Vec<String> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    read_lines_unlocked(path)
}

fn read_lines_unlocked(path: &Path) -> Vec<String> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .filter(|l| !l.trim().is_empty())
        .collect()
}

fn read_records<T: DeserializeOwned>(path: &Path) -> Vec<T> {
    read_lines(path)
        .iter()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// 按保留窗口与条数上限重写文件。解析不出时间戳的行一律保留，避免 schema 演进时静默丢数据。
///
/// 整段持 `WRITE_LOCK`（`read_lines` 内部重入安全，锁不可重入故用 `read_lines_unlocked`）：
/// 读 → 过滤 → rename 必须原子，否则期间 append 的记录会随旧 inode 一起丢失。
fn prune_file(path: &Path, time_field: &str, cutoff: DateTime<Utc>) {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let lines = read_lines_unlocked(path);
    if lines.is_empty() {
        return;
    }
    let mut kept: Vec<String> = lines
        .into_iter()
        .filter(|line| {
            let ts = serde_json::from_str::<serde_json::Value>(line)
                .ok()
                .and_then(|v| v.get(time_field)?.as_str().map(str::to_owned))
                .and_then(|t| DateTime::parse_from_rfc3339(&t).ok());
            ts.map(|t| t.with_timezone(&Utc) >= cutoff).unwrap_or(true)
        })
        .collect();
    if kept.len() > MAX_ENTRIES {
        kept.drain(..kept.len() - MAX_ENTRIES);
    }

    let tmp = path.with_extension("jsonl.tmp");
    let written = (|| -> std::io::Result<()> {
        let mut f = File::create(&tmp)?;
        for line in &kept {
            f.write_all(line.as_bytes())?;
            f.write_all(b"\n")?;
        }
        f.flush()?;
        std::fs::rename(&tmp, path)
    })();
    if let Err(e) = written {
        tracing::warn!(error = %e, path = %path.display(), "活动日志轮转失败");
        let _ = std::fs::remove_file(&tmp);
    }
}

/// 启动时调用一次：解析数据目录并按保留策略轮转。
pub fn init() {
    let _ = activity_dir();
    let cutoff = Utc::now() - Duration::days(RETENTION_DAYS);
    prune_file(&activity_dir().join(SESSIONS_FILE), "startedAt", cutoff);
    prune_file(&activity_dir().join(DOWNLOADS_FILE), "completedAt", cutoff);
}

pub fn record_session(record: &SessionRecord) {
    match serde_json::to_string(record) {
        Ok(line) => append_line(&activity_dir().join(SESSIONS_FILE), &line),
        Err(e) => tracing::warn!(error = %e, "会话记录序列化失败"),
    }
}

pub fn record_download(kind: &str, count: i64) {
    let record = DownloadRecord {
        completed_at: Utc::now().to_rfc3339(),
        kind: kind.to_string(),
        count,
    };
    match serde_json::to_string(&record) {
        Ok(line) => append_line(&activity_dir().join(DOWNLOADS_FILE), &line),
        Err(e) => tracing::warn!(error = %e, "下载记录序列化失败"),
    }
}

pub fn read_sessions() -> Vec<SessionRecord> {
    read_records(&activity_dir().join(SESSIONS_FILE))
}

pub fn read_downloads() -> Vec<DownloadRecord> {
    read_records(&activity_dir().join(DOWNLOADS_FILE))
}

pub fn clear_all() {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    for name in [SESSIONS_FILE, DOWNLOADS_FILE] {
        let path = activity_dir().join(name);
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(error = %e, path = %path.display(), "活动日志删除失败");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("qomicex-activity-{name}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join("log.jsonl")
    }

    fn session(started_at: &str) -> SessionRecord {
        SessionRecord {
            started_at: started_at.to_string(),
            ended_at: started_at.to_string(),
            instance_id: "id".into(),
            instance_name: "name".into(),
            game_version: "1.20.1".into(),
            loader: Some("forge".into()),
            loader_version: Some("47.1.0".into()),
            modpack_name: None,
            launch_via: "instance".into(),
            exit_kind: "normal".into(),
            duration_sec: 60,
        }
    }

    #[test]
    fn 追加后能读回同一条记录() {
        let path = temp_path("roundtrip");
        let _ = std::fs::remove_file(&path);

        let rec = session("2026-12-12T08:30:00Z");
        append_line(&path, &serde_json::to_string(&rec).unwrap());

        let back: Vec<SessionRecord> = read_records(&path);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].instance_name, "name");
        assert_eq!(back[0].duration_sec, 60);
        assert_eq!(back[0].loader.as_deref(), Some("forge"));
    }

    #[test]
    fn 坏行不影响其余记录读取() {
        let path = temp_path("badline");
        let _ = std::fs::remove_file(&path);

        append_line(&path, "not json");
        append_line(
            &path,
            &serde_json::to_string(&session("2026-12-12T08:30:00Z")).unwrap(),
        );

        let back: Vec<SessionRecord> = read_records(&path);
        assert_eq!(back.len(), 1, "坏行应被跳过，好行仍可读");
    }

    #[test]
    fn 轮转丢弃过期记录并保留无法解析的行() {
        let path = temp_path("prune");
        let _ = std::fs::remove_file(&path);

        append_line(
            &path,
            &serde_json::to_string(&session("2020-01-01T00:00:00Z")).unwrap(),
        );
        append_line(
            &path,
            &serde_json::to_string(&session("2026-12-12T08:30:00Z")).unwrap(),
        );
        append_line(&path, "{\"unknown\":1}");

        let cutoff = Utc::now() - Duration::days(RETENTION_DAYS);
        prune_file(&path, "startedAt", cutoff);

        let lines = read_lines(&path);
        assert_eq!(lines.len(), 2, "过期记录被丢弃，未知结构保留");
        assert!(lines.iter().any(|l| l.contains("2026-12-12")));
        assert!(lines.iter().any(|l| l.contains("unknown")));
    }

    #[test]
    fn 轮转按条数上限保留最新() {
        let path = temp_path("cap");
        let _ = std::fs::remove_file(&path);

        for i in 0..(MAX_ENTRIES + 5) {
            let rec = session(&format!("2026-12-12T08:{:02}:00Z", i % 60));
            append_line(&path, &serde_json::to_string(&rec).unwrap());
        }

        let cutoff = Utc::now() - Duration::days(RETENTION_DAYS);
        prune_file(&path, "startedAt", cutoff);

        assert_eq!(read_lines(&path).len(), MAX_ENTRIES);
    }

    #[test]
    fn 下载记录只含数量维度() {
        let record = DownloadRecord {
            completed_at: "2026-12-12T09:00:00Z".into(),
            kind: "mod".into(),
            count: 1,
        };
        let json = serde_json::to_value(&record).unwrap();
        assert_eq!(json["kind"], "mod");
        assert_eq!(json["count"], 1);
        assert!(json.get("bytes").is_none(), "不记字节");
        assert!(json.get("name").is_none(), "不记资源名");
        assert!(json.get("source").is_none(), "不记来源");
    }
}
