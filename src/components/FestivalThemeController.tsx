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
  /** 用户拒绝覆盖的节日 id：本会话内不再应用，也不重复询问。 */
  const declinedRef = useRef<string | null>(null)

  useEffect(() => {
    let cancelled = false

    async function apply(s: ReturnType<typeof getSettings>) {
      const id = resolveFestivalPreference(s.festivalTheme)
      if (id && declinedRef.current === id) {
        applyFestival(null)
        return
      }
      // 用户有自定义 .qtheme 且尚未确认覆盖 → 先问，问之前不应用。
      if (id && getActiveTheme() && !s.festivalOverrideConfirmed) {
        // 同一节日只问一次：saveSettings 写回 confirmed 会经 onSettingsChange
        // 重入本函数，此处靠 askedRef 挡住重复弹窗。
        if (askedRef.current !== id) {
          askedRef.current = id
          const ok = await confirm(t('festival.overrideConfirm'))
          if (cancelled) return
          if (!ok) {
            declinedRef.current = id
            applyFestival(null)
            return
          }
          // 不等待：落盘期间的 onSettingsChange 重入由 askedRef 挡住。
          void saveSettings({ ...getSettings(), festivalOverrideConfirmed: true }).catch(
            () => {},
          )
        }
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
