// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 农历正月初一的公历日期静态查表。
 *
 * `src/theme/schema.ts` 注明「红线禁新依赖」，故不引入农历库，改为内置查表。
 * 超出表范围返回 null（春节不生效，不报错）。
 *
 * 数据来源：`Intl.DateTimeFormat('zh-CN-u-ca-chinese')` 逐日扫描得出，
 * 覆盖 2027-2035。修改前请用同法复核，不要凭记忆填写。
 */
export const LUNAR_NEW_YEAR: Readonly<Record<number, readonly [number, number]>> = {
  2027: [2, 7],
  2028: [1, 26],
  2029: [2, 13],
  2030: [2, 2],
  2031: [1, 23],
  2032: [2, 11],
  2033: [1, 31],
  2034: [2, 19],
  2035: [2, 8],
}

/** 表内覆盖的年份范围（含）。 */
export const LUNAR_NEW_YEAR_MIN_YEAR = 2027
export const LUNAR_NEW_YEAR_MAX_YEAR = 2035

/**
 * 取某年正月初一的公历月日 `[month, day]`（1-12 / 1-31）。
 *
 * 表外年份返回 null。注意春节可能落在 1 月（跨年），年份仍按公历年取。
 */
export function lunarNewYear(year: number): readonly [number, number] | null {
  return LUNAR_NEW_YEAR[year] ?? null
}
