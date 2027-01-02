// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import type { ModDependency, ModMetadata } from '../types/index.ts'

/**
 * 模组依赖缺失检测（issue #165）。
 *
 * 数据来源：后端 `/instance/{id}/files/mods/metadata` 返回的 `modId` + `providesIds`
 * + `dependencies`，由 core `qomicex-core-rust` 在解析 jar 内 `fabric.mod.json` /
 * `META-INF/mods.toml` 时填充。
 *
 * 判定口径（严格模式，已与产品确认）：
 * - 除平台和加载器内置项外，**只有启用中的模组才算「已提供」**。`.disabled` 的模组不参与运行时加载，
 *   因此不能算满足依赖——若算满足，就会掩盖真实的启动失败原因。
 * - **`providesIds`（嵌套 Jar-in-Jar 子模块）也算「已提供」**：容器 jar 顶层只声明
 *   自身 id，`fabric-api` 这类 jar 通过 `META-INF/jars/` 提供数十个子模块 id
 *   （`fabric-lifecycle-events-v1` 等）。漏掉它们会把整片 Fabric 生态误报成缺失依赖。
 * - 只检测「强制依赖」：fabric 的 `depends`、forge/neoforge 的 `mandatory=true` /
 *   `type="required"`。可选依赖（`recommends` / `suggests` / `mandatory=false`）在
 *   后端解析阶段就已排除，缺失它们不影响启动。
 * - **只标启用中的模组**：模组自身被禁用时它根本不会加载，给它挂警告是噪音。
 *
 * 明确不做的判定：
 * - **不校验版本约束**。`versionRange` 是 Maven/自定义谓词（如 `[1.20.1,1.21)`），
 *   前端没有可靠语义去判定本地版本是否落入区间；强行判断会产生误报。
 *   本函数只回答「这个 mod id 在不在」，版本区间仅作为提示文本展示给用户。
 *
 * 信雅互联（Sinytra Connector，issue #363 / #373）：
 * - Connector 让 Forge/NeoForge 实例能加载 Fabric jar，这类 jar 的依赖是 Fabric 侧
 *   的 `fabric` / `fabric-api` / `fabric-*-v1`；
 * - Forgified Fabric API（FFAPI）是 Connector 侧的 Fabric API 实现，主 id 为
 *   `fabric_api`，mods.toml 声明 `provides = ["fabric", "fabric-api"]`；子模块以
 *   `META-INF/jarjar/` 嵌套 jar 提供（连字符 id），FML 侧注册成下划线 id
 *   （`fabric-transfer-api-v1` → `fabric_transfer_api_v1`），官方文档：
 *   https://github.com/Sinytra/Connector/blob/9287e9f/docs/developers.mdx
 * - **不能用 Connector 自己的 mod id 判断「已启用 Connector」**：Connector 的 jar 里
 *   没有 `mods.toml` / `fabric.mod.json`（它是 Forge 的 `IModLocator`，实测
 *   `Connector-1.0.0-beta.49+1.20.1.jar` 只有 `META-INF/services` 与 class），扫描
 *   结果里根本没有 `connector` 这个模组，按它判断会让归一逻辑永不生效。
 * - 因此改用 **FFAPI 是否存在** 作为开关：FFAPI 只在 Connector 环境里存在。仅在
 *   Forge/NeoForge 实例启用，普通 Fabric 实例不受影响，避免掩盖真实缺失。
 */

