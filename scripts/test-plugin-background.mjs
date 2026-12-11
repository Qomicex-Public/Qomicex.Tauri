#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// ADR-145：插件后台任务保活 + 启动器侧调度。
//
// 任务规范化抽在 background-tasks.ts，Node 可直接 import 并做行为断言；
// hiddenMount / 调度器保护这些只能静态检查（前端没有单测框架）。
//
// 运行：pnpm run test:plugin-background

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  MAX_BACKGROUND_TASKS,
  MIN_BACKGROUND_INTERVAL_SECONDS,
  normalizeBackgroundTasks,
} from '../src/plugins/background-tasks.ts'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const read = (...parts) => readFileSync(join(root, ...parts), 'utf8')

let checks = 0
function check(name, fn) {
  fn()
  checks += 1
  console.log(`ok ${checks} - ${name}`)
}

// ---- 规范化纯函数 ----
check('合法任务原样保留', () => {
  assert.deepEqual(
    normalizeBackgroundTasks([{ id: 'backup', intervalSeconds: 3600, method: 'runBackup' }], 'p'),
    [{ id: 'backup', intervalSeconds: 3600, method: 'runBackup' }],
  )
})

check('低于最小间隔的任务被跳过', () => {
  const tasks = normalizeBackgroundTasks(
    [{ id: 'fast', intervalSeconds: MIN_BACKGROUND_INTERVAL_SECONDS - 1, method: 'tick' }],
    'p',
  )
  assert.deepEqual(tasks, [])
})

check('重复 id 只保留第一个', () => {
  const tasks = normalizeBackgroundTasks(
    [
      { id: 'same', intervalSeconds: 30, method: 'first' },
      { id: 'same', intervalSeconds: 60, method: 'second' },
    ],
    'p',
  )
  assert.deepEqual(tasks, [{ id: 'same', intervalSeconds: 30, method: 'first' }])
})

check(`任务数上限 ${MAX_BACKGROUND_TASKS}`, () => {
  const raw = Array.from({ length: MAX_BACKGROUND_TASKS + 5 }, (_, i) => ({
    id: `t${i}`,
    intervalSeconds: 30,
    method: 'tick',
  }))
  assert.equal(normalizeBackgroundTasks(raw, 'p').length, MAX_BACKGROUND_TASKS)
})

check('缺 id/method 与非法间隔被跳过', () => {
  const tasks = normalizeBackgroundTasks(
    [
      { intervalSeconds: 30, method: 'tick' },
      { id: 'a', method: 'tick' },
      { id: 'b', intervalSeconds: '30', method: 'tick' },
      { id: 'c', intervalSeconds: 30, method: 'tick' },
    ],
    'p',
  )
  assert.deepEqual(tasks, [{ id: 'c', intervalSeconds: 30, method: 'tick' }])
})

check('非数组声明返回空', () => {
  assert.deepEqual(normalizeBackgroundTasks({ id: 'x' }, 'p'), [])
  assert.deepEqual(normalizeBackgroundTasks(undefined, 'p'), [])
})

// ---- 保活判定 ----
const loader = read('src', 'plugins', 'plugin-loader.tsx')
check('hiddenMount 判定包含 hasBackgroundTasks', () => {
  assert.match(loader, /!hasPageEntry\(plugin\)\s*\|\|\s*hasHeadlessEntries\(plugin\)\s*\|\|\s*hasBackgroundTasks\(plugin\)/)
})
check('l4 降级/失败回退路径同样保活', () => {
  const matches = loader.match(/createSandbox\(plugin, !hasPageEntry\(plugin\) \|\| hasHeadlessEntries\(plugin\) \|\| hasBackgroundTasks\(plugin\)\)/g) ?? []
  assert.equal(matches.length, 2)
})
check('停用插件时停止调度', () => {
  assert.match(loader, /stopPluginTasks\(pluginId\)/)
})
check('激活后启动调度', () => {
  assert.match(loader, /startPluginTasks\(plugin\)/)
})

// ---- 调度器保护 ----
const scheduler = read('src', 'plugins', 'plugin-scheduler.ts')
check('调度器使用递归 setTimeout，不用 setInterval', () => {
  assert.doesNotMatch(scheduler, /setInterval\s*\(/)
  assert.match(scheduler, /setTimeout\s*\(/)
})
check('同任务不重入 + 单次超时告警', () => {
  assert.match(scheduler, /if \(state\.running\)/)
  assert.match(scheduler, /BACKGROUND_TASK_TIMEOUT_MS = 60_000/)
})
check('清理 timer 不残留', () => {
  assert.match(scheduler, /clearTimeout\(state\.timer\)/)
  assert.match(scheduler, /state\.stopped = true/)
})
check('权限不足时不注册任务', () => {
  assert.match(scheduler, /isPermissionGranted\(pluginId, 'background:run'\)/)
})

// ---- 权限目录接入 ----
const pluginUiPermissions = read('packages', 'plugin-ui', 'src', 'plugins.ts')
const cliPermissions = read('packages', 'qomicex-cli', 'src', 'lib', 'permissions.ts')
check('background:run 进入插件权限目录与 CLI 校验目录', () => {
  assert.match(pluginUiPermissions, /'background:run':/)
  assert.match(cliPermissions, /'background:run':/)
})
check('background:run 变更后触发插件重载', () => {
  assert.match(read('src', 'plugins', 'permission-rules.ts'), /'background:run'/)
})

// ---- 示例插件 ----
const helloManifest = JSON.parse(read('plugins-dev', 'hello-plugin', 'manifest.json'))
check('示例插件声明权限与后台任务', () => {
  assert.ok(helloManifest.permissions.includes('background:run'))
  assert.equal(helloManifest.contributes.backgroundTasks.length, 1)
  assert.ok(helloManifest.contributes.backgroundTasks[0].intervalSeconds >= MIN_BACKGROUND_INTERVAL_SECONDS)
})

console.log(`\ntest-plugin-background: ${checks} 项通过`)
