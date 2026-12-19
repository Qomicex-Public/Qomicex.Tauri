// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// 模组「换版本」的旧文件清理意图。下载全部完成后的 `deleteMod` 依赖前端内存中的
// `toDelete`；若此时窗口被轻量模式销毁，清理会丢失，旧文件与新文件同时留在 mods。
// 因此进入下载前落盘意图与下载任务关联，恢复时核对结果后再删除，删除成功后移除。

import { deleteMod, getDataPacks, getMods, getResourcePacks, getShaderPacks } from '../api/instance-files.ts'
import { getResourceDownloadProgress } from '../api/resource-download.ts'
import type { FileEntry } from '../types/index.ts'

const STORAGE_KEY = 'qomicex.pending-mod-cleanup'

export interface PendingModCleanup {
  instanceId: string
  fileName: string
  category: string
  /** 全部下载成功并确认需要删除旧文件后才置 true（避免失败时误删原文件）。 */
  ready: boolean
  /** 标记 ready 的时刻（ms）：用于恢复时识别已被重新安装的同名文件。 */
  readyAt?: number
  /** 下载任务 id（窗口销毁后据此回查结果）。 */
  tasks?: string[]
  /** 本次新落盘的文件名（与旧文件同名时不删）。 */
  keepNames?: string[]
  /** 较早的恢复重试次数（失败时保留记录）。 */
  retries?: number
}

function load(): PendingModCleanup[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return []
    const parsed: unknown = JSON.parse(raw)
    return Array.isArray(parsed) ? (parsed as PendingModCleanup[]) : []
  } catch {
    return []
  }
}

function save(list: PendingModCleanup[]) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(list))
  } catch { /* 存储不可用：退化为仅内存路径 */ }
}

export function addPendingModCleanup(instanceId: string, items: { fileName: string; category: string }[]) {
  if (items.length === 0) return
  const list = load()
  for (const item of items) {
    const idx = list.findIndex(e => e.instanceId === instanceId && e.fileName === item.fileName)
    // 重新发起安装时旧记录作废（同名文件可能已被用户重新安装/替换）。
    const fresh: PendingModCleanup = { instanceId, fileName: item.fileName, category: item.category, ready: false }
    if (idx >= 0) list[idx] = fresh
    else list.push(fresh)
  }
  save(list)
}

/** 下载任务启动后把跟踪信息挂到对应旧文件记录上。 */
export function attachPendingModCleanupTasks(
  instanceId: string,
  fileNames: string[],
  tasks: string[],
  keepNames: string[],
) {
  const set = new Set(fileNames)
  const list = load()
  let changed = false
  for (const e of list) {
    if (e.instanceId === instanceId && set.has(e.fileName) && !e.ready) {
      e.tasks = tasks
      e.keepNames = keepNames
      changed = true
    }
  }
  if (changed) save(list)
}

export function markPendingModCleanupReady(instanceId: string, fileNames: string[]) {
  const set = new Set(fileNames)
  const list = load()
  let changed = false
  for (const e of list) {
    if (e.instanceId === instanceId && set.has(e.fileName) && !e.ready) {
      e.ready = true
      e.readyAt = Date.now()
      changed = true
    }
  }
  if (changed) save(list)
}

export function removePendingModCleanup(instanceId: string, fileNames: string[]) {
  const set = new Set(fileNames)
  const next = load().filter(e => !(e.instanceId === instanceId && set.has(e.fileName)))
  save(next)
}

function bumpRetries(instanceId: string, fileName: string): number {
  const list = load()
  let retries = 0
  for (const item of list) {
    if (item.instanceId === instanceId && item.fileName === fileName) {
      item.retries = (item.retries ?? 0) + 1
      retries = item.retries
    }
  }
  save(list)
  return retries
}

function listCategory(instanceId: string, category: string): Promise<FileEntry[]> {
  const c = category.toLowerCase()
  if (c.startsWith('shader')) return getShaderPacks(instanceId)
  if (c.startsWith('resourcepack')) return getResourcePacks(instanceId)
  if (c.startsWith('datapack')) return getDataPacks(instanceId)
  return getMods(instanceId)
}

/** 后端终态快照只保留 300 秒，过期后进度查询返回 not_found；用新文件是否落盘判断下载是否成功。 */
async function newFilesPresent(e: PendingModCleanup): Promise<boolean> {
  const keep = e.keepNames ?? []
  if (keep.length === 0) return false
  const entries = await listCategory(e.instanceId, e.category).catch(() => null)
  if (!entries) return false
  const names = new Set(entries.map(f => f.name))
  return keep.every(n => names.has(n))
}

