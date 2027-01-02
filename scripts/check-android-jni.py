# Copyright (C) 2026 Qomicex Launcher Contributors
# SPDX-License-Identifier: GPL-3.0-or-later

import re
import sys
from pathlib import Path

sources = [
    Path("Qomicex.Platform/android/src/main/java/com/qomicex/platform/PlatformBridge.kt"),
    Path("src-tauri/gen/android/app/src/main/java/com/tauri_app/qomicex_launcher/GameService.kt"),
]
required = set()
for source in sources:
    kotlin = source.read_text(encoding="utf-8")
    package = re.search(r"(?m)^package\s+([\w.]+)", kotlin)
    methods = re.findall(r"\bexternal\s+fun\s+(\w+)\s*\(", kotlin)
    if not package or not methods:
        sys.exit(f"Missing package or JNI declarations in {source}")
    owner = f"{package[1]}.{source.stem}".replace("_", "_1").replace(".", "_")
    required.update(f"Java_{owner}_{method.replace('_', '_1')}" for method in methods)

exports = set(re.findall(r"\bJava_\w+", sys.stdin.read()))
if "--desktop" in sys.argv:
    unexpected = sorted(exports & required)
    if unexpected:
        sys.exit("Unexpected Android JNI exports:\n" + "\n".join(unexpected))
    print("No Android JNI exports in desktop launcher")
else:
    missing = required - exports
    if missing:
        sys.exit("Missing Android JNI exports:\n" + "\n".join(sorted(missing)))
    print(f"Verified {len(required)} Android JNI exports")
