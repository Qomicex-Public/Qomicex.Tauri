#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// src/lib/sidebar-order.ts 的回归测试（issue #427）。
//
// 锁的是自定义侧边栏顺序的边界：持久化顺序缺失/失效时条目不能丢，
// 新插件项要追加到末尾，移动操作不能改动入参，插件项 id 必须稳定。
//
// 做法与 test-drop-instance-route.mjs 一致：用仓库自带 tsc 编译真实源码到临时
// 目录再断言，不引入测试框架。
//
// 运行：pnpm run test:sidebar-order

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = join(root, 'src', 'lib', 'sidebar-order.ts')
const tsc = join(root, 'node_modules', 'typescript', 'bin', 'tsc')

const outDir = mkdtempSync(join(tmpdir(), 'qmx-sidebar-order-'))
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
    sortByStoredOrder,
    moveToIndex,
    mergeVisibleOrder,
    pluginSidebarId,
    pluginEntryIds,
  } = require(join(outDir, 'sidebar-order.js'))

  const entries = [{ id: 'home' }, { id: 'instances' }, { id: 'downloads' }]
  const ids = (list) => list.map((entry) => entry.id)

  // ---- 按持久化顺序排序 ----
  check('空持久化保持输入顺序', ids(sortByStoredOrder(entries, [])), ['home', 'instances', 'downloads'])
  check('自定义顺序生效', ids(sortByStoredOrder(entries, ['downloads', 'home', 'instances'])), ['downloads', 'home', 'instances'])
  check('未知项追加到末尾', ids(sortByStoredOrder(entries, ['downloads'])), ['downloads', 'home', 'instances'])
  check('失效 id 忽略', ids(sortByStoredOrder(entries, ['gone', 'instances', 'home', 'downloads'])), ['instances', 'home', 'downloads'])
  // 首次出现优先 / 最后出现优先会得到不同结果，避免两种实现都能通过。
  check('重复 id 以首次为准', ids(sortByStoredOrder(entries, ['home', 'instances', 'home', 'downloads'])), ['home', 'instances', 'downloads'])

  // ---- 移动条目 ----
  const order = ['a', 'b', 'c', 'd']
  check('移到首位', moveToIndex(order, 'c', 0), ['c', 'a', 'b', 'd'])
  check('移到末尾', moveToIndex(order, 'a', 3), ['b', 'c', 'd', 'a'])
  check('向上移动', moveToIndex(order, 'c', 1), ['a', 'c', 'b', 'd'])
  check('向下移动', moveToIndex(order, 'b', 2), ['a', 'c', 'b', 'd'])
  check('下标越界夹到末尾', moveToIndex(order, 'a', 99), ['b', 'c', 'd', 'a'])
  check('负下标夹到首位', moveToIndex(order, 'c', -5), ['c', 'a', 'b', 'd'])
  const snapshot = [...order]
  check('缺失 id 原样返回', moveToIndex(order, 'x', 1), snapshot)
  check('缺失 id 不修改入参', order, snapshot)

  // ---- 合并可见顺序：未渲染条目保留槽位 ----
  check('合并可见顺序', mergeVisibleOrder(['a', 'b', 'c'], ['a', 'b', 'c'], ['b', 'a', 'c']), ['b', 'a', 'c'])
  check('保留未渲染条目', mergeVisibleOrder(['a', 'h', 'b', 'c'], ['a', 'b', 'c'], ['c', 'b', 'a']), ['c', 'b', 'a', 'h'])
  check('未渲染条目在首位', mergeVisibleOrder(['h', 'a', 'b'], ['a', 'b'], ['b', 'a']), ['h', 'b', 'a'])
  check('空持久化直接使用新顺序', mergeVisibleOrder([], ['a', 'b'], ['b', 'a']), ['b', 'a'])
  check('新可见条目留在用户摆放的位置', mergeVisibleOrder(['a', 'b'], ['a', 'b', 'c'], ['c', 'b', 'a']), ['c', 'b', 'a'])

  // ---- 插件项 id ----
  check('优先使用 sortKey', pluginEntryIds([
    { pluginId: 'p1', sortKey: 'menu:/x' },
    { pluginId: 'p1', sortKey: 'menu:/y' },
  ]), ['plugin:p1:menu:/x', 'plugin:p1:menu:/y'])
  check('重复 sortKey 仍生成唯一 id', pluginEntryIds([
    { pluginId: 'p1', sortKey: 'menu:/x' },
    { pluginId: 'p1', sortKey: 'menu:/x' },
  ]), ['plugin:p1:menu:/x', 'plugin:p1:menu:/x#1'])
  check('有 dedupeKey 用 dedupeKey', pluginEntryIds([
    { pluginId: 'p1', dedupeKey: 'menu:/x|X' },
    { pluginId: 'p1', dedupeKey: 'menu:/y|Y' },
  ]), ['plugin:p1:menu:/x|X', 'plugin:p1:menu:/y|Y'])
  check('无键项用同插件内序号', pluginEntryIds([
    { pluginId: 'p1' },
    { pluginId: 'p1' },
    { pluginId: 'p2' },
    { pluginId: 'p1' },
  ]), ['plugin:p1:0', 'plugin:p1:1', 'plugin:p2:0', 'plugin:p1:2'])
  check('pluginSidebarId 回退序号', pluginSidebarId('p1', undefined, 3), 'plugin:p1:3')

  console.log(`sidebar-order: ${checks} checks passed`)
} finally {
  rmSync(outDir, { recursive: true, force: true })
}
