// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { LegacyRandom, NormalNoise, StructurePlacement, XoroshiroRandom } from 'deepslate/worldgen'
import type { WorldInfo } from '../types/index.ts'
import { validColumn } from './world-points.ts'

export type StructureKind = 'stronghold' | 'village' | 'monument' | 'mansion'
type Generation = NonNullable<WorldInfo['structureGeneration']>
type Point = { x: number; z: number }

const placements = {
  village: { spacing: 34, separation: 8, salt: 10387312 },
  monument: { spacing: 32, separation: 5, salt: 10387313, spread_type: 'triangular' },
  mansion: { spacing: 80, separation: 20, salt: 10387319, spread_type: 'triangular' },
}

function strongholds(seed: bigint, era: Generation['era']) {
  const random = new LegacyRandom(seed)
  // Java nextDouble 用 26+27 位。deepslate 0.28 仅取前 30 位，临界处会舍入到相邻区块。
  const next = () => ((random.nextInt() >>> 6) * 2 ** 27 + (random.nextInt() >>> 5)) / 2 ** 53
  let angle = next() * 2 * Math.PI
  let spread = 3
  let ring = 0
  let inRing = 0
  const chunks: [number, number][] = []
  // 1.19 前的群系搜索消耗同一个随机流，不能跳过搜索继续外推后续要塞。
  const count = era === 'modern' ? 128 : 1
  for (let i = 0; i < count; i++) {
    const distance = 128 + 192 * ring + (next() - 0.5) * 80
    chunks.push([Math.round(Math.cos(angle) * distance), Math.round(Math.sin(angle) * distance)])
    random.consume(2) // 每个群系搜索独立 fork 一次 nextLong。
    angle += 2 * Math.PI / spread
    if (++inRing === spread) {
      ring++
      inRing = 0
      spread = Math.min(spread + Math.floor(2 * spread / (ring + 1)), count - i)
      angle += next() * 2 * Math.PI
    }
  }
  return chunks
}

export function byDistance<T extends Point>(points: T[], x: number, z: number) {
  return points.map((p) => ({ ...p, distance: Math.hypot(p.x - x, p.z - z) }))
    .sort((a, b) => a.distance - b.distance)
}

export function structurePlacements(kind: StructureKind, worldSeed: string, x: number, z: number, era: Generation['era']) {
  if (!validColumn({ x, z })) throw new RangeError('Invalid search center')
  if (era === 'legacy') return []
  if (!/^-?\d{1,19}$/.test(worldSeed)) throw new RangeError('Invalid world seed')
  const seed = BigInt(worldSeed)
  if (BigInt.asIntN(64, seed) !== seed) throw new RangeError('Invalid world seed')
  const cx = Math.floor(x / 16)
  const cz = Math.floor(z / 16)
  // 府邸分区更大，按四个分区扩展搜索半径，核对上限仍是 9 × 9。
  const radius = kind === 'mansion' ? 320 : 128
  const chunks = kind === 'stronghold' ? strongholds(seed, era) : StructurePlacement.fromJson({
    type: 'random_spread', ...placements[kind],
    spacing: kind === 'village' && era === 'classic' ? 32 : placements[kind].spacing,
  }).getPotentialStructureChunks(seed, cx - radius, cz - radius, cx + radius, cz + radius)
  return chunks
    .filter(([i, j]) => kind === 'stronghold' || (Math.abs(i - cx) <= radius && Math.abs(j - cz) <= radius))
    .map(([i, j]) => ({ x: i * 16 + 8, z: j * 16 + 8 }))
    .filter(validColumn)
}

