// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useSyncExternalStore } from 'react'
import { getSettings, onSettingsChange } from '../api/settings.ts'

export type SidebarStyle = 'capsule' | 'classic'

const subscribe = (onChange: () => void) => onSettingsChange(() => onChange())
const snapshot = (): SidebarStyle => (getSettings().sidebarStyle === 'classic' ? 'classic' : 'capsule')

/** 侧边栏样式从后端设置读取；缺省/脏值按胶囊处理。 */
export function useSidebarStyle(): SidebarStyle {
  return useSyncExternalStore(subscribe, snapshot, snapshot)
}
