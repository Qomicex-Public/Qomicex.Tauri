// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useCallback } from 'react'
import Markdown from 'react-markdown'
import { openUrl } from '@tauri-apps/plugin-opener'
import type { UpdatePlan } from '../api/update.ts'
import { Dialog, DialogHeader, DialogTitle, DialogBody, DialogFooter, Tooltip } from './ui'
import { Button } from './ui'
import { ArrowLeftRight, ArrowUp, CheckCircle2, Download, Eraser, ExternalLink, RotateCw, Sparkles, TriangleAlert } from 'lucide-react'
import { useI18n } from '../i18n/index.tsx'
import { REPOSITORY_URL } from '../constants/credits.ts'
import { useUpdaterStore } from '../stores/updaterStore.ts'
import { APP_INFO } from '../constants/credits.ts'
import { channelLabelKey } from '../lib/updateChannel.ts'
import UpdateChangelog from './UpdateChangelog.tsx'
import { useUpdateChangelog } from '../hooks/useUpdateChangelog.ts'
import { pickSpanningEntries } from '../lib/updateHistory.ts'

interface Props {
  open: boolean
  plan: UpdatePlan | null
  required?: boolean
  onClose: () => void
}

export default function UpdateDialog({ open, plan, required = false, onClose }: Props) {
  const { t } = useI18n()
  const { phase, progress, error } = useUpdaterStore()
  const start = useUpdaterStore((s) => s.start)
  const reset = useUpdaterStore((s) => s.reset)

  // 跨版本更新内容（issue #357）。必须在这里调用——下面 `if (!plan) return null`
  // 之后就是条件调用，会触发 rules-of-hooks。
  const history = useUpdateChangelog({
    enabled: open && !!plan?.version,
    current: APP_INFO.version,
    target: plan?.version,
    channel: plan?.channel,
  })
  const spanningEntries = pickSpanningEntries(history, plan?.version)

  const handleUpdate = useCallback(() => {
    if (!plan) return
    void start(plan)
  }, [plan, start])

  if (!plan) return null

  const downloading = phase === 'starting' || phase === 'downloading'
  const done = phase === 'installing'
  // 下载/安装进行中禁止关闭：对话框只是视图，后台任务仍在跑，
  // 关闭会让用户失去进度可见性且无法取消（backdrop/Esc/关闭按钮三条路径都要禁）。
  const locked = required || downloading || done
  const versionTag = `v${plan.version?.replace(/^v/, '') ?? ''}`
  const releaseUrl = `${REPOSITORY_URL}/releases/tag/${versionTag}`
  // 通道名走本地化标签（测试版/稳定版/开发版），与设置页「关于」徽章同口径；
  // 后端给了认不出的 channel 时回落原始字符串，不猜。
  const channelKey = channelLabelKey(plan.channel)
  const channelLabel = channelKey ? t(channelKey) : (plan.channel ?? '')

  return (
    <Dialog open={open} onClose={locked ? () => {} : onClose} closeOnBackdrop={!locked} closeOnEsc={!locked}>
      {/* Header 高度拉平：61px = py-4(32px) + 关闭按钮 28px + 1px 边框；两种状态不再抽搐 */}
      <DialogHeader onClose={locked ? undefined : onClose} className="min-h-[3.8125rem]">
        <DialogTitle className="flex min-w-0 items-center gap-2">
          {required ? (
            <TriangleAlert className="h-4 w-4 shrink-0 text-amber-400" />
          ) : plan.channelSwitch ? (
            <ArrowLeftRight className="h-4 w-4 shrink-0 text-muted-foreground" />
          ) : (
            <ArrowUp className="h-4 w-4 shrink-0 text-muted-foreground" />
          )}
          {/* min-w-0 + [overflow-wrap:anywhere]：共享 DialogHeader 的 flex-1
              wrapper 带 min-width:auto，truncate 的 nowrap 会被 min-content
              顶爆导致 Close 按钮被挤出。overflow-wrap:anywhere 与 break-all
              一样参与 min-content 计算（塌缩到单字符），但优先在词边界断行，
              只在别无断点时才词中截断；leading-snug 兜底换行后的行距 */}
          <span className="min-w-0 leading-snug [overflow-wrap:anywhere]">
            {plan.channelSwitch
              ? t('dialogs.update.channelSwitchTitle', { channel: channelLabel })
              : t('dialogs.update.foundNew', { version: plan.version ?? '' })}
          </span>
        </DialogTitle>
      </DialogHeader>
      <DialogBody className="space-y-3">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
          <span className="flex min-w-0 items-center gap-2">
            <span className="shrink-0">{APP_INFO.version}</span>
            <span aria-hidden="true" className="shrink-0">
              →
            </span>
            <span className="min-w-0 break-words font-medium text-foreground">{plan.version ?? ''}</span>
          </span>
          <button
            onClick={() => openUrl(releaseUrl).catch(() => window.open(releaseUrl, '_blank'))}
            className="ml-auto inline-flex items-center gap-1 text-primary hover:underline"
          >
            <ExternalLink className="h-2.5 w-2.5" />
            {t('dialogs.update.viewRelease')}
          </button>
        </div>

        {plan.channelSwitch && (
          <div className="flex items-center gap-2 rounded-lg border border-border bg-muted/50 px-3 py-2 text-xs text-muted-foreground">
            <ArrowLeftRight className="h-3.5 w-3.5 shrink-0" />
            {t('dialogs.update.channelSwitchNotice', { channel: channelLabel })}
          </div>
        )}

        {required && (
          <div className="flex items-center gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-500">
            <TriangleAlert className="h-3.5 w-3.5 shrink-0" />
            {t('dialogs.update.requiredNotice')}
          </div>
        )}

        {/* 跨版本更新内容（issue #357）。spanningEntries 为 null 时（上游端点未部署 /
            本次只跨一个版本 / 目标版本不在历史里）自动退回下面的单块 changelog
            渲染，因此这里不需要额外的 loading 态——打开弹窗的瞬间看到的就是
            接入前的界面。判据见 hooks/useUpdateChangelog 的 pickSpanningEntries。 */}
        {spanningEntries && (
          <div className="space-y-1">
            <div className="flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
              <Sparkles className="h-3 w-3" />
              {t('dialogs.update.historyTitle')}
            </div>
            <UpdateChangelog
              entries={spanningEntries}
              latestVersion={plan.version}
              hasOlderVersions={history.truncated}
            />
          </div>
        )}

        {!spanningEntries && (
          <div className="max-h-56 overflow-y-auto [scrollbar-gutter:stable] break-words rounded-lg bg-background/50 p-3 text-sm leading-relaxed text-muted-foreground prose prose-sm dark:prose-invert max-w-none">
            <Markdown>{plan.changelog || t('dialogs.update.noNotes')}</Markdown>
          </div>
        )}

        {downloading && (
          <div className="flex items-center gap-3">
            <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-muted">
              <div
                className="h-full w-full origin-left rounded-full bg-primary transition-transform duration-300"
                style={{ transform: `scaleX(${progress / 100})` }}
              />
            </div>
            <span className="w-14 shrink-0 text-right text-xs tabular-nums text-muted-foreground">
              {progress.toFixed(2)}%
            </span>
          </div>
        )}

        {phase === 'error' && error && (
          <Tooltip content={error}>
            <span className="block break-words text-xs text-destructive">
              {t('dialogs.update.downloadFailed')}：{error}
            </span>
          </Tooltip>
        )}
      </DialogBody>
      {/* Footer 高度拉平：65px = py-4(32px) + sm 按钮 32px + 1px 边框；两种形态不再改变高度 */}
      <DialogFooter className="min-h-[4.0625rem] flex-wrap gap-2">
        {phase === 'error' && (
          <span className="text-xs text-destructive">{t('dialogs.update.downloadFailed')}</span>
        )}
        {done && (
          <span className="flex items-center gap-1 text-xs text-primary">
            <CheckCircle2 className="h-3 w-3" />
            {t('dialogs.update.installing')}
          </span>
        )}
        {downloading && (
          <div className="flex items-center gap-2 text-xs text-muted-foreground">
            <RotateCw className="h-3 w-3 animate-spin" />
            <span>{t('dialogs.update.downloadingAction')}</span>
          </div>
        )}
        {/* phase === 'ready' = 自动模式已把包下好、正等着安装（Toast 同时也在显示，
            例如用户点设置页的「发现新版本」提示打开了本对话框）。这里必须给出按钮：
            否则弹窗会呈现一个没有主操作的空壳，用户只能关掉它。两个按钮都合法——
            「立即更新」经 store.start 收敛到已下载的那个包，不会重复下载。 */}
        {(phase === 'idle' || phase === 'ready') && !required && (
          <Button variant="outline" size="sm" onClick={onClose}>{t('dialogs.update.later')}</Button>
        )}
        {phase === 'error' && (
          <Button variant="outline" size="sm" onClick={reset}>
            <Eraser className="mr-1 h-3 w-3" />
            {t('dialogs.update.retry')}
          </Button>
        )}
        {(phase === 'idle' || phase === 'error' || phase === 'ready') && (
          <Button size="sm" onClick={handleUpdate}>
            <Download className="mr-1 h-3 w-3" />
            {phase === 'ready' ? t('dialogs.updateReady.installNow') : t('dialogs.update.updateNow')}
          </Button>
        )}
      </DialogFooter>
    </Dialog>
  )
}
