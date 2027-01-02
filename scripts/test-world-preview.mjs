#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const outDir = mkdtempSync(join(root, 'node_modules', '.qomicex-world-preview-'))
const tsc = join(root, 'node_modules', 'typescript', 'bin', 'tsc')
const sources = ['world-points.ts', 'world-structures.ts', 'world-seed.ts']
  .map((name) => join(root, 'src', 'lib', name))

let pointsModule
let structuresModule
let seedModule
try {
  writeFileSync(join(outDir, 'package.json'), '{"type":"module"}\n')
  execFileSync(process.execPath, [
    tsc, ...sources, '--outDir', outDir, '--rootDir', join(root, 'src'),
    '--module', 'esnext', '--moduleResolution', 'bundler',
    '--target', 'es2022', '--allowImportingTsExtensions', '--rewriteRelativeImportExtensions',
    '--skipLibCheck',
  ], { stdio: 'inherit' })
  ;[pointsModule, structuresModule, seedModule] = await Promise.all([
    import(pathToFileURL(join(outDir, 'lib', 'world-points.js')).href),
    import(pathToFileURL(join(outDir, 'lib', 'world-structures.js')).href),
    import(pathToFileURL(join(outDir, 'lib', 'world-seed.js')).href),
  ])
} finally {
  rmSync(outDir, { recursive: true, force: true })
}

const { blockAt, parsePins, teleportCommand } = pointsModule
const { byDistance, predictStructures, structurePlacements } = structuresModule
const { parseCoordinates, parseWorldSeed, slimeChunk, visibleBiomes } = seedModule

for (const input of ['-17, +6', ' -17 6 ', '-17，6']) {
  assert.deepEqual(parseCoordinates(input), { x: -17, z: 6 })
}
for (const input of ['2.2 3', '3 4 5', '1e3,2', '1,', '30000000 1', '-30000000 0']) {
  assert.equal(parseCoordinates(input), null)
}
assert.equal(parseWorldSeed('-9223372036854775808'), -(1n << 63n))
assert.equal(parseWorldSeed('0'), 0n)
assert.equal(parseWorldSeed('9223372036854775808'), null)
assert.equal(parseWorldSeed(''), null)
assert.equal(slimeChunk(0n, 0, 10), true)
assert.equal(slimeChunk(0n, 0, 11), false)
assert.equal(slimeChunk(-9123456789012345678n, -20, -19), true)
assert.equal(slimeChunk(-9123456789012345678n, -1800000, -1799995), true)
assert.equal(slimeChunk(-9123456789012345678n, -1800000, -1799994), false)
const bounds = { left: -128, top: -256, right: 64, bottom: 0 }
assert.deepEqual(visibleBiomes(bounds, 0, (col, row) => {
  assert.equal(row, -1)
  return new Uint8Array(col === -1 ? [1, 2, 1, 2] : [3, 4, 3, 4])
}), [
  { id: 2, x: -64, z: -192, share: 2 / 3 },
  { id: 3, x: 64, z: -192, share: 1 / 3 },
])
assert.deepEqual(visibleBiomes(bounds, -1, () => undefined), [])

assert.deepEqual(blockAt({ lat: 0.1, lng: -16.1 }), { x: -17, z: -1 })
assert.deepEqual(blockAt({ lat: -1.8, lng: 2.9 }), { x: 2, z: 1 })
assert.equal(teleportCommand(-17, 0, -1), '/tp -17 0 -1')
assert.equal(teleportCommand(5, undefined, -6), '/tp 5 ~ -6')
assert.equal(teleportCommand(30000000, 64, 1), null)
assert.equal(teleportCommand(1, NaN, 2), null)
assert.equal(teleportCommand(1.2, 64, 2), null)

const pin = { name: '营地 <A>', x: 1, y: 0, z: -7 }
assert.deepEqual(parsePins(null), [])
assert.deepEqual(parsePins(JSON.stringify([pin])), [pin])
for (const value of ['{', '{}', '[null]', '[{"x":1,"z":2}]', JSON.stringify([{ ...pin, name: 'x'.repeat(65) }])]) {
  assert.throws(() => parsePins(value))
}

