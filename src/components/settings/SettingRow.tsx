// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useLayoutEffect, useRef, type ReactNode } from 'react'
import { Info } from 'lucide-react'
import gsap from 'gsap'
import { Tooltip } from '../../components/ui'
import { readMotion, sec } from '../../lib/motion.ts'
import { cn } from '../../lib/utils.ts'

export function SettingSection({ title, icon, children, action, id, hint }: { title: string; icon?: ReactNode; children: ReactNode; action?: ReactNode; id?: string; hint?: string }) {
  const ref = useRef<HTMLElement>(null)

  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const motion = readMotion()
    if (!motion.enabled) return

    // 逐块切入：单块约 200ms，块间隔 150ms（约上一块的 75%）。
    // 首块 40ms 起步：倍速调到 0.1 时 40ms 会被放大成 400ms，再大就会看成「先空一拍」。
    const index = el.parentElement ? Array.from(el.parentElement.children).indexOf(el) : 0
    const delay = 40 + Math.min(index, 10) * 150
    const header = el.firstElementChild as HTMLElement | null
    const card = el.lastElementChild as HTMLElement | null
    const rows = card
      ? Array.from(card.children).filter((child): child is HTMLElement => child instanceof HTMLElement).slice(0, 8)
      : []

    const tl = gsap.timeline({ paused: true })
    if (header) {
      gsap.set(header, { y: 6, opacity: 0 })
      tl.fromTo(header,
        { y: 6, opacity: 0 },
        { y: 0, opacity: 1, duration: sec(170, motion), ease: 'power3.out' },
        sec(delay, motion))
    }
    // 卡片面板和行一起淡入：只动行的话，入场期间会先露出一块空的深色卡片（像黑块）
    if (card) {
      gsap.set(card, { opacity: 0 })
      tl.fromTo(card,
        { opacity: 0 },
        { opacity: 1, duration: sec(180, motion), ease: 'power2.out' },
        sec(delay, motion))
    }
    if (rows.length > 0) {
      gsap.set(rows, { y: 8 })
      tl.fromTo(rows,
        { y: 8 },
        {
          y: 0,
          duration: sec(220, motion),
          stagger: sec(8, motion),
          ease: 'power3.out',
          onComplete: () => gsap.set(rows, { clearProps: 'transform' }),
        },
        sec(delay + 30, motion))
    }

    // 首帧先落初始态，等两次 rAF（首帧布局/模糊采样完成）后再播，
    // 避免把挂载时的长帧算进动画第一帧，侧栏导航看起来会卡一下。
    const rafIds: number[] = []
    let cancelled = false
    rafIds.push(requestAnimationFrame(() => {
      rafIds.push(requestAnimationFrame(() => { if (!cancelled) tl.play(0) }))
    }))

    return () => {
      cancelled = true
      rafIds.forEach((id) => cancelAnimationFrame(id))
      tl.kill()
      if (header) gsap.set(header, { clearProps: 'transform,opacity' })
      if (card) gsap.set(card, { clearProps: 'opacity' })
      gsap.set(rows, { clearProps: 'transform' })
    }
  }, [])

  return (
    <section ref={ref} id={id} data-setting-section className="space-y-2">
      <div className="flex items-center gap-2 px-1 pb-0.5 pt-1">
        {icon && <span className="text-muted-foreground [&>svg]:h-4 [&>svg]:w-4">{icon}</span>}
        <h3 className="shrink-0 text-sm font-semibold text-foreground/90">{title}</h3>
        {/* 分区的补充说明走图标 + Tooltip，不占正文行：这些是「一次读完就不再看」
            的解释，铺成整段文字会挤掉真正的配置项。 */}
        {hint && (
          <Tooltip content={hint}>
            <span
              tabIndex={0}
              role="img"
              aria-label={hint}
              className="flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-muted-foreground/70 hover:text-foreground focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
            >
              <Info className="h-3.5 w-3.5" />
            </span>
          </Tooltip>
        )}
        <div className="flex-1" />
        {action && <div className="flex shrink-0 items-center">{action}</div>}
      </div>
      <div className="glass-surface divide-y divide-border/60 rounded-xl border border-border/60 bg-card/70">
        {children}
      </div>
    </section>
  )
}

export function SettingRow({ label, description, control, onClick, className }: {
  label: string
  description?: string
  control?: ReactNode
  onClick?: () => void
  className?: string
}) {
  const Comp = onClick ? 'button' : 'div'
  return (
    <Comp
      onClick={onClick}
      className={cn(
        'flex w-full items-center justify-between gap-4 px-4 py-3 text-left',
        onClick && 'cursor-pointer transition-colors hover:bg-accent/50',
        className
      )}
    >
      <div className="min-w-0">
        <div className="text-sm font-medium">{label}</div>
        {description && <div className="mt-0.5 whitespace-pre-line text-xs text-muted-foreground">{description}</div>}
      </div>
      {control && <div className="flex shrink-0 items-center">{control}</div>}
    </Comp>
  )
}
