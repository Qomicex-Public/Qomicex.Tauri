// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 同步执行对话框：启动任务 → 轮询进度 → 冲突裁决 → 结果。
 *
 * 冲突处理是这里最重要的部分：后端在「两边都改过」时不会自作主张，而是返回
 * 冲突单位清单。用户必须逐项选择（或整体选择）才能继续 —— 选完立即以同一份
 * taskId 之外的新任务重跑一次，带上 `resolutions`。
 */
import { useCallback, useEffect, useRef, useState } from 'react'
import { TriangleAlert } from 'lucide-react'
import {
  Button,
  Dialog,
  DialogBody,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Select,
  SelectOption,
} from './ui'
import { useI18n } from '../i18n/index.tsx'
import { ApiError } from '../api/client.ts'
import {
  cancelSyncTask,
  getSyncTask,
  startSyncRun,
  type ResolutionChoice,
  type SyncConflict,
  type SyncResolution,
  type SyncTask,
} from '../api/sync.ts'

interface Props {
  open: boolean
  providerIds: string[]
  includeSaves: boolean
  onClose: () => void
}

/** 轮询间隔：与 `ExportModpackDialog` 一致，800ms 足够顺滑且不至于打爆后端。 */
const POLL_MS = 800

const TERMINAL: ReadonlySet<SyncTask['status']> = new Set([
  'completed',
  'conflict',
  'cancelled',
  'failed',
])

const STAGE_KEY: Record<string, string> = {
  index: 'settings.sync.stage.index',
  download: 'settings.sync.stage.download',
  unpack: 'settings.sync.stage.unpack',
  apply: 'settings.sync.stage.apply',
  pack: 'settings.sync.stage.pack',
  upload: 'settings.sync.stage.upload',
  commit: 'settings.sync.stage.commit',
}

