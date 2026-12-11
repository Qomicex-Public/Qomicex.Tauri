#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// src/stores/javaStore.ts 的回归测试（issue #436）。
//
// 与 test-favorite-folder-menu.mjs 同一套路：tsc 编译真实源码到临时目录再断言。
// 守的契约：
//   1. quick 扫描合并旧结果（不丢之前深扫/扫描到的路径）
//   2. deep 扫描整体替换（卸载后的路径必须消失）
//   3. deep 结果重写 localStorage 缓存
//   4. removeRuntime 连带剔除同一路径的扫描条目
//   5. deep 请求使用 300s 单次超时，不再被全局 15s 砍断
//   6. deep 失败时不替换现有结果、不写缓存

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = join(repoRoot, 'src', 'stores', 'javaStore.ts')
const tsc = join(repoRoot, 'node_modules', 'typescript', 'bin', 'tsc')
const SCANNED_KEY = 'qomicex-java-scanned'

const outDir = mkdtempSync(join(repoRoot, '.qmx-java-store-'))
let checks = 0

function check(name, actual, expected) {
  assert.deepEqual(
    actual,
    expected,
    `${name}\n  期望: ${JSON.stringify(expected)}\n  实际: ${JSON.stringify(actual)}`,
  )
  checks += 1
}

const runtime = (path, majorVersion = 21) => ({
  path,
  majorVersion,
  version: `${majorVersion}.0.1`,
  state: 'Valid',
  arch: 'x64',
  type: 'JDK',
  discoveredBy: 'Scan',
  name: `Java ${majorVersion}`,
})

const stored = (key) => {
  const raw = globalThis.localStorage.getItem(key)
  return raw ? JSON.parse(raw).map((r) => r.path) : []
}

try {
  execFileSync(
    process.execPath,
    [
      tsc,
      source,
      '--outDir',
      outDir,
      '--module',
      'commonjs',
      '--target',
      'es2020',
      '--skipLibCheck',
      '--rewriteRelativeImportExtensions',
      '--noCheck',
    ],
    { stdio: 'inherit' },
  )
  writeFileSync(join(outDir, 'package.json'), JSON.stringify({ type: 'commonjs' }))

  // store 在模块加载时读 localStorage，必须先装桩。
  const data = new Map()
  globalThis.localStorage = {
    getItem: (key) => (data.has(key) ? data.get(key) : null),
    setItem: (key, value) => data.set(key, String(value)),
    removeItem: (key) => data.delete(key),
  }
  globalThis.window = {}

  const require = createRequire(import.meta.url)
  const store = require(join(outDir, 'stores', 'javaStore.js'))
  const paths = () => store.getRuntimes().map((r) => r.path).sort()

  const requests = []
  let handler = () => {
    throw new Error('unexpected fetch')
  }
  globalThis.fetch = async (url) => {
    const path = String(url).replace('http://127.0.0.1:5000/api', '')
    requests.push(path)
    const payload = await handler(path)
    return {
      ok: true,
      status: 200,
      json: async () => payload,
      text: async () => JSON.stringify(payload),
    }
  }

  // ---- 1. quick 合并 ----
  store.setScannedRuntimes([runtime('/a/bin/java')])
  store.setScannedRuntimes([runtime('/b/bin/java')], 'quick')
  check('quick 保留旧条目', paths(), ['/a/bin/java', '/b/bin/java'])
  check('quick 合并结果落盘', stored(SCANNED_KEY), ['/a/bin/java', '/b/bin/java'])

  // ---- 2. deep 整体替换（未出现的路径被剔除）----
  handler = () => [runtime('/c/bin/java')]
  await store.scanRuntimes('deep')
  check('deep 只保留本次结果', paths(), ['/c/bin/java'])
  check('deep 记录扫描模式', store.getScanMode(), 'deep')
  check('deep 结果重写缓存', stored(SCANNED_KEY), ['/c/bin/java'])
  check('deep 请求带 mode', requests.at(-1), '/java/search?mode=deep')
  requests.length = 0

  // ---- 3. deep 使用 300s 超时 ----
  const delays = []
  const realSetTimeout = globalThis.setTimeout
  globalThis.setTimeout = (fn, ms, ...rest) => {
    delays.push(ms)
    return realSetTimeout(fn, ms, ...rest)
  }
  try {
    await store.scanRuntimes('deep')
  } finally {
    globalThis.setTimeout = realSetTimeout
  }
  check('deep 单次超时为 300s', delays.includes(300_000), true)

  // ---- 4. removeRuntime 连带剔除扫描缓存 ----
  store.addRuntime(runtime('/c/bin/java'))
  check('自定义与扫描同路径只显示一条', paths(), ['/c/bin/java'])
  store.removeRuntime('/c/bin/java')
  check('删除后不再出现在列表', paths(), [])
  check('删除后扫描缓存同步剔除', stored(SCANNED_KEY), [])

  // ---- 5. deep 失败不替换、不写缓存 ----
  store.setScannedRuntimes([runtime('/keep/bin/java')], 'deep')
  handler = () => {
    throw new Error('scan failed')
  }
  const failed = await store.scanRuntimes('deep').then(
    () => null,
    (e) => e,
  )
  check('deep 失败照常抛出', failed instanceof Error, true)
  check('deep 失败保留原结果', paths(), ['/keep/bin/java'])
  check('deep 失败不重写缓存', stored(SCANNED_KEY), ['/keep/bin/java'])

  console.log(`\n✓ javaStore 扫描缓存清理: ${checks} 项断言通过`)
} finally {
  rmSync(outDir, { recursive: true, force: true })
}
