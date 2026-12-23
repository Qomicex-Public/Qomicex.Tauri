// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Ban, CheckCircle2, Circle, RotateCw, TriangleAlert } from 'lucide-react'
import { Button, Dialog, DialogBody, DialogFooter, DialogHeader, DialogTitle, Skeleton, cn, useMessageBox } from './ui'
import { ContentTransition } from './ContentTransition.tsx'
import { useI18n } from '../i18n/index.tsx'
import { getResourceVersions, resolveResourceSlug, searchResources } from '../api/resource.ts'
import { lookupChineseEntry } from '../api/mcmod.ts'
import { getModsMetadata, getInstalledFileNames } from '../api/instance-files.ts'
import { installedResourceKey } from '../lib/installedResources.ts'
import { supportedModLoaders } from '../lib/supportedLoaders.ts'
import { quickInstallViaDownloadCenterForFolder } from '../lib/quickInstall.ts'
import { useAnimatedList } from '../hooks/useGsapAnimations.ts'
import {
  missingDepProjectKey,
  missingDepSlugCandidates,
  normalizeLocalModId,
  planMissingDepsInstall,
  projectMatchesModId,
  type MissingDepCandidate,
  type MissingDepsInstallPlan,
  type MissingDepProject,
  type MissingDepResolution,
  type MissingDepStatus,
} from '../lib/missingDepsInstallPlan.ts'
import type { ResourceVersion } from '../types/index.ts'

interface MissingDepsInstallDialogProps {
  open: boolean
  onClose: () => void
  instanceId: string
  gameVersion?: string
  loader?: string
  candidates: MissingDepCandidate[]
}

/** 与 openDependencySearch 同口径：mcmod 中文名取括号里的英文名，平台不索引中文名。 */
function englishNameFromCn(cnName: string | null): string {
  const match = cnName?.match(/\(([^()]*[A-Za-z][^()]*)\)\s*$/)
  return match ? match[1].trim() : ''
}

/** 固定并发 map，保持结果顺序与输入一致。 */
async function mapWithConcurrency<T, R>(
  items: readonly T[],
  limit: number,
  fn: (item: T) => Promise<R>,
): Promise<R[]> {
  const results = new Array<R>(items.length)
  let next = 0
  const workers = Array.from({ length: Math.min(limit, items.length) }, async () => {
    for (;;) {
      const i = next
      next += 1
      if (i >= items.length) return
      results[i] = await fn(items[i])
    }
  })
  await Promise.all(workers)
  return results
}

/** 按发布日期降序（最新在前）；日期缺失/非法排最后，与 ResourceInstallDialog 一致。 */
function sortByPublishedDesc(versions: ResourceVersion[]): ResourceVersion[] {
  const publishedTime = (v: ResourceVersion) => {
    const t = new Date(v.datePublished).getTime()
    return Number.isNaN(t) ? 0 : t
  }
  return [...versions].sort((a, b) => publishedTime(b) - publishedTime(a))
}

/** 命中实例 loader 的版本（空 loaders 视为通用；不静默装错误 loader 的版本）。 */
function compatibleVersions(versions: ResourceVersion[], loader?: string, supported: readonly string[] = []): ResourceVersion[] {
  const want = (loader ?? '').trim().toLowerCase()
  const allowed = new Set<string>()
  if (want) allowed.add(want)
  for (const l of supported) {
    const norm = l.trim().toLowerCase()
    if (norm) allowed.add(norm)
  }
  return versions.filter((v) => {
    const list = (v.loaders ?? []).map((l) => l.trim().toLowerCase()).filter(Boolean)
    return list.length === 0 || allowed.size === 0 || list.some((l) => allowed.has(l))
  })
}

/** slug 精确解析单个来源（Modrinth / CurseForge）；区分请求失败与正常未命中。 */
async function resolveProjectBySlug(
  modId: string,
  source: 'modrinth' | 'curseforge',
): Promise<{ project: MissingDepProject | null; failed: boolean }> {
  for (const slug of missingDepSlugCandidates(modId)) {
    try {
      const found = await resolveResourceSlug({ source, slug, category: 'mod' })
      if (found) {
        return {
          project: {
            id: found.id,
            source: found.source,
            name: found.title || found.slug || modId,
            slug: found.slug,
          },
          failed: false,
        }
      }
    } catch {
      return { project: null, failed: true }
    }
  }
  return { project: null, failed: false }
}

