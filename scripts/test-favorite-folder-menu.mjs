#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// src/lib/favoriteFolderMenu.ts 的回归测试（issue #446）。
//
// 与 test-favorite-folder-install-plan.mjs 同一套路：tsc 编译**真实源码**到临时目录再断言，
// 不引入测试框架，也不复制一份逻辑自证。
//
// 守的契约：
//   1. 默认项恒在首位，其后按传入的收藏夹顺序
//   2. 未收藏时任何一项都不勾选
//   3. 已收藏且 folderIds 为空 → 只勾默认项
//   4. 选中判断按 folderIds 逐项匹配，悬空 id 不会勾中任何行
//   5. sameFolderIds 与顺序无关，元素相同才等价

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = join(repoRoot, 'src', 'lib', 'favoriteFolderMenu.ts')
const tsc = join(repoRoot, 'node_modules', 'typescript', 'bin', 'tsc')

const outDir = mkdtempSync(join(tmpdir(), 'qmx-fav-menu-'))
let checks = 0

function check(name, actual, expected) {
  assert.deepEqual(
    actual,
    expected,
    `${name}\n  期望: ${JSON.stringify(expected)}\n  实际: ${JSON.stringify(actual)}`,
  )
  checks += 1
}

const folder = (id, name) => ({ id, name })
const pick = (rows) => rows.map((r) => (r.folder ? r.folder.id : null))

try {
  execFileSync(
    process.execPath,
    [tsc, source, '--outDir', outDir, '--module', 'commonjs', '--target', 'es2020', '--skipLibCheck'],
    { stdio: 'inherit' },
  )
  const require = createRequire(import.meta.url)
  const { buildFavoriteFolderRows, sameFolderIds } = require(join(outDir, 'favoriteFolderMenu.js'))

  // ---- 1. 无收藏夹：只有默认项 ----
  const onlyDefault = buildFavoriteFolderRows([], [], true)
  check('无收藏夹时只有默认项', pick(onlyDefault), [null])
  check('已收藏且不分组 → 默认项勾选', onlyDefault.map((r) => r.checked), [true])

  // ---- 2. 顺序：默认项恒在首位，收藏夹保持传入顺序 ----
  const folders = [folder('b', 'Beta'), folder('a', 'Alpha')]
  check('默认项在前、收藏夹按 store 顺序', pick(buildFavoriteFolderRows(folders, [], true)), [null, 'b', 'a'])

  // ---- 3. 已收藏且分在某个夹子 → 只有该夹子勾选 ----
  const inBeta = buildFavoriteFolderRows(folders, ['b'], true)
  check('默认项不勾选', inBeta[0].checked, false)
  check('命中夹子勾选', inBeta.map((r) => r.checked), [false, true, false])

  // ---- 4. 未收藏时一律不勾选（即便带着 folderIds）----
  check('未收藏时无勾选', buildFavoriteFolderRows(folders, ['b'], false).map((r) => r.checked), [false, false, false])

  // ---- 5. 多归属：多个夹子同时勾选 ----
  check('多归属同时勾选', buildFavoriteFolderRows(folders, ['a', 'b'], true).map((r) => r.checked), [false, true, true])

  // ---- 6. 悬空 id 不勾中任何行 ----
  check('悬空 folderId 不勾中任何行', buildFavoriteFolderRows(folders, ['gone'], true).map((r) => r.checked), [
    false,
    false,
    false,
  ])

  // ---- 7. sameFolderIds ----
  check('顺序无关等价', sameFolderIds(['a', 'b'], ['b', 'a']), true)
  check('长度不同不等价', sameFolderIds(['a'], ['a', 'b']), false)
  check('元素不同不等价', sameFolderIds(['a', 'c'], ['a', 'b']), false)
  check('都为空等价', sameFolderIds([], []), true)

  console.log(`\n✓ favoriteFolderMenu: ${checks} 项断言通过`)
} finally {
  rmSync(outDir, { recursive: true, force: true })
}