/**
 * 加载器 / 平台自身提供的 mod id：这些条目在模组元数据里普遍被声明为强制依赖，
 * 但它们的「提供方」是加载器而非某个 jar，恒被满足，因此必须排除，否则每个
 * Forge/Fabric 模组都会被标成「缺失依赖」。
 *
 * ⚠️ 只放**加载器自身**的 id。判断标准是「该 id 是否由加载器在运行时恒提供」，
 * 有权威依据（加载器自己的元数据文件）才收录：
 * - `minecraft` / `java`：游戏与 JVM，加载器内置（Fabric `MinecraftGameProvider`
 *   返回 `minecraft`）；
 * - `fabricloader`：Fabric Loader 自身 `fabric.mod.json` 的 `id`
 *   （https://github.com/FabricMC/fabric-loader/blob/master/src/main/resources/fabric.mod.json）；
 * - `quilt_loader`：Quilt Loader 自身 `quilt.mod.json` 的 `id`；它另通过 `provides`
 *   声明 `fabricloader`（https://github.com/QuiltMC/quilt-loader/blob/master/src/main/resources/quilt.mod.json）；
 * - `forge` / `neoforge`：各自加载器的 mod id；
 * - `javafml` / `lowcodefml` / `modlauncher`：随 Forge 系加载器一同提供的语言/加载组件；
 * - `fml`：旧版 Forge（1.7.10 及更早）的 FML 平台 id，GTNH 实例的模组元数据里普遍声明；
 * - `mcp`：MCP（Mod Coder Pack）开发环境 id，老模组（1.7.10 为主）会把它写成强制依赖，
 *   实际运行时由加载器映射，不需要真实 jar。
 *
 * 🚫 **不要把「模组 / API 的 id」放进来**（PR #177 评审指出后修正）：
 * - `fabric` 是 **1.19.2 之前旧版 Fabric API 的 mod id**（1.19.2 起改为 `fabric-api`，
 *   见 https://wiki.fabricmc.net/tutorial:setup）。把它当平台 id 会让「装了依赖旧版
 *   Fabric API 的模组、但没装该 API」这一真实的启动失败原因被静默吞掉。
 * - `quilt` 同理不是加载器 id（Quilt Loader 自身是 `quilt_loader`）。
 * 这类 id 应当正常走「已启用模组的 modId / providesIds」匹配——装了就能匹配上，
 * 没装就该报缺失，这正是本功能的目的。
 */
const PLATFORM_PROVIDED_IDS: ReadonlySet<string> = new Set([
  'minecraft',
  'java',
  'forge',
  'neoforge',
  'fabricloader',
  'fabric-loader',
  'quilt_loader',
  'quiltloader',
  'javafml',
  'lowcodefml',
  'modlauncher',
  'fml',
  'mcp',
])

// 加载器内嵌的 MixinExtras 不在 mods 目录，Quilt 还允许通过 JVM 参数关闭。
// https://fabricmc.net/2023/11/30/1203.html
// https://quiltmc.org/en/changelog/quilt-loader/0.23.0/
// https://github.com/LlamaLad7/MixinExtras#setup
const MIXIN_EXTRAS_LOADERS: ReadonlyMap<string, readonly [number, number, number]> = new Map([
  ['fabric', [0, 15, 0]],
  ['quilt', [0, 23, 0]],
  ['neoforge', [20, 2, 84]],
])

