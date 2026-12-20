#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// 根据 release/debug/build-matrix 输入计算可执行构建矩阵（JSON），供 reusable-platform-build.yml 使用。

import { appendFileSync } from 'node:fs'

const mode = process.env.MODE || 'release'
const platform = process.env.BUILD_PLATFORM || 'all'
const windowsArch = process.env.WINDOWS_ARCH || 'both'
const linuxArch = process.env.LINUX_ARCH || 'both'
const macosArch = process.env.MACOS_ARCH || 'both'
const freebsdArch = process.env.FREEBSD_ARCH || 'both'
const androidAbis = process.env.ANDROID_ABIS || 'all'
const linuxBundles = process.env.LINUX_BUNDLES || 'appimage,deb,rpm'

const all = ['all', 'all+loongarch64', 'all+extras'].includes(platform)
const extras = platform === 'all+extras' || platform === 'extras'
const loongarch = platform === 'loongarch64' || platform === 'all+loongarch64' || extras
const freebsd = platform === 'freebsd' || extras
const android = platform === 'android' || extras

const entries = []

function addCommon(entry) {
  entries.push({
    optional: false,
    timeout: 120,
    tauri_target: '',
    platform_key: '',
    ...entry,
  })
}

function windows(id, arch) {
  const target = arch === 'x64' ? 'x86_64-pc-windows-msvc' : 'aarch64-pc-windows-msvc'
  const appRelease = arch === 'x64' ? 'src-tauri/target/release' : `src-tauri/target/${target}/release`
  const dllDir = arch === 'x64' ? 'x86_64' : 'arm64'
  const paths = [
    `${appRelease}/bundle/**/*.exe`,
    `${appRelease}/bundle/**/*.exe.sig`,
  ]
  if (mode === 'debug') {
    paths.push('src-tauri/binaries/Packet.dll', 'src-tauri/binaries/wintun.dll')
  }
  addCommon({
    id,
    kind: 'windows',
    runner: 'windows-latest',
    target,
    arch,
    tauri_target: arch === 'arm64' ? target : '',
    linker_env: arch === 'x64'
      ? 'CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER'
      : 'CARGO_TARGET_AARCH64_PC_WINDOWS_MSVC_LINKER',
    platform_key: arch === 'x64' ? 'windows-x86_64' : 'windows-aarch64',
    app_release_dir: appRelease,
    dll_dir: dllDir,
    artifact: `qomicex-launcher-windows-${arch}`,
    artifact_paths: paths.join('\n'),
  })
}

function linux(id, arch) {
  const arm = arch === 'arm64'
  const target = arm ? 'aarch64-unknown-linux-gnu' : 'x86_64-unknown-linux-gnu'
  const appRelease = 'src-tauri/target/release'
  addCommon({
    id,
    kind: 'linux',
    runner: arm ? 'ubuntu-24.04-arm' : 'ubuntu-latest',
    target,
    arch,
    linux_arch: arm ? 'aarch64' : 'x86_64',
    platform_key: arm ? 'linux-aarch64' : 'linux-x86_64',
    app_release_dir: appRelease,
    bundles: linuxBundles,
    artifact: `qomicex-launcher-linux-${arch}`,
    artifact_paths: [
      `${appRelease}/bundle/appimage/*.AppImage`,
      `${appRelease}/bundle/appimage/*.AppImage.sig`,
      `${appRelease}/bundle/deb/*.deb`,
      `${appRelease}/bundle/rpm/*.rpm`,
    ].join('\n'),
  })
}

function macos(id, arch) {
  const arm = arch === 'arm64'
  const target = arm ? 'aarch64-apple-darwin' : 'x86_64-apple-darwin'
  const appRelease = arm ? 'src-tauri/target/release' : `src-tauri/target/${target}/release`
  addCommon({
    id,
    kind: 'macos',
    runner: 'macos-latest',
    target,
    arch,
    tauri_target: arm ? '' : target,
    platform_key: arm ? 'darwin-aarch64' : 'darwin-x86_64',
    app_release_dir: appRelease,
    artifact: `qomicex-launcher-macos-${arch}`,
    artifact_paths: [
      `${appRelease}/bundle/**/*.dmg`,
      `${appRelease}/bundle/**/*.dmg.sig`,
    ].join('\n'),
  })
}

