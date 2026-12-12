// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 节日横幅：节日生效时在页面顶部显示节日名。
 *
 * 跟随 `festivalEffects` 开关（与特效同属装饰），不改动 TitleBar 的窗口控制逻辑。
 * 挂载在内容层之上但只在顶部占一条，不遮挡页面内容。
 */

import { useEffect, useState } from 'react'
import { Sparkles } from 'lucide-react'
import { getSettings, onSettingsChange } from '../api/settings.ts'
import { resolveFestivalPreference } from '../theme/festival-apply.ts'
import { useI18n } from '../i18n/index.tsx'
import type { FestivalId } from '../theme/festivals.ts'

export function FestivalBanner() {
  const { t } = useI18n()
  const [festivalId, setFestivalId] = useState<FestivalId | null>(null)

  useEffect(() => {
    function sync() {
      const s = getSettings()
      setFestivalId(
        s.festivalEffects === false ? null : resolveFestivalPreference(s.festivalTheme),
      )
    }
    sync()
    return onSettingsChange(sync)
  }, [])

  if (!festivalId) return null

  return (
    <div
      className="pointer-events-none fixed inset-x-0 top-0 z-[6] flex justify-center"
      aria-hidden="true"
    >
      <div className="mt-1 flex items-center gap-1.5 rounded-full border border-primary/30 bg-primary/10 px-3 py-0.5 backdrop-blur-sm">
        <Sparkles className="h-3 w-3 text-primary" />
        <span className="text-[11px] font-medium tracking-wide text-primary">
          {t(`festival.names.${festivalId}`)}
        </span>
      </div>
    </div>
  )
}
