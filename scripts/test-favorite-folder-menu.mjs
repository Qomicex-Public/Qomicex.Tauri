#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// src/lib/favoriteFolderMenu.ts + src/stores/favoritesStore.ts 的回归测试（issue #446）。
//
// 与 test-favorite-folder-install-plan.mjs 同一套路：tsc 编译**真实源码**到临时目录再断言。
// store 有运行时 `.ts` 导入，用 `--rewriteRelativeImportExtensions` 改写成 `.js`；
// 临时目录放在仓库内（node_modules 可解析），并补一个 commonjs 的 package.json
// （仓库本身是 `"type": "module"`）。`--noCheck` 只影响本脚本的产物：
// 类型检查由 `pnpm run typecheck` 负责。
//
// 守的契约：
//   1. 默认项恒在首位，其后按传入的收藏夹顺序
//   2. 未收藏时任何一项都不勾选
//   3. 已收藏且 folderIds 为空 → 只勾默认项
//   4. 选中判断按 folderIds 逐项匹配，悬空 id 不会勾中任何行
//   5. sameFolderIds 与顺序无关，元素相同才等价
//   6. 收藏列表未加载时选夹返回 notLoaded，不写库、不覆盖备注/标签（review #515）
//   7. 选夹的新增/更新判定在按键串行队列内完成，DELETE/POST 失败后按真实状态重判
//   8. createFolder 在列表未加载时不误标 foldersLoaded，并登记强制重拉

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = join(repoRoot, 'src', 'stores', 'favoritesStore.ts')
const tsc = join(repoRoot, 'node_modules', 'typescript', 'bin', 'tsc')

