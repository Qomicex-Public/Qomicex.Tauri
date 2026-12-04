#!/usr/bin/env bash
# 移除 Tauri 打包进 AppImage 的 libwayland-* 并重新打包。
#
# 捆绑的 libwayland-* 会遮蔽宿主 Mesa 依赖链，在较新的 Wayland/Mesa 主机上
# 报 "Could not create default EGL display: EGL_BAD_PARAMETER" 后中止
# （Tauri#15665、Tauri#15976、Qomicex.Tauri#202）。WebKitGTK 本身硬依赖
# libwayland-client，宿主必装，移除后动态链接回落到宿主库。Tauri 正式提供
# bundle.linux.appimage.excludeLibraries 后可整体移除本脚本及其 CI 调用。
set -euo pipefail

# appimagetool 版本与资产 SHA256 钉死（AppImage/appimagetool releases 1.9.1）
APPIMAGETOOL_VERSION=1.9.1
APPIMAGETOOL_SHA256_x86_64=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
APPIMAGETOOL_SHA256_aarch64=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158

usage() {
  echo "usage: $0 <appimage-file> <x86_64|aarch64>" >&2
  exit 2
}

[ "$#" -eq 2 ] || usage
APPIMAGE=$1
ARCH=$2

case "$ARCH" in
x86_64 | aarch64) ;;
*) usage ;;
esac

[ -f "$APPIMAGE" ] || { echo "fix-appimage: no such file: $APPIMAGE" >&2; exit 1; }
APPIMAGE=$(readlink -f "$APPIMAGE")

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

# --appimage-extract 解包到 $PWD/squashfs-root，不依赖 FUSE
mkdir "$WORK/extract"
(cd "$WORK/extract" && "$APPIMAGE" --appimage-extract >/dev/null)

LIB_ROOT="$WORK/extract/squashfs-root/usr/lib"
# -print -quit 只取首个匹配，避免 find|grep -q 在 pipefail 下的 SIGPIPE 竞态
if [ -z "$(find "$LIB_ROOT" -name 'libwayland-*.so*' -print -quit)" ]; then
  echo "fix-appimage: no bundled libwayland-* under usr/lib; leaving $APPIMAGE unchanged"
  exit 0
fi
find "$LIB_ROOT" -name 'libwayland-*.so*' -print -delete

