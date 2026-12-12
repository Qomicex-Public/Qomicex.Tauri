// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 周年倒计时与装饰开关（标题栏徽标 / 侧边栏角标 / 倒计时共用）。
 *
 * 周年时刻固定为本地时间 2027-01-01T00:00:00（项目 2026-01-01 开始）。
 * 装饰统一跟随 `festivalEffects` 开关，避免与特效层两套判定。
 */

import { useEffect, useState } from 'react'
import { getSettings, onSettingsChange } from '../api/settings.ts'
import { resolveFestivalPreference } from '../theme/festival-apply.ts'
import type { FestivalId } from '../theme/festivals.ts'

/** 周年时刻（本地时间）。 */
const ANNIVERSARY_AT = new Date(2027, 0, 1, 0, 0, 0, 0)

/** 倒计时显示窗口：周年时刻前 10 分钟。 */
const COUNTDOWN_WINDOW_MS = 10 * 60 * 1000

export interface AnniversaryStatus {
  /** 当前生效的节日 id；无则 null。 */
  festivalId: FestivalId | null
  /** 装饰是否启用（festivalEffects 开启且有节日生效）。 */
  decorationsEnabled: boolean
  /** 是否处于周年倒计时窗口内。 */
  countingDown: boolean
  /** 距周年时刻的毫秒数；已过则为 0。 */
  remainingMs: number
}

export function useAnniversaryStatus(): AnniversaryStatus {
  const [festivalId, setFestivalId] = useState<FestivalId | null>(null)
  const [decorationsEnabled, setDecorationsEnabled] = useState(false)
  const [remainingMs, setRemainingMs] = useState(
    () => ANNIVERSARY_AT.getTime() - Date.now(),
  )

  useEffect(() => {
    function sync() {
      const s = getSettings()
      const id = resolveFestivalPreference(s.festivalTheme)
      setFestivalId(id)
      setDecorationsEnabled(s.festivalEffects !== false && id !== null)
    }
    sync()
    return onSettingsChange(sync)
  }, [])

  const countingDown =
    remainingMs > 0 && remainingMs <= COUNTDOWN_WINDOW_MS

  // 只在倒计时窗口内逐秒刷新，避免全年空转一个定时器。
  useEffect(() => {
    if (!countingDown) return
    const timer = window.setInterval(() => {
      setRemainingMs(ANNIVERSARY_AT.getTime() - Date.now())
    }, 1000)
    return () => window.clearInterval(timer)
  }, [countingDown])

  return {
    festivalId,
    decorationsEnabled,
    countingDown,
    remainingMs: Math.max(0, remainingMs),
  }
}

/** 毫秒 → `mm:ss`。 */
export function formatCountdown(ms: number): string {
  const totalSec = Math.max(0, Math.ceil(ms / 1000))
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${pad(Math.floor(totalSec / 60))}:${pad(totalSec % 60)}`
}
