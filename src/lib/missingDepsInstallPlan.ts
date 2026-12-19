// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 缺失依赖一键补充的纯逻辑（issue #582）：候选收集/去重、slug 解析候选、
 * 状态推导与批量安装清单。
 *
 * 不 import `src/types`：与 `dependencyInstallPlan.ts` 相同，避免把整个类型模块拉进
 * tsc 编译程序导致 rootDir 上移，回归脚本 `scripts/test-missing-deps-install-plan.mjs`
 * 才能直接编译真实源码做断言。
 */

export interface MissingDependencyLike {
  modId: string
  versionRange?: string
}

/** 去重后的一个缺失依赖（按 modId，大小写不敏感）。 */
export interface MissingDepCandidate {
  modId: string
  versionRanges: string[]
}

/**
 * 汇总所有模组的缺失依赖并按 modId 去重。
 * `modId` 保留首次出现的拼写；`versionRanges` 保留不同区间（仅展示，不参与筛选）。
 */
export function collectMissingDepCandidates(
  missingByMod: Iterable<readonly MissingDependencyLike[]>,
): MissingDepCandidate[] {
  const byKey = new Map<string, MissingDepCandidate>()
  for (const deps of missingByMod) {
    for (const dep of deps) {
      const modId = dep?.modId?.trim() ?? ''
      const key = modId.toLowerCase()
      if (!key) continue
      let entry = byKey.get(key)
      if (!entry) {
        entry = { modId, versionRanges: [] }
        byKey.set(key, entry)
      }
      const range = dep.versionRange?.trim() ?? ''
      if (range && !entry.versionRanges.includes(range)) entry.versionRanges.push(range)
    }
  }
  return [...byKey.values()]
}

/**
 * 依赖 modId 的 slug 候选：平台 slug 用连字符，mod id 常见下划线写法
 * （`epicfight_awaken` → `epicfight-awaken`），先原样、再连字符版本。
 */
export function missingDepSlugCandidates(modId: string): string[] {
  const raw = modId.trim()
  if (!raw) return []
  if (!raw.includes('_')) return [raw]
  const hyphen = raw.replace(/_/g, '-')
  return hyphen === raw ? [raw] : [raw, hyphen]
}

/** 本地 modId / providesIds 只用 trim + 小写比较：my_mod 与 my-mod 是两个不同依赖。 */
export function normalizeLocalModId(id: string | null | undefined): string {
  return (id ?? '').trim().toLowerCase()
}

/** 归一化资源标识：小写、下划线/空白/符号转连字符并合并。 */
export function normalizeProjectName(value: string): string {
  return value
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
}

/**
 * 搜索结果是否确实对应缺失的 mod id。
 *
 * 模糊搜索可能返回无关首项（如 `wom` → `wom-plus`）；只接受 slug/标题与
 * modId、slug 候选或搜索关键词（mcmod 英文名）归一后完全一致的候选。
 */
export function projectMatchesModId(
  project: { slug?: string; name?: string },
  modId: string,
  keyword?: string,
): boolean {
  const accepted = new Set<string>()
  for (const value of [modId, ...missingDepSlugCandidates(modId), keyword ?? '']) {
    const norm = normalizeProjectName(value)
    if (norm) accepted.add(norm)
  }
  for (const value of [project.slug ?? '', project.name ?? '']) {
    const norm = normalizeProjectName(value)
    if (norm && accepted.has(norm)) return true
  }
  return false
}

export interface MissingDepProject {
  id: string
  source: string
  name: string
  slug?: string
}

export interface MissingDepVersion {
  id: string
  versionNumber: string
  url: string
  fileName: string
}

/** 单个缺失依赖的解析结果（可由多次远程请求组合）。 */
export interface MissingDepResolution {
  modId: string
  versionRanges?: readonly string[]
  /** `null` = 所有来源/slug 均未命中，或请求失败 */
  project: MissingDepProject | null
  /** `null` = 资源命中但没有兼容版本（或版本缺少可下载文件） */
  version: MissingDepVersion | null
  /** 已安装时该资源的本地版本号（仅展示；来自实例 metadata） */
  installedVersion?: string
  /** 已按本地 modId 或远程项目 id 判定为已安装（仅启用中的模组） */
  installed?: boolean
  /** 提供方存在但被禁用：实例页仍判为缺失，不能算已安装 */
  disabled?: boolean
  /** 版本查询或已安装模组查询失败：保留项目身份但状态显示为查询失败 */
  lookupFailed?: boolean
}

