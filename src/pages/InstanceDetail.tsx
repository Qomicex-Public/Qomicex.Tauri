// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState, useCallback, useMemo, useRef, type ReactNode } from 'react'
import { useParams, useNavigate, useSearchParams, Link } from 'react-router-dom'
import { ArrowLeft, ArrowUp, Ban, Bot, Box, Camera, Check, ChevronDown, Clipboard, Cloud, CopyPlus, Database, Download, Eye, FileOutput, FolderOpen, Gamepad2, ImagePlus, Info, Layers, LayoutList, List, ListChecks, MemoryStick, Monitor, Package, Pen, PenTool, Play, Plus, RotateCcw, RotateCw, Rows3, Save, Search, Server, Settings, ShieldCheck, SlidersHorizontal, SquareTerminal, Star, Sun, Trash2, TriangleAlert, User, Wifi, X, Zap } from 'lucide-react'
import { ArrowUp as ArrowUpData, RotateCw as RotateCwData, Upload as UploadData } from 'lucide'
import { MorphActionIcon } from '../components/MorphActionIcon.tsx'
import { SettingRow, SettingSection } from '../components/settings/SettingRow.tsx'
import { Button } from '../components/ui'
import { Card, CardContent } from '../components/ui'
import { Separator } from '../components/ui'
import { Input } from '../components/ui'
import { Label } from '../components/ui'
import { Checkbox, Switch } from '../components/ui'
import { Select, SelectOption } from '../components/ui'
import { Tooltip } from '../components/ui'
import { Tabs, TabContent } from '../components/ui'
import { Popover } from '../components/ui'
import { I18nBatchToolbar } from '../components/I18nBatchToolbar.tsx'
import { Dialog, DialogHeader, DialogTitle, DialogBody, DialogFooter } from '../components/ui'
import { cn } from '../lib/utils.ts'
import { memorySliderMax, MEMORY_MIN_MB, MEMORY_STEP_MB } from '../lib/memory.ts'
import { logError } from '../lib/frontendLog.ts'
import { cacheGet, cacheSet, cacheFresh, cacheInvalidate } from '../lib/simple-cache.ts'
import { updateModsViaDownloadCenter } from '../lib/updateMods.ts'
import { computeMissingDependencies } from '../lib/modDependencies.ts'
import { collectMissingDepCandidates } from '../lib/missingDepsInstallPlan.ts'
import { subscribeInstalledMods } from '../lib/installedResources.ts'
import MissingDepsInstallDialog from '../components/MissingDepsInstallDialog.tsx'
import { useMessageBox } from '../components/ui'
import { Skeleton } from '../components/ui'
import { getInstance, updateInstance, deleteInstance, setDefaultInstance, clearDefaultInstance, verifyResources, repairResources, getInstallProgress, getGameSettings, setGameSetting, getInstanceGroups, getMemoryRecommendation, type MemoryRecommendation } from '../api/instance.ts'
import type { InstanceGroup } from '../api/instance.ts'
import { openFolder, getSettings } from '../api/settings.ts'
import { scanRuntimes, loadCustomRuntimes, hasAnyRuntimes, useJavaRuntimes } from '../stores/javaStore.ts'
import { loadAccounts } from '../stores/accountsStore.ts'
import { loadInstances, useInstancesStore } from '../stores/instancesStore.ts'
import { isSavesSynced, loadSyncConfig, useSyncStore } from '../stores/syncStore.ts'
import { getSystemInfo } from '../api/system.ts'
import { listRenderers, rendererLabel } from '../api/renderers.ts'
import { resolveIsAndroid } from '../lib/platform.ts'
import type { GameInstance, CreateInstanceRequest, Account, SystemInfo, ServerEntry, ServerState, LanGameEntry, GameSettingDto, FileEntry, GcOption } from '../types/index.ts'
import { getServers, addServer, deleteServer, pingServer, getLanGames, getModsMetadata, enrichMods, getModsCount, getModsProgress, batchEnableMods, batchDisableMods, batchDeleteMods, getResourcePacksMetadata, getShadersMetadata, getSavesMetadata, getScreenshotsMetadata, getDataPacksMetadata, getModUpdatesCache, checkModUpdates, getSchematics, deleteSchematic, renameSchematic, importSchematic } from '../api/instance-files.ts'
import { searchResources, resolveResourceSlug } from '../api/resource.ts'
import { lookupChineseEntry } from '../api/mcmod.ts'
import { ContextMenu, type ContextMenuItem } from '../components/ContextMenu.tsx'
import { MicrosoftReauthDialog } from '../components/MicrosoftReauthDialog.tsx'
import { ApiError } from '../api/client.ts'
import { AccountSelectDialog } from '../components/AccountSelectDialog.tsx'
import { NoAccountDialog } from '../components/NoAccountDialog.tsx'
import { InstanceIcon, ICON_NAMES } from '../components/InstanceIcon.tsx'
import { useRunningActions } from '../contexts/RunningContext.tsx'
import { useRunningInstances } from '../stores/runningStore.ts'
import { PageShell } from '../components/PageShell.tsx'
import ModCard, { type ModViewMode } from '../components/ModCard.tsx'
import VersionPickerDialog from '../components/VersionPickerDialog.tsx'
import ModUpdateDialog from '../components/ModUpdateDialog.tsx'
import ModpackUpdateDialog from '../components/ModpackUpdateDialog.tsx'
import ExportModpackDialog from '../components/ExportModpackDialog.tsx'
import type { ModMetadata, ResourcePackMetadata, ShaderMetadata, SaveMetadata, ScreenshotMetadata, DataPackMetadata, ModUpdateEntry } from '../types/index.ts'
import ResourcePackCard from '../components/ResourcePackCard.tsx'
import DragSelectArea from '../components/DragSelectArea.tsx'
import ShaderCard from '../components/ShaderCard.tsx'
import SaveCard from '../components/SaveCard.tsx'
import ScreenshotCard from '../components/ScreenshotCard.tsx'
import DataPackCard from '../components/DataPackCard.tsx'
import { useRequireDefaultAccount } from '../hooks/useRequireDefaultAccount.ts'
import { useDelayedFlag } from '../hooks/useDelayedFlag.ts'
import { ContentTransition } from '../components/ContentTransition.tsx'
import { useListSelection } from '../hooks/useListSelection.ts'
import { useDebug } from '../components/DebugContext.tsx'
import { logWindowUrl, openLogWindow } from '../lib/gameLogWindow.ts'
import { MinecraftText } from '../components/MinecraftText.tsx'
import { useI18n } from '../i18n/index.tsx'
import { errorCodeToKey } from '../i18n/errors.ts'
import { useAnimatedList } from '../hooks/useGsapAnimations.ts'
import SchematicPreviewDialog from '../components/SchematicPreviewDialog.tsx'

/**
 * 从 mcmod 中文名取括号里的英文名（`史诗战斗 (Epic Fight)` → `Epic Fight`）。
 * 兜底搜索只用英文名：Modrinth / CurseForge 不索引中文名（issue #373）。
 */
function englishNameFromCn(cnName: string | null): string {
  const match = cnName?.match(/\(([^()]*[A-Za-z][^()]*)\)\s*$/)
  return match ? match[1].trim() : ''
}

/** 预检上限：网络卡住（`downloadTimeout=0`）时不能让「下载前置」点击一直无响应。 */
const DEP_SEARCH_TIMEOUT_MS = 5000

/** 超过 `ms` 未完成就按 null 处理；落败的请求继续跑，但它的结果不会再被使用。 */
function withTimeout<T>(promise: Promise<T>, ms: number): Promise<T | null> {
  return Promise.race([
    promise.catch(() => null),
    new Promise<null>((resolve) => setTimeout(() => resolve(null), ms)),
  ])
}

const LOADER_COLORS: Record<string, string> = {
  forge: 'bg-orange-500/10 text-orange-500 border-orange-500/25',
  fabric: 'bg-cyan-500/10 text-cyan-400 border-cyan-400/25',
  legacyfabric: 'bg-cyan-500/10 text-cyan-400 border-cyan-400/25',
  neoforge: 'bg-green-500/10 text-green-500 border-green-500/25',
  quilt: 'bg-purple-500/10 text-purple-400 border-purple-400/25',
  cleanroom: 'bg-yellow-500/10 text-yellow-400 border-yellow-400/25',
  babric: 'bg-amber-500/10 text-amber-400 border-amber-400/25',
}

/** 各资源列表的密度偏好（localStorage）：紧凑 / 详细 */
const MOD_VIEW_KEY = 'qomicex:mods-view-mode'
const RESOURCEPACKS_VIEW_KEY = 'qomicex:resourcepacks-view-mode'
const SHADERS_VIEW_KEY = 'qomicex:shaders-view-mode'
const DATAPACKS_VIEW_KEY = 'qomicex:datapacks-view-mode'

/** 侧边标签分组（渲染时经 instanceDetail.tabGroups.* 取译名） */
const TAB_GROUPS = { instance: 'instance', resources: 'resources', online: 'online' } as const

const TABS = [
  { id: 'overview', icon: Info, group: TAB_GROUPS.instance },
  { id: 'settings', icon: SlidersHorizontal, group: TAB_GROUPS.instance },
  { id: 'gamesettings', icon: Gamepad2, group: TAB_GROUPS.instance },
  { id: 'saves', icon: Save, group: TAB_GROUPS.instance },
  { id: 'screenshots', icon: Camera, group: TAB_GROUPS.instance },
  { id: 'mods', icon: Box, group: TAB_GROUPS.resources },
  { id: 'resourcepacks', icon: Package, group: TAB_GROUPS.resources },
  { id: 'shaderpacks', icon: Sun, group: TAB_GROUPS.resources },
  { id: 'datapacks', icon: Database, group: TAB_GROUPS.resources },
  { id: 'schematics', icon: PenTool, group: TAB_GROUPS.resources },
  { id: 'servers', icon: Server, group: TAB_GROUPS.online },
] as const

function isQuickPlaySupported(gameVersion: string | undefined | null): boolean {
  if (!gameVersion) return false
  const parts = gameVersion.split('.').map(Number)
  if (parts.length < 2) return false
  return parts[0] > 1 || (parts[0] === 1 && parts[1] >= 20)
}

type TabId = typeof TABS[number]['id']

function formatPlayTime(minutes: number, t: (k: string, p?: Record<string, string | number>) => string): string {
  if (minutes < 60) return t('instanceDetail.time.minutes', { count: minutes })
  const hours = Math.floor(minutes / 60)
  const mins = minutes % 60
  return mins > 0 ? t('instanceDetail.time.hoursMinutes', { hours, minutes: mins }) : t('instanceDetail.time.hours', { count: hours })
}

function formatDate(iso: string | null, t: (k: string, p?: Record<string, string | number>) => string, lang: string): string {
  if (!iso) return t('instanceDetail.time.never')
  const d = new Date(iso)
  const now = new Date()
  const diff = now.getTime() - d.getTime()
  if (diff < 60000) return t('instanceDetail.time.justNow')
  if (diff < 3600000) return t('instanceDetail.time.minutesAgo', { count: Math.floor(diff / 60000) })
  if (diff < 86400000) return t('instanceDetail.time.hoursAgo', { count: Math.floor(diff / 3600000) })
  return d.toLocaleDateString(lang, { month: 'short', day: 'numeric', year: d.getFullYear() !== now.getFullYear() ? 'numeric' : undefined })
}

function ConfirmDialog({ open, title, message, onConfirm, onCancel, loading }: {
  open: boolean
  title: string
  message: string
  onConfirm: () => void
  onCancel: () => void
  loading?: boolean
}) {
  const { t } = useI18n()
  return (
    <Dialog open={open} onClose={onCancel}>
      <DialogHeader onClose={onCancel}><DialogTitle>{title}</DialogTitle></DialogHeader>
      <DialogBody><p className="text-sm text-muted-foreground">{message}</p></DialogBody>
      <DialogFooter>
        <Button variant="outline" size="sm" onClick={onCancel}>{t('instanceDetail.confirm.cancel')}</Button>
        <Button size="sm" variant="destructive" onClick={onConfirm} disabled={loading}>{loading ? t('instanceDetail.confirm.deleting') : t('instanceDetail.confirm.delete')}</Button>
      </DialogFooter>
    </Dialog>
  )
}

/** 批量删除结果提示：全部成功报「已删除 N 个{type}」；有失败则报「完成 N 个，失败 M 个」并附失败名单（≤3 个时列出） */
function notifyBatchDeleteResult(
  notify: (message: string, type?: 'info' | 'error' | 'warning' | 'success') => void,
  t: (key: string, params?: Record<string, string | number>) => string,
  type: string,
  success: number,
  failed: string[],
): void {
  if (failed.length === 0) {
    notify(t('instanceDetail.batchDeleteDone', { count: success, type }), 'success')
    return
  }
  const failNames = failed.length <= 3 ? `：${failed.join('、')}` : ''
  notify(t('instanceDetail.batchDeleteResult', { success, failed: failed.length, failNames }), 'error')
}

/** 资源类型空状态：轻量、有层级（icon → 标题 → 描述 → 主操作），不占整页面积。 */
function ResourceEmptyState({ icon, title, description, actionLabel, onAction }: {
  icon: ReactNode
  title: string
  description: string
  actionLabel: string
  onAction: () => void
}) {
  return (
    <div className="flex flex-col items-center gap-2 px-4 py-10 text-center">
      <div className="flex h-10 w-10 items-center justify-center rounded-lg bg-muted text-muted-foreground/70">
        {icon}
      </div>
      <p className="text-sm font-medium text-foreground">{title}</p>
      <p className="max-w-sm text-xs text-muted-foreground">{description}</p>
      <Button size="sm" onClick={onAction} className="mt-1 gap-1.5 h-7 text-xs">
        <Download className="h-3.5 w-3.5" />{actionLabel}
      </Button>
    </div>
  )
}
/**
 * 存档同步状态提示。
 *
 * 只读展示，不提供开关（开关集中在设置页，避免两处入口状态不一致）：
 * - 未配置任何同步目标 → 提示去设置页配置；
 * - 本实例未参与存档同步 → 提示可在设置页勾选；
 * - 已参与 → 显示启用状态与上次同步时间。
 */
function SavesSyncStatus({ instanceId }: { instanceId: string }) {
  const { t } = useI18n()
  const providers = useSyncStore((s) => s.providers)
  const config = useSyncStore((s) => s.config)
  const loaded = useSyncStore((s) => s.config !== null)

  useEffect(() => {
    if (!loaded) void loadSyncConfig()
  }, [loaded])

  const hasProvider = providers.some((p) => p.enabled)
  const included = isSavesSynced(config?.instances, instanceId)
  const lastSync = providers
    .filter((p) => p.enabled && p.lastSyncAt)
    .map((p) => p.lastSyncAt as string)
    .sort()
    .pop()

  if (!loaded) return null

  if (!hasProvider) {
    return (
      <Tooltip
        content={t('instanceDetail.saves.syncNoProviderHint')}
        className="max-w-64 whitespace-normal leading-relaxed"
      >
        <Link
          to="/settings?tab=sync&section=targets"
          className="rounded px-1.5 py-0.5 text-[11px] text-muted-foreground underline decoration-dotted underline-offset-2 transition-colors hover:text-foreground"
        >
          {t('instanceDetail.saves.syncNoProvider')}
        </Link>
      </Tooltip>
    )
  }

  if (!included) {
    return (
      <Tooltip
        content={t('instanceDetail.saves.syncOffHint')}
        className="max-w-64 whitespace-normal leading-relaxed"
      >
        <Link
          to="/settings?tab=sync&section=saves"
          className="rounded bg-muted/40 px-1.5 py-0.5 text-[11px] text-muted-foreground underline decoration-dotted underline-offset-2 transition-colors hover:text-foreground"
        >
          {t('instanceDetail.saves.syncOff')}
        </Link>
      </Tooltip>
    )
  }

  return (
    <span className="flex items-center gap-1.5">
      <Tooltip
        content={t('instanceDetail.saves.syncOnHint')}
        className="max-w-64 whitespace-normal leading-relaxed"
      >
        <Link
          to="/settings?tab=sync&section=saves"
          className="flex items-center gap-1 rounded bg-primary/10 px-1.5 py-0.5 text-[11px] text-primary underline decoration-dotted underline-offset-2 transition-colors hover:bg-primary/20"
        >
          <Cloud className="h-3 w-3" />
          {t('instanceDetail.saves.syncOn')}
        </Link>
      </Tooltip>
      {lastSync && (
        <span className="text-[11px] text-muted-foreground">
          {t('instanceDetail.saves.syncLast', {
            time: new Date(lastSync).toLocaleDateString(),
          })}
        </span>
      )}
    </span>
  )
}

function SavesTab({ instanceId, gameDir, refreshKey, onRefresh: _onRefresh, onQuickJoinWorld, gameVersion, running }: { instanceId: string; gameDir: string; refreshKey: number; onRefresh: () => void; onQuickJoinWorld: (name: string) => void; gameVersion: string | undefined; running: boolean }) {
  const { t } = useI18n()
  const { notify } = useMessageBox()
  const [search, setSearch] = useState('')
  const [saves, setSaves] = useState<SaveMetadata[]>([])
  const [loading, setLoading] = useState(true)
  const [sortBy, setSortBy] = useState('name-asc')
  const [batchDeleteOpen, setBatchDeleteOpen] = useState(false)
  const [batchDeleting, setBatchDeleting] = useState(false)

  // 排序选项：仅使用 SaveMetadata 真实存在的字段（name / lastPlayed）
  const SORT_OPTIONS = [
    { key: 'name-asc', label: t('instanceDetail.mods.sortNameAsc') },
    { key: 'name-desc', label: t('instanceDetail.mods.sortNameDesc') },
    { key: 'time-desc', label: t('instanceDetail.mods.sortTimeDesc') },
    { key: 'time-asc', label: t('instanceDetail.mods.sortTimeAsc') },
  ]

  // 顺序约束：filtered 只依赖 state，必须排在 useListSelection 之前——
  // 否则 load() 里引用的 setSelected 会在渲染期被提升访问（TDZ ReferenceError，tsc 不报）。
  const filtered = useMemo(() => {
    const q = search.toLowerCase()
    const result = q ? saves.filter(s => s.name.toLowerCase().includes(q)) : [...saves]
    result.sort((a, b) => {
      if (sortBy === 'name-asc') return a.name.localeCompare(b.name)
      if (sortBy === 'name-desc') return b.name.localeCompare(a.name)
      if (sortBy === 'time-desc') return b.lastPlayed - a.lastPlayed
      if (sortBy === 'time-asc') return a.lastPlayed - b.lastPlayed
      return 0
    })
    return result
  }, [saves, search, sortBy])

  const { selected, setSelected, selectMode, setSelectMode, toggleSelect, handleDragSelect, clear, selectAll } = useListSelection(filtered, (s) => s.filePath)
  const savesAnimRef = useAnimatedList<HTMLDivElement>([filtered.length, loading], { y: 10 })

  const load = useCallback(async () => {
    setSelected(new Set())
    setLoading(true)
    try { const data = await getSavesMetadata(instanceId); setSaves(data) }
    catch (e) {
      setSaves([])
      notify(t('instanceDetail.saves.loadFailed', { error: e instanceof ApiError ? e.displayMessage : t('instanceDetail.mods.unknownError') }), 'error')
    }
    setLoading(false)
  }, [instanceId, notify, t, setSelected])

  useEffect(() => { load() }, [load, refreshKey])

  const handleBatchDelete = useCallback(async () => {
    setBatchDeleting(true)
    const names = Array.from(selected).map(fp => fp.replace(/\\/g, '/').split('/').pop()!).filter(Boolean)
    const failed: string[] = []
    try {
      const { deleteSave } = await import('../api/instance-files.ts')
      for (const name of names) {
        try { await deleteSave(instanceId, name) } catch { failed.push(name) }
      }
    } catch (e) {
      logError('instance.batchDelete', e)
      // 外层失败（典型为动态导入 API 失败）时一项都未执行，全部计为失败，避免谎报成功
      failed.push(...names.filter(n => !failed.includes(n)))
    }
    notifyBatchDeleteResult(notify, t, t('instanceDetail.saves.type'), names.length - failed.length, failed)
    setSelected(new Set())
    setBatchDeleteOpen(false)
    setBatchDeleting(false)
    load()
  }, [instanceId, selected, load, notify, t, setSelected])

  return (
    <SettingSection title={saves.length > 0 ? `${t('instanceDetail.tabs.saves')} (${saves.length})` : t('instanceDetail.tabs.saves')} icon={<Save className="h-4 w-4" />} action={<SavesSyncStatus instanceId={instanceId} />}>
        <div className="mb-3 flex items-center justify-between gap-3 px-4 py-3">
          <div className="flex items-center gap-2 flex-1 max-w-sm">
            <div className="relative flex-1">
              <Search className="absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t('instanceDetail.saves.search')} className="h-8 pl-8 text-xs" />
            </div>
          </div>
          <div className="flex items-center gap-2">
            <Select value={sortBy} onChange={setSortBy} className="w-32 shrink-0">
              {SORT_OPTIONS.map((item) => (
                <SelectOption key={item.key} value={item.key}>{item.label}</SelectOption>
              ))}
            </Select>
            {/* 多选入口：显式进入批量选择模式（鼠标用户的发现入口，等价于 Ctrl+点击） */}
            <Tooltip content={t('instanceDetail.mods.selectMode')}>
              <button
                onClick={() => setSelectMode(v => !v)}
                aria-label={t('instanceDetail.mods.selectMode')}
                aria-pressed={selectMode}
                className={cn('flex h-7 w-7 items-center justify-center rounded-md border transition-colors', selectMode ? 'border-primary/30 bg-primary/10 text-primary' : 'border-input text-muted-foreground hover:bg-accent hover:text-foreground')}
              >
                <ListChecks className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
            <Button size="sm" variant="ghost" onClick={() => openFolder(gameDir + '/saves').catch((e) => { logError('instance.openFolder', e, { path: gameDir + '/saves' }); notify(t('dialogs.common.openFailed'), 'error') })} className="gap-1.5 h-7 text-xs">
              <FolderOpen className="h-3.5 w-3.5" />{t('instanceDetail.openFolder')}
            </Button>
          </div>
        </div>
        <ContentTransition loading={loading} skeleton={
          <div className="flex items-center justify-center gap-2 px-4 py-8 text-sm text-muted-foreground">
            <RotateCw className="h-4 w-4 animate-spin" />{t('instanceDetail.loading')}
          </div>
        }>
        {filtered.length === 0 ? (
          <div className="py-8 text-center text-sm text-muted-foreground">
            {search ? t('instanceDetail.saves.noMatch') : t('instanceDetail.saves.empty')}
          </div>
        ) : (
          <DragSelectArea onSelect={handleDragSelect}>
            <div ref={savesAnimRef} className="flex flex-col gap-2 p-4">
              {filtered.map((save) => (
                <div key={save.filePath} data-key={save.filePath} data-select-item={save.filePath}>
                  <SaveCard save={save} instanceId={instanceId} onRefresh={load} selected={selected.has(save.filePath)} selectMode={selectMode} onSelect={(e) => toggleSelect(save.filePath, e.shiftKey, e.ctrlKey)} onQuickJoin={isQuickPlaySupported(gameVersion) ? () => onQuickJoinWorld(save.name) : undefined} running={running} />
                </div>
              ))}
            </div>
          </DragSelectArea>
        )}
        </ContentTransition>
      <I18nBatchToolbar
        selectedCount={selected.size}
        onClear={clear}
        onSelectAll={selectAll}
      >
        <Button variant="destructive" size="sm" onClick={() => setBatchDeleteOpen(true)}>
          <Trash2 className="h-3.5 w-3.5" />
          {t('instanceDetail.deleteSelected', { count: selected.size })}
        </Button>
      </I18nBatchToolbar>
      <Dialog open={batchDeleteOpen} onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
        <DialogHeader onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
          <DialogTitle>{t('instanceDetail.batchDeleteTitle', { type: t('instanceDetail.saves.type') })}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <p className="text-sm text-muted-foreground">{t('instanceDetail.batchDeleteConfirm', { count: selected.size, type: t('instanceDetail.saves.type') })}</p>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" size="sm" onClick={() => setBatchDeleteOpen(false)} disabled={batchDeleting}>{t('instanceDetail.confirm.cancel')}</Button>
          <Button size="sm" variant="destructive" onClick={handleBatchDelete} disabled={batchDeleting}>
            {batchDeleting ? t('instanceDetail.confirm.deleting') : t('instanceDetail.confirm.delete')}
          </Button>
        </DialogFooter>
      </Dialog>
    </SettingSection>
  )
}

