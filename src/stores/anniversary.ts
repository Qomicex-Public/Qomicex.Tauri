// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { create } from 'zustand'

export const start = new Date(2026, 11, 28).getTime()
export const midnight = new Date(2027, 0, 1).getTime()
const results = new Date(2027, 0, 2).getTime()
const end = new Date(2027, 0, 8).getTime()
export type Stage = 'before' | 'today' | 'after'

// 仅 dev 构建生效：本地联调时用 VITE_ANNIVERSARY_PREVIEW=1 固定活动阶段，不等活动期
export const isAnniversaryPreview =
  import.meta.env.DEV && import.meta.env.VITE_ANNIVERSARY_PREVIEW === '1'

export const phaseAt = (now: number): Stage | null =>
  now < start || now >= end ? null : now < midnight ? 'before' : now < results ? 'today' : 'after'

// localStorage 在隐私模式或配额不足时可能抛错：读取失败按未设置处理，写入失败不能挡住界面操作
export function readPreference(key: string) {
  try {
    return localStorage.getItem(key)
  } catch {
    return null
  }
}

export function savePreference(key: string, value: string) {
  try {
    localStorage.setItem(key, value)
  } catch {
    // 写不进去只影响下次启动的偏好，当前会话的状态更新不能因此中断
  }
}

export const useAnniversary = create(() => ({
  phase: (isAnniversaryPreview ? 'today' : phaseAt(Date.now())) as Stage | null,
  enabled: readPreference('qmx-1st-off') !== '1',
  burst: 0,
  replay: 0,
}))

export function celebrate() {
  const { phase, enabled, burst } = useAnniversary.getState()
  if (phase && enabled) useAnniversary.setState({ burst: burst + 1 })
}