/** 恢复时核对下载结果：全部 completed（或新文件已落盘）才算可清理；失败/取消丢弃记录。 */
async function reconcileNotReady(records: PendingModCleanup[]): Promise<boolean> {
  let unresolved = false
  for (const e of records) {
    if (!e.tasks || e.tasks.length === 0) {
      // 任务从未启动成功：旧文件未被触碰，丢弃记录。
      removePendingModCleanup(e.instanceId, [e.fileName])
      continue
    }
    const keep = new Set(e.keepNames ?? [])
    if (keep.has(e.fileName)) {
      // 本次重下同名文件：不是要删除的旧文件。
      removePendingModCleanup(e.instanceId, [e.fileName])
      continue
    }
    let statuses: string[]
    try {
      statuses = await Promise.all(
        e.tasks.map(async (id) => (await getResourceDownloadProgress(id)).status),
      )
    } catch {
      unresolved = true
      if (bumpRetries(e.instanceId, e.fileName) >= 3) removePendingModCleanup(e.instanceId, [e.fileName])
      continue
    }
    if (statuses.every(s => s === 'completed')) {
      markPendingModCleanupReady(e.instanceId, [e.fileName])
      continue
    }
    if (statuses.some(s => s === 'failed' || s === 'cancelled')) {
      // 确认失败/取消：保留原文件，丢弃清理意图。
      removePendingModCleanup(e.instanceId, [e.fileName])
      continue
    }
    // downloading/queued/paused 或 not_found（快照已回收）：继续等或按落盘结果判断。
    if (await newFilesPresent(e)) {
      markPendingModCleanupReady(e.instanceId, [e.fileName])
      continue
    }
    if (statuses.every(s => s === 'not_found')) {
      // 快照回收且新文件未落盘：无法确认结果，重试若干次后放弃清理（不动旧文件）。
      unresolved = true
      if (bumpRetries(e.instanceId, e.fileName) >= 3) removePendingModCleanup(e.instanceId, [e.fileName])
      continue
    }
    unresolved = true
  }
  return unresolved
}

let resuming = false
let followUpTimer: ReturnType<typeof setTimeout> | null = null
let followUpAttempts = 0
const FOLLOW_UP_INTERVAL_MS = 2000
const MAX_FOLLOW_UP_ATTEMPTS = 300

async function runResume(): Promise<boolean> {
  const pending = load().filter(e => !e.ready)
  let unresolved = false
  if (pending.length > 0) unresolved = await reconcileNotReady(pending)
  const ready = load().filter(e => e.ready)
  const listCache = new Map<string, FileEntry[] | null>()
  for (const e of ready) {
    try {
      if (e.category === 'mods' || e.category === 'mod') {
        const key = `${e.instanceId}:${e.category}`
        if (!listCache.has(key)) {
          listCache.set(key, await listCategory(e.instanceId, e.category).catch(() => null))
        }
        const entries = listCache.get(key)
        if (!entries) continue
        const hit = entries.find(f => f.name === e.fileName)
        if (!hit) {
          removePendingModCleanup(e.instanceId, [e.fileName])
          continue
        }
        // 文件在 readyAt 之后被替换/重装 → 不再是待删的旧文件。
        const modified = Date.parse(hit.lastModified)
        if (e.readyAt && Number.isFinite(modified) && modified > e.readyAt + 2000) {
          removePendingModCleanup(e.instanceId, [e.fileName])
          continue
        }
      }
      await deleteMod(e.instanceId, e.fileName)
      removePendingModCleanup(e.instanceId, [e.fileName])
    } catch {
      // 实例可能已删/文件被占用：保留记录，下次再试
    }
  }
  return unresolved
}

/** 补做旧文件清理：先核对未就绪记录，再删除已就绪且身份未变的旧文件。 */
export async function resumePendingModCleanup(): Promise<void> {
  if (resuming) return
  resuming = true
  let unresolved: boolean
  try {
    unresolved = await runResume()
  } finally {
    resuming = false
  }
  if (unresolved && !followUpTimer && followUpAttempts < MAX_FOLLOW_UP_ATTEMPTS) {
    // 后台下载仍在进行：持续轮询直到终态（有界，避免窗口长期开着时无限定时）。
    followUpAttempts += 1
    followUpTimer = setTimeout(() => {
      followUpTimer = null
      void resumePendingModCleanup()
    }, FOLLOW_UP_INTERVAL_MS)
  } else if (!unresolved) {
    followUpAttempts = 0
  }
}