function ScreenshotsTab({ instanceId, gameDir, refreshKey, onRefresh: _onRefresh }: { instanceId: string; gameDir: string; refreshKey: number; onRefresh: () => void }) {
  const { t } = useI18n()
  const { notify } = useMessageBox()
  const [search, setSearch] = useState('')
  const [screenshots, setScreenshots] = useState<ScreenshotMetadata[]>([])
  const [loading, setLoading] = useState(true)
  const [sortBy, setSortBy] = useState('name-asc')
  const [batchDeleteOpen, setBatchDeleteOpen] = useState(false)
  const [batchDeleting, setBatchDeleting] = useState(false)

  // 排序选项：仅使用 ScreenshotMetadata 真实存在的字段（fileName / createdAt / fileSize）
  const SORT_OPTIONS = [
    { key: 'name-asc', label: t('instanceDetail.mods.sortNameAsc') },
    { key: 'name-desc', label: t('instanceDetail.mods.sortNameDesc') },
    { key: 'time-desc', label: t('instanceDetail.mods.sortTimeDesc') },
    { key: 'time-asc', label: t('instanceDetail.mods.sortTimeAsc') },
    { key: 'size-desc', label: t('instanceDetail.mods.sortSizeDesc') },
    { key: 'size-asc', label: t('instanceDetail.mods.sortSizeAsc') },
  ]

  // 顺序约束：filtered 只依赖 state，必须排在 useListSelection 之前（详见 SavesTab 注释）
  const filtered = useMemo(() => {
    const q = search.toLowerCase()
    const result = q ? screenshots.filter(s => s.fileName.toLowerCase().includes(q)) : [...screenshots]
    result.sort((a, b) => {
      if (sortBy === 'name-asc') return a.fileName.localeCompare(b.fileName)
      if (sortBy === 'name-desc') return b.fileName.localeCompare(a.fileName)
      if (sortBy === 'time-desc') return b.createdAt.localeCompare(a.createdAt)
      if (sortBy === 'time-asc') return a.createdAt.localeCompare(b.createdAt)
      if (sortBy === 'size-desc') return b.fileSize - a.fileSize
      if (sortBy === 'size-asc') return a.fileSize - b.fileSize
      return 0
    })
    return result
  }, [screenshots, search, sortBy])

  const { selected, setSelected, selectMode, setSelectMode, toggleSelect, handleDragSelect, clear, selectAll } = useListSelection(filtered, (s) => s.filePath)
  const screenshotsAnimRef = useAnimatedList<HTMLDivElement>([filtered.length, loading], { y: 10 })

  const load = useCallback(async () => {
    setSelected(new Set())
    setLoading(true)
    try { const data = await getScreenshotsMetadata(instanceId); setScreenshots(data) }
    catch (e) {
      setScreenshots([])
      notify(t('instanceDetail.screenshots.loadFailed', { error: e instanceof ApiError ? e.displayMessage : t('instanceDetail.mods.unknownError') }), 'error')
    }
    setLoading(false)
  }, [instanceId, notify, t, setSelected])

  useEffect(() => { load() }, [load, refreshKey])

  const handleBatchDelete = useCallback(async () => {
    setBatchDeleting(true)
    const names = Array.from(selected).map(fp => screenshots.find(s => s.filePath === fp)?.fileName).filter((n): n is string => !!n)
    const failed: string[] = []
    try {
      const { deleteScreenshot } = await import('../api/instance-files.ts')
      for (const name of names) {
        try { await deleteScreenshot(instanceId, name) } catch { failed.push(name) }
      }
    } catch (e) {
      logError('instance.batchDelete', e)
      // 外层失败（典型为动态导入 API 失败）时一项都未执行，全部计为失败，避免谎报成功
      failed.push(...names.filter(n => !failed.includes(n)))
    }
    notifyBatchDeleteResult(notify, t, t('instanceDetail.screenshots.type'), names.length - failed.length, failed)
    setSelected(new Set())
    setBatchDeleteOpen(false)
    setBatchDeleting(false)
    load()
  }, [instanceId, selected, screenshots, load, notify, t, setSelected])

  return (
    <SettingSection title={screenshots.length > 0 ? `${t('instanceDetail.tabs.screenshots')} (${screenshots.length})` : t('instanceDetail.tabs.screenshots')} icon={<Camera className="h-4 w-4" />}>
        <div className="mb-3 flex items-center justify-between gap-3 px-4 py-3">
          <div className="flex items-center gap-2 flex-1 max-w-sm">
            <div className="relative flex-1">
              <Search className="absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t('instanceDetail.screenshots.search')} className="h-8 pl-8 text-xs" />
            </div>
          </div>
          <div className="flex items-center gap-2">
            <Select value={sortBy} onChange={setSortBy} className="w-32 shrink-0">
              {SORT_OPTIONS.map((item) => (
                <SelectOption key={item.key} value={item.key}>{item.label}</SelectOption>
              ))}
            </Select>
            {/* 多选入口：显式进入批量选择模式（鼠标用户的发现入口，等价于 Ctrl+点击） */}
            <Tooltip content={t('instanceDetail.mods.selectMode')}>
              <button
                onClick={() => setSelectMode(v => !v)}
                aria-label={t('instanceDetail.mods.selectMode')}
                aria-pressed={selectMode}
                className={cn('flex h-7 w-7 items-center justify-center rounded-md border transition-colors', selectMode ? 'border-primary/30 bg-primary/10 text-primary' : 'border-input text-muted-foreground hover:bg-accent hover:text-foreground')}
              >
                <ListChecks className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
            <Button size="sm" variant="ghost" onClick={() => openFolder(gameDir + '/screenshots').catch((e) => { logError('instance.openFolder', e, { path: gameDir + '/screenshots' }); notify(t('dialogs.common.openFailed'), 'error') })} className="gap-1.5 h-7 text-xs">
              <FolderOpen className="h-3.5 w-3.5" />{t('instanceDetail.openFolder')}
            </Button>
          </div>
        </div>
        <ContentTransition loading={loading} skeleton={
          <div className="grid grid-cols-1 gap-3 p-4 sm:grid-cols-2">
            {Array.from({ length: 6 }).map((_, i) => (
              <Skeleton key={i} className="glass-surface rounded-xl border border-border/60 bg-card/95 overflow-hidden">
                <div className="aspect-video bg-foreground/10" />
                <div className="p-3 space-y-2">
                  <div className="h-3 w-2/3 rounded bg-foreground/10" />
                  <div className="h-2.5 w-1/3 rounded bg-foreground/10" />
                </div>
              </Skeleton>
            ))}
          </div>
        }>
        {filtered.length === 0 ? (
          <div className="py-8 text-center text-sm text-muted-foreground">
            {search ? t('instanceDetail.screenshots.noMatch') : t('instanceDetail.screenshots.empty')}
          </div>
        ) : (
          <DragSelectArea onSelect={handleDragSelect}>
            <div ref={screenshotsAnimRef} className="grid grid-cols-1 sm:grid-cols-2 gap-3 p-4">
              {filtered.map((s) => (
                <div key={s.filePath} data-key={s.filePath} data-select-item={s.filePath}>
                  <ScreenshotCard screenshot={s} instanceId={instanceId} onRefresh={load} selected={selected.has(s.filePath)} selectMode={selectMode} onSelect={(e) => toggleSelect(s.filePath, e.shiftKey, e.ctrlKey)} />
                </div>
              ))}
            </div>
          </DragSelectArea>
        )}
        </ContentTransition>
      <I18nBatchToolbar
        selectedCount={selected.size}
        onClear={clear}
        onSelectAll={selectAll}
      >
        <Button variant="destructive" size="sm" onClick={() => setBatchDeleteOpen(true)}>
          <Trash2 className="h-3.5 w-3.5" />
          {t('instanceDetail.deleteSelected', { count: selected.size })}
        </Button>
      </I18nBatchToolbar>
      <Dialog open={batchDeleteOpen} onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
        <DialogHeader onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
          <DialogTitle>{t('instanceDetail.batchDeleteTitle', { type: t('instanceDetail.screenshots.type') })}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <p className="text-sm text-muted-foreground">{t('instanceDetail.batchDeleteConfirm', { count: selected.size, type: t('instanceDetail.screenshots.type') })}</p>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" size="sm" onClick={() => setBatchDeleteOpen(false)} disabled={batchDeleting}>{t('instanceDetail.confirm.cancel')}</Button>
          <Button size="sm" variant="destructive" onClick={handleBatchDelete} disabled={batchDeleting}>
            {batchDeleting ? t('instanceDetail.confirm.deleting') : t('instanceDetail.confirm.delete')}
          </Button>
        </DialogFooter>
      </Dialog>
    </SettingSection>
  )
}

function ModsTab({ instanceId, gameVersion, loader, gameDir, refreshKey, onRefresh: _onRefresh }: {
  instanceId: string
  gameVersion?: string
  loader?: string
  gameDir: string
  refreshKey: number
  onRefresh: () => void
}) {
  const navigate = useNavigate()
  const { notify } = useMessageBox()
  const { t, lang } = useI18n()
  const [search, setSearch] = useState('')
  const [mods, setMods] = useState<ModMetadata[]>([])
  const [loading, setLoading] = useState(true)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [loadProgress, setLoadProgress] = useState<{ current: number; total: number } | null>(null)
  const showSkeleton = useDelayedFlag(loading)
  const [versionDialogMod, setVersionDialogMod] = useState<ModMetadata | null>(null)
  const [updateDialogOpen, setUpdateDialogOpen] = useState(false)
  const [updates, setUpdates] = useState<ModUpdateEntry[]>([])
  // 蓝点标记 / updatable 筛选 / ModCard 右键更新，均由 updates 派生
  const updateFileNames = useMemo(() => new Set(updates.map(u => u.fileName)), [updates])
  const updateMap = useMemo(() => new Map(updates.map(u => [u.fileName, u])), [updates])

  /**
   * 缺失强制依赖（issue #165）：key = fileName。
   * 判定需要全列表视角（依赖是否被别的 mod 提供），故在父级统一计算后下传卡片。
   * 严格口径：只有启用中的 mod 才算「已提供」——见 lib/modDependencies.ts。
   * 传入实例加载器：Connector 的 Fabric 别名只在 Forge/NeoForge 实例生效。
   */
  const missingDepsMap = useMemo(() => computeMissingDependencies(mods, loader), [mods, loader])

  const [filterType, setFilterType] = useState('all')
  const [sortBy, setSortBy] = useState('name-asc')
  // 列表模式（紧凑 / 详细），持久化到 localStorage。
  // 默认紧凑：日常管理场景，一屏可见更多 Mod（产品定为默认）。
  const [modViewMode, setModViewMode] = useState<ModViewMode>(() => {
    try { return localStorage.getItem(MOD_VIEW_KEY) === 'detailed' ? 'detailed' : 'compact' } catch { return 'compact' }
  })
  const changeModViewMode = useCallback((mode: ModViewMode) => {
    setModViewMode(mode)
    try { localStorage.setItem(MOD_VIEW_KEY, mode) } catch { /* 忽略隐私模式写入失败 */ }
  }, [])

  const FILTER_OPTIONS = [
    { key: 'all', label: t('instanceDetail.mods.filterAll'), icon: List },
    { key: 'active', label: t('instanceDetail.mods.enable'), icon: Check },
    { key: 'disabled', label: t('instanceDetail.mods.disable'), icon: Ban },
    { key: 'updatable', label: t('instanceDetail.mods.updatable'), icon: ArrowUp },
    { key: 'duplicate', label: t('instanceDetail.mods.duplicate'), icon: CopyPlus },
    { key: 'missing-deps', label: t('instanceDetail.mods.missingDeps'), icon: TriangleAlert },
  ]
  const SORT_OPTIONS = [
    { key: 'name-asc', label: t('instanceDetail.mods.sortNameAsc') },
    { key: 'name-desc', label: t('instanceDetail.mods.sortNameDesc') },
    { key: 'time-desc', label: t('instanceDetail.mods.sortTimeDesc') },
    { key: 'time-asc', label: t('instanceDetail.mods.sortTimeAsc') },
    { key: 'size-desc', label: t('instanceDetail.mods.sortSizeDesc') },
    { key: 'size-asc', label: t('instanceDetail.mods.sortSizeAsc') },
  ]

  // 各筛选桶的数量（在搜索之后、筛选之前统计，随搜索实时收窄）。
  // 搜索匹配规则与下方 filtered 保持一致。
  const filterCounts = useMemo(() => {
    const q = search.toLowerCase()
    const matchCnName = lang.startsWith('zh')
    let base = mods
    if (q) base = base.filter(m =>
      m.name.toLowerCase().includes(q) ||
      (matchCnName && m.chineseName?.toLowerCase().includes(q)) ||
      m.fileName.toLowerCase().includes(q)
    )
    const activeCount = base.filter(m => m.active).length
    const seen = new Map<string, number>()
    base.forEach(m => seen.set(m.name.toLowerCase(), (seen.get(m.name.toLowerCase()) ?? 0) + 1))
    return {
      all: base.length,
      active: activeCount,
      disabled: base.length - activeCount,
      updatable: base.filter(m => updateFileNames.has(m.fileName)).length,
      duplicate: base.filter(m => (seen.get(m.name.toLowerCase()) ?? 0) > 1).length,
      'missing-deps': base.filter(m => missingDepsMap.has(m.fileName)).length,
    } as Record<string, number>
  }, [mods, search, updateFileNames, lang, missingDepsMap])

  const [selected, setSelected] = useState<Set<string>>(new Set())
  const [batchConfirm, setBatchConfirm] = useState<{ type: 'enable' | 'disable' | 'delete' } | null>(null)
  const [batchProcessing, setBatchProcessing] = useState(false)
  const [updatingMods, setUpdatingMods] = useState(false)
  /** 远程信息反查（enrich）进行中：列表顶部显示加载提示 */
  const [enriching, setEnriching] = useState(false)

  /**
   * 请求序号：`loadMods` 每次调用递增，只有「最新一次」的响应允许写入列表与缓存。
   * 删除后立刻刷新时，先前发出的请求（或切换实例后旧实例的响应）可能更晚返回，
   * 若无此保护会把已删除的行、甚至旧实例的列表重新写回来。
   */
  const loadModsSeqRef = useRef(0)
  /**
   * enrichment 所有权序号：每轮 `applyEnrich` 递增。仅「最新一轮」允许复位
   * `enriching`，否则被取代的旧轮次收尾时会把新轮的「远程信息加载中」提前清掉。
   */
  const enrichSeqRef = useRef(0)

  const loadMods = useCallback(async () => {
    const seq = ++loadModsSeqRef.current
    const isStale = () => seq !== loadModsSeqRef.current
    setSelected(new Set())
    setLoadError(null)
    // 新的加载立即接管 enriching 指示器：本次若在 getModsMetadata 阶段就失败
    // （根本不会走到 applyEnrich），也不会让上一轮残留的提示永久挂在界面上。
    setEnriching(false)
    const cacheKey = `api-instance-${instanceId}-mods`
    // enrich 合并（两段式第二步）：异步反查远程 id/图标，合并后回写缓存，
    // 使缓存命中场景（30s 内重复打开）也能拿到远程信息。
    const applyEnrich = async () => {
      const enrichSeq = ++enrichSeqRef.current
      setEnriching(true)
      try {
        const entries = await enrichMods(instanceId)
        // 反查期间已有更新的 loadMods：本次 enrichment 结果作废，不回写列表与缓存
        if (isStale()) return
        const map = new Map(entries.map(e => [e.fileName, e]))
        setMods(prev => {
          if (isStale()) return prev
          const next = prev.map(m => {
            const e = map.get(m.fileName)
            if (!e) return m
            return {
              ...m,
              name: e.name ?? m.name,
              curseForgeId: e.curseForgeId ?? m.curseForgeId,
              modrinthId: e.modrinthId ?? m.modrinthId,
              modrinthVersionId: e.modrinthVersionId ?? m.modrinthVersionId,
              curseForgeFileId: e.curseForgeFileId ?? m.curseForgeFileId,
              source: e.source ?? m.source,
              iconUrl: e.iconUrl ?? m.iconUrl,
              chineseName: e.chineseName ?? m.chineseName,
              mcmodId: e.mcmodId ?? m.mcmodId,
            }
          })
          cacheSet(cacheKey, next)
          return next
        })
      } catch { /* 反查失败不影响列表 */ }
      finally {
        // 仅当本次 enrichment 仍是最新一轮时才复位：过期轮次不得清掉新轮的指示器。
        if (enrichSeq === enrichSeqRef.current) setEnriching(false)
      }
    }
    const fresh = cacheFresh<ModMetadata[]>(cacheKey)
    if (fresh) { setMods(fresh); setLoading(false); void applyEnrich(); return }
    const stale = cacheGet<ModMetadata[]>(cacheKey)
    if (stale) { setMods(stale); setLoading(false) }
    setLoading(true)
    setLoadProgress(null)
    // 轮询句柄提到 try 之外：任何退出路径（含提前 return 的过期响应）都要清掉，
    // 否则本函数的 finally 之前 return 会让 300ms 轮询永久泄漏。
    let pollId: ReturnType<typeof setInterval> | undefined
    try {
      // 两条进度通道同样要受序号保护：否则过期请求会用旧实例/旧一轮的进度
      // 覆盖当前显示的进度。
      getModsCount(instanceId).then(count => {
        if (isStale()) return
        setLoadProgress({ current: 0, total: count })
      }).catch(() => {})
      pollId = setInterval(async () => {
        try {
          const p = await getModsProgress(instanceId)
          if (isStale()) return
          if (p) setLoadProgress(p)
        } catch {
          // 300ms 轮询：单个周期失败就保留上一次的进度，下一周期还会重试，
          // 属预期降级路径。刻意不记日志——否则后端瞬时抖动会让控制台每 300ms 刷一条。
        }
      }, 300)
      const data = await getModsMetadata(instanceId)
      // 过期响应：丢弃 setMods / cacheSet / setLoading，避免旧列表覆盖新状态
      if (isStale()) return
      setLoadProgress(null)
      setMods(data)
      cacheSet(cacheKey, data)
      void applyEnrich()
    } catch (e) {
      if (isStale()) return
      logError('instance.loadMods', e, { gameDir })
      setMods([])
      setLoadError(e instanceof Error ? e.message : String(e))
    } finally {
      if (pollId !== undefined) clearInterval(pollId)
      if (!isStale()) setLoading(false)
    }
  }, [instanceId, gameDir])

  /**
   * 统一的「失效后重载」：单卡片删除与批量操作共用同一条刷新路径。
   * 必须先 `cacheInvalidate` 再 `loadMods`——`loadMods` 会优先读 30s TTL 缓存，
   * 不过期的话重载会直接命中旧列表，删除的行原样回来（issue #140 的根因）。
   */
  const refreshMods = useCallback(async () => {
    cacheInvalidate(`api-instance-${instanceId}-mods`)
    await loadMods()
  }, [instanceId, loadMods])

  // 安装/更新完成后 quickInstall 会失效已安装索引并广播：刷新当前模组列表，避免停留在安装前结果。
  useEffect(() => subscribeInstalledMods(instanceId, () => { void refreshMods() }), [instanceId, refreshMods])

  /**
   * 启禁 Mod 的实现是磁盘重命名（`{name}` ↔ `{name}.disabled`，见后端 `enable_mod`/
   * `disable_mod`），而以文件名为键的派生状态（已选集合、更新条目）不会自动跟着改。
   * 不同步会导致：该行因 key 变化丢失选中态，批量工具栏却仍按旧计数显示，
   * 后续批量启用/禁用/删除/更新会针对一个已不存在的文件名执行（静默无效）。
   */
  const renameKey = useCallback((fileName: string): string => {
    return /\.disabled$/i.test(fileName)
      ? fileName.slice(0, -'.disabled'.length)
      : fileName + '.disabled'
  }, [])

  const toggleModLocal = useCallback((fileName: string) => {
    const renamed = renameKey(fileName)
    setMods(prev => prev.map(m => {
      if (m.fileName !== fileName) return m
      return { ...m, fileName: renamed, active: !m.active }
    }))
    // 选择集合换键（保持该行的选中态，而不是丢掉）
    setSelected(prev => {
      if (!prev.has(fileName)) return prev
      const next = new Set(prev)
      next.delete(fileName)
      next.add(renamed)
      return next
    })
    // 更新条目同样换键：否则「可更新」筛选/蓝点标记会指向旧文件名
    setUpdates(prev => prev.map(u => (u.fileName === fileName ? { ...u, fileName: renamed } : u)))
  }, [renameKey])

  useEffect(() => {
    loadMods()
  }, [loadMods, refreshKey])

  // 列表加载后自动检查模组更新（受独立 6h 缓存门控）：
  // update-cache 读取最近一次结果并标记；仅当缓存缺失/过期时才联网检查。
  // 按钮打开 ModUpdateDialog 走 force=true（强制联网），不受本处门控影响。
  const updateCheckRanRef = useRef('')
  useEffect(() => {
    if (loading || mods.length === 0) return
    const key = `${instanceId}-${refreshKey}`
    if (updateCheckRanRef.current === key) return
    updateCheckRanRef.current = key
    void (async () => {
      try {
        const cache = await getModUpdatesCache(instanceId)
        setUpdates(cache.updates)
        if (!cache.stale) return
        notify(t('instanceDetail.mods.checkingUpdates'), 'info')
        const updates = await checkModUpdates(instanceId)
        setUpdates(updates)
        if (updates.length) notify(t('instanceDetail.mods.foundUpdates', { count: updates.length }), 'success')
      } catch { /* 检查失败静默 */ }
    })()
  }, [loading, mods.length, instanceId, refreshKey, notify, t])

  const filtered = useMemo(() => {
    let result = [...mods]
    const q = search.toLowerCase()
    // 中文环境匹配中文名；非中文环境仅英文名（ENH-05）
    const matchCnName = lang.startsWith('zh')
    if (q) result = result.filter(m =>
      m.name.toLowerCase().includes(q) ||
      (matchCnName && m.chineseName?.toLowerCase().includes(q)) ||
      m.fileName.toLowerCase().includes(q)
    )
    if (filterType === 'active') result = result.filter(m => m.active)
    else if (filterType === 'disabled') result = result.filter(m => !m.active)
    else if (filterType === 'updatable') result = result.filter(m => updateFileNames.has(m.fileName))
    else if (filterType === 'duplicate') {
      const seen = new Map<string, number>()
      result.forEach(m => seen.set(m.name.toLowerCase(), (seen.get(m.name.toLowerCase()) ?? 0) + 1))
      result = result.filter(m => (seen.get(m.name.toLowerCase()) ?? 0) > 1)
    }
    else if (filterType === 'missing-deps') result = result.filter(m => missingDepsMap.has(m.fileName))
    result.sort((a, b) => {
      if (sortBy === 'name-asc') return a.name.localeCompare(b.name)
      if (sortBy === 'name-desc') return b.name.localeCompare(a.name)
      if (sortBy === 'time-desc') return (b.lastModified ?? '').localeCompare(a.lastModified ?? '')
      if (sortBy === 'time-asc') return (a.lastModified ?? '').localeCompare(b.lastModified ?? '')
      if (sortBy === 'size-desc') return (b.fileSize ?? 0) - (a.fileSize ?? 0)
      if (sortBy === 'size-asc') return (a.fileSize ?? 0) - (b.fileSize ?? 0)
      return 0
    })
    return result
  }, [mods, search, filterType, sortBy, updateFileNames, lang, missingDepsMap])

  /** 缺失依赖的模组数（顶部汇总横幅用），与筛选桶计数口径一致。 */
  const missingDepsCount = missingDepsMap.size
  /** 缺失依赖一键补充（issue #582）：所有启用模组声明的缺失依赖按 modId 去重。 */
  const missingDepCandidates = useMemo(
    () => collectMissingDepCandidates(missingDepsMap.values()),
    [missingDepsMap],
  )
  const [missingDepsDialogOpen, setMissingDepsDialogOpen] = useState(false)

  const depSearchSeqRef = useRef(0)

  /**
   * 「去下载前置」（issue #165 / #373）：依赖只给 mod id，而 id 往往就是平台 slug。
   * 先用 slug 精确查（Modrinth `/project/{slug}`、CurseForge `slug=`），命中直接进工程详情；
   * 查不到再用**英文名**兜底（中文名平台搜不到），最后退回 id。
   * 源回退：Modrinth 优先，无结果再 CurseForge（EpicFight 生态的前置大多只在 CurseForge）。
   * 预检有总时限：超时/失败都按原行为直接跳搜索页，点击不能没有响应。
   */
  const openDependencySearch = useCallback(async (depModId: string) => {
    const seq = ++depSearchSeqRef.current
    const isCurrent = () => seq === depSearchSeqRef.current
    const loaderKey = loader?.toLowerCase() || undefined
    const baseParams = () => {
      const params = new URLSearchParams()
      params.set('category', 'mod')
      if (gameVersion) params.set('gameVersion', gameVersion)
      if (loaderKey) params.set('loader', loaderKey)
      if (instanceId) params.set('instanceId', instanceId)
      return params
    }

    const hit = await withTimeout((async () => {
      // 依赖 id 常见下划线写法，平台 slug 用连字符（`epicfight_awaken` → `epicfight-awaken`）。
      const slugs = depModId.includes('_') ? [depModId, depModId.replace(/_/g, '-')] : [depModId]
      for (const source of ['modrinth', 'curseforge']) {
        for (const slug of slugs) {
          const found = await resolveResourceSlug({
            source,
            slug,
            category: 'mod',
            gameVersion: gameVersion || undefined,
            loader: loaderKey,
          }).catch(() => null)
          if (found) return found
        }
      }
      return null
    })(), DEP_SEARCH_TIMEOUT_MS)
    // 期间用户又点了别的依赖或已离开：旧结果不能抢走当前目标
    if (!isCurrent()) return
    if (hit) {
      const params = baseParams()
      params.set('source', hit.source)
      params.set('from', 'instance')
      navigate(`/resource-center/${encodeURIComponent(hit.id)}?${params.toString()}&expandBody=1`)
      return
    }

    const target = await withTimeout((async () => {
      const { cnName } = await lookupChineseEntry(depModId)
      const keyword = englishNameFromCn(cnName) || depModId
      const query = {
        category: 'mod',
        keyword,
        pageSize: 1,
        gameVersion: gameVersion || undefined,
        loader: loaderKey,
      }
      let source = 'modrinth'
      try {
        if ((await searchResources({ ...query, source })).total === 0) {
          const cf = await searchResources({ ...query, source: 'curseforge' })
          if (cf.total > 0) source = 'curseforge'
        }
      } catch {
        // 预检失败按原行为走 Modrinth；搜索页自己会展示错误
      }
      return { keyword, source }
    })(), DEP_SEARCH_TIMEOUT_MS)
    if (!isCurrent()) return
    const params = baseParams()
    params.set('keyword', target?.keyword ?? depModId)
    params.set('source', target?.source ?? 'modrinth')
    navigate(`/resource-center?${params.toString()}`)
  }, [navigate, gameVersion, loader, instanceId])

  // 依赖含 modViewMode：切换模式时重新播放入场动画（Instances.tsx 的 grid/list 同此做法）
  const modsAnimRef = useAnimatedList<HTMLDivElement>([filtered.length, loading, modViewMode], { y: 12, scale: 0.95 })

  const lastClickedRef = useRef(-1)
  const toggleSelect = useCallback((fileName: string, shift?: boolean, ctrl?: boolean) => {
    const index = filtered.findIndex(m => m.fileName === fileName)
    if (index === -1) return
    // Ctrl/Shift 点击即「多选意图」→ 进入选择模式（复选框常驻）。
    // 普通单击只选中该行（该行复选框因 selected 而显示），不把整列表变成小方框阵列。
    if (shift || ctrl) setManualSelectMode(true)
    const prevLastClicked = lastClickedRef.current
    setSelected(prev => {
      const next = new Set(prev)
      if (shift && prevLastClicked >= 0) {
        const start = Math.min(prevLastClicked, index)
        const end = Math.max(prevLastClicked, index)
        for (let i = start; i <= end; i++)
          next.add(filtered[i].fileName)
      } else if (ctrl) {
        if (next.has(fileName)) next.delete(fileName); else next.add(fileName)
      } else {
        next.clear()
        next.add(fileName)
      }
      return next
    })
    lastClickedRef.current = index
  }, [filtered])

  // 批量选择模式（复选框常驻）。只由「显式多选意图」进入：工具栏按钮、Ctrl/Shift 点击、Ctrl+A。
  // 不用 selected.size > 0 推导——否则单击一行会让整列表立刻布满复选框，回到「后台管理系统感」。
  // 单击选中的那一行，其复选框因自身 selected 而显示（见 ModCard）。
  const [manualSelectMode, setManualSelectMode] = useState(false)
  // 统一不变量：选中项为空 ⇒ 退出选择模式（与 useListSelection / 工具栏「取消选择」一致）。
  // 覆盖工具栏 onClear、Ctrl 取消最后一项、批量操作完成后三条路径。
  useEffect(() => {
    if (selected.size === 0) setManualSelectMode(false)
  }, [selected])
  const selectMode = manualSelectMode

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null
      // 输入框内不劫持：搜索框里的 Ctrl+A 应选中文本、Esc 应交给输入框自身处理
      const inInput = !!el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable)
      // Ctrl/Cmd+A 全选（仅本 tab 挂载时生效；TabContent 非激活即卸载，不会跨 tab 干扰）
      if ((e.ctrlKey || e.metaKey) && (e.key === 'a' || e.key === 'A')) {
        if (inInput) return
        e.preventDefault()
        setManualSelectMode(true)
        setSelected(new Set(filtered.map(m => m.fileName)))
        return
      }
      // Esc 退出批量选择（清空选中 + 关闭常驻复选框）
      if (e.key === 'Escape' && !inInput) {
        setSelected(new Set())
        setManualSelectMode(false)
      }
    }
    document.addEventListener('keydown', onKeyDown)
    return () => document.removeEventListener('keydown', onKeyDown)
  }, [filtered])

  const handleBatchAction = useCallback(async () => {
    if (!batchConfirm) return
    setBatchProcessing(true)
    const names = Array.from(selected)
    try {
      if (batchConfirm.type === 'enable') await batchEnableMods(instanceId, names)
      else if (batchConfirm.type === 'disable') await batchDisableMods(instanceId, names)
      else if (batchConfirm.type === 'delete') {
        const result = await batchDeleteMods(instanceId, names)
        // 失败的项必须提示：批删整体仍返回 200，此前只写服务端日志，
        // 被占用的文件实际没删掉却在界面上表现为成功。
        if (result.failed.length > 0) {
          const detail = result.failed
            .map(f => `${f.name}（${errorCodeToKey(f.code) ? t(errorCodeToKey(f.code)!) : t('errors.unknown')}）`)
            .join('、')
          notify(t('instanceDetail.mods.batchDeleteFailed', { count: result.failed.length, detail }), 'error')
        }
      }
      await refreshMods()
      setSelected(new Set())
    } catch (e) { logError('instance.batchAction', e) }
    setBatchProcessing(false)
    setBatchConfirm(null)
  }, [batchConfirm, selected, instanceId, refreshMods, notify, t])

  // 悬浮工具条「更新模组」：仅更新当前选中且存在 update 条目的模组
  const handleUpdateSelected = useCallback(async () => {
    const toUpdate = updates.filter(u => selected.has(u.fileName)).map(u => ({
      ...u,
      // 后端 check-updates 已带图标；旧缓存缺失时回退 enrich 后的 mods 列表
      iconUrl: u.iconUrl ?? mods.find(m => m.fileName === u.fileName)?.iconUrl ?? undefined,
    }))
    if (toUpdate.length === 0) return
    setUpdatingMods(true)
    try {
      const result = await updateModsViaDownloadCenter(
        instanceId,
        toUpdate,
        (n) => notify(t('instanceDetail.mods.addedToDownload', { count: n }), 'success'),
        t
      )
      await loadMods()
      setSelected(new Set())
      setUpdates(prev => prev.filter(u => !result.succeededFileNames.includes(u.fileName)))
      const failNames = result.failedFileNames.length > 0 && result.failedFileNames.length <= 3
        ? `：${result.failedFileNames.join('、')}`
        : ''
      notify(
        result.failed === 0 ? t('instanceDetail.mods.updatedCount', { count: result.success }) : t('instanceDetail.mods.updateResult', { success: result.success, failed: result.failed, failures: failNames }),
        result.failed === 0 ? 'success' : 'error'
      )
    } catch { notify(t('instanceDetail.mods.updateFailed'), 'error') }
    setUpdatingMods(false)
  }, [updates, selected, instanceId, notify, t, loadMods])

  const updateTargets = updates.filter(u => selected.has(u.fileName))

  // 拖动框选：Shift 追加，普通替换（DragSelectArea 回调）
  const handleDragSelect = useCallback((names: string[], mode: 'replace' | 'add') => {
    setSelected(prev => {
      const next = new Set(prev)
      if (mode === 'add') {
        names.forEach(n => next.add(n))
      } else {
        next.clear()
        names.forEach(n => next.add(n))
      }
      return next
    })
  }, [])

  // 无加载器（纯净原版）：空状态与资源包/光影包/数据包同构（icon → 标题 → 描述 → 主操作），
  // 保证同一实例详情页各资源页签视觉统一。加载器只能在创建实例时选择，
  // 故主操作为前往实例列表创建带加载器的实例，而不是引导安装必然失效的 Mod。
  if (!loader) {
    return (
      <SettingSection title={t('instanceDetail.tabs.mods')} icon={<Box className="h-4 w-4" />}>
        <ResourceEmptyState
          icon={<Box className="h-5 w-5" />}
          title={t('instanceDetail.mods.empty')}
          description={t('instanceDetail.mods.noModsHint')}
          actionLabel={t('instanceDetail.mods.noLoaderAction')}
          onAction={() => navigate('/instances')}
        />
      </SettingSection>
    )
  }

  return (
    <>
      <SettingSection
        title={mods.length > 0 ? `${t('instanceDetail.tabs.mods')} (${mods.length})` : t('instanceDetail.tabs.mods')}
        icon={<Box className="h-4 w-4" />}
        action={
          <div className="flex items-center gap-2">
            {/* 列表模式切换：紧凑（默认，日常管理）/ 详细（查看信息） */}
            <div className="flex items-center rounded-md border border-input p-0.5">
              <Tooltip content={t('instanceDetail.mods.viewCompact')}>
                <button
                  onClick={() => changeModViewMode('compact')}
                  aria-label={t('instanceDetail.mods.viewCompact')}
                  aria-pressed={modViewMode === 'compact'}
                  className={cn('flex h-6 w-6 items-center justify-center rounded transition-colors', modViewMode === 'compact' ? 'bg-primary/10 text-primary' : 'text-muted-foreground hover:bg-accent hover:text-foreground')}
                >
                  <Rows3 className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
              <Tooltip content={t('instanceDetail.mods.viewDetailed')}>
                <button
                  onClick={() => changeModViewMode('detailed')}
                  aria-label={t('instanceDetail.mods.viewDetailed')}
                  aria-pressed={modViewMode === 'detailed'}
                  className={cn('flex h-6 w-6 items-center justify-center rounded transition-colors', modViewMode === 'detailed' ? 'bg-primary/10 text-primary' : 'text-muted-foreground hover:bg-accent hover:text-foreground')}
                >
                  <LayoutList className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
            </div>
            {/* 多选入口：显式进入批量选择模式（鼠标用户的发现入口，等价于 Ctrl+点击） */}
            <Tooltip content={t('instanceDetail.mods.selectMode')}>
              <button
                onClick={() => setManualSelectMode(v => !v)}
                aria-label={t('instanceDetail.mods.selectMode')}
                aria-pressed={selectMode}
                className={cn('flex h-7 w-7 items-center justify-center rounded-md border transition-colors', selectMode ? 'border-primary/30 bg-primary/10 text-primary' : 'border-input text-muted-foreground hover:bg-accent hover:text-foreground')}
              >
                <ListChecks className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
            <Tooltip content={t('instanceDetail.openFolder')}>
              <Button size="sm" variant="ghost" onClick={() => openFolder(gameDir + '/mods').catch((e) => { logError('instance.openFolder', e, { path: gameDir + '/mods' }); notify(t('dialogs.common.openFailed'), 'error') })} className="h-7 w-7 p-0">
                <FolderOpen className="h-3.5 w-3.5" />
              </Button>
            </Tooltip>
            <Button size="sm" variant="outline" onClick={() => setUpdateDialogOpen(true)} className="gap-1.5 h-7 text-xs">
              <Download className="h-3.5 w-3.5" />{t('instanceDetail.mods.checkUpdates')}
            </Button>
            <Button size="sm" onClick={() => {
              const p = new URLSearchParams({ category: 'mod', source: 'modrinth' })
              if (gameVersion) p.set('gameVersion', gameVersion)
              if (loader) p.set('loader', loader.toLowerCase())
              if (instanceId) p.set('instanceId', instanceId)
              navigate(`/resource-center?${p.toString()}`)
            }} className="gap-1.5 h-7 text-xs">
              <Download className="h-3.5 w-3.5" />{t('instanceDetail.mods.install')}
            </Button>
          </div>
        }
      >
          {/* 单行工具栏：搜索占满剩余宽度，筛选与排序靠右 */}
          <div className="flex flex-wrap items-center gap-2 px-4 py-3">
            <div className="relative min-w-[160px] flex-1">
              <Search className="absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t('instanceDetail.mods.search')} className="h-8 pl-8 text-xs" />
            </div>
            <Tabs
              tabs={FILTER_OPTIONS.map(o => ({ id: o.key, label: o.label, icon: <o.icon className="h-3 w-3" />, count: filterCounts[o.key] }))}
              activeTab={filterType}
              onChange={setFilterType}
              className="[&>button]:px-3 [&>button]:py-1.5 [&>button]:text-xs"
            />
            <Select value={sortBy} onChange={setSortBy} className="w-32 shrink-0">
              {SORT_OPTIONS.map((item) => (
                <SelectOption key={item.key} value={item.key}>{item.label}</SelectOption>
              ))}
            </Select>
          </div>

          {enriching && (
            <div className="mx-4 mb-3 flex items-center gap-2 rounded-md border border-primary/20 bg-primary/5 px-3 py-2 text-xs text-muted-foreground">
              <RotateCw className="h-3.5 w-3.5 animate-spin text-primary" />
              {t('instanceDetail.mods.fetchingRemoteInfo')}
            </div>
          )}

          {/* 依赖缺失汇总（issue #165）：进入页面即可见；0 缺失时完全不渲染，不在正常实例上占位。
              mx-4 与下方卡片列表容器 p-4 对齐——横幅与卡片同宽（评审：无内缩时比卡片宽 32px） */}
          {!loading && missingDepsCount > 0 && (
            <div className="mx-4 mb-3 flex items-center gap-2 rounded-md border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-700 dark:text-amber-400">
              <TriangleAlert className="h-3.5 w-3.5 shrink-0" />
              <span className="flex-1">{t('instanceDetail.mods.missingDepsBanner', { count: missingDepsCount })}</span>
              {filterType !== 'missing-deps' && (
                <button
                  type="button"
                  onClick={() => setFilterType('missing-deps')}
                  className="shrink-0 rounded border border-amber-500/30 px-2 py-0.5 font-medium transition-colors hover:bg-amber-500/20"
                >
                  {t('instanceDetail.mods.missingDepsShowOnly')}
                </button>
              )}
              <button
                type="button"
                onClick={() => setMissingDepsDialogOpen(true)}
                className="anim-hover shrink-0 rounded border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 font-medium hover:bg-amber-500/20"
              >
                {t('instanceDetail.mods.missingDepsInstallAll')}
              </button>
            </div>
          )}

          <ContentTransition loading={loading} skeletonVisible={showSkeleton} skeleton={
            <div className="space-y-3 p-4">
              {loadProgress && loadProgress.total > 0 && (
                <div className="space-y-1.5">
                  <div className="flex items-center justify-between text-xs text-muted-foreground">
                    <div className="flex items-center gap-2">
                      <RotateCw className="h-3 w-3 animate-spin" />
                      {t('instanceDetail.mods.readingMods')}
                    </div>
                    <span className="tabular-nums">{Math.round(loadProgress.current / loadProgress.total * 100)}%</span>
                  </div>
                  <div className="h-1 w-full overflow-hidden rounded-full bg-muted">
                    <div className="h-full w-full origin-left rounded-full bg-primary transition-transform duration-300" style={{ transform: `scaleX(${loadProgress.current / loadProgress.total})` }} />
                  </div>
                </div>
              )}
              {/* 骨架尺寸与真实卡片一致（图标 12/7、右侧单个开关），避免加载完成后跳动 */}
              <div className={cn('flex flex-col', modViewMode === 'compact' ? 'gap-1.5' : 'gap-2')}>
                {Array.from({ length: 4 }).map((_, i) => (
                  modViewMode === 'compact' ? (
                    <Skeleton key={i} className="glass-surface flex items-center gap-3 rounded-lg border border-border/60 bg-card px-3 py-2">
                      <div className="h-4 w-4 shrink-0 rounded bg-foreground/10" />
                      <div className="h-7 w-7 shrink-0 rounded-md bg-foreground/10" />
                      <div className="h-3 flex-1 rounded bg-foreground/10" />
                      <div className="h-5 w-9 shrink-0 rounded-full bg-foreground/10" />
                    </Skeleton>
                  ) : (
                    <Skeleton key={i} className="glass-surface flex items-center gap-4 rounded-xl border border-border/60 bg-card p-4">
                      <div className="h-4 w-4 shrink-0 rounded bg-foreground/10" />
                      <div className="h-12 w-12 shrink-0 rounded-xl bg-foreground/10" />
                      <div className="flex-1 space-y-2">
                        <div className="h-4 w-2/5 rounded bg-foreground/10" />
                        <div className="h-3 w-3/5 rounded bg-foreground/10" />
                      </div>
                      <div className="h-5 w-9 shrink-0 rounded-full bg-foreground/10" />
                    </Skeleton>
                  )
                ))}
              </div>
            </div>
          }>
            {loadError ? (
            <div className="py-8 text-center text-sm text-destructive">
              {t('instanceDetail.mods.loadFailed', { error: loadError })}
            </div>
          ) : filtered.length === 0 ? (
            <div className="py-8 text-center text-sm text-muted-foreground">
              {search ? t('instanceDetail.mods.noMatch') : t('instanceDetail.mods.empty')}
            </div>
          ) : (
            <DragSelectArea onSelect={handleDragSelect}>
              <div ref={modsAnimRef} className={cn('flex flex-col p-4', modViewMode === 'compact' ? 'gap-1.5' : 'gap-2')}>
                {filtered.map((mod) => (
                  <div key={mod.fileName} data-key={mod.fileName} data-select-item={mod.fileName}>
                    <ModCard
                      mod={mod}
                      instanceId={instanceId}
                      gameVersion={gameVersion}
                      loader={loader}
                      onRefresh={refreshMods}
                      onToggle={toggleModLocal}
                      onChangeVersion={setVersionDialogMod}
                      selected={selected.has(mod.fileName)}
                      onSelect={(fileName, shift, ctrl) => toggleSelect(fileName, shift, ctrl)}
                      update={updateMap.get(mod.fileName)}
                      onUpdated={(fn) => setUpdates(prev => prev.filter(u => u.fileName !== fn))}
                      viewMode={modViewMode}
                      modsDir={`${gameDir}/mods`}
                      selectMode={selectMode}
                      missingDependencies={missingDepsMap.get(mod.fileName)}
                      onFindDependency={(dep) => openDependencySearch(dep.modId)}
                    />
                  </div>
                ))}
              </div>
            </DragSelectArea>
          )}
          </ContentTransition>
      </SettingSection>

      <I18nBatchToolbar
        selectedCount={selected.size}
        onClear={() => setSelected(new Set())}
        onSelectAll={() => setSelected(new Set(filtered.map(m => m.fileName)))}
      >
        <Button variant="ghost" size="sm" onClick={() => setBatchConfirm({ type: 'enable' })}>{t('instanceDetail.mods.enable')}</Button>
        <Button variant="ghost" size="sm" onClick={() => setBatchConfirm({ type: 'disable' })}>{t('instanceDetail.mods.disable')}</Button>
        <Button variant="ghost" size="sm" onClick={handleUpdateSelected} disabled={updatingMods || updateTargets.length === 0} className="gap-1.5">
          <MorphActionIcon active={updatingMods} busy={RotateCwData} rest={ArrowUpData} className="h-3.5 w-3.5" />
          {t('instanceDetail.mods.updateMods')}
        </Button>
        <Button variant="destructive" size="sm" onClick={() => setBatchConfirm({ type: 'delete' })}>
          <Trash2 className="h-3.5 w-3.5" />
          {t('instanceDetail.deleteSelected', { count: selected.size })}
        </Button>
      </I18nBatchToolbar>
      <Dialog open={batchConfirm !== null} onClose={() => setBatchConfirm(null)}>
        <DialogHeader onClose={() => setBatchConfirm(null)}>
          <DialogTitle>
            {batchConfirm?.type === 'enable' ? t('instanceDetail.mods.batchEnable') : batchConfirm?.type === 'disable' ? t('instanceDetail.mods.batchDisable') : t('instanceDetail.mods.batchDelete')}
          </DialogTitle>
        </DialogHeader>
        <DialogBody>
          <p className="text-sm text-muted-foreground">
            {t('instanceDetail.mods.batchConfirm', { action: batchConfirm?.type === 'enable' ? t('instanceDetail.mods.enable') : batchConfirm?.type === 'disable' ? t('instanceDetail.mods.disable') : t('instanceDetail.confirm.delete'), count: selected.size })}
            {batchConfirm?.type === 'delete' ? t('instanceDetail.mods.moveToRecycleBin') : ''}
          </p>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" size="sm" onClick={() => setBatchConfirm(null)}>{t('instanceDetail.confirm.cancel')}</Button>
          <Button size="sm" variant={batchConfirm?.type === 'delete' ? 'destructive' : 'default'} onClick={handleBatchAction} disabled={batchProcessing}>
            {batchProcessing ? t('instanceDetail.mods.processing') : t('instanceDetail.confirm.confirm')}
          </Button>
        </DialogFooter>
      </Dialog>

      <MissingDepsInstallDialog
        open={missingDepsDialogOpen}
        onClose={() => setMissingDepsDialogOpen(false)}
        instanceId={instanceId}
        gameVersion={gameVersion}
        loader={loader}
        candidates={missingDepCandidates}
      />

      <VersionPickerDialog
        open={versionDialogMod !== null}
        onClose={() => setVersionDialogMod(null)}
        mod={versionDialogMod}
        instanceId={instanceId}
        gameVersion={gameVersion}
        loader={loader}
        onDone={loadMods}
      />
      <ModUpdateDialog
        open={updateDialogOpen}
        onClose={() => setUpdateDialogOpen(false)}
        instanceId={instanceId}
        onDone={() => { setUpdates([]); loadMods() }}
        onUpdatesFound={(list) => setUpdates(list)}
      />
    </>
  )
}

