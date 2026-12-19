#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// src/lib/game-version-sort.ts 的回归测试（issue #448）。
// 锁资源详情页游戏版本下拉按新→旧自然序排列：数字段按数值比较，
// 同前缀下数字段大于后缀（1.21.5 > 1.21.5-pre1），多数字段更大（1.21.1 > 1.21）。
//
// 运行：pnpm run test:game-version-sort

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = join(root, 'src', 'lib', 'game-version-sort.ts')
const tsc = join(root, 'node_modules', 'typescript', 'bin', 'tsc')

const outDir = mkdtempSync(join(tmpdir(), 'qmx-game-version-sort-'))
let checks = 0

function check(name, actual, expected) {
  assert.deepEqual(
    actual,
    expected,
    `${name}\n  期望: ${JSON.stringify(expected)}\n  实际: ${JSON.stringify(actual)}`,
  )
  checks += 1
}

try {
  execFileSync(
    process.execPath,
    [tsc, source, '--outDir', outDir, '--module', 'commonjs', '--target', 'es2020', '--skipLibCheck'],
    { stdio: 'inherit' },
  )
  const require = createRequire(import.meta.url)
  const { compareGameVersions } = require(join(outDir, 'game-version-sort.js'))
  const desc = (list) => [...list].sort((a, b) => compareGameVersions(b, a))

  check('数字段按数值而非字典序', desc(['1.21.2', '1.21.11', '1.21.3']), ['1.21.11', '1.21.3', '1.21.2'])
  check('新大版本在前', desc(['1.20.1', '26.1', '1.21.5']), ['26.1', '1.21.5', '1.20.1'])
  check('多段数字更大', compareGameVersions('1.21.1', '1.21') > 0, true)
  check('正式版大于同号预发布', compareGameVersions('1.21.5', '1.21.5-pre1') > 0, true)
  check('快照按年份周数排序', desc(['24w14a', '24w10a', '24w14b']), ['24w14b', '24w14a', '24w10a'])
  check('快照与非标准标识保持区分', compareGameVersions('24w10a', '24w14potato') !== 0, true)
  check('快照与正式版排后', compareGameVersions('24w14a', '1.21.5') < 0, true)
  check('相等返回 0', compareGameVersions('1.21.5', '1.21.5'), 0)

  console.log(`game-version-sort: ${checks} checks passed`)
} finally {
  rmSync(outDir, { recursive: true, force: true })
}
