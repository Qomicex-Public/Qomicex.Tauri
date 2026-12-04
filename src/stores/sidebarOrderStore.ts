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
  setOrder: (order: string[]) => void
  reset: () => void
}

export const useSidebarOrderStore = create<SidebarOrderState>((set) => ({
  order: loadOrder(),
  setOrder: (order) => {
    set({ order })
    try {
      localStorage.setItem(SIDEBAR_ORDER_KEY, JSON.stringify(order))
    } catch {
      /* 忽略隐私模式写入失败 */
    }
  },
  reset: () => {
    set({ order: [] })
    try {
      localStorage.removeItem(SIDEBAR_ORDER_KEY)
    } catch {
      /* 同上 */
    }
  },
}))
