#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// #498 回归：启动前 Java 预检必须按「实例版本目录名」查要求。
//
// 后端 GET /java/requirement 读 `{gameDir}/versions/{version}/{version}.json`，
// 传纯游戏版本（1.21.11）在 modded 实例（1.21.11-Fabric-0.20.1）上必 404。
// 前端没有单测框架，这里对 RunningContext.tsx 的真实源码做静态断言，防止
// 预检又退回 gameVersion。
//
// 运行：pnpm run test:java-requirement

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = readFileSync(join(repoRoot, 'src', 'contexts', 'RunningContext.tsx'), 'utf8')

const calls = [...source.matchAll(/getJavaRequirement\(([^)]*)\)/g)].map((m) => m[1])
assert.equal(calls.length, 2, `应有两处 /java/requirement 调用，实际 ${calls.length}`)

for (const args of calls) {
  assert.ok(
    !args.includes('gameVersion'),
    `version 参数不能用 gameVersion（modded 实例必 404）: ${args}`
  )
}

assert.match(
  calls[0],
  /javaInfo\.gameDir,\s*version/,
  `预检要求查询应使用实例版本目录名: ${calls[0]}`
)
assert.match(
  calls[1],
  /info\.gameDir,\s*name/,
  `不兼容确认的要求查询应使用实例版本目录名: ${calls[1]}`
)
assert.match(
  source,
  /ensureJavaForLaunch\(id,\s*name,\s*info,\s*seq\)/,
  '预检入口必须接收 launchInstance 的 name（实例版本目录名）'
)

console.log('java-requirement: 预检 version 使用实例版本目录名')
