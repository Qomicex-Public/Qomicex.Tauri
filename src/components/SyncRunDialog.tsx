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
  notifySyncPulled,
  startSyncRun,
  type ResolutionChoice,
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
  const [tasks, setTasks] = useState<SyncTask[]>([])
  const [error, setError] = useState<string | null>(null)
  const [starting, setStarting] = useState(false)
  const [resolutions, setResolutions] = useState<Record<string, ResolutionChoice>>({})
  const timerRef = useRef<number | null>(null)
  const cancelledRef = useRef(false)
  /** 会话标识：每次发起同步自增，用于丢弃旧响应。 */
  const sessionRef = useRef(0)
  /** 本会话启动的全部 taskId：取消时必须逐个取消，只取消第一个等于没取消。 */
  const taskIdsRef = useRef<string[]>([])
  /** 已经为哪些 taskId 触发过实例列表重拉，避免每轮轮询重复 emit。 */
  const pulledNotifiedRef = useRef<Set<string>>(new Set())

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current)
      timerRef.current = null
    }
  }, [])

  /**
   * 轮询**全部**目标任务。
   *
   * 后端一次性登记整批任务并全部置 Running，随后按顺序逐个执行。若只跟踪第一个，
   * 它完成时对话框即可关闭，而后面的目标还在写本机文件 —— 用户以为同步完了，
   * 实际没有；取消也只取消了第一个。
   */
  const poll = useCallback(
    (taskIds: string[], session: number) => {
      const tick = async () => {
        if (cancelledRef.current || session !== sessionRef.current) return
        try {
          const next = await Promise.all(taskIds.map((id) => getSyncTask(id)))
          // 同上：过期会话的轮询结果一律丢弃。
          if (cancelledRef.current || session !== sessionRef.current) return
          setTasks(next)
          // 拉取落地过远端内容（可能改写了 instances.json）：任务进入终态时
          // 让实例列表重拉一次，否则界面会一直显示同步前的旧列表。
          for (const t of next) {
            if (t.pulled && TERMINAL.has(t.status) && !pulledNotifiedRef.current.has(t.taskId)) {
              pulledNotifiedRef.current.add(t.taskId)
              notifySyncPulled()
            }
          }
          if (next.every((t) => TERMINAL.has(t.status))) {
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
      setTasks([])
      setResolutions({})
      cancelledRef.current = false
      pulledNotifiedRef.current = new Set()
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
        if (taskIds.length === 0) {
          setError(t('settings.sync.run.noTask'))
          return
        }
        taskIdsRef.current = taskIds
        poll(taskIds, session)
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
      setTasks([])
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

  /** 取消**全部**未终态任务：只取消第一个会留下仍在写盘的其余目标。 */
  async function handleCancel() {
    const pending = tasks.filter((t) => !TERMINAL.has(t.status))
    for (const p of pending) {
      try {
        await cancelSyncTask(p.taskId)
      } catch {
        // 取消失败不阻塞关闭：任务可能刚好结束。
      }
    }
    onClose()
  }

  /** 冲突单位（跨全部目标），带上来源 taskId：同一单位可能在多个目标上同时冲突。 */
  const conflicts = tasks.flatMap((t) =>
    (t.conflicts ?? []).map((c) => ({ ...c, taskId: t.taskId })),
  )
  const undecided = conflicts.filter((c) => !resolutions[c.unit]).map((c) => c.unit)
  /** 只要有一项能采用云端，「全部用云端」就可用（只推模式下全部不可用）。 */
  const anyCanAdoptRemote = conflicts.some((c) => c.canAdoptRemote !== false)

  function applyResolutions() {
    // 不允许把「没选」当成某个默认值提交：那等于替用户做了决定，
    // 而这些都是「两边都改过」的单位，选错就是丢数据。
    if (undecided.length > 0) return
    const items: SyncResolution[] = conflicts.map((c) => ({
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
    for (const c of conflicts) {
      // 只推模式下「采用云端」不可执行：不能替用户把它选上，否则提交必被后端拒绝。
      if (choice !== 'local' && c.canAdoptRemote === false) continue
      next[c.unit] = choice
    }
    setResolutions(next)
  }

  /** 进度条展示当前仍在跑的那个任务（都跑完了就展示最后一个）。 */
  const active = tasks.find((t) => !TERMINAL.has(t.status)) ?? tasks[tasks.length - 1] ?? null
  const stageLabel = active ? t(STAGE_KEY[active.stage] ?? 'settings.sync.stage.working') : ''
  const running = tasks.some((t) => !TERMINAL.has(t.status))
  const failed = tasks.filter((t) => t.status === 'failed')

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

        {active && (
          <>
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between text-xs">
                <span className="text-muted-foreground">{stageLabel}</span>
                <span className="tabular-nums text-muted-foreground">
                  {Math.round(active.percent)}%
                </span>
              </div>
              <div className="h-2 w-full overflow-hidden rounded-full bg-muted">
                <div
                  className="h-full rounded-full bg-primary transition-[width] duration-300"
                  style={{ width: `${Math.max(0, Math.min(100, active.percent))}%` }}
                />
              </div>
              {active.currentFile && (
                <p className="truncate font-mono text-[11px] text-muted-foreground">
                  {active.currentFile}
                </p>
              )}
            </div>

            {/* 多目标时逐个列结果：只看第一个会让人以为其余目标也成功了。 */}
            {tasks.length > 1 && (
              <ul className="flex flex-col gap-1 rounded-md border border-border/50 bg-muted/30 p-2">
                {tasks.map((item) => (
                  <li key={item.taskId} className="flex items-center gap-2 text-[11px]">
                    <span className="truncate font-mono text-muted-foreground">
                      {item.providerId}
                    </span>
                    <span className="shrink-0 text-muted-foreground">
                      {item.status === 'completed'
                        ? item.unchanged
                          ? t('settings.sync.run.unchanged')
                          : t('settings.sync.run.done', {
                              pushed: item.pushed ?? '-',
                              pulled: item.pulled ?? '-',
                            })
                        : item.status === 'failed'
                          ? (item.error ?? t('settings.sync.run.failed'))
                          : item.status === 'cancelled'
                            ? t('settings.sync.run.cancelled')
                            : t(STAGE_KEY[item.stage] ?? 'settings.sync.stage.working')}
                    </span>
                  </li>
                ))}
              </ul>
            )}

            {tasks.length === 1 && active.status === 'completed' && (
              <p className="text-sm">
                {active.unchanged
                  ? t('settings.sync.run.unchanged')
                  : t('settings.sync.run.done', {
                      pushed: active.pushed ?? '-',
                      pulled: active.pulled ?? '-',
                    })}
              </p>
            )}

            {failed.map((item) => (
              <p key={item.taskId} className="text-xs text-destructive">
                {item.error}
              </p>
            ))}

            {active.status === 'cancelled' && (
              <p className="text-sm text-muted-foreground">{t('settings.sync.run.cancelled')}</p>
            )}

            {(active.warnings?.length ?? 0) > 0 && (
              <ul className="flex flex-col gap-1 rounded-md border border-border/50 bg-muted/30 p-2">
                {active.warnings?.map((w) => (
                  <li key={w} className="text-[11px] text-muted-foreground">
                    {w}
                  </li>
                ))}
              </ul>
            )}

            {conflicts.length > 0 && (
              <div className="flex flex-col gap-2">
                <p className="text-sm text-amber-600 dark:text-amber-500">
                  {t('settings.sync.run.conflictIntro', { count: conflicts.length })}
                </p>
                <div className="flex items-center gap-2">
                  <Button size="sm" variant="outline" onClick={() => setAll('local')}>
                    {t('settings.sync.run.allLocal')}
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => setAll('remote')}
                    disabled={!anyCanAdoptRemote}
                  >
                    {t('settings.sync.run.allRemote')}
                  </Button>
                </div>
                <div className="flex max-h-64 flex-col gap-2 overflow-y-auto">
                  {conflicts.map((c) => (
                    <div
                      key={`${c.taskId}:${c.unit}`}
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
                        {/* 仅上传模式做不到「采用云端」：后端没有拉取阶段，选了会被
                            拒绝并回到冲突清单。直接禁用，省得用户选完才发现。 */}
                        {c.canAdoptRemote !== false && (
                          <SelectOption value="remote">
                            {t('settings.sync.run.useRemote')}
                          </SelectOption>
                        )}
                        {c.kind === 'saves' && c.canAdoptRemote !== false && (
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
        {conflicts.length > 0 ? (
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
          // 关闭按钮**不**在启动中禁用：提交冲突裁决后的重跑期间 `tasks` 是空的
          // （`run()` 先清空上一轮），`running` 假、`starting` 真，早先的
          // `starting && !running` 会把按钮锁死，用户无法中止已提交的重跑。
          <Button variant="ghost" onClick={() => void handleCancel()}>
            {running ? t('common.cancel') : t('common.close')}
          </Button>
        )}
      </DialogFooter>
    </Dialog>
  )
}
