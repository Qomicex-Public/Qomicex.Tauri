// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { ChevronRight } from 'lucide-react'
import { useEffect, useRef } from 'react'

export const milestones = [
  ['137', 'releases'],
  ['7,014', 'downloads'],
  ['9.1k', 'launches'],
] as const

function numberPixels(text: string, font: string) {
  const mask = document.createElement('canvas')
  mask.width = 320
  mask.height = 120
  const ctx = mask.getContext('2d')!
  ctx.textAlign = 'center'
  ctx.font = font
  ctx.fillText(text, 160, 98)
  const data = ctx.getImageData(0, 0, 320, 120).data
  const pixels = []
  for (let y = 0; y < 120; y += 2) {
    for (let x = 0; x < 320; x += 2) {
      if (data[(y * 320 + x) * 4 + 3] > 128) pixels.push([x - 160, y - 60])
    }
  }
  return pixels
}

const clamp = (v: number) => Math.max(0, Math.min(1, v))

export function FirstWinter({
  t,
  speed,
  finish,
}: {
  t: (key: string) => string
  speed: number
  finish: () => void
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const end = useRef(finish)
  useEffect(() => {
    end.current = finish
  }, [finish])
  useEffect(() => {
    const modal = dialog.current!
    const screen = canvas.current!
    const ctx = screen.getContext('2d')
    if (!ctx) {
      end.current()
      return
    }
    modal.showModal()
    const font = `500 104px ${getComputedStyle(modal).fontFamily}`
    const shapes = milestones.map(([n]) => numberPixels(n, font))
    const sparks = Array.from({ length: 320 }, () => ({
      angle: Math.random() * Math.PI * 2,
      radius: Math.random(),
      depth: Math.random(),
    }))
    const captions = modal.querySelectorAll<HTMLElement>('[data-shot]')
    const finale = modal.querySelector<HTMLElement>('.anniversary-finale')!
    let frame = 0,
      previous = performance.now(),
      elapsed = 0
    function paint(now: number) {
      if (!ctx || document.hidden) return
      elapsed += Math.min(100, now - previous) / speed
      previous = now
      const s = elapsed / 1000
      if (s >= 13) {
        end.current()
        return
      }
      frame = requestAnimationFrame(paint)
      const w = innerWidth,
        h = innerHeight,
        unit = Math.min(w / 480, h / 255)
      if (screen.width !== w || screen.height !== h) {
        screen.width = w
        screen.height = h
      }
      ctx.clearRect(0, 0, w, h)
      const dark = document.documentElement.classList.contains('dark')
      // 浅色主题 --primary(42% 亮度) 在白底对比度仅 2.8:1，改用更深翡翠绿
      const ink = dark ? '#dcfff4' : '#178f68'
      const spark = dark ? '#55f0bd' : '#2ab883'
      const scene = clamp((s - 8.6) / 1.25)
      finale.style.opacity = String(scene)
      modal.classList.toggle('is-ending', scene > 0.6)

      modal.style.opacity = String(clamp((13 - s) * 2))
      captions.forEach((el) => {
        const [from, to] = el.dataset.shot!.split(' ').map(Number)
        const fade = clamp(Math.min(s - from, to - s) * 3.5)
        el.style.opacity = String(fade)
        el.style.transform = `translateY(${(1 - fade) * 12}px)`
      })
      ctx.save()
      ctx.translate(w / 2, h * 0.46)
      ctx.scale(unit, unit)
      ctx.fillStyle = ink
      if (s < 2) {
        const size = 5 + 3 * Math.sin(s * 5)
        ctx.shadowColor = spark
        ctx.shadowBlur = 22
        ctx.fillRect(-size / 2, -size / 2, size, size)
        ctx.shadowBlur = 0
      }
      if (s < 9.7) {
        const rush = clamp((s - 8.35) * 1.6)
        for (const p of sparks) {
          const d = (p.depth + s * 0.13 + rush * 0.64) % 1
          const r = d ** 2 * 350 * clamp((s - 1.55) * 2)
          ctx.globalAlpha = Math.min(1, d * clamp(s - 1.6) * (1 - scene) * (dark ? 1 : 2.2))
          ctx.fillStyle = spark
          const x = Math.cos(p.angle) * r,
            y = Math.sin(p.angle) * r
          ctx.fillRect(x, y, dark ? 1 : 1.6, dark ? 1 : 1.6)
          if (rush > 0) {
            ctx.globalAlpha = Math.min(1, ctx.globalAlpha * 0.5)
            ctx.strokeStyle = spark
            ctx.beginPath()
            ctx.moveTo(x, y)
            ctx.lineTo(x * (1 + rush), y * (1 + rush))
            ctx.stroke()
          }
        }
      }
      const index = Math.floor((s - 2) / 1.7)
      if (shapes[index]) {
        const age = s - 2 - index * 1.7
        const spread = (1 - clamp(Math.min(age / 0.53, (1.7 - age) / 0.38))) ** 3
        ctx.font = font
        ctx.textAlign = 'center'
        ctx.fillStyle = ink
        ctx.globalAlpha = clamp(1 - spread * 2.5)
        ctx.fillText(milestones[index][0], 0, 30)
        if (spread > 0) {
          ctx.globalAlpha = (1 - spread * 0.8) * (dark ? 1 : 0.6)
          ctx.fillStyle = spark
          shapes[index].forEach(([x, y], i) => {
            const p = sparks[i % sparks.length]
            const d = spread * (70 + p.radius * 220)
            ctx.fillRect(x + Math.cos(p.angle) * d, y - 26 + Math.sin(p.angle) * d, 2.4, 2.4)
          })
        }
      }
      if (s > 9) {
        for (let i = 0; i < 2; i++) {
          const age = (s - 9.32 - i * 0.62) / 1.6
          if (age < 0 || age > 1) continue
          ctx.fillStyle = spark
          const cx = (i % 2 ? 1 : -1) * (w / unit) * (0.25 + (i % 3) * 0.06)
          for (const p of sparks) {
            const r = Math.sqrt(age) * (21 + p.radius * 38)
            ctx.globalAlpha = (1 - age) * (0.12 + p.depth * 0.35)
            ctx.fillRect(
              cx + Math.cos(p.angle) * r,
              -56 + ((i * 27) % 62) + Math.sin(p.angle) * r + age * age * 32,
              1.3,
              1.3,
            )
          }
        }
      }
      ctx.restore()
    }
    function resume() {
      cancelAnimationFrame(frame)
      previous = performance.now()
      paint(previous)
    }
    resume()
    document.addEventListener('visibilitychange', resume)
    return () => {
      cancelAnimationFrame(frame)
      document.removeEventListener('visibilitychange', resume)
      modal.close()
    }
  }, [speed])
  return (
    <dialog className="first-intro" ref={dialog} aria-label={t('title')} onCancel={finish}>
      <div className="anniversary-finale" />
      <canvas ref={canvas} aria-hidden />
      <div data-shot="0 2" className="winter-caption">
        <b>2026.01.01</b> {t('opening')}
      </div>
      {milestones.map(([n, key], i) => (
        <div key={key} className="winter-caption" data-shot={`${2 + i * 1.7} ${3.7 + i * 1.7}`}>
          <span className="sr-only">{n}</span>
          {t(key)}
        </div>
      ))}
      <strong data-shot="7.1 8.96">{t('yours')}</strong>
      <strong className="anniversary-signature" data-shot="9.5 13.2">
        <img src="/logo.svg" alt="" />
        {t('yearOne')}
        <small>Qomicex · 2027.01.01</small>
      </strong>
      <button aria-keyshortcuts="Escape" onClick={finish}>
        {t('skip')}
        <ChevronRight size={16} aria-hidden />
      </button>
    </dialog>
  )
}
