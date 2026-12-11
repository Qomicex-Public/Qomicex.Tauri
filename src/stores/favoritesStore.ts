// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useMemo } from 'react'
import { create } from 'zustand'
import type { ResourceFavorite, ResourceFavoriteFolder, ResourceItem } from '../types/index.ts'
import { sameFolderIds } from '../lib/favoriteFolderMenu.ts'
import {
  addResourceFavorite,
  createFavoriteFolder,
  deleteFavoriteFolder,
  listFavoriteFolders,
  listResourceFavorites,
  removeResourceFavorite,
  renameFavoriteFolder,
  toResourceFavorite,
} from '../api/resource.ts'

/**
 * 收藏唯一键（与后端 `source + id + category` 对齐）。
 *
 * 资源本身没有 `type` 字段，同一个来源 id 在不同分类下是两条独立收藏，因此
 * 分类必须参与键构造。
 */
export function favoriteKey(source: string, id: string, category: string): string {
  // JSON 编码避免 `|` 等分隔符出现在段内时两个三元组撞键（导入允许自由 id）。
  return JSON.stringify([source, id, category])
}

/** `createdAt` 降序（服务端已排好，本地乐观插入后重排保持同一口径）。 */
function sortByCreatedAtDesc(items: ResourceFavorite[]): ResourceFavorite[] {
  return [...items].sort((a, b) => (b.createdAt ?? '').localeCompare(a.createdAt ?? ''))
}

function withoutKey(items: ResourceFavorite[], key: string): ResourceFavorite[] {
  return items.filter((f) => favoriteKey(f.source, f.id, f.category) !== key)
}

/**
 * mutation 世代号：每次 mutation（收藏切换 / 元数据编辑 / 收藏夹增删改）开始与结束都自增。
 *
 * `load()` / `loadFolders()` 在发出请求前记下世代号，响应回来时若已变化就**不能提交
 * 这份列表**——客户端没有请求队列，`GET` 与 POST/DELETE/PUT 是彼此独立的请求，
 * 列表响应可能是「mutation 之前」的快照。
 */
let mutationEpoch = 0

/**
 * 进行中的 mutation 数量。
 *
 * 单看世代号不够：`load()` 可能在 mutation **已经发起之后**才发出 GET，此时它取到的
 * 世代号是最新的，但服务端可能还没落库 → 响应仍是旧列表。若在这个瞬间提交，乐观条目
 * 会被抹掉；而 POST 成功后的「替换」也找不到该键，收藏会在 UI 上凭空消失。
 * 因此有 mutation 在飞时一律不提交列表。
 */
let inFlightMutations = 0

/** 有列表响应被丢弃，需要在其后强制重拉一次以与服务端收敛（收藏与收藏夹各一个标记）。 */
const pendingReload = { favorites: false, folders: false }

/** 所有 mutation 收尾后（无 mutation 在飞）执行挂起的强制重拉，各最多一次。 */
function maybeReload(): void {
  if (inFlightMutations > 0) return
  if (pendingReload.favorites) {
    pendingReload.favorites = false
    void useFavoritesStore.getState().load(true)
  }
  if (pendingReload.folders) {
    pendingReload.folders = false
    void useFavoritesStore.getState().loadFolders(true)
  }
}

/** 丢弃一份过期列表并登记重拉（两个 load 共用的收尾动作）。 */
function discardStaleList(kind: 'favorites' | 'folders'): void {
  pendingReload[kind] = true
  maybeReload()
}

/** 等收藏与收藏夹的加载（含丢弃后触发的重拉）都结束，最多 5 秒。 */
async function waitForLoadsIdle(): Promise<void> {
  for (let i = 0; i < 100; i++) {
    const { loading, foldersLoading } = useFavoritesStore.getState()
    if (!loading && !foldersLoading) return
    await new Promise((resolve) => setTimeout(resolve, 50))
  }
}

/**
 * 每个收藏键一条 mutation 队列（值为「队尾」，即最后一个操作的完成信号）。
 *
 * **为什么必须按 key 串行化**：页面级 busy 状态只在各自页面内生效 ——
 * `ResourceCenter` 的 `favBusyKeys` 与 `ResourceDetail` 的 `favBusy` 互不共享。
 * 列表页的 POST 尚未返回时用户跳到详情页，详情页看到的是**乐观收藏**，于是可以立刻
 * 发起同键 DELETE。两个请求并发时返回顺序无法保证：
 * - 若 POST 响应晚于「已成功的 DELETE」到达，POST 成功分支会把 `saved` 重新插回列表
 *   —— 而此刻没有在飞的 GET，不会触发重拉；
 * - 结果是 UI 显示已收藏，服务端其实已删除，且不会自愈。
 *
 * 串行化后第二个操作在第一个**完全结束**（成功或失败）后才发出，并按当时的真实状态
 * 决策（例如「先加后删」会正确变成一次 add + 一次 remove）。不同键互不阻塞。
 */
