#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// src/lib/modDependencies.ts 的回归测试（issue #363 / #373）。
//
// 信雅互联（Sinytra Connector）允许 Forge/NeoForge 实例加载 Fabric 模组，但这些模组
// 声明的 `fabric-api` / `fabric-*-v1` 与 FFAPI 侧的 id 写法不同（`provides` 别名、
// 嵌套 jar 的连字符 id、FML 的下划线 id），按原样比较会把整片 Fabric 依赖误报成缺失。
// 这里锁住：有 FFAPI 时归一后不再误报、没有 FFAPI 时不放行、真实缺失仍要报、
// 下划线/连字符两个方向都能归一、FFAPI 的旧拼法 `fabric-api` 同样生效。
//
// 不用 Connector 的 mod id 做开关：Connector 的 jar 没有 mods.toml / fabric.mod.json，
// 扫描结果里没有 `connector` 这个模组（issue #373）。
//
// 与 test-deep-link-parse.mjs 一致：用仓库自带的 tsc 编译真实源码到临时目录再断言，
// 不依赖 Node 的类型剥离（package.json 声明 Node >=22，22.0~22.17 未默认启用）。
//
// 运行：pnpm run test:mod-deps

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = join(root, 'src', 'lib', 'modDependencies.ts')
const tsc = join(root, 'node_modules', 'typescript', 'bin', 'tsc')
const outDir = mkdtempSync(join(tmpdir(), 'qmx-mod-deps-'))
let checks = 0

function check(name, actual, expected) {
  assert.deepEqual(
    actual,
    expected,
    `${name}\n  期望: ${JSON.stringify(expected)}\n  实际: ${JSON.stringify(actual)}`,
  )
  checks += 1
}

/** 构造一条模组元数据；只填依赖检测用到的字段。 */
function mod(fileName, modId, dependencies = [], providesIds = [], active = true) {
  return {
    fileName,
    name: fileName,
    version: '1.0.0',
    description: '',
    authors: [],
    active,
    modId,
    dependencies,
    providesIds,
  }
}

const dep = (modId) => ({ modId })

/** Map<fileName, ModDependency[]> → { fileName: modId[] }，便于断言。 */
function missingOf(mods, loader = 'forge', loaderVersion, jvmArgs) {
  const out = {}
  for (const [file, deps] of computeMissingDependencies(mods, loader, loaderVersion, jvmArgs)) {
    out[file] = deps.map((d) => d.modId)
  }
  return out
}

let computeMissingDependencies
let formatMissingDependency

