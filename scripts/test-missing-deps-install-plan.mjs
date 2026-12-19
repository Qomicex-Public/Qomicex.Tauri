#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// src/lib/missingDepsInstallPlan.ts 的回归测试（issue #582）。
//
// 做法沿用 test-dependency-install-plan.mjs：用仓库自带 tsc 编译真实源码到临时目录再断言。
//
// 守的契约：
//   1. 缺失依赖按 modId 去重（大小写不敏感），保留版本区间的展示信息
//   2. slug 候选：原样优先，含下划线时补连字符版本（epicfight_awaken → epicfight-awaken）
//   3. 状态推导：待安装 / 已安装 / 无可兼容版本 / 未找到
//   4. 安装清单：已安装与无版本不进入下载；同一远程工程被多个 modId 解析只下载一次

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = join(root, 'src', 'lib', 'missingDepsInstallPlan.ts')
const tsc = join(root, 'node_modules', 'typescript', 'bin', 'tsc')

const outDir = mkdtempSync(join(tmpdir(), 'qmx-missing-deps-'))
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
    collectMissingDepCandidates,
    missingDepSlugCandidates,
    missingDepProjectKey,
    normalizeLocalModId,
    projectMatchesModId,
    planMissingDepsInstall,
  } = require(join(outDir, 'missingDepsInstallPlan.js'))

  // ---- 1. 候选收集与去重 ----
  const candidates = collectMissingDepCandidates([
    [
      { modId: 'curios', versionRange: '[1.19-5.0.7.1,)' },
      { modId: 'geckolib', versionRange: '[4.2.1,)' },
    ],
    [
      { modId: 'Curios', versionRange: '[1.19-5.0.7.1,)' },
      { modId: 'patchouli', versionRange: '[0,)' },
      { modId: '  ', versionRange: '' },
    ],
  ])
  check('按 modId 去重并保留首拼写', candidates.map((c) => c.modId), ['curios', 'geckolib', 'patchouli'])
  check(
    '版本区间去重保留',
    candidates[0].versionRanges,
    ['[1.19-5.0.7.1,)'],
  )
  check('空白 modId 被忽略', candidates.length, 3)

  // ---- 2. slug 候选 ----
  check('无下划线只给原样', missingDepSlugCandidates('curios'), ['curios'])
  check('下划线补连字符', missingDepSlugCandidates('epicfight_awaken'), ['epicfight_awaken', 'epicfight-awaken'])
  check('空白输入返回空数组', missingDepSlugCandidates('   '), [])

  // ---- 3. 状态推导 ----
  const installedKeys = new Set([missingDepProjectKey('MODRINTH', 'vvuO3ImH')])
  check('已安装键归一为小写 source', missingDepProjectKey('CurseForge', '309927'), 'curseforge:309927')

  const resolutions = [
    {
      modId: 'curios',
      project: { id: 'vvuO3ImH', source: 'modrinth', name: 'Curios API' },
      version: { id: 'IPQlZkz1', versionNumber: '5.14.1+1.20.1', url: 'https://cdn/curios.jar', fileName: 'curios.jar' },
      installedVersion: '5.14.1+1.20.1',
    },
    {
      modId: 'geckolib',
      versionRanges: ['[4.2.1,)'],
      project: { id: '8BmcQJ2H', source: 'modrinth', name: 'Geckolib' },
      version: { id: 'maatiOOo', versionNumber: '4.4.9', url: 'https://cdn/geckolib-4.4.9.jar', fileName: 'geckolib-4.4.9.jar' },
    },
    {
      modId: 'curios_same_project',
      project: { id: 'vvuO3ImH', source: 'modrinth', name: 'Curios API' },
      version: { id: 'IPQlZkz1', versionNumber: '5.14.1+1.20.1', url: 'https://cdn/curios.jar', fileName: 'curios.jar' },
    },
    {
      modId: 'no_compat',
      project: { id: 'abc', source: 'modrinth', name: 'No Compat Mod' },
      version: null,
    },
    {
      modId: 'missing_mod',
      project: null,
      version: null,
    },
  ]

  const plan = planMissingDepsInstall(resolutions, installedKeys)
  check(
    '每项状态推导',
    plan.rows.map((r) => [r.modId, r.status]),
    [
      ['curios', 'installed'],
      ['geckolib', 'pending'],
      ['curios_same_project', 'installed'],
      ['no_compat', 'unavailable'],
      ['missing_mod', 'not-found'],
    ],
  )
  check('已安装行展示本地版本号', plan.rows[0].versionNumber, '5.14.1+1.20.1')
  check('未找到行资源名为空串', plan.rows[4].resourceName, '')
  check('无兼容版本行不带给下载地址', plan.rows[3].downloadUrl, '')

  // ---- 3b. 搜索结果身份校验 ----
  check('slug 精确匹配', projectMatchesModId({ slug: 'curios', name: 'Curios API' }, 'curios'), true)
  check('标题归一匹配', projectMatchesModId({ slug: 'geckolib', name: 'GeckoLib' }, 'geckolib'), true)
  check('下划线/连字符互通', projectMatchesModId({ slug: 'epicfight-awaken' }, 'epicfight_awaken'), true)
  check('无关首项被拒绝', projectMatchesModId({ slug: 'wom-plus', name: 'WOM Plus' }, 'wom'), false)
  check('英文名关键词匹配', projectMatchesModId({ slug: 'x', name: 'Fabric API' }, 'fabric-api', 'Fabric API'), true)

  // ---- 4. 安装清单 ----
  check('只有待安装项进入下载清单', plan.installable.length, 1)
  check('下载项字段', plan.installable[0], {
    modId: 'geckolib',
    url: 'https://cdn/geckolib-4.4.9.jar',
    fileName: 'geckolib-4.4.9.jar',
    name: 'Geckolib',
    category: 'mods',
    source: 'modrinth',
    projectId: '8BmcQJ2H',
  })

  // 同一远程工程被两个 modId 解析到（均未安装）→ 只下载一次。
  const dupPlan = planMissingDepsInstall(
    [
      {
        modId: 'a',
        project: { id: 'P1', source: 'curseforge', name: 'Dup Mod' },
        version: { id: 'F1', versionNumber: '1.0', url: 'https://cdn/dup.jar', fileName: 'dup.jar' },
      },
      {
        modId: 'b',
        project: { id: 'P1', source: 'curseforge', name: 'Dup Mod' },
        version: { id: 'F1', versionNumber: '1.0', url: 'https://cdn/dup.jar', fileName: 'dup.jar' },
      },
    ],
    new Set(),
  )
  check('同工程去重只下一次', dupPlan.installable.length, 1)
  check('两行都显示待安装', dupPlan.rows.map((r) => r.status), ['pending', 'pending'])

  // 无可下载 URL 的版本按「不可用」处理，不进下载清单也不会崩。
  const noUrlPlan = planMissingDepsInstall(
    [
      {
        modId: 'x',
        project: { id: 'P2', source: 'modrinth', name: 'No Url' },
        version: { id: 'V1', versionNumber: '1.0', url: '', fileName: 'no-url.jar' },
      },
    ],
    new Set(),
  )
  check('空 URL 不进入下载清单', noUrlPlan.installable, [])
  check('空 URL 记为不可用', noUrlPlan.rows[0].status, 'unavailable')

  // 已安装查询失败时保留未知状态，不把现有依赖当成待安装。
  const lookupFailedPlan = planMissingDepsInstall([
    { modId: 'curios', project: { id: 'P3', source: 'modrinth', name: 'Curios' }, version: null, lookupFailed: true },
  ], new Set())
  check('查询失败记为 lookup-failed', lookupFailedPlan.rows[0].status, 'lookup-failed')
  check('查询失败不进入下载清单', lookupFailedPlan.installable, [])

  // 已按本地 modId 判定已安装（无远程 id）的依赖不进下载清单。
  const localInstalled = planMissingDepsInstall([
    {
      modId: 'geckolib', project: { id: 'P4', source: 'modrinth', name: 'GeckoLib' },
      version: { id: 'V4', versionNumber: '4.0', url: 'https://cdn/g.jar', fileName: 'g.jar' },
      installed: true, installedVersion: '4.0',
    },
  ], new Set())
  check('本地 modId 已安装不进下载清单', localInstalled.installable, [])
  check('本地已安装状态为 installed', localInstalled.rows[0].status, 'installed')

  // 本地 modId 精确归一：my_mod 与 my-mod 是两个不同依赖，不能互相判定已安装。
  const localModIdInstalled = planMissingDepsInstall([
    {
      modId: 'geckolib', project: { id: 'P5', source: 'modrinth', name: 'GeckoLib' },
      version: { id: 'V5', versionNumber: '4.0', url: 'https://cdn/g.jar', fileName: 'g.jar' },
      installed: true, installedVersion: '4.0',
    },
  ], new Set())
  check('本地 modId 已安装不进下载清单', localModIdInstalled.installable, [])
  check('本地 modId 不把下划线与连字符混为一谈', normalizeLocalModId(' my_mod '), 'my_mod')
  check('下划线与连字符是两个 id', normalizeLocalModId('my_mod') !== normalizeLocalModId('my-mod'), true)

  // 禁用提供方不算已补齐：只允许启用中的文件满足依赖。
  const disabledInstalled = planMissingDepsInstall([
    {
      modId: 'geckolib', project: { id: 'P6', source: 'modrinth', name: 'GeckoLib' },
      version: { id: 'V6', versionNumber: '4.0', url: 'https://cdn/g.jar', fileName: 'g.jar' },
      disabled: true, installedVersion: '4.0',
    },
  ], new Set())
  check('禁用模组记为 disabled', disabledInstalled.rows[0].status, 'disabled')
  check('禁用模组不进入下载清单', disabledInstalled.installable, [])

  console.log(`\n✓ missingDepsInstallPlan: ${checks} 项断言通过`)
} finally {
  rmSync(outDir, { recursive: true, force: true })
}
