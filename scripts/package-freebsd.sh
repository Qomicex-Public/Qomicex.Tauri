#!/usr/bin/env bash
# Copyright (C) 2026 Qomicex Launcher Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# 为 FreeBSD x64 / arm64 交叉编译产物生成 modern pkgng .pkg 安装包与 system 自更新 zip。
# 布局使用 /usr/local 前缀，匹配 Qomicex.Updater 的 system 策略（根目录 overlay）。
#
# 环境变量：
#   VERSION       版本号（可带 v 前缀，写入文件名时去掉）
#   ARCH          x64 | arm64
#   TARGET        Rust 目标三元组
#   BIN           启动器可执行文件路径
#   OUT_DIR       发布包输出目录（默认 dist-freebsd-$ARCH）
#   FREEBSD_MAJOR .pkg ABI 主版本（默认 15）

set -euo pipefail

VERSION="${VERSION:?VERSION 必须设置}"
ARCH="${ARCH:?ARCH 必须设置}"
TARGET="${TARGET:?TARGET 必须设置}"
FREEBSD_MAJOR="${FREEBSD_MAJOR:-15}"
FREEBSD_MINOR="${FREEBSD_MINOR:-1}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${BIN:-$REPO_ROOT/src-tauri/target/$TARGET/release/Qomicex Launcher}"
OUT_DIR="${OUT_DIR:-$REPO_ROOT/dist-freebsd-$ARCH}"
SELF_UPDATE_OUT="${SELF_UPDATE_OUT:-$REPO_ROOT}"
ICON_DIR="$REPO_ROOT/src-tauri/icons"
APP_NAME="qomicex-launcher"
PRODUCT_NAME="Qomicex Launcher"

case "$ARCH" in
  x64)
    EXPECT_MACHINE="X86-64"
    PKG_ARCH_SUFFIX="x86_64"
    PKG_FREEBSD_ARCH="amd64"
    ;;
  arm64)
    EXPECT_MACHINE="AArch64"
    PKG_ARCH_SUFFIX="aarch64"
    PKG_FREEBSD_ARCH="aarch64"
    ;;
  *) echo "不支持的 FreeBSD ARCH: $ARCH" >&2; exit 1 ;;
esac

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }
log() { printf '>>> %s\n' "$*"; }

if [ ! -f "$BIN" ]; then
  # 直接 cargo build 的产物名是包名 qomicex-launcher；tauri build 会按
  # mainBinaryName 产出 "Qomicex Launcher"，两种布局都接受。
  ALT_BIN="$(dirname "$BIN")/qomicex-launcher"
  if [ -f "$ALT_BIN" ]; then
    BIN="$ALT_BIN"
  fi
fi
[ -f "$BIN" ] || die "找不到可执行文件: $BIN"
command -v readelf >/dev/null || die "缺少 readelf（binutils）"
command -v python3 >/dev/null || die "缺少 python3（生成 .pkg manifest 需要）"
readelf -h "$BIN" | grep -q 'Machine:.*'"$EXPECT_MACHINE" \
  || die "可执行文件架构不是 $EXPECT_MACHINE: $(readelf -h "$BIN" | grep Machine)"
readelf -h "$BIN" | grep -qi 'FreeBSD' \
  || die "可执行文件不是 FreeBSD ELF: $(readelf -h "$BIN" | grep -i 'OS/ABI')"

mkdir -p "$OUT_DIR"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
ROOTFS="$STAGE/rootfs"
mkdir -p "$ROOTFS/usr/local/bin" \
         "$ROOTFS/usr/local/share/applications" \
         "$ROOTFS/usr/local/share/icons/hicolor/32x32/apps" \
         "$ROOTFS/usr/local/share/icons/hicolor/128x128/apps" \
         "$ROOTFS/usr/local/share/icons/hicolor/256x256@2/apps"

install -m 0755 "$BIN" "$ROOTFS/usr/local/bin/$APP_NAME"
for size in 32x32 128x128 128x128@2x; do
  case "$size" in
    32x32)       dst="$ROOTFS/usr/local/share/icons/hicolor/32x32/apps" ;;
    128x128)     dst="$ROOTFS/usr/local/share/icons/hicolor/128x128/apps" ;;
    128x128@2x)  dst="$ROOTFS/usr/local/share/icons/hicolor/256x256@2/apps" ;;
  esac
  src="$ICON_DIR/$size.png"
  if [ -f "$src" ]; then
    install -m 0644 "$src" "$dst/$APP_NAME.png"
  fi
done

cat > "$ROOTFS/usr/local/share/applications/$APP_NAME.desktop" <<EOF
[Desktop Entry]
Categories=Game;
Comment=Minecraft Launcher
Exec=/usr/local/bin/$APP_NAME
StartupWMClass=$APP_NAME
Icon=$APP_NAME
Name=$PRODUCT_NAME
Terminal=false
Type=Application
EOF
chmod 0644 "$ROOTFS/usr/local/share/applications/$APP_NAME.desktop"

VER="${VERSION#v}"
PKG_OUT="$OUT_DIR/${APP_NAME}_${VER}_freebsd_${ARCH}.pkg"
rm -f "$PKG_OUT"
python3 "$REPO_ROOT/scripts/ci/make-freebsd-pkg.py" \
  --rootfs "$ROOTFS" \
  --output "$PKG_OUT" \
  --name "$APP_NAME" \
  --version "$VER" \
  --arch "$PKG_FREEBSD_ARCH" \
  --abi-major "$FREEBSD_MAJOR" \
  --osversion-code "$((FREEBSD_MAJOR * 100000 + FREEBSD_MINOR * 1000))" \
  --comment "Minecraft Launcher" \
  --desc "Minecraft Launcher" \
  --maintainer "qomicex@qomicex.top" \
  --www "https://qomicex.top"
tar --zstd -tf "$PKG_OUT" > "$STAGE/pkg-list.txt"
grep -qx '+COMPACT_MANIFEST' "$STAGE/pkg-list.txt" || die ".pkg 缺少 +COMPACT_MANIFEST"
grep -qx '+MANIFEST' "$STAGE/pkg-list.txt" || die ".pkg 缺少 +MANIFEST"
log "  -> $PKG_OUT"

PKG_SYS="qomicex-update-freebsd-${PKG_ARCH_SUFFIX}-system.zip"
rm -f "$SELF_UPDATE_OUT/$PKG_SYS" "$SELF_UPDATE_OUT/$PKG_SYS.sig"
(cd "$ROOTFS" && zip -qr "$SELF_UPDATE_OUT/$PKG_SYS" .)
log "  -> $SELF_UPDATE_OUT/$PKG_SYS"

printf 'PKG_OUT=%s\nPKG_SYS=%s\nPKG_ARCH_SUFFIX=%s\n' "$PKG_OUT" "$PKG_SYS" "$PKG_ARCH_SUFFIX"
