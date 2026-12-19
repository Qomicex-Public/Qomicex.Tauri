// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useRef, useEffect, useLayoutEffect, Fragment, type ReactNode } from 'react'
import { cn } from '../lib/cn.js'
import gsap from 'gsap'
import { readAnimConfig } from '../lib/anim.js'

export interface Tab {
  id: string
  label: string
  icon?: ReactNode
  disabled?: boolean
  /** 右侧计数（如筛选结果数量）。仅在有值时渲染。 */
  count?: number
  /**
   * 分组名。与上一个 tab 的分组不同时，在本 tab 之前渲染分组标题。
   * 仅 `orientation="vertical"` 生效（横向栏用分组会挤成两行）。
   */
  group?: string
}

export function Tabs({ tabs, activeTab, onChange, className, orientation = 'horizontal' }: {
  tabs: Tab[]
  activeTab: string
  onChange: (id: string) => void
  className?: string
  orientation?: 'horizontal' | 'vertical'
}) {
  const indicatorRef = useRef<HTMLDivElement>(null)
  const tabsRef = useRef<Map<string, HTMLButtonElement>>(new Map())
  const containerRef = useRef<HTMLDivElement>(null)
  const vertical = orientation === 'vertical'

  // 侧边二级导航：逐个从左侧滑入（PCL 的左栏效果）。
  // 只在竖排时启用；横排 tab 用指示器位移表达切换，不再逐项入场。
  useLayoutEffect(() => {
    if (!vertical) return
    const container = containerRef.current
    if (!container) return
    const { enabled, multiplier } = readAnimConfig()
    if (!enabled) return
    const buttons = Array.from(container.querySelectorAll('button'))
    if (buttons.length === 0) return
    gsap.set(buttons, { x: -8, opacity: 0 })
    const tween = gsap.to(buttons, {
      x: 0,
      opacity: 1,
      duration: 0.13 * multiplier,
      // 间隔要明显短于条目自身时长：实例详情有 9 个导航项，
      // 80ms 的级联会在内容区块播完后才收尾，改成 45ms 仍保留逐项感。
      stagger: 0.045 * multiplier,
      ease: 'power3.out',
      paused: true,
      onComplete: () => gsap.set(buttons, { clearProps: 'transform,opacity' }),
    })
    // 等两帧再播：第一帧用于布局与首屏 backdrop 采样，动画不会被长帧拖成「卡一下」
    const rafIds: number[] = []
    let cancelled = false
    rafIds.push(requestAnimationFrame(() => {
      rafIds.push(requestAnimationFrame(() => { if (!cancelled) tween.play(0) }))
    }))
    return () => {
      cancelled = true
      rafIds.forEach((id) => cancelAnimationFrame(id))
      tween.kill()
      gsap.set(buttons, { clearProps: 'transform,opacity' })
    }
  }, [vertical])

  useEffect(() => {
    const activeEl = tabsRef.current.get(activeTab)
    const indicator = indicatorRef.current
    if (activeEl && indicator) {
      // offsetTop/Left 相对 offsetParent（本容器，已 relative），故竖排/横排共用；
      // 分组标题会推低后续按钮，offsetTop 自动包含该偏移。
      // 位置用 transform（不触发重排），宽高仍走 transition。
      indicator.style.transform = `translate(${activeEl.offsetLeft}px, ${activeEl.offsetTop}px)`
      indicator.style.width = `${activeEl.offsetWidth}px`
      indicator.style.height = `${activeEl.offsetHeight}px`
      // 横排可横向滚动：选中项若在可视区外（插件深链切换标签），只滚容器自身——
      // scrollIntoView 会连同所有祖先一起滚，分页重建 tabs 时会把页面拉回筛选栏。
      if (!vertical) {
        const container = containerRef.current
        if (container) {
          const pad = 8
          const left = activeEl.offsetLeft
          const right = left + activeEl.offsetWidth
          const viewLeft = container.scrollLeft
          const viewRight = viewLeft + container.clientWidth
          if (left - pad < viewLeft) container.scrollLeft = Math.max(0, left - pad)
          else if (right + pad > viewRight) container.scrollLeft = right + pad - container.clientWidth
        }
      }
    }
  }, [activeTab, tabs, vertical])

  return (
    <div ref={containerRef} className={cn(
      'relative flex min-w-0 gap-0.5',
      // 横排：自带横向滚动（长标签不撑宽整页，滚动条沿用 index.css 的弱化样式）+
      // p-1 给按钮留出焦点轮廓（overflow 会裁掉 outline）；指示器按 offset 定位，参考系同为
      // padding 边，对齐不变。
      // 竖排：不滚、不加内边距，标签保持可换行（插件设置页的插件名较长）。
      vertical ? 'flex-col' : 'flex-row overflow-x-auto p-1',
      className
    )}>
      <div
        ref={indicatorRef}
        className="anim-indicator absolute left-0 top-0 rounded-lg bg-primary/10"
        style={{ transform: 'translate(0, 0)', width: 0, height: 0 }}
      />
      {tabs.map((tab, i) => {
        // 竖排且分组名变化时插入分组标题（首个分组用 pt-0，避免顶部多余留白）
        const showGroup = vertical && !!tab.group && tab.group !== tabs[i - 1]?.group
        const isActive = activeTab === tab.id
        return (
          <Fragment key={tab.id}>
            {showGroup && (
              <div className={cn(
                'px-3 pb-1 text-[11px] font-medium tracking-wide text-muted-foreground/60',
                i === 0 ? 'pt-0' : 'pt-3'
              )}>
                {tab.group}
              </div>
            )}
            <button
              disabled={tab.disabled}
              ref={(el) => { if (el) tabsRef.current.set(tab.id, el) }}
              onClick={() => onChange(tab.id)}
              className={cn(
                'flex items-center gap-2.5 rounded-lg px-3.5 py-2.5 text-left text-sm transition-all duration-200 relative z-10',
                // 只有横排标签不换行；竖排（设置页二级导航、插件名）保持可换行
                vertical ? '' : 'whitespace-nowrap',
                isActive
                  ? 'font-medium text-primary'
                  : 'text-muted-foreground hover:bg-accent hover:text-foreground',
                tab.disabled && 'cursor-not-allowed opacity-40 hover:bg-transparent hover:text-muted-foreground'
              )}
            >
              {tab.icon}
              {tab.label}
              {typeof tab.count === 'number' && (
                <span className={cn(
                  'text-xs tabular-nums',
                  isActive ? 'text-primary/70' : 'text-muted-foreground/60'
                )}>
                  {tab.count}
                </span>
              )}
            </button>
          </Fragment>
        )
      })}
    </div>
  )
}

