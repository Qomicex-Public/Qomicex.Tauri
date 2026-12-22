// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState, useCallback, useRef } from 'react'
import { createPortal } from 'react-dom'
import { Box, CheckCircle2, ChevronDown, Circle, Layers, RotateCw, Search } from 'lucide-react'
import { Download as DownloadData, RotateCw as RotateCwData } from 'lucide'
import { MorphActionIcon } from './MorphActionIcon.tsx'
import { cn } from '../lib/utils.ts'
import { Dialog, DialogHeader, DialogTitle, DialogBody, DialogFooter } from './ui'
import { Button } from './ui'
import { Input } from './ui'
import { Select, SelectOption } from './ui'
import { loadInstances as loadInstanceList } from '../stores/instancesStore.ts'
import { getResourceVersions, getResourceDependencies } from '../api/resource.ts'
import { loadSettings } from '../api/settings.ts'
import { getInstalledFileNames, getModsMetadata } from '../api/instance-files.ts'
import { quickInstallViaDownloadCenter } from '../lib/quickInstall.ts'
import { planDependencyInstall } from '../lib/dependencyInstallPlan.ts'
import { installedResourceKey, loadInstalledMods, type InstalledModEntry } from '../lib/installedResources.ts'
import { detectConnectorEnvironment } from '../lib/favoriteFolderInstallPlan.ts'
import {
  describeVersionChoice,
  normalizeLoader,
  pickFallbackVersions,
  versionCacheKey,
  versionLoaderUsed,
} from '../lib/resourceVersionFallback.ts'
import { hasConnector, supportedModLoaders } from '../lib/supportedLoaders.ts'
import { useMessageBox } from './ui'
import { useI18n } from '../i18n/index.tsx'
import type { GameInstance, ModMetadata, ResourceVersion, ResolvedDependency } from '../types/index.ts'

interface ResourceInstallDialogProps {
  open: boolean
  onClose: () => void
  resourceId: string
  resourceTitle: string
  resourceIcon: string
  source: string
  category: string
  instanceId?: string
  /** 从资源详情某版本直接安装时固定该版本，不再让用户重选 */
  initialVersion?: ResourceVersion | null
  /** 中文名（mcmod.cn），用于 [{cn}] 命名模板 */
  resourceCnName?: string | null
}

/** 版本缓存：key = resourceId|gameVersion|loader（原生查询与无 loader 全量查询分开缓存）。 */
const versionCache = new Map<string, ResourceVersion[]>()

/** 按发布日期降序（最新在前）；日期缺失/非法的版本排在最后。 */
function sortByPublishedDesc(versions: ResourceVersion[]): ResourceVersion[] {
  const publishedTime = (v: ResourceVersion) => {
    const t = new Date(v.datePublished).getTime()
    return Number.isNaN(t) ? 0 : t
  }
  return [...versions].sort((a, b) => publishedTime(b) - publishedTime(a))
}

