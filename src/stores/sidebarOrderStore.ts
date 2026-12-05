// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { create } from 'zustand'

const SIDEBAR_ORDER_KEY = 'qomicex.sidebar.order'

/** 非法/损坏的 localStorage 值一律回落到空数组（= 默认顺序）。 */
function loadOrder(): string[] {
  try {
    const raw = localStorage.getItem(SIDEBAR_ORDER_KEY)
    if (!raw) return []
    const parsed: unknown = JSON.parse(raw)
    return Array.isArray(parsed) && parsed.every((id) => typeof id === 'string') ? parsed : []
  } catch {
    return []
  }
}

interface SidebarOrderState {
  order: string[]
  /** 写入失败返回 false，由设置页提示；内存顺序仍会生效。 */
  setOrder: (order: string[]) => boolean
  reset: () => boolean
}

export const useSidebarOrderStore = create<SidebarOrderState>((set) => ({
  order: loadOrder(),
  setOrder: (order) => {
    set({ order })
    try {
      localStorage.setItem(SIDEBAR_ORDER_KEY, JSON.stringify(order))
      return true
    } catch {
      /* 隐私模式 / 配额满：内存顺序仍生效，持久化由调用方提示 */
      return false
    }
  },
  reset: () => {
    set({ order: [] })
    try {
      localStorage.removeItem(SIDEBAR_ORDER_KEY)
      return true
    } catch {
      return false
    }
  },
}))

// 其他渲染器（多窗口 / 多标签页）写入后同步，避免各自基于旧顺序继续覆盖。
// 用 window 上的标记防止 Vite HMR 重复注册。
if (typeof window !== 'undefined') {
  const host = window as typeof window & { __qomicexSidebarOrderSync?: boolean }
  if (!host.__qomicexSidebarOrderSync) {
    host.__qomicexSidebarOrderSync = true
    window.addEventListener('storage', (event) => {
      if (event.key === null || event.key === SIDEBAR_ORDER_KEY) {
        useSidebarOrderStore.setState({ order: loadOrder() })
      }
    })
  }
}
