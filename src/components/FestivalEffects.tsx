// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 节日特效层：Canvas 2D 手写粒子系统，挂在背景之上、内容层之下，不拦截指针事件。
 *
 * 仓库无 confetti / 雪花 / 粒子库且 `schema.ts` 注明「红线禁新依赖」，故全部手写。
 * 实现要点参考 Canvas 粒子系统的通行做法：景深分层（远小慢淡、近大快实）、`lighter`
 * 叠加做发光、对象池避免爆发时 GC 卡顿、预渲染精灵避免逐帧 path 开销、设备像素比
 * 缩放保证清晰、`document.hidden` 停帧。
 *
 * 各节日形态：
 *   - 圣诞 / 元旦：三层景深的六角雪花（带辉光与摆动）
 *   - 春节：升空火箭 + 爆炸烟花，带拖尾
 *   - 万圣节：橙色余烬上升 + 飘动的幽灵光点
 *   - 周年：雪花 + 彩带下落，切换瞬间从底部两角打彩带炮
 *
 * 降级链（任一命中即不渲染）：设置 `festivalEffects === false`；`festivalTheme`
 * 解析为无节日；`readMotion().enabled === false`（用户关闭动画或系统
 * prefers-reduced-motion）；`document.hidden`。
 *
 * 帧率上限由 `lib/fps-limiter.ts` 全局接管 `window.requestAnimationFrame` 兑现：
 * 本层直接用 `window.requestAnimationFrame`，即自动受 `maxFrameRate` 约束。
 */

import { useEffect, useRef } from 'react'
import { getSettings, onSettingsChange } from '../api/settings.ts'
import { readMotion } from '../lib/motion.ts'
import { resolveFestivalPreference } from '../theme/festival-apply.ts'
import type { FestivalId } from '../theme/festivals.ts'

/** 景深三层：远层小而慢且淡，近层大而快且实。 */
interface Flake {
  x: number
  y: number
  vy: number
  vx: number
  size: number
  alpha: number
  sway: number
  swayPhase: number
  rotation: number
  spin: number
  depth: number
}

interface Spark {
  x: number
  y: number
  vx: number
  vy: number
  life: number
  maxLife: number
  size: number
  color: string
  gravity: number
}

interface Rocket {
  x: number
  y: number
  vy: number
  targetY: number
  color: string
}

interface Confetto {
  x: number
  y: number
  vx: number
  vy: number
  w: number
  h: number
  rotation: number
  spin: number
  tilt: number
  tiltSpeed: number
  color: string
  life: number
}

const CONFETTI_COLORS = ['#f43f5e', '#f59e0b', '#10b981', '#3b82f6', '#a855f7', '#eab308']
const FIREWORK_COLORS = [
  '255, 99, 132',
  '255, 206, 86',
  '120, 220, 150',
  '110, 180, 255',
  '210, 140, 255',
  '255, 240, 200',
]

/** 强度 0-100 → 各层粒子规模。 */
function scale(intensity: number): number {
  return Math.min(100, Math.max(0, intensity)) / 100
}

/** 预渲染一片六角雪花（带辉光）到离屏 canvas，逐帧 drawImage 比重画 path 便宜得多。 */
function makeSnowflakeSprite(): HTMLCanvasElement {
  const s = 64
  const c = document.createElement('canvas')
  c.width = s
  c.height = s
  const g = c.getContext('2d')
  if (!g) return c

  const cx = s / 2
  const cy = s / 2
  const r = s / 2 - 10

  // 辉光
  const glow = g.createRadialGradient(cx, cy, 0, cx, cy, r + 8)
  glow.addColorStop(0, 'rgba(255,255,255,0.55)')
  glow.addColorStop(0.45, 'rgba(255,255,255,0.16)')
  glow.addColorStop(1, 'rgba(255,255,255,0)')
  g.fillStyle = glow
  g.beginPath()
  g.arc(cx, cy, r + 8, 0, Math.PI * 2)
  g.fill()

  // 六臂 + 分叉
  g.strokeStyle = 'rgba(255,255,255,0.95)'
  g.lineCap = 'round'
  for (let i = 0; i < 6; i++) {
    const a = (i * Math.PI) / 3
    const cos = Math.cos(a)
    const sin = Math.sin(a)
    g.lineWidth = 3
    g.beginPath()
    g.moveTo(cx, cy)
    g.lineTo(cx + cos * r, cy + sin * r)
    g.stroke()

    g.lineWidth = 2
    for (const t of [0.55, 0.78]) {
      const bx = cx + cos * r * t
      const by = cy + sin * r * t
      const branch = 0.28
      for (const dir of [-1, 1]) {
        const ba = a + dir * (Math.PI / 3)
        g.beginPath()
        g.moveTo(bx, by)
        g.lineTo(bx + Math.cos(ba) * r * branch, by + Math.sin(ba) * r * branch)
        g.stroke()
      }
    }
  }
  return c
}

