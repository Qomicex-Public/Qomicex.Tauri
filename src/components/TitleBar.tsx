// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { getCurrentWindow } from '@tauri-apps/api/window'
import { useEffect, useState } from 'react'
import { MorphIcon } from 'morphicons/react'
import { Sparkles } from 'lucide-react'
import { useSafeClose } from '../hooks/closeGuardContext.ts'
import { useAnniversaryStatus } from '../hooks/useAnniversaryStatus.ts'
import { useI18n } from '../i18n/index.tsx'
import { SlotHost } from './SlotHost.tsx'

// 浏览器调试模式（pnpm dev 直开、无 Tauri runtime）：顶层 getCurrentWindow 会
// 抛错导致整树白屏，这里降级为 null——窗口控制按钮不渲染（TitleBar 仅剩槽位），
// 其余功能不受影响。
const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
const win = isTauri ? getCurrentWindow() : null

const MAXIMIZE_ICON = 'M4.5 4.5h15v15h-15z'
const RESTORE_ICON = 'M9.5 9.5h10v10h-10zM4.5 4.5h10v10h-10z'

function MinIcon() {
  return (
    <svg width="12" height="12" viewBox="0 0 12 12">
      <rect x="1.5" y="5.5" width="9" height="1" fill="currentColor" />
    </svg>
  )
}

function CloseIcon() {
  return (
    <svg width="12" height="12" viewBox="0 0 12 12">
      <path d="M2 2l8 8M10 2l-8 8" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
    </svg>
  )
}

export function TitleBar() {
  const [maximized, setMaximized] = useState(false)
  const safeClose = useSafeClose()
  const { t } = useI18n()
  const { festivalId, decorationsEnabled } = useAnniversaryStatus()

  useEffect(() => {
    if (!win) return
    win.onResized(() => { win.isMaximized().then(setMaximized) })
    win.isMaximized().then(setMaximized)
  }, [])

  return (
    <div data-qomicex-drag-region className="flex h-9 shrink-0 touch-none select-none items-center justify-between bg-background/50 backdrop-blur-sm">
      {/* 节日徽标：纯装饰，占左侧不干扰窗口控制按钮；跟随 festivalEffects 开关。 */}
      <div className="flex h-full items-center pl-3">
        {decorationsEnabled && festivalId && (
          <span
            aria-hidden="true"
            className="flex items-center gap-1 rounded-full border border-primary/30 bg-primary/10 px-2 py-0.5"
          >
            <Sparkles className="h-3 w-3 text-primary" />
            <span className="text-[11px] font-medium tracking-wide text-primary">
              {t(`festival.names.${festivalId}`)}
            </span>
          </span>
        )}
      </div>
      <div className="flex h-full items-center">
      {/* header:right 插件槽（dashboard widgets 等）整槽禁拖，内部交互自理；
          SlotHost 不透传额外属性，故外包一层挂 data-qomicex-drag-region={false} */}
      <div data-qomicex-drag-region={false} className="flex h-full items-center">
        <SlotHost slotId="header:right" className="flex h-full items-center" trailingSeparator />
      </div>
      {/* 窗口控制按钮：显式禁用拖动（§A① interactive），
          避免"按在按钮上滑动"误触发窗口拖动。浏览器调试模式下不渲染。 */}
      {win && (
      <div className="flex">
        <button
          onClick={() => win.minimize()}
          data-qomicex-drag-region={false}
          className="anim-tap flex h-9 w-11 items-center justify-center rounded-[4px] text-muted-foreground/60 hover:bg-white/10 hover:text-foreground active:bg-white/20"
        >
          <MinIcon />
        </button>
        <button
          onClick={() => win.toggleMaximize()}
          data-qomicex-drag-region={false}
          className="anim-tap flex h-9 w-11 items-center justify-center rounded-[4px] text-muted-foreground/60 hover:bg-white/10 hover:text-foreground active:bg-white/20"
        >
          <MorphIcon
            icon={maximized ? RESTORE_ICON : MAXIMIZE_ICON}
            size={12}
            strokeWidth={2.5}
            strokeLinecap="round"
            strokeLinejoin="round"
            spring="snappy"
            reducedMotion="user"
          />
        </button>
        <button
          onClick={safeClose}
          data-qomicex-drag-region={false}
          className="anim-tap flex h-9 w-11 items-center justify-center rounded-[4px] text-muted-foreground/60 hover:bg-destructive/80 hover:text-destructive-foreground active:bg-destructive"
        >
          <CloseIcon />
        </button>
      </div>
      )}
      </div>
    </div>
  )
}
