// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/** 构建目标平台由 Tauri CLI 注入（windows / linux / macos / android / ios）；纯浏览器为空串。 */
export const TAURI_PLATFORM = __TAURI_ENV_PLATFORM__

/** 构建期已知 Android（tauri android build/dev 注入） */
export const IS_ANDROID_BUILD = TAURI_PLATFORM === 'android'

/** 构建期没有平台信息（dev 直接跑 Vite / harness），需要用 SystemInfo 运行时补判 */
export const PLATFORM_NEEDS_RUNTIME_PROBE = TAURI_PLATFORM === ''

/** 运行时补判：后端 osName 为 android-<arch>（std::env::consts::OS） */
export function isAndroidSystemInfo(osName: string | undefined | null): boolean {
  return !!osName && osName.toLowerCase().startsWith('android')
}

/** 构建期值优先、不被运行时覆盖；构建期空值时才看 SystemInfo；都拿不到按桌面 */
export function resolveIsAndroid(osName: string | undefined | null): boolean {
  if (TAURI_PLATFORM !== '') return IS_ANDROID_BUILD
  return isAndroidSystemInfo(osName)
}
