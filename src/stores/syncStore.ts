// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 同步状态。
 *
 * 只持有**跨组件**的状态：Provider 列表、配置、历史。任务的实时进度留在
 * 发起同步的对话框里（一次性、按 taskId 轮询），不进全局 store，避免
 * 「页面切走再回来还留着一条已在后端结束的进度条」。
 *
 * 服务端实体由 store 唯一持有，组件只通过导出的 hook 读。
 */
import { useMemo } from 'react'
import { create } from 'zustand'
import {
  deleteProvider as apiDeleteProvider,
  getSyncConfig,
  getSyncHistory,
  listProviders,
  saveSyncConfig,
  testProvider as apiTestProvider,
  updateProvider as apiUpdateProvider,
  createProvider as apiCreateProvider,
  type InstanceSyncConfig,
  type SyncConfig,
  type SyncDirection,
  type SyncHistoryEntry,
  type SyncProvider,
  type SyncProviderInput,
  type SyncSchedule,
} from '../api/sync.ts'

interface SyncState {
  providers: SyncProvider[]
  config: SyncConfig | null
  history: SyncHistoryEntry[]
  loading: boolean
  error: string | null
  /** 正在做连通性测试的 provider id 列表（多个目标可同时测试）。 */
  testing: string[]
}

export const useSyncStore = create<SyncState>(() => ({
  providers: [],
  config: null,
  history: [],
  loading: false,
  error: null,
  testing: [],
}))

/** 就地打补丁；传函数时基于最新状态计算，避免并发更新互相覆盖。 */
function patch(partial: Partial<SyncState> | ((s: SyncState) => Partial<SyncState>)) {
  useSyncStore.setState(partial)
}

/**
 * 配置写入世代。
 *
 * 读取（`loadSyncConfig`）与写入（保存计划/勾选）是独立请求：读取可能在
 * 写入之后才返回，把刚保存的新值覆盖回旧值。写入成功时自增该世代，
 * 读取在发出前记下世代，回来时若已变化就丢弃这份响应。
 */
let writeEpoch = 0

/**
 * 读取序号：并发 `loadSyncConfig` 时只采纳最后一次的结果。
 *
 * `writeEpoch` 只防「写后读」，两次并发读取的 `writeEpoch` 相同，先返回的那次会
 * 无条件覆盖后返回的 —— 表现是刚添加的目标在列表里消失。
 */
let loadSeq = 0

/** 拉取 Provider 列表 + 配置 + 历史（进设置页/同步页时调一次）。 */
export async function loadSyncConfig(): Promise<void> {
  const startEpoch = writeEpoch
  const startSeq = ++loadSeq
  patch({ loading: true, error: null })
  try {
    const [cfg, history] = await Promise.all([getSyncConfig(), getSyncHistory()])
    if (startEpoch !== writeEpoch || startSeq !== loadSeq) {
      // 期间有写入落盘，或已有更新的读取发出：这份结果是旧的，丢弃。
      patch({ loading: false })
      return
    }
    patch({
      providers: cfg.providers,
      config: cfg,
      history,
      loading: false,
    })
  } catch (e) {
    if (startSeq !== loadSeq) return
    patch({
      loading: false,
      error: e instanceof Error ? e.message : String(e),
    })
  }
}

/** 只刷新 Provider 列表（增删改之后）。 */
export async function reloadProviders(): Promise<void> {
  try {
    const { providers } = await listProviders()
    patch({ providers })
  } catch (e) {
    patch({ error: e instanceof Error ? e.message : String(e) })
  }
}

export async function addProvider(input: SyncProviderInput): Promise<SyncProvider> {
  const created = await apiCreateProvider(input)
  await loadSyncConfig()
  return created
}

export async function editProvider(id: string, input: SyncProviderInput): Promise<SyncProvider> {
  const updated = await apiUpdateProvider(id, input)
  await loadSyncConfig()
  return updated
}

export async function removeProvider(id: string): Promise<void> {
  await apiDeleteProvider(id)
  await loadSyncConfig()
}

