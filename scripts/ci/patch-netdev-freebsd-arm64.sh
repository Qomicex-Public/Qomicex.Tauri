#!/usr/bin/env bash
# Copyright (C) 2026 Qomicex Launcher Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# netdev 0.31.0 在 aarch64 FreeBSD 上把 libc::sockaddr.sa_data（c_char 在
# aarch64 FreeBSD 为 u8）硬编码成 i8，导致 E0308 编译失败。这里在 CI 构建前
# 对 cargo registry 中已下载的源码做最小类型修正；仅用于 FreeBSD arm64 tier-3
# 构建路径，待上游修复或 EasyTier 依赖升级后删除。

set -euo pipefail

python3 - <<'PY'
import glob
import os
import pathlib
import sys
import tarfile

home = pathlib.Path(os.environ.get("CARGO_HOME") or pathlib.Path.home() / ".cargo")
crates = sorted(glob.glob(str(home / "registry" / "cache" / "*" / "netdev-0.31.0.crate")))
if not crates:
    print("ERROR: 未找到 netdev-0.31.0.crate，先运行 cargo fetch", file=sys.stderr)
    sys.exit(1)

patched = 0
for crate in crates:
    crate_path = pathlib.Path(crate)
    index_dir = crate_path.parent.name
    registry = crate_path.parent.parent.parent
    src_root = registry / "src" / index_dir
    src_dir = src_root / "netdev-0.31.0"
    if not src_dir.exists():
        src_root.mkdir(parents=True, exist_ok=True)
        with tarfile.open(crate_path, "r:gz") as tar:
            tar.extractall(src_root)
        (src_dir / ".cargo-ok").write_text('{"v":1}', encoding="utf-8")
    unix_rs = src_dir / "src" / "interface" / "unix.rs"
    text = unix_rs.read_text(encoding="utf-8")
    old1 = "let nlen: i8 = (*sa).sa_data[3];"
    old2 = "let alen: i8 = (*sa).sa_data[4];"
    old3 = "if alen > 0 && alen as u8 + nlen as u8 + 8 <= (*sa).sa_len {"
    if old1 not in text and "let nlen: u8 = (*sa).sa_data[3] as u8;" in text:
        print(f"netdev already patched: {unix_rs}")
        patched += 1
        continue
    if old1 not in text or old2 not in text or old3 not in text:
        print(f"ERROR: netdev 源码与预期版本不一致: {unix_rs}", file=sys.stderr)
        sys.exit(1)
    text = text.replace(old1, "let nlen: u8 = (*sa).sa_data[3] as u8;")
    text = text.replace(old2, "let alen: u8 = (*sa).sa_data[4] as u8;")
    text = text.replace(
        old3,
        "if alen > 0 && alen as usize + nlen as usize + 8 <= (*sa).sa_len as usize {",
    )
    unix_rs.write_text(text, encoding="utf-8")
    print(f"patched netdev: {unix_rs}")
    patched += 1

if patched == 0:
    print("ERROR: 没有找到可修补的 netdev 源码", file=sys.stderr)
    sys.exit(1)
PY
