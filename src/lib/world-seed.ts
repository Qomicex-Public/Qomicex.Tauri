// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { validColumn } from './world-points.ts'

export function parseCoordinates(value: string) {
  const match = /^([+-]?\d+)(?:\s*[,，]\s*|\s+)([+-]?\d+)$/.exec(value.trim())
  if (!match) return null
  const point = { x: Number(match[1]), z: Number(match[2]) }
  return validColumn(point) ? point : null
}

export function parseWorldSeed(value: string) {
  if (!/^-?\d{1,19}$/.test(value)) return null
  const seed = BigInt(value)
  return BigInt.asIntN(64, seed) === seed ? seed : null
}

export function slimeChunk(seed: bigint, cx: number, cz: number) {
  // Java 先以 int 回绕，只有 Z² 在乘系数前提升到 long。
  const salt =
    BigInt(Math.imul(Math.imul(cx, cx), 4987142)) +
    BigInt(Math.imul(cx, 5947611)) +
    BigInt(Math.imul(cz, cz)) * 4392871n +
    BigInt(Math.imul(cz, 389711))
  let state = (seed + salt) ^ 987234911n ^ 25214903917n
  let bits: number
  do {
    state = BigInt.asUintN(48, state * 25214903917n + 11n)
    bits = Number(state >> 17n)
  } while (bits >= 2147483640)
  return bits % 10 === 0
}

export interface BiomeArea {
  id: number
  share: number
  x: number
  z: number
}

// 只统计视口与已加载采样格的交集，避免 Leaflet 在边缘预取的瓦片影响占比。
export function visibleBiomes(
  bounds: { left: number; top: number; right: number; bottom: number },
  zoom: number,
  getTile: (col: number, row: number) => Uint8Array | undefined,
) {
  const { left, top, right, bottom } = bounds
  const width = 256 / 2 ** zoom
  const centerX = (left + right) / 2
  const centerZ = (top + bottom) / 2
  const totals = new Map<number, BiomeArea & { distance: number }>()
  let area = 0
  for (let row = Math.floor(top / width); row < Math.ceil(bottom / width); row++) {
    for (let col = Math.floor(left / width); col < Math.ceil(right / width); col++) {
      const ids = getTile(col, row)
      if (!ids) continue
      const size = Math.sqrt(ids.length)
      const step = width / size
      for (let j = 0; j < size; j++) {
        const z = row * width + j * step
        const dz = Math.min(bottom, z + step) - Math.max(top, z)
        if (dz <= 0) continue
        for (let i = 0; i < size; i++) {
          const x = col * width + i * step
          const dx = Math.min(right, x + step) - Math.max(left, x)
          if (dx <= 0) continue
          const id = ids[j * size + i]
          const px = Math.floor(x + step / 2)
          const pz = Math.floor(z + step / 2)
          const distance = (px - centerX) ** 2 + (pz - centerZ) ** 2
          const item = totals.get(id)
          if (!item) totals.set(id, { id, x: px, z: pz, distance, share: dx * dz })
          else {
            item.share += dx * dz
            if (distance < item.distance) Object.assign(item, { x: px, z: pz, distance })
          }
          area += dx * dz
        }
      }
    }
  }
  return [...totals.values()]
    .sort((a, b) => b.share - a.share)
    .map(({ id, x, z, share }) => ({ id, x, z, share: share / area }))
}
