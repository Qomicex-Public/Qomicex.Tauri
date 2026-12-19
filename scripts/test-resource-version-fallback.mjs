#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// src/lib/resourceVersionFallback.ts 的回归测试（issue #581 / #583）。
//
// 做法与 test-sidebar-order.mjs 一致：用仓库自带 tsc 编译真实源码到临时目录再断言。
//
// 守的契约：
//   1. 缓存 key 区分加载器；全量回退查询（无 loader）不与原生查询共键
//   2. 回退候选排除实例 loader 版本；Fabric 仅在 Connector 存在且实例非 Fabric 时保留
//   3. 版本标注：loader 标签去重、其他 loader 标记、信雅互联转译标记
//   4. 依赖查询 loader：实例 loader 优先，其次 Connector 的 fabric，再退回版本声明
//
// 运行：node scripts/test-resource-version-fallback.mjs

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = join(root, 'src', 'lib', 'resourceVersionFallback.ts')
const tsc = join(root, 'node_modules', 'typescript', 'bin', 'tsc')

const outDir = mkdtempSync(join(tmpdir(), 'qmx-version-fallback-'))
let checks = 0

function check(name, actual, expected) {
  assert.deepEqual(
    actual,
    expected,
    `${name}\n  期望: ${JSON.stringify(expected)}\n  实际: ${JSON.stringify(actual)}`,
  )
  checks += 1
}

const v = (id, loaders) => ({ id, loaders })

