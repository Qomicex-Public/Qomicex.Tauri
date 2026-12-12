// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 节日主题注册表与生效判定（纯函数，无 DOM 依赖）。
 *
 * 判定只看**本地日期**：`Date` 的 `getFullYear/getMonth/getDate` 已按本地时区取值，
 * 不做 UTC 换算——用户感知的「今天」就是本地今天。
 *
 * 多个节日窗口重叠时按 `priority` 决胜（数值大者优先），保证结果确定。
 */

import { lunarNewYear } from './lunar.ts'

export type FestivalId =
  | 'anniversary-1'
  | 'new-year'
  | 'christmas'
  | 'spring-festival'
  | 'halloween'

export interface Festival {
  id: FestivalId
  /** 判定该节日在给定本地日期是否生效；仅在表内年份或对应规则内返回 true。 */
  matches: (year: number, month: number, day: number) => boolean
  /** 重叠时的决胜优先级，数值大者优先。 */
  priority: number
}

const inRange = (day: number, start: number, end: number): boolean =>
  day >= start && day <= end

export const FESTIVALS: readonly Festival[] = [
  {
    // 启动器 2026-01-01 开始，2027-01-01 满一周年。与元旦合并窗口，避免两个节日打架；
    // 2027 之后不再命中（`year` 限定），通用元旦主题由 new-year 接管。
    id: 'anniversary-1',
    matches: (year, month, day) =>
      (year === 2026 && month === 12 && day === 31) ||
      (year === 2027 && month === 1 && inRange(day, 1, 3)),
    priority: 100,
  },
  {
    id: 'new-year',
    matches: (year, month, day) =>
      // 2027 的元旦窗口已并入周年主题，避免重复生效。
      year !== 2027 && month === 1 && inRange(day, 1, 3),
    priority: 90,
  },
  {
    id: 'christmas',
    matches: (_year, month, day) => month === 12 && inRange(day, 24, 26),
    priority: 70,
  },
  {
    id: 'spring-festival',
    // 农历正月初一至初七；表外年份返回 null（春节不生效）。
    matches: (year, month, day) => {
      const ny = lunarNewYear(year)
      if (!ny) return false
      const [nyMonth, nyDay] = ny
      const offset = Math.round(
        (Date.UTC(year, month - 1, day) - Date.UTC(year, nyMonth - 1, nyDay)) / 86400000,
      )
      return offset >= 0 && offset <= 6
    },
    priority: 60,
  },
  {
    id: 'halloween',
    matches: (_year, month, day) => month === 10 && day === 31,
    priority: 50,
  },
]

/** 按 id 取节日定义。 */
export function getFestival(id: string): Festival | null {
  return FESTIVALS.find((f) => f.id === id) ?? null
}

/**
 * 判定给定时刻生效的节日 id；无节日生效返回 null。
 *
 * @param now 取本地日期判定，默认当前时刻。
 */
export function resolveActiveFestival(now: Date = new Date()): FestivalId | null {
  const year = now.getFullYear()
  const month = now.getMonth() + 1
  const day = now.getDate()

  let best: Festival | null = null
  for (const festival of FESTIVALS) {
    if (!festival.matches(year, month, day)) continue
    if (!best || festival.priority > best.priority) best = festival
  }
  return best ? best.id : null
}

/** 下一次生效的节日及其本地日期（最多向前看 `horizonDays` 天）；找不到返回 null。 */
export function nextFestival(
  now: Date = new Date(),
  horizonDays = 400,
): { id: FestivalId; date: Date } | null {
  for (let i = 1; i <= horizonDays; i++) {
    const probe = new Date(now.getFullYear(), now.getMonth(), now.getDate() + i)
    const id = resolveActiveFestival(probe)
    if (id) return { id, date: probe }
  }
  return null
}
