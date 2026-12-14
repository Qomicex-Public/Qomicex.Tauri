// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useSyncExternalStore } from 'react'
import { getSettings, isSettingsLoaded, onSettingsChange } from '../api/settings.ts'

/** `loading` 表示首次设置尚未加载完：此时不展示任何默认侧栏，避免布局跳变。 */
export type SidebarStyle = 'capsule' | 'classic' | 'loading'

const subscribe = (onChange: () => void) => onSettingsChange(() => onChange())
const snapshot = (): SidebarStyle => {
  if (!isSettingsLoaded()) return 'loading'
  return getSettings().sidebarStyle === 'classic' ? 'classic' : 'capsule'
}

/** 侧边栏样式从后端设置读取；首次加载前为 loading，缺字段/脏值按胶囊处理。 */
export function useSidebarStyle(): SidebarStyle {
  return useSyncExternalStore(subscribe, snapshot, snapshot)
}