function freebsdEntry(arch) {
  const arm = arch === 'arm64'
  const target = arm ? 'aarch64-unknown-freebsd' : 'x86_64-unknown-freebsd'
  addCommon({
    id: `freebsd-${arch}`,
    kind: 'freebsd',
    runner: 'ubuntu-24.04',
    target,
    arch,
    tauri_target: target,
    platform_key: arm ? 'freebsd-aarch64' : 'freebsd-x86_64',
    pkg_arch_suffix: arm ? 'aarch64' : 'x86_64',
    app_release_dir: `src-tauri/target/${target}/release`,
    freebsd_arch: arm ? 'aarch64' : 'amd64',
    artifact: `qomicex-launcher-freebsd-${arch}`,
    artifact_paths: `dist-freebsd-${arch}/**`,
  })
}

function androidEntry(abiKey) {
  const map = {
    arm64: {
      target: 'aarch64-linux-android',
      clang_target: 'aarch64-linux-android24',
      clang_include_dir: 'aarch64-linux-android',
      abi: 'arm64-v8a',
      tauri_target: 'aarch64',
    },
    arm32: {
      target: 'armv7-linux-androideabi',
      clang_target: 'armv7a-linux-androideabi24',
      clang_include_dir: 'arm-linux-androideabi',
      abi: 'armeabi-v7a',
      tauri_target: 'armv7',
    },
    x64: {
      target: 'x86_64-linux-android',
      clang_target: 'x86_64-linux-android24',
      clang_include_dir: 'x86_64-linux-android',
      abi: 'x86_64',
      tauri_target: 'x86_64',
    },
  }
  const m = map[abiKey]
  addCommon({
    id: `android-${abiKey}`,
    kind: 'android',
    runner: 'ubuntu-latest',
    target: m.target,
    tauri_target: m.tauri_target,
    android_abi: m.abi,
    clang_target: m.clang_target,
    clang_include_dir: m.clang_include_dir,
    artifact: `qomicex-launcher-android-${abiKey}`,
    artifact_paths: 'src-tauri/gen/android/app/build/outputs/apk/**/*.apk',
    timeout: 150,
  })
}

if (platform === 'windows' || all) {
  if (windowsArch === 'both' || windowsArch === 'x64') windows('windows-x64', 'x64')
  if (windowsArch === 'both' || windowsArch === 'arm64') windows('windows-arm64', 'arm64')
}
if (platform === 'linux' || all) {
  if (linuxArch === 'both' || linuxArch === 'x64') linux('linux-x64', 'x64')
  if (linuxArch === 'both' || linuxArch === 'arm64') linux('linux-arm64', 'arm64')
}
if (platform === 'macos' || all) {
  if (macosArch === 'both' || macosArch === 'arm64') macos('macos-arm64', 'arm64')
  if (macosArch === 'both' || macosArch === 'x64') macos('macos-x64', 'x64')
}
if (loongarch) {
  addCommon({
    id: 'loongarch64',
    kind: 'loongarch',
    runner: 'ubuntu-24.04',
    target: 'loongarch64-unknown-linux-gnu',
    arch: 'loongarch64',
    tauri_target: 'loongarch64-unknown-linux-gnu',
    platform_key: 'linux-loongarch64',
    app_release_dir: 'src-tauri/target/loongarch64-unknown-linux-gnu/release',
    artifact: 'qomicex-launcher-linux-loongarch64',
    artifact_paths: 'dist-loong64/*.deb\ndist-loong64/*.rpm\ndist-loong64/*.sig',
    // 存量语义：只有与其他桌面平台一起构建时 loongarch 才是可选平台（issue #210）；
    // build-matrix 使用的 'extras' 是对外验收入口，任一平台失败必须让工作流失败。
    optional: platform === 'all+loongarch64' || platform === 'all+extras',
  })
}
if (freebsd) {
  if (freebsdArch === 'both' || freebsdArch === 'x64') freebsdEntry('x64')
  if (freebsdArch === 'both' || freebsdArch === 'arm64') freebsdEntry('arm64')
}
if (android) {
  for (const key of ['arm64', 'arm32', 'x64']) {
    if (androidAbis === 'all' || androidAbis === key) androidEntry(key)
  }
}

if (entries.length === 0) {
  console.error(`没有匹配的构建平台: buildPlatform=${platform}`)
  process.exit(1)
}

const output = process.env.GITHUB_OUTPUT
if (!output) {
  console.log(JSON.stringify({ include: entries }, null, 2))
} else {
  appendFileSync(output, `matrix=${JSON.stringify({ include: entries })}\n`)
  console.log(`selected ${entries.length} targets: ${entries.map(e => e.id).join(', ')}`)
}