function loaderBundlesMixinExtras(loader: string, version?: string, jvmArgs?: string): boolean {
  const minimum = MIXIN_EXTRAS_LOADERS.get(loader)
  if (!minimum) return false
  const match = /^(\d+)\.(\d+)\.(\d+)(-[\w.-]+)?(?:\+[\w.-]+)?$/.exec(version?.trim() ?? '')
  if (!match) return false
  const [, major, minor, patch, prerelease] = match
  const current = [Number(major), Number(minor), Number(patch)] as const
  for (let index = 0; index < minimum.length; index += 1) {
    if (current[index] < minimum[index]) return false
    if (current[index] > minimum[index]) break
    if (index === minimum.length - 1 && prerelease) return false
  }
  if (loader === 'quilt' && jvmArgs) {
    const flag = '-Dloader.disable_builtin_mixin_extras='
    const args = jvmArgs.match(/(?:[^\s"]|"[^"]*")+/g) ?? []
    for (const arg of args.reverse()) {
      const value = arg.replace(/"/g, '')
      if (value.startsWith(flag)) return value.slice(flag.length).toLowerCase() !== 'true'
    }
  }
  return true
}

/**
 * 历史模组的「依赖 id → 实际提供方 mod id」别名。
 *
 * 只收录在真实实例（GTNH 2.7.x）上验证过的条目：老模组把前置声明成打包前的名字，
 * 而提供方 jar 里注册的是另一个 id，静态扫描无法自动关联。
 * - `cofhlib`：由 `CoFHCore` 内嵌提供，jar 里没有独立的 cofhlib 元数据；
 * - `malisiscore`：由 `malisisdoors` 内嵌提供；
 * - `tc4tweaks`：提供方 mod id 是 `tc4tweak`（少一个 s）。
 *
 * 仅用于缺失判定，不修改依赖卡片上显示的 id。
 */
const LEGACY_MOD_ALIASES: ReadonlyMap<string, string> = new Map([
  ['cofhlib', 'cofhcore'],
  ['malisiscore', 'malisisdoors'],
  ['tc4tweaks', 'tc4tweak'],
])

/**
 * Forgified Fabric API（Sinytra Connector 的 Fabric API 实现）的 mod id。
 *
 * 它的存在即代表 Connector 的 Fabric 环境：Connector 自身没有模组元数据，无法用
 * mod id 检测（见文件头说明）。旧版 FFAPI 的 mods.toml 也用过 `fabric-api` 拼法。
 */
const FFAPI_MOD_IDS: ReadonlySet<string> = new Set(['fabric_api', 'fabric-api'])

/**
 * Connector 运行时注册、但不是模组声明来源的虚拟 mod id。
 *
 * 依赖方（如 `continuity`）在自己的元数据里把 `connectormod` 声明为强制依赖，该 id
 * 由 Connector 的 `IModLocator` 在运行时注册；Connector jar 本身没有模组元数据，
 * 静态扫描里既没有它的 modId 也没有 provides，所以只能靠 jar 文件名识别「装了 Connector」。
 * 1.20.x 的 1.x 用 `connectormod`，新版用 `connector`。
 */
const CONNECTOR_VIRTUAL_IDS: ReadonlySet<string> = new Set(['connectormod', 'connector'])

/**
 * Connector Extras 是独立 jar，只在装了它时才提供这两个 id；不能因为装了 Connector
 * 本体就放行 Extras 依赖。
 */
const CONNECTOR_EXTRAS_VIRTUAL_IDS: ReadonlySet<string> = new Set([
  'connectorextras',
  'connector_extras',
])

/**
 * Connector 实例里 Fabric API 依赖在 FFAPI 侧的实际 id。
 *
 * - `fabric` 是 1.19.2 之前旧版 Fabric API 的 id，FFAPI 通过 `provides` 同时提供
 *   `fabric` / `fabric-api` 两个别名；
 * - 子模块在 FFAPI 的嵌套 jar 里保持上游连字符命名（`fabric-transfer-api-v1`），
 *   而 FML 侧注册的是下划线（`fabric_transfer_api_v1`）——依赖写哪一侧都要归一，
 *   只映射一个方向会漏判另一种写法。
 *
 * 只映射 `fabric` / `fabric-` / `fabric_` 前缀，且调用方只在 **FFAPI 自己提供的
 * id** 里比较，避免把别的模组当成已提供。
 */
function connectorAliases(depId: string): string[] {
  if (depId === 'fabric') return ['fabric_api', 'fabric-api']
  if (depId.startsWith('fabric-')) return [depId.replace(/-/g, '_')]
  if (depId.startsWith('fabric_')) return [depId.replace(/_/g, '-')]
  return []
}

/** 去掉 `.jar` / `.jar.disabled` / `.disabled` 后的文件名主干，转小写。 */
function fileStemLower(fileName: string): string {
  return fileName
    .replace(/\.disabled$/i, '')
    .replace(/\.jar$/i, '')
    .toLowerCase()
}

/**
 * 文件名是否是 Connector 本体：`Connector-1.0.0-beta.49+1.20.1.jar`、
 * `sinytra-connector-<ver>` 都算，`disconnected` / `connectorio-api` /
 * `connector-extras` 不算——`connector` 之后必须是结尾，或分隔符 + 版本号。
 */
function isConnectorFileName(stem: string): boolean {
  const rest = stem.startsWith('sinytra-') ? stem.slice('sinytra-'.length) : stem
  if (!rest.startsWith('connector')) return false
  const tail = rest.slice('connector'.length)
  if (tail === '') return true
  if (tail[0] !== '-' && tail[0] !== '_' && tail[0] !== '+') return false
  const after = tail.slice(1)
  return after.length > 0 && after.charCodeAt(0) >= 0x30 && after.charCodeAt(0) <= 0x39
}

/** 文件名是否是 Connector Extras：`ConnectorExtras-1.11.2+1.20.1.jar` 等连写/分隔写法。 */
function isConnectorExtrasFileName(stem: string): boolean {
  return (
    stem.startsWith('connectorextras') ||
    stem.startsWith('connector-extras') ||
    stem.startsWith('connector_extras')
  )
}

/**
 * 文件名兜底匹配：模组 jar 的元数据可能与依赖声明的名字不一致（老模组只有
 * `mcmod.info`、内嵌 mod 只有 jar 名可查，如 GTNH 的
 * `AdvancedSolarPanel-1.7.10-3.5.1.jar` 注册的 id 是
 * `AdvancedSolarPanel_1.7.10_Edition`），因此所有启用模组都参与文件名兜底，
 * 不只是没有 mod id 的匿名 jar。
 *
 * 只认**版本后缀**形态：`{dep}` 或 `{dep}-{version}` / `{dep}_{version}`，
 * 且 `{version}` 必须以数字开头（如 `flywheel-0.6.10`）。这是 CurseForge /
 * Modrinth 的命名约定（`<slug>-<version>.jar`）。
 *
 * 刻意不做的匹配（宁可漏报也不误报）：
 * - 子串包含：`create-addon-1.0` **不**提供 `create`；
 * - 纯后缀/中缀（`x-create`、`x-create-y`）：无法区分「别的模组」和「本模组」，
 *   判为满足会掩盖真实的缺失依赖。
 */
function fileNameMayProvide(stem: string, depIdLower: string): boolean {
  if (!stem || !depIdLower) return false
  if (stem === depIdLower) return true
  for (const sep of ['-', '_']) {
    const prefix = `${depIdLower}${sep}`
    if (stem.startsWith(prefix)) {
      // 余下部分必须以数字开头才算版本号；字母开头是模组名的一部分（如 create-addon）
      const rest = stem.slice(prefix.length)
      if (rest.length > 0 && rest.charCodeAt(0) >= 0x30 && rest.charCodeAt(0) <= 0x39) return true
    }
  }
  return false
}

/** 单个模组的依赖检测结果 */
export interface ModDependencyStatus {
  /** 缺失的强制依赖（按 modId 去重后，声明顺序保留） */
  missing: ModDependency[]
}

/**
 * 计算每个模组缺失的强制依赖。
 * @returns key = `mod.fileName`，value = 该模组的缺失项；**没有任何缺失的模组不会出现在返回的 Map 里**。
 */
export function computeMissingDependencies(
  mods: ModMetadata[],
  loader?: string,
  loaderVersion?: string,
  jvmArgs?: string,
): Map<string, ModDependency[]> {
  const loaderKey = loader?.trim().toLowerCase() ?? ''
  const connectorLoader = loaderKey === 'forge' || loaderKey === 'neoforge' || loaderKey === 'cleanroom'
  // ① 启用中的模组才有资格「提供」依赖（严格口径）
  const enabled = mods.filter((m) => m.active)

  /** 加载器和已启用模组提供的 id，含嵌套 Jar-in-Jar 子模块。 */
  const providedIds = new Set<string>()
  if (loaderBundlesMixinExtras(loaderKey, loaderVersion, jvmArgs)) {
    providedIds.add('mixinextras')
    if (loaderKey === 'fabric' || loaderKey === 'quilt') {
      providedIds.add('com_github_llamalad7_mixinextras')
    }
  }
  for (const m of enabled) {
    const id = m.modId?.trim().toLowerCase()
    if (id) providedIds.add(id)
    // 嵌套 Jar-in-Jar 子模块：容器 jar（如 fabric-api）额外提供了这些 id
    for (const p of m.providesIds ?? []) {
      const pid = p?.trim().toLowerCase()
      if (pid) providedIds.add(pid)
    }
  }

  /**
   * 所有启用模组的文件名主干：参与文件名兜底匹配。
   * 元数据的 mod id 与 jar 名不一致时（如 GTNH 的 AdvancedSolarPanel），
   * 只有文件名还留着依赖声明的 slug，因此不再只限无 mod id 的 jar。
   */
  const enabledStems = enabled.map((m) => fileStemLower(m.fileName))

  // FFAPI 只有在启用时才提供 Fabric 环境（禁用 = 不会加载）；且只有 Forge/NeoForge 实例会跑 Connector。
  // Cleanroom 是 Forge 兼容分支，Connector 在 1.20.1 也支持 Forge，故一并纳入。
  // 不能检测 Connector 自己的 mod id：它的 jar 没有模组元数据。
  const ffapiPresent =
    connectorLoader && enabled.some((m) => FFAPI_MOD_IDS.has(m.modId?.trim().toLowerCase() ?? ''))

  /** 模组是否通过 modId / providesIds 声明了指定 id 组中的任一 id。 */
  const declaresAny = (m: ModMetadata, ids: ReadonlySet<string>): boolean => {
    if (ids.has(m.modId?.trim().toLowerCase() ?? '')) return true
    return (m.providesIds ?? []).some((p) => ids.has(p?.trim().toLowerCase() ?? ''))
  }

  // Connector 本体没有 modId，只能从文件名或它别名的声明里识别；Extras 是独立 jar。
  const connectorPresent =
    connectorLoader &&
    enabled.some(
      (m) => declaresAny(m, CONNECTOR_VIRTUAL_IDS) || isConnectorFileName(fileStemLower(m.fileName)),
    )
  const connectorExtrasPresent =
    connectorLoader &&
    enabled.some(
      (m) =>
        declaresAny(m, CONNECTOR_EXTRAS_VIRTUAL_IDS) ||
        isConnectorExtrasFileName(fileStemLower(m.fileName)),
    )

  /**
   * FFAPI 实际提供的 id：只认 FFAPI 自己声明的 `provides`（`fabric` / `fabric-api`）
   * 及其嵌套子模块。归一后的别名必须落在这一集合里，不能拿「任意模组提供的下划线
   * id」当已满足——否则一个无关的 `fabric-xxx` 依赖会被别的模组的 `fabric_xxx` 掩盖。
   */
  const ffapiIds = new Set<string>()
  if (ffapiPresent) {
    for (const m of enabled) {
      const id = m.modId?.trim().toLowerCase()
      if (!id || !FFAPI_MOD_IDS.has(id)) continue
      ffapiIds.add('fabric_api')
      ffapiIds.add('fabric-api')
      for (const p of m.providesIds ?? []) {
        const pid = p?.trim().toLowerCase()
        if (pid) ffapiIds.add(pid)
      }
    }
  }

  /** 某个（已小写归一化的）id 是否已被启用模组或平台提供。 */
  const isProvidedId = (id: string): boolean => {
    if (PLATFORM_PROVIDED_IDS.has(id)) return true
    if (providedIds.has(id)) return true
    // Connector 的虚拟 id 由它的 locator 在运行时注册，静态扫描看不到，只在 Forge/NeoForge 实例放行。
    if (connectorPresent && CONNECTOR_VIRTUAL_IDS.has(id)) return true
    // Extras 是独立 jar：只装 Connector 本体时，Extras 依赖仍应报缺失。
    if (connectorExtrasPresent && CONNECTOR_EXTRAS_VIRTUAL_IDS.has(id)) return true
    // FFAPI 实例：Fabric API 依赖按 FFAPI 的另一种命名再匹配一次，且只认 FFAPI 自己提供的 id。
    if (ffapiPresent && connectorAliases(id).some((alias) => ffapiIds.has(alias))) return true
    return enabledStems.some((stem) => fileNameMayProvide(stem, id))
  }

  const isSatisfied = (depId: string): boolean => {
    const raw = depId.trim()
    if (!raw) return true // 空 id 视为无效声明，不报（后端已过滤，防御性保留）
    // GTNH 的 FML 元数据会把多个前置写成 `a|b|c`，任一段存在即可启动。
    // 局限：这是宽松兼容规则，复合声明中其余段的真实缺失会被一并放行。
    if (raw.includes('|')) {
      return raw
        .split('|')
        .map((part) => part.trim())
        .filter(Boolean)
        .some(isSatisfied)
    }
    const id = raw.toLowerCase()
    if (isProvidedId(id)) return true
    // 历史别名：`cofhlib` 等旧前置名对应到实际提供方的 mod id。
    const alias = LEGACY_MOD_ALIASES.get(id)
    return alias !== undefined && isProvidedId(alias)
  }

  const result = new Map<string, ModDependency[]>()
  for (const m of mods) {
    // ② 禁用中的模组不参与加载 → 不给它挂警告（噪音）
    if (!m.active) continue
    const deps = m.dependencies ?? []
    if (deps.length === 0) continue

    const missing: ModDependency[] = []
    const seen = new Set<string>()
    for (const dep of deps) {
      const key = dep.modId?.trim().toLowerCase()
      if (!key || seen.has(key)) continue
      if (isSatisfied(dep.modId)) continue
      seen.add(key)
      missing.push(dep)
    }
    if (missing.length > 0) result.set(m.fileName, missing)
  }
  return result
}

/** 把缺失依赖列表渲染成一行提示文本（Tooltip / 汇总用）。 */
export function formatMissingDependency(dep: ModDependency): string {
  const range = formatVersionConstraint(dep.versionRange ?? '')
  return range ? `${dep.modId} ${range}` : dep.modId
}

/**
 * 把版本区间转成可读文本（issue #373）。
 *
 * 原样拼 `epicfight ([20.13, ))` 会被读成「名字的一部分」。这里只翻译单区间：
 * 下界/上界/精确值 → `≥ x` / `≤ x` / `= x`；`[0,)` 是这些 addon 常见的
 * 「无实际约束」写法，直接不显示。复合表达式（`>=1.0 || <2.0`）原样返回，
 * 猜不准就不猜，避免丢掉真实版本约束。
 */
function formatVersionConstraint(raw: string): string {
  const range = raw.trim()
  if (!range || range === '*') return ''
  const parsed = parseVersionInterval(range)
  if (!parsed) return range
  const { lower, upper, lowerInclusive, upperInclusive } = parsed
  if (!lower && !upper) return ''
  if (lower && lower === upper) {
    // 相等端点只有两端都闭才是精确版本；`(1.0,1.0)` 是空区间，原样保留
    return lowerInclusive && upperInclusive ? `= ${lower}` : range
  }
  // 闭区间 0 起步 = 不限制版本；开区间 `(0,)` 仍是真实约束
  if (/^0+(\.0+)*$/.test(lower) && !upper && lowerInclusive) return ''
  if (lower && !upper) return `${lowerInclusive ? '≥' : '>'} ${lower}`
  if (!lower && upper) return `${upperInclusive ? '≤' : '<'} ${upper}`
  return `${lowerInclusive ? '≥' : '>'} ${lower}, ${upperInclusive ? '≤' : '<'} ${upper}`
}

/** 解析 `[1.0,)` / `(,1.20.1]` / `[1.0]` 这类单区间；不合语法返回 null。 */
function parseVersionInterval(
  range: string,
): { lower: string; upper: string; lowerInclusive: boolean; upperInclusive: boolean } | null {
  const open = range[0]
  const close = range[range.length - 1]
  if ((open !== '[' && open !== '(') || (close !== ']' && close !== ')')) return null
  const parts = range.slice(1, -1).split(',')
  if (parts.length > 2) return null
  const lower = parts[0]?.trim() ?? ''
  const upper = (parts[1] ?? '').trim()
  // 单值 `[1.0]` 才是精确约束；`(1.0)` 之类按异形表达式处理
  if (parts.length === 1 && !(lower && open === '[' && close === ']')) return null
  return {
    lower,
    upper: parts.length === 1 ? lower : upper,
    lowerInclusive: open === '[',
    upperInclusive: close === ']',
  }
}
