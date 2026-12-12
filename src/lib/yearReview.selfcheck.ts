// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 自检：年度总结聚合的可运行验证。
 * 运行（Node 24+ 支持 type stripping）：
 *   node --experimental-strip-types src/lib/yearReview.selfcheck.ts
 * 全部通过打印 ok，否则非零退出。
 */
import {
  aggregateYearReview,
  splitDuration,
  type SessionRecord,
} from './yearReview.ts'

let failed = 0
function assert(cond: boolean, msg: string): void {
  if (!cond) {
    failed++
    console.error('FAIL:', msg)
  }
}

function session(over: Partial<SessionRecord> = {}): SessionRecord {
  return {
    startedAt: '2026-03-15T10:00:00Z',
    endedAt: '2026-03-15T11:00:00Z',
    instanceId: 'id-1',
    instanceName: 'Instance A',
    gameVersion: '1.20.1',
    loader: 'forge',
    loaderVersion: '47.1.0',
    modpackName: null,
    launchVia: 'instance',
    exitKind: 'normal',
    durationSec: 3600,
    ...over,
  }
}

const empty = aggregateYearReview({
  year: 2026,
  sessions: [],
  downloads: [],
  collectedFrom: null,
})

// 1) 空数据
assert(empty.launchCount === 0, '空数据：启动次数 0')
assert(empty.totalDurationSec === 0, '空数据：总时长 0')
assert(empty.collectedFrom === null, '空数据：采集起点 null')
assert(empty.firstSessionAt === null, '空数据：首次会话 null')
assert(empty.lastSessionAt === null, '空数据：末次会话 null')
assert(empty.totalDownloads === 0, '空数据：下载总数 0')
assert(empty.monthlySessions.length === 12, '空数据：12 个月桶')
assert(empty.monthlySessions.every((n) => n === 0), '空数据：月桶全 0')

// 2) 启动次数 = 会话条数
const two = aggregateYearReview({
  year: 2026,
  sessions: [session(), session({ instanceName: 'Instance B' })],
  downloads: [],
  collectedFrom: '2026-03-15',
})
assert(two.launchCount === 2, '启动次数 = 会话条数')
assert(two.totalDurationSec === 7200, '总时长累加')
assert(two.collectedFrom === '2026-03-15', '采集起点透传')

// 3) 月度归桶（UTC 时间戳按本地时区解析，断言用月份差而非绝对值）
const mar = aggregateYearReview({
  year: 2026,
  sessions: [session({ startedAt: '2026-03-15T10:00:00Z' })],
  downloads: [],
  collectedFrom: null,
})
const nonZeroMonths = mar.monthlySessions.filter((n) => n > 0).length
assert(nonZeroMonths === 1, '月度：恰好一个非零桶')
assert(mar.monthlySessions.reduce((a, b) => a + b, 0) === 1, '月度：合计等于会话数')

// 4) 无法解析的时间戳不进桶，但时长与次数仍计入
const bad = aggregateYearReview({
  year: 2026,
  sessions: [session({ startedAt: 'not-a-date' })],
  downloads: [],
  collectedFrom: null,
})
assert(bad.launchCount === 1, '坏时间戳：会话仍计数')
assert(bad.totalDurationSec === 3600, '坏时间戳：时长仍计入')
assert(bad.monthlySessions.every((n) => n === 0), '坏时间戳：不进月桶')

// 5) 首次 / 末次会话按时间戳字典序
const range = aggregateYearReview({
  year: 2026,
  sessions: [
    session({ startedAt: '2026-06-01T00:00:00Z' }),
    session({ startedAt: '2026-02-01T00:00:00Z' }),
    session({ startedAt: '2026-09-01T00:00:00Z' }),
  ],
  downloads: [],
  collectedFrom: '2026-02-01',
})
assert(range.firstSessionAt === '2026-02-01T00:00:00Z', '首次会话取最早')
assert(range.lastSessionAt === '2026-09-01T00:00:00Z', '末次会话取最晚')

