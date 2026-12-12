// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 周年入口卡片：仅在周年窗口（2026-12-31 ~ 2027-01-03）内显示，点击进入年度总结。
 *
 * 不做成 Dashboard widget：widget 需要动 WidgetId 联合类型与布局默认值，会影响
 * 既有布局持久化（`qomicex.dashboard.layout.v3`）。卡片只在窗口内挂载，窗口外不渲染。
 */

import { Link } from 'react-router-dom'
import { Sparkles } from 'lucide-react'
import { useI18n } from '../../i18n/index.tsx'
import { resolveActiveFestival } from '../../theme/festivals.ts'

export function AnniversaryCard() {
  const { t } = useI18n()
  if (resolveActiveFestival() !== 'anniversary-1') return null

  return (
    <Link
      to="/year-in-review"
      className="glass-surface mb-3 flex items-center gap-3 rounded-xl border border-border/60 bg-card/70 p-4 transition hover:border-primary/50"
    >
      <Sparkles className="h-5 w-5 shrink-0 text-primary" />
      <div className="min-w-0">
        <p className="text-sm font-medium">{t('festival.anniversaryTitle')}</p>
        <p className="truncate text-xs text-muted-foreground">
          {t('festival.anniversaryDesc')}
        </p>
      </div>
    </Link>
  )
}