const favoriteMutationTails = new Map<string, Promise<void>>()

/**
 * 收藏夹删除屏障（值为「最近一次删除的完成信号」）。
 *
 * **为什么需要**：删夹子会改写**所有**含该夹子的收藏条目（解关联），但它不是某个收藏键的
 * 操作，走不到 `serializeByKey` 里。若只等在发起删除**那一刻**已入队的 mutation，那么
 * 删除期间新发起的 upsert（用户在卡片上点「编辑收藏」改备注/标签/换夹子）会与解关联并发：
 * - 后端 `upsert` 是整条替换（含 `folderIds`），且不校验夹子是否存在；
 * - 于是晚到的 upsert 会把它自己那份 `folderIds`（可能仍含刚被删掉的夹子）写回去，
 *   留下指向已删夹子的悬空 id —— 前端已把它从条目里摘掉，服务端却还在。
 *
 * 屏障把「删除期间新发起的收藏 mutation」也挡在删除之后（与已入队的那些一起），
 * 删除结束后才放行，消灭这个时序窗口。
 */
let folderDeletionTail: Promise<void> = Promise.resolve()

/** 从所有收藏里摘掉某个夹子 id（本地与服务端解关联保持同一口径）。 */
function withoutFolder(items: ResourceFavorite[], folderId: string): ResourceFavorite[] {
  return items.map((f) =>
    f.folderIds?.includes(folderId) ? { ...f, folderIds: f.folderIds.filter((id) => id !== folderId) } : f,
  )
}

function serializeByKey<T>(key: string, operation: () => Promise<T>): Promise<T> {
  const previous = favoriteMutationTails.get(key) ?? Promise.resolve()
  // 两个前置都不可拒绝（均为已结算的 tail），故 operation 必定执行。
  // 前一个无论成功失败都要放行本次（失败已经由各自调用方回滚，不该卡住队列）。
  const run = Promise.all([previous, folderDeletionTail]).then(() => operation())
  const tail = run.then(
    () => undefined,
    () => undefined,
  )
  favoriteMutationTails.set(key, tail)
  void tail.then(() => {
    // 队列排空后清理，避免 Map 随收藏数无界增长（只在仍是队尾时删）。
    if (favoriteMutationTails.get(key) === tail) favoriteMutationTails.delete(key)
  })
  return run
}

/** 收藏的元数据补丁（`folderIds` 多归属 / `note` / `tags`）。 */
export interface FavoriteMetaPatch {
  folderIds: string[]
  note: string | null
  tags: string[]
}

interface FavoritesState {
  favorites: ResourceFavorite[]
  /** 是否成功加载过一次（`load()` 默认只在首次真正请求）。 */
  loaded: boolean
  loading: boolean
  /** 加载失败信息（收藏视图展示 + 重试），成功时清空。 */
  error: string | null

  /** 收藏夹（P2）。 */
  folders: ResourceFavoriteFolder[]
  foldersLoaded: boolean
  foldersLoading: boolean
  foldersError: string | null

  load: (force?: boolean) => Promise<void>
  loadFolders: (force?: boolean) => Promise<void>
  /** 导入等外部批量变更后强制刷新：作废在途 GET，并在其结束后重拉。 */
  reloadAfterExternalChange: () => Promise<void>
  isFavorite: (source: string, id: string, category: string) => boolean
  /** 切换收藏；返回切换后的状态（true = 已收藏）。失败时回滚并抛出。 */
  toggleFavorite: (item: ResourceItem, category: string, folderIds?: string[]) => Promise<boolean>
  /** 更新已收藏条目的元数据（所属收藏夹 / 备注 / 标签）。失败时回滚并抛出。 */
  updateFavoriteMeta: (item: ResourceItem, category: string, patch: FavoriteMetaPatch) => Promise<boolean>
  /**
   * 把条目放进指定收藏夹（`folderIds` 为空 = 默认/不分组）。
   *
   * 判断「已收藏 → 只改归属 / 未收藏 → 新增」必须在按键串行队列内完成，否则会依据
   * DELETE/POST 完成前的乐观快照选错分支（review #515）。未加载成功时返回 `notLoaded`，
   * 不写库：本地查不到不能当成「未收藏」，那样新增 upsert 会覆盖已有备注/标签。
   */
  assignFavoriteFolder: (
    item: ResourceItem,
    category: string,
    folderIds: string[],
  ) => Promise<'added' | 'updated' | 'unchanged' | 'notLoaded'>
  /** 新建收藏夹；重名/空名由服务端拒绝（错误抛出给调用方提示）。 */
  createFolder: (name: string) => Promise<ResourceFavoriteFolder>
  renameFolder: (id: string, name: string) => Promise<ResourceFavoriteFolder>
  /** 删除收藏夹并**解除所有条目与它的关联**，返回受影响的收藏条数（条目保留）。 */
  deleteFolder: (id: string) => Promise<number>
}