/** 搜索项目；请求失败与正常未命中分开返回。 */
async function searchProjectByKeyword(
  modId: string,
  source: 'modrinth' | 'curseforge',
): Promise<{ project: MissingDepProject | null; failed: boolean }> {
  const { cnName } = await lookupChineseEntry(modId).catch(() => ({ cnName: null, mcmodId: null }))
  const keyword = englishNameFromCn(cnName) || modId
  try {
    const res = await searchResources({
      category: 'mod',
      keyword,
      pageSize: 5,
      source,
    })
    const match = res.items.find((item) => projectMatchesModId(
      { slug: item.slug, name: item.title },
      modId,
      keyword,
    ))
    return {
      project: match
        ? {
            id: match.id,
            source: match.source || source,
            name: match.title || modId,
            slug: match.slug,
          }
        : null,
      failed: false,
    }
  } catch {
    // 搜索失败与未命中区分：调用方继续下一个来源，最终可标记 lookupFailed
    return { project: null, failed: true }
  }
}

interface InstalledIndex {
  keys: Set<string>
  versions: Map<string, string>
  enabledModIds: Set<string>
  enabledModVersions: Map<string, string>
  disabledModIds: Set<string>
  disabledModVersions: Map<string, string>
  meta?: Awaited<ReturnType<typeof getModsMetadata>>
  lookupFailed: boolean
}

async function loadInstalledIndex(instanceId: string): Promise<InstalledIndex> {
  const keys = new Set<string>()
  const versions = new Map<string, string>()
  const enabledModIds = new Set<string>()
  const enabledModVersions = new Map<string, string>()
  const disabledModIds = new Set<string>()
  const disabledModVersions = new Map<string, string>()
  let meta
  try {
    meta = await getModsMetadata(instanceId)
  } catch {
    return {
      keys, versions, enabledModIds, enabledModVersions,
      disabledModIds, disabledModVersions, lookupFailed: true,
    }
  }
  for (const m of meta) {
    // 只有启用中的模组才算「已安装」：禁用文件实例页仍会报缺失，需交还用户决定是否启用。
    const enabled = m.active !== false
    if (m.modrinthId) {
      const key = installedResourceKey('modrinth', m.modrinthId)
      if (enabled) {
        keys.add(key)
        versions.set(key, m.version)
      }
    }
    if (m.curseForgeId != null && m.curseForgeId > 0) {
      const key = installedResourceKey('curseforge', String(m.curseForgeId))
      if (enabled) {
        keys.add(key)
        versions.set(key, m.version)
      }
    }
    const ids = [m.modId, ...(m.providesIds ?? [])]
    for (const id of ids) {
      const norm = normalizeLocalModId(id)
      if (!norm) continue
      if (enabled) {
        enabledModIds.add(norm)
        enabledModVersions.set(norm, m.version)
      } else {
        disabledModIds.add(norm)
        disabledModVersions.set(norm, m.version)
      }
    }
  }
  return {
    keys, versions, enabledModIds, enabledModVersions,
    disabledModIds, disabledModVersions, meta, lookupFailed: false,
  }
}

