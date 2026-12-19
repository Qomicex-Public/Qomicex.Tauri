// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { NavLink, useLocation } from 'react-router-dom'
import type { ReactNode } from 'react'
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import gsap from 'gsap'
import { Box, Compass, Download, FileText, Gamepad2, House, Menu, Network, Settings, User, type LucideIcon } from 'lucide-react'
import { Button, Tooltip } from './ui'
import { useHasRunningInstances } from '../stores/runningStore.ts'
import { useI18n } from '../i18n/index.tsx'
import { cn } from '../lib/utils.ts'
import { gpuVars, readMotion, sec } from '../lib/motion.ts'
import { useSlotContent } from '../plugins/slots.tsx'
import { useSidebarOrderStore } from '../stores/sidebarOrderStore.ts'
import { pluginEntryIds, sortByStoredOrder } from '../lib/sidebar-order.ts'
import { SidebarExpansionContext, loadSidebarExpanded, saveSidebarExpanded, useSidebarExpanded } from './sidebarExpansion.tsx'

const NAV_LINKS: readonly { to: string; key: string; icon: ReactNode; end?: boolean }[] = [
  { to: '/', key: 'home', icon: <House className="h-5 w-5" />, end: true },
  { to: '/instances', key: 'instances', icon: <Box className="h-5 w-5" /> },
  { to: '/downloads', key: 'downloads', icon: <Download className="h-5 w-5" /> },
  { to: '/accounts', key: 'accounts', icon: <User className="h-5 w-5" /> },
  { to: '/resource-center', key: 'resourceCenter', icon: <Compass className="h-5 w-5" /> },
  { to: '/connect', key: 'connect', icon: <Network className="h-5 w-5" />, end: true },
  { to: '/log-analysis', key: 'logAnalysis', icon: <FileText className="h-5 w-5" /> },
]

const NAV_LIST_ID = 'sidebar-nav'
/** 行内图标槽宽度：与收起态行宽一致，保证两种状态下图标 x 不变。
 *  短屏（< 560px 高，Android 横屏）行高 32px、图标 18px、点击热区靠宽度撑到 48px（issue #552）。 */
const ICON_SLOT = 'flex h-11 w-11 shrink-0 items-center justify-center [@media(max-height:560px)]:h-8 [@media(max-height:560px)]:w-12 [@media(max-height:560px)]:[&>svg]:h-[18px] [@media(max-height:560px)]:[&>svg]:w-[18px]'
const ROW_LABEL = 'min-w-0 flex-1 truncate whitespace-nowrap text-sm transition-opacity duration-200 anim-transition'
const ROW_INDICATOR = 'anim-indicator absolute left-0 top-1/2 w-0.5 -translate-y-1/2 rounded-r-full bg-primary'

export function ClassicNavItem({
  to,
  label,
  icon,
  end,
  active = true,
}: {
  to: string
  label: string
  icon: React.ReactNode
  end?: boolean
  active?: boolean
}) {
  const { expanded } = useSidebarExpanded()

  const link = (
    <NavLink
      to={to}
      end={end}
      aria-label={label}
      className={({ isActive }) =>
        cn(
          'relative flex h-11 items-center overflow-hidden rounded-lg transition-colors duration-200 anim-transition focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring [@media(max-height:560px)]:h-8',
          expanded ? 'w-full' : 'w-11 [@media(max-height:560px)]:w-12',
          isActive && active ? 'bg-primary/10 text-primary' : 'text-muted-foreground hover:bg-accent hover:text-foreground'
        )
      }
    >
      {({ isActive }) => (
        <>
          <span className={cn(ROW_INDICATOR, 'h-5', isActive && active ? 'scale-y-100 opacity-100' : 'scale-y-0 opacity-0')} />
          <span className={ICON_SLOT}>{icon}</span>
          <span aria-hidden className={cn(ROW_LABEL, expanded ? 'opacity-100' : 'opacity-0')}>
            {label}
          </span>
        </>
      )}
    </NavLink>
  )

  return (
    <li className="relative flex w-full justify-center">
      {expanded ? link : <Tooltip content={label} side="right">{link}</Tooltip>}
    </li>
  )
}

function BottomNavItem({ to, label, icon: IconComp, showPingDot }: { to: string; label: string; icon: LucideIcon; showPingDot?: boolean }) {
  const { expanded } = useSidebarExpanded()

  const link = (
    <NavLink
      to={to}
      aria-label={label}
      className={({ isActive }) =>
        cn(
          'relative flex h-9 items-center overflow-hidden rounded-lg transition-colors duration-200 anim-transition focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring [@media(max-height:560px)]:h-8',
          expanded ? 'w-full' : 'w-11 [@media(max-height:560px)]:w-12',
          isActive
            ? 'bg-primary/10 text-primary'
            : showPingDot
              ? 'text-green-500 hover:bg-green-500/10'
              : 'text-muted-foreground hover:bg-accent hover:text-foreground'
        )
      }
    >
      {({ isActive }) => (
        <>
          <span className={cn(ROW_INDICATOR, 'h-4', isActive ? 'scale-y-100 opacity-100' : 'scale-y-0 opacity-0')} />
          <span className="flex h-9 w-11 shrink-0 items-center justify-center [@media(max-height:560px)]:h-8 [@media(max-height:560px)]:w-12 [@media(max-height:560px)]:[&>span_svg]:h-[14px] [@media(max-height:560px)]:[&>span_svg]:w-[14px]">
            <span className="relative flex items-center justify-center">
              <IconComp className="h-4 w-4" />
              {showPingDot && (
                <span className="absolute -right-1 -top-1 h-2 w-2 rounded-full bg-green-500 animate-ping" />
              )}
            </span>
          </span>
          <span aria-hidden className={cn(ROW_LABEL, expanded ? 'opacity-100' : 'opacity-0')}>
            {label}
          </span>
        </>
      )}
    </NavLink>
  )

  return (
    <div className="relative flex w-full justify-center">
      {expanded ? link : <Tooltip content={label} side="right">{link}</Tooltip>}
    </div>
  )
}