export const useFavoritesStore = create<FavoritesState>((set, get) => ({
  favorites: [],
  loaded: false,
  loading: false,
  error: null,

  folders: [],
  foldersLoaded: false,
  foldersLoading: false,
  foldersError: null,

  load: async (force = false) => {
    const { loaded, loading } = get()
    if (loading) return
    if (loaded && !force) return
    const epochAtStart = mutationEpoch
    set({ loading: true })
    try {
      const favorites = await listResourceFavorites()
      // 有 mutation 在飞、或期间发生过 mutation：这份列表可能是旧快照。不提交，
      // 也不置 `loaded`，改为登记一次强制重拉，等 mutation 收尾后收敛到服务端真值。
      if (inFlightMutations > 0 || mutationEpoch !== epochAtStart) {
        set({ loading: false })
        discardStaleList('favorites')
        return
      }
      set({ favorites: sortByCreatedAtDesc(favorites ?? []), loaded: true, loading: false, error: null })
    } catch (e) {
      // 请求失败时若期间发生过 mutation/导入（世代号已变），这份失败也不能
      // 当作最终状态：登记重拉，稍后用新世代再取一次。
      if (inFlightMutations > 0 || mutationEpoch !== epochAtStart) {
        set({ loading: false })
        discardStaleList('favorites')
      } else {
        set({ loading: false, error: e instanceof Error ? e.message : String(e) })
      }
    }
  },

  loadFolders: async (force = false) => {
    const { foldersLoaded, foldersLoading } = get()
    if (foldersLoading) return
    if (foldersLoaded && !force) return
    const epochAtStart = mutationEpoch
    set({ foldersLoading: true })
    try {
      const folders = await listFavoriteFolders()
      if (inFlightMutations > 0 || mutationEpoch !== epochAtStart) {
        set({ foldersLoading: false })
        discardStaleList('folders')
        return
      }
      set({ folders: folders ?? [], foldersLoaded: true, foldersLoading: false, foldersError: null })
    } catch (e) {
      if (inFlightMutations > 0 || mutationEpoch !== epochAtStart) {
        set({ foldersLoading: false })
        discardStaleList('folders')
      } else {
        set({ foldersLoading: false, foldersError: e instanceof Error ? e.message : String(e) })
      }
    }
  },

  reloadAfterExternalChange: async () => {
    // 导入不经过 store 的 mutation 队列，手动推进世代号：在途 GET 的响应会被
    // load() 判为旧快照并丢弃（随后自动重拉），避免旧列表覆盖导入结果。
    mutationEpoch += 1
    await Promise.all([get().load(true), get().loadFolders(true)])
    // 命中在途请求时 load() 会立即返回；它的响应被判过期后会登记重拉。
    // 等到真正空闲再读错误，避免把「还没刷完」当成成功。
    await waitForLoadsIdle()
    const { error, foldersError } = get()
    // 调用方要能区分「导入成功」与「导入成功但刷新失败」。
    if (error) throw new Error(error)
    if (foldersError) throw new Error(foldersError)
  },

  isFavorite: (source, id, category) => {
    const key = favoriteKey(source, id, category)
    return get().favorites.some((f) => favoriteKey(f.source, f.id, f.category) === key)
  },

  toggleFavorite: (item, category, folderIds) => {
    const key = favoriteKey(item.source, item.id, category)
    // 整个 mutation（含乐观更新与回滚）都排在该键的队列里执行：
    // 队列中的第二个操作要按第一个**结束之后**的真实状态决策，所以 `before`/`exists`
    // 必须在队列内计算，不能在外面先算好。
    return serializeByKey(key, async () => {
      // 快照：只用于回滚**本次这个键**，见下方 catch。
      const before = get().favorites
      const exists = before.some((f) => favoriteKey(f.source, f.id, f.category) === key)
      // 右键菜单「收藏到某夹」在新增时直接带上 folderIds，避免先写空再补一次 upsert。
      const optimistic = folderIds
        ? { ...toResourceFavorite(item, category), folderIds }
        : toResourceFavorite(item, category)

      // 立刻让在飞的 load() 作废，并登记一个进行中的 mutation（load() 会据此拒绝提交）。
      mutationEpoch += 1
      inFlightMutations += 1

      if (exists) {
        set({ favorites: withoutKey(before, key) })
      } else {
        set({ favorites: sortByCreatedAtDesc([optimistic, ...before]) })
      }

      try {
        if (exists) {
          await removeResourceFavorite(item.source, item.id, category)
          return false
        }
        const saved = await addResourceFavorite(optimistic)
        // 「插入或替换」而不是纯替换：即便该键因任何原因不在当前列表里，服务端已确认的
        // 条目也必须出现在列表中（纯替换会静默丢掉它）。
        set({ favorites: sortByCreatedAtDesc([saved, ...withoutKey(get().favorites, key)]) })
        return true
      } catch (e) {
        // 只回滚当前键：期间可能有别的键已成功（`favBusyKeys` 只挡同键重复点击），
        // 整份 `before` 回滚会把那些成功的改动一起清掉，造成 UI 与服务端不一致。
        const prev = before.find((f) => favoriteKey(f.source, f.id, f.category) === key)
        set({
          favorites: sortByCreatedAtDesc(prev ? [prev, ...withoutKey(get().favorites, key)] : withoutKey(get().favorites, key)),
        })
        throw e
      } finally {
        inFlightMutations -= 1
        mutationEpoch += 1
        maybeReload()
      }
    })
  },

  updateFavoriteMeta: (item, category, patch) => {
    const key = favoriteKey(item.source, item.id, category)
    // 与 toggle 共用同一条队列：改备注/夹子和加/删收藏是同一条记录上的写操作，
    // 并发时同样会出现「后写的被先发的响应覆盖」。
    return serializeByKey(key, async () => {
      const before = get().favorites
      const current = before.find((f) => favoriteKey(f.source, f.id, f.category) === key)
      // 编辑入口只对已收藏条目开放；若此刻已被取消收藏则无事可做。
      if (!current) return false

      const optimistic: ResourceFavorite = {
        ...current,
        folderIds: patch.folderIds,
        note: patch.note,
        tags: patch.tags,
        // createdAt 由服务端保留原值（upsert 命中已有键时不刷新），这里清掉即可。
        createdAt: '',
      }

      mutationEpoch += 1
      inFlightMutations += 1
      set({ favorites: sortByCreatedAtDesc([optimistic, ...withoutKey(before, key)]) })

      try {
        const saved = await addResourceFavorite(optimistic)
        set({ favorites: sortByCreatedAtDesc([saved, ...withoutKey(get().favorites, key)]) })
        return true
      } catch (e) {
        set({ favorites: sortByCreatedAtDesc([current, ...withoutKey(get().favorites, key)]) })
        throw e
      } finally {
        inFlightMutations -= 1
        mutationEpoch += 1
        maybeReload()
      }
    })
  },

  assignFavoriteFolder: (item, category, folderIds) => {
    const key = favoriteKey(item.source, item.id, category)
    return serializeByKey(key, async () => {
      // 未加载成功时不能把「本地查不到」当成「未收藏」：新增 upsert 会覆盖服务端
      // 已有的备注与标签。调用方应先 `load(true)`，这里是队列内的兜底。
      if (!get().loaded) return 'notLoaded' as const

      const before = get().favorites
      const current = before.find((f) => favoriteKey(f.source, f.id, f.category) === key)
      if (current && sameFolderIds(current.folderIds ?? [], folderIds)) return 'unchanged' as const

      mutationEpoch += 1
      inFlightMutations += 1

      if (current) {
        const optimistic: ResourceFavorite = {
          ...current,
          folderIds,
          note: current.note ?? null,
          tags: current.tags ?? [],
          // createdAt 由服务端保留原值（upsert 命中已有键时不刷新），这里清掉即可。
          createdAt: '',
        }
        set({ favorites: sortByCreatedAtDesc([optimistic, ...withoutKey(before, key)]) })
        try {
          const saved = await addResourceFavorite(optimistic)
          set({ favorites: sortByCreatedAtDesc([saved, ...withoutKey(get().favorites, key)]) })
          return 'updated' as const
        } catch (e) {
          set({ favorites: sortByCreatedAtDesc([current, ...withoutKey(get().favorites, key)]) })
          throw e
        } finally {
          inFlightMutations -= 1
          mutationEpoch += 1
          maybeReload()
        }
      }

      // 未收藏：带 folderIds 一次写入，避免先写空再补一次 upsert。
      const optimistic: ResourceFavorite = { ...toResourceFavorite(item, category), folderIds }
      set({ favorites: sortByCreatedAtDesc([optimistic, ...before]) })
      try {
        const saved = await addResourceFavorite(optimistic)
        set({ favorites: sortByCreatedAtDesc([saved, ...withoutKey(get().favorites, key)]) })
        return 'added' as const
      } catch (e) {
        set({ favorites: sortByCreatedAtDesc(withoutKey(get().favorites, key)) })
        throw e
      } finally {
        inFlightMutations -= 1
        mutationEpoch += 1
        maybeReload()
      }
    })
  },

  createFolder: async (name) => {
    mutationEpoch += 1
    inFlightMutations += 1
    try {
      const folder = await createFavoriteFolder(name)
      if (get().foldersLoaded) {
        set({ folders: [...get().folders, folder], foldersError: null })
      } else {
        // 列表尚未完整加载过：只能确认新增的这一条，保留未加载状态与错误，
        // 收尾时经 `pendingReload.folders` 强制重拉完整列表。
        set({ folders: [...get().folders, folder] })
        pendingReload.folders = true
      }
      return folder
    } finally {
      inFlightMutations -= 1
      mutationEpoch += 1
      maybeReload()
    }
  },

  renameFolder: async (id, name) => {
    mutationEpoch += 1
    inFlightMutations += 1
    try {
      const updated = await renameFavoriteFolder(id, name)
      set({ folders: get().folders.map((f) => (f.id === id ? updated : f)) })
      return updated
    } finally {
      inFlightMutations -= 1
      mutationEpoch += 1
      maybeReload()
    }
  },

  deleteFolder: async (id) => {
    // 先等所有**已入队**的收藏 mutation 结束：删夹子会改写所有含它的收藏条目（解关联），
    // 若此刻还有 upsert 在飞，它可能把「仍含该夹子」的 folderIds 写回去（服务端于是留下
    // 悬空的夹子 id，而 UI 已按「解关联了」渲染）。
    const existing = [...favoriteMutationTails.values()]
    // 删除本身也要排在「上一次删除」之后，避免两次删除交错。
    const deletion = folderDeletionTail.then(async () => {
      await Promise.allSettled(existing)
      mutationEpoch += 1
      inFlightMutations += 1
      try {
        const res = await deleteFavoriteFolder(id)
        set({
          folders: get().folders.filter((f) => f.id !== id),
          // 只摘关联，**条目保留**（P3）：没有其他夹子的自然落入「未分组」。
          favorites: withoutFolder(get().favorites, id),
        })
        return res.detachedFavorites ?? 0
      } finally {
        inFlightMutations -= 1
        mutationEpoch += 1
        maybeReload()
      }
    })
    // 屏障必须**在返回前**就位（且吞掉拒绝，避免未处理的 rejection）：
    // 删除期间新发起的 serializeByKey 会据此排在删除之后。
    folderDeletionTail = deletion.then(
      () => undefined,
      () => undefined,
    )
    return deletion
  },
}))

/**
 * 收藏键集合：卡片/详情页据此判断是否已收藏，避免每个卡片各自遍历列表。
 */
export function useFavoriteKeys(): Set<string> {
  const favorites = useFavoritesStore((s) => s.favorites)
  return useMemo(
    () => new Set(favorites.map((f) => favoriteKey(f.source, f.id, f.category))),
    [favorites],
  )
}

/**
 * 收藏夹 id → 收藏夹 的查找表（渲染夹子名/过滤时用）。
 *
 * `folderIds` 里指向不存在夹子的 id（例如手工改过 JSON）由调用方按「未分组」处理。
 */
export function useFolderMap(): Map<string, ResourceFavoriteFolder> {
  const folders = useFavoritesStore((s) => s.folders)
  return useMemo(() => new Map(folders.map((f) => [f.id, f])), [folders])
}