export function FestivalEffects({ celebrate = false }: { celebrate?: boolean }) {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  /** 主 effect 提供的庆祝触发器；跨 effect 访问粒子系统状态。 */
  const celebrateRef = useRef<(() => void) | null>(null)

  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas) return
    const ctx = canvas.getContext('2d')
    if (!ctx) return

    const sprite = makeSnowflakeSprite()
    let rafId = 0
    let festivalId: FestivalId | null = null
    let density = 0
    let dpr = 1
    let width = 0
    let height = 0

    const flakes: Flake[] = []
    const sparks: Spark[] = []
    const rockets: Rocket[] = []
    const confetti: Confetto[] = []
    /** 周年入场彩带炮只打一次。 */
    let burstDone = false
    let rocketTimer = 0

    function resize() {
      if (!canvas) return
      dpr = Math.min(window.devicePixelRatio || 1, 2)
      const prevW = width
      const prevH = height
      width = window.innerWidth
      height = window.innerHeight
      canvas.width = Math.round(width * dpr)
      canvas.height = Math.round(height * dpr)
      ctx!.setTransform(dpr, 0, 0, dpr, 0, 0)
      // 画布清空后旧粒子坐标落在新视口外会看不见：按比例重映射而不是重新播种，
      // 保留原有飘落节奏（重新播种会让所有雪花瞬间回到顶部）。
      if (prevW > 0 && prevH > 0) {
        const sx = width / prevW
        const sy = height / prevH
        for (const f of flakes) {
          f.x *= sx
          f.y *= sy
        }
      }
    }

    function seedFlakes() {
      flakes.length = 0
      const n = Math.round(density * 170)
      for (let i = 0; i < n; i++) {
        // depth 0 = 最远（慢、小、淡），1 = 最近（快、大、实）
        const depth = Math.random()
        flakes.push({
          x: Math.random() * width,
          y: Math.random() * height,
          vy: 0.35 + depth * 1.9,
          vx: (Math.random() - 0.5) * 0.5,
          size: 5 + depth * 15,
          alpha: 0.28 + depth * 0.6,
          sway: 0.3 + Math.random() * 0.9,
          swayPhase: Math.random() * Math.PI * 2,
          rotation: Math.random() * Math.PI * 2,
          spin: (Math.random() - 0.5) * 0.02,
          depth,
        })
      }
    }

    function explode(x: number, y: number, color: string) {
      const n = Math.round(60 + density * 90)
      for (let i = 0; i < n; i++) {
        const a = Math.random() * Math.PI * 2
        const speed = 1.4 + Math.random() * 5.2
        sparks.push({
          x,
          y,
          vx: Math.cos(a) * speed,
          vy: Math.sin(a) * speed,
          life: 0,
          maxLife: 46 + Math.random() * 40,
          size: 1.4 + Math.random() * 2,
          color,
          gravity: 0.045,
        })
      }
    }

    function launchRocket() {
      rockets.push({
        x: width * (0.15 + Math.random() * 0.7),
        y: height + 10,
        vy: -(7 + Math.random() * 3.5),
        targetY: height * (0.12 + Math.random() * 0.32),
        color: FIREWORK_COLORS[Math.floor(Math.random() * FIREWORK_COLORS.length)],
      })
    }

    function confettiBurst(fromLeft: boolean) {
      const n = Math.round(50 + density * 70)
      const originX = fromLeft ? -10 : width + 10
      for (let i = 0; i < n; i++) {
        const angle = fromLeft
          ? -(0.9 + Math.random() * 0.5)
          : -(Math.PI - (0.9 + Math.random() * 0.5))
        const speed = 9 + Math.random() * 11
        confetti.push({
          x: originX,
          y: height * (0.75 + Math.random() * 0.25),
          vx: Math.cos(angle) * speed,
          vy: Math.sin(angle) * speed,
          w: 6 + Math.random() * 6,
          h: 9 + Math.random() * 8,
          rotation: Math.random() * Math.PI * 2,
          spin: (Math.random() - 0.5) * 0.3,
          tilt: Math.random() * Math.PI * 2,
          tiltSpeed: 0.08 + Math.random() * 0.14,
          color: CONFETTI_COLORS[Math.floor(Math.random() * CONFETTI_COLORS.length)],
          life: 0,
        })
      }
    }

    function drawFlakes() {
      for (const f of flakes) {
        f.y += f.vy
        f.swayPhase += 0.012
        f.x += f.vx + Math.sin(f.swayPhase) * f.sway
        f.rotation += f.spin
        if (f.y > height + f.size) {
          f.y = -f.size
          f.x = Math.random() * width
        }
        if (f.x > width + f.size) f.x = -f.size
        else if (f.x < -f.size) f.x = width + f.size

        ctx!.save()
        ctx!.translate(f.x, f.y)
        ctx!.rotate(f.rotation)
        ctx!.globalAlpha = f.alpha
        const d = f.size * 2
        ctx!.drawImage(sprite, -d / 2, -d / 2, d, d)
        ctx!.restore()
      }
      ctx!.globalAlpha = 1
    }

    function drawFireworks() {
      // 火箭升空
      for (let i = rockets.length - 1; i >= 0; i--) {
        const r = rockets[i]
        r.y += r.vy
        r.vy *= 0.985
        ctx!.globalCompositeOperation = 'lighter'
        ctx!.fillStyle = `rgba(${r.color}, 0.9)`
        ctx!.beginPath()
        ctx!.arc(r.x, r.y, 2.4, 0, Math.PI * 2)
        ctx!.fill()
        if (r.y <= r.targetY || r.vy > -1) {
          explode(r.x, r.y, r.color)
          rockets.splice(i, 1)
        }
      }

      // 爆炸火花：先淡出再画，利用 lighter 叠加出辉光与拖尾
      for (let i = sparks.length - 1; i >= 0; i--) {
        const s = sparks[i]
        s.life += 1
        s.x += s.vx
        s.y += s.vy
        s.vx *= 0.975
        s.vy = s.vy * 0.975 + s.gravity
        const k = 1 - s.life / s.maxLife
        if (k <= 0) {
          sparks.splice(i, 1)
          continue
        }
        ctx!.globalCompositeOperation = 'lighter'
        ctx!.fillStyle = `rgba(${s.color}, ${k * 0.95})`
        ctx!.beginPath()
        ctx!.arc(s.x, s.y, s.size, 0, Math.PI * 2)
        ctx!.fill()
      }
      ctx!.globalCompositeOperation = 'source-over'
    }

    function drawEmbers() {
      // 万圣节：橙色余烬上升 + 明灭
      for (const f of flakes) {
        f.y -= f.vy * 0.7
        f.swayPhase += 0.02
        f.x += Math.sin(f.swayPhase) * f.sway * 0.6
        if (f.y < -10) {
          f.y = height + 10
          f.x = Math.random() * width
        }
        const flicker = 0.6 + 0.4 * Math.sin(f.swayPhase * 3)
        ctx!.globalCompositeOperation = 'lighter'
        ctx!.fillStyle = `rgba(255, ${120 + Math.round(f.depth * 60)}, 40, ${f.alpha * flicker * 0.5})`
        ctx!.beginPath()
        ctx!.arc(f.x, f.y, f.size * 0.22, 0, Math.PI * 2)
        ctx!.fill()
      }
      ctx!.globalCompositeOperation = 'source-over'
    }

    function drawConfetti() {
      for (let i = confetti.length - 1; i >= 0; i--) {
        const c = confetti[i]
        c.life += 1
        c.vy += 0.16
        c.vx *= 0.985
        c.vy *= 0.985
        c.x += c.vx
        c.y += c.vy
        c.rotation += c.spin
        c.tilt += c.tiltSpeed
        if (c.y > height + 30 || c.life > 600) {
          confetti.splice(i, 1)
          continue
        }
        ctx!.save()
        ctx!.translate(c.x, c.y)
        ctx!.rotate(c.rotation)
        // 用 scaleX 模拟纸片翻面：cos 接近 0 时几乎成一条线
        ctx!.scale(Math.cos(c.tilt), 1)
        ctx!.globalAlpha = Math.min(1, c.life / 8)
        ctx!.fillStyle = c.color
        ctx!.fillRect(-c.w / 2, -c.h / 2, c.w, c.h)
        ctx!.restore()
      }
      ctx!.globalAlpha = 1
    }

    function step() {
      // sync() 可能在本帧排队期间把节日置空并 stop()，此时不能再续挂下一帧，
      // 否则循环在「已禁用」状态下继续空转。
      if (!festivalId) {
        rafId = 0
        return
      }
      ctx!.clearRect(0, 0, width, height)

      if (festivalId === 'halloween') {
        drawEmbers()
      } else {
        drawFlakes()
      }
      // 庆祝爆发的烟花在任意节日都要画出来，不只春节 / 元旦。
      if (festivalId === 'spring-festival' || festivalId === 'new-year' || sparks.length > 0 || rockets.length > 0) {
        drawFireworks()
      }
      if (festivalId === 'anniversary-1' || confetti.length > 0) {
        drawConfetti()
      }
      rafId = window.requestAnimationFrame(step)
    }

    function stop() {
      if (rafId) window.cancelAnimationFrame(rafId)
      rafId = 0
      ctx!.clearRect(0, 0, width, height)
    }

    function reset() {
      sparks.length = 0
      rockets.length = 0
      confetti.length = 0
      burstDone = false
      rocketTimer = 0
    }

    function sync() {
      const s = getSettings()
      const id = resolveFestivalPreference(s.festivalTheme)
      const enabled =
        s.festivalEffects !== false && id !== null && readMotion().enabled
      if (!enabled) {
        festivalId = null
        // 特效已停用：同步清掉庆祝触发器，否则 celebrate 仍会往空池写粒子，
        // 期间也没有 rAF 把它们画出来。
        celebrateRef.current = null
        stop()
        return
      }
      const nextDensity = scale(s.festivalEffectsIntensity ?? 50)
      const idChanged = id !== festivalId
      festivalId = id
      if (idChanged) reset()
      if (idChanged || Math.abs(nextDensity - density) > 0.001) {
        density = nextDensity
        seedFlakes()
      }
      // 周年入场：底部两角各打一炮彩带
      if (id === 'anniversary-1' && !burstDone) {
        burstDone = true
        confettiBurst(true)
        confettiBurst(false)
      }
      if (!rafId) rafId = window.requestAnimationFrame(step)
    }

    function onVisibility() {
      if (document.hidden) stop()
      else sync()
    }

    resize()
    sync()
    celebrateRef.current = () => {
      // 特效层已停用（festivalId 为 null）时不播：没有 rAF 会画这些粒子。
      if (document.hidden || !festivalId) return
      for (let i = 0; i < 9; i++) {
        window.setTimeout(() => {
          if (document.hidden || !festivalId) return
          explode(
            width * (0.1 + Math.random() * 0.8),
            height * (0.12 + Math.random() * 0.4),
            FIREWORK_COLORS[i % FIREWORK_COLORS.length],
          )
        }, i * 160)
      }
      confettiBurst(true)
      confettiBurst(false)
    }
    window.addEventListener('resize', resize)
    document.addEventListener('visibilitychange', onVisibility)
    const unsub = onSettingsChange(sync)
    // 动效开关与帧率上限写在 <html> dataset / CSS 变量上，settings 变更之外的
    // 路径（如 debug 面板）也可能改，故每秒重读一次 readMotion。
    const motionTimer = window.setInterval(sync, 1000)
    // 烟花按密度定时升空（春节 / 元旦）。
    const rocketTicker = window.setInterval(() => {
      if (!festivalId || document.hidden) return
      if (festivalId !== 'spring-festival' && festivalId !== 'new-year') return
      rocketTimer += 1
      if (rocketTimer >= Math.max(1, Math.round(4 - density * 3))) {
        rocketTimer = 0
        launchRocket()
      }
    }, 700)

    return () => {
      stop()
      celebrateRef.current = null
      window.removeEventListener('resize', resize)
      document.removeEventListener('visibilitychange', onVisibility)
      window.clearInterval(motionTimer)
      window.clearInterval(rocketTicker)
      unsub()
    }
  }, [])

  // 周年时刻归零：全屏烟花齐放 + 两角彩带炮。特效已停用时不播。
  useEffect(() => {
    if (!celebrate) return
    celebrateRef.current?.()
  }, [celebrate])

  return (
    // z-[5]：高于背景图与遮罩层（z-0）、低于内容层（z-10）。放 z-0 会被
    // Layout 的 bg-background/50 半透明层盖住，粒子几乎不可见。
    <canvas
      ref={canvasRef}
      aria-hidden="true"
      className="pointer-events-none fixed inset-0 z-[5] h-full w-full"
    />
  )
}