export function SyncRunDialog({ open, providerIds, includeSaves, onClose }: Props) {
  const { t } = useI18n()
  const [task, setTask] = useState<SyncTask | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [starting, setStarting] = useState(false)
  const [resolutions, setResolutions] = useState<Record<string, ResolutionChoice>>({})
  const timerRef = useRef<number | null>(null)
  const cancelledRef = useRef(false)
  /** 会话标识：每次发起同步自增，用于丢弃旧响应。 */
  const sessionRef = useRef(0)

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current)
      timerRef.current = null
    }
  }, [])

  const poll = useCallback(
    (taskId: string, session: number) => {
      const tick = async () => {
        if (cancelledRef.current || session !== sessionRef.current) return
        try {
          const next = await getSyncTask(taskId)
          // 同上：过期会话的轮询结果一律丢弃。
          if (cancelledRef.current || session !== sessionRef.current) return
          setTask(next)
          if (TERMINAL.has(next.status)) {
            clearTimer()
            return
          }
          timerRef.current = window.setTimeout(() => void tick(), POLL_MS)
        } catch (e) {
          if (session !== sessionRef.current) return
          clearTimer()
          setError(
            e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : String(e),
          )
        }
      }
      void tick()
    },
    [clearTimer],
  )

  const run = useCallback(
    async (input?: { resolutions?: SyncResolution[] }) => {
      setStarting(true)
      setError(null)
      // 重新发起时清掉上一轮的冲突状态：否则在首个状态返回之前，
      // 界面仍显示旧冲突列表，用户会以为冲突没被处理。
      setTask(null)
      setResolutions({})
      cancelledRef.current = false
      const session = ++sessionRef.current
      try {
        const { taskIds } = await startSyncRun({
          providerIds,
          includeSaves,
          resolutions: input?.resolutions,
        })
        // 响应回来时会话可能已经变了（对话框被关闭又重新打开，或用户改了
        // 目标又点了一次同步）。旧响应不该写进新会话的状态。
        if (session !== sessionRef.current) return
        const first = taskIds[0]
        if (!first) {
          setError(t('settings.sync.run.noTask'))
          return
        }
        // 多目标时只跟踪第一个：后端按顺序逐个跑，前端逐轮展示会让人误以为卡住。
        poll(first, session)
      } catch (e) {
        if (session !== sessionRef.current) return
        setError(
          e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : String(e),
        )
      } finally {
        if (session === sessionRef.current) setStarting(false)
      }
    },
    [providerIds, includeSaves, poll, t],
  )

  useEffect(() => {
    if (!open) {
      cancelledRef.current = true
      clearTimer()
      setTask(null)
      setError(null)
      setResolutions({})
      return
    }
    void run()
    return () => {
      cancelledRef.current = true
      clearTimer()
    }
    // 打开时自动开跑一次；依赖只在 open/providerIds 变化时重建。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open])

  async function handleCancel() {
    if (task && !TERMINAL.has(task.status)) {
      try {
        await cancelSyncTask(task.taskId)
      } catch {
        // 取消失败不阻塞关闭：任务可能刚好结束。
      }
    }
    onClose()
  }

  /** 冲突裁决：所有条目都选了才能继续。 */
  /** 还没裁决的冲突单位。 */
  const undecided = (task?.conflicts ?? []).filter((c) => !resolutions[c.unit]).map((c) => c.unit)

  function applyResolutions() {
    // 不允许把「没选」当成某个默认值提交：那等于替用户做了决定，
    // 而这些都是「两边都改过」的单位，选错就是丢数据。
    if (undecided.length > 0) return
    const items: SyncResolution[] = (task?.conflicts ?? []).map((c: SyncConflict) => ({
      unit: c.unit,
      choice: resolutions[c.unit],
      // 带上用户此刻看到并确认的远端版本指纹；远端在此期间变了，
      // 后端会重新报冲突而不是套用这个决定。
      remoteSha256: c.remoteSha256 ?? '',
    }))
    void run({ resolutions: items })
  }

  function setAll(choice: ResolutionChoice) {
    const next: Record<string, ResolutionChoice> = {}
    for (const c of task?.conflicts ?? []) next[c.unit] = choice
    setResolutions(next)
  }

  const stageLabel = task ? t(STAGE_KEY[task.stage] ?? 'settings.sync.stage.working') : ''
  const running = task !== null && !TERMINAL.has(task.status)

  return (
    <Dialog open={open} onClose={() => void handleCancel()}>
      <DialogHeader>
        <DialogTitle>{t('settings.sync.run.title')}</DialogTitle>
      </DialogHeader>
      <DialogBody className="flex flex-col gap-4">
        {error && (
          <div className="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 p-3">
            <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0 text-destructive" />
            <p className="text-xs text-destructive">{error}</p>
          </div>
        )}

        {starting && (
          <p className="text-sm text-muted-foreground">{t('settings.sync.run.starting')}</p>
        )}

        {task && (
          <>
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between text-xs">
                <span className="text-muted-foreground">{stageLabel}</span>
                <span className="tabular-nums text-muted-foreground">
                  {Math.round(task.percent)}%
                </span>
              </div>
              <div className="h-2 w-full overflow-hidden rounded-full bg-muted">
                <div
                  className="h-full rounded-full bg-primary transition-[width] duration-300"
                  style={{ width: `${Math.max(0, Math.min(100, task.percent))}%` }}
                />
              </div>
              {task.currentFile && (
                <p className="truncate font-mono text-[11px] text-muted-foreground">
                  {task.currentFile}
                </p>
              )}
            </div>

            {task.status === 'completed' && (
              <p className="text-sm">
                {task.unchanged
                  ? t('settings.sync.run.unchanged')
                  : t('settings.sync.run.done', {
                      pushed: task.pushed ?? '-',
                      pulled: task.pulled ?? '-',
                    })}
              </p>
            )}

            {task.status === 'failed' && task.error && (
              <p className="text-xs text-destructive">{task.error}</p>
            )}

            {task.status === 'cancelled' && (
              <p className="text-sm text-muted-foreground">{t('settings.sync.run.cancelled')}</p>
            )}

            {(task.warnings?.length ?? 0) > 0 && (
              <ul className="flex flex-col gap-1 rounded-md border border-border/50 bg-muted/30 p-2">
                {task.warnings?.map((w) => (
                  <li key={w} className="text-[11px] text-muted-foreground">
                    {w}
                  </li>
                ))}
              </ul>
            )}

            {task.status === 'conflict' && (
              <div className="flex flex-col gap-2">
                <p className="text-sm text-amber-600 dark:text-amber-500">
                  {t('settings.sync.run.conflictIntro', { count: task.conflicts?.length ?? 0 })}
                </p>
                <div className="flex items-center gap-2">
                  <Button size="sm" variant="outline" onClick={() => setAll('local')}>
                    {t('settings.sync.run.allLocal')}
                  </Button>
                  <Button size="sm" variant="outline" onClick={() => setAll('remote')}>
                    {t('settings.sync.run.allRemote')}
                  </Button>
                </div>
                <div className="flex max-h-64 flex-col gap-2 overflow-y-auto">
                  {task.conflicts?.map((c) => (
                    <div
                      key={c.unit}
                      className="flex items-center justify-between gap-3 rounded-md border border-border/50 p-2"
                    >
                      <div className="min-w-0">
                        <p className="truncate font-mono text-xs">{c.unit}</p>
                        <p className="text-[11px] text-muted-foreground">
                          {c.kind === 'saves'
                            ? t('settings.sync.run.kindSaves')
                            : t('settings.sync.run.kindConfig')}
                        </p>
                      </div>
                      <Select
                        value={resolutions[c.unit] ?? ''}
                        onChange={(v) =>
                          setResolutions((prev) => ({ ...prev, [c.unit]: v as ResolutionChoice }))
                        }
                        placeholder={t('settings.sync.run.choose')}
                        className="w-40 shrink-0"
                      >
                        <SelectOption value="local">
                          {t('settings.sync.run.keepLocal')}
                        </SelectOption>
                        <SelectOption value="remote">
                          {t('settings.sync.run.useRemote')}
                        </SelectOption>
                        {c.kind === 'saves' && (
                          <SelectOption value="both">
                            {t('settings.sync.run.keepBoth')}
                          </SelectOption>
                        )}
                      </Select>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </>
        )}
      </DialogBody>
      <DialogFooter>
        {task?.status === 'conflict' ? (
          <>
            <Button variant="ghost" onClick={onClose}>
              {t('settings.sync.run.later')}
            </Button>
            <Button onClick={applyResolutions} disabled={starting || undecided.length > 0}>
              {undecided.length > 0
                ? t('settings.sync.run.chooseAll', { count: undecided.length })
                : t('settings.sync.run.applyAndSync')}
            </Button>
          </>
        ) : (
          <Button
            variant="ghost"
            onClick={() => void handleCancel()}
            disabled={starting && !running}
          >
            {running ? t('common.cancel') : t('common.close')}
          </Button>
        )}
      </DialogFooter>
    </Dialog>
  )
}
