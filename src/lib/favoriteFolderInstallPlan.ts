// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 收藏夹批量安装的**安装计划**（issue #223）。
 *
 * 把「一个收藏夹的全部 mod 成员 + 它们的依赖」压成一次下载任务。抽成纯函数是为了让
 * 三条契约能被回归测试直接断言，而不是埋在对话框的 useCallback 里：
 *
 * 1. **已安装的条目既不重下也不删除**（与 ADR-112 / issue #249 同一口径）。
 * 2. **根资源优先于依赖**：一个项目既是收藏夹成员又是别人的依赖时，按根资源处理。
 * 3. **只做新增**：`deletions` 恒为空，批量安装绝不清除用户已有文件。
 *
 * # 非 mod 内容与 Connector 转译（issue #447）
 *
 * 光影 / 资源包 / 数据包现在也参与安装，按收藏时的 category 映射到实例目录
 * （`mods` / `shaderpacks` / `resourcepacks` / `datapacks`）；同目录已有同名文件时
 * 只标记 `skippedExisting`，绝不覆盖。整合包 / 存档等没有一键安装路径的类型仍记为
 * `notMod`。
 *
 * Fabric 版本经信雅互联（Sinytra Connector）加载时由 `translated` 标记，确认 UI 必须
 * 明确提示；是否允许回退由 `detectConnectorEnvironment` 判定，回退本身只发生在
 * 解析层（见 `favoriteFolderInstall.ts`）。
 *
 * # 为什么身份是「来源 + 项目 ID」而不是文件名
 *
 * 本地落盘名经命名模板（`[{cn}]{name}-{version}`，ENH-10）重写，与上游原名分属两个
 * 命名域，字符串比较恒不相等 —— 那正是 issue #249 的根因。因此「是否已安装」只用
 * 远程身份（`modrinth:abc` / `curseforge:12345`）判定。
 *
 * # 为什么这里不做文件名去重
 *
 * 本模块输出的 `fileName` 是**上游原名**，原样透传。真正的落盘名由批任务的命名阶段
 * 按模板生成，去重也必须在那个命名域里做（见 `quickInstallViaDownloadCenterForFolder`
 * 的 `existingFileNames` 参数）。若在此处给上游名追加序号，批任务反推版本号的正则
 * `^.*-(\d[\w.+]*)$` 会把序号当成版本号，生成 `xxx-2.jar` 这类错误文件名。
 *
 * # 为什么不 import `src/types`
 *
 * 与 `dependencyInstallPlan.ts` 同理：引入 `src/types` 会把整个类型模块拉进编译程序，
 * tsc 推断出的 rootDir 由 `src/lib` 上移成 `src`，产物落成 `lib/xxx.js`，与回归脚本
 * 约定的平铺产物不一致。结构化类型让调用方照常传真实类型，无需断言。
 */

/** 规划器只依赖根资源的这几个字段。 */
export interface FavoriteRootLike {
  /** 平台（modrinth / curseforge） */
  source: string
  /** 平台内项目 id */
  id: string
  /** 展示名 */
  title: string
  /** 收藏时记录的分类（`mod` / `shader` / `resourcepack` / `datapack` 可安装） */
  category: string
  /** 平台 slug —— 用于识别收藏夹里的信雅互联本体 */
  slug?: string
}

/** 已解析出的可下载版本；`null` 表示没有兼容版本。 */
export interface FavoriteVersionLike {
  /** 上游原始文件名 —— ⚠️ 与本地落盘名不同域，不可用于文件比较 */
  fileName: string
  /** 上游下载 URL；空串表示无可下载文件 */
  url: string
  /** 展示用版本号 */
  versionName?: string
}

/** 依赖条目（后端 `/resources/{id}/dependencies` 的解析结果）。 */
export interface FavoriteDepLike {
  /** 远程项目 id，已安装判定用它 */
  projectId: string
  /** 依赖所属平台 */
  source: string
  downloadUrl: string
  fileName: string
  category: string
  name: string
}

/** 一个根资源的解析结果。 */
export interface FavoriteRootResolution {
  root: FavoriteRootLike
  /** 选中的版本；`null` = 没有兼容版本 */
  version: FavoriteVersionLike | null
  /** 该版本的依赖闭包（解析失败时传空数组） */
  deps: readonly FavoriteDepLike[]
  /**
   * 版本查询本身失败（网络 / 上游故障），而非「确实没有兼容版本」。
   *
   * 与 `version: null` 组合使用：`lookupFailed` 为 true 时表示「查不到」，
   * 为 false 时才是「确实没有」。
   */
  lookupFailed?: boolean
  /** 依赖查询失败（本体可装，但前置未解析出来） */
  depsLookupFailed?: boolean
  /** 实际用于版本 / 依赖查询的 loader；空串 = 不按 loader 过滤 */
  loaderUsed?: string
  /** 是否通过信雅互联（Sinytra Connector）回退到 Fabric 版本 */
  translated?: boolean
}