export function TabContent({ activeTab, tabId, children, className, direction = 'horizontal' }: {
  activeTab: string
  tabId: string
  children: ReactNode
  className?: string
  /** 内容出现方向：横排 tab 从下、竖排 tab 从右 */
  direction?: 'horizontal' | 'vertical'
}) {
  const ref = useRef<HTMLDivElement>(null)
  const active = activeTab === tabId
  const wasActiveRef = useRef(active)
  const mountedRef = useRef(false)

  useLayoutEffect(() => {
    const wasActive = wasActiveRef.current
    wasActiveRef.current = active
    const el = ref.current
    if (!mountedRef.current) {
      mountedRef.current = true
      return
    }
    if (!active || !el || wasActive) return
    const { enabled, multiplier } = readAnimConfig()
    if (!enabled) return
    // 设置区块自带逐块错开入场（SettingSection），外层再动会让 opacity 相乘。
    if (el.querySelector('[data-setting-section]')) return

    // 玻璃祖先不能做 transform，否则 WebView2 停止重采样 backdrop（动画规范 4.1）。
    const glass = el.matches('.glass-surface, [data-liquid-glass]')
      || !!el.querySelector('.glass-surface, [data-liquid-glass]')
    const from = glass
      ? { opacity: 0 }
      : direction === 'vertical' ? { opacity: 0, x: 16 } : { opacity: 0, y: 8 }
    const to = glass
      ? { opacity: 1 }
      : direction === 'vertical' ? { opacity: 1, x: 0 } : { opacity: 1, y: 0 }

    const tween = gsap.fromTo(el, from, {
      ...to,
      duration: 0.2 * multiplier,
      ease: 'power3.out',
      clearProps: glass ? 'opacity' : 'transform,opacity',
    })
    return () => {
      tween.kill()
      gsap.set(el, { clearProps: 'transform,opacity' })
    }
  }, [active, direction])

  if (!active) return null

  return (
    <div ref={ref} className={className}>
      {children}
    </div>
  )
}
