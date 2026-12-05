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
 * 未渲染的条目（插件被禁用 / 权限过滤 / 尚未注册）保留原槽位，避免一次重排
 * 把它们从 localStorage 里抹掉；新出现的可见条目追加到末尾。
 */
export function mergeVisibleOrder(
  savedOrder: readonly string[],
  visibleIds: readonly string[],
  nextVisibleIds: readonly string[],
): string[] {
  const visible = new Set(visibleIds)
  const savedVisible = new Set(savedOrder.filter((id) => visible.has(id)))
  const orderedVisible = nextVisibleIds.filter((id) => savedVisible.has(id))
  const added = nextVisibleIds.filter((id) => !savedVisible.has(id))

  let index = 0
  const merged = savedOrder.map((id) => {
    if (!savedVisible.has(id)) return id
    return orderedVisible[index++] ?? id
  })
  while (index < orderedVisible.length) merged.push(orderedVisible[index++])
  merged.push(...added)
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
  return registrations.map((registration) => {
    const ordinal = counts.get(registration.pluginId) ?? 0
    counts.set(registration.pluginId, ordinal + 1)
    if (registration.sortKey) return `plugin:${registration.pluginId}:${registration.sortKey}`
    return pluginSidebarId(registration.pluginId, registration.dedupeKey, ordinal)
  })
}