function ResourcePacksTab({ instanceId, gameDir, gameVersion, loader, refreshKey, onRefresh: _onRefresh }: { instanceId: string; gameDir: string; gameVersion?: string; loader?: string; refreshKey: number; onRefresh: () => void }) {
  const navigate = useNavigate()
  const { t } = useI18n()
  const [search, setSearch] = useState('')
  const [packs, setPacks] = useState<ResourcePackMetadata[]>([])
  const [loading, setLoading] = useState(true)
  const { notify } = useMessageBox()
  const [filterType, setFilterType] = useState('all')
  const [sortBy, setSortBy] = useState('name-asc')
  // 列表模式（紧凑 / 详细），持久化到 localStorage；默认紧凑（与 ModsTab 一致）
  const [packViewMode, setPackViewMode] = useState<ModViewMode>(() => {
    try { return localStorage.getItem(RESOURCEPACKS_VIEW_KEY) === 'detailed' ? 'detailed' : 'compact' } catch { return 'compact' }
  })
  const changePackViewMode = useCallback((mode: ModViewMode) => {
    setPackViewMode(mode)
    try { localStorage.setItem(RESOURCEPACKS_VIEW_KEY, mode) } catch { /* 忽略隐私模式写入失败 */ }
  }, [])
  const [batchDeleteOpen, setBatchDeleteOpen] = useState(false)
  const [batchDeleting, setBatchDeleting] = useState(false)

  // 来源筛选（本地 / Modrinth / CurseForge）。三项均为 metadata 真实存在的字段派生。
  const FILTER_OPTIONS = [
    { key: 'all', label: t('instanceDetail.mods.filterAll'), icon: List },
    { key: 'local', label: t('instanceDetail.mods.filterLocal'), icon: List },
    { key: 'modrinth', label: 'Modrinth', icon: List },
    { key: 'curseforge', label: 'CurseForge', icon: List },
  ]
  // 排序选项：仅使用 ResourcePackMetadata 真实存在的字段（name）
  const SORT_OPTIONS = [
    { key: 'name-asc', label: t('instanceDetail.mods.sortNameAsc') },
    { key: 'name-desc', label: t('instanceDetail.mods.sortNameDesc') },
  ]

  // 各筛选桶数量：在搜索之后、筛选之前统计（与 ModsTab 的 filterCounts 同规则）。
  // 必须声明在 filtered 之前——filtered 现在排在 useListSelection 之前。
  const filterCounts = useMemo(() => {
    const q = search.toLowerCase()
    const base = q
      ? packs.filter(p => p.name.toLowerCase().includes(q) || p.fileName.toLowerCase().includes(q))
      : packs
    return {
      all: base.length,
      local: base.filter(p => !p.curseForgeId && !p.modrinthId).length,
      modrinth: base.filter(p => p.source === 'modrinth').length,
      curseforge: base.filter(p => p.source === 'curseforge').length,
    } as Record<string, number>
  }, [packs, search])

  // 顺序约束：filtered 只依赖 state，必须排在 useListSelection 之前（详见 SavesTab 注释）
  const filtered = useMemo(() => {
    const q = search.toLowerCase()
    let result = q ? packs.filter(p => p.name.toLowerCase().includes(q) || p.fileName.toLowerCase().includes(q)) : [...packs]
    if (filterType === 'local') result = result.filter(p => !p.curseForgeId && !p.modrinthId)
    else if (filterType === 'modrinth') result = result.filter(p => p.source === 'modrinth')
    else if (filterType === 'curseforge') result = result.filter(p => p.source === 'curseforge')
    result.sort((a, b) => {
      if (sortBy === 'name-asc') return a.name.localeCompare(b.name)
      if (sortBy === 'name-desc') return b.name.localeCompare(a.name)
      return 0
    })
    return result
  }, [packs, search, filterType, sortBy])

  const { selected, setSelected, selectMode, setSelectMode, toggleSelect, handleDragSelect, clear, selectAll } = useListSelection(filtered, (p) => p.fileName)

  const load = useCallback(async () => {
    setSelected(new Set())
    const cacheKey = `api-instance-${instanceId}-resourcepacks`
    const fresh = cacheFresh<ResourcePackMetadata[]>(cacheKey)
    if (fresh) { setPacks(fresh); setLoading(false); return }
    const stale = cacheGet<ResourcePackMetadata[]>(cacheKey)
    if (stale) { setPacks(stale); setLoading(false) }
    setLoading(true)
    try { const data = await getResourcePacksMetadata(instanceId); setPacks(data); cacheSet(cacheKey, data) }
    catch (e) {
      setPacks([])
      notify(t('instanceDetail.resourcepacks.loadFailed', { error: e instanceof ApiError ? e.displayMessage : t('instanceDetail.mods.unknownError') }), 'error')
    }
    setLoading(false)
  }, [instanceId, notify, t, setSelected])

  useEffect(() => { load() }, [load, refreshKey])

  const handleBatchDelete = useCallback(async () => {
    setBatchDeleting(true)
    const names = Array.from(selected)
    const failed: string[] = []
    try {
      const { deleteResourcePack } = await import('../api/instance-files.ts')
      for (const name of names) {
        try { await deleteResourcePack(instanceId, name) } catch { failed.push(name) }
      }
    } catch (e) {
      logError('instance.batchDelete', e)
      // 外层失败（典型为动态导入 API 失败）时一项都未执行，全部计为失败，避免谎报成功
      failed.push(...names.filter(n => !failed.includes(n)))
    }
    notifyBatchDeleteResult(notify, t, t('instanceDetail.resourcepacks.type'), names.length - failed.length, failed)
    setSelected(new Set())
    setBatchDeleteOpen(false)
    setBatchDeleting(false)
    load()
  }, [instanceId, selected, load, notify, t, setSelected])

  const rpAnimRef = useAnimatedList<HTMLDivElement>([filtered.length, loading], { y: 12, scale: 0.95 })

  return (
    <>
      <SettingSection
        title={packs.length > 0 ? `${t('instanceDetail.tabs.resourcepacks')} (${packs.length})` : t('instanceDetail.tabs.resourcepacks')}
        icon={<Package className="h-4 w-4" />}
        action={
          <div className="flex items-center gap-2">
            {/* 列表模式切换：紧凑（默认，日常管理）/ 详细（查看信息） */}
            <div className="flex items-center rounded-md border border-input p-0.5">
              <Tooltip content={t('instanceDetail.mods.viewCompact')}>
                <button
                  onClick={() => changePackViewMode('compact')}
                  aria-label={t('instanceDetail.mods.viewCompact')}
                  aria-pressed={packViewMode === 'compact'}
                  className={cn('flex h-6 w-6 items-center justify-center rounded transition-colors', packViewMode === 'compact' ? 'bg-primary/10 text-primary' : 'text-muted-foreground hover:bg-accent hover:text-foreground')}
                >
                  <Rows3 className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
              <Tooltip content={t('instanceDetail.mods.viewDetailed')}>
                <button
                  onClick={() => changePackViewMode('detailed')}
                  aria-label={t('instanceDetail.mods.viewDetailed')}
                  aria-pressed={packViewMode === 'detailed'}
                  className={cn('flex h-6 w-6 items-center justify-center rounded transition-colors', packViewMode === 'detailed' ? 'bg-primary/10 text-primary' : 'text-muted-foreground hover:bg-accent hover:text-foreground')}
                >
                  <LayoutList className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
            </div>
            {/* 多选入口：显式进入批量选择模式（鼠标用户的发现入口，等价于 Ctrl+点击） */}
            <Tooltip content={t('instanceDetail.mods.selectMode')}>
              <button
                onClick={() => setSelectMode(v => !v)}
                aria-label={t('instanceDetail.mods.selectMode')}
                aria-pressed={selectMode}
                className={cn('flex h-7 w-7 items-center justify-center rounded-md border transition-colors', selectMode ? 'border-primary/30 bg-primary/10 text-primary' : 'border-input text-muted-foreground hover:bg-accent hover:text-foreground')}
              >
                <ListChecks className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
            <Tooltip content={t('instanceDetail.openFolder')}>
              <Button size="sm" variant="ghost" onClick={() => openFolder(gameDir + '/resourcepacks').catch((e) => { logError('instance.openFolder', e, { path: gameDir + '/resourcepacks' }); notify(t('dialogs.common.openFailed'), 'error') })} className="h-7 w-7 p-0">
                <FolderOpen className="h-3.5 w-3.5" />
              </Button>
            </Tooltip>
            <Button size="sm" onClick={() => {
              const p = new URLSearchParams({ category: 'resourcepack', source: 'modrinth' })
              if (gameVersion) p.set('gameVersion', gameVersion)
              if (loader) p.set('loader', loader.toLowerCase())
              if (instanceId) p.set('instanceId', instanceId)
              navigate(`/resource-center?${p.toString()}`)
            }} className="gap-1.5 h-7 text-xs">
              <Download className="h-3.5 w-3.5" />{t('instanceDetail.resourcepacks.install')}
            </Button>
          </div>
        }
      >
          {/* 单行工具栏：搜索占满剩余宽度，筛选与排序靠右（与 ModsTab 同构）。 */}
          <div className="flex flex-wrap items-center gap-2 px-4 py-3">
            <div className="relative min-w-[160px] flex-1">
              <Search className="absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t('instanceDetail.resourcepacks.search')} className="h-8 pl-8 text-xs" />
            </div>
            {/* 来源筛选：本地 / Modrinth / CurseForge */}
            <Tabs
              tabs={FILTER_OPTIONS.map(o => ({ id: o.key, label: o.label, icon: <o.icon className="h-3 w-3" />, count: filterCounts[o.key] }))}
              activeTab={filterType}
              onChange={setFilterType}
              className="[&>button]:px-3 [&>button]:py-1.5 [&>button]:text-xs"
            />
            <Select value={sortBy} onChange={setSortBy} className="w-32 shrink-0">
              {SORT_OPTIONS.map((item) => (
                <SelectOption key={item.key} value={item.key}>{item.label}</SelectOption>
              ))}
            </Select>
          </div>
        <ContentTransition loading={loading} skeleton={
          <div className={cn('flex flex-col p-4', packViewMode === 'compact' ? 'gap-1.5' : 'gap-2')}>
            {Array.from({ length: 3 }).map((_, i) => (
              <Skeleton key={i} className={cn('glass-surface flex items-center border border-border/60 bg-card/95', packViewMode === 'compact' ? 'gap-3 rounded-lg px-3 py-2' : 'gap-4 rounded-xl p-4')}>
                <div className={cn('shrink-0 rounded bg-foreground/10', packViewMode === 'compact' ? 'h-7 w-7 rounded-md' : 'h-12 w-12 rounded-xl')} />
                <div className="flex-1 space-y-2">
                  <div className="h-3 w-1/3 rounded bg-foreground/10" />
                  <div className="h-2.5 w-1/2 rounded bg-foreground/10" />
                </div>
                <div className="h-6 w-7 rounded bg-foreground/10" />
              </Skeleton>
            ))}
          </div>
        }>
        {filtered.length === 0 ? (
          search ? (
            <div className="px-4 py-8 text-center text-sm text-muted-foreground">{t('instanceDetail.resourcepacks.noMatch')}</div>
          ) : (
            <ResourceEmptyState
              icon={<Package className="h-5 w-5" />}
              title={t('instanceDetail.resourcepacks.empty')}
              description={t('instanceDetail.resourcepacks.emptyHint')}
              actionLabel={t('instanceDetail.resourcepacks.install')}
              onAction={() => {
                const p = new URLSearchParams({ category: 'resourcepack', source: 'modrinth' })
                if (gameVersion) p.set('gameVersion', gameVersion)
                if (loader) p.set('loader', loader.toLowerCase())
                if (instanceId) p.set('instanceId', instanceId)
                navigate(`/resource-center?${p.toString()}`)
              }}
            />
          )
        ) : (
          <DragSelectArea onSelect={handleDragSelect}>
            <div ref={rpAnimRef} className={cn('flex flex-col p-4', packViewMode === 'compact' ? 'gap-1.5' : 'gap-2')}>
              {filtered.map((pack) => (
                <div key={pack.fileName} data-key={pack.fileName} data-select-item={pack.fileName}>
                  <ResourcePackCard pack={pack} instanceId={instanceId} gameDir={gameDir} gameVersion={gameVersion} loader={loader} onDelete={() => load()} viewMode={packViewMode} selected={selected.has(pack.fileName)} selectMode={selectMode} onSelect={(e) => toggleSelect(pack.fileName, e.shiftKey, e.ctrlKey)} />
                </div>
              ))}
            </div>
          </DragSelectArea>
        )}
        </ContentTransition>
      </SettingSection>

      <I18nBatchToolbar
        selectedCount={selected.size}
        onClear={clear}
        onSelectAll={selectAll}
      >
        <Button variant="destructive" size="sm" onClick={() => setBatchDeleteOpen(true)}>
          <Trash2 className="h-3.5 w-3.5" />
          {t('instanceDetail.deleteSelected', { count: selected.size })}
        </Button>
      </I18nBatchToolbar>
      <Dialog open={batchDeleteOpen} onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
        <DialogHeader onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
          <DialogTitle>{t('instanceDetail.batchDeleteTitle', { type: t('instanceDetail.resourcepacks.type') })}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <p className="text-sm text-muted-foreground">{t('instanceDetail.batchDeleteConfirm', { count: selected.size, type: t('instanceDetail.resourcepacks.type') })}</p>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" size="sm" onClick={() => setBatchDeleteOpen(false)} disabled={batchDeleting}>{t('instanceDetail.confirm.cancel')}</Button>
          <Button size="sm" variant="destructive" onClick={handleBatchDelete} disabled={batchDeleting}>
            {batchDeleting ? t('instanceDetail.confirm.deleting') : t('instanceDetail.confirm.delete')}
          </Button>
        </DialogFooter>
      </Dialog>
    </>
  )
}

