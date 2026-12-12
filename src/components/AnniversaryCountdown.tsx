// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 周年倒计时：周年时刻前 10 分钟显示。
 *
 * 挂在顶部居中，装饰性元素，不拦截指针事件。
 */

import { PartyPopper } from 'lucide-react'
import { formatCountdown, useAnniversaryStatus } from '../hooks/useAnniversaryStatus.ts'
import { useI18n } from '../i18n/index.tsx'

export function AnniversaryCountdown() {
  const { t } = useI18n()
  const { decorationsEnabled, countingDown, remainingMs } = useAnniversaryStatus()

  if (!decorationsEnabled || !countingDown) return null

  return (
    <div
      className="pointer-events-none fixed inset-x-0 top-12 z-[7] flex justify-center"
      role="status"
      aria-live="polite"
    >
      <div className="flex items-center gap-2 rounded-full border border-primary/40 bg-primary/15 px-4 py-1.5 shadow-lg backdrop-blur-sm">
        <PartyPopper className="h-4 w-4 text-primary" />
        <span className="text-xs font-medium text-primary">
          {t('festival.countdownLabel')}
        </span>
        <span className="text-sm font-semibold tabular-nums tracking-wider text-primary">
          {formatCountdown(remainingMs)}
        </span>
      </div>
    </div>
  )
}
