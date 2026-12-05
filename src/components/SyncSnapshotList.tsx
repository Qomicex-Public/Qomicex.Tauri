// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 某个同步目标的历史快照列表。
 *
 * 只做「看 + 恢复」。恢复走 `POST /sync/restore`，后端会先备份本机再落地，
 * 失败自动回滚；这里只负责二次确认与结果提示。
 */
import { useCallback, useEffect, useRef, useState } from 'react'
import { History as HistoryData, RotateCw as RotateCwData } from 'lucide'
import { Button, Skeleton, Tooltip, useMessageBox } from './ui'
import { MorphActionIcon } from './MorphActionIcon.tsx'
import { useI18n } from '../i18n/index.tsx'
import { ApiError } from '../api/client.ts'
import { listSnapshots, restoreSnapshot, type SyncSnapshot } from '../api/sync.ts'
import { useInstancesStore } from '../stores/instancesStore.ts'

interface Props {
  providerId: string
  providerName: string
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const units = ['KB', 'MB', 'GB']
  let value = bytes / 1024
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit += 1
  }
  return `${value.toFixed(1)} ${units[unit]}`
}

function formatTime(iso: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  return d.toLocaleString()
}

export function SyncSnapshotList({ providerId, providerName }: Props) {
  const { t } = useI18n()
  const { confirm, notify } = useMessageBox()
  const [snapshots, setSnapshots] = useState<SyncSnapshot[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [loading, setLoading] = useState(false)
  const [restoring, setRestoring] = useState<string | null>(null)
  /** 当前列表属于哪个目标；切换目标期间用它丢弃旧目标的响应。 */
  const loadedForRef = useRef<string | null>(null)
  const requestRef = useRef(0)

  const refresh = useCallback(async () => {
    const seq = ++requestRef.current
    setLoading(true)
    setError(null)
    try {
      const res = await listSnapshots(providerId)
      // 快速切换目标时，先前那次请求可能后到；写进 state 会让用户看到
      // A 的快照却以为是 B 的（还可能对 B 点「恢复」）。
      if (seq !== requestRef.current) return
      setSnapshots(res.snapshots)
      loadedForRef.current = providerId
    } catch (e) {
      if (seq !== requestRef.current) return
      setSnapshots(null)
      setError(
        e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : String(e),
      )
    } finally {
      if (seq === requestRef.current) setLoading(false)
    }
  }, [providerId])

  useEffect(() => {
    // 切目标时先清空：否则新目标的数据到位前会短暂显示上一个目标的快照。
    setSnapshots(null)
    loadedForRef.current = null
    void refresh()
  }, [refresh])

  async function handleRestore(snapshot: SyncSnapshot) {
    const ok = await confirm(
      t('settings.sync.snapshots.restoreConfirm', { time: formatTime(snapshot.createdAt) }),
      t('settings.sync.snapshots.restoreTitle'),
    )
    if (!ok) return
    setRestoring(snapshot.id)
    try {
      const res = await restoreSnapshot({ providerId, snapshotId: snapshot.id })
      // 恢复会改写 instances.json / 实例配置，界面必须跟上。
      // 但提示与刷新是两件事：刷新失败不该让用户以为恢复也失败。
      notify(
        res.warnings.length > 0
          ? t('settings.sync.snapshots.restoreDoneWithWarnings', { count: res.restored.length })
          : t('settings.sync.snapshots.restoreDone', { count: res.restored.length }),
        res.warnings.length > 0 ? 'info' : 'success',
      )
      // `force`：必须拿到恢复**之后**的列表，不能复用恢复前发出的那次请求。
      //
      // `refresh` 内部把请求异常吞掉并置 `status: 'error'`，**不会 reject**，
      // 所以不能用 try/catch 判断成败 —— 只能读状态。
      await useInstancesStore.getState().refresh({ force: true })
      if (useInstancesStore.getState().status === 'error') {
        notify(t('settings.sync.snapshots.refreshListFailed'), 'error')
      }
    } catch (e) {
      notify(
        e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : String(e),
        'error',
      )
    } finally {
      setRestoring(null)
    }
  }

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between">
        <span className="text-xs font-medium text-muted-foreground">
          {t('settings.sync.snapshots.title', { name: providerName })}
        </span>{' '}
        <Tooltip content={t('settings.sync.snapshots.refresh')}>
          <Button
            variant="ghost"
            size="icon"
            className="h-7 w-7"
            onClick={() => void refresh()}
            disabled={loading}
          >
            <MorphActionIcon
              active={loading}
              busy={RotateCwData}
              rest={HistoryData}
              className="h-3.5 w-3.5"
            />
          </Button>
        </Tooltip>
      </div>

      {loading && snapshots === null && <Skeleton className="h-16 w-full" />}

      {error && <p className="text-xs text-destructive">{error}</p>}

      {snapshots?.length === 0 && (
        <p className="text-xs text-muted-foreground">{t('settings.sync.snapshots.empty')}</p>
      )}

      {snapshots && snapshots.length > 0 && (
        <ul className="flex flex-col gap-1.5">
          {snapshots.map((s) => (
            <li
              key={s.id}
              className="flex items-center justify-between gap-3 rounded-md border border-border/50 px-2.5 py-2"
            >
              <div className="min-w-0">
                <p className="truncate text-xs">{formatTime(s.createdAt)}</p>
                <p className="text-[11px] text-muted-foreground">
                  {formatBytes(s.size)} ·{' '}
                  {t('settings.sync.snapshots.entries', { count: s.entryCount })}
                  {s.includeSaves && ` · ${t('settings.sync.snapshots.withSaves')}`}
                  {s.auto && ` · ${t('settings.sync.snapshots.auto')}`}
                </p>
              </div>
              <Button
                size="sm"
                variant="outline"
                className="shrink-0"
                disabled={restoring !== null}
                onClick={() => void handleRestore(s)}
              >
                {t('settings.sync.snapshots.restore')}
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