function ShadersTab({ instanceId, gameDir, gameVersion, loader, refreshKey, onRefresh: _onRefresh }: { instanceId: string; gameDir: string; gameVersion?: string; loader?: string; refreshKey: number; onRefresh: () => void }) {
  const navigate = useNavigate()
  const { t } = useI18n()
  const [search, setSearch] = useState('')
  const [shaders, setShaders] = useState<ShaderMetadata[]>([])
  const [loading, setLoading] = useState(true)
  const { notify } = useMessageBox()
  const [filterType, setFilterType] = useState('all')
  const [sortBy, setSortBy] = useState('name-asc')
  // 列表模式（紧凑 / 详细），持久化到 localStorage；默认紧凑（与 ModsTab 一致）
  const [shaderViewMode, setShaderViewMode] = useState<ModViewMode>(() => {
    try { return localStorage.getItem(SHADERS_VIEW_KEY) === 'detailed' ? 'detailed' : 'compact' } catch { return 'compact' }
  })
  const changeShaderViewMode = useCallback((mode: ModViewMode) => {
    setShaderViewMode(mode)
    try { localStorage.setItem(SHADERS_VIEW_KEY, mode) } catch { /* 忽略隐私模式写入失败 */ }
  }, [])
  const [batchDeleteOpen, setBatchDeleteOpen] = useState(false)
  const [batchDeleting, setBatchDeleting] = useState(false)

  // 来源筛选（本地 / Modrinth / CurseForge）。三项均为 metadata 真实存在的字段派生。
  const FILTER_OPTIONS = [
    { key: 'all', label: t('instanceDetail.mods.filterAll'), icon: List },
    { key: 'local', label: t('instanceDetail.mods.filterLocal'), icon: List },
    { key: 'modrinth', label: 'Modrinth', icon: List },
    { key: 'curseforge', label: 'CurseForge', icon: List },
  ]
  // 排序选项：仅使用 ShaderMetadata 真实存在的字段（name）
  const SORT_OPTIONS = [
    { key: 'name-asc', label: t('instanceDetail.mods.sortNameAsc') },
    { key: 'name-desc', label: t('instanceDetail.mods.sortNameDesc') },
  ]

  // 各筛选桶数量：在搜索之后、筛选之前统计（与 ModsTab 的 filterCounts 同规则）。
  // 必须声明在 filtered 之前——filtered 现在排在 useListSelection 之前。
  const filterCounts = useMemo(() => {
    const q = search.toLowerCase()
    const base = q
      ? shaders.filter(s => s.name.toLowerCase().includes(q) || s.fileName.toLowerCase().includes(q))
      : shaders
    return {
      all: base.length,
      local: base.filter(s => !s.curseForgeId && !s.modrinthId).length,
      modrinth: base.filter(s => s.source === 'modrinth').length,
      curseforge: base.filter(s => s.source === 'curseforge').length,
    } as Record<string, number>
  }, [shaders, search])

  // 顺序约束：filtered 只依赖 state，必须排在 useListSelection 之前（详见 SavesTab 注释）
  const filtered = useMemo(() => {
    const q = search.toLowerCase()
    let result = q ? shaders.filter(s => s.name.toLowerCase().includes(q) || s.fileName.toLowerCase().includes(q)) : [...shaders]
    if (filterType === 'local') result = result.filter(s => !s.curseForgeId && !s.modrinthId)
    else if (filterType === 'modrinth') result = result.filter(s => s.source === 'modrinth')
    else if (filterType === 'curseforge') result = result.filter(s => s.source === 'curseforge')
    result.sort((a, b) => {
      if (sortBy === 'name-asc') return a.name.localeCompare(b.name)
      if (sortBy === 'name-desc') return b.name.localeCompare(a.name)
      return 0
    })
    return result
  }, [shaders, search, filterType, sortBy])

  const { selected, setSelected, selectMode, setSelectMode, toggleSelect, handleDragSelect, clear, selectAll } = useListSelection(filtered, (s) => s.fileName)

  const load = useCallback(async () => {
    setSelected(new Set())
    const cacheKey = `api-instance-${instanceId}-shaders`
    const fresh = cacheFresh<ShaderMetadata[]>(cacheKey)
    if (fresh) { setShaders(fresh); setLoading(false); return }
    const stale = cacheGet<ShaderMetadata[]>(cacheKey)
    if (stale) { setShaders(stale); setLoading(false) }
    setLoading(true)
    try { const data = await getShadersMetadata(instanceId); setShaders(data); cacheSet(cacheKey, data) }
    catch (e) {
      setShaders([])
      notify(t('instanceDetail.shaderpacks.loadFailed', { error: e instanceof ApiError ? e.displayMessage : t('instanceDetail.mods.unknownError') }), 'error')
    }
    setLoading(false)
  }, [instanceId, notify, t, setSelected])

  useEffect(() => { load() }, [load, refreshKey])

  const handleBatchDelete = useCallback(async () => {
    setBatchDeleting(true)
    const names = Array.from(selected)
    const failed: string[] = []
    try {
      const { deleteShaderPack } = await import('../api/instance-files.ts')
      for (const name of names) {
        try { await deleteShaderPack(instanceId, name) } catch { failed.push(name) }
      }
    } catch (e) {
      logError('instance.batchDelete', e)
      // 外层失败（典型为动态导入 API 失败）时一项都未执行，全部计为失败，避免谎报成功
      failed.push(...names.filter(n => !failed.includes(n)))
    }
    notifyBatchDeleteResult(notify, t, t('instanceDetail.shaderpacks.type'), names.length - failed.length, failed)
    setSelected(new Set())
    setBatchDeleteOpen(false)
    setBatchDeleting(false)
    load()
  }, [instanceId, selected, load, notify, t, setSelected])

  const shaderAnimRef = useAnimatedList<HTMLDivElement>([filtered.length, loading], { y: 12, scale: 0.95 })

  return (
    <>
      <SettingSection
        title={shaders.length > 0 ? `${t('instanceDetail.tabs.shaderpacks')} (${shaders.length})` : t('instanceDetail.tabs.shaderpacks')}
        icon={<Sun className="h-4 w-4" />}
        action={
          <div className="flex items-center gap-2">
            <div className="flex items-center rounded-md border border-input p-0.5">
              <Tooltip content={t('instanceDetail.mods.viewCompact')}>
                <button
                  onClick={() => changeShaderViewMode('compact')}
                  aria-label={t('instanceDetail.mods.viewCompact')}
                  aria-pressed={shaderViewMode === 'compact'}
                  className={cn('flex h-6 w-6 items-center justify-center rounded transition-colors', shaderViewMode === 'compact' ? 'bg-primary/10 text-primary' : 'text-muted-foreground hover:bg-accent hover:text-foreground')}
                >
                  <Rows3 className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
              <Tooltip content={t('instanceDetail.mods.viewDetailed')}>
                <button
                  onClick={() => changeShaderViewMode('detailed')}
                  aria-label={t('instanceDetail.mods.viewDetailed')}
                  aria-pressed={shaderViewMode === 'detailed'}
                  className={cn('flex h-6 w-6 items-center justify-center rounded transition-colors', shaderViewMode === 'detailed' ? 'bg-primary/10 text-primary' : 'text-muted-foreground hover:bg-accent hover:text-foreground')}
                >
                  <LayoutList className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
            </div>
            <Tooltip content={t('instanceDetail.mods.selectMode')}>
              <button
                onClick={() => setSelectMode(v => !v)}
                aria-label={t('instanceDetail.mods.selectMode')}
                aria-pressed={selectMode}
                className={cn('flex h-7 w-7 items-center justify-center rounded-md border transition-colors', selectMode ? 'border-primary/30 bg-primary/10 text-primary' : 'border-input text-muted-foreground hover:bg-accent hover:text-foreground')}
              >
                <ListChecks className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
            <Tooltip content={t('instanceDetail.openFolder')}>
              <Button size="sm" variant="ghost" onClick={() => openFolder(gameDir + '/shaderpacks').catch((e) => { logError('instance.openFolder', e, { path: gameDir + '/shaderpacks' }); notify(t('dialogs.common.openFailed'), 'error') })} className="h-7 w-7 p-0">
                <FolderOpen className="h-3.5 w-3.5" />
              </Button>
            </Tooltip>
            <Button size="sm" onClick={() => {
              const p = new URLSearchParams({ category: 'shader', source: 'modrinth' })
              if (gameVersion) p.set('gameVersion', gameVersion)
              if (loader) p.set('loader', loader.toLowerCase())
              if (instanceId) p.set('instanceId', instanceId)
              navigate(`/resource-center?${p.toString()}`)
            }} className="gap-1.5 h-7 text-xs">
              <Download className="h-3.5 w-3.5" />{t('instanceDetail.shaderpacks.install')}
            </Button>
          </div>
        }
      >
          <div className="flex flex-wrap items-center gap-2 px-4 py-3">
            <div className="relative min-w-[160px] flex-1">
              <Search className="absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t('instanceDetail.shaderpacks.search')} className="h-8 pl-8 text-xs" />
            </div>
            <Tabs
              tabs={FILTER_OPTIONS.map(o => ({ id: o.key, label: o.label, icon: <o.icon className="h-3 w-3" />, count: filterCounts[o.key] }))}
              activeTab={filterType}
              onChange={setFilterType}
              className="[&>button]:px-3 [&>button]:py-1.5 [&>button]:text-xs"
            />
            <Select value={sortBy} onChange={setSortBy} className="w-32 shrink-0">
              {SORT_OPTIONS.map((item) => (
                <SelectOption key={item.key} value={item.key}>{item.label}</SelectOption>
              ))}
            </Select>
          </div>
        <ContentTransition loading={loading} skeleton={
          <div className={cn('flex flex-col p-4', shaderViewMode === 'compact' ? 'gap-1.5' : 'gap-2')}>
            {Array.from({ length: 3 }).map((_, i) => (
              <Skeleton key={i} className={cn('glass-surface flex items-center border border-border/60 bg-card/95', shaderViewMode === 'compact' ? 'gap-3 rounded-lg px-3 py-2' : 'gap-4 rounded-xl p-4')}>
                <div className={cn('shrink-0 rounded bg-foreground/10', shaderViewMode === 'compact' ? 'h-7 w-7 rounded-md' : 'h-12 w-12 rounded-xl')} />
                <div className="flex-1 space-y-2">
                  <div className="h-3 w-1/3 rounded bg-foreground/10" />
                  <div className="h-2.5 w-1/2 rounded bg-foreground/10" />
                </div>
                <div className="h-6 w-7 rounded bg-foreground/10" />
              </Skeleton>
            ))}
          </div>
        }>
        {filtered.length === 0 ? (
          search ? (
            <div className="px-4 py-8 text-center text-sm text-muted-foreground">{t('instanceDetail.shaderpacks.noMatch')}</div>
          ) : (
            <ResourceEmptyState
              icon={<Sun className="h-5 w-5" />}
              title={t('instanceDetail.shaderpacks.empty')}
              description={t('instanceDetail.shaderpacks.emptyHint')}
              actionLabel={t('instanceDetail.shaderpacks.install')}
              onAction={() => {
                const p = new URLSearchParams({ category: 'shader', source: 'modrinth' })
                if (gameVersion) p.set('gameVersion', gameVersion)
                if (loader) p.set('loader', loader.toLowerCase())
                if (instanceId) p.set('instanceId', instanceId)
                navigate(`/resource-center?${p.toString()}`)
              }}
            />
          )
        ) : (
          <DragSelectArea onSelect={handleDragSelect}>
            <div ref={shaderAnimRef} className={cn('flex flex-col p-4', shaderViewMode === 'compact' ? 'gap-1.5' : 'gap-2')}>
              {filtered.map((shader) => (
                <div key={shader.fileName} data-key={shader.fileName} data-select-item={shader.fileName}>
                  <ShaderCard shader={shader} instanceId={instanceId} gameDir={gameDir} gameVersion={gameVersion} loader={loader} onDelete={() => load()} viewMode={shaderViewMode} selected={selected.has(shader.fileName)} selectMode={selectMode} onSelect={(e) => toggleSelect(shader.fileName, e.shiftKey, e.ctrlKey)} />
                </div>
              ))}
            </div>
          </DragSelectArea>
        )}
        </ContentTransition>
      </SettingSection>

      <I18nBatchToolbar
        selectedCount={selected.size}
        onClear={clear}
        onSelectAll={selectAll}
      >
        <Button variant="destructive" size="sm" onClick={() => setBatchDeleteOpen(true)}>
          <Trash2 className="h-3.5 w-3.5" />
          {t('instanceDetail.deleteSelected', { count: selected.size })}
        </Button>
      </I18nBatchToolbar>
      <Dialog open={batchDeleteOpen} onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
        <DialogHeader onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
          <DialogTitle>{t('instanceDetail.batchDeleteTitle', { type: t('instanceDetail.shaderpacks.type') })}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <p className="text-sm text-muted-foreground">{t('instanceDetail.batchDeleteConfirm', { count: selected.size, type: t('instanceDetail.shaderpacks.type') })}</p>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" size="sm" onClick={() => setBatchDeleteOpen(false)} disabled={batchDeleting}>{t('instanceDetail.confirm.cancel')}</Button>
          <Button size="sm" variant="destructive" onClick={handleBatchDelete} disabled={batchDeleting}>
            {batchDeleting ? t('instanceDetail.confirm.deleting') : t('instanceDetail.confirm.delete')}
          </Button>
        </DialogFooter>
      </Dialog>
    </>
  )
}

function DataPacksTab({ instanceId, gameDir, gameVersion, loader, refreshKey, onRefresh: _onRefresh }: { instanceId: string; gameDir: string; gameVersion?: string; loader?: string; refreshKey: number; onRefresh: () => void }) {
  const navigate = useNavigate()
  const { t } = useI18n()
  const { notify } = useMessageBox()
  const [search, setSearch] = useState('')
  const [packs, setPacks] = useState<DataPackMetadata[]>([])
  const [loading, setLoading] = useState(true)
  const [filterType, setFilterType] = useState('all')
  const [sortBy, setSortBy] = useState('name-asc')
  // 列表模式（紧凑 / 详细），持久化到 localStorage；默认紧凑（与 ModsTab 一致）
  const [dataPackViewMode, setDataPackViewMode] = useState<ModViewMode>(() => {
    try { return localStorage.getItem(DATAPACKS_VIEW_KEY) === 'detailed' ? 'detailed' : 'compact' } catch { return 'compact' }
  })
  const changeDataPackViewMode = useCallback((mode: ModViewMode) => {
    setDataPackViewMode(mode)
    try { localStorage.setItem(DATAPACKS_VIEW_KEY, mode) } catch { /* 忽略隐私模式写入失败 */ }
  }, [])
  const [batchDeleteOpen, setBatchDeleteOpen] = useState(false)
  const [batchDeleting, setBatchDeleting] = useState(false)

  // 来源筛选（本地 / Modrinth / CurseForge）。三项均为 metadata 真实存在的字段派生。
  const FILTER_OPTIONS = [
    { key: 'all', label: t('instanceDetail.mods.filterAll'), icon: List },
    { key: 'local', label: t('instanceDetail.mods.filterLocal'), icon: List },
    { key: 'modrinth', label: 'Modrinth', icon: List },
    { key: 'curseforge', label: 'CurseForge', icon: List },
  ]
  // 排序选项：仅使用 DataPackMetadata 真实存在的字段（name）
  const SORT_OPTIONS = [
    { key: 'name-asc', label: t('instanceDetail.mods.sortNameAsc') },
    { key: 'name-desc', label: t('instanceDetail.mods.sortNameDesc') },
  ]

  // 各筛选桶数量：在搜索之后、筛选之前统计（与 ModsTab 的 filterCounts 同规则）。
  // 必须声明在 filtered 之前——filtered 现在排在 useListSelection 之前。
  const filterCounts = useMemo(() => {
    const q = search.toLowerCase()
    const base = q
      ? packs.filter(p => p.name.toLowerCase().includes(q) || p.fileName.toLowerCase().includes(q))
      : packs
    return {
      all: base.length,
      local: base.filter(p => !p.curseForgeId && !p.modrinthId).length,
      modrinth: base.filter(p => p.source === 'modrinth').length,
      curseforge: base.filter(p => p.source === 'curseforge').length,
    } as Record<string, number>
  }, [packs, search])

  // 顺序约束：filtered 只依赖 state，必须排在 useListSelection 之前（详见 SavesTab 注释）
  const filtered = useMemo(() => {
    const q = search.toLowerCase()
    let result = q ? packs.filter(p => p.name.toLowerCase().includes(q) || p.fileName.toLowerCase().includes(q)) : [...packs]
    if (filterType === 'local') result = result.filter(p => !p.curseForgeId && !p.modrinthId)
    else if (filterType === 'modrinth') result = result.filter(p => p.source === 'modrinth')
    else if (filterType === 'curseforge') result = result.filter(p => p.source === 'curseforge')
    result.sort((a, b) => {
      if (sortBy === 'name-asc') return a.name.localeCompare(b.name)
      if (sortBy === 'name-desc') return b.name.localeCompare(a.name)
      return 0
    })
    return result
  }, [packs, search, filterType, sortBy])

  const { selected, setSelected, selectMode, setSelectMode, toggleSelect, handleDragSelect, clear, selectAll } = useListSelection(filtered, (p) => p.fileName)

  const load = useCallback(async () => {
    setSelected(new Set())
    const cacheKey = `api-instance-${instanceId}-datapacks`
    const fresh = cacheFresh<DataPackMetadata[]>(cacheKey)
    if (fresh) { setPacks(fresh); setLoading(false); return }
    const stale = cacheGet<DataPackMetadata[]>(cacheKey)
    if (stale) { setPacks(stale); setLoading(false) }
    setLoading(true)
    try { const data = await getDataPacksMetadata(instanceId); setPacks(data); cacheSet(cacheKey, data) }
    catch (e) {
      setPacks([])
      notify(t('instanceDetail.datapacks.loadFailed', { error: e instanceof ApiError ? e.displayMessage : t('instanceDetail.mods.unknownError') }), 'error')
    }
    setLoading(false)
  }, [instanceId, notify, t, setSelected])

  useEffect(() => { load() }, [load, refreshKey])

  const handleBatchDelete = useCallback(async () => {
    setBatchDeleting(true)
    const names = Array.from(selected)
    const failed: string[] = []
    try {
      const { deleteDataPack } = await import('../api/instance-files.ts')
      for (const name of names) {
        try { await deleteDataPack(instanceId, name) } catch { failed.push(name) }
      }
    } catch (e) {
      logError('instance.batchDelete', e)
      // 外层失败（典型为动态导入 API 失败）时一项都未执行，全部计为失败，避免谎报成功
      failed.push(...names.filter(n => !failed.includes(n)))
    }
    notifyBatchDeleteResult(notify, t, t('instanceDetail.datapacks.type'), names.length - failed.length, failed)
    setSelected(new Set())
    setBatchDeleteOpen(false)
    setBatchDeleting(false)
    load()
  }, [instanceId, selected, load, notify, t, setSelected])

  const dpAnimRef = useAnimatedList<HTMLDivElement>([filtered.length, loading], { y: 12, scale: 0.95 })

  return (
    <>
      <SettingSection
        title={packs.length > 0 ? `${t('instanceDetail.tabs.datapacks')} (${packs.length})` : t('instanceDetail.tabs.datapacks')}
        icon={<Database className="h-4 w-4" />}
        action={
          <div className="flex items-center gap-2">
            <div className="flex items-center rounded-md border border-input p-0.5">
              <Tooltip content={t('instanceDetail.mods.viewCompact')}>
                <button
                  onClick={() => changeDataPackViewMode('compact')}
                  aria-label={t('instanceDetail.mods.viewCompact')}
                  aria-pressed={dataPackViewMode === 'compact'}
                  className={cn('flex h-6 w-6 items-center justify-center rounded transition-colors', dataPackViewMode === 'compact' ? 'bg-primary/10 text-primary' : 'text-muted-foreground hover:bg-accent hover:text-foreground')}
                >
                  <Rows3 className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
              <Tooltip content={t('instanceDetail.mods.viewDetailed')}>
                <button
                  onClick={() => changeDataPackViewMode('detailed')}
                  aria-label={t('instanceDetail.mods.viewDetailed')}
                  aria-pressed={dataPackViewMode === 'detailed'}
                  className={cn('flex h-6 w-6 items-center justify-center rounded transition-colors', dataPackViewMode === 'detailed' ? 'bg-primary/10 text-primary' : 'text-muted-foreground hover:bg-accent hover:text-foreground')}
                >
                  <LayoutList className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
            </div>
            <Tooltip content={t('instanceDetail.mods.selectMode')}>
              <button
                onClick={() => setSelectMode(v => !v)}
                aria-label={t('instanceDetail.mods.selectMode')}
                aria-pressed={selectMode}
                className={cn('flex h-7 w-7 items-center justify-center rounded-md border transition-colors', selectMode ? 'border-primary/30 bg-primary/10 text-primary' : 'border-input text-muted-foreground hover:bg-accent hover:text-foreground')}
              >
                <ListChecks className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
            <Tooltip content={t('instanceDetail.openFolder')}>
              <Button size="sm" variant="ghost" onClick={() => openFolder(gameDir + '/datapacks').catch((e) => { logError('instance.openFolder', e, { path: gameDir + '/datapacks' }); notify(t('dialogs.common.openFailed'), 'error') })} className="h-7 w-7 p-0">
                <FolderOpen className="h-3.5 w-3.5" />
              </Button>
            </Tooltip>
            <Button size="sm" onClick={() => {
              const p = new URLSearchParams({ category: 'datapack', source: 'modrinth' })
              if (gameVersion) p.set('gameVersion', gameVersion)
              if (loader) p.set('loader', loader.toLowerCase())
              if (instanceId) p.set('instanceId', instanceId)
              navigate(`/resource-center?${p.toString()}`)
            }} className="gap-1.5 h-7 text-xs">
              <Download className="h-3.5 w-3.5" />{t('instanceDetail.datapacks.install')}
            </Button>
          </div>
        }
      >
          <div className="flex flex-wrap items-center gap-2 px-4 py-3">
            <div className="relative min-w-[160px] flex-1">
              <Search className="absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t('instanceDetail.datapacks.search')} className="h-8 pl-8 text-xs" />
            </div>
            <Tabs
              tabs={FILTER_OPTIONS.map(o => ({ id: o.key, label: o.label, icon: <o.icon className="h-3 w-3" />, count: filterCounts[o.key] }))}
              activeTab={filterType}
              onChange={setFilterType}
              className="[&>button]:px-3 [&>button]:py-1.5 [&>button]:text-xs"
            />
            <Select value={sortBy} onChange={setSortBy} className="w-32 shrink-0">
              {SORT_OPTIONS.map((item) => (
                <SelectOption key={item.key} value={item.key}>{item.label}</SelectOption>
              ))}
            </Select>
          </div>
        <ContentTransition loading={loading} skeleton={
          <div className={cn('flex flex-col p-4', dataPackViewMode === 'compact' ? 'gap-1.5' : 'gap-2')}>
            {Array.from({ length: 3 }).map((_, i) => (
              <Skeleton key={i} className={cn('glass-surface flex items-center border border-border/60 bg-card/95', dataPackViewMode === 'compact' ? 'gap-3 rounded-lg px-3 py-2' : 'gap-4 rounded-xl p-4')}>
                <div className={cn('shrink-0 rounded bg-foreground/10', dataPackViewMode === 'compact' ? 'h-7 w-7 rounded-md' : 'h-12 w-12 rounded-xl')} />
                <div className="flex-1 space-y-2">
                  <div className="h-3 w-1/3 rounded bg-foreground/10" />
                  <div className="h-2.5 w-1/2 rounded bg-foreground/10" />
                </div>
                <div className="h-6 w-7 rounded bg-foreground/10" />
              </Skeleton>
            ))}
          </div>
        }>
        {filtered.length === 0 ? (
          search ? (
            <div className="px-4 py-8 text-center text-sm text-muted-foreground">{t('instanceDetail.datapacks.noMatch')}</div>
          ) : (
            <ResourceEmptyState
              icon={<Database className="h-5 w-5" />}
              title={t('instanceDetail.datapacks.empty')}
              description={t('instanceDetail.datapacks.emptyHint')}
              actionLabel={t('instanceDetail.datapacks.install')}
              onAction={() => {
                const p = new URLSearchParams({ category: 'datapack', source: 'modrinth' })
                if (gameVersion) p.set('gameVersion', gameVersion)
                if (loader) p.set('loader', loader.toLowerCase())
                if (instanceId) p.set('instanceId', instanceId)
                navigate(`/resource-center?${p.toString()}`)
              }}
            />
          )
        ) : (
          <DragSelectArea onSelect={handleDragSelect}>
            <div ref={dpAnimRef} className={cn('flex flex-col p-4', dataPackViewMode === 'compact' ? 'gap-1.5' : 'gap-2')}>
              {filtered.map((pack) => (
                <div key={pack.fileName} data-key={pack.fileName} data-select-item={pack.fileName}>
                  <DataPackCard pack={pack} instanceId={instanceId} gameDir={gameDir} gameVersion={gameVersion} loader={loader} onDelete={() => load()} viewMode={dataPackViewMode} selected={selected.has(pack.fileName)} selectMode={selectMode} onSelect={(e) => toggleSelect(pack.fileName, e.shiftKey, e.ctrlKey)} />
                </div>
              ))}
            </div>
          </DragSelectArea>
        )}
        </ContentTransition>
      </SettingSection>

      <I18nBatchToolbar
        selectedCount={selected.size}
        onClear={clear}
        onSelectAll={selectAll}
      >
        <Button variant="destructive" size="sm" onClick={() => setBatchDeleteOpen(true)}>
          <Trash2 className="h-3.5 w-3.5" />
          {t('instanceDetail.deleteSelected', { count: selected.size })}
        </Button>
      </I18nBatchToolbar>
      <Dialog open={batchDeleteOpen} onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
        <DialogHeader onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
          <DialogTitle>{t('instanceDetail.batchDeleteTitle', { type: t('instanceDetail.datapacks.type') })}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <p className="text-sm text-muted-foreground">{t('instanceDetail.batchDeleteConfirm', { count: selected.size, type: t('instanceDetail.datapacks.type') })}</p>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" size="sm" onClick={() => setBatchDeleteOpen(false)} disabled={batchDeleting}>{t('instanceDetail.confirm.cancel')}</Button>
          <Button size="sm" variant="destructive" onClick={handleBatchDelete} disabled={batchDeleting}>
            {batchDeleting ? t('instanceDetail.confirm.deleting') : t('instanceDetail.confirm.delete')}
          </Button>
        </DialogFooter>
      </Dialog>
    </>
  )
}

