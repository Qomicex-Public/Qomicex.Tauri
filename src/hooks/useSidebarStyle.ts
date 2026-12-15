// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useSyncExternalStore } from 'react'
import { getSettings, getSettingsLoadState, onSettingsChange, onSettingsLoadStateChange } from '../api/settings.ts'

/** `loading` 等待首次设置；`failed` 表示重试耗尽，需由界面提供重试入口。 */
export type SidebarStyle = 'capsule' | 'classic' | 'loading' | 'failed'

function subscribe(onChange: () => void): () => void {
  const offValues = onSettingsChange(() => onChange())
  const offLoad = onSettingsLoadStateChange(() => onChange())
  return () => {
    offValues()
    offLoad()
  }
}

const snapshot = (): SidebarStyle => {
  const load = getSettingsLoadState()
  if (load === 'failed') return 'failed'
  if (load !== 'loaded') return 'loading'
  return getSettings().sidebarStyle === 'classic' ? 'classic' : 'capsule'
}

/** 侧边栏样式从后端设置读取；加载中/失败不展示默认侧栏，缺字段/脏值按胶囊处理。 */
export function useSidebarStyle(): SidebarStyle {
  return useSyncExternalStore(subscribe, snapshot, snapshot)
}