// 6) 退出类型计数
const exits = aggregateYearReview({
  year: 2026,
  sessions: [
    session({ exitKind: 'normal' }),
    session({ exitKind: 'crash' }),
    session({ exitKind: 'crash' }),
    session({ exitKind: 'killed' }),
  ],
  downloads: [],
  collectedFrom: null,
})
assert(exits.exitKinds.normal === 1, '退出类型：normal 1 次')
assert(exits.exitKinds.crash === 2, '退出类型：crash 2 次')
assert(exits.exitKinds.killed === 1, '退出类型：killed 1 次')

// 7) 实例按时长排序，取前 5
const inst = aggregateYearReview({
  year: 2026,
  sessions: [
    session({ instanceName: 'A', durationSec: 100 }),
    session({ instanceName: 'B', durationSec: 500 }),
    session({ instanceName: 'C', durationSec: 300 }),
    session({ instanceName: 'B', durationSec: 200 }),
  ],
  downloads: [],
  collectedFrom: null,
})
assert(inst.topInstances[0].key === 'B', '实例排序：B 时长最长（700）')
assert(inst.topInstances[0].count === 700, '实例排序：同实例时长累加')
assert(inst.topInstances[1].key === 'C', '实例排序：C 第二（300）')
assert(inst.topInstances[2].key === 'A', '实例排序：A 第三（100）')

// 8) 排序在 count 相同时按 key 字典序（结果稳定）
const tie = aggregateYearReview({
  year: 2026,
  sessions: [
    session({ gameVersion: '1.20.1' }),
    session({ gameVersion: '1.16.5' }),
    session({ gameVersion: '1.18.2' }),
  ],
  downloads: [],
  collectedFrom: null,
})
assert(tie.topVersions.length === 3, '版本：三条')
assert(
  tie.topVersions[0].key === '1.16.5' &&
    tie.topVersions[1].key === '1.18.2' &&
    tie.topVersions[2].key === '1.20.1',
  '版本：count 相同时按 key 字典序',
)

// 9) 加载器缺失按 vanilla 计
const loader = aggregateYearReview({
  year: 2026,
  sessions: [session({ loader: null }), session({ loader: 'forge' })],
  downloads: [],
  collectedFrom: null,
})
assert(loader.topLoaders.some((l) => l.key === 'vanilla'), '加载器：null 记 vanilla')
assert(loader.topLoaders.some((l) => l.key === 'forge'), '加载器：forge 记录')

// 10) 榜单上限 5
const many = aggregateYearReview({
  year: 2026,
  sessions: Array.from({ length: 8 }, (_, i) =>
    session({ instanceName: `I${i}`, durationSec: (i + 1) * 100 }),
  ),
  downloads: [],
  collectedFrom: null,
})
assert(many.topInstances.length === 5, '榜单：上限 5')

// 11) 下载数量按类型合计
const dl = aggregateYearReview({
  year: 2026,
  sessions: [],
  downloads: [
    { completedAt: '2026-03-15T10:00:00Z', kind: 'mod', count: 1 },
    { completedAt: '2026-03-16T10:00:00Z', kind: 'mod', count: 1 },
    { completedAt: '2026-03-17T10:00:00Z', kind: 'instance', count: 1 },
    { completedAt: '2026-03-18T10:00:00Z', kind: 'save', count: 2 },
  ],
  collectedFrom: null,
})
assert(dl.downloadCounts.mod === 2, '下载：mod 合计 2')
assert(dl.downloadCounts.instance === 1, '下载：instance 1')
assert(dl.downloadCounts.save === 2, '下载：save 的 count 累加')
assert(dl.totalDownloads === 5, '下载：总数为 count 之和')

// 12) 下载记录不含字节等维度（只记数量）
assert(!('bytes' in dl.downloadCounts), '下载：不统计字节')

// 13) 时长拆分
assert(splitDuration(0).hours === 0 && splitDuration(0).minutes === 0, '时长拆分：0')
assert(splitDuration(3600).hours === 1 && splitDuration(3600).minutes === 0, '时长拆分：1 小时')
assert(splitDuration(3660).hours === 1 && splitDuration(3660).minutes === 1, '时长拆分：1 小时 1 分')
assert(splitDuration(59).minutes === 0, '时长拆分：不足 1 分记 0')
assert(splitDuration(-100).hours === 0, '时长拆分：负值归零')

if (failed > 0) {
  console.error(`${failed} 项失败`)
  process.exit(1)
}
console.log('ok')
