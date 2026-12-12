// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useCallback, useEffect, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { Trash2 } from 'lucide-react'
import { PageShell } from '../components/PageShell.tsx'
import { PageHeader } from '../components/PageHeader.tsx'
import { ContentTransition } from '../components/ContentTransition.tsx'
import { Button, Skeleton, useMessageBox } from '../components/ui'
import { useI18n } from '../i18n/index.tsx'
import { clearYearReviewData, getYearReview } from '../api/yearReview.ts'
import { aggregateYearReview, splitDuration, type YearReview } from '../lib/yearReview.ts'
import { logError } from '../lib/frontendLog.ts'

/** 下载数量的展示顺序（与后端写入的 kind 一一对应）。 */
const DOWNLOAD_KINDS = [
  'instance',
  'mod',
  'resourcepack',
  'shaderpack',
  'datapack',
  'save',
  'screenshot',
] as const

export default function YearInReview() {
  const { t } = useI18n()
  const navigate = useNavigate()
  const { confirm, notify } = useMessageBox()
  const [loading, setLoading] = useState(true)
  const [failed, setFailed] = useState(false)
  const [review, setReview] = useState<YearReview | null>(null)

  const load = useCallback(async () => {
    setLoading(true)
    setFailed(false)
    try {
      setReview(aggregateYearReview(await getYearReview()))
    } catch (e) {
      logError('yearReview.load', e)
      setFailed(true)
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    void load()
  }, [load])

  async function handleClear() {
    if (!(await confirm(t('yearReview.clearConfirm')))) return
    try {
      await clearYearReviewData()
      notify(t('yearReview.cleared'), 'success')
      await load()
    } catch (e) {
      logError('yearReview.clear', e)
      setFailed(true)
    }
  }

  const duration = splitDuration(review?.totalDurationSec ?? 0)
  const hasData = !!review && (review.launchCount > 0 || review.totalDownloads > 0)
  const monthMax = Math.max(1, ...(review?.monthlySessions ?? []))

  return (
    <PageShell className="relative overflow-y-auto scroll-fade-mask p-8">
      <div className="mx-auto max-w-4xl space-y-6">
        <PageHeader
          title={t('yearReview.title')}
          subtitle={
            review
              ? `${t('yearReview.subtitle', { year: review.year })}${
                  review.collectedFrom
                    ? ` · ${t('yearReview.collectedFrom', { date: review.collectedFrom })}`
                    : ''
                }`
              : undefined
          }
          onBack={() => navigate('/')}
          actions={
            <Button variant="ghost" size="sm" onClick={handleClear}>
              <Trash2 className="mr-1 h-4 w-4" />
              {t('yearReview.clear')}
            </Button>
          }
        />

        <ContentTransition
          loading={loading}
          skeleton={
            <div className="grid gap-4 sm:grid-cols-2">
              {[2, 2, 4, 4].map((lines, i) => (
                <div
                  key={i}
                  className="glass-surface space-y-2 rounded-xl border bg-card p-5"
                >
                  <Skeleton className="mx-auto h-4 w-3/4" />
                  {Array.from({ length: lines }).map((_, j) => (
                    <Skeleton
                      key={j}
                      className={j === lines - 1 ? 'mx-auto h-3 w-1/2' : 'h-3 w-full'}
                    />
                  ))}
                </div>
              ))}
            </div>
          }
        >
          {failed ? (
            <div className="glass-surface rounded-xl border border-border/60 bg-card/70 p-8 text-center">
              <p className="text-sm text-muted-foreground">{t('yearReview.loadFailed')}</p>
              <Button className="mt-4" size="sm" onClick={() => void load()}>
                {t('yearReview.retry')}
              </Button>
            </div>
          ) : !hasData ? (
            <div className="glass-surface rounded-xl border border-border/60 bg-card/70 p-8 text-center">
              <p className="text-sm font-medium">{t('yearReview.noData')}</p>
              <p className="mt-2 text-xs text-muted-foreground">
                {t('yearReview.noDataDesc')}
              </p>
            </div>
          ) : (
            <div className="space-y-4">
              <div className="grid gap-4 sm:grid-cols-2">
                <div className="glass-surface rounded-xl border border-border/60 bg-card/70 p-5">
                  <p className="text-xs text-muted-foreground">{t('yearReview.playTime')}</p>
                  <p className="mt-1 text-2xl font-semibold tabular-nums">
                    {t('yearReview.hours', {
                      hours: duration.hours,
                      minutes: duration.minutes,
                    })}
                  </p>
                </div>
                <div className="glass-surface rounded-xl border border-border/60 bg-card/70 p-5">
                  <p className="text-xs text-muted-foreground">
                    {t('yearReview.launchCount')}
                  </p>
                  <p className="mt-1 text-2xl font-semibold tabular-nums">
                    {review.launchCount}
                  </p>
                  <p className="mt-1 text-xs text-muted-foreground">
                    {t('yearReview.exitNormal')} {review.exitKinds.normal ?? 0} ·{' '}
                    {t('yearReview.exitCrash')} {review.exitKinds.crash ?? 0} ·{' '}
                    {t('yearReview.exitKilled')} {review.exitKinds.killed ?? 0}
                  </p>
                </div>
              </div>

              <div className="grid gap-4 sm:grid-cols-3">
                {(
                  [
                    ['yearReview.topInstances', review.topInstances],
                    ['yearReview.topVersions', review.topVersions],
                    ['yearReview.topLoaders', review.topLoaders],
                  ] as const
                ).map(([titleKey, items]) => (
                  <div
                    key={titleKey}
                    className="glass-surface rounded-xl border border-border/60 bg-card/70 p-5"
                  >
                    <p className="mb-2 text-xs text-muted-foreground">{t(titleKey)}</p>
                    {items.length === 0 ? (
                      <p className="text-xs text-muted-foreground/60">—</p>
                    ) : (
                      <ul className="space-y-1">
                        {items.map((it) => (
                          <li
                            key={it.key}
                            className="flex items-center justify-between gap-2 text-sm"
                          >
                            <span className="truncate">{it.key}</span>
                            <span className="shrink-0 tabular-nums text-muted-foreground">
                              {it.count}
                            </span>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                ))}
              </div>

              <div className="glass-surface rounded-xl border border-border/60 bg-card/70 p-5">
                <p className="mb-3 text-xs text-muted-foreground">{t('yearReview.monthly')}</p>
                <div className="flex h-24 items-end gap-1">
                  {review.monthlySessions.map((n, i) => (
                    <div key={i} className="flex flex-1 flex-col items-center gap-1">
                      <div
                        className="w-full rounded-t bg-primary/60"
                        style={{ height: `${(n / monthMax) * 80}px` }}
                      />
                      <span className="text-[10px] text-muted-foreground">
                        {t(`yearReview.months.${i}`)}
                      </span>
                    </div>
                  ))}
                </div>
              </div>

              <div className="glass-surface rounded-xl border border-border/60 bg-card/70 p-5">
                <p className="mb-3 text-xs text-muted-foreground">
                  {t('yearReview.downloads')} · {review.totalDownloads}
                </p>
                <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
                  {DOWNLOAD_KINDS.map((kind) => (
                    <div key={kind}>
                      <p className="text-xs text-muted-foreground">
                        {t(`yearReview.kinds.${kind}`)}
                      </p>
                      <p className="text-lg font-semibold tabular-nums">
                        {review.downloadCounts[kind] ?? 0}
                      </p>
                    </div>
                  ))}
                </div>
                <p className="mt-3 text-[11px] leading-relaxed text-muted-foreground/70">
                  {t('yearReview.downloadsNote')}
                </p>
              </div>

              <div className="grid gap-4 sm:grid-cols-2">
                <div className="glass-surface rounded-xl border border-border/60 bg-card/70 p-5">
                  <p className="text-xs text-muted-foreground">
                    {t('yearReview.firstSession')}
                  </p>
                  <p className="mt-1 text-sm tabular-nums">
                    {review.firstSessionAt?.slice(0, 10) ?? '—'}
                  </p>
                </div>
                <div className="glass-surface rounded-xl border border-border/60 bg-card/70 p-5">
                  <p className="text-xs text-muted-foreground">
                    {t('yearReview.lastSession')}
                  </p>
                  <p className="mt-1 text-sm tabular-nums">
                    {review.lastSessionAt?.slice(0, 10) ?? '—'}
                  </p>
                </div>
              </div>
            </div>
          )}
        </ContentTransition>
      </div>
    </PageShell>
  )
}