const seed = '-9123456789012345678'
const placements = (kind, seed, x, z, era = 'modern') => byDistance(structurePlacements(kind, seed, x, z, era), x, z)
const rings = placements('stronghold', seed, 0, 0)
assert.equal(rings.length, 128)
assert.equal(new Set(rings.map(({ x, z }) => `${x},${z}`)).size, 128)
assert.notDeepEqual(rings, placements('stronghold', '-9123456789012345677', 0, 0))
assert.ok(placements('stronghold', '0', 0, 0).some(({ x, z }) => x === -200 && z === -1688))
// 第 (0,0) 分区的种子与盐相消，Java Random(0) 的前两次 nextInt(26) 都是 18。
assert.ok(placements('village', '-10387312', 0, 0).some(({ x, z }) => x === 296 && z === 296))
assert.ok(placements('village', '186643054218580', 0, 0).some(({ x, z }) => x === 120 && z === 216))
assert.ok(placements('village', '186643054218581', 0, 0).some(({ x, z }) => x === 360 && z === 200))
// (-1,-1) 分区抵消两轴偏移与村庄盐；三角分布每轴消耗两次 nextInt。
assert.ok(placements('village', '474760728941', -1, -1).some(({ x, z }) => x === -248 && z === -248))
assert.ok(placements('monument', '-10387313', 0, 0).some(({ x, z }) => x === 392 && z === 120))
assert.ok(placements('mansion', '-10387319', 0, 0).some(({ x, z }) => x === 232 && z === 776))
for (const kind of ['stronghold', 'village', 'monument', 'mansion']) {
  const points = placements(kind, seed, -17, -1)
  assert.ok(points.length > 0 && (kind === 'stronghold' || points.length <= 81))
  for (const [index, { x, z, distance }] of points.entries()) {
    assert.ok((x & 15) === 8 && (z & 15) === 8)
    assert.equal(distance, Math.hypot(x + 17, z + 1))
    if (index) assert.ok(points[index - 1].distance <= distance)
    const radius = kind === 'mansion' ? 320 : 128
    if (kind !== 'stronghold') assert.ok(Math.abs((x >> 4) + 2) <= radius && Math.abs((z >> 4) + 1) <= radius)
  }
}
for (const invalid of ['', '1e3', '9223372036854775808', '-9223372036854775809']) {
  assert.throws(() => placements('village', invalid, 0, 0), RangeError)
}
assert.throws(() => placements('village', '0', Infinity, 0), RangeError)
assert.deepEqual(placements('village', '', 0, 0, 'legacy'), [])
assert.equal(placements('stronghold', '0', 0, 0, 'caves').length, 1)
assert.ok(placements('village', '-10387312', 0, 0, 'classic').some(({ x, z }) => x === 8 && z === 72))
const modern = { era: 'modern', largeBiomes: false }
const confirmed = { x: 8, z: -8, confirmed: true }
const unknown = { x: 40, z: 72, confirmed: false }
assert.deepEqual(predictStructures('village', '', 0, 0, { ...modern, era: 'classic' }, [unknown, confirmed]), [
  { x: 8, z: -8, status: 'confirmed', distance: Math.hypot(8, -8) },
])
for (const kind of ['village', 'mansion', 'monument']) {
  const grid = placements(kind, seed, 0, 0).map(({ x, z }) => ({ x, z, confirmed: false }))
  const filtered = predictStructures(kind, seed, 0, 0, modern, grid)
  assert.ok(filtered.length < grid.length)
  assert.ok(filtered.every((p) => p.status === 'candidate'))
  const rejected = grid.find((p) => !filtered.some((f) => f.x === p.x && f.z === p.z))
  const saved = predictStructures(kind, seed, 0, 0, modern, [{ ...rejected, confirmed: true }])
  assert.equal(saved[0].status, 'confirmed')
}
// 放置随机数只取低 48 位，气候噪声必须使用完整的种子。
const highBitSeed = (BigInt(seed) + (1n << 48n)).toString()
const grid = placements('village', seed, 0, 0).map(({ x, z }) => ({ x, z, confirmed: false }))
assert.deepEqual(placements('village', seed, 0, 0), placements('village', highBitSeed, 0, 0))
const villages = predictStructures('village', seed, 0, 0, modern, grid)
assert.notDeepEqual(villages, predictStructures('village', highBitSeed, 0, 0, modern, grid))
assert.notDeepEqual(villages, predictStructures('village', seed, 0, 0, { ...modern, largeBiomes: true }, grid))
console.log('PASS world preview')
