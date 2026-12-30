// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from 'react'
import { ArrowLeft, Gift, Play } from 'lucide-react'
import { Link, Navigate, useLocation } from 'react-router-dom'
import { openUrl } from '@tauri-apps/plugin-opener'
import { useI18n } from '../i18n/index.tsx'
import {
  celebrate,
  isAnniversaryPreview,
  midnight,
  phaseAt,
  readPreference,
  savePreference,
  start,
  useAnniversary,
} from '../stores/anniversary.ts'
import { useRunningStore } from '../stores/runningStore.ts'
import { readMotion } from '../lib/motion.ts'
import { Button, Switch, Tooltip } from './ui'
import { SettingRow } from './settings/SettingRow.tsx'
import { PageShell } from './PageShell.tsx'
import { CopyActionIcon } from './CopyActionIcon.tsx'
import { FirstWinter, milestones } from './FirstWinter.tsx'
import './anniversary.css'

const group = '623362446'
const invite = 'https://qm.qq.com/q/rKiwzrkg8w'
function useText() {
  const { t } = useI18n()
  return (key: string) => t(`dashboard.anniversary.${key}`)
}

export function AnniversarySetting() {
  const t = useText()
  const phase = useAnniversary((s) => s.phase)
  const enabled = useAnniversary((s) => s.enabled)
  return (
    phase && (
      <SettingRow
        label={t('theme')}
        control={
          <Switch
            aria-label={t('theme')}
            checked={enabled}
            onCheckedChange={(value) => {
              useAnniversary.setState({ enabled: !!value })
              savePreference('qmx-1st-off', value ? '0' : '1')
            }}
          />
        }
      />
    )
  )
}

export function AnniversaryLogo() {
  const active = useAnniversary((s) => s.phase && s.enabled)
  const taps = useRef(0)
  const t = useText()
  const logo = <img src="/logo.svg" alt="Qomicex" className="h-9 w-9 rounded-xl object-cover" />
  if (!active) return logo
  return (
    <Tooltip content={t('fire')} side="right">
      <button
        aria-label={t('fire')}
        onClick={() => {
          if (++taps.current % 7 === 0) celebrate()
        }}
      >
        {logo}
      </button>
    </Tooltip>
  )
}

export function AnniversaryBanner() {
  const phase = useAnniversary((s) => s.phase)
  const t = useText()
  const [small, hide] = useState(() => readPreference('qmx-1st-small') === '1')
  if (!phase) return null
  if (small)
    return (
      <Link className="flex items-center gap-2 self-end text-sm" to="/anniversary">
        <Gift size={16} />
        {t('title')}
      </Link>
    )
  return (
    <div className="first-card mb-3 flex shrink-0 items-center gap-3 rounded-2xl px-4 py-2">
      <Link to="/anniversary" className="flex flex-1 items-center gap-4">
        <img src="/anniversary.webp" width="72" height="72" alt="" />
        <div>
          <strong>Qomicex · {t('title')}</strong>
          <p className="text-sm">
            {t('slogan')} · {t(phase)}
          </p>
        </div>
        <span className="ml-auto text-sm underline">{t('view')}</span>
      </Link>
      <button
        className="text-xs"
        onClick={() => {
          hide(true)
          savePreference('qmx-1st-small', '1')
        }}
      >
        {t('collapse')}
      </button>
    </div>
  )
}

