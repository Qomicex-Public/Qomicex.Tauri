# Copyright (C) 2026 Qomicex Launcher Contributors
# SPDX-License-Identifier: GPL-3.0-or-later

import re
import sys
from pathlib import Path

bridge = Path(
    "Qomicex.Platform/android/src/main/java/com/qomicex/platform/PlatformBridge.kt"
)
methods = re.findall(r"\bexternal\s+fun\s+(\w+)\s*\(", bridge.read_text(encoding="utf-8"))
if not methods:
    sys.exit("No JNI declarations found in PlatformBridge.kt")

exports = {line.split()[-1] for line in sys.stdin if line.strip()}
required = {"Java_com_qomicex_platform_PlatformBridge_" + name for name in methods}
missing = required - exports
if missing:
    sys.exit("Missing Android JNI exports:\n" + "\n".join(sorted(missing)))
print(f"Verified {len(required)} Android JNI exports")