try {
  execFileSync(
    process.execPath,
    [tsc, source, '--outDir', outDir, '--module', 'commonjs', '--target', 'es2020', '--skipLibCheck'],
    { stdio: 'inherit' },
  )
  writeFileSync(join(outDir, 'package.json'), '{"type":"commonjs"}')
  ;({ computeMissingDependencies, formatMissingDependency } = createRequire(import.meta.url)(
    // 带 `import type ../types` 时 tsc 的公共根变成 src，产物会落在 lib/ 下。
    existsSync(join(outDir, 'modDependencies.js'))
      ? join(outDir, 'modDependencies.js')
      : join(outDir, 'lib', 'modDependencies.js'),
  ))

  const dynamicFps = mod('dynamic-fps.jar', 'dynamic_fps', [
    { modId: 'mixinextras', versionRange: '>=0.3.2' },
    dep('fabric-resource-loader-v0'),
    dep('fabric-lifecycle-events-v1'),
  ])
  const fabricApi = mod('fabric-api.jar', 'fabric-api', [], [
    'fabric-resource-loader-v0',
    'fabric-lifecycle-events-v1',
  ])
  check(
    'Fabric Loader 0.15.11 与 Fabric API 满足 Dynamic FPS 的依赖',
    missingOf([dynamicFps, fabricApi], 'Fabric', '0.15.11'),
    {},
  )
  check('Loader 内嵌 MixinExtras 不能替代 Fabric API', missingOf([dynamicFps], 'fabric', '0.15.11'), {
    'dynamic-fps.jar': ['fabric-resource-loader-v0', 'fabric-lifecycle-events-v1'],
  })

  const addon = mod('addon.jar', 'addon', [dep('mixinextras')])
  const missingExtras = { 'addon.jar': ['mixinextras'] }
  check('Fabric Loader 0.15.0 开始内嵌 MixinExtras', missingOf([addon], 'fabric', '0.15.0'), {})
  check('旧版 Fabric 仍需提供方', missingOf([addon], 'fabric', '0.14.25'), missingExtras)
  check('未知 Fabric 版本不推断已内嵌', missingOf([addon], 'fabric'), missingExtras)
  check('无效 Fabric 版本不推断已内嵌', missingOf([addon], 'fabric', '0.15.x'), missingExtras)
  check('Forge 不套用 Fabric 版本规则', missingOf([addon], 'forge', '47.1.0'), missingExtras)
  check('Quilt 0.23.0 内嵌 MixinExtras', missingOf([addon], 'Quilt', '0.23.0'), {})
  check('旧版 Quilt 仍需提供方', missingOf([addon], 'quilt', '0.22.1'), missingExtras)
  check('未知 Quilt 版本不推断已内嵌', missingOf([addon], 'quilt'), missingExtras)
  check('边界预发布版不推断已内嵌', missingOf([addon], 'quilt', '0.23.0-beta.1'), missingExtras)
  check('新版 Quilt 预发布版仍内嵌', missingOf([addon], 'quilt', '0.26.2-beta.1'), {})
  const alias = mod('alias.jar', 'alias', [dep('com_github_llamalad7_mixinextras')])
  check('加载器提供 MixinExtras 声明的别名', missingOf([alias], 'fabric', '0.15.11'), {})
  check('NeoForge 20.2.84 开始内嵌 MixinExtras', missingOf([addon], 'NeoForge', '20.2.84'), {})
  check('旧版 NeoForge 仍需提供方', missingOf([addon], 'neoforge', '20.2.83'), missingExtras)
  check('NeoForge 边界预发布版不推断已内嵌', missingOf([addon], 'neoforge', '20.2.84-beta.1'), missingExtras)
  check(
    'NeoForge 不提供 Fabric 侧声明的 MixinExtras 别名',
    missingOf([alias], 'neoforge', '21.1.233'),
    { 'alias.jar': ['com_github_llamalad7_mixinextras'] },
  )
  const disableExtras = '-Dloader.disable_builtin_mixin_extras=true'
  check(
    '关闭 Quilt 内嵌库时不提供别名',
    missingOf([alias], 'quilt', '0.26.2', `"${disableExtras}"`),
    { 'alias.jar': ['com_github_llamalad7_mixinextras'] },
  )
  check(
    'Quilt 重复开关以最后一个为准',
    missingOf([addon], 'quilt', '0.26.2', `${disableExtras} -Dloader.disable_builtin_mixin_extras=false`),
    {},
  )
  check(
    'Quilt 显式禁用内嵌库后仍需提供方',
    missingOf([addon], 'quilt', '0.26.2', `-Xmx2G ${disableExtras}`),
    missingExtras,
  )
  check(
    'Quilt 禁用内嵌库后仍可由模组提供',
    missingOf([addon, mod('lib.jar', 'lib', [], ['mixinextras'])], 'quilt', '0.26.2', disableExtras),
    {},
  )
  check('Quilt 的开关不影响 Fabric', missingOf([addon], 'fabric', '0.15.11', disableExtras), {})
  const bars = mod('status-effect-bars.jar', 'status-effect-bars', [dep('cloth-config2')])
  const freecam = mod('freecam.jar', 'freecam', [], ['cloth-config', 'cloth-config2'])
  check('Freecam 内嵌库的别名满足 Status Effect Bars', missingOf([bars, freecam], 'fabric'), {})
  check(
    '禁用容器后其内嵌库的别名也失效',
    missingOf([bars, { ...freecam, active: false }], 'fabric'),
    { 'status-effect-bars.jar': ['cloth-config2'] },
  )
  check(
    '旧版 Fabric 可由其他模组内嵌提供 MixinExtras',
    missingOf([addon, mod('lib.jar', 'lib', [], ['mixinextras'])], 'fabric', '0.14.25'),
    {},
  )

  const fabricMod = mod('coolmod.jar', 'coolmod', [
    dep('fabric-api'),
    dep('fabric'),
    dep('fabric-lifecycle-events-v1'),
    dep('minecraft'),
    dep('fabricloader'),
  ])
  // 真实 FFAPI 形状：mods.toml `provides = ["fabric","fabric-api"]`，子模块是嵌套
  // jar 的连字符 id（core 解析后并入 providesIds）。
  const ffapi = mod('fabric-api.jar', 'fabric_api', [], [
    'fabric',
    'fabric-api',
    'fabric-lifecycle-events-v1',
  ])

  check('FFAPI 提供 fabric / fabric-api / 子模块，不再误报', missingOf([ffapi, fabricMod]), {})

  check(
    'FFAPI 的旧拼法 fabric-api 同样生效',
    missingOf([
      mod('fabric-api.jar', 'fabric-api', [], ['fabric', 'fabric-api', 'fabric-lifecycle-events-v1']),
      fabricMod,
    ]),
    {},
  )

  check('无 FFAPI 仍报缺失', missingOf([fabricMod]), {
    'coolmod.jar': ['fabric-api', 'fabric', 'fabric-lifecycle-events-v1'],
  })

  check('禁用 FFAPI 不放行', missingOf([mod('fabric-api.jar', 'fabric_api', [], ['fabric', 'fabric-api'], false), fabricMod]), {
    'coolmod.jar': ['fabric-api', 'fabric', 'fabric-lifecycle-events-v1'],
  })

  // FML 侧注册的子模块 id 是下划线（fabric_lifecycle_events_v1），依赖写这一侧也要认。
  const needsUnderscoreModule = mod('underscore.jar', 'underscore', [dep('fabric_lifecycle_events_v1')])

  // provides 本身是模组声明的数据，任何加载器都成立；这里只锁「归一」这一层：
  // Fabric 加载器不跑 Connector，下划线 → 连字符的别名不应生效。
  check('Fabric 加载器不启用归一', missingOf([ffapi, needsUnderscoreModule], 'fabric'), {
    'underscore.jar': ['fabric_lifecycle_events_v1'],
  })

  check('下划线子模块 id 可归一到嵌套 jar 的连字符 id', missingOf([ffapi, needsUnderscoreModule]), {})

  const needsCreate = mod('addon.jar', 'addon', [dep('fabric-api'), dep('create')])
  check('真实缺失仍报', missingOf([ffapi, needsCreate]), {
    'addon.jar': ['create'],
  })

  const needsUnknownModule = mod('unknown.jar', 'unknown', [dep('fabric-unknown-api-v9')])
  check('未提供的子模块仍报', missingOf([ffapi, needsUnknownModule]), {
    'unknown.jar': ['fabric-unknown-api-v9'],
  })

  // 归一后的 id 必须由 FFAPI 自己提供；别的模组恰好声明了同名下划线 id 不能算。
  const unrelatedProvider = mod('unrelated.jar', 'unrelated_mod', [], ['fabric_other_api_v1'])
  const needsOtherFabric = mod('needs-other.jar', 'needs_other', [dep('fabric-other-api-v1')])
  check(
    '非 FFAPI 提供的下划线 id 不放行',
    missingOf([ffapi, unrelatedProvider, needsOtherFabric]),
    { 'needs-other.jar': ['fabric-other-api-v1'] },
  )

  const needsOther = mod('other.jar', 'other', [dep('my-mod')])
  check('非 fabric 前缀不归一', missingOf([mod('mymod.jar', 'my_mod'), needsOther]), {
    'other.jar': ['my-mod'],
  })

  // issue #363 剩余误报：Fabric 模组把 Connector 注册的虚拟 id `connectormod` 写成强制
  // 依赖。Connector 的 jar 没有模组元数据（只有 IModLocator / class），只能按文件名识别。
  // 真实实例：continuity-3.0.0+1.20.1.forge.jar 依赖 connectormod + fabric_api。
  const connectorJar = mod('Connector-1.0.0-beta.49+1.20.1.jar', '')
  const continuity = mod('continuity-3.0.0+1.20.1.forge.jar', 'continuity', [
    dep('connectormod'),
    dep('fabric_api'),
  ])
  check('有 Connector 文件名 + FFAPI 时不再误报', missingOf([connectorJar, ffapi, continuity]), {})

  check('没有 Connector 只报 connectormod', missingOf([ffapi, continuity]), {
    'continuity-3.0.0+1.20.1.forge.jar': ['connectormod'],
  })

  // fabric_api 仍要求 FFAPI 真实存在：Connector 不提供 Fabric API。
  check('有 Connector 但没有 FFAPI 仍报 fabric_api', missingOf([connectorJar, continuity]), {
    'continuity-3.0.0+1.20.1.forge.jar': ['fabric_api'],
  })
  check(
    'Connector 不放宽 fabric 依赖',
    missingOf([connectorJar, mod('needfabric.jar', 'needfabric', [dep('fabric')])]),
    { 'needfabric.jar': ['fabric'] },
  )

  // Connector 只跑在 Forge/NeoForge 上；Fabric 实例里同名 jar 不构成提供方。
  check('Fabric 加载器不套用虚拟 id', missingOf([connectorJar, continuity], 'fabric'), {
    'continuity-3.0.0+1.20.1.forge.jar': ['connectormod', 'fabric_api'],
  })

  check('禁用 Connector 不放行', missingOf([mod('Connector-1.0.0-beta.49+1.20.1.jar', '', [], [], false), continuity]), {
    'continuity-3.0.0+1.20.1.forge.jar': ['connectormod', 'fabric_api'],
  })

  // Extras 是独立 jar：只装 Connector 本体时，Extras 的虚拟 id 仍应报缺失。
  const needsExtras = mod('extras-dep.jar', 'extras_dep', [
    dep('connector'),
    dep('connector_extras'),
    dep('connectorextras'),
  ])
  check('只装 Connector 不放行 Extras', missingOf([connectorJar, needsExtras]), {
    'extras-dep.jar': ['connector_extras', 'connectorextras'],
  })

  // 连写文件名 `ConnectorExtras-1.11.2+1.20.1.jar` 与带 modId 的 Extras 都要认。
  check(
    'Connector + Extras 文件名 → 全部放行',
    missingOf([connectorJar, mod('ConnectorExtras-1.11.2+1.20.1.jar', ''), needsExtras]),
    {},
  )
  check(
    'Extras 通过 modId 提供',
    missingOf([connectorJar, mod('extras.jar', 'connectorextras'), needsExtras]),
    {},
  )

  // Extras 被禁用 = 不加载，不能放行。
  check(
    'Extras 禁用仍报缺失',
    missingOf([
      connectorJar,
      mod('ConnectorExtras-1.11.2+1.20.1.jar.disabled', '', [], [], false),
      needsExtras,
    ]),
    { 'extras-dep.jar': ['connector_extras', 'connectorextras'] },
  )

  // 文件名误匹配防护：不是所有名字里带 connector 的 jar 都是 Connector。
  const needsConnector = mod('needsconnector.jar', 'needsconnector', [dep('connectormod')])
  check('disconnected 不算 Connector', missingOf([mod('disconnected-1.0.jar', ''), needsConnector]), {
    'needsconnector.jar': ['connectormod'],
  })
  check(
    'connectorio 不算 Connector',
    missingOf([mod('connectorio-api-1.0.jar', ''), needsConnector]),
    { 'needsconnector.jar': ['connectormod'] },
  )

  // GTNH（issue #363 补齐）：老模组的平台 id、文件名与历史别名。
  // 以下形状来自真实 GTNH 2.7.x 实例的扫描结果。
  check('fml 与 mcp 是平台 id，不报缺失', missingOf([
    mod('gtnh-dep.jar', 'gtnh_dep', [dep('fml'), dep('mcp')]),
  ]), {})

  const advancedSolarPanel = mod(
    'AdvancedSolarPanel-1.7.10-3.5.1.jar',
    'AdvancedSolarPanel_1.7.10_Edition',
  )
  const needsAdvancedSolarPanel = mod('asp-dep.jar', 'asp_dep', [dep('advancedsolarpanel')])
  check(
    '文件名提供：AdvancedSolarPanel 满足 advancedsolarpanel',
    missingOf([advancedSolarPanel, needsAdvancedSolarPanel]),
    {},
  )

  const needsCofhLib = mod('cofh-dep.jar', 'cofh_dep', [dep('cofhlib')])
  check('别名：CoFHCore 满足 cofhlib', missingOf([mod('CoFHCore-1.7.10.jar', 'CoFHCore'), needsCofhLib]), {})
  check('反例：没有 CoFHCore 时 cofhlib 仍报缺失', missingOf([needsCofhLib]), {
    'cofh-dep.jar': ['cofhlib'],
  })

  check(
    '别名：malisisdoors 满足 malisiscore',
    missingOf([mod('malisisdoors-1.13.4.jar', 'malisisdoors'), mod('md-dep.jar', 'md_dep', [dep('malisiscore')])]),
    {},
  )
  check(
    '别名：tc4tweak 满足 tc4tweaks',
    missingOf([mod('tc4tweak-1.0.jar', 'tc4tweak'), mod('tc-dep.jar', 'tc_dep', [dep('tc4tweaks')])]),
    {},
  )

  // GTNH 的 FML 复合声明：任一段满足即放行。
  const needsComposite = mod('composite-dep.jar', 'composite_dep', [
    dep('tc4tweaks|api|infusionrecipelib'),
  ])
  check('复合依赖：任一段满足即可', missingOf([mod('tc4tweak-1.0.jar', 'tc4tweak'), needsComposite]), {})
  check('复合依赖：没有任何一段满足仍报缺失', missingOf([needsComposite]), {
    'composite-dep.jar': ['tc4tweaks|api|infusionrecipelib'],
  })

  // 文件名兜底扩大到所有启用模组后，仍不能把 addon 当成被依赖的模组。
  check(
    'create-addon 不满足 create',
    missingOf([mod('create-addon-1.0.jar', 'create_addon'), mod('needs-create.jar', 'needs_create', [dep('create')])]),
    { 'needs-create.jar': ['create'] },
  )

  // issue #373：缺失依赖展示。原样拼 `epicfight ([20.13, ))` 会被当成名字的一部分，
  // 这里锁住「区间翻成人话、无约束区间不显示、异形表达式原文保留」。
  const fmt = (modId, versionRange) => formatMissingDependency({ modId, versionRange })
  check('下界区间可读', fmt('epicfight', '[20.13, )'), 'epicfight ≥ 20.13')
  check('0 起步区间不显示', fmt('wom', '[0,)'), 'wom')
  check('上界区间可读', fmt('x', '(,1.20.1]'), 'x ≤ 1.20.1')
  check('精确值可读', fmt('x', '[1.0]'), 'x = 1.0')
  check('空区间保留原文', fmt('x', '(1.0,1.0)'), 'x (1.0,1.0)')
  check('开区间零下界保留', fmt('x', '(0,)'), 'x > 0')
  check('复合表达式保留原文', fmt('x', '>=1.0 || <2.0'), 'x >=1.0 || <2.0')
  check('无区间只显示 id', fmt('x', ''), 'x')
} finally {
  rmSync(outDir, { recursive: true, force: true })
}

console.log(`mod dependencies: ${checks} checks passed`)