function SchematicsTab({ instanceId, gameDir, refreshKey, onRefresh: _onRefresh }: { instanceId: string; gameDir: string; refreshKey: number; onRefresh: () => void }) {
  const { t } = useI18n()
  const { notify } = useMessageBox()
  const [search, setSearch] = useState('')
  const [files, setFiles] = useState<FileEntry[]>([])
  const [loading, setLoading] = useState(true)
  const [sortBy, setSortBy] = useState('name-asc')
  const [batchDeleteOpen, setBatchDeleteOpen] = useState(false)
  const [batchDeleting, setBatchDeleting] = useState(false)
  const [importing, setImporting] = useState(false)
  const fileInputRef = useRef<HTMLInputElement | null>(null)
  const [previewFile, setPreviewFile] = useState<string | null>(null)
  const [renameTarget, setRenameTarget] = useState<string | null>(null)
  const [renameValue, setRenameValue] = useState('')
  const [renaming, setRenaming] = useState(false)

  // 排序选项：仅使用 FileEntry 真实存在的字段（name / lastModified / size）
  const SORT_OPTIONS = [
    { key: 'name-asc', label: t('instanceDetail.mods.sortNameAsc') },
    { key: 'name-desc', label: t('instanceDetail.mods.sortNameDesc') },
    { key: 'time-desc', label: t('instanceDetail.mods.sortTimeDesc') },
    { key: 'time-asc', label: t('instanceDetail.mods.sortTimeAsc') },
    { key: 'size-desc', label: t('instanceDetail.mods.sortSizeDesc') },
    { key: 'size-asc', label: t('instanceDetail.mods.sortSizeAsc') },
  ]

  // 顺序约束：filtered 只依赖 state，必须排在 useListSelection 之前（详见 SavesTab 注释）
  const filtered = useMemo(() => {
    const q = search.toLowerCase()
    const result = q ? files.filter(f => f.name.toLowerCase().includes(q)) : [...files]
    result.sort((a, b) => {
      if (sortBy === 'name-asc') return a.name.localeCompare(b.name)
      if (sortBy === 'name-desc') return b.name.localeCompare(a.name)
      if (sortBy === 'time-desc') return b.lastModified.localeCompare(a.lastModified)
      if (sortBy === 'time-asc') return a.lastModified.localeCompare(b.lastModified)
      if (sortBy === 'size-desc') return b.size - a.size
      if (sortBy === 'size-asc') return a.size - b.size
      return 0
    })
    return result
  }, [files, search, sortBy])

  const { selected, setSelected, selectMode, setSelectMode, toggleSelect, handleDragSelect, clear, selectAll } = useListSelection(filtered, (f) => f.name)

  const load = useCallback(async () => {
    setSelected(new Set())
    setLoading(true)
    try {
      const data = await getSchematics(instanceId)
      setFiles(data.filter((f) => !f.isDirectory))
    } catch (e) {
      // 失败不再静默清空——否则 API 失败与「目录为空」无法区分
      setFiles([])
      notify(t('instanceDetail.schematics.loadFailed', { error: e instanceof ApiError ? e.displayMessage : t('instanceDetail.mods.unknownError') }), 'error')
    }
    setLoading(false)
  }, [instanceId, notify, t, setSelected])

  useEffect(() => { load() }, [load, refreshKey])

  const handleImport = useCallback(async (file: File) => {
    setImporting(true)
    try {
      await importSchematic(instanceId, file)
      notify(t('instanceDetail.schematics.imported', { name: file.name }), 'success')
      load()
    } catch (e) {
      notify(t('instanceDetail.schematics.importFailed') + ': ' + (e instanceof ApiError ? e.displayMessage : String(e)), 'error')
    }
    setImporting(false)
  }, [instanceId, load, notify, t])

  const handleDeleteOne = useCallback(async (name: string) => {
    try { await deleteSchematic(instanceId, name); load() }
    catch (e) { notify(t('instanceDetail.schematics.deleteFailed') + ': ' + (e instanceof ApiError ? e.displayMessage : String(e)), 'error') }
  }, [instanceId, load, notify, t])

  const handleRename = useCallback(async () => {
    if (!renameTarget || !renameValue.trim() || renameValue === renameTarget) {
      setRenameTarget(null)
      return
    }
    setRenaming(true)
    try {
      await renameSchematic(instanceId, renameTarget, renameValue.trim())
      notify(t('instanceDetail.schematics.renamed', { name: renameValue }), 'success')
      setRenameTarget(null)
      load()
    } catch (e) {
      notify(t('instanceDetail.schematics.renameFailed') + ': ' + (e instanceof ApiError ? e.displayMessage : String(e)), 'error')
    }
    setRenaming(false)
  }, [instanceId, renameTarget, renameValue, load, notify, t])

  const handleBatchDelete = useCallback(async () => {
    setBatchDeleting(true)
    const names = Array.from(selected)
    const failed: string[] = []
    try {
      for (const name of names) {
        try { await deleteSchematic(instanceId, name) } catch { failed.push(name) }
      }
    } catch (e) {
      logError('instance.batchDelete', e)
      // 外层失败（典型为动态导入 API 失败）时一项都未执行，全部计为失败，避免谎报成功
      failed.push(...names.filter(n => !failed.includes(n)))
    }
    notifyBatchDeleteResult(notify, t, t('instanceDetail.schematics.type'), names.length - failed.length, failed)
    setSelected(new Set())
    setBatchDeleteOpen(false)
    setBatchDeleting(false)
    load()
  }, [instanceId, selected, load, notify, t, setSelected])

  const schemAnimRef = useAnimatedList<HTMLDivElement>([filtered.length, loading], { y: 12, scale: 0.95 })

  return (
    <SettingSection title={files.length > 0 ? `${t('instanceDetail.tabs.schematics')} (${files.length})` : t('instanceDetail.tabs.schematics')} icon={<PenTool className="h-4 w-4" />}>
        <div className="mb-3 flex items-center justify-between gap-3 px-4 py-3">
          <div className="flex items-center gap-2 flex-1 max-w-sm">
            <div className="relative flex-1">
              <Search className="absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t('instanceDetail.schematics.search')} className="h-8 pl-8 text-xs" />
            </div>
          </div>
          <div className="flex items-center gap-2">
            <Select value={sortBy} onChange={setSortBy} className="w-32 shrink-0">
              {SORT_OPTIONS.map((item) => (
                <SelectOption key={item.key} value={item.key}>{item.label}</SelectOption>
              ))}
            </Select>
            {/* 多选入口：显式进入批量选择模式（鼠标用户的发现入口，等价于 Ctrl+点击） */}
            <Tooltip content={t('instanceDetail.mods.selectMode')}>
              <button
                onClick={() => setSelectMode(v => !v)}
                aria-label={t('instanceDetail.mods.selectMode')}
                aria-pressed={selectMode}
                className={cn('flex h-7 w-7 items-center justify-center rounded-md border transition-colors', selectMode ? 'border-primary/30 bg-primary/10 text-primary' : 'border-input text-muted-foreground hover:bg-accent hover:text-foreground')}
              >
                <ListChecks className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
            <Button size="sm" variant="ghost" onClick={() => openFolder(gameDir + '/schematics').catch((e) => { logError('instance.openFolder', e, { path: gameDir + '/schematics' }); notify(t('dialogs.common.openFailed'), 'error') })} className="gap-1.5 h-7 text-xs">
              <FolderOpen className="h-3.5 w-3.5" />{t('instanceDetail.openFolder')}
            </Button>
            <Button size="sm" onClick={() => fileInputRef.current?.click()} disabled={importing} className="gap-1.5 h-7 text-xs">
              <MorphActionIcon active={importing} busy={RotateCwData} rest={UploadData} className="h-3.5 w-3.5" />
              {t('instanceDetail.schematics.import')}
            </Button>
            <input
              ref={fileInputRef}
              type="file"
              accept=".litematic,.schematic,.schem,.nbt"
              multiple
              className="hidden"
              onChange={(e) => {
                const filesToImport = Array.from(e.target.files ?? [])
                e.target.value = ''
                for (const f of filesToImport) void handleImport(f)
              }}
            />
          </div>
        </div>
        <ContentTransition loading={loading} skeleton={
          <div className="flex items-center justify-center gap-2 px-4 py-8 text-sm text-muted-foreground">
            <RotateCw className="h-4 w-4 animate-spin" />{t('instanceDetail.loading')}
          </div>
        }>
        {filtered.length === 0 ? (
          <div className="py-8 text-center text-sm text-muted-foreground">
            {search ? t('instanceDetail.schematics.noMatch') : t('instanceDetail.schematics.empty')}
          </div>
        ) : (
          <DragSelectArea onSelect={handleDragSelect}>
            <div ref={schemAnimRef} className="flex flex-col gap-2 p-4">
              {filtered.map((f) => (
                <div
                  key={f.name}
                  data-key={f.name}
                  data-select-item={f.name}
                  onClick={(e) => toggleSelect(f.name, e.shiftKey, e.ctrlKey)}
                  className={cn(
                    'group relative glass-surface flex cursor-pointer items-center gap-3 rounded-xl border p-3 transition-[padding,border-color,background-color] duration-200',
                    // 复选框展开时由 padding 让出空间，避免与左侧图标重叠（同 Mod 卡片）
                    selectMode || selected.has(f.name) ? 'pl-10' : 'group-hover:pl-10 focus-within:pl-10',
                    selected.has(f.name) ? 'border-primary/50 bg-primary/5' : 'border-border/60 bg-card hover:border-primary/20 hover:shadow-sm'
                  )}
                >
                  {/* 常驻复选框：多选模式 / 已选中时显示，否则 Hover 淡入（与 Mod 卡片一致） */}
                  <div
                    className={cn(
                      'absolute left-2.5 top-1/2 z-10 -translate-y-1/2 transition-all duration-200',
                      selectMode || selected.has(f.name)
                        ? 'opacity-100 scale-100'
                        : 'pointer-events-none opacity-0 scale-90 group-hover:pointer-events-auto group-hover:opacity-100 group-hover:scale-100 focus-within:pointer-events-auto focus-within:opacity-100'
                    )}
                    onClick={(e) => {
                      // 复选框独立于行选中逻辑：阻止冒泡避免二次 toggle（一次点击 = 一次状态切换）
                      e.stopPropagation()
                      // 鼠标点击后移除焦点：Radix 复选框是 <button>，点击会留下 DOM 焦点，而容器用
                      // focus-within 保持可见（键盘可达性）——不清焦点的话，最后操作的那个复选框
                      // 在取消选中、退出多选后仍常显（移开鼠标也不消失）。
                      // 仅对真实指针点击（detail > 0）失焦；键盘激活（detail === 0）保留焦点。
                      if (e.detail > 0) {
                        const focused = document.activeElement
                        if (focused instanceof HTMLElement && e.currentTarget.contains(focused)) focused.blur()
                      }
                      toggleSelect(f.name, false, true)
                    }}
                  >
                    <Checkbox checked={selected.has(f.name)} aria-label={t('instanceDetail.mods.selectMod', { name: f.name })} />
                  </div>
                  <div className={cn('flex h-9 w-9 shrink-0 items-center justify-center rounded-lg text-muted-foreground transition-colors', selected.has(f.name) ? 'bg-primary/10 text-primary' : 'bg-muted/60 group-hover:text-primary')}>
                    <PenTool className="h-4 w-4" />
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-sm font-medium">{f.name}</div>
                    <div className="mt-0.5 flex items-center gap-2 text-xs text-muted-foreground">
                      <span>{(f.size / 1024).toFixed(f.size >= 1024 * 1024 ? 1 : 0)}{f.size >= 1024 * 1024 ? ' MB' : ' KB'}</span>
                      <span className="text-border">·</span>
                      <span>{new Date(f.lastModified).toLocaleString()}</span>
                      {f.extension === 'litematic' && (
                        <span className="rounded border px-1 py-px text-[10px] text-muted-foreground/70">litematic</span>
                      )}
                    </div>
                  </div>
                  <div className="flex items-center gap-0.5 shrink-0">
                    <Tooltip content={t('instanceDetail.schematics.preview')}>
                      <button aria-label={t('instanceDetail.schematics.preview')} onClick={(e) => { e.stopPropagation(); setPreviewFile(f.name) }} className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-primary/10 hover:text-primary">
                        <Eye className="h-3.5 w-3.5" />
                      </button>
                    </Tooltip>
                    <Tooltip content={t('instanceDetail.schematics.rename')}>
                      <button aria-label={t('instanceDetail.schematics.rename')} onClick={(e) => { e.stopPropagation(); setRenameTarget(f.name); setRenameValue(f.name) }} className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground">
                        <Pen className="h-3.5 w-3.5" />
                      </button>
                    </Tooltip>
                    <Tooltip content={t('instanceDetail.schematics.delete')}>
                      <button aria-label={t('instanceDetail.schematics.delete')} onClick={(e) => { e.stopPropagation(); handleDeleteOne(f.name) }} className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-destructive/10 hover:text-destructive">
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </Tooltip>
                  </div>
                </div>
              ))}
            </div>
          </DragSelectArea>
        )}
        </ContentTransition>
      <I18nBatchToolbar
        selectedCount={selected.size}
        onClear={clear}
        onSelectAll={selectAll}
      >
        <Button variant="destructive" size="sm" onClick={() => setBatchDeleteOpen(true)}>
          <Trash2 className="h-3.5 w-3.5" />
          {t('instanceDetail.deleteSelected', { count: selected.size })}
        </Button>
      </I18nBatchToolbar>
      <Dialog open={batchDeleteOpen} onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
        <DialogHeader onClose={() => !batchDeleting && setBatchDeleteOpen(false)}>
          <DialogTitle>{t('instanceDetail.batchDeleteTitle', { type: t('instanceDetail.schematics.type') })}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <p className="text-sm text-muted-foreground">{t('instanceDetail.batchDeleteConfirm', { count: selected.size, type: t('instanceDetail.schematics.type') })}</p>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" size="sm" onClick={() => setBatchDeleteOpen(false)} disabled={batchDeleting}>{t('instanceDetail.confirm.cancel')}</Button>
          <Button size="sm" variant="destructive" onClick={handleBatchDelete} disabled={batchDeleting}>
            {batchDeleting ? t('instanceDetail.confirm.deleting') : t('instanceDetail.confirm.delete')}
          </Button>
        </DialogFooter>
      </Dialog>
      <Dialog open={renameTarget !== null} onClose={() => setRenameTarget(null)}>
        <DialogHeader onClose={() => setRenameTarget(null)}><DialogTitle>{t('instanceDetail.schematics.renameTitle')}</DialogTitle></DialogHeader>
        <DialogBody className="space-y-3">
          <div className="space-y-1.5">
            <Label className="text-xs">{t('instanceDetail.schematics.renamePlaceholder')}</Label>
            <Input
              value={renameValue}
              onChange={(e) => setRenameValue(e.target.value)}
              onKeyDown={(e) => { if (e.key === 'Enter') void handleRename() }}
              autoFocus
            />
          </div>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" size="sm" onClick={() => setRenameTarget(null)} disabled={renaming}>{t('instanceDetail.confirm.cancel')}</Button>
          <Button size="sm" onClick={() => void handleRename()} disabled={renaming || !renameValue.trim() || renameValue === renameTarget}>
            {renaming ? t('instanceDetail.confirm.deleting') : t('instanceDetail.confirm.confirm')}
          </Button>
        </DialogFooter>
      </Dialog>
      <SchematicPreviewDialog
        open={previewFile !== null}
        instanceId={instanceId}
        fileName={previewFile ?? ''}
        onClose={() => setPreviewFile(null)}
      />
    </SettingSection>
  )
}

function ServersTab({ instanceId, refreshKey, onRefresh: _onRefresh, onQuickJoinServer }: { instanceId: string; refreshKey: number; onRefresh: () => void; onQuickJoinServer: (ip: string) => void }) {
  const { t } = useI18n()
  const [search, setSearch] = useState('')
  const [servers, setServers] = useState<ServerEntry[]>([])
  const [lanGames, setLanGames] = useState<LanGameEntry[]>([])
  const [loading, setLoading] = useState(true)
  const [showAdd, setShowAdd] = useState(false)
  const [addName, setAddName] = useState('')
  const [addIp, setAddIp] = useState('')
  const [adding, setAdding] = useState(false)
  const [confirmIp, setConfirmIp] = useState<string | null>(null)
  const [pingStates, setPingStates] = useState<Record<string, ServerState>>({})
  const [editServer, setEditServer] = useState<ServerEntry | null>(null)
  const { notify } = useMessageBox()

  const load = useCallback(async () => {
    setLoading(true)
    try {
      const data = await getServers(instanceId)
      setServers(data)
      setLoading(false)
      const pingTasks = data.map(async (s) => {
        try {
          const state = await pingServer(instanceId, s.ip)
          setPingStates(p => ({ ...p, [s.ip]: state }))
        } catch {
          // 服务器离线/超时会走到这里，属预期情况：单个失败没有可展示的错误位置，
          // 逐个提示又会一次弹出 N 条。这里不处理，仅注释说明。
        }
      })
      await Promise.allSettled(pingTasks)
    }
    catch (e) {
      setServers([])
      setLoading(false)
      notify(t('instanceDetail.servers.loadFailed') + ': ' + (e instanceof ApiError ? e.displayMessage : t('instanceDetail.mods.unknownError')), 'error')
    }
  }, [instanceId, notify, t])

  useEffect(() => { load() }, [load, refreshKey])

  useEffect(() => {
    if (loading) return
    const fetchLan = async () => {
      try {
        const games = await getLanGames(instanceId)
        setLanGames(games)
      } catch (e) {
        // 局域网浏览失败时列表保持为空，与「局域网内确实没有游戏」在 UI 上无法区分，
        // 用户会以为局域网里确实没有游戏。这里给出失败原因。
        // 文案结构与本 tab 主列表的 loadFailed 保持一致（见 servers.lanLoadFailed）。
        notify(
          t('instanceDetail.servers.lanLoadFailed') +
            ': ' +
            (e instanceof ApiError ? e.displayMessage : t('instanceDetail.mods.unknownError')),
          'error',
        )
      }
    }
    fetchLan()
  }, [loading, instanceId, notify, t])

  const filtered = useMemo(() => {
    if (!search) return servers
    const q = search.toLowerCase()
    return servers.filter(s => s.name.toLowerCase().includes(q) || s.ip.toLowerCase().includes(q))
  }, [servers, search])

  const handleDelete = useCallback(async (ip: string) => {
    setConfirmIp(null)
    try {
      await deleteServer(instanceId, ip)
      notify(t('instanceDetail.servers.deleted'), 'success')
      load()
    } catch (e) {
      notify(t('instanceDetail.servers.deleteFailed') + ': ' + (e instanceof ApiError ? e.displayMessage : t('instanceDetail.mods.unknownError')), 'error')
    }
  }, [instanceId, load, notify, t])

  const handleAdd = useCallback(async () => {
    if (!addName || !addIp) return
    setAdding(true)
    try {
      await addServer(instanceId, addName, addIp)
      notify(editServer ? t('instanceDetail.servers.updated', { name: addName }) : t('instanceDetail.servers.added', { name: addName }), 'success')
      load(); setShowAdd(false); setAddName(''); setAddIp(''); setEditServer(null)
    } catch (e) {
      notify(t('instanceDetail.servers.opFailed') + ': ' + (e instanceof ApiError ? e.displayMessage : t('instanceDetail.mods.unknownError')), 'error')
    }
    setAdding(false)
  }, [instanceId, addName, addIp, load, notify, t, editServer])

  const handleEdit = useCallback((s: ServerEntry) => {
    setEditServer(s)
    setAddName(s.name)
    setAddIp(s.ip)
    setShowAdd(true)
  }, [])

  const handleCopyIp = useCallback(async (ip: string) => {
    try {
      await navigator.clipboard.writeText(ip)
      notify(t('instanceDetail.servers.copiedIp'), 'success')
    } catch {
      notify(t('instanceDetail.servers.copyFailed'), 'error')
    }
  }, [notify, t])

  const handlePing = useCallback(async (address: string) => {
    try {
      const state = await pingServer(instanceId, address)
      setPingStates(p => ({ ...p, [address]: state }))
      notify(state.isOnline ? t('instanceDetail.servers.pingDone', { ping: state.ping }) : t('instanceDetail.servers.addressOffline', { address }), state.isOnline ? 'success' : 'warning')
    } catch (e) {
      notify(t('instanceDetail.servers.pingFailed'), 'error')
    }
  }, [instanceId, notify, t])

  return (
    <>
      <SettingSection title={servers.length > 0 ? `${t('instanceDetail.tabs.servers')} (${servers.length})` : t('instanceDetail.tabs.servers')} icon={<Server className="h-4 w-4" />}>
          <div className="mb-3 flex items-center justify-between gap-3 px-4 py-3">
            <div className="flex items-center gap-2 flex-1 max-w-sm">
              <div className="relative flex-1">
                <Search className="absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
                <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t('instanceDetail.servers.search')} className="h-8 pl-8 text-xs" />
              </div>
            </div>
            <div className="flex items-center gap-2">
              <Tooltip content={t('instanceDetail.servers.pingAll')}>
                <Button size="sm" variant="ghost" onClick={() => {
                  servers.forEach(s => handlePing(s.ip))
                }} className="h-7 w-7 px-0">
                  <Wifi className="h-3.5 w-3.5" />
                </Button>
              </Tooltip>
              <Button size="sm" onClick={() => setShowAdd(true)} className="gap-1.5 h-7 text-xs">
                <Plus className="h-3.5 w-3.5" />{t('instanceDetail.servers.addServer')}
              </Button>
            </div>
          </div>
          <ContentTransition loading={loading} skeleton={
            <div className="flex flex-col gap-1 p-4">
              {Array.from({ length: 3 }).map((_, i) => (
                <Skeleton key={i} className="glass-surface flex items-center gap-3 rounded-lg border border-border/60 bg-card/95 px-3 py-2.5">
                  <div className="h-4 w-4 shrink-0 rounded bg-foreground/10" />
                  <div className="flex-1 space-y-1.5">
                    <div className="h-3.5 w-1/3 rounded bg-foreground/10" />
                    <div className="h-2.5 w-1/4 rounded bg-foreground/10" />
                  </div>
                  <div className="flex gap-1">
                    <div className="h-7 w-7 rounded bg-foreground/10" />
                    <div className="h-7 w-7 rounded bg-foreground/10" />
                    <div className="h-7 w-7 rounded bg-foreground/10" />
                  </div>
                </Skeleton>
              ))}
            </div>
          }>
          {filtered.length === 0 ? (
            <div className="py-8 text-center text-sm text-muted-foreground">
              {search ? t('instanceDetail.servers.noMatch') : t('instanceDetail.servers.empty')}
            </div>
          ) : (
            <div className="space-y-2 p-4">
              {filtered.map((s, i) => {
                const ps = pingStates[s.ip]
                const contextItems: ContextMenuItem[] = [
                  { label: t('instanceDetail.servers.edit'), onClick: () => handleEdit(s) },
                  { label: t('instanceDetail.servers.ping'), onClick: () => handlePing(s.ip) },
                  { label: t('instanceDetail.servers.copyIp'), onClick: () => handleCopyIp(s.ip) },
                  { label: t('instanceDetail.servers.quickJoin'), onClick: () => onQuickJoinServer(s.ip) },
                  { label: t('instanceDetail.servers.delete'), onClick: () => setConfirmIp(s.ip), danger: true },
                ]
                return (
                  <ContextMenu key={i} items={contextItems}>
                    <Card className="group border-border/60 bg-card/95 transition-all hover:border-primary/20 hover:shadow-sm">
                      <CardContent className="flex items-start gap-3 p-4">
                        <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-xl bg-muted text-muted-foreground overflow-hidden">
                          {(ps?.iconBase64 || s.iconBase64) ? (
                            <img src={`data:image/png;base64,${ps?.iconBase64 || s.iconBase64}`} alt={s.name} className="h-full w-full object-cover" loading="lazy" />
                          ) : (
                            <Server className="h-5 w-5 opacity-50" />
                          )}
                        </div>
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2">
                            <h3 className="font-semibold text-sm">{s.name}</h3>
                            {ps ? (
                              <span className={`inline-flex items-center gap-1 text-xs font-medium ${ps.isOnline ? 'text-green-500' : 'text-red-500'}`}>
                                <span className={`inline-block w-2 h-2 rounded-full ${ps.isOnline ? 'bg-green-500' : 'bg-red-500'}`} />
                                {ps.isOnline ? `${ps.ping}ms` : t('instanceDetail.servers.offline')}
                              </span>
                            ) : (
                              <span className="inline-flex items-center gap-1 text-xs font-medium text-muted-foreground">
                                <span className="inline-block w-2 h-2 rounded-full bg-muted-foreground/40 animate-pulse" />
                                {t('instanceDetail.servers.pinging')}
                              </span>
                            )}
                          </div>
                          <div className="mt-0.5 flex items-center gap-2 text-xs text-muted-foreground">
                            <span>{s.ip}</span>
                            {ps?.version && <><span className="text-border">·</span><span>{ps.version}</span></>}
                            {ps?.isOnline && <>
                              <span className="text-border">·</span>
                              <User className="h-3 w-3" />
                              <span>{ps.onlinePlayers}/{ps.maxPlayers}</span>
                            </>}
                          </div>
                          {ps?.description && (
                            <p className="mt-1 text-xs text-muted-foreground/70 whitespace-pre-line leading-relaxed">
                              <MinecraftText text={ps.description} />
                            </p>
                          )}
                        </div>
                        <div className="flex items-center gap-0.5 shrink-0">
                          <Tooltip content={t('instanceDetail.servers.edit')}>
                            <button onClick={() => handleEdit(s)} className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground">
                              <Pen className="h-3.5 w-3.5" />
                            </button>
                          </Tooltip>
                          <Tooltip content={t('instanceDetail.servers.copyIp')}>
                            <button onClick={() => handleCopyIp(s.ip)} className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground">
                              <Clipboard className="h-3.5 w-3.5" />
                            </button>
                          </Tooltip>
                          <Tooltip content={t('instanceDetail.servers.quickJoin')}>
                            <button onClick={() => onQuickJoinServer(s.ip)} className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-primary/10 hover:text-primary">
                              <Play className="h-3.5 w-3.5" />
                            </button>
                          </Tooltip>
                          <Tooltip content={t('instanceDetail.servers.delete')}>
                            <button onClick={() => setConfirmIp(s.ip)} className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-destructive/10 hover:text-destructive">
                              <Trash2 className="h-3.5 w-3.5" />
                            </button>
                          </Tooltip>
                        </div>
                      </CardContent>
                    </Card>
                  </ContextMenu>
                )
              })}
            </div>
          )}
          </ContentTransition>
          {lanGames.length > 0 && (
            <>
              <Separator className="my-3" />
              <div className="space-y-2 p-4">
                <div className="flex items-center gap-2">
                  <Wifi className="h-3.5 w-3.5 text-muted-foreground" />
                  <span className="text-xs font-medium text-muted-foreground">{t('instanceDetail.servers.lanGames', { count: lanGames.length })}</span>
                </div>
                {lanGames.map((g, i) => (
                  <Card key={`${g.ip}:${g.port}-${i}`} className="group border-dashed border-border/60 bg-card/95 transition-all hover:border-primary/20 hover:shadow-sm">
                    <CardContent className="flex items-start gap-3 p-4">
                      <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-xl bg-muted/50 text-muted-foreground">
                        <Wifi className="h-5 w-5" />
                      </div>
                      <div className="min-w-0 flex-1">
                        <h3 className="font-semibold text-sm">{g.worldName || t('instanceDetail.servers.lanGame')}</h3>
                        <div className="mt-0.5 flex items-center gap-2 text-xs text-muted-foreground">
                          <span>{g.ip}:{g.port}</span>
                          {g.gameVersion !== 'Unknown' && <><span className="text-border">·</span><span>{g.gameVersion}</span></>}
                        </div>
                        {g.motd && (
                          <p className="mt-1 text-xs text-muted-foreground/70 whitespace-pre-line leading-relaxed">
                            <MinecraftText text={g.motd} />
                          </p>
                        )}
                      </div>
                      <Button size="sm" onClick={() => onQuickJoinServer(`${g.ip}:${g.port}`)} className="shrink-0 gap-1.5 h-7 text-xs">
                        <Play className="h-3 w-3" />{t('instanceDetail.servers.join')}
                      </Button>
                    </CardContent>
                  </Card>
                ))}
              </div>
            </>
          )}
      </SettingSection>
      <ConfirmDialog open={confirmIp !== null} title={t('instanceDetail.servers.deleteTitle')} message={t('instanceDetail.servers.deleteConfirm', { ip: confirmIp ?? '' })} onConfirm={() => confirmIp && handleDelete(confirmIp)} onCancel={() => setConfirmIp(null)} />
      <Dialog open={showAdd} onClose={() => { setShowAdd(false); setEditServer(null) }}>
        <DialogHeader onClose={() => { setShowAdd(false); setEditServer(null) }}><DialogTitle>{editServer ? t('instanceDetail.servers.editTitle') : t('instanceDetail.servers.addTitle')}</DialogTitle></DialogHeader>
        <DialogBody className="space-y-3">
          <div className="space-y-1.5">
            <Label className="text-xs">{t('instanceDetail.servers.name')}</Label>
            <Input value={addName} onChange={(e) => setAddName(e.target.value)} placeholder="My Server" />
          </div>
          <div className="space-y-1.5">
            <Label className="text-xs">{t('instanceDetail.servers.address')}</Label>
            <Input value={addIp} onChange={(e) => setAddIp(e.target.value)} placeholder="example.com:25565" />
          </div>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" size="sm" onClick={() => { setShowAdd(false); setEditServer(null) }}>{t('instanceDetail.confirm.cancel')}</Button>
          <Button size="sm" onClick={handleAdd} disabled={adding || !addName || !addIp}>{adding ? (editServer ? t('instanceDetail.servers.updating') : t('instanceDetail.servers.adding')) : (editServer ? t('instanceDetail.servers.save') : t('instanceDetail.servers.add'))}</Button>
        </DialogFooter>
      </Dialog>
    </>
  )
}

/** 需要翻译的按键名：code → instanceDetail.gamesettings.keys 下的 i18n key */
const KEY_I18N_MAP: Record<string, string> = {
  'key.keyboard.unknown': 'unbound',
  'key.keyboard.space': 'space',
  'key.keyboard.enter': 'enter',
  'key.keyboard.backspace': 'backspace',
  'key.keyboard.left.shift': 'leftShift',
  'key.keyboard.right.shift': 'rightShift',
  'key.keyboard.left.control': 'leftControl',
  'key.keyboard.right.control': 'rightControl',
  'key.keyboard.left.alt': 'leftAlt',
  'key.keyboard.right.alt': 'rightAlt',
  'key.keyboard.left.super': 'leftSuper',
  'key.keyboard.right.super': 'rightSuper',
  'key.keyboard.menu': 'menu',
  'key.mouse.0': 'mouseLeft',
  'key.mouse.1': 'mouseRight',
  'key.mouse.2': 'mouseMiddle',
  'key.keyboard.kp.add': 'keypadAdd',
  'key.keyboard.kp.subtract': 'keypadSubtract',
  'key.keyboard.kp.multiply': 'keypadMultiply',
  'key.keyboard.kp.divide': 'keypadDivide',
  'key.keyboard.kp.decimal': 'keypadDecimal',
  'key.keyboard.kp.enter': 'keypadEnter',
}

