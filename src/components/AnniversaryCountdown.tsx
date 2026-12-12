// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 周年倒计时：周年时刻前 10 分钟显示。
 *
 * 挂在顶部居中，装饰性元素，不拦截指针事件。
 *
 * 状态由 Layout 传入而非自己调 hook：Layout 也要 `justReached` 驱动特效层庆祝，
 * 两处各自调 hook 会各建一个定时器算同一时刻。
 */

import { PartyPopper } from 'lucide-react'
import { formatCountdown, type AnniversaryStatus } from '../hooks/useAnniversaryStatus.ts'
import { useI18n } from '../i18n/index.tsx'

export function AnniversaryCountdown({ status }: { status: AnniversaryStatus }) {
  const { t } = useI18n()
  const { decorationsEnabled, countingDown, justReached, remainingMs } = status

  if (!decorationsEnabled) return null

  // 归零后保留祝福语，直到用户重启或节日结束。
  if (justReached) {
    return (
      <div
        className="pointer-events-none fixed inset-x-0 top-12 z-[7] flex justify-center"
        role="status"
        aria-live="polite"
      >
        <div className="flex items-center gap-2 rounded-full border border-primary/40 bg-primary/15 px-5 py-2 shadow-lg backdrop-blur-sm">
          <PartyPopper className="h-5 w-5 text-primary" />
          <span className="text-base font-semibold text-primary">
            {t('festival.anniversaryTitle')}
          </span>
        </div>
      </div>
    )
  }

  if (!countingDown) return null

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