async function resolveOne(
  candidate: MissingDepCandidate,
  gameVersion: string | undefined,
  loader: string | undefined,
  supportedLoaders: readonly string[],
  installed: InstalledIndex,
): Promise<MissingDepResolution> {
  const base = { modId: candidate.modId, versionRanges: candidate.versionRanges }
  const loaderKey = (loader ?? '').trim().toLowerCase() || undefined
  const localModId = normalizeLocalModId(candidate.modId)
  try {
    const candidates: MissingDepProject[] = []
    const seen = new Set<string>()
    let resolveFailed = false
    const pushCandidate = (project: MissingDepProject | null) => {
      if (!project) return
      const key = missingDepProjectKey(project.source, project.id)
      if (seen.has(key)) return
      seen.add(key)
      candidates.push(project)
    }
    for (const source of ['modrinth', 'curseforge'] as const) {
      const result = await resolveProjectBySlug(candidate.modId, source)
      if (result.failed) resolveFailed = true
      pushCandidate(result.project)
    }
    for (const source of ['modrinth', 'curseforge'] as const) {
      const result = await searchProjectByKeyword(candidate.modId, source)
      if (result.failed) resolveFailed = true
      pushCandidate(result.project)
    }
    // 本地启用/禁用状态先于远程候选：没有远程项目的本地依赖也要显示正确状态。
    if (localModId && installed.enabledModIds.has(localModId)) {
      return {
        ...base,
        project: candidates[0] ?? null,
        version: null,
        installed: true,
        installedVersion: installed.enabledModVersions.get(localModId) ?? '',
      }
    }
    if (localModId && installed.disabledModIds.has(localModId)) {
      return {
        ...base,
        project: candidates[0] ?? null,
        version: null,
        disabled: true,
        installedVersion: installed.disabledModVersions.get(localModId) ?? '',
      }
    }
    // 身份解析不再带实例版本/加载器筛选：逐来源查兼容版本，首个有可下载版本者胜出；
    // 都没有版本时仍返回首个已确认项目，状态显示为「无兼容版本」而非「未找到」；
    // 全部查询失败则标记 lookupFailed，避免误报未找到。
    if (candidates.length === 0) {
      return { ...base, project: null, version: null, ...(resolveFailed ? { lookupFailed: true } : {}) }
    }

    // 禁用模组不算已补齐：只允许启用中的文件满足依赖。
    let firstProject: MissingDepProject | null = null
    let lookupFailedProject: MissingDepProject | null = null
    let disabledProject: MissingDepProject | null = null
    let disabledVersion = ''
    for (const project of candidates) {
      firstProject ??= project
      const projectKey = missingDepProjectKey(project.source, project.id)
      if (installed.keys.has(projectKey)) {
        return {
          ...base,
          project,
          version: null,
          installed: true,
          installedVersion: installed.versions.get(projectKey),
        }
      }
      if (installed.disabledModIds.has(localModId) && !disabledProject) {
        disabledProject = project
        disabledVersion = installed.disabledModVersions.get(localModId) ?? ''
      }
      let versions: ResourceVersion[]
      try {
        versions = await getResourceVersions(project.id, project.source, gameVersion, loaderKey)
      } catch {
        lookupFailedProject ??= project
        continue
      }
      const ranked = sortByPublishedDesc(compatibleVersions(versions, loader, supportedLoaders))
      const downloadable = ranked.flatMap((candidate) => {
        const file = candidate.downloads?.[0]
        return file?.url ? [{ version: candidate, file }] : []
      })[0]
      if (downloadable) {
        return {
          ...base,
          project,
          version: {
            id: downloadable.version.id,
            versionNumber: downloadable.version.versionNumber || downloadable.version.name,
            url: downloadable.file.url,
            fileName: downloadable.file.fileName,
          },
        }
      }
    }
    if (disabledProject) {
      return { ...base, project: disabledProject, version: null, disabled: true, installedVersion: disabledVersion }
    }
    if (lookupFailedProject) {
      return { ...base, project: lookupFailedProject, version: null, lookupFailed: true }
    }
    return { ...base, project: firstProject, version: null }
  } catch {
    return { ...base, project: null, version: null }
  }
}

function MissingDepsSkeleton() {
  return (
    <div className="space-y-1.5">
      {Array.from({ length: 4 }).map((_, i) => (
        <Skeleton key={i} className="flex items-center gap-2 rounded-lg border border-border/60 bg-background/50 px-3 py-2">
          <div className="h-3.5 w-3.5 shrink-0 rounded-full bg-foreground/10" />
          <div className="min-w-0 flex-1 space-y-1.5">
            <div className="h-3 w-2/5 rounded bg-foreground/10" />
            <div className="h-2.5 w-3/5 rounded bg-foreground/10" />
          </div>
          <div className="h-3 w-12 rounded bg-foreground/10" />
        </Skeleton>
      ))}
    </div>
  )
}

