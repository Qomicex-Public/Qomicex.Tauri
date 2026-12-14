// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { createContext, useContext, useState, useCallback, useEffect, type ReactNode } from 'react'
import { ApiError } from '../../api/client.ts'
import { useRunningActions } from '../../contexts/RunningContext.tsx'
import { useInstancesStore } from '../../stores/instancesStore.ts'
import { useAccountsStore } from '../../stores/accountsStore.ts'
import { useRequireDefaultAccount } from '../../hooks/useRequireDefaultAccount.ts'
import { useI18n } from '../../i18n/index.tsx'
import type { GameInstance, Account } from '../../types/index.ts'

export type WidgetId =
  | 'watermark'
  | 'account'
  | 'announcements'
  | 'instance'
  | 'launch'
  | `plugin:${string}`
  | `custom:${string}`

export interface WidgetLayoutItem {
  i: string
  x: number
  y: number
  w: number
  h: number
  hidden?: boolean
}

export interface WidgetDefinition {
  id: WidgetId
  defaultLayout: { x: number; y: number; w: number; h: number }
  minW?: number
  minH?: number
  maxW?: number
  maxH?: number
}

export const DEFAULT_WIDGETS: WidgetDefinition[] = [
  // 桌面默认：4 列、8 行画布（实例贴底）
  { id: 'watermark', defaultLayout: { x: 1, y: 2, w: 2, h: 4 }, minW: 1, minH: 1, maxW: 4, maxH: 6 },
  { id: 'account', defaultLayout: { x: 3, y: 0, w: 1, h: 1 }, minW: 1, minH: 1, maxH: 3 },
  { id: 'instance', defaultLayout: { x: 0, y: 7, w: 4, h: 1 }, minW: 1, minH: 1, maxH: 2 },
  { id: 'announcements', defaultLayout: { x: 3, y: 1, w: 1, h: 2 }, minW: 1, minH: 1, maxH: 3 },
]

/** 画布列数：桌面 4 列；短屏 8 列，让右列卡片占 3/8（约 193px，为 4 列时 262px 的 74%）。 */
export const DASHBOARD_COLS = 4
export const COMPACT_DASHBOARD_COLS = 8

/** 短屏判定（<560px 高，Android 横屏）。默认坐标、列数、行数下限共用这一个口径。 */
export function isCompactDashboard(): boolean {
  return typeof window !== 'undefined' && window.matchMedia('(max-height: 560px)').matches
}

/** 短屏（8 列）默认坐标：4 行画布，水印占左半（4/8），账户/公告在右列（3/8），实例整行。 */
const COMPACT_DEFAULT_LAYOUT: Record<string, { x: number; y: number; w: number; h: number }> = {
  watermark: { x: 0, y: 0, w: 4, h: 2 },
  account: { x: 4, y: 0, w: 3, h: 1 },
  announcements: { x: 4, y: 1, w: 3, h: 2 },
  instance: { x: 0, y: 3, w: 8, h: 1 },
}

const STORAGE_KEY = 'qomicex.dashboard.layout.v3'

/** 只在没有已存布局（首次启动 / 重置布局）时决定用哪套默认坐标；已有存储一律不覆盖。 */
function defaultLayoutItems(): WidgetLayoutItem[] {
  const compact = isCompactDashboard()
  return DEFAULT_WIDGETS.map((d) => {
    const pos = (compact ? COMPACT_DEFAULT_LAYOUT[d.id] : undefined) ?? d.defaultLayout
    return { i: d.id, x: pos.x, y: pos.y, w: pos.w, h: pos.h }
  })
}

/** 旧版本存储键 → 当前键迁移（升键时不丢用户已编辑的布局） */
const LEGACY_STORAGE_KEYS = ['qomicex.dashboard.layout.v2', 'qomicex.dashboard.layout.v1']

function loadLayout(): WidgetLayoutItem[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (raw) {
      const parsed = JSON.parse(raw) as WidgetLayoutItem[]
      if (Array.isArray(parsed)) return parsed
    }
    for (const legacyKey of LEGACY_STORAGE_KEYS) {
      const legacyRaw = localStorage.getItem(legacyKey)
      if (!legacyRaw) continue
      try {
        const legacy = JSON.parse(legacyRaw) as WidgetLayoutItem[]
        if (Array.isArray(legacy)) {
          localStorage.setItem(STORAGE_KEY, JSON.stringify(legacy))
          return legacy
        }
      } catch { /* 忽略损坏的旧数据 */ }
    }
  } catch { /* ignore */ }
  return defaultLayoutItems()
}

function persist(l: WidgetLayoutItem[]) {
  try { localStorage.setItem(STORAGE_KEY, JSON.stringify(l)) } catch { /* ignore */ }
}