/** 需要下载的文件（对应批任务的下载项）。 */
export interface FavoriteInstallItem {
  url: string
  /** 上游原名，落盘前由批任务按命名模板重写 */
  fileName: string
  /** 实例内的目标目录名（`mods` / `shaderpacks` / `resourcepacks` / `datapacks`） */
  category: string
  name: string
  /** 来源，用于按来源区分身份 */
  source: string
  /** 远程项目 id */
  projectId: string
  /** 是否为收藏夹根资源（false = 依赖） */
  isRoot: boolean
  /** 实际用于查询该资源版本的 loader；空串 = 不按 loader 过滤 */
  loaderUsed: string
  /** 是否经信雅互联转译的 Fabric 版本（安装前必须由用户确认） */
  translated: boolean
  /** 目标目录已有同名文件：安装时跳过，不覆盖 */
  skippedExisting?: boolean
}

/** 跳过原因。 */
export type FavoriteSkipReason =
  /** 实例里已安装（按远程身份），不重下不替换 */
  | 'installed'
  /** 没有兼容当前实例的版本 */
  | 'noCompatibleVersion'
  /** 版本存在但没有下载 URL */
  | 'missingUrl'
  /** 来源不在支持范围（仅 modrinth / curseforge） */
  | 'unsupportedSource'
  /** 收藏条目的类型没有一键安装路径（整合包 / 存档等） */
  | 'notMod'
  /** 同一来源下重复（根资源优先，共享依赖保留首次出现） */
  | 'duplicate'
  /**
   * 查询版本失败（网络 / 上游故障）。
   *
   * 必须与 `noCompatibleVersion` 区分：前者是「暂时查不到」，后者是「确实没有」。
   * 混在一起时，整批查询失败会被报成「收藏夹里没有可安装的模组」，
   * 用户据此以为收藏夹是空的。
   */
  | 'lookupFailed'

/** 被跳过的条目。 */
export interface FavoriteInstallSkip {
  source: string
  /** 远程项目 id；非 mod / 不支持的来源可能没有可靠 id */
  projectId: string
  title: string
  reason: FavoriteSkipReason
}

export interface FavoriteFolderInstallPlan {
  /** 本次要下载的文件（根资源在前，依赖在后） */
  downloads: FavoriteInstallItem[]
  /** 跳过的条目及原因 —— 必须在 UI 上展示，避免静默缺失 */
  skipped: FavoriteInstallSkip[]
  /**
   * 恒为空。
   *
   * 保留这个字段是为了把「已安装的条目不得进入删除名单」写成**可断言的契约**
   * （见 `scripts/test-favorite-folder-install-plan.mjs`）。批量安装只做新增，
   * 绝不清除用户已有文件。
   */
  deletions: { fileName: string; category: string }[]
}

/** 支持批量安装的来源。 */
const SUPPORTED_SOURCES = new Set(['modrinth', 'curseforge'])

/**
 * 该来源是否支持批量安装。
 *
 * 导出给解析层用：不支持的来源与「非 mod 成员」都不必发远程版本查询，
 * 它们最终都会被规划器记为 unsupportedSource / notMod。
 */
export function isSupportedFavoriteSource(source: string): boolean {
  return SUPPORTED_SOURCES.has(source.toLowerCase())
}

/** 远程身份键（`source:id`，来源小写）。 */
export function favoriteInstallKey(source: string, projectId: string): string {
  return `${source.toLowerCase()}:${projectId}`
}

/** 一键安装支持的目标目录。 */
export type FavoriteInstallCategory = 'mods' | 'shaderpacks' | 'resourcepacks' | 'datapacks'

/**
 * 收藏分类 → 实例目录名。
 *
 * 收藏分类来自资源中心的 URL 参数（`mod` / `shader` / `resourcepack` / `datapack`），
 * 后端下载接口按目录名分流并接受单复数别名；这里统一成目录名，供计划与
 * `getInstalledFileNames` 共用。无法安装的类型返回 `null`。
 */
export function favoriteInstallCategory(category: string): FavoriteInstallCategory | null {
  switch (category.trim().toLowerCase().replace(/[\s_-]+/g, '')) {
    case 'mod':
    case 'mods':
      return 'mods'
    case 'shader':
    case 'shaders':
    case 'shaderpack':
    case 'shaderpacks':
      return 'shaderpacks'
    case 'resourcepack':
    case 'resourcepacks':
      return 'resourcepacks'
    case 'datapack':
    case 'datapacks':
      return 'datapacks'
    default:
      return null
  }
}