/** 无需翻译的按键名（符号/功能键），code → 显示文本 */
const KEY_DISPLAY_MAP: Record<string, string> = {
  'key.keyboard.apostrophe': "'",
  'key.keyboard.comma': ',',
  'key.keyboard.minus': '-',
  'key.keyboard.period': '.',
  'key.keyboard.slash': '/',
  'key.keyboard.semicolon': ';',
  'key.keyboard.equal': '=',
  'key.keyboard.grave.accent': '`',
  'key.keyboard.left.bracket': '[',
  'key.keyboard.right.bracket': ']',
  'key.keyboard.backslash': '\\',
  'key.keyboard.escape': 'Esc',
  'key.keyboard.tab': 'Tab',
  'key.keyboard.insert': 'Insert',
  'key.keyboard.delete': 'Delete',
  'key.keyboard.right': '→',
  'key.keyboard.left': '←',
  'key.keyboard.down': '↓',
  'key.keyboard.up': '↑',
  'key.keyboard.page.up': 'Page Up',
  'key.keyboard.page.down': 'Page Down',
  'key.keyboard.home': 'Home',
  'key.keyboard.end': 'End',
  'key.keyboard.caps.lock': 'Caps Lock',
  'key.keyboard.scroll.lock': 'Scroll Lock',
  'key.keyboard.num.lock': 'Num Lock',
  'key.keyboard.print.screen': 'Print Screen',
  'key.keyboard.pause': 'Pause',
}

for (let i = 0; i <= 9; i++) KEY_DISPLAY_MAP[`key.keyboard.${i}`] = `${i}`
for (let i = 1; i <= 25; i++) KEY_DISPLAY_MAP[`key.keyboard.f${i}`] = `F${i}`
for (const c of 'abcdefghijklmnopqrstuvwxyz') KEY_DISPLAY_MAP[`key.keyboard.${c}`] = c.toUpperCase()

function mapJSCodeToMinecraft(code: string): string | null {
  const m: Record<string, string> = {
    Space: 'key.keyboard.space',
    Escape: 'key.keyboard.escape',
    Enter: 'key.keyboard.enter',
    Tab: 'key.keyboard.tab',
    Backspace: 'key.keyboard.backspace',
    Insert: 'key.keyboard.insert',
    Delete: 'key.keyboard.delete',
    ArrowRight: 'key.keyboard.right', ArrowLeft: 'key.keyboard.left',
    ArrowDown: 'key.keyboard.down', ArrowUp: 'key.keyboard.up',
    PageUp: 'key.keyboard.page.up', PageDown: 'key.keyboard.page.down',
    Home: 'key.keyboard.home', End: 'key.keyboard.end',
    CapsLock: 'key.keyboard.caps.lock',
    ScrollLock: 'key.keyboard.scroll.lock',
    NumLock: 'key.keyboard.num.lock',
    PrintScreen: 'key.keyboard.print.screen',
    Pause: 'key.keyboard.pause',
    ShiftLeft: 'key.keyboard.left.shift', ShiftRight: 'key.keyboard.right.shift',
    ControlLeft: 'key.keyboard.left.control', ControlRight: 'key.keyboard.right.control',
    AltLeft: 'key.keyboard.left.alt', AltRight: 'key.keyboard.right.alt',
    MetaLeft: 'key.keyboard.left.super', MetaRight: 'key.keyboard.right.super',
    ContextMenu: 'key.keyboard.menu',
    Semicolon: 'key.keyboard.semicolon', Quote: 'key.keyboard.apostrophe',
    Comma: 'key.keyboard.comma', Minus: 'key.keyboard.minus',
    Period: 'key.keyboard.period', Slash: 'key.keyboard.slash',
    BracketLeft: 'key.keyboard.left.bracket', BracketRight: 'key.keyboard.right.bracket',
    Backslash: 'key.keyboard.backslash',
    Backquote: 'key.keyboard.grave.accent',
    Equal: 'key.keyboard.equal',
  }
  if (m[code]) return m[code]
  if (code.startsWith('Key')) return `key.keyboard.${code.slice(3).toLowerCase()}`
  if (code.startsWith('Digit')) return `key.keyboard.${code.slice(5)}`
  if (code.startsWith('Numpad')) { const n = code.slice(6); return isNaN(Number(n)) ? null : `key.keyboard.kp.${n}` }
  if (code.startsWith('F') && code.length <= 4) { const n = parseInt(code.slice(1)); return n >= 1 && n <= 25 ? `key.keyboard.f${n}` : null }
  return null
}

/** 值是否为 JSON 数组形态（options.txt 的 resourcePacks/datapacks 等）。 */
function isJsonArrayValue(value: string): boolean {
  const v = value.trim()
  if (!v.startsWith('[') || !v.endsWith(']')) return false
  try { return Array.isArray(JSON.parse(v)) } catch { return false }
}

/** 解析 JSON 数组为字符串列表；失败/非数组 → 空列表。 */
function parseJsonArray(value: string): string[] {
  try {
    const arr = JSON.parse(value)
    if (Array.isArray(arr)) return arr.map((x) => String(x))
  } catch { /* fallthrough */ }
  return []
}

/** 数组类游戏设置（resourcePacks/datapacks 等）的列表编辑器：chips 可增删。 */
function GameListSettingEditor({ name, value, onChange, t }: {
  name: string
  value: string
  onChange: (name: string, value: string) => void
  t: (key: string, params?: Record<string, string | number>) => string
}) {
  const [draft, setDraft] = useState('')
  const items = parseJsonArray(value)
  const commit = (next: string[]) => onChange(name, JSON.stringify(next))
  const removeAt = (idx: number) => commit(items.filter((_, i) => i !== idx))
  const addItem = () => {
    const v = draft.trim()
    if (!v) return
    commit([...items, v])
    setDraft('')
  }
  return (
    <div className="flex max-w-full min-w-[260px] flex-wrap items-center justify-end gap-1">
      {items.map((item, i) => (
        <span
          key={`${i}-${item}`}
          className="inline-flex max-w-[180px] items-center gap-1 rounded-full border border-border bg-muted/50 px-2 py-0.5 text-xs"
        >
          <span className="truncate">{item}</span>
          <Tooltip content={t('instanceDetail.gamesettings.remove')}>
            <button
              type="button"
              onClick={() => removeAt(i)}
              className="text-muted-foreground transition-colors hover:text-destructive"
              aria-label={t('instanceDetail.gamesettings.remove')}
            >
              <X className="h-3 w-3" />
            </button>
          </Tooltip>
        </span>
      ))}
      <div className="flex items-center gap-1">
        <input
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter') addItem() }}
          placeholder={t('instanceDetail.gamesettings.addPlaceholder')}
          className="h-7 w-28 rounded-md border border-input bg-background px-2 text-xs shadow-sm outline-none focus-visible:ring-1 focus-visible:ring-ring"
        />
        <Tooltip content={t('instanceDetail.gamesettings.add')}>
          <button
            type="button"
            onClick={addItem}
            className="flex h-6 w-6 items-center justify-center rounded-md border border-input text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
            aria-label={t('instanceDetail.gamesettings.add')}
          >
            <Plus className="h-3 w-3" />
          </button>
        </Tooltip>
      </div>
    </div>
  )
}

function useInstanceGameSettings(instanceId: string | undefined, active: boolean, refreshKey: number) {
  const { notify } = useMessageBox()
  const { t } = useI18n()
  const [settings, setSettings] = useState<GameSettingDto[]>([])
  const [loading, setLoading] = useState(true)
  const [saving, setSaving] = useState<Set<string>>(new Set())

  const request = useRef<symbol | null>(null)
  const load = useCallback(async () => {
    if (!instanceId) return
    const seq = Symbol()
    request.current = seq
    setLoading(true)
    try {
      const data = await getGameSettings(instanceId)
      if (seq !== request.current) return
      setSettings(data)
    }
    catch (e) {
      if (seq !== request.current) return
      setSettings([])
      // 读取失败会被静默显示成「暂无游戏设置」，与实例本就没有设置项无法区分，
      // 用户会以为这个页面坏了；这里必须把失败原因说出来。
      notify(e instanceof ApiError ? e.displayMessage : String(e), 'error')
    }
    setLoading(false)
  }, [instanceId, notify])

  useEffect(() => {
    if (active) void load()
    return () => { request.current = null }
  }, [load, active, refreshKey])

  const handleChange = useCallback(async (name: string, value: string) => {
    if (!instanceId) return
    const pending = request.current
    setSettings(prev => prev.map(s => s.name === name ? { ...s, currentValue: value } : s))
    setSaving(prev => new Set(prev).add(name))
    try { await setGameSetting(instanceId, name, value) }
    catch (e) {
      // 写失败的代价最大：上面那行已把新值渲染到界面上。只提示而不回滚的话，
      // 界面会一直显示一个并未保存的值，与已保存的状态无法区分。
      // 重新拉取一次，让界面回到服务器上的真实值（load 自带 loading 态）。
      // 不 await：保存已经结束（失败），saving 标记应立即清除，重新加载异步进行。
      notify(e instanceof ApiError ? e.displayMessage : String(e), 'error')
      if (pending === request.current) void load()
    }
    setSaving(prev => {
      const next = new Set(prev)
      next.delete(name)
      return next
    })
  }, [instanceId, notify, load])

  const backendLabel = t('instanceDetail.gamesettings.graphicsBackend')
  const backendOptions: Record<string, string> = {
    default: t('instanceDetail.gamesettings.graphicsBackendDefault'),
    opengl: 'OpenGL',
    vulkan: 'Vulkan',
  }
  const backend = settings.find(s => s.name === 'preferredGraphicsBackend' && s.isAvailableInCurrentVersion)
  const backendSelect = !loading && backend ? (
    <Select
      value={backend.currentValue}
      disabled={saving.has(backend.name)}
      onChange={value => handleChange(backend.name, value)}
      className="w-full"
    >
      {Object.entries(backendOptions).map(([value, label]) => (
        <SelectOption key={value} value={value}>{label}</SelectOption>
      ))}
    </Select>
  ) : null

  return { settings, loading, saving, handleChange, backend, backendLabel, backendOptions, backendSelect }
}

function GameSettingsTab({ gameSettings }: { gameSettings: ReturnType<typeof useInstanceGameSettings> }) {
  const { t } = useI18n()
  const [search, setSearch] = useState('')
  const [listeningKey, setListeningKey] = useState<string | null>(null)
  const { settings, loading, saving, handleChange, backendLabel, backendOptions, backendSelect } = gameSettings
  const visibleSettings = useMemo(() => settings.filter(s =>
    s.name !== 'preferredGraphicsBackend' || s.isAvailableInCurrentVersion
  ), [settings])
  const query = search.toLowerCase()
  const filtered = visibleSettings.filter(s =>
    s.name.toLowerCase().includes(query) ||
    s.description.toLowerCase().includes(query) ||
    (s.name === 'preferredGraphicsBackend' &&
      [backendLabel, s.validValuesRaw, ...Object.values(backendOptions)].some(v => v.toLowerCase().includes(query)))
  )

  const parseRange = (vv: string): [number, number, number, boolean] | null => {
    const m = vv.match(/^(\d+(?:\.\d+)?)\s*[-–]\s*(\d+(?:\.\d+)?)$/)
    if (!m) return null
    const min = parseFloat(m[1])
    const max = parseFloat(m[2])
    const step = m[1].includes('.') || m[2].includes('.') ? 0.1 : 1
    const isPercent = min === 0 && Math.abs(max - 1.0) < 0.001
    return isPercent ? [0, 100, 1, true] : [min, max, step, false]
  }

  const parseEnum = (vv: string): string[] => vv.split(',').map(v => v.trim()).filter(Boolean)
  const isKeybinding = (name: string) => name.startsWith('key_')

  const formatKeyDisplay = (code: string): string => {
    const i18nKey = KEY_I18N_MAP[code]
    if (i18nKey) return t(`instanceDetail.gamesettings.keys.${i18nKey}`)
    const name = KEY_DISPLAY_MAP[code]
    if (name) return name
    if (code.startsWith('key.keyboard.kp.')) {
      const n = code.slice('key.keyboard.kp.'.length)
      if (/^\d+$/.test(n)) return t('instanceDetail.gamesettings.keys.keypad', { n })
    }
    if (code.startsWith('key.keyboard.')) return code.slice('key.keyboard.'.length).toUpperCase()
    if (code.startsWith('key.mouse.')) {
      const n = code.slice('key.mouse.'.length)
      return t('instanceDetail.gamesettings.keys.mouseButton', { n })
    }
    return code
  }

  useEffect(() => {
    if (!listeningKey) return
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault()
      e.stopPropagation()
      const key = mapJSCodeToMinecraft(e.code)
      if (key) { handleChange(listeningKey, key); setListeningKey(null) }
    }
    const onMouse = (e: MouseEvent) => {
      e.preventDefault()
      e.stopPropagation()
      const btn = e.button
      const mc = btn === 0 ? 0 : btn === 2 ? 1 : btn === 1 ? 2 : btn
      handleChange(listeningKey, `key.mouse.${mc}`)
      setListeningKey(null)
    }
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('mousedown', onMouse, true)
    return () => { window.removeEventListener('keydown', onKey, true); window.removeEventListener('mousedown', onMouse, true) }
  }, [listeningKey, handleChange])

  return (
    <SettingSection title={t('instanceDetail.tabs.gamesettings')} icon={<Gamepad2 className="h-4 w-4" />}>
      <div className="flex items-center justify-between gap-3 px-4 py-3">
        <div className="flex items-center gap-2 flex-1 max-w-sm">
          <div className="relative flex-1">
            <Search className="absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t('instanceDetail.gamesettings.search')} className="h-8 pl-8 text-xs" />
          </div>
        </div>
        {!loading && <span className="shrink-0 text-xs font-normal text-muted-foreground">({visibleSettings.length})</span>}
      </div>
        <ContentTransition loading={loading} skeleton={
          <div className="space-y-3 p-4">
            {Array.from({ length: 8 }).map((_, i) => (
              <Skeleton key={i} className="flex items-center gap-3">
                <div className="flex-1 space-y-1.5">
                  <div className="h-4 w-1/4 rounded bg-foreground/10" />
                  <div className="h-3 w-1/2 rounded bg-foreground/10" />
                </div>
                <div className="h-8 w-32 rounded bg-foreground/10" />
              </Skeleton>
            ))}
          </div>
        }>
        {filtered.length === 0 ? (
          <div className="py-8 text-center text-sm text-muted-foreground">
            {search ? t('instanceDetail.gamesettings.noMatch') : t('instanceDetail.gamesettings.empty')}
          </div>
        ) : (
          <div className="space-y-1 overflow-hidden p-4">
            {filtered.map((s) => {
              const range = parseRange(s.validValuesRaw)
              const enumOpts = parseEnum(s.validValuesRaw)
              const keybind = isKeybinding(s.name)
              const graphicsBackend = s.name === 'preferredGraphicsBackend'
              return (
                <div key={s.name} className="flex items-center justify-between gap-3 rounded-lg px-3 py-1.5 transition-colors hover:bg-accent/50 min-w-0">
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <span className="text-sm font-medium truncate">{graphicsBackend ? backendLabel : s.name}</span>
                      {saving.has(s.name) && <span className="shrink-0 text-[10px] text-muted-foreground">...</span>}
                    </div>
                    <p className="text-xs text-muted-foreground truncate">{s.description}</p>
                  </div>
                  <div className={cn('shrink-0 min-w-0', s.valueKind === 'List' || isJsonArrayValue(s.currentValue) ? 'max-w-[60%]' : 'max-w-40')}>
                    {s.valueKind === 'Boolean' && (
                      <Checkbox
                        checked={s.currentValue === 'true'}
                        onCheckedChange={(c) => handleChange(s.name, c === true ? 'true' : 'false')}
                      />
                    )}
                    {keybind && (
                      <button
                        onClick={() => setListeningKey(s.name)}
                        className={cn(
                          'h-7 rounded-md border px-2.5 text-xs font-medium transition-colors min-w-[60px]',
                          listeningKey === s.name
                            ? 'border-primary bg-primary/10 text-primary animate-pulse'
                            : 'border-input bg-background hover:bg-accent hover:text-accent-foreground'
                        )}
                      >
                        {listeningKey === s.name ? t('instanceDetail.gamesettings.pressKey') : formatKeyDisplay(s.currentValue)}
                      </button>
                    )}
                    {graphicsBackend && backendSelect}
                    {!graphicsBackend && !keybind && s.valueKind === 'Enum' && enumOpts.length > 0 && (
                      <Select
                        value={s.currentValue}
                        onChange={(v) => handleChange(s.name, v)}
                        className="w-full"
                        placeholder={t('common.select')}
                      >
                        {enumOpts.map((opt) => (
                          <SelectOption key={opt} value={opt}>{opt}</SelectOption>
                        ))}
                      </Select>
                    )}
                    {!keybind && s.valueKind === 'Range' && range && (
                      <div className="flex items-center gap-1.5">
                        <input
                          type="range"
                          min={range[0]}
                          max={range[1]}
                          step={range[2]}
                          value={range[3] ? Math.round(parseFloat(s.currentValue || '0') * 100) : parseFloat(s.currentValue) || range[0]}
                          onChange={(e) => {
                            const raw = parseFloat(e.target.value)
                            handleChange(s.name, range[3] ? (raw / 100).toString() : raw.toString())
                          }}
                          className="w-24"
                        />
                        <span className="w-12 text-right text-xs tabular-nums text-muted-foreground truncate">
                          {range[3] ? `${Math.round(parseFloat(s.currentValue || '0') * 100)}%` : s.currentValue}
                        </span>
                      </div>
                    )}
                    {!keybind && (s.valueKind === 'List' || isJsonArrayValue(s.currentValue)) && (
                      <GameListSettingEditor name={s.name} value={s.currentValue} onChange={handleChange} t={t} />
                    )}
                    {!keybind && s.valueKind === 'Text' && !isJsonArrayValue(s.currentValue) && (
                      <Input
                        value={s.currentValue}
                        onChange={(e) => handleChange(s.name, e.target.value)}
                        className="h-7 w-full text-xs"
                      />
                    )}
                    {!keybind && s.valueKind !== 'Boolean' && s.valueKind !== 'Enum' && s.valueKind !== 'Range' && s.valueKind !== 'Text' && (
                      <span className="text-xs text-muted-foreground truncate block">{s.currentValue}</span>
                    )}
                  </div>
                </div>
              )
            })}
          </div>
        )}
        </ContentTransition>
    </SettingSection>
  )
}

type InstancePatch = Partial<CreateInstanceRequest> & { isHidden?: boolean }

/** GC 选项显示名：专有名词不翻译。 */
const GC_LABELS: Record<Exclude<GcOption, 'auto'>, string> = {
  g1: 'G1',
  zgc: 'ZGC',
  parallel: 'Parallel',
  serial: 'Serial',
  cms: 'CMS',
}

/** 实例更新接口支持的字段：重置某一项时只提交这些字段，绝不整对象覆盖。 */
const INSTANCE_PATCH_FIELDS = new Set<string>([
  'name',
  'gameVersion',
  'loader',
  'loaderVersion',
  'javaPath',
  'maxMemory',
  'memoryMode',
  'memoryExpertMode',
  'gc',
  'jvmArgs',
  'isHidden',
  'versionIsolation',
  'customGroupIds',
  'remark',
  'skipIntegrityCheck',
  'gameWindowMode',
  'gameWindowWidth',
  'gameWindowHeight',
  'processPriority',
  'androidRenderer',
  'androidResolutionScale',
  'androidMaxFrameRate',
  'icon',
  'iconData',
])

/**
 * 把表单字段转成更新补丁。
 * 空字符串/undefined 对可空字段显式转 null（后端区分「没传」与「传 null」），
 * 这样用户清空设置才能真正落盘，而不是被当成“未修改”。
 */
function toInstancePatch(field: string, value: unknown): InstancePatch | null {
  if (!INSTANCE_PATCH_FIELDS.has(field)) return null
  if (field === 'name') {
    const text = typeof value === 'string' ? value : ''
    return text.trim() ? { name: text } : null
  }
  if (field === 'loader' || field === 'loaderVersion') {
    const text = typeof value === 'string' ? value.trim() : ''
    return text ? ({ [field]: text } as InstancePatch) : null
  }
  if (field === 'javaPath' || field === 'jvmArgs' || field === 'remark') {
    if (value === undefined || value === null) return { [field]: null } as InstancePatch
    const text = typeof value === 'string' ? value : String(value)
    return { [field]: text.trim() ? text : null } as InstancePatch
  }
  if (field === 'versionIsolation') {
    // undefined 也代表“跟随全局”：必须显式发 null 清除，不能当成“未修改”。
    return { versionIsolation: value === undefined ? null : (value as boolean | null) }
  }
  if (field === 'gameWindowMode' || field === 'processPriority') {
    // 实例侧 null = 跟随全局；重置到初始 undefined 时同样必须发 null。
    return { [field]: value === undefined ? null : (value as string | null) } as InstancePatch
  }
  if (field === 'androidRenderer') {
    const text = typeof value === 'string' ? value.trim() : ''
    return { androidRenderer: text || null }
  }
  if (field === 'androidResolutionScale' || field === 'androidMaxFrameRate') {
    if (value === undefined || value === null) return { [field]: null } as InstancePatch
    const num = typeof value === 'number' && Number.isFinite(value) ? Math.round(value) : null
    return { [field]: num } as InstancePatch
  }
  if (field === 'gameWindowWidth' || field === 'gameWindowHeight') {
    const num = typeof value === 'number' && Number.isFinite(value) && value > 0 ? Math.round(value) : null
    return { [field]: num } as InstancePatch
  }
  if (field === 'memoryMode') {
    // undefined 代表“恢复默认 auto”：必须显式发 null 清除独立配置里的值。
    if (value === 'auto' || value === 'custom') return { memoryMode: value }
    return { memoryMode: null }
  }
  if (field === 'memoryExpertMode') {
    return { memoryExpertMode: value === undefined ? null : (value as boolean | null) }
  }
  if (field === 'gc') {
    // 'auto' 与清空都落成 null：独立配置里不保留冗余值。
    return { gc: typeof value === 'string' && value !== 'auto' ? (value as GcOption) : null }
  }
  if (field === 'icon') {
    // 只切显示来源，不动 iconData：选内置图标后仍可从「默认图标」切回图片。
    const text = typeof value === 'string' ? value.trim() : ''
    return { icon: text || null }
  }
  if (field === 'iconData') {
    // 图片图标要显示出来必须清掉 icon：InstanceIcon 优先内置图标。
    const text = typeof value === 'string' ? value.trim() : ''
    return { icon: null, iconData: text || null }
  }
  if (value === undefined) return null
  return { [field]: value } as InstancePatch
}

