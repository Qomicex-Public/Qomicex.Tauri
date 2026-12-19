// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

type GameVersionSortKey =
  | { kind: 'snapshot'; year: number; week: number; suffix: string }
  | { kind: 'release'; nums: number[]; suffix: string }

/** 所有版本号走同一排序键：标准快照按年/周/字母，其余按数字段 + 后缀；非标准标识保留原文区分。 */
function gameVersionSortKey(v: string): GameVersionSortKey {
  const raw = v.trim()
  const snapshot = /^(\d{2})w(\d{2})([a-z])$/i.exec(raw)
  if (snapshot) {
    return {
      kind: 'snapshot',
      year: Number(snapshot[1]),
      week: Number(snapshot[2]),
      suffix: snapshot[3].toLowerCase(),
    }
  }
  const [core, ...rest] = raw.split(/[-+]/)
  const nums = core.split('.').map((part) => parseInt(part, 10) || 0)
  // 非标准标识（如 24w14potato）不能与纯数字版本比较出 0：把归一化原文作为末位区分。
  const suffix = [rest.join('-'), /[a-z]/i.test(core) ? raw.toLowerCase() : ''].filter(Boolean).join('|')
  return { kind: 'release', nums, suffix }
}

/**
 * 宽松自然序比较 MC 版本号：`1.21.11` > `1.21.2`，`1.21.5` > `1.21.5-pre1`，
 * `26.1` > `1.21`，`1.21.1` > `1.21`。用于版本下拉按新→旧排列。
 */
export function compareGameVersions(a: string, b: string): number {
  const ka = gameVersionSortKey(a)
  const kb = gameVersionSortKey(b)
  if (ka.kind === 'snapshot' && kb.kind === 'snapshot') {
    if (ka.year !== kb.year) return ka.year - kb.year
    if (ka.week !== kb.week) return ka.week - kb.week
    return ka.suffix.localeCompare(kb.suffix)
  }
  if (ka.kind !== kb.kind) {
    // 快照与正式版混排时，正式版排在快照之后（新→旧时正式版在前）。
    return ka.kind === 'snapshot' ? -1 : 1
  }
  if (ka.kind !== 'release' || kb.kind !== 'release') return 0
  const shared = Math.min(ka.nums.length, kb.nums.length)
  for (let i = 0; i < shared; i += 1) {
    if (ka.nums[i] !== kb.nums[i]) return ka.nums[i] - kb.nums[i]
  }
  if (ka.nums.length !== kb.nums.length) return ka.nums.length - kb.nums.length
  if (ka.suffix === kb.suffix) return (a.trim().toLowerCase() < b.trim().toLowerCase() ? -1 : a.trim().toLowerCase() > b.trim().toLowerCase() ? 1 : 0)
  if (!ka.suffix) return 1
  if (!kb.suffix) return -1
  return ka.suffix.localeCompare(kb.suffix, undefined, { numeric: true })
}
