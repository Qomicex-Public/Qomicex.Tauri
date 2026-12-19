#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// src/lib/supportedLoaders.ts 的回归测试（加载器兼容口径，对齐 HMCL updateSupportedLoaders）。
//
// 做法与 test-sidebar-order.mjs 一致：用仓库自带 tsc 编译真实源码到临时目录再断言。
//
// 守的契约：
//   1. 实例自身 loader 恒在首位
//   2. Cleanroom→Forge、Legacy Fabric→Fabric、Quilt→Fabric、NeoForge 1.20.1→Forge
//   3. Fabric + 启用 Kilt → Forge/NeoForge；禁用 Kilt 不生效
//   4. Forge/NeoForge/Cleanroom + 启用 Connector → Fabric；禁用 Connector 不生效
//   5. 空 loader → 空列表；版本 loaders 空视为通用
//
// 运行：node scripts/test-supported-loaders.mjs

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = join(root, 'src', 'lib', 'supportedLoaders.ts')
const tsc = join(root, 'node_modules', 'typescript', 'bin', 'tsc')

const outDir = mkdtempSync(join(tmpdir(), 'qmx-supported-loaders-'))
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
  const {
    supportedModLoaders,
    hasConnector,
    hasKilt,
    versionMatchesLoaders,
  } = require(join(outDir, 'supportedLoaders.js'))

  // ---- 1. 基础 ----
  check('空 loader 返回空列表', supportedModLoaders('', '1.20.1'), [])
  check('Fabric 只有自身', supportedModLoaders('Fabric', '1.20.1'), ['fabric'])
  check('Forge 只有自身', supportedModLoaders('Forge', '1.20.1'), ['forge'])

  // ---- 2. 静态兼容映射 ----
  check('Cleanroom 兼容 Forge', supportedModLoaders('Cleanroom', '1.12.2'), ['cleanroom', 'forge'])
  check('Legacy Fabric 兼容 Fabric', supportedModLoaders('LegacyFabric', '1.20.1'), ['legacyfabric', 'fabric'])
  check('Quilt 兼容 Fabric', supportedModLoaders('Quilt', '1.20.1'), ['quilt', 'fabric'])
  check('NeoForge 1.20.1 兼容 Forge', supportedModLoaders('NeoForge', '1.20.1'), ['neoforge', 'forge'])
  check('NeoForge 1.21.1 不兼容 Forge', supportedModLoaders('NeoForge', '1.21.1'), ['neoforge'])

  // ---- 3. Kilt ----
  const kilt = [{ fileName: 'kilt-1.0.jar', modId: 'kilt', active: true }]
  check('启用 Kilt 被识别', hasKilt(kilt), true)
  check('Fabric + Kilt 兼容 Forge/NeoForge', supportedModLoaders('fabric', '1.20.1', kilt), ['fabric', 'forge', 'neoforge'])
  check('Kilt 禁用不生效', supportedModLoaders('fabric', '1.20.1', [{ ...kilt[0], active: false }]), ['fabric'])
  check('Forge 不因 Kilt 变化', supportedModLoaders('forge', '1.20.1', kilt), ['forge'])

  // ---- 4. Connector ----
  const connector = [{ fileName: 'Connector-1.0.0-beta.49+1.20.1.jar', active: true }]
  check('启用 Connector 被识别', hasConnector(connector), true)
  check('NeoForge + Connector 兼容 Fabric', supportedModLoaders('neoforge', '1.21.1', connector), ['neoforge', 'fabric'])
  check('Forge + Connector 兼容 Fabric', supportedModLoaders('forge', '1.20.1', connector), ['forge', 'fabric'])
  check('Cleanroom + Connector 兼容 Fabric', supportedModLoaders('cleanroom', '1.12.2', connector), ['cleanroom', 'forge', 'fabric'])
  check('Connector 禁用不生效', supportedModLoaders('neoforge', '1.21.1', [{ ...connector[0], active: false }]), ['neoforge'])
  check('Fabric + Connector 不重复加 Fabric', supportedModLoaders('fabric', '1.21.1', connector), ['fabric'])

  // ---- 5. 版本匹配 ----
  check('空 loaders 视为通用', versionMatchesLoaders([], ['quilt', 'fabric']), true)
  check('命中支持列表', versionMatchesLoaders(['fabric'], ['quilt', 'fabric']), true)
  check('不在支持列表不匹配', versionMatchesLoaders(['forge'], ['quilt', 'fabric']), false)

  console.log(`\n✓ supportedLoaders: ${checks} 项断言通过`)
} finally {
  rmSync(outDir, { recursive: true, force: true })
}
