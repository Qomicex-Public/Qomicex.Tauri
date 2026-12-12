// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 节日主题控制器：按设置应用节日层，并在首次覆盖用户自定义配色时弹确认。
 *
 * 渲染为 null：只负责设置订阅与一次性副作用，主题本身由
 * `festival-apply.ts` 注入 `<style>`。
 */

import { useEffect, useRef } from 'react'
import { getSettings, onSettingsChange, saveSettings } from '../api/settings.ts'
import { getActiveTheme } from '../theme/index.ts'
import { applyFestival, resolveFestivalPreference } from '../theme/festival-apply.ts'
import { useMessageBox } from './ui'
import { useI18n } from '../i18n/index.tsx'

export function FestivalThemeController() {
  const { confirm } = useMessageBox()
  const { t } = useI18n()
  /** 已弹过确认的节日 id：同一节日只问一次 */
  const askedRef = useRef<string | null>(null)

  useEffect(() => {
    let cancelled = false

    async function apply(s: ReturnType<typeof getSettings>) {
      const id = resolveFestivalPreference(s.festivalTheme)
      // 用户有自定义 .qtheme 且尚未确认覆盖 → 先问，问之前不应用。
      if (id && getActiveTheme() && !s.festivalOverrideConfirmed && askedRef.current !== id) {
        askedRef.current = id
        const ok = await confirm(t('festival.overrideConfirm'))
        if (cancelled) return
        if (!ok) {
          applyFestival(null)
          return
        }
        const latest = getSettings()
        saveSettings({ ...latest, festivalOverrideConfirmed: true }).catch(() => {})
      }
      applyFestival(id)
    }

    void apply(getSettings())
    const unsub = onSettingsChange((s) => { void apply(s) })
    return () => {
      cancelled = true
      unsub()
    }
  }, [confirm, t])

  return null
}
