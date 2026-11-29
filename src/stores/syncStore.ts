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
  /** 正在做连通性测试的 provider id。 */
  testing: string | null
}

export const useSyncStore = create<SyncState>(() => ({
  providers: [],
  config: null,
  history: [],
  loading: false,
  error: null,
  testing: null,
}))

function patch(partial: Partial<SyncState>) {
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

/** 拉取 Provider 列表 + 配置 + 历史（进设置页/同步页时调一次）。 */
export async function loadSyncConfig(): Promise<void> {
  const startEpoch = writeEpoch
  patch({ loading: true, error: null })
  try {
    const [cfg, history] = await Promise.all([getSyncConfig(), getSyncHistory()])
    if (startEpoch !== writeEpoch) {
      // 期间有写入落盘：这份读结果是旧的，丢弃。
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
  patch({ testing: id })
  try {
    await apiTestProvider(id)
    return null
  } catch (e) {
    return e instanceof Error ? e.message : String(e)
  } finally {
    patch({ testing: null })
  }
}

/**
 * 改计划 / 方向 / 每实例存档开关 / 顺序。
 *
 * 串行执行：后端 `PUT /sync/config` 是「整份替换」语义，两个并发请求各自
 * 基于旧配置计算，后完成的一方会把前一次的修改整体覆盖掉（表现是
 * 「刚勾的实例又变回未勾」）。这里用一条 promise 链把写入排队。
 */
let writeChain: Promise<unknown> = Promise.resolve()

export function updateSyncSettings(input: {
  schedule?: SyncSchedule
  instances?: InstanceSyncConfig[]
  direction?: SyncDirection
  order?: { id: string; order: number }[]
}): Promise<void> {
  const next = writeChain.then(async () => {
    const cfg = await saveSyncConfig(input)
    writeEpoch += 1
    patch({ config: cfg, providers: cfg.providers })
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
