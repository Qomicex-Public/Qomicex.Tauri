// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { NavLink, useLocation } from 'react-router-dom'
import type { ReactNode } from 'react'
import { Fragment, useEffect, useLayoutEffect, useRef, useState } from 'react'
import gsap from 'gsap'
import { Box, Compass, Download, FileText, Gamepad2, House, Network, RefreshCw, Settings, User, type LucideIcon } from 'lucide-react'
import { Button, Tooltip } from './ui'
import { ClassicNavItem, ClassicSidebar } from './ClassicSidebar.tsx'
import { useSidebarStyle } from '../hooks/useSidebarStyle.ts'
import { queueGlassRepaint } from '../hooks/useGlassRepaint.ts'
import { loadSettings } from '../api/settings.ts'
import { useHasRunningInstances } from '../stores/runningStore.ts'
import { useI18n } from '../i18n/index.tsx'
import { cn } from '../lib/utils.ts'
import { gpuVars, readMotion, sec } from '../lib/motion.ts'
import { useSlotContent } from '../plugins/slots.tsx'
import { useSidebarOrderStore } from '../stores/sidebarOrderStore.ts'
import { pluginEntryIds, sortByStoredOrder } from '../lib/sidebar-order.ts'
import { AnniversaryLogo } from '../components/Anniversary.tsx'

export interface NavLinkDef {
  to: string
  key: 'home' | 'instances' | 'downloads' | 'accounts' | 'resourceCenter' | 'connect' | 'logAnalysis'
  icon: ReactNode
  end?: boolean
}

export const NAV_LINKS: readonly NavLinkDef[] = [
  { to: '/', key: 'home', icon: <House className="h-5 w-5" />, end: true },
  { to: '/instances', key: 'instances', icon: <Box className="h-5 w-5" /> },
  { to: '/downloads', key: 'downloads', icon: <Download className="h-5 w-5" /> },
  { to: '/accounts', key: 'accounts', icon: <User className="h-5 w-5" /> },
  { to: '/resource-center', key: 'resourceCenter', icon: <Compass className="h-5 w-5" /> },
  { to: '/connect', key: 'connect', icon: <Network className="h-5 w-5" />, end: true },
  { to: '/log-analysis', key: 'logAnalysis', icon: <FileText className="h-5 w-5" /> },
]

/** 主导航列表 id */
const NAV_LIST_ID = 'sidebar-nav'

/**
 * 胶囊侧边栏的图标块：固定 48px 圆角方块，只放图标，名称走 tooltip。
 * 配色跟随主题表面：容器底色走 glass-surface 跟随组件材质设置，选中块用主题色
 * --primary，图标走 muted-foreground / accent，与原侧边栏同一套 token。
 * 选中块由列表内的滑动指示块绘制（见 Sidebar），链接本身只换图标色；
 * 底部两项不在滑动列表内，选中时直接铺底。
 */
const TILE =
  'relative z-10 flex h-12 w-12 items-center justify-center rounded-2xl anim-tap focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [@media(max-height:560px)]:h-8 [@media(max-height:560px)]:w-11'

/** tooltip 用主题 popover 配色，只把圆角改成全圆角 */
const TOOLTIP_CLASS = 'rounded-full border-border/60 bg-popover px-3 py-1 text-[13px] font-medium text-popover-foreground shadow-xl shadow-black/20'

/** 插件菜单项按设置里的侧边栏样式渲染对应形态。 */
export function NavItem({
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
  /** 同一路由有多个插件入口时，只有被选中的那个为 true。 */
  active?: boolean
}) {
  const style = useSidebarStyle()
  if (style === 'classic') return <ClassicNavItem to={to} label={label} icon={icon} end={end} active={active} />
  return <CapsuleNavItem to={to} label={label} icon={icon} end={end} active={active} />
}