try {
  execFileSync(
    process.execPath,
    [tsc, source, '--outDir', outDir, '--module', 'commonjs', '--target', 'es2020', '--skipLibCheck'],
    { stdio: 'inherit' },
  )
  const require = createRequire(import.meta.url)
  const {
    describeVersionChoice,
    normalizeLoader,
    pickFallbackVersions,
    versionCacheKey,
    versionLoaderUsed,
  } = require(join(outDir, 'resourceVersionFallback.js'))

  // ---- 1. 缓存 key ----
  check('loader 小写归一并入 key', normalizeLoader(' NeoForge '), 'neoforge')
  check('空 loader 归为空串', normalizeLoader(undefined), '')
  check('不同 loader 不同 key', versionCacheKey('R', '1.20.1', 'neoforge') !== versionCacheKey('R', '1.20.1', 'fabric'), true)
  check('原生 key 不与全量 key 同键', versionCacheKey('R', '1.20.1', 'neoforge') !== versionCacheKey('R', '1.20.1', ''), true)
  check('loader 大小写归一后同 key', versionCacheKey('R', '1.20.1', 'Fabric'), versionCacheKey('R', '1.20.1', 'fabric'))

  // ---- 2. 回退候选 ----
  const all = [
    v('nf', ['neoforge']),
    v('fabric-1', ['fabric']),
    v('forge-1', ['forge']),
    v('plain', []),
    v('multi', ['forge', 'fabric']),
  ]
  check(
    '无 Connector：排除实例 loader，Fabric 不可回退',
    pickFallbackVersions(all, 'neoforge', false).map((x) => x.id),
    ['forge-1', 'plain'],
  )
  check(
    '有 Connector：Fabric 版本可回退（neoforge 实例）',
    pickFallbackVersions(all, 'neoforge', true).map((x) => x.id),
    ['fabric-1', 'forge-1', 'plain', 'multi'],
  )
  check(
    'Fabric 实例不重复回退 Fabric',
    pickFallbackVersions([v('f1', ['fabric']), v('fg', ['forge'])], 'fabric', true).map((x) => x.id),
    ['fg'],
  )
  check(
    '声明实例 loader 的版本不进入回退',
    pickFallbackVersions([v('same', ['neoforge'])], 'neoforge', true),
    [],
  )
  check(
    '无 loader 声明的版本保留',
    pickFallbackVersions([v('cf', [])], 'forge', false).map((x) => x.id),
    ['cf'],
  )

  // ---- 3. 版本标注 ----
  check(
    '原生版本：loader 标签、非回退、非转译',
    describeVersionChoice(['neoforge'], 'neoforge', false),
    { loaderLabel: 'neoforge', isOtherLoader: false, translated: false },
  )
  check(
    '其他 loader 版本标记为回退',
    describeVersionChoice(['forge'], 'neoforge', false),
    { loaderLabel: 'forge', isOtherLoader: true, translated: false },
  )
  check(
    'Connector + Fabric 版本标记转译',
    describeVersionChoice(['fabric'], 'neoforge', true),
    { loaderLabel: 'fabric', isOtherLoader: true, translated: true },
  )
  check(
    '无 Connector 的 Fabric 不算转译',
    describeVersionChoice(['fabric'], 'neoforge', false),
    { loaderLabel: 'fabric', isOtherLoader: true, translated: false },
  )
  check(
    'Fabric 实例的 Fabric 版本不标转译',
    describeVersionChoice(['Fabric'], 'fabric', true),
    { loaderLabel: 'Fabric', isOtherLoader: false, translated: false },
  )
  check(
    '多 loader 去重（保留首次大小写）',
    describeVersionChoice(['Forge', 'forge', 'Fabric'], 'neoforge', true),
    { loaderLabel: 'Forge / Fabric', isOtherLoader: true, translated: true },
  )
  check(
    '声明含实例 loader 时不标回退/转译',
    describeVersionChoice(['neoforge', 'fabric'], 'neoforge', true),
    { loaderLabel: 'neoforge / fabric', isOtherLoader: false, translated: false },
  )
  check(
    '无 loader 声明的版本不标回退',
    describeVersionChoice([], 'forge', false),
    { loaderLabel: '', isOtherLoader: false, translated: false },
  )
  check(
    '支持列表中的兼容加载器不标回退',
    describeVersionChoice(['fabric'], 'quilt', false, ['quilt', 'fabric']),
    { loaderLabel: 'fabric', isOtherLoader: false, translated: false },
  )
  check(
    '不在支持列表的加载器仍标回退',
    describeVersionChoice(['forge'], 'quilt', false, ['quilt', 'fabric']),
    { loaderLabel: 'forge', isOtherLoader: true, translated: false },
  )
  check(
    '支持列表含 fabric 时允许回退 fabric',
    pickFallbackVersions(
      [v('q', ['quilt']), v('f', ['fabric']), v('fg', ['forge'])],
      'quilt',
      false,
      ['quilt', 'fabric'],
    ).map((x) => x.id),
    ['f', 'fg'],
  )
  check(
    'NeoForge 1.20.1 支持 Forge',
    pickFallbackVersions([v('f', ['forge'])], 'neoforge', false, ['neoforge', 'forge']).map((x) => x.id),
    ['f'],
  )

  // ---- 4. 依赖查询 loader ----
  check('原生版本用实例 loader', versionLoaderUsed(['neoforge'], 'neoforge', false), 'neoforge')
  check('回退到 forge 用版本声明的 loader', versionLoaderUsed(['forge'], 'neoforge', false), 'forge')
  check('Connector 回退到 fabric', versionLoaderUsed(['fabric'], 'neoforge', true), 'fabric')
  check('多 loader 版本优先实例 loader', versionLoaderUsed(['fabric', 'forge'], 'forge', true), 'forge')
  check('支持列表里的兼容加载器被采用', versionLoaderUsed(['fabric'], 'quilt', false, ['quilt', 'fabric']), 'fabric')
  check('无声明时退回实例 loader', versionLoaderUsed([], 'forge', false), 'forge')
  check('无声明且实例 loader 为空 → 空串', versionLoaderUsed(undefined, '', false), '')

  console.log(`\n✓ resourceVersionFallback: ${checks} 项断言通过`)
} finally {
  rmSync(outDir, { recursive: true, force: true })
}
