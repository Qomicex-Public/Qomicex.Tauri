// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 实例的模组加载器兼容口径（对齐 HMCL ModManager.updateSupportedLoaders）。
 *
 * 返回「可接受的加载器」有序列表：实例自身 loader 在前，随后是兼容回退
 * （Cleanroom→Forge、Legacy Fabric→Fabric、Quilt→Fabric、NeoForge 1.20.1→Forge、
 * Fabric+Kilt→Forge/NeoForge），最后是按启用模组判定的 Connector→Fabric。
 *
 * 不 import `src/types`：保持与 `resourceVersionFallback.ts` / `favoriteFolderInstallPlan.ts`
 * 同样的自包含约束，回归脚本可直接编译。
 */

export interface LoaderModLike {
  fileName?: string
  modId?: string
  providesIds?: readonly string[]
  active?: boolean
}

/** 启用中的模组列表（禁用模组不参与任何兼容判定）。 */
export function enabledMods<T extends LoaderModLike>(mods: readonly T[]): T[] {
  return mods.filter((m) => m.active !== false)
}

function fileStemLower(fileName: string): string {
  return fileName
    .trim()
    .toLowerCase()
    .replace(/\.disabled$/i, '')
    .replace(/\.jar$/i, '')
}

function isConnectorStem(stem: string): boolean {
  const rest = stem.startsWith('sinytra-') ? stem.slice('sinytra-'.length) : stem
  if (!rest.startsWith('connector')) return false
  const tail = rest.slice('connector'.length)
  if (tail === '') return true
  if (tail[0] !== '-' && tail[0] !== '_' && tail[0] !== '+') return false
  const after = tail.slice(1)
  return after.length > 0 && after.charCodeAt(0) >= 0x30 && after.charCodeAt(0) <= 0x39
}

/** 模组是否声明了给定 mod id 组之一（modId 或 providesIds）。 */
function declaresAny(mod: LoaderModLike, ids: ReadonlySet<string>): boolean {
  const own = mod.modId?.trim().toLowerCase() ?? ''
  if (ids.has(own)) return true
  return (mod.providesIds ?? []).some((id) => ids.has(id?.trim().toLowerCase() ?? ''))
}

const CONNECTOR_IDS: ReadonlySet<string> = new Set(['connectormod', 'connector'])

/** 实例是否启用信雅互联（Sinytra Connector）。 */
export function hasConnector(mods: readonly LoaderModLike[]): boolean {
  return enabledMods(mods).some(
    (m) => declaresAny(m, CONNECTOR_IDS) || isConnectorStem(fileStemLower(m.fileName ?? '')),
  )
}

/** 实例是否启用 Kilt（让 Fabric 实例加载 Forge/NeoForge 模组）。 */
export function hasKilt(mods: readonly LoaderModLike[]): boolean {
  return enabledMods(mods).some(
    (m) => declaresAny(m, new Set(['kilt'])) || fileStemLower(m.fileName ?? '').startsWith('kilt'),
  )
}

/**
 * 实例可接受的模组加载器（有序，首项为实例自身 loader）。
 *
 * @param instanceLoader 实例 loader（任意大小写）
 * @param gameVersion 实例 MC 版本（NeoForge 1.20.1 兼容 Forge）
 * @param mods 实例模组元数据（含禁用项，函数内部自行过滤）
 */
export function supportedModLoaders(
  instanceLoader: string | null | undefined,
  gameVersion: string | null | undefined,
  mods: readonly LoaderModLike[] = [],
): string[] {
  const loader = (instanceLoader ?? '').trim().toLowerCase().replace(/[\s_-]+/g, '')
  if (!loader) return []
  const out: string[] = []
  const add = (l: string) => {
    if (l && !out.includes(l)) out.push(l)
  }
  add(loader)
  const version = (gameVersion ?? '').trim()
  if (loader === 'cleanroom') add('forge')
  if (loader === 'legacyfabric') add('fabric')
  if (loader === 'quilt') add('fabric')
  if (loader === 'neoforge' && version === '1.20.1') add('forge')
  if (loader === 'fabric' && hasKilt(mods)) {
    add('forge')
    add('neoforge')
  }
  if ((loader === 'forge' || loader === 'neoforge' || loader === 'cleanroom') && hasConnector(mods)) {
    add('fabric')
  }
  return out
}

/** 版本声明的 loaders 是否与实例可接受加载器有交集（空声明视为通用）。 */
export function versionMatchesLoaders(
  versionLoaders: readonly string[] | undefined,
  supported: readonly string[],
): boolean {
  const list = (versionLoaders ?? []).map((l) => l.trim().toLowerCase()).filter(Boolean)
  if (list.length === 0) return true
  if (supported.length === 0) return true
  return list.some((l) => supported.includes(l))
}
