// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { createElement, useCallback, useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getRunningInstances } from '../api/instance.ts'
import { getTasks, removeTask } from '../stores/downloadStore.ts'
import { useRunningStore } from '../stores/runningStore.ts'
import { getSettings, isSettingsLoaded, saveSettings } from '../api/settings.ts'
import { Dialog, DialogBody, DialogFooter, DialogHeader, DialogTitle, Button, Checkbox, useMessageBox } from '../components/ui'
import { useI18n } from '../i18n/index.tsx'
import { CloseGuardContext } from './closeGuardContext.ts'
import { broadcastPluginLifecycle } from '../plugins/sandbox.ts'

// 一次退出流程中 launcher-exit 只广播一次：插件 onLauncherExit 回调重复执行有副作用。
let exitBroadcasted = false
function broadcastExitOnce() {
  if (exitBroadcasted) return
  exitBroadcasted = true
  broadcastPluginLifecycle('launcher-exit')
}

function hasActiveTasks() {
  return getTasks().some(t =>
    t.status === 'queued' || t.status === 'downloading' || t.status === 'paused'
  )
}

function clearActiveTasks() {
  for (const t of getTasks()) {
    if (t.status === 'queued' || t.status === 'downloading' || t.status === 'paused')
      removeTask(t.id)
  }
}

/** 运行中实例以「前端缓存 ∪ 后端 tracker」为准：恢复窗口后前端 store 可能是空的。
 * 查询失败时按「有运行实例」保守处理，不能跳过游戏退出确认。 */
async function hasRunningInstances(): Promise<boolean> {
  if (useRunningStore.getState().instances.length > 0) return true
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      return (await getRunningInstances()).length > 0
    } catch {
      if (attempt === 0) await new Promise(r => setTimeout(r, 300))
    }
  }
  return true
}

// 挂载补取到但 effect 已卸载/忙碌时暂存，由下一次挂载消费（Rust 侧标志已被 take 清除）。
let pendingMainClose = false
let pendingTrayQuit = false

