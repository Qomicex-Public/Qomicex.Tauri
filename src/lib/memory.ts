// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

export const MEMORY_MIN_MB = 512
export const MEMORY_STEP_MB = 256
export const MEMORY_AUTO_RATIO = 0.7

/** 自动内存：按总内存的 70% 推荐，对齐滑杆 step 网格。 */
export function memoryAutoMb(totalMb: number): number {
  const stepped = Math.round((totalMb * MEMORY_AUTO_RATIO) / MEMORY_STEP_MB) * MEMORY_STEP_MB
  return Math.max(MEMORY_MIN_MB, Math.min(stepped, memorySliderMax(totalMb)))
}

/** 滑杆上界：对齐到 min + n * step，保证能拖到最右端。 */
export function memorySliderMax(totalMb: number): number {
  const total = Math.max(0, Math.floor(totalMb))
  if (total <= MEMORY_MIN_MB) return MEMORY_MIN_MB
  return Math.floor((total - MEMORY_MIN_MB) / MEMORY_STEP_MB) * MEMORY_STEP_MB + MEMORY_MIN_MB
}