/** 待安装 / 已安装 / 已禁用 / 资源已解析但无可用版本 / 未找到 / 查询失败 */
export type MissingDepStatus = 'pending' | 'installed' | 'disabled' | 'unavailable' | 'not-found' | 'lookup-failed'

/** 每个缺失依赖的展示与状态行。 */
export interface MissingDepRow {
  modId: string
  versionRanges: string[]
  status: MissingDepStatus
  /** 解析出的资源展示名（未命中时为空串，UI 回退显示 modId） */
  resourceName: string
  versionNumber: string
  source: string
  projectId: string
  /** `status === 'pending'` 时的可下载文件信息 */
  downloadUrl: string
  fileName: string
}

/** 交给批安装的条目（category 统一 mods）。 */
export interface MissingDepInstallItem {
  modId: string
  url: string
  fileName: string
  name: string
  category: 'mods'
  source: string
  projectId: string
}

export interface MissingDepsInstallPlan {
  /** 所有候选的展示行（保持输入顺序） */
  rows: MissingDepRow[]
  /** 真正需要下载的项（去重后，保持输入顺序） */
  installable: MissingDepInstallItem[]
}

/** 已安装身份键，与 `installedResources.installedResourceKey` 同格式（`source:id`）。 */
export function missingDepProjectKey(source: string, projectId: string): string {
  return `${source.toLowerCase()}:${projectId}`
}

function statusOf(res: MissingDepResolution, installedKeys: ReadonlySet<string>): MissingDepStatus {
  if (res.installed) return 'installed'
  if (res.project && installedKeys.has(missingDepProjectKey(res.project.source, res.project.id))) {
    return 'installed'
  }
  if (res.disabled) return 'disabled'
  if (res.lookupFailed) return 'lookup-failed'
  if (!res.project) return 'not-found'
  if (res.version && res.version.url) return 'pending'
  return 'unavailable'
}

/**
 * 生成展示行与安装清单。
 * 同一个远程工程被多个 modId 解析到时只下载一次；已安装的不进入下载清单。
 * `submittedKeys` 是本次已成功启动的任务 key，判定为已提交（不再进入安装清单）。
 */
export function planMissingDepsInstall(
  resolutions: readonly MissingDepResolution[],
  installedKeys: ReadonlySet<string>,
): MissingDepsInstallPlan {
  const rows: MissingDepRow[] = []
  const installable: MissingDepInstallItem[] = []
  const seenProjects = new Set<string>()

  for (const res of resolutions) {
    const status = statusOf(res, installedKeys)
    const project = res.project
    const version = res.version
    const projectKey = project ? missingDepProjectKey(project.source, project.id) : ''
    const shownVersion =
      status === 'installed' || status === 'disabled'
        ? (res.installedVersion ?? version?.versionNumber ?? '')
        : (version?.versionNumber ?? '')
    rows.push({
      modId: res.modId,
      versionRanges: [...(res.versionRanges ?? [])],
      status,
      resourceName: project?.name ?? '',
      versionNumber: shownVersion,
      source: project?.source ?? '',
      projectId: project?.id ?? '',
      downloadUrl: status === 'pending' ? version?.url ?? '' : '',
      fileName: status === 'pending' ? version?.fileName ?? '' : '',
    })
    if (status !== 'pending' || !project || !version) continue
    if (seenProjects.has(projectKey)) continue
    seenProjects.add(projectKey)
    installable.push({
      modId: res.modId,
      url: version.url,
      fileName: version.fileName,
      name: project.name || res.modId,
      category: 'mods',
      source: project.source,
      projectId: project.id,
    })
  }

  return { rows, installable }
}