export default function InstanceDetailPage() {
  const { id } = useParams<{ id: string }>()
  const navigate = useNavigate()
  const { t, lang } = useI18n()
  const { needsAccount, resolve: resolveAccountCheck, showNoAccount, showSelectAccount, handleAddAccount, handleGoToAccounts, handleCancelNoAccount, handleCancelSelect, handleSelectAccount } = useRequireDefaultAccount()
  const { state: _debugState } = useDebug()
  const [searchParams] = useSearchParams()
  const [tab, setTab] = useState<TabId>(() => {
    const t = searchParams.get('tab')
    return t && TABS.some(x => x.id === t) ? t as TabId : 'overview'
  })
  const [instance, setInstance] = useState<GameInstance | null>(null)
  const [loading, setLoading] = useState(true)
  // 整合包原地更新（issue #118）
  const [modpackUpdateOpen, setModpackUpdateOpen] = useState(false)
  const gameDir = useMemo(() => {
    if (!instance) return ''
    if (instance.resolvedGameDir) return instance.resolvedGameDir
    const isolated = instance.versionIsolation ?? getSettings().versionIsolation
    if (isolated) {
      const vn = instance.name
      return `${instance.gameDir.replace(/\\/g, '/')}/versions/${vn}`
    }
    return instance.gameDir
  }, [instance])
  const [saving, setSaving] = useState(false)
  const javaRuntimes = useJavaRuntimes()
  const [accounts, setAccounts] = useState<Account[]>([])
  const [form, setForm] = useState<GameInstance | null>(null)
  const isWindows = !navigator.userAgent.includes('Mac') && !navigator.userAgent.includes('Linux')
  const initialFormRef = useRef<GameInstance | null>(null)
  const [sysInfo, setSysInfo] = useState<SystemInfo | null>(null)
  const [androidRenderers, setAndroidRenderers] = useState<string[]>([])
  const isAndroid = resolveIsAndroid(sysInfo?.osName)
  const [memoryMode, setMemoryMode] = useState<'auto' | 'custom'>('auto')
  const [memPlan, setMemPlan] = useState<MemoryRecommendation | null>(null)
  const [isDefault, setIsDefault] = useState(false)
  const [verifying, setVerifying] = useState(false)
  const [repairing, setRepairing] = useState(false)
  const [repairProgress, setRepairProgress] = useState(0)
  const [showMicrosoftReauth, setShowMicrosoftReauth] = useState(false)
  const [deleteConfirmOpen, setDeleteConfirmOpen] = useState(false)
  const [exportOpen, setExportOpen] = useState(false)
  const [savesRefresh, setSavesRefresh] = useState(0)
  const [screenshotsRefresh, setScreenshotsRefresh] = useState(0)
  const [modsRefresh, setModsRefresh] = useState(0)
  const [resourcePacksRefresh, setResourcePacksRefresh] = useState(0)
  const [shadersRefresh, setShadersRefresh] = useState(0)
  const [dataPacksRefresh, setDataPacksRefresh] = useState(0)
  const [schematicsRefresh, setSchematicsRefresh] = useState(0)
  const [serversRefresh, setServersRefresh] = useState(0)
  const [gameSettingsRefresh, setGameSettingsRefresh] = useState(0)
  const gameSettings = useInstanceGameSettings(id, tab === 'settings' || tab === 'gamesettings', gameSettingsRefresh)
  const [detailRefreshKey, setDetailRefreshKey] = useState(0)
  const [selectedAccountUuid, setSelectedAccountUuid] = useState<string | null>(null)
  const [groups, setGroups] = useState<InstanceGroup[]>([])
  const [editingRemark, setEditingRemark] = useState(false)
  const [remarkValue, setRemarkValue] = useState('')

  useEffect(() => {
    if (!isAndroid) return
    let cancelled = false
    listRenderers()
      .then((list) => { if (!cancelled) setAndroidRenderers(list.map((p) => p.renderer)) })
      .catch(() => {})
    return () => { cancelled = true }
  }, [isAndroid])

  const refreshDetail = useCallback(() => {
    cacheInvalidate('api-instance-')
    setDetailRefreshKey(k => k + 1)
    setSavesRefresh(k => k + 1)
    setScreenshotsRefresh(k => k + 1)
    setModsRefresh(k => k + 1)
    setResourcePacksRefresh(k => k + 1)
    setShadersRefresh(k => k + 1)
    setDataPacksRefresh(k => k + 1)
    setSchematicsRefresh(k => k + 1)
    setServersRefresh(k => k + 1)
    setGameSettingsRefresh(k => k + 1)
  }, [])

  useEffect(() => {
    if (!id) return
    let cancelled = false
    async function load() {
      setLoading(true)
      try {
        const cacheKey = `api-instance-${id}`
        const cached = cacheGet<GameInstance>(cacheKey)
        if (cached) { setInstance(cached); setForm({ ...cached }); initialFormRef.current = cached }
        const [inst, accts, sys] = await Promise.all([getInstance(id!), loadAccounts(), getSystemInfo(), loadInstances()])
        if (cancelled) return
        setInstance(inst)
        setForm({ ...inst })
        initialFormRef.current = inst
        cacheSet(cacheKey, inst)
        setAccounts(accts)
        setSysInfo(sys)
        setIsDefault(useInstancesStore.getState().defaultInstance?.id === id)
        setMemoryMode(inst.memoryMode === 'custom' ? 'custom' : 'auto')
        // 先清空：切实例时不能沿用上一个实例的 GC 选项与滑杆上限。
        setMemPlan(null)
        const planSeq = ++memPlanSeqRef.current
        getMemoryRecommendation(id!).then((rec) => {
          if (!cancelled && currentIdRef.current === id && planSeq === memPlanSeqRef.current) setMemPlan(rec)
        }).catch(() => {})
        getInstanceGroups().then(setGroups).catch(() => {})
      } catch { if (!cancelled) navigate('/instances') }
      if (!cancelled) setLoading(false)
      loadCustomRuntimes().catch(() => {})
      if (!hasAnyRuntimes()) {
        scanRuntimes('quick').catch(() => {})
      }
    }
    load()
    return () => { cancelled = true }
  }, [id, navigate, detailRefreshKey])

  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  /** 当前路由实例：异步保存返回后据此丢弃已切走的响应。 */
  const currentIdRef = useRef(id)
  /** 已发起的保存序号：只允许最新一次响应更新 UI/回滚。 */
  const saveSeqRef = useRef(0)
  /** 自动内存请求序号：切换 custom/重置/换实例时作废尚未返回的推荐值。 */
  const autoMemorySeqRef = useRef(0)
  /** 内存/GC 推荐请求序号：只允许最新一次响应改写 memPlan（滑杆上限与 GC 选项）。 */
  const memPlanSeqRef = useRef(0)
  /** 待提交的字段补丁：防抖期间连续修改多个字段也会合并，但每个字段仍是独立键。 */
  const pendingPatchRef = useRef<InstancePatch>({})
  const iconFileRef = useRef<HTMLInputElement>(null)
  /** 图标选择序号：解码完成时序号已变说明用户改选了别的图标，旧结果必须丢弃。 */
  const iconPickSeqRef = useRef(0)

  // 切换实例时丢掉上一个实例的待提交补丁，避免防抖窗口内把 A 的改动提交到 B。
  useEffect(() => {
    currentIdRef.current = id
    pendingPatchRef.current = {}
    saveSeqRef.current += 1
    autoMemorySeqRef.current += 1
    memPlanSeqRef.current += 1
    iconPickSeqRef.current += 1
    setSaving(false)
    if (saveTimerRef.current) {
      clearTimeout(saveTimerRef.current)
      saveTimerRef.current = null
    }
  }, [id])

  const { launchInstance: ctxLaunchInstance, showLaunchError } = useRunningActions()
  const runningInstances = useRunningInstances()
  const { confirm, notify } = useMessageBox()

  /**
   * 「检查更新」按钮的禁用原因（issue #118）。
   * 不可更新时禁用并给出原因，而不是隐藏按钮 —— 隐藏会让用户以为功能不存在。
   */
  const modpackUpdateDisabledReason = useMemo(() => {
    if (!instance?.modpackName) return t('instanceDetail.overview.checkModpackUpdateNoPack')
    if (runningInstances.some(r => r.instanceId === id)) {
      return t('instanceDetail.overview.checkModpackUpdateRunning')
    }
    if (instance.modpackOrigin !== 'resource-center') {
      return t('dialogs.modpackUpdate.reason.notResourceCenter')
    }
    const isolated = instance.versionIsolation ?? getSettings().versionIsolation
    if (!isolated) return t('dialogs.modpackUpdate.reason.notVersionIsolated')
    return null
  }, [instance, runningInstances, id, t])

  /** 更新完成后刷新概览数据（模组列表与实例记录都会变）。 */
  const handleModpackUpdateDone = useCallback(async () => {
    cacheInvalidate('api-instance-')
    if (id) {
      try {
        const fresh = await getInstance(id)
        setInstance(fresh)
        setForm(fresh)
        initialFormRef.current = fresh
      } catch {
        /* 刷新失败不影响更新本身：下次进入页面自然重取 */
      }
    }
  }, [id])

  /**
   * 提交待保存补丁。每次只发送真正改动的字段，后端据此按键更新
   * `qomicex.json`——重置内存只提交 `maxMemory`，不会连带清空 JVM 参数。
   */
  const flushPatch = useCallback(async () => {
    const patch = pendingPatchRef.current
    pendingPatchRef.current = {}
    if (!id || Object.keys(patch).length === 0) return
    const requestId = id
    const sequence = ++saveSeqRef.current
    setSaving(true)
    try {
      const updated = await updateInstance(requestId, patch as Partial<CreateInstanceRequest>)
      // 已切走实例，或已有更新的保存请求：旧响应不得覆盖当前页面。
      if (currentIdRef.current !== requestId || sequence !== saveSeqRef.current) return
      setInstance(updated)
      cacheSet(`api-instance-${requestId}`, updated)
      if ('versionIsolation' in patch) setGameSettingsRefresh(k => k + 1)
      // 专家模式改变封顶：重新拉推荐，否则滑杆上限停留在旧值。
      if ('memoryExpertMode' in patch) {
        const planSeq = ++memPlanSeqRef.current
        const autoMode = (instance?.memoryMode ?? 'auto') !== 'custom'
        getMemoryRecommendation(requestId)
          .then((rec) => {
            if (currentIdRef.current !== requestId || planSeq !== memPlanSeqRef.current) return
            setMemPlan(rec)
            // auto 模式下推荐值就是下次启动用的堆：同步显示并落盘，否则滑杆停在旧值。
            if (autoMode) {
              setForm((f) => (f ? { ...f, maxMemory: rec.recommendedMb } : f))
              void updateInstance(requestId, { maxMemory: rec.recommendedMb }).catch(() => {})
            }
          })
          .catch(() => {})
      }
    } catch (e) {
      if (currentIdRef.current !== requestId || sequence !== saveSeqRef.current) return
      notify(e instanceof ApiError ? e.displayMessage : String(e), 'error')
      // 保存失败：只回滚本次提交的字段到服务端值，其它未保存的编辑保持不动。
      setForm((f) => {
        if (!f || !instance) return f
        const next = { ...f } as unknown as Record<string, unknown>
        // 只回滚“失败后用户没有再次修改”的字段；若用户已经输入了新值，
        // 该字段还在待提交补丁里，不能把它覆盖回旧值。
        for (const key of Object.keys(patch)) {
          if (!(key in pendingPatchRef.current)) {
            next[key] = (instance as unknown as Record<string, unknown>)[key]
          }
        }
        return next as unknown as GameInstance
      })
      // memoryMode 不在 form 里：保存失败且用户没有再次修改模式时，同步回滚本地状态。
      if (instance && !('memoryMode' in pendingPatchRef.current)) {
        setMemoryMode(instance.memoryMode === 'custom' ? 'custom' : 'auto')
      }
    } finally {
      if (currentIdRef.current === requestId && sequence === saveSeqRef.current) {
        setSaving(false)
      }
    }
  }, [id, instance, notify])

  const queuePatch = useCallback((patch: InstancePatch) => {
    if (Object.keys(patch).length === 0) return
    pendingPatchRef.current = { ...pendingPatchRef.current, ...patch }
    if (saveTimerRef.current) clearTimeout(saveTimerRef.current)
    saveTimerRef.current = setTimeout(() => { void flushPatch() }, 800)
  }, [flushPatch])

  const handleToggleGroup = useCallback(async (groupId: string) => {
    if (!id || !instance) return
    const cur = instance.customGroupIds ?? []
    const next = cur.includes(groupId) ? cur.filter(g => g !== groupId) : [...cur, groupId]
    try {
      const updated = await updateInstance(id, { customGroupIds: next })
      setInstance(updated)
      cacheSet(`api-instance-${id}`, updated)
    } catch (e) {
      // 分组变更写失败时本地未改动，用户点击看起来毫无反应；给出原因。
      notify(e instanceof ApiError ? e.displayMessage : String(e), 'error')
    }
  }, [id, instance, notify])

  useEffect(() => () => { if (saveTimerRef.current) clearTimeout(saveTimerRef.current) }, [])

// 保存备注
  const saveRemark = useCallback(async () => {
    if (!id || !instance) return
    const trimmed = remarkValue.trim()
    if (trimmed === (instance.remark || '')) {
      setEditingRemark(false)
      return
    }
    try {
      const updated = await updateInstance(id, { remark: trimmed || null })
      setInstance(updated)
      cacheSet(`api-instance-${id}`, updated)
      setEditingRemark(false)
      if (trimmed) {
        notify(t('instanceDetail.overview.remarkSaved'), 'success')
      }
    } catch (e) {
      notify(t('instanceDetail.overview.remarkSaveFailed') + ': ' + (e instanceof ApiError ? e.displayMessage : String(e)), 'error')
    }
  }, [id, instance, remarkValue, notify, t])

  /** 把指定字段恢复为进入页面时的值，并且只提交这些字段。 */
  const handleResetSection = useCallback(async (fields: (keyof GameInstance)[]) => {
    const ok = await confirm(t('instanceDetail.settingsTab.resetConfirm'), t('instanceDetail.settingsTab.resetSection'))
    const initial = initialFormRef.current
    if (!ok || !initial) return
    setForm((f) => {
      if (!f) return f
      const next = { ...f } as unknown as Record<string, unknown>
      const source = initial as unknown as Record<string, unknown>
      for (const k of fields) next[k as string] = source[k as string]
      // 图标的来源是 icon + iconData 两个字段，重置 icon 时图片也必须一起回到初始值。
      if (fields.includes('icon')) {
        next.icon = source.icon
        next.iconData = source.iconData
      }
      return next as unknown as GameInstance
    })
    if (fields.includes('memoryMode')) {
      autoMemorySeqRef.current += 1
      setMemoryMode(initial.memoryMode === 'custom' ? 'custom' : 'auto')
    }
    // 只把被重置的字段提交给后端；其它设置（例如 JVM 参数）完全不参与本次请求。
    const patch: InstancePatch = {}
    const source = initial as unknown as Record<string, unknown>
    for (const field of fields) {
      const p = toInstancePatch(field as string, source[field as string])
      if (p) Object.assign(patch, p)
    }
    // 图标章节重置回进入页面时的来源：只重置 icon 会留下本次上传的自定义图片。
    if (fields.includes('icon')) {
      iconPickSeqRef.current += 1
      Object.assign(patch, { icon: initial.icon ?? null, iconData: initial.iconData ?? null })
    }
    queuePatch(patch)
    notify(t('instanceDetail.settingsTab.resetDone'), 'success')
  }, [confirm, notify, t, queuePatch])

  const ResetButton = ({ fields }: { fields: (keyof GameInstance)[] }) => (
    <button
      type="button"
      onClick={() => handleResetSection(fields)}
      className="flex h-7 items-center gap-1 rounded-md px-2 text-xs text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
    >
      <RotateCcw className="h-3 w-3" />
      {t('instanceDetail.settingsTab.resetSection')}
    </button>
  )

  const handleLaunch = useCallback(async () => {
    if (!id) return
    if (needsAccount && !selectedAccountUuid) {
      const ok = await resolveAccountCheck()
      if (!ok) return
    }
    try {
      await ctxLaunchInstance(id, instance?.name || id, { path: instance?.javaPath, gameVersion: instance?.gameVersion, gameDir: instance?.gameDir }, selectedAccountUuid ? { accountUuid: selectedAccountUuid } : undefined)
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e)
      const code = e instanceof ApiError ? e.code : ''
      if (msg.includes('TOKEN_EXPIRED') || msg.includes('invalid_grant') || msg.includes('AADSTS70008') || code.includes('TOKEN_EXPIRED')) {
        setShowMicrosoftReauth(true)
        return
      }
      if (code.includes('NETWORK_ERROR')) {
        showLaunchError(t('instanceDetail.launch.launchFailed'), t('errors.networkError'))
        return
      }
      showLaunchError(t('instanceDetail.launch.launchFailed'), e instanceof Error ? e.message : String(e))
    }
  }, [id, instance?.name, needsAccount, resolveAccountCheck, ctxLaunchInstance, selectedAccountUuid, t])

  const handleTestGame = useCallback(async () => {
    if (!id) return
    // 纯浏览器 dev：window.open 非同步会丢失手势被弹窗拦截，故在点击内先同步打开。
    const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
    let win: Window | null = null
    if (!isTauri) {
      win = window.open(logWindowUrl(id), '_blank')
    }
    if (needsAccount && !selectedAccountUuid) {
      const ok = await resolveAccountCheck()
      if (!ok) { win?.close(); return }
    }
    try {
      await ctxLaunchInstance(id, instance?.name || id, { path: instance?.javaPath, gameVersion: instance?.gameVersion, gameDir: instance?.gameDir }, selectedAccountUuid ? { accountUuid: selectedAccountUuid } : undefined)
      // 启动成功后在 Tauri 下另开原生独立日志窗口（IPC，不受弹窗/手势限制）。
      if (isTauri) {
        await openLogWindow(id)
      }
    } catch (e) {
      win?.close()
      const msg = e instanceof Error ? e.message : String(e)
      const code = e instanceof ApiError ? e.code : ''
      if (msg.includes('TOKEN_EXPIRED') || msg.includes('invalid_grant') || msg.includes('AADSTS70008') || code.includes('TOKEN_EXPIRED')) {
        setShowMicrosoftReauth(true)
        return
      }
      if (code.includes('NETWORK_ERROR')) {
        showLaunchError(t('instanceDetail.launch.launchFailed'), t('errors.networkError'))
        return
      }
      showLaunchError(t('instanceDetail.launch.launchFailed'), e instanceof Error ? e.message : String(e))
    }
  }, [id, instance?.name, instance?.javaPath, instance?.gameVersion, instance?.gameDir, needsAccount, resolveAccountCheck, ctxLaunchInstance, selectedAccountUuid, t])

  const handleQuickLaunch = useCallback(async (options: { joinServer?: string; joinWorld?: string }) => {
    if (!id) return
    if (needsAccount) {
      const ok = await resolveAccountCheck()
      if (!ok) return
    }
    const running = runningInstances.some(r => r.instanceId === id)
    if (running) {
      const ok = await confirm(t('instanceDetail.launch.instanceRunningConfirm'), t('instanceDetail.launch.instanceRunningTitle'))
      if (!ok) return
    }
    try {
      await ctxLaunchInstance(id, instance?.name || id, { path: instance?.javaPath, gameVersion: instance?.gameVersion, gameDir: instance?.gameDir }, options)
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e)
      const code = e instanceof ApiError ? e.code : ''
      if (msg.includes('TOKEN_EXPIRED') || msg.includes('invalid_grant') || msg.includes('AADSTS70008') || code.includes('TOKEN_EXPIRED')) {
        setShowMicrosoftReauth(true)
        return
      }
      if (code.includes('NETWORK_ERROR')) {
        showLaunchError(t('instanceDetail.launch.launchFailed'), t('errors.networkError'))
        return
      }
      showLaunchError(t('instanceDetail.launch.launchFailed'), e instanceof Error ? e.message : String(e))
    }
  }, [id, instance?.name, instance?.javaPath, instance?.gameVersion, instance?.gameDir, needsAccount, resolveAccountCheck, ctxLaunchInstance, runningInstances, confirm, showLaunchError, t])

  const handleRepairResources = useCallback(async () => {
    if (!id) return
    setRepairing(true)
    setRepairProgress(0)
    try {
      await repairResources(id)
      const poll = setInterval(async () => {
        try {
          const progress = await getInstallProgress(id)
          if (progress.status === 'completed') {
            setRepairProgress(100)
            clearInterval(poll)
            setRepairing(false)
          } else if (progress.status === 'failed') {
            clearInterval(poll)
            setRepairing(false)
          } else {
            setRepairProgress(Math.round(progress.progress))
          }
        } catch {
          clearInterval(poll)
          setRepairing(false)
        }
      }, 1000)
    } catch (e) {
      // 补全启动失败此前被完全吞掉（用户只看到按钮弹回）。如实提示。
      setRepairing(false)
      notify(
        t('instanceDetail.settingsTab.repairFailed', {
          error: e instanceof ApiError ? e.displayMessage : String(e),
        }),
        'error',
      )
    }
  }, [id, notify, t])

  const handleVerifyResources = useCallback(async () => {
    if (!id) return
    setVerifying(true)
    try {
      const result = await verifyResources(id)
      if (result.complete) {
        notify(t('instanceDetail.settingsTab.integrityOk'), 'success')
      } else if (result.missingFiles.length > 0) {
        notify(t('instanceDetail.settingsTab.missingFiles', { count: result.missingFiles.length }), 'warning')
        await handleRepairResources()
      }
    } catch (e) {
      // 校验失败必须说失败：此前这里 catch 后仍提示「资源完整」，用户会以为
      // 文件没问题（issue #138 的实际危害）。给出真实错误，不再假绿。
      notify(
        t('instanceDetail.settingsTab.verifyFailed', {
          error: e instanceof ApiError ? e.displayMessage : String(e),
        }),
        'error',
      )
    } finally {
      setVerifying(false)
    }
  }, [id, notify, t, handleRepairResources])

  const confirmDelete = useCallback(async () => {
    if (!id || !instance) return
    setDeleteConfirmOpen(false)
    try {
      await deleteInstance(id)
      cacheInvalidate('api-')
      navigate('/instances')
    } catch (e) {
      // 删不掉时页面不会跳转，用户停在原处且不知道原因。
      notify(e instanceof ApiError ? e.displayMessage : String(e), 'error')
    }
  }, [id, instance, navigate, notify])

  const handleDelete = useCallback(() => {
    setDeleteConfirmOpen(true)
  }, [])

  const toggleDefault = useCallback(async () => {
    if (!id) return
    try {
      if (isDefault) {
        await clearDefaultInstance(id)
        setIsDefault(false)
      } else {
        await setDefaultInstance(id)
        setIsDefault(true)
      }
    } catch (e) {
      // isDefault 只在成功后更新，所以界面不会说谎；但点击无任何反馈，
      // 用户无法区分「没点上」还是「失败了」。
      notify(e instanceof ApiError ? e.displayMessage : String(e), 'error')
    }
  }, [id, isDefault, notify])

  const update = useCallback((field: string, value: unknown) => {
    setForm((f) => {
      if (!f) return f
      return { ...f, [field]: value }
    })
    // 字段级补丁：只提交本次修改，避免把表单里其它（可能尚未保存的）值一起写回。
    const patch = toInstancePatch(field, value)
    if (patch) queuePatch(patch)
  }, [queuePatch])

  /** 自定义图标：先缩到 128px PNG 再上传，避免把原图（可能几 MB）塞进 instances.json。 */
  const handleIconFile = useCallback(async (file: File | undefined) => {
    if (!file) return
    if (file.size > 2 * 1024 * 1024) {
      notify(t('instanceDetail.settingsTab.iconTooLarge'), 'error')
      return
    }
    const seq = ++iconPickSeqRef.current
    try {
      const bitmap = await createImageBitmap(file)
      // 等比中心裁剪成正方形：直接拉伸会把矩形图标压变形。
      const side = Math.min(bitmap.width, bitmap.height)
      const canvas = document.createElement('canvas')
      canvas.width = 128
      canvas.height = 128
      const ctx = canvas.getContext('2d')
      if (!ctx) throw new Error('canvas 2d context unavailable')
      ctx.drawImage(bitmap, (bitmap.width - side) / 2, (bitmap.height - side) / 2, side, side, 0, 0, 128, 128)
      bitmap.close()
      if (seq !== iconPickSeqRef.current) return
      update('iconData', canvas.toDataURL('image/png'))
      update('icon', null)
    } catch (e) {
      notify(e instanceof Error ? e.message : String(e), 'error')
    }
  }, [notify, t, update])

  /** 自动内存：后端按实际模组数与系统内存推荐，切到 auto 并写入推荐值。 */
  const handleAutoMemory = useCallback(async () => {
    if (!id) return
    const requestId = id
    const sequence = ++autoMemorySeqRef.current
    setMemoryMode('auto')
    update('memoryMode', 'auto')
    try {
      const rec = await getMemoryRecommendation(requestId)
      // 已切到别的实例或用户已改为 custom：推荐值不能覆盖当前页面。
      if (currentIdRef.current !== requestId || sequence !== autoMemorySeqRef.current) return
      // 本响应即最新推荐，作废其它在途请求，避免旧上限覆盖新上限。
      memPlanSeqRef.current += 1
      setMemPlan(rec)
      update('maxMemory', rec.recommendedMb)
    } catch (e) {
      // 推荐接口失败仍保留 auto：启动前后端会再算一次，避免设置页卡在旧值。
      notify(e instanceof ApiError ? e.displayMessage : String(e), 'error')
    }
  }, [id, update, notify])

  if (loading) {
    return (
      <div className="flex h-full items-center justify-center p-8">
        <div className="flex items-center gap-2 text-sm text-muted-foreground">
          <RotateCw className="h-4 w-4 animate-spin" />{t('instanceDetail.launch.loadingInstance')}
        </div>
      </div>
    )
  }

  if (!instance || !form) {
    return (
      <div className="p-8">
        <Button variant="ghost" onClick={() => navigate('/instances')} className="gap-2">
          <ArrowLeft className="h-4 w-4" />{t('instanceDetail.launch.backToList')}
        </Button>
        <p className="mt-4 text-sm text-muted-foreground text-center">{t('instanceDetail.launch.instanceNotFound')}</p>
      </div>
    )
  }

  // 推荐接口失败时 memPlan 为 null：保留已保存的 GC 值，不能静默显示成「自动」；
  // 拿到推荐后，不再被当前 Java 版本支持的值退回「自动」（否则下拉没有匹配项）。
  const gcOptions: GcOption[] = memPlan
    ? memPlan.supportedGcs
    : form.gc && form.gc !== 'auto' ? ['auto', form.gc] : ['auto']
  const gcValue = gcOptions.includes(form.gc ?? 'auto') ? (form.gc ?? 'auto') : 'auto'
  const memoryMaxMb = Math.max(memorySliderMax(sysInfo?.memory ?? 16384), form.maxMemory)
  const androidRendererChoices = Array.from(new Set([
    ...(form.androidRenderer ? [form.androidRenderer] : []),
    ...(androidRenderers.length > 0 ? androidRenderers : ['ng-gl4es']),
  ]))
  const androidScaleOptions = Array.from(new Set([
    ...(form.androidResolutionScale != null ? [form.androidResolutionScale] : []),
    100, 75, 50, 25,
  ])).sort((a, b) => b - a)
  const androidFrameRateOptions = Array.from(new Set([
    ...(form.androidMaxFrameRate != null ? [form.androidMaxFrameRate] : []),
    0, 30, 60, 90, 120, 144, 240,
  ])).sort((a, b) => a - b)

  return (
    <PageShell className="flex h-screen flex-col space-y-6 overflow-hidden p-8">
      <div className="flex shrink-0 items-center gap-3">
        <Button variant="ghost" size="icon" onClick={() => navigate('/instances')}>
          <ArrowLeft className="h-4 w-4" />
        </Button>
        <InstanceIcon icon={instance.icon} iconData={instance.iconData} loader={instance.loader} className="h-10 w-10 shrink-0 rounded-lg" imgClassName="rounded-lg" />
        <div className="flex-1">
          <h1 className="text-2xl font-semibold tracking-tight">{instance.name}</h1>
          <p className="text-xs text-muted-foreground">
            {instance.gameVersion}
            {instance.loader && ` · ${instance.loader} ${instance.loaderVersion || ''}`}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Tooltip content={t('instanceDetail.overview.refresh')}>
            <Button variant="outline" size="icon" onClick={refreshDetail}>
              <RotateCw className={cn('h-4 w-4', loading && 'animate-spin')} />
            </Button>
          </Tooltip>
          {/* #1 启动：主按钮 + 下拉（次级启动入口收纳在菜单里，避免一排同级按钮） */}
          <div className="flex items-center">
            <Button onClick={handleLaunch} className="gap-2 rounded-r-none">
              <Play className="h-3.5 w-3.5" />{t('instanceDetail.overview.launch')}
            </Button>
            <Popover
              align="end"
              contentClassName="min-w-[200px]"
              trigger={
                <button
                  type="button"
                  aria-label={t('instanceDetail.overview.launchOptions')}
                  className="flex h-9 w-8 items-center justify-center rounded-r-md border-l border-primary-foreground/25 bg-primary text-primary-foreground transition-colors hover:bg-primary/90"
                >
                  <ChevronDown className="h-3.5 w-3.5" />
                </button>
              }
            >
              <div className="flex flex-col">
                <button
                  type="button"
                  onClick={() => { void handleTestGame() }}
                  className="flex w-full items-center gap-2 rounded-md px-3 py-2 text-left text-sm text-popover-foreground transition-colors hover:bg-accent"
                >
                  <SquareTerminal className="h-3.5 w-3.5" />{t('instanceDetail.overview.testGame')}
                </button>
                <button
                  type="button"
                  onClick={() => { setTab('settings') }}
                  className="flex w-full items-center gap-2 rounded-md px-3 py-2 text-left text-sm text-popover-foreground transition-colors hover:bg-accent"
                >
                  <Settings className="h-3.5 w-3.5" />{t('instanceDetail.overview.instanceSettings')}
                </button>
              </div>
            </Popover>
          </div>
          {/* 次级启动入口已收纳进上方下拉菜单（「测试游戏」= handleTestGame），
              此处不再并列重复同一操作 */}
          <Tooltip content={isDefault ? t('instanceDetail.overview.unpin') : t('instanceDetail.overview.pin')}>
            <Button variant="outline" size="icon" onClick={toggleDefault}>
              <Star className={cn('h-4 w-4', isDefault && 'text-yellow-400')} />
            </Button>
          </Tooltip>
          <Button variant="outline" size="icon" onClick={() => openFolder(gameDir).catch((e) => { logError('instance.openFolder', e, { path: gameDir }); notify(t('dialogs.common.openFailed'), 'error') })}>
            <FolderOpen className="h-4 w-4" />
          </Button>
        </div>
      </div>

      <div className="flex-1 min-h-0 flex gap-4">
        <div className="flex w-44 shrink-0 flex-col">
          <Tabs
            tabs={TABS.map(tab => ({ id: tab.id, label: t(`instanceDetail.tabs.${tab.id}`), icon: <tab.icon className="h-4 w-4" />, group: t(`instanceDetail.tabGroups.${tab.group}`) }))}
            activeTab={tab}
            onChange={(id) => setTab(id as typeof tab)}
            orientation="vertical"
          />
        </div>

        <div className="flex-1 min-w-0 overflow-y-auto scroll-fade-mask relative pb-8" style={{ transform: 'translateZ(0)' }}>
          <TabContent direction="vertical" activeTab={tab} tabId="overview">
            <div className="space-y-4">
              <SettingSection title={t('instances.basicInfo')} icon={<Info className="h-4 w-4" />}>
                <div className="grid grid-cols-2 gap-4 p-4 text-sm">
                  <div>
                    <p className="text-xs text-muted-foreground">{t('instanceDetail.overview.gameVersion')}</p>
                    <p className="font-medium">{instance.gameVersion}</p>
                  </div>
                  <div>
                    <p className="text-xs text-muted-foreground">{t('instanceDetail.overview.loader')}</p>
                    {instance.loader ? (
                      <span className={cn('inline-flex items-center rounded border px-2 py-0.5 text-xs font-medium mt-0.5', LOADER_COLORS[instance.loader.toLowerCase()] ?? 'bg-muted text-muted-foreground border-border')}>
                        {instance.loader} {instance.loaderVersion}
                      </span>
                    ) : <p className="font-medium text-muted-foreground">{t('instanceDetail.overview.pureVanilla')}</p>}
                  </div>
                  <div>
                    <p className="text-xs text-muted-foreground">{t('instanceDetail.overview.lastPlayed')}</p>
                    <p className="font-medium">{formatDate(instance.lastPlayed, t, lang)}</p>
                  </div>
                  <div>
                    <p className="text-xs text-muted-foreground">{t('instanceDetail.overview.totalPlayTime')}</p>
                    <p className="font-medium">{formatPlayTime(instance.playTime, t)}</p>
                  </div>
                </div>
              </SettingSection>

              {/* 备注区域 */}
              <SettingSection title={t('instanceDetail.overview.remark')} icon={<Pen className="h-4 w-4" />}>
                <div className="flex items-center justify-between gap-3 px-4 py-3">
                  <div className="min-w-0 flex-1">
                    {editingRemark ? (
                      <Input
                        value={remarkValue}
                        onChange={(e) => setRemarkValue(e.target.value)}
                        onBlur={() => saveRemark()}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') saveRemark()
                          if (e.key === 'Escape') { setEditingRemark(false); setRemarkValue(instance.remark || '') }
                        }}
                        className="h-8 text-sm"
                        autoFocus
                      />
                    ) : (
                      <p
                        className="text-sm font-medium cursor-pointer transition-colors hover:text-muted-foreground"
                        onClick={() => { setEditingRemark(true); setRemarkValue(instance.remark || '') }}
                      >
                        {instance.remark || <span className="italic text-muted-foreground">{t('instanceDetail.overview.remarkPlaceholder')}</span>}
                      </p>
                    )}
                  </div>
                  {!editingRemark && (
                    <Tooltip content={t('instanceDetail.overview.editRemark')}>
                      <button
                        onClick={() => { setEditingRemark(true); setRemarkValue(instance.remark || '') }}
                        className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
                      >
                        <Pen className="h-3.5 w-3.5" />
                      </button>
                    </Tooltip>
                  )}
                </div>
              </SettingSection>

              {instance.modpackName && (
                <SettingSection title={t('instanceDetail.overview.modpackInfo')} icon={<Package className="h-4 w-4" />}>
                  <div className="space-y-3 p-4">
                    <div className="grid grid-cols-2 gap-4 text-sm">
                      <div>
                        <p className="text-xs text-muted-foreground">{t('instanceDetail.overview.modpackName')}</p>
                        <p className="font-medium">{instance.modpackName}</p>
                      </div>
                      {instance.modpackVersion && (
                        <div>
                          <p className="text-xs text-muted-foreground">{t('instanceDetail.overview.version')}</p>
                          <p className="font-medium">{instance.modpackVersion}</p>
                        </div>
                      )}
                      {instance.modpackAuthor && (
                        <div>
                          <p className="text-xs text-muted-foreground">{t('instanceDetail.overview.author')}</p>
                          <p className="font-medium">{instance.modpackAuthor}</p>
                        </div>
                      )}
                    </div>
                    {instance.modpackSummary && (
                      <div className="pt-1">
                        <p className="mb-1 text-xs text-muted-foreground">{t('instanceDetail.overview.summary')}</p>
                        <div className="prose prose-sm max-w-none text-sm text-muted-foreground" dangerouslySetInnerHTML={{ __html: instance.modpackSummary }} />
                      </div>
                    )}
                    {/* 检查更新（issue #118）：仅资源中心在线安装 + 版本隔离的实例可更新。
                        不可更新时禁用并说明原因，而不是隐藏——隐藏会让用户以为功能不存在。 */}
                    <div className="flex flex-wrap items-center gap-2 pt-1">
                      {modpackUpdateDisabledReason ? (
                        // 不可更新：禁用按钮并把原因作为提示（Tooltip 无 disabled 属性，
                        // 故按有无原因二选一渲染）。
                        <Tooltip content={modpackUpdateDisabledReason}>
                          <Button size="sm" variant="outline" className="gap-2" disabled>
                            <RotateCw className="h-3.5 w-3.5" />
                            {t('instanceDetail.overview.checkModpackUpdate')}
                          </Button>
                        </Tooltip>
                      ) : (
                        <Button
                          size="sm"
                          variant="outline"
                          className="gap-2"
                          onClick={() => setModpackUpdateOpen(true)}
                        >
                          <RotateCw className="h-3.5 w-3.5" />
                          {t('instanceDetail.overview.checkModpackUpdate')}
                        </Button>
                      )}
                    </div>
                  </div>
                </SettingSection>
              )}

              <SettingSection title={t('instanceDetail.overview.quickActions')} icon={<Play className="h-4 w-4" />}>
                <div className="flex flex-wrap items-center gap-2 p-4">
                  <Select
                    value={selectedAccountUuid ?? ''}
                    onChange={(v) => setSelectedAccountUuid(v || null)}
                    placeholder={t('instanceDetail.overview.defaultAccount')}
                    className="min-w-[120px]"
                  >
                    <SelectOption value="">{t('instanceDetail.overview.defaultAccount')}</SelectOption>
                    {accounts.map((a) => (
                      <SelectOption key={a.uuid} value={a.uuid}>{a.name}</SelectOption>
                    ))}
                  </Select>
                  <Button size="sm" onClick={handleLaunch} className="gap-2">
                    <Play className="h-3.5 w-3.5" />{t('instanceDetail.overview.launchGame')}
                  </Button>
                  <Button size="sm" variant="outline" onClick={() => setTab('settings')} className="gap-2">
                    <Settings className="h-3.5 w-3.5" />{t('instanceDetail.overview.instanceSettings')}
                  </Button>
                  <Button size="sm" variant="outline" onClick={handleVerifyResources} disabled={verifying || repairing} className="gap-2">
                    <RotateCw className={cn('h-3.5 w-3.5', verifying && 'animate-spin')} />{t('instanceDetail.overview.verifyIntegrity')}
                  </Button>
                  {repairing && (
                    <span className="self-center text-xs text-muted-foreground">{t('instanceDetail.overview.repairing', { progress: repairProgress })}</span>
                  )}
                  <Button size="sm" variant="outline" className="gap-2" onClick={() => openFolder(gameDir).catch((e) => { logError('instance.openFolder', e, { path: gameDir }); notify(t('dialogs.common.openFailed'), 'error') })}>
                    <FolderOpen className="h-3.5 w-3.5" />{t('instanceDetail.overview.openGameDir')}
                  </Button>
                  <Button size="sm" variant="outline" className="gap-2" onClick={() => setExportOpen(true)}>
                    <FileOutput className="h-3.5 w-3.5" />{t('instanceDetail.overview.exportModpack')}
                  </Button>
                  <Button size="sm" variant="outline" className="gap-2 text-destructive hover:text-destructive" onClick={handleDelete}>
                    <Trash2 className="h-3.5 w-3.5" />{t('instanceDetail.overview.deleteInstance')}
                  </Button>
                </div>
              </SettingSection>

              <SettingSection title={t('instances.groups')} icon={<Layers className="h-4 w-4" />}>
                <div className="space-y-3 p-4">
                  {groups.length === 0 ? (
                    <p className="text-xs text-muted-foreground">{t('instances.noGroups')}</p>
                  ) : (
                    <div className="flex flex-wrap gap-2">
                      {groups.map((g) => {
                        const active = (instance?.customGroupIds ?? []).includes(g.id)
                        return (
                          <button
                            key={g.id}
                            type="button"
                            onClick={() => handleToggleGroup(g.id)}
                            className={cn('inline-flex items-center gap-1.5 rounded-full border px-3 py-1.5 text-sm transition-colors', active ? 'border-primary text-primary' : 'border-border text-muted-foreground hover:border-muted-foreground/40')}
                          >
                            <span className="h-2 w-2 rounded-full" style={{ backgroundColor: g.color }} />
                            {g.name}
                            {active && <Check className="h-3 w-3" />}
                          </button>
                        )
                      })}
                    </div>
                  )}
                  <p className="text-xs text-muted-foreground">{t('instances.groupsHint')}</p>
                </div>
              </SettingSection>
            </div>
          </TabContent>

          {tab === 'settings' && (
            <div className="space-y-4">
              <SettingSection title={t('instanceDetail.settingsTab.instanceName')} icon={<Settings className="h-4 w-4" />} action={<ResetButton fields={['name', 'icon', 'javaPath']} />}>
                <SettingRow label={t('instanceDetail.settingsTab.instanceName')} control={<Input value={form.name} onChange={(e) => update('name', e.target.value)} />} />
                <SettingRow label={t('instanceDetail.settingsTab.instanceIcon')} control={
                  <div>
                    <div className="grid grid-cols-8 gap-2">
                      <Tooltip content={t('instanceDetail.settingsTab.defaultIcon')}>
                        <button
                          type="button"
                          onClick={() => {
                            iconPickSeqRef.current += 1
                            update('icon', null)
                          }}
                          className={cn(
                            'flex items-center justify-center rounded-lg border p-1 transition-colors hover:border-muted-foreground/30',
                            form.icon == null ? 'border-primary bg-primary/10' : 'border-transparent'
                          )}
                        >
                          <InstanceIcon icon={null} iconData={form.iconData} loader={form.loader} className="h-8 w-8" />
                        </button>
                      </Tooltip>
                      {ICON_NAMES.map((name) => (
                        <button
                          key={name}
                          type="button"
                          onClick={() => {
                            iconPickSeqRef.current += 1
                            update('icon', name)
                          }}
                          className={cn(
                            'flex items-center justify-center rounded-lg border p-1 transition-colors hover:border-muted-foreground/30',
                            form.icon === name ? 'border-primary bg-primary/10' : 'border-transparent'
                          )}
                        >
                          <InstanceIcon icon={name} className="h-8 w-8" />
                        </button>
                      ))}
                      <Tooltip content={t('instanceDetail.settingsTab.customIcon')}>
                        <button
                          type="button"
                          onClick={() => iconFileRef.current?.click()}
                          className="flex items-center justify-center rounded-lg border border-dashed border-border p-1 text-muted-foreground transition-colors hover:border-muted-foreground/30 hover:text-foreground"
                        >
                          <ImagePlus className="h-8 w-8 p-1" />
                        </button>
                      </Tooltip>
                    </div>
                    <input
                      ref={iconFileRef}
                      type="file"
                      accept="image/png,image/jpeg,image/webp,image/gif"
                      className="hidden"
                      onChange={(e) => {
                        const file = e.target.files?.[0]
                        e.target.value = ''
                        void handleIconFile(file)
                      }}
                    />
                  </div>
                } />
                <SettingRow label={t('instanceDetail.settingsTab.gameVersion')} control={<Input value={form.gameVersion} disabled className="text-muted-foreground" />} />
                <SettingRow label={t('instanceDetail.settingsTab.javaRuntime')} control={
                  <Select value={form.javaPath ?? ''} onChange={(v) => update('javaPath', v || null)}>
                    <SelectOption value="">{t('instanceDetail.settingsTab.autoSelect')}</SelectOption>
                    {javaRuntimes.filter((j) => j.state === 'Valid').map((j, i) => (
                      <SelectOption key={i} value={j.path}>{j.name} - {j.version} ({j.arch})</SelectOption>
                    ))}
                  </Select>
                } />
              </SettingSection>

              <SettingSection title={t('instanceDetail.settingsTab.integrity')} icon={<ShieldCheck className="h-4 w-4" />} action={<ResetButton fields={['versionIsolation', 'skipIntegrityCheck']} />}>
                <SettingRow label={t('instanceDetail.settingsTab.checkIntegrity')} control={
                  <div className="flex items-center gap-2">
                    <Button size="sm" variant="outline" onClick={handleVerifyResources} disabled={verifying || repairing}>
                      <RotateCw className={cn('h-4 w-4', verifying && 'animate-spin')} />
                      {t('instanceDetail.settingsTab.checkIntegrity')}
                    </Button>
                    {repairing && (
                      <span className="text-sm text-muted-foreground">{t('instanceDetail.settingsTab.repairing', { progress: repairProgress })}</span>
                    )}
                  </div>
                } />
                <SettingRow label={t('instanceDetail.settingsTab.versionIsolation')} description={t('instanceDetail.settingsTab.isolationDesc')} control={
                  <Select
                    value={form.versionIsolation == null ? 'global' : form.versionIsolation ? 'on' : 'off'}
                    onChange={(v) => update('versionIsolation', v === 'global' ? null : v === 'on')}
                  >
                    <SelectOption value="global">{t('instanceDetail.settingsTab.followGlobal')}</SelectOption>
                    <SelectOption value="on">{t('instanceDetail.settingsTab.on')}</SelectOption>
                    <SelectOption value="off">{t('instanceDetail.settingsTab.off')}</SelectOption>
                  </Select>
                } />
                <SettingRow label={t('instanceDetail.settingsTab.skipIntegrity')} description={t('instanceDetail.settingsTab.skipIntegrityDesc')} control={<Switch checked={form.skipIntegrityCheck === true} onCheckedChange={(c) => update('skipIntegrityCheck', c === true)} />} />
              </SettingSection>

              <SettingSection title={t('instanceDetail.settingsTab.memoryAllocation')} icon={<MemoryStick className="h-4 w-4" />} action={<ResetButton fields={['maxMemory', 'memoryMode', 'memoryExpertMode', 'gc']} />}>
                <div className="space-y-3 px-4 py-3">
                  <div className="flex items-center gap-2">
                    <button onClick={() => { void handleAutoMemory() }} className={cn('inline-flex items-center gap-1.5 h-9 rounded-lg border px-3.5 text-sm transition-colors', memoryMode === 'auto' ? 'border-primary bg-primary/10 font-medium text-primary' : 'border-border hover:border-muted-foreground/30')}>
                      <Bot className="h-3.5 w-3.5" />{t('instanceDetail.settingsTab.auto')}
                    </button>
                    <button onClick={() => {
                      autoMemorySeqRef.current += 1
                      setMemoryMode('custom')
                      update('memoryMode', 'custom')
                    }} className={cn('inline-flex items-center gap-1.5 h-9 rounded-lg border px-3.5 text-sm transition-colors', memoryMode === 'custom' ? 'border-primary bg-primary/10 font-medium text-primary' : 'border-border hover:border-muted-foreground/30')}>
                      <SlidersHorizontal className="h-3.5 w-3.5" />{t('instanceDetail.settingsTab.custom')}
                    </button>
                  </div>

                  <div className="flex items-center gap-3 py-1">
                    <input
                      type="range"
                      min={MEMORY_MIN_MB}
                      max={memoryMaxMb}
                      step={MEMORY_STEP_MB}
                      value={form.maxMemory}
                      disabled={memoryMode === 'auto'}
                      onChange={(e) => update('maxMemory', parseInt(e.target.value))}
                      className={cn('flex-1', memoryMode === 'auto' && 'pointer-events-none opacity-60')}
                    />
                    <span className="w-28 shrink-0 text-right text-sm tabular-nums text-muted-foreground">
                      {form.maxMemory >= 1024 ? `${(form.maxMemory / 1024).toFixed(1)} GiB` : `${form.maxMemory} MiB`}
                    </span>
                  </div>

                  {sysInfo && (() => {
                    const totalMb = sysInfo.memory
                    const availMb = sysInfo.availableMemory
                    const usedMb = Math.max(0, totalMb - availMb)
                    const gameMb = Math.min(form.maxMemory, totalMb)
                    const usedPct = (usedMb / totalMb) * 100
                    const gamePct = Math.min((gameMb / totalMb) * 100, Math.max(0, 100 - usedPct))
                    return (
                      <div className="space-y-1">
                        <div className="flex h-2 overflow-hidden rounded-full bg-muted">
                          <div className="rounded-l-full bg-primary/30 transition-all" style={{ width: `${usedPct}%` }} />
                          <div className="bg-primary transition-all" style={{ width: `${gamePct}%` }} />
                        </div>
                        <div className="flex justify-between text-[11px] text-muted-foreground">
                          <span>{t('instanceDetail.settingsTab.totalMem', { size: (totalMb / 1024).toFixed(1) })}</span>
                          <span>{t('instanceDetail.settingsTab.usedMem', { size: (usedMb / 1024).toFixed(1) })}</span>
                          <span>{t('instanceDetail.settingsTab.gameAlloc', { size: (gameMb / 1024).toFixed(1) })}</span>
                          <span>{t('instanceDetail.settingsTab.remainingMem', { size: (Math.max(0, availMb - form.maxMemory) / 1024).toFixed(1) })}</span>
                        </div>
                      </div>
                    )
                  })()}

                  <div className="flex items-center justify-between gap-3 border-t border-border/60 pt-3">
                    <div className="min-w-0">
                      <div className="text-sm">{t('instanceDetail.settingsTab.memoryExpert')}</div>
                      <div className="text-xs text-muted-foreground">{t('instanceDetail.settingsTab.memoryExpertDesc')}</div>
                    </div>
                    <Switch checked={form.memoryExpertMode === true} onCheckedChange={(c) => update('memoryExpertMode', c === true)} />
                  </div>

                  <div className="flex items-center justify-between gap-3">
                    <div className="min-w-0">
                      <div className="text-sm">{t('instanceDetail.settingsTab.gc')}</div>
                      <div className="text-xs text-muted-foreground">{t('instanceDetail.settingsTab.gcDesc')}</div>
                    </div>
                    <Select
                      value={gcValue}
                      onChange={(v) => update('gc', v)}
                      disabled={/-XX:\+Use\w*GC/.test(form.jvmArgs ?? '')}
                    >
                      {gcOptions.map((gc) => (
                        <SelectOption key={gc} value={gc}>
                          {gc === 'auto' ? t('instanceDetail.settingsTab.auto') : GC_LABELS[gc as Exclude<GcOption, 'auto'>]}
                        </SelectOption>
                      ))}
                    </Select>
                  </div>
                  {/-XX:\+Use\w*GC/.test(form.jvmArgs ?? '') && (
                    <p className="text-xs text-muted-foreground">{t('instanceDetail.settingsTab.gcJvmArgsHint')}</p>
                  )}
                </div>
              </SettingSection>

              <SettingSection title={t('instanceDetail.settingsTab.startup')} icon={<Monitor className="h-4 w-4" />} action={<ResetButton fields={['gameWindowMode', 'gameWindowWidth', 'gameWindowHeight', 'processPriority']} />}>
                <SettingRow
                  label={t('instanceDetail.settingsTab.gameWindow')}
                  description={t('instanceDetail.settingsTab.gameWindowDesc')}
                  control={
                    <Select
                      value={form.gameWindowMode ?? 'global'}
                      onChange={(v) => {
                        if (v !== 'custom') {
                          update('gameWindowMode', v === 'global' ? null : v)
                          return
                        }
                        // 切到自定义时补默认宽高，否则后端会因缺尺寸清掉 custom。
                        const settings = getSettings()
                        update('gameWindowWidth', form.gameWindowWidth ?? settings.gameWindowWidth ?? 1280)
                        update('gameWindowHeight', form.gameWindowHeight ?? settings.gameWindowHeight ?? 720)
                        update('gameWindowMode', 'custom')
                      }}
                    >
                      <SelectOption value="global">{t('instanceDetail.settingsTab.followGlobal')}</SelectOption>
                      <SelectOption value="default">{t('instanceDetail.settingsTab.gameWindowDefault')}</SelectOption>
                      <SelectOption value="small">{t('instanceDetail.settingsTab.gameWindowSmall')}</SelectOption>
                      <SelectOption value="medium">{t('instanceDetail.settingsTab.gameWindowMedium')}</SelectOption>
                      <SelectOption value="large">{t('instanceDetail.settingsTab.gameWindowLarge')}</SelectOption>
                      <SelectOption value="fullscreen">{t('instanceDetail.settingsTab.gameWindowFullscreen')}</SelectOption>
                      <SelectOption value="custom">{t('instanceDetail.settingsTab.gameWindowCustom')}</SelectOption>
                    </Select>
                  }
                />
                {form.gameWindowMode === 'custom' && (
                  <SettingRow
                    label={t('instanceDetail.settingsTab.gameWindowWidth')}
                    control={
                      <Input
                        type="number"
                        min={1}
                        value={form.gameWindowWidth ?? ''}
                        onChange={(e) => update('gameWindowWidth', parseInt(e.target.value, 10) || null)}
                        className="w-32"
                      />
                    }
                  />
                )}
                {form.gameWindowMode === 'custom' && (
                  <SettingRow
                    label={t('instanceDetail.settingsTab.gameWindowHeight')}
                    control={
                      <Input
                        type="number"
                        min={1}
                        value={form.gameWindowHeight ?? ''}
                        onChange={(e) => update('gameWindowHeight', parseInt(e.target.value, 10) || null)}
                        className="w-32"
                      />
                    }
                  />
                )}
                {gameSettings.backendSelect && (
                  <SettingRow
                    label={gameSettings.backendLabel}
                    description={gameSettings.backend?.description}
                    control={gameSettings.backendSelect}
                  />
                )}
                <SettingRow
                  label={t('instanceDetail.settingsTab.processPriority')}
                  description={t('instanceDetail.settingsTab.processPriorityDesc')}
                  control={
                    <Select
                      value={form.processPriority ?? 'global'}
                      onChange={(v) => update('processPriority', v === 'global' ? null : v)}
                    >
                      <SelectOption value="global">{t('instanceDetail.settingsTab.followGlobal')}</SelectOption>
                      <SelectOption value="below_normal">{t('settings.launcher.priorityBelowNormal')}</SelectOption>
                      <SelectOption value="normal">{t('settings.launcher.priorityNormal')}</SelectOption>
                      {isWindows && <SelectOption value="above_normal">{t('settings.launcher.priorityAboveNormal')}</SelectOption>}
                      {isWindows && <SelectOption value="high">{t('settings.launcher.priorityHigh')}</SelectOption>}
                    </Select>
                  }
                />
              </SettingSection>

              {isAndroid && (
                <SettingSection title={t('settings.androidRenderer.title')} icon={<Zap className="h-4 w-4" />} action={<ResetButton fields={['androidRenderer', 'androidResolutionScale', 'androidMaxFrameRate']} />}>
                  <SettingRow
                    label={t('settings.androidRenderer.renderer')}
                    description={t('settings.androidRenderer.rendererDesc')}
                    control={
                      <Select
                        value={form.androidRenderer ?? 'global'}
                        onChange={(v) => update('androidRenderer', v === 'global' ? null : v)}
                      >
                        <SelectOption value="global">{t('instanceDetail.settingsTab.followGlobal')}</SelectOption>
                        {androidRendererChoices.map((id) => (
                          <SelectOption key={id} value={id}>{rendererLabel(id)}</SelectOption>
                        ))}
                      </Select>
                    }
                  />
                  <SettingRow
                    label={t('settings.androidRenderer.resolutionScale')}
                    description={t('settings.androidRenderer.resolutionScaleDesc')}
                    control={
                      <Select
                        value={form.androidResolutionScale == null ? 'global' : String(form.androidResolutionScale)}
                        onChange={(v) => update('androidResolutionScale', v === 'global' ? null : Number(v))}
                      >
                        <SelectOption value="global">{t('instanceDetail.settingsTab.followGlobal')}</SelectOption>
                        {androidScaleOptions.map((v) => (
                          <SelectOption key={v} value={String(v)}>{v}%</SelectOption>
                        ))}
                      </Select>
                    }
                  />
                  <SettingRow
                    label={t('settings.androidRenderer.maxFrameRate')}
                    description={t('settings.androidRenderer.maxFrameRateDesc')}
                    control={
                      <Select
                        value={form.androidMaxFrameRate == null ? 'global' : String(form.androidMaxFrameRate)}
                        onChange={(v) => update('androidMaxFrameRate', v === 'global' ? null : Number(v))}
                      >
                        <SelectOption value="global">{t('instanceDetail.settingsTab.followGlobal')}</SelectOption>
                        {androidFrameRateOptions.map((v) => (
                          <SelectOption key={v} value={String(v)}>
                            {v === 0 ? t('settings.androidRenderer.unlimited') : `${v} FPS`}
                          </SelectOption>
                        ))}
                      </Select>
                    }
                  />
                </SettingSection>
              )}

              <SettingSection title={t('instanceDetail.settingsTab.jvmArgs')} icon={<SquareTerminal className="h-4 w-4" />} action={<ResetButton fields={['jvmArgs', 'accountUuid', 'accountName', 'accessToken']} />}>
                <div className="px-4 py-3">
                  <div className="mb-2 flex items-start gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 p-2.5 text-xs text-amber-600 dark:text-amber-400">
                    <TriangleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                    <span>{t('instanceDetail.settingsTab.jvmArgsWarning')}</span>
                  </div>
                  <textarea
                    value={form.jvmArgs ?? ''}
                    onChange={(e) => update('jvmArgs', e.target.value)}
                    placeholder="-Xmx2G -XX:+UseG1GC"
                    rows={4}
                    className="w-full rounded-md border border-input bg-background px-3 py-2 text-sm shadow-sm focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring resize-y font-mono"
                  />
                </div>
                <SettingRow label={t('instanceDetail.settingsTab.linkedAccount')} control={
                  <Select value={form.accountUuid ?? ''} onChange={(v) => {
                    const acc = accounts.find((a) => a.uuid === v)
                    update('accountUuid', v || null)
                    update('accountName', acc?.name || null)
                    update('accessToken', acc?.accessToken || null)
                  }}>
                    <SelectOption value="">{t('instanceDetail.settingsTab.unlinked')}</SelectOption>
                    {accounts.map((a) => (
                      <SelectOption key={a.uuid} value={a.uuid}>{a.name}</SelectOption>
                    ))}
                  </Select>
                } />
                {saving && (
                  <div className="flex justify-end px-4 pb-3">
                    <span className="text-xs text-muted-foreground">{t('instanceDetail.settingsTab.saving')}</span>
                  </div>
                )}
              </SettingSection>
            </div>
          )}

          <TabContent direction="vertical" activeTab={tab} tabId="saves"><SavesTab instanceId={id!} gameDir={gameDir} gameVersion={instance.gameVersion} refreshKey={savesRefresh} onRefresh={() => setSavesRefresh(k => k + 1)} onQuickJoinWorld={(name) => handleQuickLaunch({ joinWorld: name })} running={runningInstances.some(r => r.instanceId === id)} /></TabContent>
          <TabContent direction="vertical" activeTab={tab} tabId="screenshots"><ScreenshotsTab instanceId={id!} gameDir={gameDir} refreshKey={screenshotsRefresh} onRefresh={() => setScreenshotsRefresh(k => k + 1)} /></TabContent>
          <TabContent direction="vertical" activeTab={tab} tabId="mods"><ModsTab instanceId={id!} gameVersion={instance.gameVersion} loader={instance.loader || undefined} gameDir={gameDir} refreshKey={modsRefresh} onRefresh={() => { cacheInvalidate(`api-instance-${id}-mods`); setModsRefresh(k => k + 1) }} /></TabContent>
          <TabContent direction="vertical" activeTab={tab} tabId="resourcepacks"><ResourcePacksTab instanceId={id!} gameDir={gameDir} gameVersion={instance.gameVersion} loader={instance.loader ?? undefined} refreshKey={resourcePacksRefresh} onRefresh={() => { cacheInvalidate(`api-instance-${id}-resourcepacks`); setResourcePacksRefresh(k => k + 1) }} /></TabContent>
          <TabContent direction="vertical" activeTab={tab} tabId="shaderpacks"><ShadersTab instanceId={id!} gameDir={gameDir} gameVersion={instance.gameVersion} loader={instance.loader ?? undefined} refreshKey={shadersRefresh} onRefresh={() => { cacheInvalidate(`api-instance-${id}-shaders`); setShadersRefresh(k => k + 1) }} /></TabContent>
          <TabContent direction="vertical" activeTab={tab} tabId="datapacks"><DataPacksTab instanceId={id!} gameDir={gameDir} gameVersion={instance.gameVersion} loader={instance.loader ?? undefined} refreshKey={dataPacksRefresh} onRefresh={() => { cacheInvalidate(`api-instance-${id}-datapacks`); setDataPacksRefresh(k => k + 1) }} /></TabContent>
          <TabContent direction="vertical" activeTab={tab} tabId="schematics"><SchematicsTab instanceId={id!} gameDir={gameDir} refreshKey={schematicsRefresh} onRefresh={() => { cacheInvalidate(`api-instance-${id}-schematics`); setSchematicsRefresh(k => k + 1) }} /></TabContent>
          <TabContent direction="vertical" activeTab={tab} tabId="servers"><ServersTab instanceId={id!} refreshKey={serversRefresh} onRefresh={() => setServersRefresh(k => k + 1)} onQuickJoinServer={(ip) => handleQuickLaunch({ joinServer: ip })} /></TabContent>
          <TabContent direction="vertical" activeTab={tab} tabId="gamesettings"><GameSettingsTab gameSettings={gameSettings} /></TabContent>
        </div>
      </div>
      <AccountSelectDialog
        open={showSelectAccount}
        onClose={handleCancelSelect}
        onSelect={handleSelectAccount}
      />
      <NoAccountDialog
        open={showNoAccount}
        onClose={handleCancelNoAccount}
        onAddAccount={handleAddAccount}
        onGoToAccounts={handleGoToAccounts}
      />
      <MicrosoftReauthDialog
        open={showMicrosoftReauth}
        onClose={() => setShowMicrosoftReauth(false)}
        expiredAccountUuid={selectedAccountUuid}
      />
      <ConfirmDialog open={deleteConfirmOpen} title={t('instanceDetail.overview.deleteInstance')} message={t('instanceDetail.launch.deleteInstanceConfirm', { name: instance?.name ?? '' })} onConfirm={confirmDelete} onCancel={() => setDeleteConfirmOpen(false)} />
      <ExportModpackDialog
        open={exportOpen}
        onClose={() => setExportOpen(false)}
        instance={instance}
      />
      {modpackUpdateOpen && id && (
        <ModpackUpdateDialog
          open={modpackUpdateOpen}
          onClose={() => setModpackUpdateOpen(false)}
          instanceId={id}
          instanceName={instance?.name ?? ''}
          onDone={handleModpackUpdateDone}
        />
      )}
    </PageShell>
  )
}