/** 参与 Connector 判定的模组元数据（结构化，避免把 `src/types` 拉进编译程序）。 */
export interface ConnectorModLike {
  fileName?: string
  modId?: string
  providesIds?: readonly string[]
}

/** 参与 Connector 判定的收藏条目。 */
export interface ConnectorFavoriteLike {
  slug?: string
  title?: string
}

/** Connector 运行时注册的虚拟 mod id（1.20.x 与新版各一个）。 */
const CONNECTOR_MOD_IDS: ReadonlySet<string> = new Set(['connectormod', 'connector'])

/**
 * 名称是否是 Connector 本体。
 *
 * 与 `modDependencies.ts` 同一口径：`Connector-1.0.0-beta.49+1.20.1.jar`、
 * `sinytra-connector`、标题 `Sinytra Connector` 都算；`disconnected` /
 * `connectorio-api` / `connector-extras` 不算 —— `connector` 之后必须是结尾，
 * 或分隔符 + 版本号。Connector 的 jar 没有模组元数据，只能靠名字识别。
 */
function isConnectorName(name: string): boolean {
  const stem = name
    .trim()
    .toLowerCase()
    .replace(/\.disabled$/i, '')
    .replace(/\.jar$/i, '')
    .replace(/[\s_]+/g, '-')
  const rest = stem.startsWith('sinytra-') ? stem.slice('sinytra-'.length) : stem
  if (!rest.startsWith('connector')) return false
  const tail = rest.slice('connector'.length)
  if (tail === '') return true
  if (tail[0] !== '-' && tail[0] !== '+') return false
  const after = tail.slice(1)
  return after.length > 0 && after.charCodeAt(0) >= 0x30 && after.charCodeAt(0) <= 0x39
}

/**
 * 实例或收藏夹里是否存在信雅互联（Sinytra Connector）。
 *
 * 两边都看：实例侧扫已装模组的 `modId` / `providesIds` / 文件名；收藏夹侧看
 * slug / 标题（收藏夹里正装着 Connector 本体的场景）。任一命中即允许 Fabric 回退。
 */
export function detectConnectorEnvironment(
  mods: readonly ConnectorModLike[],
  favorites: readonly ConnectorFavoriteLike[] = [],
): boolean {
  const fromInstance = mods.some(
    (m) =>
      isConnectorName(m.fileName ?? '') ||
      CONNECTOR_MOD_IDS.has(m.modId?.trim().toLowerCase() ?? '') ||
      (m.providesIds ?? []).some((id) => CONNECTOR_MOD_IDS.has(id?.trim().toLowerCase() ?? '')),
  )
  if (fromInstance) return true
  return favorites.some((f) => isConnectorName(f.slug ?? '') || isConnectorName(f.title ?? ''))
}

/** 版本来源选择结果。 */
export interface FavoriteVersionSource<T> {
  versions: readonly T[]
  loaderUsed: string
  translated: boolean
}

/**
 * 原生 loader 优先，其次才是 Connector 的 Fabric 回退（issue #447）。
 *
 * 只有实例/收藏夹识别到 Connector、且原生查询为空时才用 Fabric 版本；原生与 Fabric
 * 都有时选原生。返回 `null` = 确实没有兼容版本。
 */
export function chooseFavoriteVersionSource<T>(
  nativeVersions: readonly T[],
  fabricVersions: readonly T[],
  connector: boolean,
  nativeLoader: string,
): FavoriteVersionSource<T> | null {
  if (nativeVersions.length > 0) {
    return { versions: nativeVersions, loaderUsed: nativeLoader, translated: false }
  }
  if (connector && nativeLoader.toLowerCase() !== 'fabric' && fabricVersions.length > 0) {
    return { versions: fabricVersions, loaderUsed: 'fabric', translated: true }
  }
  return null
}

/**
 * 生成收藏夹批量安装计划。
 *
 * @param resolutions 每个收藏成员的解析结果（未解析到的传 `version: null`）
 * @param installedKeys 实例已安装的远程身份键（`favoriteInstallKey` 构造）
 * @param existingByCategory 各目标目录已有的文件名，用于「同名不覆盖」判定
 */
