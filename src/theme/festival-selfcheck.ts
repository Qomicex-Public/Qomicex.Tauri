// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 自检：节日判定 + 农历查表的可运行验证。
 * 运行（Node 24+ 支持 type stripping）：
 *   node --experimental-strip-types src/theme/festival-selfcheck.ts
 * 全部通过打印 ok，否则非零退出。
 */
import {
  FESTIVALS,
  getFestival,
  nextFestival,
  resolveActiveFestival,
  type FestivalId,
} from './festivals.ts'
import {
  LUNAR_NEW_YEAR,
  LUNAR_NEW_YEAR_MAX_YEAR,
  LUNAR_NEW_YEAR_MIN_YEAR,
  lunarNewYear,
} from './lunar.ts'

let failed = 0
function assert(cond: boolean, msg: string): void {
  if (!cond) {
    failed++
    console.error('FAIL:', msg)
  }
}

const d = (y: number, m: number, day: number): Date => new Date(y, m - 1, day)
const at = (y: number, m: number, day: number): FestivalId | null =>
  resolveActiveFestival(d(y, m, day))

// 1) 周年窗口：2026-12-31 ~ 2027-01-03
assert(at(2026, 12, 31) === 'anniversary-1', '周年：2026-12-31 生效')
assert(at(2027, 1, 1) === 'anniversary-1', '周年：2027-01-01 生效')
assert(at(2027, 1, 3) === 'anniversary-1', '周年：窗口末日生效')
assert(at(2027, 1, 4) === null, '周年：窗口外不生效')

// 2) 元旦：2027 已并入周年，2028 起独立生效
assert(at(2027, 1, 2) === 'anniversary-1', '元旦：2027 让位周年')
assert(at(2028, 1, 1) === 'new-year', '元旦：2028 独立生效')
assert(at(2028, 1, 3) === 'new-year', '元旦：窗口末日生效')
assert(at(2028, 1, 4) === null, '元旦：窗口外不生效')

// 3) 圣诞
assert(at(2026, 12, 24) === 'christmas', '圣诞：12-24 生效')
assert(at(2026, 12, 26) === 'christmas', '圣诞：12-26 生效')
assert(at(2026, 12, 23) === null, '圣诞：12-23 不生效')
assert(at(2026, 12, 27) === null, '圣诞：12-27 不生效')

// 4) 周年与圣诞不重叠（12-31 起周年，圣诞止于 12-26）
assert(at(2026, 12, 26) === 'christmas', '圣诞与周年窗口不重叠')

// 5) 万圣节
assert(at(2026, 10, 31) === 'halloween', '万圣节：10-31 生效')
assert(at(2026, 10, 30) === null, '万圣节：10-30 不生效')
assert(at(2026, 11, 1) === null, '万圣节：11-01 不生效')

// 6) 春节：农历初一至初七，逐年核对（数据由 Intl 扫描得出）
const SPRING: [number, number, number][] = [
  [2027, 2, 7],
  [2028, 1, 26],
  [2029, 2, 13],
  [2030, 2, 2],
  [2031, 1, 23],
  [2032, 2, 11],
  [2033, 1, 31],
  [2034, 2, 19],
  [2035, 2, 8],
]
for (const [y, m, day] of SPRING) {
  assert(at(y, m, day) === 'spring-festival', `春节：${y} 正月初一（${m}-${day}）生效`)
  const end = new Date(y, m - 1, day + 6)
  assert(
    at(y, end.getMonth() + 1, end.getDate()) === 'spring-festival',
    `春节：${y} 初七生效`,
  )
  const before = new Date(y, m - 1, day - 1)
  assert(
    at(y, before.getMonth() + 1, before.getDate()) === null,
    `春节：${y} 除夕不生效`,
  )
  const after = new Date(y, m - 1, day + 7)
  assert(
    at(y, after.getMonth() + 1, after.getDate()) === null,
    `春节：${y} 初八不生效`,
  )
}

// 7) 春节跨月边界：2028 春节 1-26 起，初七落在 2-1
assert(at(2028, 2, 1) === 'spring-festival', '春节：2028 初七跨月（2-1）生效')
assert(at(2028, 1, 25) === null, '春节：2028 除夕（1-25）不生效')