/** 连通性测试：成功返回 null，失败返回错误文本（由调用方决定怎么提示）。 */
export async function testSyncProvider(id: string): Promise<string | null> {
  patch((s) => ({ testing: [...s.testing, id] }))
  try {
    await apiTestProvider(id)
    return null
  } catch (e) {
    return e instanceof Error ? e.message : String(e)
  } finally {
    patch((s) => ({ testing: s.testing.filter((x) => x !== id) }))
  }
}

/**
 * 改计划 / 方向 / 每实例存档开关 / 顺序。
 *
 * 串行执行：后端 `PUT /sync/config` 是「整份替换」语义，两个并发请求各自
 * 基于旧配置计算，后完成的一方会把前一次的修改整体覆盖掉（表现是
 * 「刚勾的实例又变回未勾」）。这里用一条 promise 链把写入排队。
 *
 * 必须传 **updater 而不是已经算好的请求体**：请求体若在入队前就基于当时的
 * `config` 算好，链只保证「顺序」不保证「基于最新值」—— 连点两个开关时，
 * 第二次入队的 `schedule` 是旧快照拼的，会把第一次的修改整份覆盖回去。
 * updater 在链内执行，此时 `config` 已是前一次写入的结果。
 */
let writeChain: Promise<unknown> = Promise.resolve()

export type SyncSettingsPatch = {
  schedule?: SyncSchedule
  instances?: InstanceSyncConfig[]
  direction?: SyncDirection
  order?: { id: string; order: number }[]
}

/** 基于最新配置产出本次要提交的字段。返回 null 表示无需写入。 */
export type SyncSettingsUpdater = (config: SyncConfig | null) => SyncSettingsPatch | null

export function updateSyncSettings(
  updater: SyncSettingsUpdater | SyncSettingsPatch,
): Promise<void> {
  const compute: SyncSettingsUpdater = typeof updater === 'function' ? updater : () => updater
  // 乐观更新：入队前先就地打上本次修改，界面立刻响应；服务端返回后以它为准，
  // 失败则回滚。勾选存档开关原本要等一次 `PUT /sync/config` 往返才有反应。
  //
  // `schedule` / `instances` 都是整份替换语义，逆操作无法从补丁推回，所以这里
  // 存一份修改前的完整配置用于回滚。
  const before = useSyncStore.getState().config
  const optimistic = compute(before)
  if (optimistic && before) {
    patch({ config: { ...before, ...optimistic } })
  }
  const next = writeChain.then(async () => {
    const input = compute(useSyncStore.getState().config)
    if (!input) return
    try {
      const cfg = await saveSyncConfig(input)
      writeEpoch += 1
      patch({ config: cfg, providers: cfg.providers })
    } catch (e) {
      // 回滚不能直接用 `before`：连续勾选时它可能已落后于前一次成功写入，
      // 整份覆盖会连带撤销前面的修改。重新拉一次真实状态。
      void loadSyncConfig()
      throw e
    }
  })
  // 链上保留一个永不 reject 的尾节点，否则一次失败会让后续写入全部挂住。
  writeChain = next.catch(() => {})
  return next
}

/** 该实例是否参与存档同步（默认 false = 用户没勾）。 */
export function isSavesSynced(
  instances: InstanceSyncConfig[] | undefined,
  instanceId: string,
): boolean {
  if (!instances) return false
  return instances.some((i) => i.instanceId === instanceId && i.includeSaves)
}

/** 派生：已启用的 Provider（按用户配置的顺序）。 */
export function useEnabledProviders(): SyncProvider[] {
  const providers = useSyncStore((s) => s.providers)
  return useMemo(
    () => providers.filter((p) => p.enabled).sort((a, b) => a.order - b.order),
    [providers],
  )
}

/** 派生：配置里参与存档同步的实例 id 集合。 */
export function useSaveSyncedInstanceIds(): Set<string> {
  const instances = useSyncStore((s) => s.config?.instances)
  return useMemo(
    () => new Set((instances ?? []).filter((i) => i.includeSaves).map((i) => i.instanceId)),
    [instances],
  )
}
