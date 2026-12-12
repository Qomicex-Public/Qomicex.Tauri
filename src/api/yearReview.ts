// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { get, del } from './client.ts'
import type { YearReviewRaw } from '../lib/yearReview.ts'

/** 取某年的原始活动记录；year 省略时后端取当前年。 */
export function getYearReview(year?: number): Promise<YearReviewRaw> {
  const query = year === undefined ? '' : `?year=${year}`
  return get<YearReviewRaw>(`/year-review${query}`)
}

/** 有数据的年份列表（降序）。 */
export function getYearReviewYears(): Promise<number[]> {
  return get<number[]>('/year-review/years')
}

/** 清空本地活动日志。 */
export function clearYearReviewData(): Promise<unknown> {
  return del('/year-review/data')
}