export default function useCloseGuard() {
  const { confirm } = useMessageBox()
  const { t, lang } = useI18n()
  const exitWithGameRunningRef = useRef('')
  exitWithGameRunningRef.current = t('common.exitWithGameRunningConfirm')
  const exitWithGameRunningTitleRef = useRef('')
  exitWithGameRunningTitleRef.current = t('common.exitWithGameRunningTitle')
  const exitWhileDownloadingRef = useRef('')
  exitWhileDownloadingRef.current = t('common.exitWhileDownloadingConfirm')
  const exitWhileDownloadingTitleRef = useRef('')
  exitWhileDownloadingTitleRef.current = t('common.exitWhileDownloadingTitle')
  const [open, setOpen] = useState(false)
  const openRef = useRef(false)
  openRef.current = open
  const busyRef = useRef(false)
  const [remember, setRemember] = useState(false)

  const persistChoice = useCallback(async (choice: 'tray' | 'exit') => {
    // 设置还没加载成功时缓存是 DEFAULT_SETTINGS，整包 PUT 会冲掉用户已有设置。
    if (!isSettingsLoaded()) return
    try {
      await saveSettings({ ...getSettings(), closeAction: choice }, { throwOnError: true })
    } catch (e) {
      console.error('[close] persist closeAction failed', e)
    }
  }, [])

  // 最小化到托盘：不广播 launcher-exit、不删任务、不杀后端。
  const doTray = useCallback(async () => {
    try {
      await invoke('enter_lightweight_mode')
    } catch (e) {
      console.error('[close] enter lightweight failed', e)
    }
  }, [])

  // 退出启动器：游戏运行中警告 + 下载任务进行中警告 + launcher-exit 广播，再退出。
  const doExit = useCallback(async () => {
    if (await hasRunningInstances()) {
      const ok = await confirm(exitWithGameRunningRef.current, exitWithGameRunningTitleRef.current)
      if (!ok) return
    }
    if (hasActiveTasks()) {
      const ok = await confirm(
        exitWhileDownloadingRef.current,
        exitWhileDownloadingTitleRef.current,
      )
      if (!ok) return
      clearActiveTasks()
    }
    broadcastExitOnce()
    try {
      await invoke('exit_launcher')
    } catch {
      // 非 Tauri 环境回退
      try {
        const { getCurrentWindow } = await import('@tauri-apps/api/window')
        await getCurrentWindow().close()
      } catch {
        window.close()
      }
    }
  }, [confirm])

  const flushPendingRef = useRef<(() => void) | null>(null)

  const closeDialog = useCallback(() => {
    setOpen(false)
    openRef.current = false
    // 取消关闭选择后，处理等待中的关闭/托盘退出请求（不留给 effect 重跑）。
    queueMicrotask(() => flushPendingRef.current?.())
  }, [])

  /** 标题栏关闭按钮/系统关闭入口：按设置直接执行或弹三选一。 */
  const closeWithGuard = useCallback(async () => {
    if (openRef.current || busyRef.current) return
    const action = getSettings().closeAction ?? 'ask'
    if (action === 'tray') {
      busyRef.current = true
      try { await doTray() } finally {
        busyRef.current = false
        flushPendingRef.current?.()
      }
      return
    }
    if (action === 'exit') {
      busyRef.current = true
      try { await doExit() } finally {
        busyRef.current = false
        flushPendingRef.current?.()
      }
      return
    }
    openRef.current = true
    setRemember(false)
    setOpen(true)
  }, [doTray, doExit])

  /** 当前交互结束且空闲时处理等待中的关闭/托盘退出请求（已合并的已在处理开始时清除）。 */
  const flushPending = useCallback(() => {
    if (busyRef.current || openRef.current) return
    if (pendingMainClose) {
      pendingMainClose = false
      void closeWithGuard()
      return
    }
    if (pendingTrayQuit) {
      pendingTrayQuit = false
      busyRef.current = true
      void doExit().finally(() => {
        busyRef.current = false
        flushPending()
      })
    }
  }, [closeWithGuard, doExit])
  flushPendingRef.current = flushPending

  /** 系统关闭事件（Alt+F4 / 任务栏关闭）由 Rust 拦截并 emit main-close-requested；
   * 监听器就绪前到达的请求 Rust 侧有标志位，挂载后取走。 */
  useEffect(() => {
    let unlisten: (() => void) | undefined
    let mounted = true
    ;(async () => {
      try {
        unlisten = await listen('main-close-requested', () => {
          if (!mounted) return
          // 实时事件与挂载补取共用同一标志：消费时清除，避免恢复窗口后重放旧请求。
          void invoke('take_main_close_request').catch(() => {})
          if (busyRef.current || openRef.current) {
            pendingMainClose = true
            return
          }
          void closeWithGuard()
        })
        const pending = (await invoke<boolean>('take_main_close_request').catch(() => false)) || pendingMainClose
        pendingMainClose = false
        if (pending) {
          if (mounted && !openRef.current && !busyRef.current) void closeWithGuard()
          else pendingMainClose = true
        }
      } catch {
        // 非 Tauri 环境忽略
      }
    })()

    const onBeforeUnload = (e: BeforeUnloadEvent) => {
      if (hasActiveTasks()) {
        e.preventDefault()
        e.returnValue = ''
      }
    }
    window.addEventListener('beforeunload', onBeforeUnload)
    return () => {
      mounted = false
      unlisten?.()
      window.removeEventListener('beforeunload', onBeforeUnload)
    }
  }, [closeWithGuard, lang])

  // 托盘「退出」：同一套确认与广播（轻量模式下重建窗口时请求会保留到前端挂载）。
  useEffect(() => {
    let unlisten: (() => void) | undefined
    let mounted = true
    ;(async () => {
      try {
        unlisten = await listen('tray-quit-requested', () => {
          if (!mounted) return
          // 消费标志，避免下一次窗口恢复重放退出请求。
          void invoke('take_tray_quit_request').catch(() => {})
          if (busyRef.current) {
            pendingTrayQuit = true
            return
          }
          busyRef.current = true
          void doExit().finally(() => {
            busyRef.current = false
            flushPending()
          })
        })
        const pending = (await invoke<boolean>('take_tray_quit_request').catch(() => false)) || pendingTrayQuit
        pendingTrayQuit = false
        if (pending) {
          if (mounted && !busyRef.current) {
            busyRef.current = true
            void doExit().finally(() => {
              busyRef.current = false
              flushPending()
            })
          } else {
            pendingTrayQuit = true
          }
        }
      } catch {
        // 非 Tauri 环境忽略
      }
    })()
    return () => {
      mounted = false
      unlisten?.()
    }
  }, [doExit, flushPending])

  const onPickTray = useCallback(async () => {
    if (busyRef.current) return
    busyRef.current = true
    closeDialog()
    try {
      if (remember) await persistChoice('tray')
      await doTray()
    } finally {
      busyRef.current = false
      flushPending()
    }
  }, [closeDialog, remember, persistChoice, doTray, flushPending])

  const onPickExit = useCallback(async () => {
    if (busyRef.current) return
    busyRef.current = true
    closeDialog()
    try {
      if (remember) await persistChoice('exit')
      await doExit()
    } finally {
      busyRef.current = false
      flushPending()
    }
  }, [closeDialog, remember, persistChoice, doExit, flushPending])

  const dialog = createElement(
    Dialog,
    {
      open,
      onClose: closeDialog,
      closeOnBackdrop: true,
      closeOnEsc: true,
      children: null,
      overlayClassName: 'z-[10000]',
      ariaLabel: t('common.closeDialogTitle'),
    },
    createElement(DialogHeader, {
      onClose: closeDialog,
      children: createElement(DialogTitle, null, t('common.closeDialogTitle')),
    }),
    createElement(
      DialogBody,
      { className: 'space-y-4' },
      createElement('p', { className: 'text-sm text-muted-foreground' }, t('common.closeDialogMessage')),
      createElement(
        'label',
        { className: 'flex items-center gap-2 text-sm' },
        createElement(Checkbox, {
          checked: remember,
          onCheckedChange: (c: boolean | 'indeterminate') => setRemember(c === true),
        }),
        t('common.rememberCloseChoice'),
      ),
    ),
    createElement(
      DialogFooter,
      null,
      createElement(Button, { variant: 'ghost', onClick: closeDialog }, t('common.cancel')),
      createElement(Button, { variant: 'outline', onClick: () => void onPickTray() }, t('common.closeToTray')),
      createElement(Button, { variant: 'destructive', onClick: () => void onPickExit() }, t('common.exitLauncher')),
    ),
  )

  return { closeWithGuard, dialog, Provider: CloseGuardContext.Provider }
}