export function AnniversaryPage() {
  const t = useText()
  const phase = useAnniversary((s) => s.phase)
  const enabled = useAnniversary((s) => s.enabled)
  const [copyState, setCopyState] = useState<'idle' | 'ok' | 'fail'>('idle')
  if (!phase) return <Navigate to="/" replace />
  return (
    <PageShell className="page-scroll overflow-y-auto">
      {isAnniversaryPreview && (
        <div className="flex flex-wrap items-center gap-2 border-b bg-accent/30 px-8 py-2 text-xs text-muted-foreground">
          <span>预览模式（不影响正式日期）</span>
          {(['before', 'today', 'after'] as const).map((stage) => (
            <button
              key={stage}
              className={`rounded px-2 py-1 ${phase === stage ? 'bg-primary text-primary-foreground' : 'hover:bg-accent'}`}
              onClick={() => useAnniversary.setState({ phase: stage })}
            >
              {t(stage)}
            </button>
          ))}
        </div>
      )}
      <div className="anniversary-page mx-auto w-full max-w-3xl px-8 py-6" data-reveal="3">
        <Link
          to="/"
          className="inline-flex items-center gap-2 text-sm text-muted-foreground hover:text-foreground"
        >
          <ArrowLeft size={15} />
          {t('home')}
        </Link>
        <section className="anniversary-heading flex flex-wrap items-center justify-between gap-4 pt-10">
          <div>
            <p className="text-sm text-muted-foreground">Qomicex · {t('title')}</p>
            <h1 className="mt-2 text-balance text-[clamp(1.5rem,3vw,2.25rem)] font-semibold leading-snug tracking-tight">
              {t('heading')}
            </h1>
          </div>
          {enabled && (
            <Button
              variant="outline"
              className="winter-replay gap-2 rounded-full"
              onClick={() => useAnniversary.setState((s) => ({ replay: s.replay + 1 }))}
            >
              <Play size={15} />
              {t('replay')}
            </Button>
          )}
        </section>
        <p className="mt-4 mb-10 flex flex-wrap items-baseline gap-x-5 gap-y-1 text-sm text-muted-foreground">
          {milestones.map(([n, k]) => (
            <span key={k}>
              <span className="font-medium text-foreground">{n}</span> {t(k)}
            </span>
          ))}
          <span className="text-xs">{t('asOf')}</span>
        </p>
        <section className="flex items-center justify-between gap-5 border-t py-9">
          <button
            className="order-last w-1/5 max-w-36 shrink-0"
            onClick={(e) => {
              const m = readMotion()
              if (enabled && m.enabled)
                e.currentTarget.animate(
                  { rotate: ['0deg', '-10deg', '6deg', '0deg'] },
                  550 * m.multiplier,
                )
              celebrate()
            }}
          >
            <img src="/anniversary.webp" alt={t('keychains')} />
          </button>
          <div className="space-y-3">
            <p className="text-xs text-muted-foreground">2026.12.28 — 2027.01.07</p>
            <h2 className="text-xl font-semibold">{t(phase)}</h2>
            <p>
              {t('accounts')} × 2 · {t('keychains')} × 10
            </p>
            <p className="text-sm text-muted-foreground">{phase !== 'after' && t('rules')}</p>
            <div className="flex flex-wrap items-center gap-3">
              <Button
                onClick={() =>
                  openUrl(invite).catch(() => window.open(invite, '_blank', 'noopener'))
                }
              >
                {t('join')}
              </Button>
              {copyState === 'fail' && (
                <span className="text-xs text-muted-foreground">{t('failed')}</span>
              )}
              <Button
                variant="ghost"
                onClick={async () => {
                  try {
                    await navigator.clipboard.writeText(group)
                    setCopyState('ok')
                    setTimeout(() => setCopyState('idle'), 1600)
                  } catch {
                    setCopyState('fail')
                  }
                }}
              >
                <CopyActionIcon copied={copyState === 'ok'} flashMs={1600} />
                QQ {group}
              </Button>
            </div>
          </div>
        </section>
        <footer className="text-sm text-muted-foreground">
          <p className="border-t pt-5 leading-7">{t('letter')}</p>
          <p className="mt-2 text-right">Qomicex Team</p>
        </footer>
      </div>
    </PageShell>
  )
}

export function AnniversaryLayer() {
  const phase = useAnniversary((s) => s.phase)
  const enabled = useAnniversary((s) => s.enabled)
  const [seconds, setSeconds] = useState<number | null>(null)
  const t = useText()
  useEffect(() => {
    let timer: number
    function tick() {
      clearTimeout(timer)
      const now = Date.now()
      if (isAnniversaryPreview) {
        // 预览模式的阶段由人工切换，与真实日期无关；按日期边界调度会在边界过去后以非正延迟反复触发
        setSeconds(null)
        timer = window.setTimeout(tick, 3600000)
        return
      }
      const next = phaseAt(now)
      if (next !== useAnniversary.getState().phase) useAnniversary.setState({ phase: next })
      const delta = midnight - now
      setSeconds(delta <= 10000 && delta > -4000 ? Math.ceil(delta / 1000) : null)
      if (!next && now > midnight) return
      const boundary = !next
        ? start
        : delta > 10000
          ? midnight - 10000
          : delta > -4000
            ? now + 1000 - (now % 1000)
            : new Date(2027, 0, next === 'today' ? 2 : 8).getTime()
      timer = window.setTimeout(tick, Math.min(3600000, boundary - now))
    }
    tick()
    document.addEventListener('visibilitychange', tick)
    window.addEventListener('focus', tick)
    return () => {
      clearTimeout(timer)
      document.removeEventListener('visibilitychange', tick)
      window.removeEventListener('focus', tick)
    }
  }, [])
  useEffect(() => {
    if (seconds === 0) celebrate()
  }, [seconds])
  if (!phase || !enabled) return null
  return (
    <>
      <div className="first-sky pointer-events-none fixed inset-0" />
      <Celebration />
      {seconds !== null && (
        <div className="first-card pointer-events-none fixed left-1/2 top-12 z-50 -translate-x-1/2 rounded-xl p-4 text-3xl font-bold">
          {seconds > 0 ? seconds : t('happy')}
        </div>
      )}
    </>
  )
}