export default function MissingDepsInstallDialog({
  open, onClose, instanceId, gameVersion, loader, candidates,
}: MissingDepsInstallDialogProps) {
  const { t, lang } = useI18n()
  const { notify } = useMessageBox()
  const [plan, setPlan] = useState<MissingDepsInstallPlan | null>(null)
  const [loading, setLoading] = useState(false)
  const [starting, setStarting] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const seqRef = useRef(0)
  const candidatesRef = useRef(candidates)
  candidatesRef.current = candidates
  const listRef = useAnimatedList<HTMLDivElement>([], { y: 8 })

  // 只在打开时复位提交锁与错误；候选变化重规划不影响进行中的安装提交。
  useEffect(() => {
    if (!open) return
    setStarting(false)
    setError(null)
  }, [open])

  const candidateKey = useMemo(
    () => candidates.map((c) => `${c.modId}\u0000${c.versionRanges.join('\u0001')}`).join('\u0002'),
    [candidates],
  )

  useEffect(() => {
    if (!open) return
    const seq = ++seqRef.current
    const isCurrent = () => seq === seqRef.current
    const currentCandidates = candidatesRef.current
    setPlan(null)
    if (currentCandidates.length === 0) {
      setLoading(false)
      return
    }
    setLoading(true)
    ;(async () => {
      try {
        const installed = await loadInstalledIndex(instanceId)
        if (!isCurrent()) return
        const supportedLoaders = supportedModLoaders(
          loader,
          gameVersion,
          installed.meta ?? [],
        )
        if (installed.lookupFailed) {
          setPlan(planMissingDepsInstall(
            currentCandidates.map((c) => ({
              modId: c.modId,
              versionRanges: c.versionRanges,
              project: null,
              version: null,
              lookupFailed: true,
            })),
            new Set(),
          ))
        } else {
          const resolutions = await mapWithConcurrency(currentCandidates, 4, (c) =>
            resolveOne(c, gameVersion, loader, supportedLoaders, installed),
          )
          if (!isCurrent()) return
          setPlan(planMissingDepsInstall(resolutions, installed.keys))
        }
      } catch {
        if (!isCurrent()) return
        setPlan(planMissingDepsInstall(
          currentCandidates.map((c) => ({
            modId: c.modId,
            versionRanges: c.versionRanges,
            project: null,
            version: null,
            lookupFailed: true,
          })),
          new Set(),
        ))
      }
      if (isCurrent()) setLoading(false)
    })()
    return () => { seqRef.current += 1 }
  }, [open, instanceId, gameVersion, loader, candidateKey])

  const installable = useMemo(() => plan?.installable ?? [], [plan])

  const handleInstall = useCallback(async () => {
    if (installable.length === 0) return
    setStarting(true)
    setError(null)
    const taskName = t('instanceDetail.mods.missingDepsTaskName', { count: installable.length })
    try {
      const existing = await getInstalledFileNames(instanceId, 'mods').catch(() => [] as string[])
      await quickInstallViaDownloadCenterForFolder({
        instanceId,
        gameVersion: gameVersion || '',
        mains: installable.map((item) => ({
          url: item.url,
          fileName: item.fileName,
          category: item.category,
          name: item.name,
          cnName: null,
        })),
        deps: [],
        taskName,
        existingFileNames: existing,
        t,
        lang,
      })
      notify(t('instanceDetail.mods.missingDepsStarted', { count: installable.length }), 'success')
      setStarting(false)
      onClose()
    } catch (batchError) {
      const reason = batchError instanceof Error ? batchError.message : String(batchError)
      const msg = t('instanceDetail.mods.missingDepsInstallFailed', { error: reason })
      setError(msg)
      notify(msg, 'error')
      setStarting(false)
    }
  }, [installable, instanceId, gameVersion, t, lang, notify, onClose])

  const statusLabel = (status: MissingDepStatus): string => {
    switch (status) {
      case 'pending': return t('instanceDetail.mods.missingDepsStatusPending')
      case 'installed': return t('instanceDetail.mods.missingDepsStatusInstalled')
      case 'disabled': return t('instanceDetail.mods.missingDepsStatusDisabled')
      case 'unavailable': return t('instanceDetail.mods.missingDepsStatusUnavailable')
      case 'lookup-failed': return t('instanceDetail.mods.missingDepsStatusLookupFailed')
      default: return t('instanceDetail.mods.missingDepsStatusNotFound')
    }
  }

  return (
    <Dialog open={open} onClose={starting ? () => {} : onClose}>
      <DialogHeader onClose={starting ? () => {} : onClose}>
        <DialogTitle className="flex items-center gap-2">
          <TriangleAlert className="h-4 w-4 text-amber-500" />
          {t('instanceDetail.mods.missingDepsDialogTitle')}
        </DialogTitle>
      </DialogHeader>
      <DialogBody className="space-y-3">
        <ContentTransition
          loading={loading}
          skeleton={<MissingDepsSkeleton />}
        >
          {plan && plan.rows.length > 0 ? (
            <div ref={listRef} className="max-h-[320px] space-y-1.5 overflow-y-auto pr-1">
              {plan.rows.map((row) => {
                const pending = row.status === 'pending'
                const installed = row.status === 'installed'
                const disabled = row.status === 'disabled'
                const displayName = row.resourceName || row.modId
                return (
                  <div
                    key={row.modId}
                    data-key={row.modId}
                    className={cn(
                      'flex items-center gap-2 rounded-lg border px-3 py-2 text-xs',
                      pending ? 'border-border/60 bg-background/50'
                        : installed ? 'border-emerald-500/30 bg-emerald-500/5'
                        : disabled ? 'border-sky-500/30 bg-sky-500/5'
                        : 'border-amber-500/30 bg-amber-500/5',
                    )}
                  >
                    {pending ? (
                      <Circle className="h-3.5 w-3.5 shrink-0 text-amber-500" />
                    ) : installed ? (
                      <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
                    ) : disabled ? (
                      <Ban className="h-3.5 w-3.5 shrink-0 text-sky-500" />
                    ) : (
                      <TriangleAlert className="h-3.5 w-3.5 shrink-0 text-amber-500" />
                    )}
                    <div className="min-w-0 flex-1">
                      <div className="truncate font-medium">{displayName}</div>
                      <div className="truncate text-[11px] text-muted-foreground">
                        {row.modId}
                        {row.versionNumber ? ` · ${row.versionNumber}` : ''}
                        {row.versionRanges.length > 0
                          ? ` · ${t('instanceDetail.mods.missingDepsVersionRange', { range: row.versionRanges.join(' / ') })}`
                          : ''}
                      </div>
                    </div>
                    <span className={cn(
                      'shrink-0 tabular-nums',
                      pending ? 'text-amber-500' : installed ? 'text-emerald-500' : disabled ? 'text-sky-500' : 'text-muted-foreground',
                    )}>
                      {statusLabel(row.status)}
                    </span>
                  </div>
                )
              })}
            </div>
          ) : (
            <div className="rounded-lg border border-dashed border-border/60 p-4 text-center text-xs text-muted-foreground">
              {t('instanceDetail.mods.missingDepsNoneResolvable')}
            </div>
          )}
        </ContentTransition>

        {!loading && plan && plan.installable.length === 0 && plan.rows.length > 0 && (
          <p className="text-xs text-muted-foreground">{t('instanceDetail.mods.missingDepsNoneResolvable')}</p>
        )}

        {error && (
          <div className="rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive">
            {error}
          </div>
        )}
      </DialogBody>
      <DialogFooter>
        <Button variant="outline" size="sm" onClick={onClose} disabled={starting}>
          {t('common.cancel')}
        </Button>
        <Button
          size="sm"
          onClick={handleInstall}
          disabled={loading || starting || installable.length === 0}
        >
          {starting && <RotateCw className="mr-1.5 h-3.5 w-3.5 animate-spin" />}
          {t('instanceDetail.mods.missingDepsConfirm', { count: installable.length })}
        </Button>
      </DialogFooter>
    </Dialog>
  )
}
