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

/** 把 `movingId` 移到 `targetId` 之前；任一 id 不存在时原样返回。 */
export function moveWithinOrder(
  order: readonly string[],
  movingId: string,
  targetId: string,
): string[] {
  const from = order.indexOf(movingId)
  const to = order.indexOf(targetId)
  if (from < 0 || to < 0 || from === to) return [...order]

  const next = [...order]
  next.splice(from, 1)
  next.splice(next.indexOf(targetId), 0, movingId)
  return next
}

/**
 * 把 `movingId` 插入到移除自身后的第 `insertAt` 个位置。
 * 拖动排序用：目标位置按「移除被拖项后的列表」计算，避免下标随自身位移漂移。
 */
export function moveToIndex(order: readonly string[], movingId: string, insertAt: number): string[] {
  if (!order.includes(movingId)) return [...order]
  const rest = order.filter((id) => id !== movingId)
  const clamped = Math.max(0, Math.min(insertAt, rest.length))
  rest.splice(clamped, 0, movingId)
  return rest
}

export function pluginSidebarId(pluginId: string, dedupeKey: string | undefined, ordinal: number): string {
  return `plugin:${pluginId}:${dedupeKey ?? ordinal}`
}

/**
 * 为一批插件侧栏注册生成稳定 id。静态项没有 dedupeKey，用同插件内序号。
 * shortcut: 无 dedupeKey 的项只按注册顺序稳定，插件改动静态入口顺序后会失配。
 */
export function pluginEntryIds(
  registrations: readonly { pluginId: string; dedupeKey?: string }[],
): string[] {
  const counts = new Map<string, number>()
  return registrations.map((registration) => {
    const ordinal = counts.get(registration.pluginId) ?? 0
    counts.set(registration.pluginId, ordinal + 1)
    return pluginSidebarId(registration.pluginId, registration.dedupeKey, ordinal)
  })
}
