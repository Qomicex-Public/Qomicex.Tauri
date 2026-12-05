// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 配置与存档云同步。
 *
 * 长任务一律「先启动、再轮询」：同步要打包/压缩/上传存档，动辄几分钟，
 * 远超前端默认 15s 请求超时。因此 `/sync/run` 只返回 taskId，进度走
 * `/sync/run/{taskId}` 轮询（与 `modpack/export` 同一模式）。
 */
import { del, get, post, put } from './client.ts'
import { instancesChanged } from '../lib/entityEvents.ts'

/** 同步目标类型。首期只实现 `local` / `webdav`。 */
export type SyncKind = 'local' | 'webdav'

export type SyncDirection = 'twoWay' | 'pushOnly' | 'pullOnly'

/** 凭据掩码：只给「有没有」和末位字符，明文永不回传。 */
export interface MaskedSecret {
  user?: string
  passwordTail?: string
  bearerTail?: string
}

export interface SyncProvider {
  id: string
  name: string
  kind: SyncKind
  enabled: boolean
  /** 排序权重：小的先跑。用户自选顺序。 */
  order: number
  /** `local` 专用。 */
  path?: string
  /** `webdav` 专用。 */
  url?: string
  hasSecret: boolean
  secret?: MaskedSecret
  lastSyncAt?: string
  lastResult?: string
}

/** 提交凭据时用的明文结构（只在写请求里出现）。 */
export interface SyncSecretInput {
  user?: string
  password?: string
  bearer?: string
}

export interface SyncSchedule {
  enabled: boolean
  intervalMinutes: number
  onlyWhenChanged: boolean
  skipSavesWhileRunning: boolean
  keepSnapshots: number
}

export interface InstanceSyncConfig {
  instanceId: string
  includeSaves: boolean
}

export interface SyncConfig {
  providers: SyncProvider[]
  schedule: SyncSchedule
  instances: InstanceSyncConfig[]
  direction: SyncDirection
  kinds: SyncKind[]
}

export interface SyncProviderInput {
  name: string
  kind: SyncKind
  enabled: boolean
  order: number
  path?: string
  url?: string
  secret?: SyncSecretInput
  clearSecret?: boolean
}

export interface SyncSnapshot {
  id: string
  createdAt: string
  size: number
  includeSaves: boolean
  entryCount: number
  launcherVersion: string
  auto: boolean
}

export type SyncTaskStatus = 'running' | 'completed' | 'conflict' | 'cancelled' | 'failed'

export interface SyncConflict {
  /** 冲突单位：配置文件路径，或 `saves/<instanceId>`。 */
  unit: string
  kind: 'config' | 'saves'
  localSha256?: string
  remoteSha256?: string
  /**
   * 当前同步方向能否执行「采用云端 / 两份都留」。
   *
   * 仅上传模式下为 false：后端做不到落地远端内容，选了会被拒绝并回到冲突清单。
   * 前端据此禁用这两个选项，而不是让用户选完发现云端被毁。
   */
  canAdoptRemote?: boolean
}

export interface SyncAction {
  unit: string
  action: 'push' | 'pull' | 'inSync' | 'conflict'
}

export interface SyncTask {
  taskId: string
  providerId: string
  status: SyncTaskStatus
  stage: string
  percent: number
  currentFile?: string
  error?: string
  pushed?: string
  pulled?: string
  unchanged?: boolean
  warnings?: string[]
  conflicts?: SyncConflict[]
  actions?: SyncAction[]
}

export type ResolutionChoice = 'local' | 'remote' | 'both'

export interface SyncResolution {
  unit: string
  choice: ResolutionChoice
}

export interface SyncRunInput {
  providerIds?: string[]
  direction?: SyncDirection
  includeSaves?: boolean
  /** 内容没变化时跳过上传；默认 true。 */
  onlyWhenChanged?: boolean
  resolutions?: SyncResolution[]
  auto?: boolean
}

export function listProviders(): Promise<{ providers: SyncProvider[]; kinds: SyncKind[] }> {
  return get('/sync/providers')
}

export function createProvider(input: SyncProviderInput): Promise<SyncProvider> {
  return post('/sync/providers', input)
}

export function updateProvider(id: string, input: SyncProviderInput): Promise<SyncProvider> {
  return put(`/sync/providers/${encodeURIComponent(id)}`, input)
}

export function deleteProvider(id: string): Promise<void> {
  return del(`/sync/providers/${encodeURIComponent(id)}`)
}

export function testProvider(id: string): Promise<{ ok: boolean }> {
  return post(`/sync/providers/${encodeURIComponent(id)}/test`)
}

export function getSyncConfig(): Promise<SyncConfig> {
  return get('/sync/config')
}

export function saveSyncConfig(input: {
  schedule?: SyncSchedule
  instances?: InstanceSyncConfig[]
  direction?: SyncDirection
  order?: { id: string; order: number }[]
}): Promise<SyncConfig> {
  return put('/sync/config', input)
}

/** 启动同步任务，返回本次启动的 taskId 列表（多目标逐个跑）。 */
export function startSyncRun(input: SyncRunInput): Promise<{ taskIds: string[] }> {
  return post('/sync/run', input)
}

export function getSyncTask(taskId: string): Promise<SyncTask> {
  return get(`/sync/run/${encodeURIComponent(taskId)}`)
}

export function cancelSyncTask(taskId: string): Promise<void> {
  return post(`/sync/run/${encodeURIComponent(taskId)}/cancel`)
}

/**
 * 同步任务落地了远端内容（`pulled` 非空）时调用：远端的 `instances.json` 已写进本机，
 * 实例列表无法从任务结果推导，需让 store 重拉。
 *
 * 由轮询方在任务进入终态时调用一次，而非在 `startSyncRun` 里 —— 启动只返回
 * taskId，真正写盘发生在之后的执行期。
 */
export function notifySyncPulled(): void {
  instancesChanged.emit({ type: 'reload' })
}

export function listSnapshots(
  providerId: string,
): Promise<{ providerId: string; snapshots: SyncSnapshot[] }> {
  return get(`/sync/snapshots?providerId=${encodeURIComponent(providerId)}`)
}

/** 预检：只算冲突与动作，不写任何数据。 */
export function checkSyncConflicts(
  input: SyncRunInput,
): Promise<{ providerId: string; conflicts: SyncConflict[] }> {
  return post('/sync/conflicts', input)
}

export function restoreSnapshot(input: {
  providerId: string
  snapshotId?: string
  units?: string[]
}): Promise<{ restored: string[]; warnings: string[] }> {
  return post<{ restored: string[]; warnings: string[] }>('/sync/restore', input).then((res) => {
    // 恢复会改写 instances.json，实例列表无法从返回值推导，需让 store 重拉。
    // 请求失败时不会走到这里，因此不会误触发刷新。
    instancesChanged.emit({ type: 'reload' })
    return res
  })
}

export interface SyncHistoryEntry {
  providerId: string
  syncedAt: string
  entryCount: number
}

export function getSyncHistory(): Promise<SyncHistoryEntry[]> {
  return get('/sync/history')
}
