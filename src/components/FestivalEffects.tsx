// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 节日特效层：Canvas 2D 手写粒子（雪花 / 烟花），挂在最底层不拦截指针事件。
 *
 * 仓库无 confetti / 雪花 / 粒子库且 `schema.ts` 注明「红线禁新依赖」，故全部手写。
 *
 * 降级链（任一命中即不渲染）：
 *   1. 设置 `festivalEffects === false`
 *   2. `festivalTheme` 解析为无节日
 *   3. `readMotion().enabled === false`（用户关闭动画，或系统 prefers-reduced-motion）
 *   4. `document.hidden`（页面不可见时停帧，省 CPU/GPU）
 *
 * 帧率上限由 `lib/fps-limiter.ts` 全局接管 `window.requestAnimationFrame` 兑现：
 * 本层直接用 `window.requestAnimationFrame`，即自动受 `maxFrameRate` 约束。
 */

import { useEffect, useRef } from 'react'
import { getSettings, onSettingsChange } from '../api/settings.ts'
import { readMotion } from '../lib/motion.ts'
import { resolveFestivalPreference } from '../theme/festival-apply.ts'
import type { FestivalId } from '../theme/festivals.ts'

interface Particle {
  x: number
  y: number
  vx: number
  vy: number
  r: number
  alpha: number
}

/** 强度 0-100 → 粒子数上限。50 约 90 颗，100 约 180 颗。 */
function particleCount(intensity: number): number {
  return Math.round((Math.min(100, Math.max(0, intensity)) / 100) * 180)
}

/** 粒子形态：万圣节飘橙色火星，其余节日飘雪。 */
function effectKind(id: FestivalId): 'snow' | 'spark' {
  return id === 'halloween' ? 'spark' : 'snow'
}

const SNOW_COLOR = '255, 255, 255'
const SPARK_COLOR = '255, 150, 60'

export function FestivalEffects() {
  const canvasRef = useRef<HTMLCanvasElement>(null)

  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas) return
    const ctx = canvas.getContext('2d')
    if (!ctx) return

    let rafId = 0
    let particles: Particle[] = []
    let festivalId: FestivalId | null = null
    let count = 0

    function resize() {
      if (!canvas) return
      canvas.width = window.innerWidth
      canvas.height = window.innerHeight
    }

    function seed() {
      particles = []
      for (let i = 0; i < count; i++) {
        particles.push({
          x: Math.random() * canvas!.width,
          y: Math.random() * canvas!.height,
          vx: (Math.random() - 0.5) * 0.6,
          vy: 0.5 + Math.random() * 1.3,
          r: 1.6 + Math.random() * 2.6,
          alpha: 0.5 + Math.random() * 0.45,
        })
      }
    }

    function step() {
      // sync() 可能在本帧排队期间把节日置空并 stop()，此时不能再续挂下一帧，
      // 否则循环在「已禁用」状态下继续空转。
      if (!festivalId) {
        rafId = 0
        return
      }
      ctx!.clearRect(0, 0, canvas!.width, canvas!.height)
      const spark = effectKind(festivalId) === 'spark'
      const rgb = spark ? SPARK_COLOR : SNOW_COLOR

      for (const p of particles) {
        p.x += p.vx + Math.sin(p.y * 0.012 + p.r) * 0.35
        p.y += spark ? -p.vy : p.vy
        if (p.y > canvas!.height + 8) {
          p.y = -8
          p.x = Math.random() * canvas!.width
        } else if (p.y < -8) {
          p.y = canvas!.height + 8
          p.x = Math.random() * canvas!.width
        }
        if (p.x > canvas!.width + 8) p.x = -8
        else if (p.x < -8) p.x = canvas!.width + 8

        // 光晕：外圈大半径低透明度，让粒子在深色 UI 上有体积感
        ctx!.beginPath()
        ctx!.arc(p.x, p.y, p.r * 2.6, 0, Math.PI * 2)
        ctx!.fillStyle = `rgba(${rgb}, ${p.alpha * 0.18})`
        ctx!.fill()

        ctx!.beginPath()
        ctx!.arc(p.x, p.y, p.r, 0, Math.PI * 2)
        ctx!.fillStyle = `rgba(${rgb}, ${p.alpha})`
        ctx!.fill()
      }
      rafId = window.requestAnimationFrame(step)
    }

    function stop() {
      if (rafId) window.cancelAnimationFrame(rafId)
      rafId = 0
      ctx!.clearRect(0, 0, canvas!.width, canvas!.height)
    }

    function sync() {
      const s = getSettings()
      const id = resolveFestivalPreference(s.festivalTheme)
      const enabled =
        s.festivalEffects !== false && id !== null && readMotion().enabled
      if (!enabled) {
        festivalId = null
        stop()
        return
      }
      const nextCount = particleCount(s.festivalEffectsIntensity ?? 50)
      const idChanged = id !== festivalId
      festivalId = id
      if (idChanged || nextCount !== count) {
        count = nextCount
        seed()
      }
      if (!rafId) rafId = window.requestAnimationFrame(step)
    }

    function onVisibility() {
      if (document.hidden) stop()
      else sync()
    }

    resize()
    sync()
    window.addEventListener('resize', resize)
    document.addEventListener('visibilitychange', onVisibility)
    const unsub = onSettingsChange(sync)
    // 动效开关与帧率上限写在 <html> dataset / CSS 变量上，settings 变更之外的
    // 路径（如 debug 面板）也可能改，故每帧重读一次 readMotion。
    const motionTimer = window.setInterval(sync, 1000)

    return () => {
      stop()
      window.removeEventListener('resize', resize)
      document.removeEventListener('visibilitychange', onVisibility)
      window.clearInterval(motionTimer)
      unsub()
    }
  }, [])

  return (
    // z-[5]：高于背景图与遮罩层（z-0）、低于内容层（z-10）。放 z-0 会被
    // Layout 的 bg-background/50 半透明层盖住，雪花几乎不可见。
    <canvas
      ref={canvasRef}
      aria-hidden="true"
      className="pointer-events-none fixed inset-0 z-[5] h-full w-full"
    />
  )
}
