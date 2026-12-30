// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState } from 'react'
import { getSettings, onSettingsChange } from '../api/settings.ts'

/**
 * 右上角帧率读数：测的是 rAF 的真实投递频率（`lib/fps-limiter.ts` 已把上限钳进去）。
 * 以前每个组件自带节流器，读数只是"节流器自己的频率"，与界面实际渲染无关。
 */
export default function FpsOverlay() {
  const [fps, setFps] = useState(0)
  const [cap, setCap] = useState(() => getSettings().maxFrameRate ?? 0)

  useEffect(() => onSettingsChange(s => setCap(s.maxFrameRate ?? 0)), [])

  useEffect(() => {
    let raf = 0
    let frames = 0
    let last = performance.now()
    const tick = () => {
      frames++
      const now = performance.now()
      const elapsed = now - last
      if (elapsed >= 1000) {
        setFps(Math.round((frames * 1000) / elapsed))
        frames = 0
        last = now
      }
      raf = requestAnimationFrame(tick)
    }
    raf = requestAnimationFrame(tick)
    return () => cancelAnimationFrame(raf)
  }, [])

  const toneClass = fps < 30 ? 'text-destructive' : fps < 55 ? 'text-amber-400' : 'text-primary'
  const dotClass = fps < 30 ? 'bg-destructive' : fps < 55 ? 'bg-amber-400' : 'bg-primary'
  return (
    <div
      className={`fixed top-3 right-3 z-tooltip flex items-center gap-1.5 rounded-md bg-popover/80 px-2.5 py-1 text-xs font-mono tabular-nums text-popover-foreground backdrop-blur-sm pointer-events-none select-none ${toneClass}`}
    >
      <span className={`h-1.5 w-1.5 rounded-full ${dotClass}`} />
      {fps}<span className="text-muted-foreground">/{cap > 0 ? cap : '∞'}</span> FPS
    </div>
  )
}
