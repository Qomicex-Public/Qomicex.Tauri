#!/usr/bin/env bash
# Copyright (C) 2026 Qomicex Launcher Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# 在 Ubuntu runner 上组装 FreeBSD 交叉编译 sysroot（x86_64 / aarch64）。
# 不依赖 QEMU 或 FreeBSD VM：FreeBSD base.txz 提供 libc/crt/sysroot，官方
# pkg 仓库的二进制包提供 GTK/WebKit 等 Tauri 依赖。
#
# 用法：
#   FREEBSD_ARCH=amd64 SYSROOT=... bash scripts/build-freebsd-sysroot.sh
#   FREEBSD_ARCH=aarch64 SYSROOT=... bash scripts/build-freebsd-sysroot.sh

set -euo pipefail

FREEBSD_VERSION="${FREEBSD_VERSION:-15.2-RELEASE}"
FREEBSD_PKG_REPO="${FREEBSD_PKG_REPO:-quarterly}"
FREEBSD_ARCH="${FREEBSD_ARCH:?FREEBSD_ARCH 必须设置为 amd64 或 aarch64}"
SYSROOT="${SYSROOT:?SYSROOT 必须设置}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

case "$FREEBSD_ARCH" in
  amd64)
    BASE_TREE="amd64/amd64"
    PKG_ARCH="amd64"
    EXPECT_MACHINE="X86-64"
    ;;
  aarch64)
    BASE_TREE="arm64/aarch64"
    PKG_ARCH="aarch64"
    EXPECT_MACHINE="AArch64"
    ;;
  *) echo "不支持的 FREEBSD_ARCH: $FREEBSD_ARCH" >&2; exit 1 ;;
esac

MAJOR="${FREEBSD_VERSION%%.*}"
MIRROR="${FREEBSD_MIRROR:-https://download.freebsd.org/releases}"
PKG_MIRROR="${FREEBSD_PKG_MIRROR:-https://pkg.freebsd.org/FreeBSD:${MAJOR}:${PKG_ARCH}/${FREEBSD_PKG_REPO}}"

# 这些是 Tauri/wry/gtk-sys/webkit2gtk-sys 链接期的入口包；其余依赖通过
# packagesite.yaml 的 deps 闭包补全。FreeBSD 端口包名随版本变化，按 origin/name
# 双匹配，避免把某个小版本包名写死后静默失效。
# FreeBSD 15: www/webkit2-gtk 是多 flavor 端口，GTK3 + libsoup3 包名是
# webkit2-gtk_41（对应 pkg-config webkit2gtk-4.1）。
SEED_NAMES=(
  "webkit2-gtk_41"
  "gtk3"
  "libsoup3"
  "openssl3"
  "libayatana-appindicator"
  "librsvg2"
  "gtk-layer-shell"
)
SEED_ORIGINS=(
  "www/webkit2-gtk"
  "x11-toolkits/gtk30"
  "devel/libsoup3"
  "security/openssl"
  "x11-toolkits/libayatana-appindicator"
  "graphics/librsvg2"
  "graphics/librsvg2-rust"
  "x11-toolkits/gtk-layer-shell"
)

log() { printf '>>> %s\n' "$*"; }
die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

fetch() { # fetch <url> <dest>
  rm -f "$2"
  curl -fL --retry 8 --retry-delay 3 --retry-all-errors \
    --speed-limit 1024 --speed-time 120 "$1" -o "$2" \
    || die "下载失败: $1"
}

MARKER="$SYSROOT/.qomicex-freebsd-sysroot"
if [ -d "$SYSROOT" ] && [ -n "$(ls -A "$SYSROOT" 2>/dev/null)" ]; then
  [ -f "$MARKER" ] || die "$SYSROOT 非空且不是本脚本生成（缺少 $MARKER），拒绝清空"
  log "清理上次生成的 sysroot: $SYSROOT"
  find "$SYSROOT" -mindepth 1 -maxdepth 1 -exec rm -rf {} +
fi
mkdir -p "$SYSROOT"
: > "$MARKER"

log "下载 FreeBSD base: $FREEBSD_VERSION / $FREEBSD_ARCH"
fetch "$MIRROR/$BASE_TREE/$FREEBSD_VERSION/base.txz" "$WORK/base.txz"
tar -xJf "$WORK/base.txz" -C "$SYSROOT"
[ -f "$SYSROOT/lib/libc.so.7" ] || die "base.txz 解包后缺 lib/libc.so.7"

log "拉取 FreeBSD pkg 元数据: $PKG_MIRROR"
fetch "$PKG_MIRROR/packagesite.pkg" "$WORK/packagesite.pkg"
mkdir -p "$WORK/meta"
tar -xf "$WORK/packagesite.pkg" -C "$WORK/meta" packagesite.yaml \
  || die "解包 packagesite.pkg 失败"

env SEED_ORIGINS="${SEED_ORIGINS[*]}" SEED_NAMES="${SEED_NAMES[*]}" \
  python3 - "$WORK/meta/packagesite.yaml" "$WORK/packages.tsv" <<'PY'
import json, os, sys
site, out = sys.argv[1], sys.argv[2]
records = {}
by_origin = {}
with open(site, encoding='utf-8', errors='replace') as f:
    for line in f:
        line = line.strip()
        if not line:
            continue
        try:
            rec = json.loads(line)
        except json.JSONDecodeError:
            continue
        name = rec.get('name')
        if not name:
            continue
        records[name] = rec
        by_origin.setdefault(rec.get('origin', ''), []).append(name)

seed_origins = os.environ.get('SEED_ORIGINS', '').split()
seed_names = os.environ.get('SEED_NAMES', '').split()

