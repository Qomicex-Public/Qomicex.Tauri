// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 本机监听端口 → 进程解析，以及 TCP 端口探测。
//!
//! 监听表由系统命令读取（Windows `netstat -ano` / Unix `ss -tlnp`），不依赖
//! 额外 crate。connector 的 Java 端口扫描与插件的 `/plugins/port/probe` 共用
//! 这一份实现，避免两处解析逻辑各自漂移。

use std::time::Duration;

/// 系统 TCP 监听表：(端口, PID)。
pub async fn tcp_listen_table() -> Vec<(u16, i32)> {
    #[cfg(windows)]
    {
        let out = tokio::process::Command::new("netstat")
            .args(["-ano"])
            .output()
            .await
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let mut table = Vec::new();
        for line in out.lines() {
            let t = line.trim();
            if !t.starts_with("TCP") || !t.contains("LISTENING") {
                continue;
            }
            let parts: Vec<&str> = t.split_whitespace().collect();
            if parts.len() < 5 {
                continue;
            }
            let local = parts[1];
            let port = local.rsplit(':').next().and_then(|s| s.parse::<u16>().ok());
            let pid = parts[4].parse::<i32>().ok();
            if let (Some(port), Some(pid)) = (port, pid) {
                table.push((port, pid));
            }
        }
        table
    }
    #[cfg(unix)]
    {
        let out = tokio::process::Command::new("ss")
            .args(["-tlnp"])
            .output()
            .await
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let mut table = Vec::new();
        for line in out.lines() {
            if !line.contains("LISTEN") {
                continue;
            }
            // ss -tlnp: LISTEN 0 4096 0.0.0.0:25565 0.0.0.0:* users:(("java",pid=1234,fd=5))
            let port = line
                .split_whitespace()
                .nth(3)
                .and_then(|addr| addr.rsplit(':').next())
                .and_then(|s| s.parse::<u16>().ok());
            let pid = line
                .split("pid=")
                .nth(1)
                .and_then(|rest| rest.split(',').next())
                .and_then(|s| s.parse::<i32>().ok());
            if let (Some(port), Some(pid)) = (port, pid) {
                table.push((port, pid));
            }
        }
        table
    }
}

/// 端口 → 监听进程 PID（复用 [`tcp_listen_table`]）。
pub async fn find_pid_by_port(port: u16) -> Option<i32> {
    tcp_listen_table()
        .await
        .into_iter()
        .find_map(|(p, pid)| (p == port).then_some(pid))
}

/// PID → 进程名；进程不存在或读不到时返回 `None`。
pub fn process_name(pid: i32) -> Option<String> {
    if pid <= 0 {
        return None;
    }
    let mut sys = sysinfo::System::new();
    let syspid = sysinfo::Pid::from_u32(pid as u32);
    sys.refresh_process(syspid);
    sys.process(syspid).map(|p| p.name().to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortState {
    Listening,
    Closed,
    Error,
}

impl PortState {
    pub fn as_str(self) -> &'static str {
        match self {
            PortState::Listening => "listening",
            PortState::Closed => "closed",
            PortState::Error => "error",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PortProbeResult {
    pub state: PortState,
    pub pid: Option<i32>,
    /// 仅本机回环探测时填充：远端主机的端口不属于本机进程。
    pub process_name: Option<String>,
    /// `state == Error` 时的简短原因。
    pub error: Option<String>,
}

/// TCP connect 探测：成功 → listening，连接被拒 → closed，其余 → error。
pub async fn probe_port(host: &str, port: u16, timeout: Duration) -> PortProbeResult {
    let connect = tokio::net::TcpStream::connect((host, port));
    let result = tokio::time::timeout(timeout, connect).await;
    match result {
        Ok(Ok(_stream)) => {
            let pid = if is_loopback_host(host) {
                find_pid_by_port(port).await
            } else {
                None
            };
            let process_name = pid.and_then(process_name);
            PortProbeResult {
                state: PortState::Listening,
                pid,
                process_name,
                error: None,
            }
        }
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => PortProbeResult {
            state: PortState::Closed,
            pid: None,
            process_name: None,
            error: None,
        },
        Ok(Err(e)) => PortProbeResult {
            state: PortState::Error,
            pid: None,
            process_name: None,
            error: Some(short_reason(&e)),
        },
        Err(_) => PortProbeResult {
            state: PortState::Error,
            pid: None,
            process_name: None,
            error: Some("timeout".to_string()),
        },
    }
}

fn is_loopback_host(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']);
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn short_reason(e: &std::io::Error) -> String {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::TimedOut => "timeout".to_string(),
        ErrorKind::PermissionDenied => "permission denied".to_string(),
        ErrorKind::AddrNotAvailable => "address not available".to_string(),
        ErrorKind::NotFound => "host not found".to_string(),
        ErrorKind::ConnectionAborted => "connection aborted".to_string(),
        other => format!("{other:?}").to_ascii_lowercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::Duration;

    #[test]
    fn loopback_host_detection() {
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("LOCALHOST"));
        assert!(is_loopback_host("[::1]"));
        assert!(!is_loopback_host("192.168.1.10"));
        assert!(!is_loopback_host("example.com"));
    }

    #[tokio::test]
    async fn probe_reports_listening_then_closed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let open = probe_port("127.0.0.1", port, Duration::from_secs(5)).await;
        assert_eq!(open.state, PortState::Listening, "{open:?}");

        drop(listener);
        // 本机回环上「连接被拒」可能要先等 SYN 重传（实测约 2s），超时给足。
        let closed = probe_port("127.0.0.1", port, Duration::from_secs(5)).await;
        assert_eq!(closed.state, PortState::Closed, "{closed:?}");
    }

    #[tokio::test]
    async fn probe_reports_error_for_unresolvable_host() {
        // 空格不可能是合法主机名，解析阶段即失败，不依赖外网/DNS
        let r = probe_port("not a host", 25565, Duration::from_secs(5)).await;
        assert_eq!(r.state, PortState::Error, "{r:?}");
        assert!(r.error.is_some());
    }

    #[test]
    fn process_name_rejects_invalid_pids() {
        assert!(process_name(0).is_none());
        assert!(process_name(-1).is_none());
    }
}
