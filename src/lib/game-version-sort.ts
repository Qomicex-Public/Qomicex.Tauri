// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 宽松自然序比较 MC 版本号：`1.21.11` > `1.21.2`，`1.21.5` > `1.21.5-pre1`，
 * `26.1` > `1.21`，`1.21.1` > `1.21`。用于版本下拉按新→旧排列。
 */
export function compareGameVersions(a: string, b: string): number {
  // 快照标识（24w14a）：年份、周数、字母分别比较；否则退化为按数字段解析的正式/预发布版本。
  const snapshot = /^(\d{2})w(\d{2})([a-z])$/i
  const sa = snapshot.exec(a.trim())
  const sb = snapshot.exec(b.trim())
  if (sa && sb) {
    const ya = Number(sa[1])
    const yb = Number(sb[1])
    if (ya !== yb) return ya - yb
    const wa = Number(sa[2])
    const wb = Number(sb[2])
    if (wa !== wb) return wa - wb
    return sa[3].toLowerCase().localeCompare(sb[3].toLowerCase())
  }
  const parse = (v: string) => {
    const [core, ...rest] = v.trim().split(/[-+]/)
    const nums = core.split('.').map((part) => parseInt(part, 10) || 0)
    return { nums, suffix: rest.join('-') }
  }
  const pa = parse(a)
  const pb = parse(b)
  const shared = Math.min(pa.nums.length, pb.nums.length)
  for (let i = 0; i < shared; i += 1) {
    if (pa.nums[i] !== pb.nums[i]) return pa.nums[i] - pb.nums[i]
  }
  if (pa.nums.length !== pb.nums.length) return pa.nums.length - pb.nums.length
  if (pa.suffix === pb.suffix) return 0
  if (!pa.suffix) return 1
  if (!pb.suffix) return -1
  return pa.suffix.localeCompare(pb.suffix, undefined, { numeric: true })
}