export function ClassicSidebar() {
  const hasRunning = useHasRunningInstances()
  const { t } = useI18n()
  const location = useLocation()
  const [expanded, setExpanded] = useState(() => loadSidebarExpanded())
  const links = NAV_LINKS.map(l => ({ ...l, label: t(`layout.sidebar.${l.key}`) }))
  const order = useSidebarOrderStore((s) => s.order)
  const pluginRegistrations = useSlotContent('sidebar:bottom')
  const navRef = useRef<HTMLUListElement>(null)

  const applyExpanded = useCallback((next: boolean) => {
    setExpanded(next)
    saveSidebarExpanded(next)
  }, [])

  // 经典侧栏宽度暴露给 portal 悬浮层（如 BatchToolbar），卸载时清理避免残留偏移。
  useEffect(() => {
    document.documentElement.style.setProperty('--sidebar-w', expanded ? '13rem' : '4rem')
  }, [expanded])
  useEffect(() => () => {
    document.documentElement.style.removeProperty('--sidebar-w')
  }, [])

  const expansionValue = useMemo(
    () => ({ expanded, setExpanded: applyExpanded }),
    [expanded, applyExpanded]
  )

  const toggleLabel = expanded ? t('layout.sidebar.collapse') : t('layout.sidebar.expand')

  useEffect(() => {
    const el = navRef.current
    if (!el) return
    const motion = readMotion()
    if (!motion.enabled) return
    const children = Array.from(el.querySelectorAll('li'))
    gsap.fromTo(children,
      { opacity: 0, x: -8 },
      {
        opacity: 1,
        x: 0,
        duration: sec(250, motion),
        stagger: sec(30, motion),
        ease: 'power3.out',
        ...gpuVars(motion),
        clearProps: 'transform,opacity',
      }
    )
  }, [])

  const pluginIds = pluginEntryIds(pluginRegistrations)
  const activePlugin = pluginRegistrations.find((registration) => registration.route === location.pathname)
  const entries = sortByStoredOrder(
    [
      ...links.map((link) => ({
        id: link.key,
        node: <ClassicNavItem to={link.to} label={link.label} icon={link.icon} end={link.end} />,
      })),
      ...pluginRegistrations.map((registration, index) => ({
        id: pluginIds[index],
        node: registration.render({ active: registration === activePlugin }),
      })),
    ],
    order,
  )

  return (
    <nav
      className={cn(
        'anim-transition sidebar-expand-transition flex shrink-0 flex-col items-center overflow-hidden border-r border-border/50 bg-card/80 shadow-xl shadow-black/20 glass-surface classic-sidebar',
        expanded ? 'w-52' : 'w-16'
      )}
    >
      <div className="flex w-full shrink-0 flex-col items-center border-b border-border pb-3 pt-[18px] [@media(max-height:560px)]:hidden">
        <div className="flex h-8 w-8 items-center justify-center">
          <img src="/logo.svg" alt="Qomicex" className="h-full w-full rounded-lg object-cover" />
        </div>
      </div>

      <SidebarExpansionContext.Provider value={expansionValue}>
        <div className="flex w-full shrink-0 justify-start px-2.5 py-2 [@media(max-height:560px)]:px-1 [@media(max-height:560px)]:py-0.5">
          <span className={ICON_SLOT}>
            <Tooltip content={toggleLabel} side="right">
              <Button
                type="button"
                variant="ghost"
                size="icon"
                className="anim-transition [@media(max-height:560px)]:h-8 [@media(max-height:560px)]:w-8"
                onClick={() => applyExpanded(!expanded)}
                aria-label={toggleLabel}
                aria-expanded={expanded}
                aria-controls={NAV_LIST_ID}
              >
                <Menu className="h-4 w-4 [@media(max-height:560px)]:h-[18px] [@media(max-height:560px)]:w-[18px]" />
              </Button>
            </Tooltip>
          </span>
        </div>

        {/* min-h-0 + overflow-y-auto：导航列表自己滚，logo/折叠按钮/底部入口固定 (issue #552)。
            短屏行高 32px + 图标 18px + 间距 0，9 个入口 + 折叠按钮一屏放完（无滚动条）。 */}
        <ul id={NAV_LIST_ID} ref={navRef} className="flex min-h-0 w-full flex-1 flex-col items-center gap-0.5 overflow-y-auto px-2.5 py-2 [@media(max-height:560px)]:gap-0 [@media(max-height:560px)]:px-1 [@media(max-height:560px)]:py-0.5">
          {entries.map((entry) => (
            <Fragment key={entry.id}>{entry.node}</Fragment>
          ))}
        </ul>

        <div className="flex w-full shrink-0 flex-col items-center gap-1 border-t border-border px-2.5 py-2 pb-4 [@media(max-height:560px)]:gap-0 [@media(max-height:560px)]:px-1 [@media(max-height:560px)]:py-0.5 [@media(max-height:560px)]:pb-[calc(0.125rem+env(safe-area-inset-bottom,0px))]">
          <BottomNavItem to="/running" label={t('layout.sidebar.running')} icon={Gamepad2} showPingDot={hasRunning} />
          <BottomNavItem to="/settings" label={t('layout.sidebar.settings')} icon={Settings} />
        </div>
      </SidebarExpansionContext.Provider>
    </nav>
  )
}
