// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 年度总结聚合（纯函数，无 DOM 依赖）。
 *
 * 后端只做按年过滤与原始记录返回，详细聚合放在这里，便于直接跑 node 断言。
 */

/** 与后端 `SessionRecord` 对应。 */
export interface SessionRecord {
  startedAt: string
  endedAt: string
  instanceId: string
  instanceName: string
  gameVersion: string
  loader: string | null
  loaderVersion: string | null
  modpackName: string | null
  launchVia: string
  exitKind: string
  durationSec: number
}

/** 与后端 `DownloadRecord` 对应。 */
export interface DownloadRecord {
  completedAt: string
  kind: string
  count: number
}

export interface YearReviewRaw {
  year: number
  sessions: SessionRecord[]
  downloads: DownloadRecord[]
  collectedFrom: string | null
}

export interface RankedCount {
  key: string
  count: number
}

export interface YearReview {
  year: number
  /** 统计区间起点（`YYYY-MM-DD`）；无数据时为 null。 */
  collectedFrom: string | null
  /** 启动次数 = 会话条数。 */
  launchCount: number
  totalDurationSec: number
  /** 崩溃 / 强杀 / 正常退出的会话数。 */
  exitKinds: Record<string, number>
  /** 按游玩时长降序的实例。 */
  topInstances: RankedCount[]
  /** 按会话数降序的游戏版本。 */
  topVersions: RankedCount[]
  /** 按会话数降序的加载器。 */
  topLoaders: RankedCount[]
  /** 12 个月的会话数（下标 0 = 1 月）。 */
  monthlySessions: number[]
  /** 12 个月的游玩秒数（下标 0 = 1 月）。 */
  monthlyDurationSec: number[]
  firstSessionAt: string | null
  lastSessionAt: string | null
  /** 各类型下载数量合计。 */
  downloadCounts: Record<string, number>
  /** 下载总数（各类型 count 之和）。 */
  totalDownloads: number
}

function rank(map: Map<string, number>, limit: number): RankedCount[] {
  return [...map.entries()]
    .map(([key, count]) => ({ key, count }))
    .sort((a, b) => b.count - a.count || a.key.localeCompare(b.key))
    .slice(0, limit)
}

/** 月份下标（0-11）；时间戳无法解析时返回 -1。 */
function monthIndex(ts: string): number {
  const d = new Date(ts)
  return Number.isNaN(d.getTime()) ? -1 : d.getMonth()
}

/**
 * 把一年的原始记录聚合成展示用统计。
 *
 * 排序在 count 相同时按 key 字典序，保证结果稳定可断言。
 */
export function aggregateYearReview(raw: YearReviewRaw): YearReview {
  const exitKinds: Record<string, number> = {}
  const instanceSec = new Map<string, number>()
  const versions = new Map<string, number>()
  const loaders = new Map<string, number>()
  const monthlySessions = new Array<number>(12).fill(0)
  const monthlyDurationSec = new Array<number>(12).fill(0)

  let totalDurationSec = 0
  let firstSessionAt: string | null = null
  let lastSessionAt: string | null = null

  for (const s of raw.sessions) {
    totalDurationSec += s.durationSec
    exitKinds[s.exitKind] = (exitKinds[s.exitKind] ?? 0) + 1
    instanceSec.set(
      s.instanceName,
      (instanceSec.get(s.instanceName) ?? 0) + s.durationSec,
    )
    versions.set(s.gameVersion, (versions.get(s.gameVersion) ?? 0) + 1)
    const loader = s.loader ?? 'vanilla'
    loaders.set(loader, (loaders.get(loader) ?? 0) + 1)

    const m = monthIndex(s.startedAt)
    if (m >= 0) {
      monthlySessions[m] += 1
      monthlyDurationSec[m] += s.durationSec
    }

    if (!firstSessionAt || s.startedAt < firstSessionAt) firstSessionAt = s.startedAt
    if (!lastSessionAt || s.startedAt > lastSessionAt) lastSessionAt = s.startedAt
  }

  const downloadCounts: Record<string, number> = {}
  let totalDownloads = 0
  for (const d of raw.downloads) {
    downloadCounts[d.kind] = (downloadCounts[d.kind] ?? 0) + d.count
    totalDownloads += d.count
  }

  return {
    year: raw.year,
    collectedFrom: raw.collectedFrom,
    launchCount: raw.sessions.length,
    totalDurationSec,
    exitKinds,
    topInstances: rank(instanceSec, 5),
    topVersions: rank(versions, 5),
    topLoaders: rank(loaders, 5),
    monthlySessions,
    monthlyDurationSec,
    firstSessionAt,
    lastSessionAt,
    downloadCounts,
    totalDownloads,
  }
}

/** 秒 → 「N 小时 M 分」文案所需的两部分。 */
export function splitDuration(sec: number): { hours: number; minutes: number } {
  const safe = Math.max(0, Math.floor(sec))
  return { hours: Math.floor(safe / 3600), minutes: Math.floor((safe % 3600) / 60) }
}