// 放仓库内：require('zustand') 等依赖沿目录树向上解析。
const outDir = mkdtempSync(join(repoRoot, '.qmx-fav-store-'))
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

  const require = createRequire(import.meta.url)
  const { buildFavoriteFolderRows, sameFolderIds } = require(join(outDir, 'lib', 'favoriteFolderMenu.js'))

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

  // ---- store：用真实 store + fetch 桩 ----
  globalThis.window = {}
  const { useFavoritesStore } = require(join(outDir, 'stores', 'favoritesStore.js'))
  const state = () => useFavoritesStore.getState()

  const calls = []
  let handler = () => {
    throw new Error('unexpected fetch')
  }
  globalThis.fetch = async (url, init = {}) => {
    const path = String(url).replace('http://127.0.0.1:5000/api', '')
    const method = init.method ?? 'GET'
    const body = typeof init.body === 'string' ? JSON.parse(init.body) : undefined
    calls.push({ path, method, body })
    const payload = await handler({ path, method, body })
    return {
      ok: true,
      status: 200,
      json: async () => payload,
      text: async () => (payload === undefined ? '' : JSON.stringify(payload)),
    }
  }

  const item = {
    id: 'p1',
    source: 'modrinth',
    title: 'Pack',
    description: '',
    author: '',
    iconUrl: '',
    downloadCount: 0,
    categories: [],
    projectUrl: '',
    slug: 'pack',
    latestVersion: '',
  }
  const fav = (extra = {}) => ({
    source: 'modrinth',
    id: 'p1',
    category: 'mod',
    title: 'Pack',
    description: '',
    author: '',
    iconUrl: '',
    downloadCount: 0,
    categories: [],
    projectUrl: '',
    slug: 'pack',
    latestVersion: '',
    folderIds: [],
    note: null,
    tags: [],
    createdAt: '2026-12-11T00:00:00.000Z',
    ...extra,
  })
  const reset = (extra = {}) => {
    calls.length = 0
    useFavoritesStore.setState({
      favorites: [],
      loaded: false,
      loading: false,
      error: null,
      folders: [],
      foldersLoaded: false,
      foldersLoading: false,
      foldersError: null,
      ...extra,
    })
  }
  const assign = (folderIds) => state().assignFavoriteFolder(item, 'mod', folderIds)

  // 8) 收藏未加载：不得把「查不到」当成「未收藏」，否则新增会覆盖备注/标签。
  handler = () => {
    throw new Error('未加载时不应写库')
  }
  reset({ favorites: [fav({ note: '记一下', tags: ['t1'], folderIds: ['old'] })] })
  check('未加载时返回 notLoaded', await assign(['f1']), 'notLoaded')
  check('未加载时不发请求', calls.length, 0)
  check('原备注保留', state().favorites[0].note, '记一下')
  check('原标签保留', state().favorites[0].tags, ['t1'])
  check('原收藏夹不变', state().favorites[0].folderIds, ['old'])

  // 9) DELETE 在途且失败：队列内按回滚后的真实状态判为「更新」，不重复新增/删除。
  reset({ loaded: true, favorites: [fav({ note: '记一下', tags: ['t1'] })] })
  handler = ({ method, body }) => {
    if (method === 'DELETE') throw new Error('delete failed')
    if (method === 'POST') return { ...body, createdAt: '2026-12-11T00:00:00.000Z' }
    throw new Error(`unexpected ${method}`)
  }
  const deleteAttempt = state()
    .toggleFavorite(item, 'mod')
    .catch((e) => e)
  const queued = assign(['f2'])
  const [deleteError, queuedResult] = await Promise.all([deleteAttempt, queued])
  check('DELETE 失败照常抛出', deleteError instanceof Error, true)
  check('队列内判定为更新而非新增', queuedResult, 'updated')
  check('只发了一次 POST', calls.filter((c) => c.method === 'POST').length, 1)
  check('更新保留备注', state().favorites[0].note, '记一下')
  check('更新保留标签', state().favorites[0].tags, ['t1'])
  check('归属已改写', state().favorites[0].folderIds, ['f2'])

  // 10) 首次 POST 失败回滚后，排队中的选夹按真实状态重新新增（而不是误判为更新）。
  reset({ loaded: true, favorites: [] })
  let postCount = 0
  handler = ({ method, body }) => {
    if (method === 'POST') {
      postCount += 1
      if (postCount === 1) throw new Error('post failed')
      return { ...body, createdAt: '2026-12-11T00:00:00.000Z' }
    }
    throw new Error(`unexpected ${method}`)
  }
  const firstAdd = state()
    .assignFavoriteFolder(item, 'mod', ['f1'])
    .catch((e) => e)
  const secondAdd = assign(['f1'])
  const [firstError, secondResult] = await Promise.all([firstAdd, secondAdd])
  check('首次新增失败照常抛出', firstError instanceof Error, true)
  check('排队选夹重新判定为新增', secondResult, 'added')
  check('共两次 POST', postCount, 2)
  check('最终只留一条收藏', state().favorites.length, 1)
  check('新增带上目标收藏夹', state().favorites[0].folderIds, ['f1'])

  // 11) createFolder：列表未加载时不误标 loaded，随强制重拉补齐完整列表。
  reset({ folders: [], foldersLoaded: false, foldersError: 'boom' })
  handler = ({ path, method }) => {
    if (path === '/resource-favorite-folders' && method === 'POST') {
      return { id: 'B', name: 'B', createdAt: '2026-12-11T00:00:00.000Z' }
    }
    if (path === '/resource-favorite-folders' && method === 'GET') {
      return [
        { id: 'A', name: 'A', createdAt: '2026-12-11T00:00:00.000Z' },
        { id: 'B', name: 'B', createdAt: '2026-12-11T00:00:00.000Z' },
      ]
    }
    throw new Error(`unexpected ${method} ${path}`)
  }
  const created = await state().createFolder('B')
  check('创建返回新夹子', created.name, 'B')
  check('创建后不标记已加载', state().foldersLoaded, false)
  await new Promise((resolveWait) => setTimeout(resolveWait, 30))
  check('随后强制重拉完整列表', state().foldersLoaded, true)
  check('服务端已有夹子补齐', state().folders.map((f) => f.id).sort(), ['A', 'B'])

  console.log(`\n✓ favoriteFolderMenu + favoritesStore: ${checks} 项断言通过`)
} finally {
  rmSync(outDir, { recursive: true, force: true })
}