// 8) 农历表边界：表外年份返回 null，春节不生效且不抛错
assert(lunarNewYear(2026) === null, '农历表：2026 在表外返回 null')
assert(lunarNewYear(2036) === null, '农历表：2036 在表外返回 null')
assert(lunarNewYear(2027) !== null, '农历表：2027 在表内')
assert(at(2026, 2, 17) === null, '春节：表外年份不生效（2026 春节不命中）')
assert(at(2036, 2, 1) === null, '春节：表外年份不生效（2036）')

// 9) 农历表数据与判定一致
for (const [y, [m, day]] of Object.entries(LUNAR_NEW_YEAR)) {
  const [em, ed] = lunarNewYear(Number(y))!
  assert(em === m && ed === day, `农历表：${y} 查表结果一致`)
}

// 10) 重叠时优先级决胜：构造一个同时命中圣诞与元旦的日期不存在，故验证优先级序
const byPriority = [...FESTIVALS].sort((a, b) => b.priority - a.priority)
assert(byPriority[0].id === 'anniversary-1', '优先级：周年最高')
assert(byPriority[byPriority.length - 1].id === 'halloween', '优先级：万圣节最低')
assert(
  new Set(FESTIVALS.map((f) => f.priority)).size === FESTIVALS.length,
  '优先级：数值不重复（重叠时结果确定）',
)

// 11) 注册表无重复 id，且均可按 id 取回
assert(new Set(FESTIVALS.map((f) => f.id)).size === FESTIVALS.length, '注册表：id 唯一')
for (const f of FESTIVALS) {
  assert(getFestival(f.id)?.id === f.id, `注册表：getFestival(${f.id})`)
}
assert(getFestival('nonexistent') === null, '注册表：未知 id 返回 null')

// 12) 普通日期不命中任何节日
assert(at(2026, 12, 12) === null, '普通日期：2026-12-12 无节日')
assert(at(2026, 6, 15) === null, '普通日期：2026-06-15 无节日')
assert(at(2026, 1, 1) === 'new-year', '普通日期：2026-01-01 元旦生效')

// 13) 闰年 2 月不误判
assert(at(2028, 2, 29) === null, '闰年：2028-02-29 无节日')
assert(at(2024, 2, 29) === null, '闰年：2024-02-29 无节日')

// 14) nextFestival：从圣诞前能找到圣诞
const upcoming = nextFestival(d(2026, 12, 20))
assert(upcoming?.id === 'christmas', 'nextFestival：2026-12-20 之后是圣诞')
assert(
  upcoming !== null &&
    upcoming.date.getMonth() === 11 &&
    upcoming.date.getDate() === 24,
  'nextFestival：圣诞日期正确',
)

// 15) nextFestival：周年前能找到周年
const anniv = nextFestival(d(2026, 12, 27))
assert(anniv?.id === 'anniversary-1', 'nextFestival：2026-12-27 之后是周年')

// 16) nextFestival：当前已有节日时不返回今天（从次日算起）
const fromActive = nextFestival(d(2026, 12, 25))
assert(
  fromActive !== null && fromActive.date.getDate() !== 25,
  'nextFestival：从次日算起，不返回当天',
)

// 17) 时区：判定基于本地日期，不受 UTC 换算影响
const lateNight = new Date(2026, 11, 31, 23, 59, 59)
assert(resolveActiveFestival(lateNight) === 'anniversary-1', '时区：本地 12-31 23:59 命中周年')
const earlyMorning = new Date(2027, 0, 1, 0, 0, 1)
assert(resolveActiveFestival(earlyMorning) === 'anniversary-1', '时区：本地 01-01 00:00 命中周年')

// 18) 表范围常量与表数据一致
const years = Object.keys(LUNAR_NEW_YEAR).map(Number)
assert(Math.min(...years) === LUNAR_NEW_YEAR_MIN_YEAR, '农历表：最小年份常量一致')
assert(Math.max(...years) === LUNAR_NEW_YEAR_MAX_YEAR, '农历表：最大年份常量一致')

if (failed > 0) {
  console.error(`${failed} 项失败`)
  process.exit(1)
}
console.log('ok')
