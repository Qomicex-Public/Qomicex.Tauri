#!/usr/bin/env python3
# Copyright (C) 2026 Qomicex Launcher Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# 生成可由 FreeBSD pkg (pkgng) 安装的 .pkg 包：
#   zstd 压缩的 tar，成员顺序 +COMPACT_MANIFEST / +MANIFEST / 绝对路径文件，
#   manifest 中 files.sum 使用 pkg 兼容的 `2$<legacy base32 blake2b-512>`。

import argparse
import hashlib
import io
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time

B32_ALPHABET = "ybndrfg8ejkmcpqxot1uwisza345h769"


def legacy_base32(data: bytes) -> str:
    out = []
    remain = -1
    for i, byte in enumerate(data):
        m = i % 5
        if m == 0:
            x = byte
            remain = byte >> 5
            out.append(B32_ALPHABET[x & 0x1F])
        elif m == 1:
            x = remain | (byte << 3)
            out.append(B32_ALPHABET[x & 0x1F])
            out.append(B32_ALPHABET[(x >> 5) & 0x1F])
            remain = x >> 10
        elif m == 2:
            x = remain | (byte << 1)
            out.append(B32_ALPHABET[x & 0x1F])
            remain = x >> 5
        elif m == 3:
            x = remain | (byte << 4)
            out.append(B32_ALPHABET[x & 0x1F])
            out.append(B32_ALPHABET[(x >> 5) & 0x1F])
            remain = (x >> 10) & 0x3
        else:
            x = remain | (byte << 2)
            out.append(B32_ALPHABET[x & 0x1F])
            out.append(B32_ALPHABET[(x >> 5) & 0x1F])
            remain = -1
    if remain >= 0:
        out.append(B32_ALPHABET[remain])
    return "".join(out)


def pkg_sum(data: bytes) -> str:
    return "2$" + legacy_base32(hashlib.blake2b(data).digest())


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--rootfs", required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--name", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--arch", required=True, choices=["amd64", "aarch64"])
    parser.add_argument("--abi-major", required=True)
    parser.add_argument("--osversion-code", required=True)
    parser.add_argument("--comment", default="Minecraft Launcher")
    parser.add_argument("--desc", default="Minecraft Launcher")
    parser.add_argument("--maintainer", default="qomicex@qomicex.top")
    parser.add_argument("--www", default="https://qomicex.top")
    args = parser.parse_args()

    rootfs = pathlib.Path(args.rootfs)
    if not rootfs.is_dir():
        print(f"ERROR: rootfs 不存在: {rootfs}", file=sys.stderr)
        return 1
    zstd = shutil.which("zstd")
    if not zstd:
        print("ERROR: 缺少 zstd 命令，无法生成 FreeBSD .pkg", file=sys.stderr)
        return 1

    files = {}
    entries = []
    now = int(time.time())
    for src in sorted(rootfs.rglob("*")):
        if not src.is_file():
            continue
        rel = src.relative_to(rootfs).as_posix()
        if not rel.startswith("usr/local/"):
            print(f"ERROR: 文件不在 /usr/local 前缀下: {rel}", file=sys.stderr)
            return 1
        abs_path = "/" + rel
        data = src.read_bytes()
        st = src.stat()
        perm = f"{(st.st_mode & 0o777):04o}"
        files[abs_path] = {
            "sum": pkg_sum(data),
            "uname": "root",
            "gname": "wheel",
            "perm": perm,
            "mtime": now,
        }
        entries.append((abs_path, data, int(st.st_mode & 0o777), now))

    version = args.version.lstrip("v").replace("-", ".")
    arch_str = (
        f"freebsd:{args.abi_major}:x86:64"
        if args.arch == "amd64"
        else f"freebsd:{args.abi_major}:aarch64:64"
    )
    manifest = {
        "name": args.name,
        "origin": f"games/{args.name}",
        "version": version,
        "comment": args.comment,
        "maintainer": args.maintainer,
        "www": args.www,
        "abi": f"FreeBSD:{args.abi_major}:{args.arch}",
        "arch": arch_str,
        "prefix": "/usr/local",
        "flatsize": sum(len(data) for _, data, _, _ in entries),
        "licenselogic": "single",
        "licenses": ["GPL-3.0-or-later"],
        "desc": args.desc,
        "categories": ["games"],
        "annotations": {
            "build_timestamp": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(now)),
            "built_by": "qomicex-cicd",
            "FreeBSD_version": args.osversion_code,
        },
        "files": files,
    }
    compact = {k: v for k, v in manifest.items() if k != "files"}
    compact_bytes = json.dumps(compact, separators=(",", ":"), ensure_ascii=False).encode()
    manifest_bytes = json.dumps(manifest, separators=(",", ":"), ensure_ascii=False).encode()

    output = pathlib.Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(suffix=".tar", delete=False) as tf:
        tar_path = tf.name
    try:
        with tarfile.open(tar_path, "w", format=tarfile.PAX_FORMAT) as tar:
            for name, payload in (
                ("+COMPACT_MANIFEST", compact_bytes),
                ("+MANIFEST", manifest_bytes),
            ):
                info = tarfile.TarInfo(name)
                info.size = len(payload)
                info.mode = 0o644
                info.mtime = now
                info.uname = "root"
                info.gname = "wheel"
                tar.addfile(info, io.BytesIO(payload))
            for abs_path, data, mode, mtime in entries:
                info = tarfile.TarInfo(abs_path)
                info.size = len(data)
                info.mode = mode
                info.mtime = mtime
                info.uname = "root"
                info.gname = "wheel"
                tar.addfile(info, io.BytesIO(data))
        subprocess.run(
            [zstd, "-q", "-f", "-T0", "-o", str(output), tar_path],
            check=True,
        )
        subprocess.run([zstd, "-t", str(output)], check=True)
    finally:
        try:
            os.unlink(tar_path)
        except FileNotFoundError:
            pass
    print(f"pkg: {output} ({output.stat().st_size} bytes, files={len(files)})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