# GStreamer 插件：Tauri 只把 libgstreamer/libgstapp 等库打进 AppImage，**不含插件**。
# 捆绑的 libgstreamer 编译期插件目录是构建机的 /usr/lib/<multiarch>/gstreamer-1.0，
# 在 Arch/Fedora 上不存在 → WebKit 找不到 appsink/autoaudiosink，媒体管线建不出来，
# WebProcess 在 g_signal_connect_data 拿到 NULL 后挂死（视频背景/预览卡死）。
# 这里把构建机的插件、编解码依赖与扫描器一起打进去，并用 apprun hook 指向包内。
GST_PLUGIN_SRC=$(ls -d /usr/lib/*-linux-gnu/gstreamer-1.0 2>/dev/null | head -1 || true)
if [ -n "${GST_PLUGIN_SRC:-}" ] && [ -d "$GST_PLUGIN_SRC" ]; then
  MULTIARCH_DIR="$(dirname "$GST_PLUGIN_SRC")"
  mkdir -p "$LIB_ROOT/gstreamer-1.0"
  cp -a "$GST_PLUGIN_SRC"/libgst*.so "$LIB_ROOT/gstreamer-1.0/"
  # 插件自身依赖的编解码库（libgstlibav.so → libavcodec 等）不属于系统基础库，
  # 不一起打包的话目标机上插件加载失败，H.264 仍然解不了。
  for pattern in \
    'libavcodec*.so*' 'libavformat*.so*' 'libavutil*.so*' \
    'libswscale*.so*' 'libswresample*.so*' \
    'libx264*.so*' 'libx265*.so*' 'libvpx*.so*' 'libdav1d*.so*' 'libaom*.so*' \
    'libopus*.so*' 'libvorbis*.so*'; do
    for lib in "$MULTIARCH_DIR"/$pattern; do
      [ -e "$lib" ] || continue
      cp -a "$lib" "$LIB_ROOT/"
    done
  done
  # 扫描器目录在不同 Ubuntu 版本有两层/三层两种布局
  SCANNER=""
  for candidate in \
    "$MULTIARCH_DIR/gstreamer1.0/gst-plugin-scanner" \
    "$MULTIARCH_DIR/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner"; do
    if [ -x "$candidate" ]; then
      SCANNER="$candidate"
      break
    fi
  done
  if [ -n "$SCANNER" ]; then
    mkdir -p "$LIB_ROOT/gstreamer1.0"
    cp -a "$SCANNER" "$LIB_ROOT/gstreamer1.0/gst-plugin-scanner"
  fi
  {
    echo '# 用 AppImage 自带的 GStreamer 插件（宿主可能没有对应目录或版本不匹配）'
    echo 'export GST_PLUGIN_SYSTEM_PATH_1_0="$APPDIR/usr/lib/gstreamer-1.0"'
    echo 'export GST_PLUGIN_SYSTEM_PATH="$APPDIR/usr/lib/gstreamer-1.0"'
    if [ -n "$SCANNER" ]; then
      echo 'export GST_PLUGIN_SCANNER_1_0="$APPDIR/usr/lib/gstreamer1.0/gst-plugin-scanner"'
      echo 'export GST_PLUGIN_SCANNER="$APPDIR/usr/lib/gstreamer1.0/gst-plugin-scanner"'
    fi
  } > "$WORK/extract/squashfs-root/apprun-hooks/99-qomicex-gstreamer.sh"
  echo "fix-appimage: bundled $(find "$LIB_ROOT/gstreamer-1.0" -name 'libgst*.so' | wc -l) gstreamer plugins"
  # 打了 libgstlibav 却没带 libav* 依赖是最容易漏的一种，直接判失败
  if [ -e "$LIB_ROOT/gstreamer-1.0/libgstlibav.so" ]; then
    for need in libavcodec libavformat libavutil libswscale libswresample; do
      if ! find "$LIB_ROOT" -maxdepth 1 -name "$need.so*" -print -quit | grep -q .; then
        echo "fix-appimage: libgstlibav.so bundled but $need is missing" >&2
        exit 1
      fi
    done
  fi
else
  echo "fix-appimage: no gstreamer plugin dir on this host; video playback will depend on the system plugins" >&2
fi

case "$ARCH" in
x86_64)
  TOOL_ASSET=appimagetool-x86_64.AppImage
  EXPECTED_SHA256=$APPIMAGETOOL_SHA256_x86_64
  ;;
aarch64)
  TOOL_ASSET=appimagetool-aarch64.AppImage
  EXPECTED_SHA256=$APPIMAGETOOL_SHA256_aarch64
  ;;
esac

CACHE_DIR=${RUNNER_TEMP:-$WORK}
TOOL="$CACHE_DIR/$TOOL_ASSET"
if [ ! -f "$TOOL" ]; then
  curl -fsSL --retry 3 -o "$TOOL" \
    "https://github.com/AppImage/appimagetool/releases/download/${APPIMAGETOOL_VERSION}/${TOOL_ASSET}"
fi
# curl -o 不带执行位，直接调用会 Permission denied
chmod 755 "$TOOL"
if ! echo "${EXPECTED_SHA256}  ${TOOL}" | sha256sum --check --status; then
  echo "fix-appimage: appimagetool SHA256 mismatch" >&2
  exit 1
fi

REPACKED="$WORK/repacked.AppImage"
ARCH=$ARCH "$TOOL" --appimage-extract-and-run "$WORK/extract/squashfs-root" "$REPACKED"
chmod 755 "$REPACKED"
mv -f "$REPACKED" "$APPIMAGE"

# createUpdaterArtifacts 在打包时产出的签名对应旧文件内容，重新签名或删除过期签名
REPO_ROOT=$(git rev-parse --show-toplevel 2>/dev/null || true)
if [ -f "$APPIMAGE.sig" ]; then
  if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ] && [ -n "$REPO_ROOT" ]; then
    (cd "$REPO_ROOT" && npx tauri signer sign "$APPIMAGE")
  else
    echo "fix-appimage: TAURI_SIGNING_PRIVATE_KEY not available; removing stale $APPIMAGE.sig"
    rm -f "$APPIMAGE.sig"
  fi
fi
# Debug 工作流优先查找 .AppImage.tar.gz（Tauri v1 更新包格式，v2 不再产出内容一致的
# 包），重新打包后该派生产物已失效，删除以回落到原始 AppImage
rm -f "$APPIMAGE.tar.gz" "$APPIMAGE.tar.gz.sig"

# 内容断言：重打包结果不再含 libwayland-*，并打印 WebKitGTK 库版本供排查
mkdir "$WORK/verify"
(cd "$WORK/verify" && "$APPIMAGE" --appimage-extract >/dev/null)
if [ -n "$(find "$WORK/verify/squashfs-root/usr/lib" -name 'libwayland-*.so*' -print -quit)" ]; then
  echo "fix-appimage: libwayland-* still present after repack" >&2
  exit 1
fi
echo "fix-appimage: WebKitGTK libs in final AppImage:"
find "$WORK/verify/squashfs-root/usr/lib" \( -name 'libwebkit2gtk*' -o -name 'libjavascriptcoregtk*' \) -print
echo "fix-appimage: OK — $APPIMAGE repacked without bundled libwayland-*"