export default function ResourceInstallDialog({
  open, onClose, resourceId, resourceTitle, resourceIcon, source, category, instanceId, initialVersion, resourceCnName,
}: ResourceInstallDialogProps) {
  const { t, lang } = useI18n()
  const { notify } = useMessageBox()
  const [instances, setInstances] = useState<GameInstance[]>([])
  const [selectedInstance, setSelectedInstance] = useState<GameInstance | null>(null)
  /** 从实例内跳转过来：实例已指定，不再展示选择器。 */
  const [fixedInstance, setFixedInstance] = useState(false)
  /** 该实例已安装的本资源（仅模组）；用于「更换版本」时删除旧文件。 */
  const [installedMain, setInstalledMain] = useState<InstalledModEntry | null>(null)
  const [versions, setVersions] = useState<ResourceVersion[]>([])
  /** 当前版本列表是否为回退结果（其他加载器 / Connector 的 Fabric 版本，issue #581/#583）。 */
  const [fallbackMode, setFallbackMode] = useState(false)
  /** 当前实例是否装有信雅互联（Sinytra Connector）。 */
  const [connectorDetected, setConnectorDetected] = useState(false)
  /** 当前实例可接受的加载器（实例 loader 在前，含兼容回退与 Connector）。 */
  const [supportedLoaders, setSupportedLoaders] = useState<string[]>([])
  /** 环境基线是否已探测完成（尚未探测时不按初始 false 拦截提交）。 */
  const [envBaselineReady, setEnvBaselineReady] = useState(false)
  const connectorProbeRef = useRef(new Map<string, Promise<{ connector: boolean; supported: string[] } | null>>())
  const [selectedVersion, setSelectedVersion] = useState<ResourceVersion | null>(null)
  const [deps, setDeps] = useState<ResolvedDependency[]>([])
  const [installedNames, setInstalledNames] = useState<Set<string>>(new Set())
  const [installedByProjectId, setInstalledByProjectId] = useState<Map<string, { fileName: string; version: string }>>(new Map())
  const [loadingInstance, setLoadingInstance] = useState(false)
  const [loadingVersions, setLoadingVersions] = useState(false)
  const [loadingDeps, setLoadingDeps] = useState(false)
  const [starting, setStarting] = useState(false)
  const [depVersionOptions, setDepVersionOptions] = useState<Record<string, ResourceVersion[]>>({})
  const [depSelectedVersion, setDepSelectedVersion] = useState<Record<string, { downloadUrl: string; fileName: string }>>({})
  const [depPickerOpen, setDepPickerOpen] = useState<string | null>(null)
  const depPickerRef = useRef<HTMLDivElement>(null)
  const [searchQuery, setSearchQuery] = useState('')
  const [installError, setInstallError] = useState<string | null>(null)
  const [loadStage, setLoadStage] = useState('')

  /** 探测实例加载器兼容环境（metadata 只取一次，结果按实例缓存到本次打开结束）；失败返回 null 并允许下次重试。 */
  const probeEnvironment = useCallback((
    id: string,
    loader: string,
    gameVersion: string,
  ): Promise<{ connector: boolean; supported: string[] } | null> => {
    let pending = connectorProbeRef.current.get(id)
    if (!pending) {
      pending = getModsMetadata(id)
        .then((meta) => {
          const enabled = meta.filter((m) => m.active !== false)
          return {
            connector: detectConnectorEnvironment(enabled) || hasConnector(meta),
            supported: supportedModLoaders(loader, gameVersion, meta),
          }
        })
        .catch(() => {
          connectorProbeRef.current.delete(id)
          return null
        })
      connectorProbeRef.current.set(id, pending)
    }
    return pending
  }, [])

  useEffect(() => {
    if (!open) return
    versionCache.clear()
    connectorProbeRef.current.clear()
    setFallbackMode(false)
    setConnectorDetected(false)
    setSupportedLoaders([])
    setEnvBaselineReady(false)
    setSelectedInstance(null)
    setFixedInstance(false)
    setInstalledMain(null)
    setSelectedVersion(initialVersion ?? null)
    setDeps([])
    setInstalledNames(new Set())
    setVersions([])
    setStarting(false)
    setInstallError(null)
    setSearchQuery('')
    ;(async () => {
      setLoadingInstance(true)
      setLoadStage(t('dialogs.resourceInstall.loadingInstances'))
      try {
        const settings = await loadSettings()
        const norm = (p: string) => p.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase()
        const raw = (await loadInstanceList()).filter(i => norm(i.gameDir) === norm(settings.gameDir))
        const all = [...new Map(raw.map(i => [i.id, i])).values()]
          .filter(i => category !== 'mod' || i.loader)
        setInstances(all)
        if (all.length > 0) {
          const target = instanceId ? all.find(i => i.id === instanceId) : undefined
          // URL 里的实例不存在（已删除 / gameDir 已切换）时回退到选择器，不让对话框卡死。
          setFixedInstance(!!target)
          setSelectedInstance(target ?? all.find(i => i.isDefault) ?? all[0])
        }
      } catch { notify(t('dialogs.resourceInstall.instancesLoadFailed'), 'error') }
      setLoadingInstance(false)
      setLoadStage('')
    })()
  }, [open, notify])

  /** 读取版本列表（按 key 缓存原始结果；回退过滤按实例/Connector 每次重算）。 */
  const loadVersionsCached = useCallback((key: string, gameVersion: string, loaderFilter: string | undefined) => {
    const cached = versionCache.get(key)
    if (cached) return Promise.resolve(cached)
    return getResourceVersions(resourceId, source, gameVersion, loaderFilter).then((list) => {
      const sorted = sortByPublishedDesc(list)
      versionCache.set(key, sorted)
      return sorted
    })
  }, [resourceId, source])

  // on instance change, fetch versions filtered by gameVersion + loader
  useEffect(() => {
    if (!selectedInstance) { setVersions([]); setFallbackMode(false); setConnectorDetected(false); setSupportedLoaders([]); setEnvBaselineReady(false); return }
    const isMod = category === 'mod'
    const instanceLoader = normalizeLoader(selectedInstance.loader)
    // 从详情页固定版本安装：不再拉取/重选版本列表，但仍需建立 Connector/兼容加载器基线供提交前复核。
    if (initialVersion) {
      setEnvBaselineReady(false)
      if (!isMod || !instanceLoader) { setEnvBaselineReady(true); return }
      let cancelled = false
      ;(async () => {
        const env = await probeEnvironment(selectedInstance.id, instanceLoader, selectedInstance.gameVersion)
        if (cancelled) return
        if (env) {
          setConnectorDetected(env.connector)
          setSupportedLoaders(env.supported)
        }
        setEnvBaselineReady(true)
      })()
      return () => { cancelled = true }
    }
    const loaderFilter = isMod
      ? instanceLoader || undefined
      : category === 'datapack' ? 'datapack' : undefined
    const nativeKey = versionCacheKey(resourceId, selectedInstance.gameVersion, loaderFilter || '')
    // 切换实例会换掉版本列表：依赖选择与已选版本一并清空，随后默认选中最新版本（issue #409）。
    setSelectedVersion(null)
    setDeps([])
    setDepSelectedVersion({})
    setDepVersionOptions({})
    setFallbackMode(false)
    setConnectorDetected(false)
    setSupportedLoaders([])
    setEnvBaselineReady(false)
    const apply = (list: ResourceVersion[], fallback: boolean) => {
      setVersions(list)
      setFallbackMode(fallback)
      // 回退版本（其他加载器 / 信雅互联转译）必须由用户手动点选，不自动选中（#581/#583）。
      setSelectedVersion(fallback ? null : (list[0] ?? null))
    }
    setLoadingVersions(true)
    let cancelled = false
    ;(async () => {
      try {
        const nativeList = await loadVersionsCached(nativeKey, selectedInstance.gameVersion, loaderFilter)
        if (cancelled) return
        if (!isMod) { apply(nativeList, false); setEnvBaselineReady(true); return }
        const env = instanceLoader
          ? await probeEnvironment(selectedInstance.id, instanceLoader, selectedInstance.gameVersion)
          : null
        if (cancelled) return
        if (env === null && instanceLoader) {
          notify(t('dialogs.resourceInstall.versionsLoadFailed'), 'error')
        }
        const connector = env?.connector ?? false
        const supported = env?.supported ?? (instanceLoader ? [instanceLoader] : [])
        setConnectorDetected(connector)
        setSupportedLoaders(supported)
        setEnvBaselineReady(env !== null)
        // 逐个兼容加载器查询：实例 loader 在前，其余支持加载器依次追加（去重）；附加查询失败不影响已有列表。
        const merged: ResourceVersion[] = [...nativeList]
        const seenIds = new Set(merged.map(v => v.id))
        for (const loader of supported) {
          if (loader === instanceLoader) continue
          try {
            const list = await loadVersionsCached(
              versionCacheKey(resourceId, selectedInstance.gameVersion, loader),
              selectedInstance.gameVersion,
              loader,
            )
            if (cancelled) return
            for (const v of list) {
              if (seenIds.has(v.id)) continue
              seenIds.add(v.id)
              merged.push(v)
            }
          } catch {
            // 兼容加载器查询失败不影响原生版本与已合并结果
          }
        }
        if (merged.length > 0) {
          apply(merged, nativeList.length === 0)
          return
        }
        // 所有兼容加载器都没有版本：查全量版本（无 loader 过滤），按支持列表回退（#581/#583）。
        const allKey = versionCacheKey(resourceId, selectedInstance.gameVersion, '')
        const all = await loadVersionsCached(allKey, selectedInstance.gameVersion, undefined)
        if (cancelled) return
        apply(pickFallbackVersions(all, instanceLoader, connector, supported), true)
      } catch { if (!cancelled) notify(t('dialogs.resourceInstall.versionsLoadFailed'), 'error') }
      finally { if (!cancelled) setLoadingVersions(false) }
    })()
    return () => { cancelled = true }
  }, [selectedInstance, resourceId, source, category, notify, initialVersion, probeEnvironment, loadVersionsCached])

  // 本资源在该实例里的已安装文件：安装时作为旧版本清理掉（先下载成功再删）。
  // 只有模组有可靠的远程 id；其它类型拿不到身份时不做猜测。
  useEffect(() => {
    if (!open || !selectedInstance || category !== 'mod') {
      setInstalledMain(null)
      return
    }
    let cancelled = false
    // 切换实例后先清空，避免旧实例的文件名在加载完成前进入删除清单。
    setInstalledMain(null)
    loadInstalledMods(selectedInstance.id)
      .then((map) => {
        if (!cancelled) setInstalledMain(map.get(installedResourceKey(source, resourceId)) ?? null)
      })
      .catch(() => { if (!cancelled) setInstalledMain(null) })
    return () => { cancelled = true }
  }, [open, selectedInstance, source, resourceId, category])

  useEffect(() => {
    if (!selectedInstance || !selectedVersion) { setDeps([]); setDepVersionOptions({}); return }
    if (category !== 'mod') { setDeps([]); setDepVersionOptions({}); return }
    setLoadingDeps(true)
    setDepVersionOptions({})
    setDepSelectedVersion({})
    setDepPickerOpen(null)
    let cancelled = false
    // 按实际所选版本的 loader 解析依赖（回退到其他 loader / 信雅互联 Fabric 时不能再用实例 loader，#581/#584）。
    const depLoader = versionLoaderUsed(selectedVersion.loaders, selectedInstance.loader || '', connectorDetected, supportedLoaders) || undefined
    ;(async () => {
      try {
        const resolved = await getResourceDependencies(
          resourceId, source, selectedVersion.id,
          selectedInstance.gameVersion,
          depLoader
        )
        if (cancelled) return
        setDeps(resolved)
        const cats = [...new Set(resolved.map(d => d.category))]
        const results = await Promise.allSettled(
          cats.map(cat => getInstalledFileNames(selectedInstance.id, cat))
        )
        if (cancelled) return
        const allInstalledNames = new Set<string>()
        cats.forEach((_, i) => {
          if (results[i].status === 'fulfilled')
            for (const n of results[i].value) allInstalledNames.add(n)
        })
        setInstalledNames(allInstalledNames)
        const meta = await getModsMetadata(selectedInstance.id).catch(() => [] as ModMetadata[])
        if (cancelled) return
        const pidMap = new Map<string, { fileName: string; version: string }>()
        for (const m of meta) {
          const entry = { fileName: m.fileName, version: m.version }
          if (m.modrinthId) pidMap.set(m.modrinthId, entry)
          if (m.curseForgeId) pidMap.set(String(m.curseForgeId), entry)
        }
        setInstalledByProjectId(pidMap)
        const pending = resolved.filter(d => !allInstalledNames.has(d.fileName) && !pidMap.has(d.projectId))
        if (pending.length > 0) {
          const vResults = await Promise.allSettled(
            pending.map(dep =>
              getResourceVersions(dep.projectId, dep.source || 'modrinth', selectedInstance.gameVersion, depLoader)
                .then(vers => ({ projectId: dep.projectId, vers }))
            )
          )
          if (cancelled) return
          const vMap: Record<string, ResourceVersion[]> = {}
          for (const r of vResults) {
            if (r.status === 'fulfilled') vMap[r.value.projectId] = r.value.vers
          }
          setDepVersionOptions(vMap)
        }
      } catch { notify(t('dialogs.resourceInstall.depsLoadFailed'), 'error') }
      if (!cancelled) setLoadingDeps(false)
    })()
    return () => { cancelled = true }
  }, [selectedInstance, selectedVersion, source, resourceId, notify, connectorDetected, supportedLoaders])

  useEffect(() => {
    if (!depPickerOpen) return
    function handleClick(e: MouseEvent) {
      if (depPickerRef.current && !depPickerRef.current.contains(e.target as Node)) setDepPickerOpen(null)
    }
    document.addEventListener('mousedown', handleClick)
    return () => document.removeEventListener('mousedown', handleClick)
  }, [depPickerOpen])

  const handleInstall = useCallback(async () => {
    if (!selectedInstance || !selectedVersion) return
    setStarting(true)
    setInstallError(null)
    // 提交前复核加载器兼容环境：探测后到提交前 Connector/Kilt 被禁用或移除时，回退版本不再可加载。
    if (category === 'mod') {
      const loader = normalizeLoader(selectedInstance.loader)
      if (loader) {
        const fresh = await getModsMetadata(selectedInstance.id)
          .then((meta) => {
            const enabled = meta.filter((m) => m.active !== false)
            return {
              connector: detectConnectorEnvironment(enabled) || hasConnector(meta),
              supported: supportedModLoaders(loader, selectedInstance.gameVersion, meta),
              ok: true,
            }
          })
          .catch(() => ({ connector: connectorDetected, supported: supportedLoaders, ok: false }))
        if (fresh.ok && envBaselineReady && (
          fresh.connector !== connectorDetected ||
          fresh.supported.join(',') !== supportedLoaders.join(',')
        )) {
          setConnectorDetected(fresh.connector)
          setSupportedLoaders(fresh.supported)
          // 环境变化后旧选择失效：清空已选版本，并按新的支持加载器重新筛选，禁止直接重试提交旧回退版本。
          const allowed = new Set([loader, ...fresh.supported].map((l) => normalizeLoader(l)).filter(Boolean))
          setVersions(prev => prev.filter((v) => {
            const list = (v.loaders ?? []).map((l) => normalizeLoader(l)).filter(Boolean)
            return list.length === 0 || list.some((l) => allowed.has(l))
          }))
          setSelectedVersion(null)
          setInstallError(t('dialogs.resourceInstall.connectorChanged'))
          setStarting(false)
          return
        }
      }
    }
    const mainFile = selectedVersion.downloads[0]
    if (!mainFile) { setInstallError(t('dialogs.resourceInstall.noDownloadableFile')); setStarting(false); return }
    // 已安装的前置一律不重下、不删除（issue #249）。判定与清理口径见
    // planDependencyInstall：本地文件名与上游文件名不同域，不能用来判定「过期」。
    const { downloads: depsItems, deletions: depDeletions } = planDependencyInstall(
      deps, installedByProjectId, depSelectedVersion,
    )
    // 「更换版本」：新文件下载成功后才删旧文件；同名时 quickInstall 会跳过删除。
    const toDelete = [
      ...depDeletions,
      ...(category === 'mod' && installedMain
        ? [{ fileName: installedMain.fileName, category: 'mod' }]
        : []),
    ]

    try {
      await quickInstallViaDownloadCenter({
        instanceId: selectedInstance.id,
        gameVersion: selectedInstance.gameVersion,
        resourceTitle,
        deps: depsItems,
        main: { url: mainFile.url, fileName: mainFile.fileName, category, name: resourceTitle, cnName: resourceCnName },
        toDelete,
        taskName: t('downloads.quickInstallName', { name: resourceTitle }),
        icon: resourceIcon || undefined,
        t,
        lang,
      })
      onClose()
      notify(t('dialogs.resourceInstall.addedToDownloadCenter'), 'success')
    } catch (e) {
      const errMsg = e instanceof Error ? e.message : t('dialogs.common.unknownError')
      setInstallError(errMsg)
      setStarting(false)
    }
  }, [selectedInstance, selectedVersion, deps, installedByProjectId, depSelectedVersion, category, installedMain, resourceTitle, resourceIcon, resourceCnName, onClose, notify, t, lang, connectorDetected, supportedLoaders, envBaselineReady])

  const instanceLoader = selectedInstance ? normalizeLoader(selectedInstance.loader) : ''
  const allVersionsTranslated = versions.length > 0 && versions.every(
    v => describeVersionChoice(v.loaders, instanceLoader, connectorDetected, supportedLoaders).translated,
  )
  const selectedVersionInfo = selectedVersion
    ? describeVersionChoice(selectedVersion.loaders, instanceLoader, connectorDetected, supportedLoaders)
    : null

  return (
    <Dialog open={open} onClose={onClose}>
      <DialogHeader onClose={onClose}>
        <DialogTitle className="flex items-center gap-2">
          {resourceIcon ? (
            <img src={resourceIcon} alt="" className="h-5 w-5 rounded object-cover" />
          ) : (
            <Layers className="h-4 w-4 text-muted-foreground" />
          )}
          {t('dialogs.resourceInstall.title', { name: resourceTitle })}
        </DialogTitle>
      </DialogHeader>

      <DialogBody className="space-y-4">
        <div className="space-y-1.5">
          <span className="text-xs font-medium text-muted-foreground">
            {t(fixedInstance ? 'dialogs.resourceInstall.targetInstance' : 'dialogs.resourceInstall.selectInstance')}
          </span>
          {loadingInstance ? (
            <div className="flex items-center gap-2 text-xs text-muted-foreground">
              <RotateCw className="h-3 w-3 animate-spin" />
              {loadStage || t('common.loading')}
            </div>
          ) : instances.length === 0 ? (
            <div className="rounded-lg border border-dashed border-border/60 p-3 text-center text-xs text-muted-foreground">
              {t('dialogs.resourceInstall.noInstances')}
            </div>
          ) : fixedInstance && selectedInstance ? (
            <div className="flex items-center gap-2 rounded-lg border border-primary/25 bg-primary/5 px-3 py-2 text-sm">
              <Box className="h-4 w-4 shrink-0 text-primary" />
              <span className="min-w-0 flex-1 truncate font-medium">{selectedInstance.name}</span>
              <span className="shrink-0 text-[11px] text-muted-foreground">
                {selectedInstance.gameVersion}{selectedInstance.loader ? ` · ${selectedInstance.loader}` : ''}
              </span>
            </div>
          ) : (
            <div className="space-y-1.5">
              <div className="relative">
                <Search className="absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
                <Input
                  value={searchQuery}
                  onChange={e => setSearchQuery(e.target.value)}
                  placeholder={t('dialogs.resourceInstall.searchPlaceholder')}
                  className="h-8 pl-8 text-xs"
                />
              </div>
              <div className="grid gap-1.5 max-h-[160px] overflow-y-auto">
                {instances.filter(i => !searchQuery || i.name.toLowerCase().includes(searchQuery.toLowerCase())).map(inst => (
                <button
                  key={inst.id}
                  onClick={() => setSelectedInstance(inst)}
                  className={cn(
                    'flex items-center gap-2.5 rounded-lg border px-3 py-2 text-left text-sm transition-colors',
                    selectedInstance?.id === inst.id
                      ? 'border-primary bg-primary/10 text-foreground'
                      : 'border-border/60 bg-background/50 text-muted-foreground hover:bg-accent/30'
                  )}
                >
                  <div className={cn('flex h-4 w-4 shrink-0 items-center justify-center rounded-full border-2',
                    selectedInstance?.id === inst.id ? 'border-primary' : 'border-muted-foreground/40')}>
                    {selectedInstance?.id === inst.id && <div className="h-2 w-2 rounded-full bg-primary" />}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="truncate font-medium">{inst.name}</div>
                    <div className="text-[11px] opacity-60">
                      {inst.gameVersion}{inst.loader ? ` · ${inst.loader}` : ''}{inst.isDefault ? ` · ${t('dialogs.resourceInstall.default')}` : ''}
                    </div>
                  </div>
                </button>
              ))}
              </div>
            </div>
          )}
        </div>

        <div className="space-y-1.5">
          <span className="text-xs font-medium text-muted-foreground">{t('dialogs.resourceInstall.selectVersion')}</span>
          {initialVersion ? (
            <div className="flex items-center gap-2 rounded-lg border border-border/60 bg-muted/20 px-3 py-2 text-sm text-foreground">
              {initialVersion.versionNumber}
            </div>
          ) : !selectedInstance ? (
            <div className="rounded-lg border border-dashed border-border/60 p-3 text-center text-xs text-muted-foreground">
              {t('dialogs.resourceInstall.selectInstanceFirst')}
            </div>
          ) : loadingVersions ? (
            <div className="flex items-center gap-2 rounded-lg border border-dashed border-border/60 p-3 text-xs text-muted-foreground">
              <RotateCw className="h-3 w-3 animate-spin" />
              {t('dialogs.resourceInstall.loadingVersions')}
            </div>
          ) : (
            <div className="space-y-1.5">
              {fallbackMode && versions.length > 0 && (
                <p className="rounded-lg border border-amber-500/30 bg-amber-500/5 px-3 py-2 text-[11px] text-amber-600">
                  {allVersionsTranslated
                    ? t('dialogs.resourceInstall.connectorNotice')
                    : t('dialogs.resourceInstall.fallbackNotice')}
                </p>
              )}
              <Select
                value={selectedVersion?.id ?? ''}
                onChange={(val) => {
                  const v = versions.find(x => x.id === val)
                  setSelectedVersion(v ?? null)
                  setInstallError(null)
                }}
              >
                <SelectOption value="">{t('dialogs.resourceInstall.selectVersionPlaceholder')}</SelectOption>
                {versions.length === 0 ? (
                  <SelectOption value="" disabled>{t('dialogs.resourceInstall.noVersions')}</SelectOption>
                ) : (
                  versions.map(v => {
                    const info = describeVersionChoice(v.loaders, instanceLoader, connectorDetected, supportedLoaders)
                    const tags = [
                      info.loaderLabel,
                      info.translated ? t('dialogs.resourceInstall.translatedBadge') : '',
                    ].filter(Boolean).join(' · ')
                    return (
                      <SelectOption key={v.id} value={v.id}>
                        {tags ? `${v.versionNumber} [${tags}]` : v.versionNumber}
                      </SelectOption>
                    )
                  })
                )}
              </Select>
              {fallbackMode && versions.length === 0 && (
                <p className="text-[11px] text-muted-foreground">
                  {t('dialogs.resourceInstall.noCompatibleVersions')}
                </p>
              )}
              {selectedVersion && selectedVersionInfo && (selectedVersionInfo.isOtherLoader || selectedVersionInfo.translated) && (
                <p className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-[11px] text-amber-600">
                  {selectedVersionInfo.translated
                    ? t('dialogs.resourceInstall.translatedConfirm')
                    : t('dialogs.resourceInstall.otherLoaderConfirm', { loader: selectedVersionInfo.loaderLabel })}
                </p>
              )}
            </div>
          )}
        </div>

        {selectedVersion && category === 'mod' && (
          <div className="space-y-1.5">
            <span className="text-xs font-medium text-muted-foreground">
              {t('dialogs.resourceInstall.depsTitle')} {loadingDeps && <RotateCw className="ml-1 h-3 w-3 animate-spin" />}
            </span>
            {loadingDeps ? (
              <div className="flex items-center gap-2 rounded-lg border border-dashed border-border/60 p-3 text-xs text-muted-foreground">
                <RotateCw className="h-3 w-3 animate-spin" />
                {t('dialogs.resourceInstall.parsingDeps')}
              </div>
            ) : deps.length === 0 ? (
              <div className="rounded-lg border border-dashed border-border/60 p-3 text-center text-xs text-muted-foreground">
                {t('dialogs.resourceInstall.noDeps')}
              </div>
            ) : (
              <div className="grid gap-1.5 max-h-[200px] overflow-y-auto">
                {deps.map(d => {
                  const installed = installedNames.has(d.fileName) || installedByProjectId.has(d.projectId)
                  const depVersions = depVersionOptions[d.projectId]
                  const sel = depSelectedVersion[d.projectId]
                  const currentUrl = sel?.downloadUrl ?? d.downloadUrl
                  return (
                    <div key={d.projectId} className={cn(
                      'flex items-center gap-2 rounded-lg border px-3 py-2 text-xs',
                      installed ? 'border-emerald-500/30 bg-emerald-500/5' : 'border-border/60 bg-background/50'
                    )}>
                      {d.iconUrl ? (
                        <img src={d.iconUrl} alt="" className="h-5 w-5 rounded object-cover" />
                      ) : (
                        <div className="flex h-5 w-5 items-center justify-center rounded bg-muted text-muted-foreground">
                          <Layers className="h-3 w-3" />
                        </div>
                      )}
                      <span className="min-w-0 flex-1 truncate">{d.name}</span>
                      {!installed && depVersions && depVersions.length > 0 ? (
                        <div className="relative shrink-0">
                          <button
                            type="button"
                            data-dep-picker={d.projectId}
                            onClick={() => setDepPickerOpen(depPickerOpen === d.projectId ? null : d.projectId)}
                            className="flex h-6 items-center gap-1 rounded-md border border-input bg-background/60 px-2 text-[11px] shadow-sm transition-colors hover:bg-accent/30"
                          >
                            <span className="max-w-[80px] truncate">{depSelectedVersion[d.projectId]?.downloadUrl ? depVersions.find(v => v.downloads[0]?.url === depSelectedVersion[d.projectId].downloadUrl)?.versionNumber : d.versionNumber}</span>
                            <ChevronDown className="h-2.5 w-2.5 shrink-0 text-muted-foreground" />
                          </button>
                          {depPickerOpen === d.projectId && createPortal(
                            <div
                              ref={depPickerRef}
                              className="fixed z-[9999] rounded-lg border border-border/50 bg-popover p-1 shadow-xl animate-in fade-in zoom-in-95"
                              style={{
                                top: (() => { const r = document.querySelector(`[data-dep-picker="${d.projectId}"]`)?.getBoundingClientRect(); return r ? r.bottom + 4 : 0 })(),
                                left: (() => { const r = document.querySelector(`[data-dep-picker="${d.projectId}"]`)?.getBoundingClientRect(); return r ? r.left : 0 })(),
                                width: 180,
                              }}
                            >
                              {depVersions.map(v => {
                                const url = v.downloads[0]?.url
                                if (!url) return null
                                return (
                                  <button
                                    key={v.id}
                                    type="button"
                                    onClick={() => {
                                      setDepSelectedVersion(prev => ({ ...prev, [d.projectId]: { downloadUrl: url, fileName: v.downloads[0]!.fileName } }))
                                      setDepPickerOpen(null)
                                    }}
                                    className={cn(
                                      'flex w-full items-center rounded-md px-3 py-1.5 text-left text-sm transition-colors',
                                      currentUrl === url ? 'bg-primary/10 text-primary font-medium' : 'text-foreground hover:bg-accent'
                                    )}
                                  >
                                    {v.versionNumber}
                                  </button>
                                )
                              })}
                            </div>,
                            document.body
                          )}
                        </div>
                      ) : null}
                      {installed ? (
                        <span className="inline-flex items-center gap-1 text-emerald-400 shrink-0">
                          <CheckCircle2 className="h-3 w-3" />
                          {t('dialogs.resourceInstall.installed')}
                        </span>
                      ) : (
                        <span className="inline-flex items-center gap-1 text-amber-400 shrink-0">
                          <Circle className="h-3 w-3" />
                          {t('dialogs.resourceInstall.pending')}
                        </span>
                      )}
                    </div>
                  )
                })}
              </div>
            )}
          </div>
        )}

        {starting && (
          <div className="flex items-center gap-2 rounded-lg border border-border/60 bg-muted/20 p-4 text-xs text-muted-foreground">
            <RotateCw className="h-3 w-3 animate-spin" />
            {t('dialogs.resourceInstall.installing')}
          </div>
        )}
      </DialogBody>

      {installError && (
        <div className="mx-5 mb-2 flex items-center gap-2 rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-400">
          <span className="flex-1">{installError}</span>
          <Button
            variant="ghost" size="sm" className="h-7 text-xs"
            onClick={() => { setInstallError(null); handleInstall() }}
          >
            <RotateCw className="mr-1 h-3 w-3" /> {t('common.retry')}
          </Button>
        </div>
      )}

      <DialogFooter>
        <Button variant="secondary" onClick={onClose} disabled={starting}>{installError ? t('common.close') : t('common.cancel')}</Button>
        <Button
          onClick={handleInstall}
          disabled={!selectedVersion || starting || loadingDeps || !!installError}
        >
          <MorphActionIcon active={starting} busy={RotateCwData} rest={DownloadData} className="mr-1.5 h-3.5 w-3.5" />
          {starting ? t('dialogs.resourceInstall.installing') : t('dialogs.resourceInstall.installConfirm')}
        </Button>
      </DialogFooter>
    </Dialog>
  )
}
