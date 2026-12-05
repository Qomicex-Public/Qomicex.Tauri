// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { logWarn } from './frontendLog.ts'

/**
 * 宿主 WebView 是否具备视频解码能力。
 *
 * WebKitGTK 的媒体后端是 GStreamer：缺少插件时（如 AppImage 只带库不带插件）
 * `appsink`/`autoaudiosink` 找不到，WebKit 建不出媒体管线，挂上 `<video>` 会在
 * WebProcess 里拿到 NULL 实例并挂死整个窗口——JS 侧无法恢复。
 * `canPlayType` 由媒体后端回答，拿不到解码器时返回空串，可以提前判断。
 */
export const MEDIA_PLAYBACK_SUPPORTED: boolean = (() => {
  try {
    const probe = document.createElement('video')
    return ['video/mp4', 'video/webm', 'video/x-matroska'].some(
      (type) => probe.canPlayType(type) !== '',
    )
  } catch {
    // 探测本身失败时按支持处理：不能因为探测异常就永久隐藏所有视频背景
    return true
  }
})()

if (!MEDIA_PLAYBACK_SUPPORTED) {
  logWarn(
    'appearance.media',
    new Error('当前环境的 WebView 没有视频解码后端（缺少 GStreamer 插件），已跳过视频渲染'),
  )
}