function Celebration() {
  const t = useText()
  const canvas = useRef<HTMLCanvasElement>(null)
  const replay = useAnniversary((s) => s.replay)
  const { pathname } = useLocation()
  const [motion, setMotion] = useState(readMotion)
  const [intro, show] = useState(false)
  useEffect(() => {
    const refresh = () => setMotion(readMotion())
    const observer = new MutationObserver(refresh)
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-anim-enabled', 'style'],
    })
    const media = window.matchMedia('(prefers-reduced-motion: reduce)')
    media.addEventListener('change', refresh)
    return () => {
      observer.disconnect()
      media.removeEventListener('change', refresh)
    }
  }, [])
  const handled = useRef(replay)
  useEffect(() => {
    if (!motion.enabled) {
      show(false)
      return
    }
    if (!isAnniversaryPreview && handled.current === replay && readPreference('qmx-1st-film'))
      return
    show(true)
  }, [motion.enabled, motion.multiplier, replay])
  useEffect(() => {
    if (intro || !motion.enabled || !canvas.current) return
    return drawSnow(canvas.current, motion.multiplier, pathname === '/')
  }, [intro, motion.enabled, motion.multiplier, pathname])
  if (!motion.enabled) return null
  return (
    <>
      {intro && (
        <FirstWinter
          t={t}
          speed={motion.multiplier}
          finish={() => {
            handled.current = replay
            show(false)
            savePreference('qmx-1st-film', '1')
          }}
        />
      )}
      {!intro && (
        <canvas aria-hidden ref={canvas} className="pointer-events-none fixed inset-0 z-40" />
      )}
    </>
  )
}

function drawSnow(canvas: HTMLCanvasElement, speed: number, festive: boolean) {
  const ctx = canvas.getContext('2d')
  if (!ctx) return
  const flakes = Array.from({ length: festive ? 28 : 0 }, () => [
    Math.random(),
    Math.random(),
    1 + Math.random() * 3,
  ])
  let frame = 0,
    last = performance.now(),
    time = 0,
    burst = -2000,
    next = 1800,
    // 新实例可能复用仍显示上一页画面的 Canvas，首次进入空闲时要先清掉
    dirty = true
  let x = 0,
    y = 0
  function fire() {
    burst = time
    x = canvas.width * (0.2 + Math.random() * 0.6)
    y = canvas.height * (0.2 + Math.random() * 0.45)
  }
  const stop = useAnniversary.subscribe((s, prev) => {
    if (s.burst !== prev.burst) fire()
  })
  const stopRunning = useRunningStore.subscribe((s, prev) => {
    if (
      s.instances !== prev.instances &&
      s.instances.some(
        (i) =>
          i.stage === 'running' &&
          !prev.instances.some((p) => p.instanceId === i.instanceId && p.stage === 'running'),
      )
    )
      fire()
  })
  function render(now: number) {
    if (!ctx || document.hidden) return
    frame = requestAnimationFrame(render)
    if (now - last < 32) return
    time += Math.min(80, now - last) / speed
    last = now
    const resized = canvas.width !== innerWidth || canvas.height !== innerHeight
    let age = (time - burst) / 1250
    const idle = flakes.length === 0 && age >= 1
    if (resized) {
      canvas.width = innerWidth
      canvas.height = innerHeight
    } else if (idle) {
      // 没有雪花也没有进行中的烟花时不逐帧重绘，避免空转占用主线程
      if (dirty) {
        ctx.clearRect(0, 0, innerWidth, innerHeight)
        dirty = false
      }
      return
    }
    ctx.clearRect(0, 0, innerWidth, innerHeight)
    dirty = !idle
    ctx.fillStyle = '#91d8ce'
    for (const [a, b, size] of flakes) {
      ctx.globalAlpha = 0.32 + 0.2 * Math.sin(time / 800 + a * 80)
      ctx.fillRect(
        a * innerWidth + 15 * Math.sin(time / 1800 + b * 10),
        (b * innerHeight + (size * time) / 120) % innerHeight,
        size,
        size,
      )
    }
    if (festive && time >= next) {
      fire()
      next = time + 11000
      age = 0
    }
    if (age >= 1) return
    ctx.globalAlpha = 1 - age
    for (let i = 0; i < 60; i++) {
      const r = Math.sqrt(age) * (70 + (i % 3) * 32)
      ctx.fillStyle = ['#f5cf79', '#36b893', '#e89b80'][i % 3]
      ctx.fillRect(x + Math.cos(i * 2.4) * r, y + Math.sin(i * 2.4) * r + age * age * 65, 5, 5)
    }
  }
  function resume() {
    cancelAnimationFrame(frame)
    render(performance.now())
  }
  resume()
  document.addEventListener('visibilitychange', resume)
  return () => {
    cancelAnimationFrame(frame)
    stop()
    stopRunning()
    document.removeEventListener('visibilitychange', resume)
  }
}