seeds = []
for want in seed_names:
    if want in records and want not in seeds:
        seeds.append(want)
# 名字优先；origin 只用于兜底。多 flavor 的端口（webkit2-gtk）必须按名字选 _41。
for want in seed_origins:
    if any(r.get('origin') == want for r in (records[n] for n in seeds)):
        continue
    matches = by_origin.get(want, [])
    if not matches:
        matches = [n for o, ns in by_origin.items() if o.startswith(want + '-') for n in ns]
    if matches:
        pick = next((n for n in matches if n.endswith('_41')), matches[0]) if want == 'www/webkit2-gtk' else matches[0]
        if pick not in seeds:
            seeds.append(pick)
        else:
            continue
    if want in ('www/webkit2-gtk', 'x11-toolkits/gtk30') and not any(
        records.get(n, {}).get('origin') == want for n in seeds
    ):
        print(f'警告: 未在 pkg 元数据中找到关键种子端口 {want}', file=sys.stderr)
if not seeds:
    print('未在 pkg 元数据中找到任何种子包（webkit2gtk/gtk3）', file=sys.stderr)
    sys.exit(1)
print('种子包: ' + ' '.join(seeds), file=sys.stderr)

missing = set()
seen = set()
order = []
queue = list(seeds)
while queue:
    name = queue.pop(0)
    if name in seen:
        continue
    seen.add(name)
    rec = records.get(name)
    if not rec:
        missing.add(name)
        continue
    order.append((name, rec.get('repopath') or rec.get('path')))
    for dep in (rec.get('deps') or {}).keys():
        if dep not in seen:
            queue.append(dep)
if missing:
    print('警告: pkg 闭包中缺少记录，跳过: ' + ' '.join(sorted(missing)), file=sys.stderr)
with open(out, 'w', encoding='utf-8') as f:
    for name, path in order:
        if path:
            f.write(f'{name}\t{path}\n')
print(f'解析到 {len(order)} 个包', file=sys.stderr)
PY

log "下载并解包 FreeBSD 依赖包"
while IFS=$'\t' read -r pkg_name pkg_path; do
  [ -n "$pkg_path" ] || continue
  pkg_file="$WORK/pkg.pkg"
  fetch "$PKG_MIRROR/$pkg_path" "$pkg_file"
  tar -tf "$pkg_file" 2>"$WORK/tar.err" > "$WORK/list.txt" || {
    cat "$WORK/tar.err" >&2
    die "读取包失败: $pkg_name"
  }
  grep -E '^(/)?usr/local/(include|lib|libdata|share/pkgconfig)/' "$WORK/list.txt" > "$WORK/members.txt" || true
  if [ -s "$WORK/members.txt" ]; then
    tar -xf "$pkg_file" -C "$SYSROOT" --no-recursion -T "$WORK/members.txt" 2>"$WORK/tar.err" || {
      cat "$WORK/tar.err" >&2
      die "解包失败: $pkg_name"
    }
  fi
done < "$WORK/packages.tsv"
log "已解包 $(wc -l < "$WORK/packages.tsv") 个包，sysroot 内 .pc 数量: $(find "$SYSROOT" -name '*.pc' | wc -l)"
log "示例 .pc: $(find "$SYSROOT" -name '*.pc' -printf '%f ' 2>/dev/null | cut -c1-300)"

PKGCONFIG_LIBDIR="$SYSROOT/usr/local/libdata/pkgconfig:$SYSROOT/usr/local/lib/pkgconfig:$SYSROOT/usr/local/share/pkgconfig:$SYSROOT/usr/libdata/pkgconfig:$SYSROOT/usr/share/pkgconfig"
export PKG_CONFIG_SYSROOT_DIR="$SYSROOT"
export PKG_CONFIG_PATH=""
export PKG_CONFIG_LIBDIR="$PKGCONFIG_LIBDIR"

REQUIRED_PC=(
  glib-2.0 gobject-2.0 gio-2.0
  gtk+-3.0 cairo pango pangocairo
  atk gdk-3.0 gdk-pixbuf-2.0
  webkit2gtk-4.1 javascriptcoregtk-4.1 libsoup-3.0
  openssl
)
failed=()
for pc in "${REQUIRED_PC[@]}"; do
  pkg-config --exists "$pc" 2>/dev/null || failed+=("$pc")
done
if [ ${#failed[@]} -gt 0 ]; then
  printf 'pkg-config 搜索路径:\n  %s\n' "${PKGCONFIG_LIBDIR//:/ }" >&2
  for pc in "${failed[@]}"; do
    echo "--- 诊断 $pc.pc:" >&2
    find "$SYSROOT" -name "$pc.pc" 2>/dev/null | head -3 >&2
    echo "  requires: $(pkg-config --print-requires "$pc" 2>&1 | tr '\n' ' ')" >&2
    echo "  cflags-err: $(pkg-config --cflags "$pc" 2>&1 >/dev/null)" >&2
  done
  die "FreeBSD sysroot 缺少关键 .pc: ${failed[*]}"
fi

for so in lib/libc.so.7 usr/local/lib/libwebkit2gtk-4.1.so.0 usr/local/lib/libgtk-3.so.0; do
  hit=$(find "$SYSROOT" -name "$(basename "$so")*" -type f | head -1)
  [ -n "$hit" ] || die "sysroot 缺少 $so"
  if command -v readelf >/dev/null; then
    readelf -h "$hit" | grep -q "Machine:.*$EXPECT_MACHINE" \
      || die "$so 架构不是 $EXPECT_MACHINE: $hit"
  fi
done

log "FreeBSD sysroot 就绪: $SYSROOT ($FREEBSD_ARCH)"
printf '%s\n' "$SYSROOT"