// 1.18+ 的地表气候以 4 格为单位，先用 offset 偏移采样点。保留种子的完整 64 位。
function climate(seed: bigint, large: boolean) {
  const random = XoroshiroRandom.create(BigInt.asUintN(64, seed)).forkPositional()
  function noise(name: string, octave: number, amplitudes: number[], scaled = large) {
    const source = random.fromHashOf(`minecraft:${name}${scaled ? '_large' : ''}`)
    return new NormalNoise(1, octave - (scaled ? 2 : 0), amplitudes.length, 'legacy', amplitudes).create(source)
  }
  const offset = noise('offset', -3, [1, 1, 1, 0], false)
  const land = noise('continentalness', -9, [1, 1, 2, 2, 2, 1, 1, 1, 1])
  const temperature = noise('temperature', -10, [1.5, 0, 1, 0, 0, 0])
  const humidity = noise('vegetation', -8, [1, 1, 0, 0, 0, 0])
  const erosion = noise('erosion', -9, [1, 1, 0, 1, 1])
  const ridge = noise('ridge', -7, [1, 2, 1, 0, 0, 0], false)
  return (x: number, z: number) => {
    const qx = x >> 2
    const qz = z >> 2
    const sx = qx + 4 * offset.get3D(qx, 0, qz)
    const sz = qz + 4 * offset.get3D(qz, qx, 0)
    return {
      c: land.get2D(sx, sz), t: temperature.get2D(sx, sz), h: humidity.get2D(sx, sz),
      e: erosion.get2D(sx, sz), w: ridge.get2D(sx, sz),
    }
  }
}

// shortcut: 地表气候只能排除不匹配的候选，不能替代地形高度、洞穴和模板检查；存档起点优先。
function plausible(kind: StructureKind, { x, z }: Point, sample: ReturnType<typeof climate>) {
  if (kind === 'monument') {
    const { c, t } = sample(x, z)
    if (c < -1.05 || c >= -0.455 || t >= 0.55) return false
    for (let i = (x - 29) >> 2; i <= (x + 29) >> 2; i++) {
      for (let j = (z - 29) >> 2; j <= (z + 29) >> 2; j++) {
        const p = sample(i * 4, j * 4)
        if (p.c < -1.05 || (p.c >= -0.19 && Math.abs(p.w) > 0.05)) return false
      }
    }
    return true
  }
  // 府邸以区块内 (7,7) 为基准；村庄的起始模板围绕区块原点旋转。
  const delta = kind === 'mansion' ? 1 : 8
  const { c, t, h, e, w } = sample(x - delta, z - delta)
  const valley = Math.abs(w) < 0.05
  const upland = Math.abs(w) > 0.4 && Math.abs(w) < 0.93333334
  const coast = c < -0.11
  if (c < -0.19 || valley || (coast && w < 0 && !upland)) return false
  if (e < -0.78 || (e >= 0.55 && t >= -0.45 && !coast)) return false
  const plateau = c > 0.03 && (e < -0.375 || (upland && e < -0.2225))
  if (kind === 'mansion') return !plateau && t >= -0.15 && t < 0.2 && h >= 0.3
  if (t >= 0.55) return !plateau && (c < 0.03 || e >= 0.05) // 沙漠，排除恶地
  if (t >= 0.2) return !plateau && (h < -0.1 || (h < 0.1 && w > 0))
  if (t >= -0.15) return plateau ? h < 0.1 : h >= -0.35 && h < -0.1
  if (t >= -0.45) return h < -0.1 || (h >= 0.1 && h < 0.3)
  return h >= 0.3 || (h < 0.1 && (w <= 0 || (h >= -0.35 && h < -0.1)))
}

export function predictStructures(kind: StructureKind, worldSeed: string, x: number, z: number,
  generation: Generation, checked: (Point & { confirmed: boolean })[]) {
  let sample: ReturnType<typeof climate> | undefined
  const points = checked.filter((point) => {
    if (point.confirmed) return true
    if (generation.era === 'classic' || generation.era === 'legacy') return false
    sample ??= climate(BigInt(worldSeed), generation.largeBiomes)
    return plausible(kind, point, sample)
  }).map(({ x, z, confirmed }) => ({ x, z, status: confirmed ? 'confirmed' as const : 'candidate' as const }))
  return byDistance(points, x, z)
}
