// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/** 收藏夹右键菜单的候选夹子（只取渲染菜单需要的字段）。 */
export interface FavoriteFolderChoice {
  id: string
  name: string
}

export interface FavoriteFolderRow {
  /** null = 默认收藏夹（不分组）。 */
  folder: FavoriteFolderChoice | null
  /** 当前收藏已落在该行对应的集合中。 */
  checked: boolean
}

/**
 * 收藏按钮右键菜单的行序（issue #446）：默认项恒在首位，其后按 store 顺序列出收藏夹。
 * 未收藏时全部不选中；悬空的 folderIds 对不上任何行，自然不显示勾选。
 */
export function buildFavoriteFolderRows(
  folders: readonly FavoriteFolderChoice[],
  currentFolderIds: readonly string[],
  favorited: boolean,
): FavoriteFolderRow[] {
  return [
    { folder: null, checked: favorited && currentFolderIds.length === 0 },
    ...folders.map((folder) => ({ folder, checked: favorited && currentFolderIds.includes(folder.id) })),
  ]
}

/** 两个夹子集合是否等价（顺序无关）——相同则右键选择无需写库。 */
export function sameFolderIds(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((id) => b.includes(id))
}
