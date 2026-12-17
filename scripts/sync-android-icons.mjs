#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// 将 src-tauri/icons/android 同步到已生成的 Android 工程资源目录。
// tauri android init 生成的是模板默认图标，重新 init 后需要重跑本脚本。

import { copyFileSync, cpSync, existsSync, mkdirSync, rmSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = join(root, 'src-tauri/icons/android')
const target = join(root, 'src-tauri/gen/android/app/src/main/res')

if (!existsSync(source)) {
  console.error(`[sync-android-icons] source not found: ${source}`)
  process.exit(1)
}
if (!existsSync(target)) {
  console.error(`[sync-android-icons] target not found: ${target}`)
  process.exit(1)
}

cpSync(source, target, { recursive: true })

const anydpi = join(target, 'mipmap-anydpi-v26')
mkdirSync(anydpi, { recursive: true })
copyFileSync(join(anydpi, 'ic_launcher.xml'), join(anydpi, 'ic_launcher_round.xml'))

for (const stale of [
  'drawable/ic_launcher_background.xml',
  'drawable-v24/ic_launcher_foreground.xml',
]) {
  rmSync(join(target, stale), { force: true })
}

console.log('[sync-android-icons] Android launcher icons synced')