interface DashboardContextValue {
  defaultInstance: GameInstance | null
  defaultAccount: Account | null
  refresh: () => void
  launch: (instance: GameInstance) => Promise<void>
  showMicrosoftReauth: boolean
  setShowMicrosoftReauth: (v: boolean) => void
  needsAccount: ReturnType<typeof useRequireDefaultAccount>['needsAccount']
  resolveAccountCheck: () => Promise<boolean>
  showNoAccount: boolean
  showSelectAccount: boolean
  handleAddAccount: () => void
  handleGoToAccounts: () => void
  handleCancelNoAccount: () => void
  handleCancelSelect: () => void
  handleSelectAccount: (account: Account) => void
  layout: WidgetLayoutItem[]
  setLayout: (l: WidgetLayoutItem[]) => void
  editing: boolean
  setEditing: (v: boolean) => void
  hiddenWidgets: WidgetId[]
  hideWidget: (id: WidgetId) => void
  restoreWidget: (id: WidgetId) => void
  resetLayout: () => void
}

const DashboardContext = createContext<DashboardContextValue | null>(null)

export function useDashboard() {
  const ctx = useContext(DashboardContext)
  if (!ctx) throw new Error('useDashboard must be used within DashboardProvider')
  return ctx
}

export function DashboardProvider({ children }: { children: ReactNode }) {
  const { t } = useI18n()
  const { launchInstance, showLaunchError } = useRunningActions()
  const defaultInstance = useInstancesStore((s) => s.defaultInstance)
  const defaultAccount = useAccountsStore((s) => s.defaultAccount)
  const [showMicrosoftReauth, setShowMicrosoftReauth] = useState(false)
  const [layout, setLayoutState] = useState<WidgetLayoutItem[]>(loadLayout)
  const [editing, setEditing] = useState(false)
  const accountCheck = useRequireDefaultAccount()

  // 默认实例/账户由 store 持有：仪表盘切回来自动是最新值，不再各拉一次
  const refresh = useCallback(() => {
    void useInstancesStore.getState().refresh()
    void useAccountsStore.getState().refresh()
  }, [])

  useEffect(() => { refresh() }, [refresh])

  const launch = useCallback(async (inst: GameInstance) => {
    if (accountCheck.needsAccount) {
      const ok = await accountCheck.resolve()
      if (!ok) return
    }
    try {
      await launchInstance(inst.id, inst.name, { path: inst.javaPath, gameVersion: inst.gameVersion, gameDir: inst.gameDir })
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e)
      const code = e instanceof ApiError ? e.code : ''
      if (msg.includes('TOKEN_EXPIRED') || msg.includes('invalid_grant') || msg.includes('AADSTS70008') || code.includes('TOKEN_EXPIRED')) {
        setShowMicrosoftReauth(true)
        return
      }
      if (code.includes('NETWORK_ERROR')) {
        showLaunchError(t('running.launchFailedTitle'), t('errors.networkError'))
        return
      }
      showLaunchError(t('running.launchFailedTitle'), e instanceof Error ? e.message : String(e))
    }
  }, [accountCheck, launchInstance, showLaunchError, t])

  const setLayout = useCallback((l: WidgetLayoutItem[]) => {
    setLayoutState(l)
    persist(l)
  }, [])

  const hideWidget = useCallback((id: WidgetId) => {
    setLayoutState(prev => {
      const next = prev.map(it => it.i === id ? { ...it, hidden: true } : it)
      persist(next)
      return next
    })
  }, [])

  const restoreWidget = useCallback((id: WidgetId) => {
    setLayoutState(prev => {
      const next = prev.map(it => it.i === id ? { ...it, hidden: false } : it)
      persist(next)
      return next
    })
  }, [])

  const resetLayout = useCallback(() => {
    const fresh = defaultLayoutItems()
    setLayoutState(fresh)
    persist(fresh)
  }, [])

  const hiddenWidgets = layout.filter(it => it.hidden).map(it => it.i as WidgetId)

  return (
    <DashboardContext.Provider value={{
      defaultInstance, defaultAccount, refresh, launch,
      showMicrosoftReauth, setShowMicrosoftReauth,
      needsAccount: accountCheck.needsAccount,
      resolveAccountCheck: accountCheck.resolve,
      showNoAccount: accountCheck.showNoAccount,
      showSelectAccount: accountCheck.showSelectAccount,
      handleAddAccount: accountCheck.handleAddAccount,
      handleGoToAccounts: accountCheck.handleGoToAccounts,
      handleCancelNoAccount: accountCheck.handleCancelNoAccount,
      handleCancelSelect: accountCheck.handleCancelSelect,
      handleSelectAccount: accountCheck.handleSelectAccount,
      layout, setLayout, editing, setEditing,
      hiddenWidgets, hideWidget, restoreWidget, resetLayout,
    }}>
      {children}
    </DashboardContext.Provider>
  )
}

export interface WidgetSize {
  w: number
  h: number
}

const WidgetSizeContext = createContext<WidgetSize>({ w: 2, h: 1 })

export function useWidgetSize(): WidgetSize {
  return useContext(WidgetSizeContext)
}

export function WidgetSizeProvider({ size, children }: { size: WidgetSize; children: ReactNode }) {
  return <WidgetSizeContext.Provider value={size}>{children}</WidgetSizeContext.Provider>
}
