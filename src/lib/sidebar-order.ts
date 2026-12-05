// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/** 侧边栏排序只需一个稳定 id：内置项用导航 key，插件项用 `plugin:*`。 */
export interface SidebarOrderEntry {
  id: string
}

/**
 * 按持久化顺序排序。持久化列表里没有的条目（新内置项 / 新插件）保持输入顺序
 * 追加到末尾；持久化列表里已失效的 id 忽略。
 */
export function sortByStoredOrder<T extends SidebarOrderEntry>(
  entries: readonly T[],
  order: readonly string[],
): T[] {
  const rank = new Map<string, number>()
  order.forEach((id, index) => {
    if (!rank.has(id)) rank.set(id, index)
  })

  const known: T[] = []
  const unknown: T[] = []
  for (const entry of entries) {
    if (rank.has(entry.id)) known.push(entry)
    else unknown.push(entry)
  }
  known.sort((a, b) => rank.get(a.id)! - rank.get(b.id)!)
  return [...known, ...unknown]
}

/**
 * 把 `movingId` 插入到移除自身后的第 `insertAt` 个位置。
 * 拖动与上下移都用：目标位置按「移除被拖项后的列表」计算，避免下标随自身位移漂移。
 */
export function moveToIndex(order: readonly string[], movingId: string, insertAt: number): string[] {
  if (!order.includes(movingId)) return [...order]
  const rest = order.filter((id) => id !== movingId)
  const clamped = Math.max(0, Math.min(insertAt, rest.length))
  rest.splice(clamped, 0, movingId)
  return rest
}

/**
 * 把当前可见条目的新顺序合并回持久化顺序。
 *
 * 从用户拖动后的可见顺序出发，把未渲染的条目（插件被禁用 / 权限过滤）
 * 插回它原来前一个可见邻居之后，避免一次重排把它们丢掉；新出现的可见条目
 * 按用户实际摆放的位置保留，不会被强行推到末尾。
 */
export function mergeVisibleOrder(
  savedOrder: readonly string[],
  visibleIds: readonly string[],
  nextVisibleIds: readonly string[],
): string[] {
  const visible = new Set(visibleIds)
  const merged = [...nextVisibleIds]
  let anchor: string | null = null

  for (const id of savedOrder) {
    if (visible.has(id)) {
      anchor = id
      continue
    }
    const at = anchor ? merged.indexOf(anchor) : -1
    const insertAt = at < 0 ? (anchor ? merged.length : 0) : at + 1
    merged.splice(insertAt, 0, id)
    anchor = id
  }
  return merged
}

export function pluginSidebarId(pluginId: string, dedupeKey: string | undefined, ordinal: number): string {
  return `plugin:${pluginId}:${dedupeKey ?? ordinal}`
}

/**
 * 为一批插件侧栏注册生成稳定 id。优先用注册时传入的 `sortKey`（不含显示文案）；
 * 没有时退回 dedupeKey / 同插件内序号。
 * shortcut: 无 sortKey 的项只按注册顺序稳定，插件调整静态入口顺序后会失配。
 */
export function pluginEntryIds(
  registrations: readonly { pluginId: string; dedupeKey?: string; sortKey?: string }[],
): string[] {
  const counts = new Map<string, number>()
  const used = new Map<string, number>()
  return registrations.map((registration) => {
    const ordinal = counts.get(registration.pluginId) ?? 0
    counts.set(registration.pluginId, ordinal + 1)
    const base = registration.sortKey
      ? `plugin:${registration.pluginId}:${registration.sortKey}`
      : pluginSidebarId(registration.pluginId, registration.dedupeKey, ordinal)
    // 同一个插件可能注册同路径/同文件的多个入口：加出现序号保证 id 唯一，
    // 否则 React key 重复、moveToIndex 也会歧义。
    const seen = used.get(base) ?? 0
    used.set(base, seen + 1)
    return seen === 0 ? base : `${base}#${seen}`
  })
}