export function planFavoriteFolderInstall(
  resolutions: readonly FavoriteRootResolution[],
  installedKeys: ReadonlySet<string>,
  existingByCategory?: ReadonlyMap<string, ReadonlySet<string>>,
): FavoriteFolderInstallPlan {
  const downloads: FavoriteInstallItem[] = []
  const skipped: FavoriteInstallSkip[] = []
  /** 已决定「下载」或「跳过」的身份，用于去重（根资源优先，故先跑根）。 */
  const claimed = new Set<string>()
  /** 根资源被采纳的来源:id —— 只有它们才带依赖进来。 */
  const acceptedRoots = new Set<string>()

  const skip = (source: string, projectId: string, title: string, reason: FavoriteSkipReason) => {
    skipped.push({ source, projectId, title, reason })
  }

  // ── 第一遍：根资源 ──────────────────────────────────────────────
  // 先跑根资源再跑依赖，保证「既是成员又是依赖」的项目按根资源处理。
  for (const { root, version, lookupFailed, loaderUsed, translated } of resolutions) {
    const category = favoriteInstallCategory(root.category)
    if (!category) {
      skip(root.source, root.id, root.title, 'notMod')
      continue
    }
    if (!SUPPORTED_SOURCES.has(root.source.toLowerCase())) {
      skip(root.source, root.id, root.title, 'unsupportedSource')
      continue
    }

    const key = favoriteInstallKey(root.source, root.id)
    // 同一来源 id 出现在多条解析结果时去重（收藏本身按 source|id|category 唯一，
    // 这里是防御性的：调用方传入重复条目也不会重复下载）。
    if (claimed.has(key)) {
      skip(root.source, root.id, root.title, 'duplicate')
      continue
    }
    // 已安装：不重下、不替换、不删除（ADR-112）。
    if (installedKeys.has(key)) {
      claimed.add(key)
      skip(root.source, root.id, root.title, 'installed')
      continue
    }
    if (!version) {
      claimed.add(key)
      // 「查不到」与「确实没有」必须分开报：整批查询失败时若报成
      // noCompatibleVersion，用户会以为收藏夹里没有可装的东西。
      skip(root.source, root.id, root.title, lookupFailed ? 'lookupFailed' : 'noCompatibleVersion')
      continue
    }
    if (!version.url) {
      claimed.add(key)
      skip(root.source, root.id, root.title, 'missingUrl')
      continue
    }

    claimed.add(key)
    acceptedRoots.add(key)
    downloads.push({
      url: version.url,
      fileName: version.fileName,
      category,
      name: root.title,
      source: root.source,
      projectId: root.id,
      isRoot: true,
      loaderUsed: loaderUsed ?? '',
      translated: !!translated,
      // 模组的「已安装」用远程身份判定；非 mod 没有可靠远程 id，只能按同名文件跳过。
      ...(category !== 'mods' && existingByCategory?.get(category)?.has(version.fileName)
        ? { skippedExisting: true }
        : {}),
    })
  }

  // ── 第二遍：依赖 ────────────────────────────────────────────────
  for (const { root, deps, depsLookupFailed, loaderUsed, translated } of resolutions) {
    // 根资源自身没被采纳（非 mod / 不支持来源 / 无版本 / 已安装）时，它的依赖也不带进来：
    // 用户要装的是这个 mod，mod 都装不了就没有理由装它的前置。
    if (!acceptedRoots.has(favoriteInstallKey(root.source, root.id))) continue

    // 依赖查询失败：本体照装，但必须让用户知道前置没解析出来，
    // 否则他会以为装完就能用，实际启动时才缺前置。
    if (depsLookupFailed) {
      skip(root.source, root.id, root.title, 'lookupFailed')
    }

    for (const dep of deps) {
      if (!SUPPORTED_SOURCES.has(dep.source.toLowerCase())) {
        skip(dep.source, dep.projectId, dep.name, 'unsupportedSource')
        continue
      }
      const key = favoriteInstallKey(dep.source, dep.projectId)
      // 共享依赖只下一次（保留第一次出现的版本），根资源优先。
      if (claimed.has(key)) {
        skip(dep.source, dep.projectId, dep.name, 'duplicate')
        continue
      }
      if (installedKeys.has(key)) {
        claimed.add(key)
        skip(dep.source, dep.projectId, dep.name, 'installed')
        continue
      }
      if (!dep.downloadUrl) {
        claimed.add(key)
        skip(dep.source, dep.projectId, dep.name, 'missingUrl')
        continue
      }

      claimed.add(key)
      downloads.push({
        url: dep.downloadUrl,
        fileName: dep.fileName,
        category: favoriteInstallCategory(dep.category) ?? 'mods',
        name: dep.name,
        source: dep.source,
        projectId: dep.projectId,
        isRoot: false,
        // 依赖跟随根资源的实际 loader：转译进来的根资源，其 Fabric 前置也按 fabric 解析。
        loaderUsed: loaderUsed ?? '',
        translated: !!translated,
      })
    }
  }

  return { downloads, skipped, deletions: [] }
}

/** 从跳过列表里统计某类原因的数量（UI 分组展示用）。 */
export function countSkipped(plan: FavoriteFolderInstallPlan, reason: FavoriteSkipReason): number {
  return plan.skipped.filter((s) => s.reason === reason).length
}

/** 因目标目录已有同名文件而跳过的条目数（UI 分组展示用）。 */
export function countSkippedExisting(plan: FavoriteFolderInstallPlan): number {
  return plan.downloads.filter((d) => d.skippedExisting).length
}
