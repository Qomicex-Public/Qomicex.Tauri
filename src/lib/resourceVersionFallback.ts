// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

export interface LoaderVersionLike {
  loaders?: readonly string[]
}

export interface VersionChoiceInfo {
  /** 版本声明的加载器（展示用，保留原大小写，多加载器以 / 连接；空串 = 未标注） */
  loaderLabel: string
  /** 与实例加载器不同 */
  isOtherLoader: boolean
  /** 经信雅互联（Sinytra Connector）转译的 Fabric 版本 */
  translated: boolean
}

export function normalizeLoader(loader?: string | null): string {
  return (loader ?? '').trim().toLowerCase()
}

/** 缓存 key：原生加载器查询与全量回退查询（loader 为空）天然不同键。 */
export function versionCacheKey(
  resourceId: string,
  gameVersion: string,
  loader?: string | null,
): string {
  return `${resourceId}|${gameVersion}|${normalizeLoader(loader)}`
}

/** 依赖查询使用的实际加载器：实例加载器优先，其次支持的兼容加载器，再 Connector fabric，最后首个声明。 */
export function versionLoaderUsed(
  versionLoaders: readonly string[] | undefined,
  instanceLoader: string,
  connector = false,
  supported: readonly string[] = [],
): string {
  const inst = normalizeLoader(instanceLoader)
  const list = (versionLoaders ?? []).map(normalizeLoader).filter(Boolean)
  if (inst && list.includes(inst)) return inst
  for (const loader of supported) {
    const norm = normalizeLoader(loader)
    if (norm && norm !== inst && list.includes(norm)) return norm
  }
  if (connector && inst !== 'fabric' && list.includes('fabric')) return 'fabric'
  return list[0] ?? inst
}

/**
 * 从全量版本里挑出可回退的候选（仅在原生 loader 查询为空时调用）。
 *
 * - 声明了实例 loader 的版本排除（原生已为空，防御性去重）；
 * - 实例支持列表里的兼容加载器版本保留（Quilt→Fabric、Cleanroom→Forge 等）；
 * - Fabric 版本只有实例支持 Fabric 或存在信雅互联（Connector）且实例本身不是 Fabric 时才允许回退；
 * - 无 loader 声明的版本（如 CurseForge 未标注）保留，交由 UI 标注。
 */
export function pickFallbackVersions<T extends LoaderVersionLike>(
  allVersions: readonly T[],
  instanceLoader: string,
  connector = false,
  supported: readonly string[] = [],
): T[] {
  const inst = normalizeLoader(instanceLoader)
  const allowed = new Set<string>()
  for (const loader of supported) {
    const norm = normalizeLoader(loader)
    if (norm) allowed.add(norm)
  }
  if (connector && inst !== 'fabric') allowed.add('fabric')
  return allVersions.filter((v) => {
    const loaders = (v.loaders ?? []).map(normalizeLoader).filter(Boolean)
    if (inst && loaders.includes(inst)) return false
    if (loaders.includes('fabric') && !allowed.has('fabric')) return false
    return true
  })
}

export function describeVersionChoice(
  versionLoaders: readonly string[] | undefined,
  instanceLoader: string,
  connector: boolean,
  supported: readonly string[] = [],
): VersionChoiceInfo {
  const raw = (versionLoaders ?? []).map((l) => l.trim()).filter(Boolean)
  const norm = raw.map((l) => l.toLowerCase())
  const inst = normalizeLoader(instanceLoader)
  const seen = new Set<string>()
  const deduped = raw.filter((l) => {
    const key = l.toLowerCase()
    if (seen.has(key)) return false
    seen.add(key)
    return true
  })
  const translated =
    connector && inst !== 'fabric' && norm.includes('fabric') && !norm.includes(inst)
  const compatibleViaSupported =
    !translated &&
    supported.some((l) => {
      const s = normalizeLoader(l)
      return s !== inst && norm.includes(s)
    })
  const isOtherLoader = norm.length > 0 && !!inst && !norm.includes(inst) && !compatibleViaSupported
  return {
    loaderLabel: deduped.join(' / '),
    isOtherLoader,
    translated,
  }
}