function CapsuleNavItem({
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
  return (
    <li className="flex w-full justify-center">
      <Tooltip content={label} side="right" delay={150} className={TOOLTIP_CLASS}>
        <NavLink
          to={to}
          end={end}
          aria-label={label}
          className={({ isActive }) =>
            cn(
              TILE,
              isActive && active
                ? 'text-primary-foreground'
                : 'text-muted-foreground hover:bg-accent hover:text-foreground'
            )
          }
        >
          {icon}
        </NavLink>
      </Tooltip>
    </li>
  )
}

function BottomNavItem({ to, label, icon: IconComp, showPingDot }: { to: string; label: string; icon: LucideIcon; showPingDot?: boolean }) {
  return (
    <div className="flex w-full justify-center">
      <Tooltip content={label} side="right" delay={150} className={TOOLTIP_CLASS}>
        <NavLink
          to={to}
          aria-label={label}
          className={({ isActive }) =>
            cn(
              TILE,
              isActive
                ? 'bg-primary text-primary-foreground'
                : showPingDot
                  ? 'text-green-500 hover:bg-green-500/10'
                  : 'text-muted-foreground hover:bg-accent hover:text-foreground'
            )
          }
        >
          <span className="relative flex items-center justify-center">
            <IconComp className="h-5 w-5" />
            {showPingDot && (
              <span className="absolute -right-1.5 -top-1.5 h-2 w-2 rounded-full bg-green-500 animate-ping" />
            )}
          </span>
        </NavLink>
      </Tooltip>
    </div>
  )
}

export default function Sidebar() {
  const style = useSidebarStyle()
  const { t } = useI18n()
  if (style === 'loading') return null
  if (style === 'failed') {
    return (
      <nav className="flex w-16 shrink-0 flex-col items-center justify-center border-r border-border/50 bg-card/80">
        <Tooltip content={t('common.retry')} side="right">
          <Button type="button" variant="ghost" size="icon" aria-label={t('common.retry')} onClick={() => void loadSettings()}>
            <RefreshCw className="h-4 w-4" />
          </Button>
        </Tooltip>
      </nav>
    )
  }
  return style === 'classic' ? <ClassicSidebar /> : <CapsuleSidebar />
}

function CapsuleSidebar() {
  const hasRunning = useHasRunningInstances()
  const { t } = useI18n()
  const location = useLocation()
  const links = NAV_LINKS.map(l => ({ ...l, label: t(`layout.sidebar.${l.key}`) }))
  const order = useSidebarOrderStore((s) => s.order)
  const pluginRegistrations = useSlotContent('sidebar:bottom')
  const navRef = useRef<HTMLElement>(null)
  const listRef = useRef<HTMLUListElement>(null)
  // 选中块在列表内的纵向位置；null 表示当前路由不在主导航里（选中块隐藏）。
  const [indicatorY, setIndicatorY] = useState<number | null>(null)
  // 首帧定位不带过渡，避免选中块从列表顶部滑下来；定位后下一帧再打开。
  const [indicatorReady, setIndicatorReady] = useState(false)

  // 侧边栏占位宽度暴露为 --sidebar-w（胶囊 4.25rem + 左边距 0.75rem），供 portal 到
  // body 的悬浮层（如 BatchToolbar）相对内容区水平居中，而不是相对整个视口。
  useEffect(() => {
    document.documentElement.style.setProperty('--sidebar-w', '5rem')
    return () => {
      document.documentElement.style.removeProperty('--sidebar-w')
    }
  }, [])

  // 短屏（< 560px 高）隐藏胶囊饰条，贴合 issue #552 的短屏一屏放下。
  const [compact, setCompact] = useState(() => window.matchMedia('(max-height: 560px)').matches)
  useEffect(() => {
    const mq = window.matchMedia('(max-height: 560px)')
    const onChange = () => setCompact(mq.matches)
    mq.addEventListener('change', onChange)
    return () => mq.removeEventListener('change', onChange)
  }, [])

  // 胶囊入场：根节点是 glass-surface，自身只做 opacity；x 位移落在子元素上，
  // 否则 transform 期间 WebView2 停止重采样 backdrop，模糊会在动画后突现（动画规范 4.1）。
  useEffect(() => {
    const el = navRef.current
    if (!el) return
    const motion = readMotion()
    if (!motion.enabled) return

    gsap.fromTo(el,
      { opacity: 0 },
      {
        opacity: 1,
        duration: sec(350, motion),
        ease: 'power3.out',
        clearProps: 'opacity',
        onComplete: () => queueGlassRepaint(),
      }
    )
    gsap.fromTo(el.children,
      { x: -16 },
      {
        x: 0,
        duration: sec(350, motion),
        ease: 'power3.out',
        ...gpuVars(motion),
        clearProps: 'transform',
      }
    )
  }, [])

  const pluginIds = pluginEntryIds(pluginRegistrations)
  // 同一路由的多个插件菜单项只有第一个高亮并承载滑动选中块，其余保持普通态，
  // 否则它们会拿到选中前景色却压在胶囊底色上（浅色主题下不可读）。
  const activePlugin = pluginRegistrations.find((registration) => registration.route === location.pathname)
  const entries = sortByStoredOrder(
    [
      ...links.map((link) => ({
        id: link.key,
        node: <CapsuleNavItem to={link.to} label={link.label} icon={link.icon} end={link.end} />,
      })),
      ...pluginRegistrations.map((registration, index) => ({
        id: pluginIds[index],
        node: registration.render({ active: registration === activePlugin }),
      })),
    ],
    order,
  )
  const entriesKey = entries.map((entry) => entry.id).join('\n')

  // 选中块跟随当前路由的链接位置；顺序变化（设置里拖动排序）与窗口尺寸变化时重新量。
  useLayoutEffect(() => {
    const measure = () => {
      const list = listRef.current
      const active = list?.querySelector<HTMLElement>('[aria-current="page"]')
      setIndicatorY(active ? active.offsetTop : null)
    }
    measure()
    window.addEventListener('resize', measure)
    return () => window.removeEventListener('resize', measure)
  }, [location.pathname, entriesKey])

  useEffect(() => {
    if (indicatorY === null || indicatorReady) return
    const raf = requestAnimationFrame(() => setIndicatorReady(true))
    return () => cancelAnimationFrame(raf)
  }, [indicatorY, indicatorReady])

  return (
    <nav
      ref={navRef}
      className="relative z-20 my-3 ml-3 flex w-[4.25rem] shrink-0 flex-col items-center rounded-[2rem] bg-card py-3 text-card-foreground shadow-2xl shadow-black/30 transition-colors duration-300 anim-transition glass-surface capsule-sidebar [@media(max-height:560px)]:my-1 [@media(max-height:560px)]:ml-1 [@media(max-height:560px)]:py-1"
    >
      {!compact && (
        <div className="flex h-12 w-12 items-center justify-center">
          <AnniversaryLogo />
        </div>
      )}

      <ul
        id={NAV_LIST_ID}
        ref={listRef}
        className="relative mt-2 flex min-h-0 w-full flex-1 flex-col items-center gap-1 overflow-y-auto overflow-x-hidden px-2 py-1 [@media(max-height:560px)]:gap-0.5 [@media(max-height:560px)]:py-0.5 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
      >
        <span
          aria-hidden
          className={cn(
            'anim-indicator pointer-events-none absolute left-1/2 top-0 h-12 w-12 rounded-2xl bg-primary [@media(max-height:560px)]:h-8 [@media(max-height:560px)]:w-11',
            indicatorY === null ? 'opacity-0' : 'opacity-100'
          )}
          style={{
            transform: `translate(-50%, ${indicatorY ?? 0}px)`,
            ...(indicatorReady ? {} : { transition: 'none' }),
          }}
        />
        {entries.map((entry) => (
          <Fragment key={entry.id}>{entry.node}</Fragment>
        ))}
      </ul>

      <div className="flex w-full shrink-0 flex-col items-center gap-1 px-2 pt-1">
        <span aria-hidden className="mb-1 h-px w-6 bg-border" />
        <BottomNavItem to="/running" label={t('layout.sidebar.running')} icon={Gamepad2} showPingDot={hasRunning} />
        <BottomNavItem to="/settings" label={t('layout.sidebar.settings')} icon={Settings} />
      </div>
    </nav>
  )
}
