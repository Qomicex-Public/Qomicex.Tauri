// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState, useCallback, useRef, useMemo, type ReactNode } from 'react'
import { useNavigate } from 'react-router-dom'
import gsap from 'gsap'

import { Box, Bug, Calendar, Check, ChevronDown, Download, FileInput, Folder, FolderOpen, FolderPlus, Ghost, Hammer, Layers, Pen, Pencil, Play, Plus, RotateCw, Search, Settings, Star, Tag, TriangleAlert, Wrench } from 'lucide-react'
import { Grip as GripData, List as ListData, RotateCw as RotateCwData, Trash2 as Trash2Data } from 'lucide'
import { MorphIcon } from 'morphicons/react'
import { MorphActionIcon } from '../components/MorphActionIcon.tsx'
import { PageHeader } from '../components/PageHeader.tsx'
import { PageShell } from '../components/PageShell.tsx'
import { ComplianceNotice } from '../components/ComplianceNotice.tsx'
import { invoke } from '@tauri-apps/api/core'
import { useI18n } from '../i18n/index.tsx'

import { Button } from '../components/ui'
import { Input } from '../components/ui'
import { Label } from '../components/ui'
import { Card, CardContent } from '../components/ui'
import { Dialog, DialogHeader, DialogTitle, DialogBody, DialogFooter } from '../components/ui'
import { Tooltip } from '../components/ui'
import { ContextMenu } from '../components/ContextMenu.tsx'
import type { ContextMenuItem } from '../components/ContextMenu.tsx'
import { useMessageBox } from '../components/ui'
import { scanVersions, getRemoteVersions, getLoaderVersions, getLoaderAddons } from '../api/versions.ts'
import type { ScanResult } from '../api/versions.ts'
import { createInstance, startInstall, syncScan, repairInstance, setDefaultInstance, clearDefaultInstance, updateInstance, deleteInstance, getInstanceGroups, createInstanceGroup, updateInstanceGroup, deleteInstanceGroup } from '../api/instance.ts'
import type { InstanceGroup } from '../api/instance.ts'
import { addTask, updateTask, getTasks } from '../stores/downloadStore.ts'
import { Select, SelectOption, SelectDivider } from '../components/ui'
import { Tabs } from '../components/ui'
import { Skeleton } from '../components/ui'
import type { ScannedVersion, RemoteVersionInfo, CreateInstanceRequest, LoaderVersionInfo, LoaderAddonInfo, DownloadTask, GameInstance } from '../types/index.ts'
import { getSettings, saveSettings as apiSaveSettings, loadSettings as apiLoadSettings, onSettingsChange, openFolder, ensureDir } from '../api/settings.ts'
import { getSystemInfo } from '../api/system.ts'
import { hasPublicStorageAccess, requestPublicStorageAccess } from '../api/storage.ts'
import { InstanceIcon, getDefaultIcon } from '../components/InstanceIcon.tsx'
import { InstanceIconPicker, readInstanceIconFile } from '../components/InstanceIconPicker.tsx'
import { MicrosoftReauthDialog } from '../components/MicrosoftReauthDialog.tsx'
import { ApiError } from '../api/client.ts'
import { deleteAccount } from '../api/account.ts'
import { loadAccounts } from '../stores/accountsStore.ts'
import { AccountSelectDialog } from '../components/AccountSelectDialog.tsx'
import { NoAccountDialog } from '../components/NoAccountDialog.tsx'
import { useRequireDefaultAccount } from '../hooks/useRequireDefaultAccount.ts'
import { useDelayedFlag } from '../hooks/useDelayedFlag.ts'
import { useHideOnScroll } from '../hooks/useHideOnScroll.ts'
import { ContentTransition } from '../components/ContentTransition.tsx'
import { useFavoritesStore } from '../stores/favoritesStore.ts'
import { scheduleFavoriteInstall } from '../stores/pendingFavoriteInstallStore.ts'
import { useAnimatedList, useExpandAnimation } from '../hooks/useGsapAnimations.ts'
import ImportDialog from '../components/ImportDialog.tsx'
import { cacheInvalidate } from '../lib/simple-cache.ts'
import { loadInstances, useInstancesStore } from '../stores/instancesStore.ts'
import { logError, logWarn } from '../lib/frontendLog.ts'
import { logWindowUrl, openLogWindow } from '../lib/gameLogWindow.ts'
import { useRunningActions } from '../contexts/RunningContext.tsx'
import { useRunningInstances } from '../stores/runningStore.ts'
import { useInputModality } from '../lib/inputModality.ts'

interface ManagedDir {
  path: string
  name: string
  /** 不可删除的固定目录；路径跟随系统解析，名称取 i18n。 */
  fixed?: 'official' | 'private' | 'public'
}

/** 路径比较键：统一分隔符、去尾斜杠；Windows 盘符路径不区分大小写。 */
function pathKey(path: string): string {
  const normalized = path.replace(/\\/g, '/').replace(/\/+$/, '')
  return /^[a-zA-Z]:/.test(normalized) ? normalized.toLowerCase() : normalized
}

/** 列表键：固定项按角色区分，避免两个固定角色恰好指向同一路径时 key 重复。 */
function dirKey(d: ManagedDir): string {
  return d.fixed ? `fixed:${d.fixed}` : d.path
}

interface FixedDirPreset {
  path: string
  fixed: 'official' | 'private' | 'public'
}

/**
 * 把系统固定目录并入已保存列表：路径跟随系统更新、与普通目录去重、
 * 缺失时按预设顺序插到最前面。旧版本留下的 `fixed: 'launcher'` 及当前
 * 平台不存在的固定角色一并清掉（Android 旧 `official` 迁移为 `private`）。
 */
function mergeFixedDirs(dirs: ManagedDir[], presets: FixedDirPreset[]): ManagedDir[] {
  let changed = false
  const allowed = new Set(presets.map((p) => p.fixed))
  const presetKeys = new Set(presets.map((p) => pathKey(p.path)))
  const next = dirs.filter((d) => {
    const fixed = d.fixed as string | undefined
    if (fixed === 'launcher' || (d.fixed && !allowed.has(d.fixed))) {
      changed = true
      return false
    }
    if (!d.fixed && presetKeys.has(pathKey(d.path))) {
      changed = true
      return false
    }
    return true
  })
  presets.forEach((preset, index) => {
    const idx = next.findIndex((d) => d.fixed === preset.fixed)
    if (idx >= 0) {
      if (next[idx].path !== preset.path) {
        next[idx] = { ...next[idx], path: preset.path }
        changed = true
      }
    } else {
      next.splice(Math.min(index, next.length), 0, { path: preset.path, name: '', fixed: preset.fixed })
      changed = true
    }
  })
  return changed ? next : dirs
}

const LOADER_NAMES = ['Forge', 'Fabric', 'NeoForge', 'Quilt', 'LegacyFabric', 'LiteLoader', 'Cleanroom', 'Babric']

const LOADER_COLORS: Record<string, string> = {
  Forge: 'text-orange-500 bg-orange-500/10 border-orange-500/25',
  Fabric: 'text-cyan-400 bg-cyan-400/10 border-cyan-400/25',
  LegacyFabric: 'text-cyan-400 bg-cyan-400/10 border-cyan-400/25',
  NeoForge: 'text-green-500 bg-green-500/10 border-green-500/25',
  Quilt: 'text-purple-400 bg-purple-400/10 border-purple-400/25',
  OptiFine: 'text-yellow-500 bg-yellow-500/10 border-yellow-500/25',
  LiteLoader: 'text-sky-400 bg-sky-400/10 border-sky-400/25',
  Cleanroom: 'text-yellow-400 bg-yellow-500/10 border-yellow-400/25',
  Babric: 'text-amber-400 bg-amber-400/10 border-amber-400/25',
  Vanilla: 'text-muted-foreground bg-muted border-border',
}

/** 自定义分组配色（模块级常量：保证引用稳定，弹窗内表单状态不会被父级重渲染重置） */
const GROUP_COLORS = ['#22d3ee', '#22c55e', '#f59e0b', '#ef4444', '#a855f7', '#3b82f6', '#ec4899', '#84cc16']

const TYPE_LABEL: Record<string, string> = { release: 'instances.type.release', snapshot: 'instances.type.snapshot', old_beta: 'instances.type.old_beta', old_alpha: 'instances.type.old_alpha', april_fools: 'instances.type.april_fools' }
const TYPE_ORDER: Record<string, number> = { release: 0, snapshot: 1, april_fools: 1.5, old_beta: 2, old_alpha: 3 }
const REMOTE_VERSION_CATEGORIES = [
  { key: 'all' },
  { key: 'release' },
  { key: 'snapshot' },
  { key: 'april_fools' },
  { key: 'old_beta' },
  { key: 'old_alpha' },
]

const REMOTE_SORT_OPTIONS = [
  { key: 'recommended' },
  { key: 'newest' },
  { key: 'oldest' },
  { key: 'name-asc' },
  { key: 'name-desc' },
]

function cn(...classes: (string | boolean | undefined | null)[]): string { return classes.filter(Boolean).join(' ') }

/** 实例匹配与显示键 = 版本目录名（name 是版本 JSON 的 id，可与之不同；缺失时回退 name）。 */
function matchKeyOf(v: ScannedVersion): string {
  return v.dirName ?? v.name
}

/** 列表去重 / React key 用的**唯一**键。
 *
 *  `dirName` 存在时它就是身份键；缺失时**不能**回退成 `name`：两个不同目录的版本
 *  JSON `id` 相同时会塌成一张卡片，被隐藏目录的实例/设置从列表上无法访问
 *  （issue #244 评审）。此时用序号保证每条各自成键，不隐藏任何版本。 */
function listKeyOf(v: ScannedVersion, index: number): string {
  // dirName 是实例身份键（issue #244）。缺失时不能用 index 兜底：
  // 增删会让 key 抖动，列表差分误判为整组替换、入场动画整段重播。
  if (v.dirName) return v.dirName
  const loader = firstRealLoader(v)
  const stable = `${v.name}\u0000${v.gameVersion}\u0000${loader.type ?? ''}\u0000${loader.version ?? ''}`
  // 两个目录的 JSON id / 版本 / 加载器完全相同时，上面的组合会撞键并被去重丢掉一个；
  // 末尾保留序号只是为了兜底唯一性，缺 dirName 的扫描结果本身很少见。
  return `${stable || '\u0000missing-dirname'}\u0000${index}`
}

/** 取扫描版本里第一个真实加载器（过滤 Vanilla/Unknown——原版实例 loader 应保持空） */
function firstRealLoader(v: ScannedVersion): { type?: string; version?: string } {
  const l = v.loaders?.find((x) => x.type && x.type !== 'Vanilla' && x.type !== 'Unknown')
  return { type: l?.type, version: l?.version }
}

function autoInstanceName(gameVersion: string, loader: string, loaderVersion: string): string {
  let name = gameVersion
  if (loader) {
    name += `-${loader}`
    if (loaderVersion) {
      name += `-${loaderVersion}`
    }
  }
  return name
}

/** 实例管理页视图模式（localStorage，键名规范同 qomicex:mods-view-mode）：网格 / 列表 */
const INSTANCE_VIEW_KEY = 'qomicex:instances-view-mode'
const REMOTE_VIEW_KEY = 'qomicex:remote-versions-view-mode'

function loadViewMode(key: string): 'grid' | 'list' {
  try { return localStorage.getItem(key) === 'list' ? 'list' : 'grid' } catch { return 'grid' }
}
function saveViewMode(key: string, mode: 'grid' | 'list') {
  try { localStorage.setItem(key, mode) } catch { /* 忽略隐私模式写入失败 */ }
}

function loadDirs(): ManagedDir[] {
  try { return JSON.parse(localStorage.getItem('qomicex-directories') || '[]') } catch { return [] }
}
function saveDirs(dirs: ManagedDir[]) {
  try { localStorage.setItem('qomicex-directories', JSON.stringify(dirs)) } catch { /* 配额满时保留内存状态 */ }
}

function loadSettings() {
  return getSettings()
}
function saveSettings(s: Record<string, unknown>) {
  apiSaveSettings({ ...getSettings(), ...s })
}

function formatDate(dateStr: string): string {
  try {
    const d = new Date(dateStr)
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
  } catch { return dateStr }
}

function dirName(path: string): string {
  if (!path) return ''
  return path.replace(/\\/g, '/').split('/').filter(Boolean).pop() || path
}

function truncateMiddle(text: string, maxLen: number): string {
  if (text.length <= maxLen) return text
  const keep = Math.max(0, maxLen - 3)
  const head = Math.ceil(keep / 2)
  return text.slice(0, head) + '…' + text.slice(text.length - (keep - head))
}

type PageStep = 'list' | 'select-version' | 'configure'

function RemoteFilterDetails({ collapsed, children }: { collapsed: boolean; children: ReactNode }) {
  const ref = useExpandAnimation(!collapsed)
  useEffect(() => {
    const el = ref.current
    if (!el) return
    el.inert = collapsed
    if (collapsed && document.activeElement instanceof HTMLElement && el.contains(document.activeElement)) {
      document.activeElement.blur()
    }
  }, [collapsed, ref])
  return <div ref={ref} data-testid="version-filter-details">{children}</div>
}

export default function Instances() {
  const navigate = useNavigate()
  const { t, lang } = useI18n()
  const { alert: msgAlert, prompt: msgPrompt, confirm: msgConfirm, notify } = useMessageBox()
  const { launchInstance: ctxLaunchInstance } = useRunningActions()
  const runningInstances = useRunningInstances()
  const { needsAccount, resolve: resolveAccountCheck, showNoAccount, showSelectAccount, handleAddAccount, handleGoToAccounts, handleCancelNoAccount, handleCancelSelect, handleSelectAccount } = useRequireDefaultAccount()

  const [scannedLocal, setScannedLocal] = useState<ScannedVersion[]>([])
  const [remoteVersions, setRemoteVersions] = useState<RemoteVersionInfo[]>([])
  const [loading, setLoading] = useState(true)
  const [scanning, setScanning] = useState(false)
  /** 最近一次扫描失败：列表上方显示错误行 + 重试，不再静默回落到空态。 */
  const [scanError, setScanError] = useState(false)
  /** 远程版本清单拉取失败（只影响「新建实例」的版本选择）。 */
  const [remoteError, setRemoteError] = useState(false)
  const [search, setSearch] = useState('')
  const backedInstances = useInstancesStore((s) => s.instances)
  const defaultInstanceId = useInstancesStore((s) => s.defaultInstance?.id ?? null)
  const replaceInstances = useInstancesStore((s) => s.replace)
  const [settingsVersion, setSettingsVersion] = useState<ScannedVersion | null>(null)
  const [settingsTab, setSettingsTab] = useState<'basic' | 'repair'>('basic')
  const [repairAdded, setRepairAdded] = useState(false)
  const [showMicrosoftReauth, setShowMicrosoftReauth] = useState(false)
  const [importOpen, setImportOpen] = useState(false)
  const [instanceRefreshKey, setInstanceRefreshKey] = useState(0)

  const [managedDirs, setManagedDirs] = useState<ManagedDir[]>(() => loadDirs())
  const [removingDir, setRemovingDir] = useState<string | null>(null)
  const [currentDir, setCurrentDir] = useState(() => loadSettings().gameDir || '')
  /** 扫描落地前用它比对目录：被切走的目录结果必须丢弃，而同一目录的旧结果仍然有效。 */
  const currentDirRef = useRef(currentDir)
  currentDirRef.current = currentDir
  const [dirPopover, setDirPopover] = useState(false)

  // 固定目录：官方启动器目录（后端按平台解析）。挂载与页内刷新时重新拉取；
  // 失败保留现有列表，下次刷新再试。
  const managedDirsRef = useRef(managedDirs)
  managedDirsRef.current = managedDirs
  useEffect(() => {
    let cancelled = false
    getSystemInfo()
      .then((info) => {
        if (cancelled) return
        const presets: FixedDirPreset[] = []
        if (info.privateGameDir) {
          presets.push({ fixed: 'private', path: info.privateGameDir.replace(/[\\/]+$/, '') })
          if (info.publicGameDir) {
            presets.push({ fixed: 'public', path: info.publicGameDir.replace(/[\\/]+$/, '') })
          }
        } else {
          const official = (info.officialGameDir || '').replace(/[\\/]+$/, '')
          if (official) presets.push({ fixed: 'official', path: official })
        }
        const prev = managedDirsRef.current
        const next = mergeFixedDirs(prev, presets)
        if (next !== prev) {
          setManagedDirs(next)
          saveDirs(next)
        }
      })
      .catch(() => { /* 保留现有列表 */ })
    return () => { cancelled = true }
  }, [instanceRefreshKey])

  /** 固定目录的名称取 i18n，普通目录用保存的名称。 */
  const dirLabel = useCallback((d: ManagedDir) => {
    if (d.fixed === 'private') return t('instances.privateDir')
    if (d.fixed === 'public') return t('instances.publicDir')
    if (d.fixed === 'official') return t('instances.officialDir')
    return d.name || dirName(d.path)
  }, [t])

  const pendingPublicDirRef = useRef<string | null>(null)
  const dirSwitchSeqRef = useRef(0)
  const lastSelectedDirRef = useRef(currentDir)
  useEffect(() => {
    return onSettingsChange((s) => {
      if (!s.gameDir || s.gameDir === currentDirRef.current || s.gameDir === lastSelectedDirRef.current) return
      pendingPublicDirRef.current = null
      dirSwitchSeqRef.current += 1
      lastSelectedDirRef.current = s.gameDir
      setCurrentDir(s.gameDir)
    })
  }, [])
  const [dirManager, setDirManager] = useState(false)
  const popoverRef = useRef<HTMLDivElement>(null)
  const dirPopoverRef = useRef<HTMLDivElement>(null)
  const selectVersionRef = useRef<HTMLDivElement>(null)
  const configureRef = useRef<HTMLDivElement>(null)
  const iconPickSeqRef = useRef(0)
  const [editingPath, setEditingPath] = useState<string | null>(null)
  const [editName, setEditName] = useState('')

  const [step, setStep] = useState<PageStep>('list')
  const [versionSearch, setVersionSearch] = useState('')
  const [remoteCategory, setRemoteCategory] = useState('all')
  const [remoteSort, setRemoteSort] = useState('recommended')
  const [remoteViewMode, setRemoteViewMode] = useState<'grid' | 'list'>(() => loadViewMode(REMOTE_VIEW_KEY))
  const [viewMode, setViewMode] = useState<'grid' | 'list'>(() => loadViewMode(INSTANCE_VIEW_KEY))
  const touchMode = useInputModality() === 'touch'
  const [revealedCard, setRevealedCard] = useState<string | null>(null)
  useEffect(() => {
    if (!touchMode || !revealedCard) return
    const handler = (event: PointerEvent) => {
      const target = event.target as Element | null
      const key = target?.closest('[data-card-key]')?.getAttribute('data-card-key')
      if (key !== revealedCard) setRevealedCard(null)
    }
    document.addEventListener('pointerdown', handler, true)
    return () => document.removeEventListener('pointerdown', handler, true)
  }, [touchMode, revealedCard])
  useEffect(() => {
    if (!touchMode) setRevealedCard(null)
  }, [touchMode])
  // 视图模式切换时同步持久化，页面导航/刷新/重进页面后保持用户选择。
  const changeViewMode = useCallback((mode: 'grid' | 'list') => {
    setViewMode(mode)
    saveViewMode(INSTANCE_VIEW_KEY, mode)
  }, [])
  const changeRemoteViewMode = useCallback((mode: 'grid' | 'list') => {
    setRemoteViewMode(mode)
    saveViewMode(REMOTE_VIEW_KEY, mode)
  }, [])
  const [filterType, setFilterType] = useState('all')
  const [groups, setGroups] = useState<InstanceGroup[]>([])
  const [groupFilter, setGroupFilter] = useState<string | null>(null)
  const [groupsDirty, setGroupsDirty] = useState(0)
  const groupCounts = useMemo(() => {
    const counts: Record<string, number> = {}
    for (const i of backedInstances) {
      if (i.gameDir !== currentDir) continue
      for (const gid of i.customGroupIds ?? []) counts[gid] = (counts[gid] ?? 0) + 1
    }
    return counts
  }, [backedInstances, currentDir])
  const [manageGroupsOpen, setManageGroupsOpen] = useState(false)
  const [assignGroupVersion, setAssignGroupVersion] = useState<ScannedVersion | null>(null)
  const [form, setForm] = useState({ name: '', gameVersion: '', loader: '', loaderVersion: '', icon: null as string | null, iconData: null as string | null })
  const [selectedAddons, setSelectedAddons] = useState<string[]>([])
  const [loaderVersions, setLoaderVersions] = useState<LoaderVersionInfo[]>([])
  const [loadingVersions, setLoadingVersions] = useState(false)
  const [loaderAddons, setLoaderAddons] = useState<LoaderAddonInfo[]>([])
  const [loadingAddons, setLoadingAddons] = useState(false)
  const [creating, setCreating] = useState(false)
  /** 新建实例时同时安装的收藏夹 id（issue #223）；空串 = 不安装。 */
  const [favoriteFolderId, setFavoriteFolderId] = useState('')

  /** 扫描世代：只有最新一次扫描的响应可以落地（同目录的旧响应也不能覆盖新结果）。 */
  const scanGenRef = useRef(0)

  const doScan = useCallback(async function scan(dir: string): Promise<void> {
    if (!dir) { setScannedLocal([]); return }
    const gen = ++scanGenRef.current
    setScanning(true)
    setScanError(false)
    // 结果只在「仍是最新一次扫描 + 目录仍是当前目录」时落地：
    // - 世代挡住同目录的旧响应（刷新后旧扫描晚到不能覆盖新结果）；
    // - 目录挡住切走后旧目录的列表覆盖新目录。
    const stale = () => gen !== scanGenRef.current || dir !== currentDirRef.current

    // 第一段（fast）：后端命中扫描缓存的版本直接复用，未命中的先走 JSON 链。73 个实例
    // 通常在 100ms 量级返回，列表立刻可交互 —— 不用等所有 jar 解完。
    // 注意：fast 段的结果**不写盘**。JSON 链的 gameVersion 是"猜测值"（可能只是
    // 目录名），而 syncScan / 后端自动修复都会把它持久化；full 段一旦超时/失败，
    // 猜测值就会永久留在 instances.json 里污染 Java 选择与联机实例匹配。
    let refine: boolean
    let versions: ScanResult
    try {
      versions = await scanVersions(dir, 'fast')
      // 插件若整体接管 scanVersions 时拿不到 scanMeta → 不再发 full（由插件自己负责）。
      refine = versions.scanMeta?.refineRequired === true
    } catch (e) {
      // 失败时保留上一份列表，只补一条可见错误（首屏没有上一份时就是空态 + 重试）。
      logError('instances.scan.fast', e, { dir })
      if (!stale()) {
        setScanError(true)
        setScanning(false)
      }
      return
    }
    if (stale()) {
      // 期间切了目录或有更新的扫描：这份结果作废。新目录/新扫描由 effect 负责落地，
      // 这里不再补扫（重复请求会与它抢后端，结果也可能乱序覆盖）。
      logWarn('instances.scan.dropped', 'scan result discarded', {
        dir,
        currentDir: currentDirRef.current,
      })
      return
    }
    setScannedLocal(versions)
    setScanning(false)

    // 第二段（full）：只按需触发 —— 有版本目录还没算过 jar 级探测（首次扫描、刚装好的
    // 实例）时补算并写缓存。跑完再同步一次，把 gameVersion/loader 校正成 jar 级的值。
    if (refine) {
      try {
        const full = await scanVersions(dir, 'full')
        if (stale()) return
        setScannedLocal(full)
        const instances = await syncScan(dir, full)
        if (!stale()) replaceInstances(instances)
      } catch (e) {
        // fast 段列表已经显示，但校正失败必须让用户知道（否则 gameVersion 会停在猜测值）。
        logError('instances.scan.full', e, { dir })
        if (!stale()) setScanError(true)
      }
      return
    }

    // 没有待校正的条目 → fast 段拿到的就是已验证（缓存命中）的值，可以安全落盘。
    try {
      const instances = await syncScan(dir, versions)
      if (!stale()) replaceInstances(instances)
    } catch (e) {
      logError('instances.sync.fast', e, { dir })
      if (!stale()) setScanError(true)
    }
  }, [replaceInstances])

  /** 刷新按钮语义 = 重新扫描当前目录：只刷 store 不会重新出列表，扫描结果还可能被丢掉。 */
  const refreshInstances = useCallback(() => {
    void useInstancesStore.getState().refresh()
    cacheInvalidate('api-instance-')
    setInstanceRefreshKey(k => k + 1)
    if (currentDirRef.current) void doScan(currentDirRef.current)
  }, [doScan])

  /** 远程版本清单：独立加载，失败可重试（只服务「新建实例」的版本选择）。 */
  const remoteReqRef = useRef(0)
  const loadRemoteVersions = useCallback(() => {
    // 刷新会重新发起加载：旧请求晚到不能覆盖新结果，也不能把成功结果盖成错误行。
    const req = ++remoteReqRef.current
    setRemoteError(false)
    getRemoteVersions()
      .then((list) => {
        if (req === remoteReqRef.current) setRemoteVersions(list)
      })
      .catch((e) => {
        logError('instances.remote', e, {})
        if (req === remoteReqRef.current) setRemoteError(true)
      })
  }, [])

  useEffect(() => {
    async function init() {
      setLoading(true)
      // 远程清单与本地初始化并行发起：本地请求慢/挂住时不该拖住版本选择。
      loadRemoteVersions()
      try {
        const [, settings] = await Promise.all([loadInstances(), apiLoadSettings()])
        if (settings.gameDir) setCurrentDir(settings.gameDir)
      } catch (e) { logError('instances.init', e) } finally { setLoading(false) }
    }
    init()
  }, [instanceRefreshKey, loadRemoteVersions])

  useEffect(() => {
    getInstanceGroups().then(setGroups).catch(() => {})
  }, [groupsDirty])

  useEffect(() => { if (currentDir) doScan(currentDir) }, [currentDir, doScan])

  useEffect(() => {
    function handleClick(e: MouseEvent) {
      if (popoverRef.current && !popoverRef.current.contains(e.target as Node)) setDirPopover(false)
    }
    document.addEventListener('mousedown', handleClick)
    return () => document.removeEventListener('mousedown', handleClick)
  }, [])

  useEffect(() => {
    if (!form.loader || !form.gameVersion) { setLoaderVersions([]); return }
    let cancelled = false
    setLoadingVersions(true)
    getLoaderVersions(form.gameVersion, form.loader, lang)
      .then((versions) => { if (!cancelled) setLoaderVersions(versions) })
      .catch(() => { if (!cancelled) setLoaderVersions([]) })
      .finally(() => { if (!cancelled) setLoadingVersions(false) })
    return () => { cancelled = true }
  }, [form.loader, form.gameVersion])

  useEffect(() => {
    if (!form.loader) { setLoaderAddons([]); return }
    let cancelled = false
    setLoadingAddons(true)
    getLoaderAddons(form.loader, form.gameVersion)
      .then((addons) => { if (!cancelled) setLoaderAddons(addons) })
      .catch(() => { if (!cancelled) setLoaderAddons([]) })
      .finally(() => { if (!cancelled) setLoadingAddons(false) })
    return () => { cancelled = true }
  }, [form.loader, form.gameVersion])

  useEffect(() => {
    setForm((prev) => {
      let v = prev.loaderVersion
      if (prev.loader && !v && loaderVersions.length > 0) {
        v = loaderVersions[0].version
      }
      return { ...prev, name: autoInstanceName(prev.gameVersion, prev.loader, v) }
    })
  }, [form.gameVersion, form.loader, form.loaderVersion, loaderVersions])

  // 收藏夹候选（issue #223）：进入配置步骤时才拉，避免每次进页面都请求。
  const favFolders = useFavoritesStore((s) => s.folders)
  const favItems = useFavoritesStore((s) => s.favorites)
  const loadFavs = useFavoritesStore((s) => s.load)
  const loadFavFolders = useFavoritesStore((s) => s.loadFolders)
  useEffect(() => {
    if (step !== 'configure') return
    void loadFavs()
    void loadFavFolders()
  }, [step, loadFavs, loadFavFolders])

  /** 收藏夹 id → 其中的 mod 成员数（0 个 mod 的夹子不提供选择）。 */
  const favFolderModCounts = useMemo(() => {
    const counts = new Map<string, number>()
    for (const f of favItems) {
      if (f.category !== 'mod') continue
      for (const id of new Set(f.folderIds ?? [])) {
        counts.set(id, (counts.get(id) ?? 0) + 1)
      }
    }
    return counts
  }, [favItems])

  /** 可选收藏夹：只列有 mod 的（空夹子选了也没意义）。 */
  const favFolderOptions = useMemo(
    () => favFolders.filter((f) => (favFolderModCounts.get(f.id) ?? 0) > 0),
    [favFolders, favFolderModCounts],
  )

  function applyPickedDir(path: string) {
    lastSelectedDirRef.current = path
    setCurrentDir(path)
    saveSettings({ gameDir: path })
    setManagedDirs((prev) => {
      if (prev.some((d) => d.path === path)) return prev
      const next = [...prev, { path, name: dirName(path) }]
      saveDirs(next)
      return next
    })
    setDirPopover(false)
  }

  async function handlePickDir() {
    const seq = ++dirSwitchSeqRef.current
    pendingPublicDirRef.current = null
    try {
      const dir = await invoke<string | null>('pick_dialog', { options: { directory: true, title: t('instances.pickGameDirTitle') } })
      if (dir && seq === dirSwitchSeqRef.current) applyPickedDir(dir as string)
    } catch {
      const dir = await msgPrompt(t('instances.enterDirPath'), t('instances.chooseDir'))
      if (dir && seq === dirSwitchSeqRef.current) applyPickedDir(dir)
    }
  }

  function applySwitchDir(dir: string) {
    if (dir === currentDirRef.current) { setDirPopover(false); return }
    lastSelectedDirRef.current = dir
    setCurrentDir(dir)
    saveSettings({ gameDir: dir })
    setDirPopover(false)
  }

  async function switchDir(dir: string) {
    const seq = ++dirSwitchSeqRef.current
    pendingPublicDirRef.current = null
    const preset = managedDirsRef.current.find((d) => d.fixed === 'public')
    const isPublic = !!preset && pathKey(preset.path) === pathKey(dir)
    if (!isPublic) {
      applySwitchDir(dir)
      return
    }
    let allowed: boolean
    try {
      allowed = await hasPublicStorageAccess()
    } catch (e) {
      if (seq === dirSwitchSeqRef.current) {
        logError('instances.publicStorageAccess', e, { path: dir })
        notify(t('dialogs.common.openFailed'), 'error')
      }
      return
    }
    if (seq !== dirSwitchSeqRef.current) return
    if (!allowed) {
      pendingPublicDirRef.current = dir
      try {
        await requestPublicStorageAccess()
        if (seq === dirSwitchSeqRef.current) notify(t('instances.publicDirPermissionHint'), 'info')
      } catch (e) {
        if (seq === dirSwitchSeqRef.current) {
          logError('instances.requestPublicStorageAccess', e, { path: dir })
          notify(t('dialogs.common.openFailed'), 'error')
        }
      }
      if (seq === dirSwitchSeqRef.current) setDirPopover(false)
      return
    }
    try {
      await ensureDir(dir)
    } catch (e) {
      if (seq === dirSwitchSeqRef.current) {
        logError('instances.ensurePublicDir', e, { path: dir })
        notify(t('dialogs.common.openFailed'), 'error')
      }
      return
    }
    if (seq !== dirSwitchSeqRef.current) return
    pendingPublicDirRef.current = null
    applySwitchDir(dir)
  }

  useEffect(() => {
    async function checkPendingPublic() {
      if (document.visibilityState !== 'visible') return
      const pending = pendingPublicDirRef.current
      if (!pending) return
      const seq = dirSwitchSeqRef.current
      let allowed: boolean
      try {
        allowed = await hasPublicStorageAccess()
      } catch (e) {
        logError('instances.publicStorageAccess', e, { path: pending })
        return
      }
      if (!allowed || seq !== dirSwitchSeqRef.current || pendingPublicDirRef.current !== pending) return
      try {
        await ensureDir(pending)
      } catch (e) {
        logError('instances.ensurePublicDir', e, { path: pending })
        if (seq === dirSwitchSeqRef.current && pendingPublicDirRef.current === pending) {
          notify(t('dialogs.common.openFailed'), 'error')
        }
        return
      }
      if (seq !== dirSwitchSeqRef.current || pendingPublicDirRef.current !== pending) return
      pendingPublicDirRef.current = null
      if (pending !== currentDirRef.current) {
        lastSelectedDirRef.current = pending
        setCurrentDir(pending)
        saveSettings({ gameDir: pending })
      }
    }
    document.addEventListener('visibilitychange', checkPendingPublic)
    window.addEventListener('focus', checkPendingPublic)
    return () => {
      document.removeEventListener('visibilitychange', checkPendingPublic)
      window.removeEventListener('focus', checkPendingPublic)
    }
  }, [])

  function removeDir(path: string) {
    if (managedDirs.some((d) => d.fixed && d.path === path)) return
    setRemovingDir(path)
    setTimeout(() => {
      setManagedDirs((prev) => {
        // 延时期间该路径可能已被固定项接管：保留它。
        if (prev.some((d) => d.fixed && d.path === path)) return prev
        const next = prev.filter((d) => d.path !== path)
        saveDirs(next)
        return next
      })
      setRemovingDir(null)
    }, 400)
  }

  function moveDir(from: number, to: number) {
    if (from === to) return
    setManagedDirs((prev) => {
      const next = [...prev]
      const [item] = next.splice(from, 1)
      next.splice(to, 0, item)
      saveDirs(next)
      return next
    })
  }

  function startEdit(d: ManagedDir) {
    if (d.fixed) return
    setEditingPath(d.path)
    setEditName(d.name)
  }

  function commitEdit() {
    const name = editName.trim()
    if (editingPath && name) {
      setManagedDirs((prev) => {
        // 异步合并可能已把该条目换成固定项：此时不允许写 name。
        const target = prev.find((dd) => dd.path === editingPath)
        if (!target || target.fixed) return prev
        const next = prev.map((dd) => (dd.path === editingPath ? { ...dd, name } : dd))
        saveDirs(next)
        return next
      })
    }
    setEditingPath(null)
  }

  async function addDirManually() {
    const dir = await msgPrompt(t('instances.enterDirPath'), t('instances.addDir'))
    if (dir) {
      setManagedDirs((prev) => {
        if (prev.some((d) => d.path === dir)) return prev
        const next = [...prev, { path: dir, name: dirName(dir) }]
        saveDirs(next)
        return next
      })
    }
  }

  function gotoNewInstance() {
    iconPickSeqRef.current += 1
    setForm({ name: '', gameVersion: '', loader: '', loaderVersion: '', icon: null, iconData: null })
    setSelectedAddons([])
    setLoaderVersions([])
    setVersionSearch('')
    setRemoteCategory('all')
    setRemoteSort('recommended')
    // 新建实例不继承上一次的收藏夹选择，否则会静默把 mod 装进新实例。
    setFavoriteFolderId('')
    setStep('select-version')
  }

  function selectRemoteVersion(v: RemoteVersionInfo) {
    iconPickSeqRef.current += 1
    setForm({ name: v.id, gameVersion: v.id, loader: '', loaderVersion: '', icon: null, iconData: null })
    setStep('configure')
  }

  async function handleDownload() {
    if (!form.gameVersion || !form.name.trim() || creating) return
    if (!currentDir) {
      await msgAlert(t('instances.selectDirFirst'))
      return
    }

    let resolvedVersion = form.loaderVersion

    if (form.loader && !resolvedVersion) {
      if (loaderVersions.length > 0) {
        resolvedVersion = loaderVersions[0].version
      } else {
        await msgAlert(t('instances.noLoaderVersions', { loader: form.loader }))
        return
      }
    }

    // 后端按 loaderVersion 精确匹配（大小写不敏感）；空串会导致找不到任何安装器。
    if (form.loader && !resolvedVersion?.trim()) {
      await msgAlert(t('instances.selectLoaderVersion', { loader: form.loader }))
      return
    }

    setCreating(true)
    try {
      const data: CreateInstanceRequest = {
        name: form.name.trim(),
        gameVersion: form.gameVersion,
        loader: form.loader || undefined,
        loaderVersion: resolvedVersion || undefined,
        gameDir: currentDir,
        maxMemory: 4096,
        icon: form.icon ?? (form.iconData ? null : getDefaultIcon(form.loader, remoteVersions.find((v) => v.id === form.gameVersion)?.type)),
        iconData: form.iconData,
      }
      const instance = await createInstance(data)

      const task: DownloadTask = {
        id: instance.id,
        name: data.name,
        type: 'game',
        gameVersion: data.gameVersion,
        loader: data.loader,
        loaderVersion: data.loaderVersion,
        addons: selectedAddons.length > 0 ? [...selectedAddons] : undefined,
        status: 'queued',
        progress: 0,
        createdAt: new Date().toISOString(),
        instanceId: instance.id,
      }
      addTask(task)

      const settings = loadSettings()
      const threads = settings.downloadThreads || 64
      const versionIsolation = settings.versionIsolation !== false
      const downloadTimeout = settings.downloadTimeout ?? 15

      // 下载源由后端按「偏好 + 资源类型」解析，前端不再选源、也不再提前测速。
      startInstall(instance.id, data.loader, data.loaderVersion, selectedAddons.length > 0 ? selectedAddons : undefined, threads, versionIsolation, downloadTimeout).catch((e) => {
        const ts = getTasks()
        const existing = ts.find((t) => t.id === instance.id)
        if (existing) {
          updateTask(instance.id, { status: 'failed', error: e instanceof Error ? e.message : String(e) })
        }
      })

      // 收藏夹后续安装（issue #223）：只登记「待执行」，真正的 mod 下载由编排器
      // 在 getInstallProgress 返回 completed 之后才发起 —— 此刻实例文件还没落盘。
      //
      // 必须同时校验 loader：用户可能先选了收藏夹再切回原版，原版实例装不了 mod。
      if (favoriteFolderId && form.loader) {
        const folder = favFolders.find((f) => f.id === favoriteFolderId)
        if (folder) {
          scheduleFavoriteInstall({
            instanceId: instance.id,
            folderId: folder.id,
            folderName: folder.name,
            // 成员快照带上全部类型：光影 / 资源包 / 数据包现在也会安装，整合包 / 存档
            // 交给规划器记成 notMod，编排器才能如实汇总被跳过的条目。
            members: favItems
              .filter((f) => (f.folderIds ?? []).includes(folder.id))
              .map((f) => ({
                source: f.source,
                id: f.id,
                title: f.title,
                category: f.category,
                slug: f.slug,
              })),
            createdAt: new Date().toISOString(),
          })
        }
      }

      if (currentDir) await doScan(currentDir)
      navigate('/downloads')
    } catch (e) {
      await msgAlert(t('instances.createFailed', { error: e instanceof Error ? e.message : String(e) }))
    } finally {
      setCreating(false)
    }
  }

  /** 取该版本的实例记录；不存在则按扫描结果补建。失败返回 null（已弹窗）。 */
  async function ensureInstance(v: ScannedVersion): Promise<GameInstance | null> {
    const existing = getInstanceForVersion(v)
    if (existing) return existing
    try {
      const inst = await createInstance({
        // 记录的 name 是版本目录名（路径基座），不是版本 JSON 的 id
        name: v.dirName ?? v.name,
        gameVersion: v.gameVersion,
        loader: firstRealLoader(v).type,
        loaderVersion: firstRealLoader(v).version,
        gameDir: currentDir!,
        maxMemory: 4096,
        iconData: v.iconData ?? v.modpack?.iconData,
        modpackName: v.modpack?.modpackName,
        modpackVersion: v.modpack?.modpackVersion,
        modpackAuthor: v.modpack?.modpackAuthor,
        modpackSummary: v.modpack?.modpackSummary,
      })
      return inst
    } catch (e) {
      await msgAlert(t('instances.createInstanceFailed', { error: e instanceof Error ? e.message : String(e) }))
      return null
    }
  }

  /** 启动相关错误统一处理：令牌失效 / 网络错误 / 通用失败。 */
  async function handleLaunchError(e: unknown) {
    const msg = e instanceof Error ? e.message : String(e)
    const code = e instanceof ApiError ? e.code : ''
    if (msg.includes('TOKEN_EXPIRED') || msg.includes('invalid_grant') || msg.includes('AADSTS70008') || code.includes('TOKEN_EXPIRED')) {
      setShowMicrosoftReauth(true)
      return
    }
    if (code.includes('NETWORK_ERROR')) {
      await msgAlert(t('errors.networkError'))
      return
    }
    await msgAlert(t('instances.launchFailed', { error: msg }))
  }

  async function handleLaunch(v: ScannedVersion) {
    const inst = await ensureInstance(v)
    if (!inst) return

    if (needsAccount) {
      const ok = await resolveAccountCheck()
      if (!ok) return
    }

    try {
      const result = await ctxLaunchInstance(inst.id, inst.name, { path: inst.javaPath, gameVersion: inst.gameVersion, gameDir: inst.gameDir })
      if (!result.success) {
        await msgAlert(t('instances.launchFailedDetail', { error: result.error || '', detail: result.detail || '' }))
      }
    } catch (e) {
      await handleLaunchError(e)
    }
  }

  /** 测试游戏：启动实例并打开独立实时日志窗口（同实例详情页行为）。 */
  async function handleTestGame(v: ScannedVersion) {
    const inst = await ensureInstance(v)
    if (!inst) return

    // 纯浏览器 dev：window.open 非同步会丢失手势被弹窗拦截，故在点击内先同步打开。
    const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
    let win: Window | null = null
    if (!isTauri) win = window.open(logWindowUrl(inst.id), '_blank')

    if (needsAccount) {
      const ok = await resolveAccountCheck()
      if (!ok) { win?.close(); return }
    }

    try {
      await ctxLaunchInstance(inst.id, inst.name, { path: inst.javaPath, gameVersion: inst.gameVersion, gameDir: inst.gameDir })
      if (isTauri) await openLogWindow(inst.id)
    } catch (e) {
      win?.close()
      await handleLaunchError(e)
    }
  }

  async function openVersionSettings(v: ScannedVersion) {
    const existing = getInstanceForVersion(v)
    if (existing) {
      navigate(`/instances/${existing.id}`)
      return
    }

    try {
      const created = await createInstance({
        // 记录的 name 是版本目录名（路径基座）
        name: v.dirName ?? v.name,
        gameVersion: v.gameVersion,
        loader: firstRealLoader(v).type,
        loaderVersion: firstRealLoader(v).version,
        maxMemory: 4096,
        gameDir: currentDir,
        iconData: v.modpack?.iconData,
        modpackName: v.modpack?.modpackName,
        modpackVersion: v.modpack?.modpackVersion,
        modpackAuthor: v.modpack?.modpackAuthor,
        modpackSummary: v.modpack?.modpackSummary,
      })
      navigate(`/instances/${created.id}`)
    } catch (e) {
      await msgAlert(t('instances.createInstanceFailed', { error: e instanceof Error ? e.message : String(e) }))
    }
  }

  async function handleToggleDefault(v: ScannedVersion) {
    let inst = getInstanceForVersion(v)
    if (!inst) {
      try {
        inst = await createInstance({
          // 记录的 name 是版本目录名（路径基座）
          name: v.dirName ?? v.name,
          gameVersion: v.gameVersion,
          loader: firstRealLoader(v).type,
          loaderVersion: firstRealLoader(v).version,
          gameDir: currentDir!,
          maxMemory: 4096,
          iconData: v.iconData ?? v.modpack?.iconData,
          modpackName: v.modpack?.modpackName,
          modpackVersion: v.modpack?.modpackVersion,
          modpackAuthor: v.modpack?.modpackAuthor,
          modpackSummary: v.modpack?.modpackSummary,
        })
      } catch { return }
    }
    try {
      if (defaultInstanceId === inst.id) {
        await clearDefaultInstance(inst.id)
      } else {
        await setDefaultInstance(inst.id)
      }
    } catch (e) {
      // 切换默认实例失败时界面不更新，用户看到默认标识没变但不知道为何。
      notify(e instanceof ApiError ? e.displayMessage : t('dialogs.common.unknownError'), 'error')
    }
  }

  const versionTypeMap = useMemo(() => {
    const m = new Map<string, string>()
    for (const v of remoteVersions) m.set(v.id, v.type)
    return m
  }, [remoteVersions])

  const getVersionType = useCallback((v: ScannedVersion): string => {
    if (v.state !== 'Available') return 'broken'
    // Vanilla/Unknown 不算 modded——后端对所有原版版本都会返回 [Vanilla] loader 条目
    if (firstRealLoader(v).type) return 'modded'
    const rt = versionTypeMap.get(v.name) ?? versionTypeMap.get(v.gameVersion)
    if (rt === 'snapshot') return 'snapshot'
    if (rt === 'april_fools') return 'april_fools'
    return 'vanilla'
  }, [versionTypeMap])

  const FILTER_OPTIONS = [
    { key: 'all', icon: Layers },
    { key: 'modded', icon: Wrench },
    { key: 'vanilla', icon: Box },
    { key: 'snapshot', icon: Ghost },
    { key: 'april_fools', icon: Star },
    { key: 'broken', icon: Bug },
  ]

  const getInstanceForVersion = useMemo(() => {
    const byDirectory = new Map<string, GameInstance>()
    for (const instance of backedInstances) {
      if (instance.gameDir === currentDir && !byDirectory.has(instance.name)) {
        byDirectory.set(instance.name, instance)
      }
    }
    return (v: ScannedVersion) => byDirectory.get(v.dirName ?? v.name)
  }, [backedInstances, currentDir])

  const filtered = useMemo(() => {
    const seen = new Set<string>()
    const query = search.toLowerCase()
    let list = scannedLocal
      // 按目录名去重：v.name 是版本 JSON 的 id，两个目录的 JSON id 相同时会塌成
      // 一张卡片，被隐藏目录的实例/设置无法访问（issue #244 评审）。
      // 按唯一键去重：dirName 缺失时不回退 JSON id，否则两个目录会塌成一张卡片。
      // 用元素自身下标参与比较（缺失 dirName 时键即下标，天然互不相同）。
      .filter((v, i) => {
        const key = listKeyOf(v, i)
        if (seen.has(key)) return false
        seen.add(key)
        return true
      })
      .filter((v) => !query || matchKeyOf(v).toLowerCase().includes(query))
      .filter((v) => filterType === 'all' || getVersionType(v) === filterType)
    if (groupFilter) {
      list = list.filter((v) => {
        const inst = getInstanceForVersion(v)
        return inst?.customGroupIds?.includes(groupFilter) ?? false
      })
    }
    return list
  }, [scannedLocal, search, filterType, groupFilter, getVersionType, getInstanceForVersion])

  // 卡片列表 GSAP stagger 动画（DOM 变更驱动 + FLIP）
  const gridAnimRef = useAnimatedList<HTMLDivElement>([filtered.length, viewMode, loading, scanning], { y: 12, scale: 0.95, batchWrapperMoves: true })

  // 列表视图 GSAP stagger 动画
  const listAnimRef = useAnimatedList<HTMLDivElement>([filtered.length, viewMode, loading, scanning], { x: -12, duration: 0.25, batchWrapperMoves: true })

  // 骨架延迟显示 + 最短停留：400ms 内返回不闪骨架，出现则至少保留 300ms
  const showSkeleton = useDelayedFlag(loading || scanning)

  // 目录下拉框弹出动画
  useEffect(() => {
    if (!dirPopover || !dirPopoverRef.current) return

    const settings = getSettings()
    if (!settings.animationsEnabled) return

    const speed = settings.animationSpeed ?? 1
    const el = dirPopoverRef.current

    gsap.fromTo(el,
      { opacity: 0, scale: 0.95, y: -4 },
      {
        opacity: 1,
        scale: 1,
        y: 0,
        duration: 0.15 / speed,
        ease: 'power3.out',
        force3D: settings.gpuAcceleration !== false
      }
    )
  }, [dirPopover])

  const filteredRemote = useMemo(() => remoteVersions
    .filter((v) => remoteCategory === 'all' || v.type === remoteCategory)
    .filter((v) => !versionSearch || v.id.toLowerCase().includes(versionSearch.toLowerCase())),
    [remoteVersions, remoteCategory, versionSearch])

  const sortedRemote = useMemo(() => [...filteredRemote].sort((a, b) => {
    if (remoteSort === 'newest') {
      return new Date(b.releaseTime).getTime() - new Date(a.releaseTime).getTime()
    }
    if (remoteSort === 'oldest') {
      return new Date(a.releaseTime).getTime() - new Date(b.releaseTime).getTime()
    }
    if (remoteSort === 'name-asc') {
      return a.id.localeCompare(b.id)
    }
    if (remoteSort === 'name-desc') {
      return b.id.localeCompare(a.id)
    }

    const ta = TYPE_ORDER[a.type] ?? 99
    const tb = TYPE_ORDER[b.type] ?? 99
    return ta !== tb ? ta - tb : new Date(b.releaseTime).getTime() - new Date(a.releaseTime).getTime()
  }), [filteredRemote, remoteSort])

  // 远程版本列表 GSAP stagger 动画（性能版：只动画视口内条目 + 滚动暂停）
  const remoteGridAnimRef = useAnimatedList<HTMLDivElement>([sortedRemote.length, remoteViewMode], { y: 12, scale: 0.95 })
  const remoteListAnimRef = useAnimatedList<HTMLDivElement>([sortedRemote.length, remoteViewMode], { y: 12, scale: 0.95 })

  /** 「下载新版本」只收起筛选详情，工具行常驻；列表 flex 自动补回空间。 */
  const [remoteScroller, setRemoteScroller] = useState<HTMLElement | null>(null)
  useEffect(() => {
    if (step !== 'select-version') { setRemoteScroller(null); return }
    setRemoteScroller((remoteViewMode === 'grid' ? remoteGridAnimRef.current : remoteListAnimRef.current) ?? null)
  }, [step, remoteViewMode, sortedRemote.length])
  const { hidden: scrollCollapsed, show: showFilters } = useHideOnScroll(remoteScroller)
  const [filtersManuallyCollapsed, setFiltersManuallyCollapsed] = useState(false)
  const filtersCollapsed = filtersManuallyCollapsed || scrollCollapsed

  // 步骤切换动画
  useEffect(() => {
    if (step === 'list') return

    const el = step === 'select-version' ? selectVersionRef.current : configureRef.current
    if (!el) return

    const settings = getSettings()
    if (!settings.animationsEnabled) return

    const speed = settings.animationSpeed ?? 1

    gsap.fromTo(el,
      { opacity: 0, x: 20 },
      {
        opacity: 1,
        x: 0,
        duration: 0.3 / speed,
        ease: 'power3.out',
        force3D: settings.gpuAcceleration !== false
      }
    )
  }, [step])

  if (step === 'select-version') {
    return (
      <PageShell className="page-scroll gap-6 overflow-hidden scroll-fade-mask">
        <PageHeader
          title={t('instances.downloadTitle')}
          onBack={() => setStep('list')}
        />
        <ComplianceNotice />
        <div ref={selectVersionRef} data-testid="version-filter-card" className="glass-surface shrink-0 rounded-xl border border-border/60 bg-card p-4">
          <div className="flex items-center gap-3 [@media(max-width:560px)]:flex-wrap">
            <div className="relative min-w-0 flex-1 [@media(max-width:560px)]:min-w-40">
              <Search className="absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input placeholder={t('instances.searchPlaceholder')} value={versionSearch} onChange={(e) => setVersionSearch(e.target.value)} className="pl-9" />
            </div>
            <div className="w-44 shrink-0 [@media(max-width:560px)]:flex-1 [@media(max-width:560px)]:min-w-32">
              <Select value={remoteSort} onChange={setRemoteSort}>
                {REMOTE_SORT_OPTIONS.map((item) => (
                  <SelectOption key={item.key} value={item.key}>{t(`instances.sort.${item.key}`)}</SelectOption>
                ))}
              </Select>
            </div>
            <Tooltip content={remoteViewMode === 'grid' ? t('instances.listView') : t('instances.gridView')}>
              <button aria-label={remoteViewMode === 'grid' ? t('instances.listView') : t('instances.gridView')} onClick={() => changeRemoteViewMode(remoteViewMode === 'grid' ? 'list' : 'grid')} className={cn('flex h-9 w-9 shrink-0 items-center justify-center rounded-lg border bg-card text-muted-foreground hover:bg-accent hover:text-foreground transition-colors', remoteViewMode === 'grid' ? 'border-primary/30 text-primary' : 'border-input')}>
                <MorphIcon icon={remoteViewMode === 'grid' ? GripData : ListData} className="h-3.5 w-3.5" spring="snappy" reducedMotion="user" />
              </button>
            </Tooltip>
            <Tooltip content={t(filtersCollapsed ? 'resource.expandFilters' : 'resource.collapseFilters')}>
              <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" aria-label={t(filtersCollapsed ? 'resource.expandFilters' : 'resource.collapseFilters')} aria-expanded={!filtersCollapsed} onClick={() => {
                if (filtersCollapsed) { setFiltersManuallyCollapsed(false); showFilters() }
                else setFiltersManuallyCollapsed(true)
              }}>
                <ChevronDown className={cn('h-3.5 w-3.5 transition-transform', filtersCollapsed && 'rotate-180')} />
              </Button>
            </Tooltip>
          </div>
          <RemoteFilterDetails collapsed={filtersCollapsed}>
            <div className="flow-root pt-4">
              <div className="space-y-2">
                <p className="text-xs font-medium uppercase tracking-widest text-muted-foreground/70">{t('instances.categoryLabel')}</p>
                <Tabs tabs={REMOTE_VERSION_CATEGORIES.map(c => ({ id: c.key, label: t(`instances.category.${c.key}`) }))} activeTab={remoteCategory} onChange={setRemoteCategory} />
              </div>
              <div className="mt-4 flex items-center justify-between text-xs text-muted-foreground">
                <span>{t('instances.remoteCount', { count: remoteVersions.length })}</span>
                <span>{t('instances.filteredCount', { count: sortedRemote.length })}</span>
              </div>
            </div>
          </RemoteFilterDetails>
        </div>

        {remoteError && (
          <div
            data-remote-error
            className="flex items-center justify-between gap-3 rounded-lg border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive"
          >
            <span>{t('instances.remoteVersionsFailed')}</span>
            <Button variant="outline" size="sm" onClick={loadRemoteVersions}>
              {t('instances.retry')}
            </Button>
          </div>
        )}

        {sortedRemote.length === 0 ? (
          <div className="animate-in fade-in flex flex-col items-center justify-center rounded-xl border border-dashed border-border/60 py-20 text-center text-muted-foreground">
            <Box className="mb-3 h-8 w-8 opacity-30" />
            <p className="text-sm font-medium">{t('instances.noRemoteMatch')}</p>
            <p className="mt-1 text-xs text-muted-foreground/70">{t('instances.noRemoteMatchHint')}</p>
          </div>
        ) : remoteViewMode === 'grid' ? (
          <div ref={remoteGridAnimRef} data-testid="version-list-scroll" className="grid min-h-0 flex-1 auto-rows-min grid-cols-2 content-start gap-2 overflow-y-auto pr-1 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5">
            {sortedRemote.map((v) => (
              <button key={v.id} data-key={v.id} onClick={() => selectRemoteVersion(v)} className="group glass-surface flex flex-col gap-1.5 rounded-lg border bg-card p-3 text-left anim-row hover:border-primary/30 hover:shadow-lg hover:shadow-primary/5">
                <div className="flex items-center gap-1.5">
                  <InstanceIcon icon={null} versionType={v.type} className="h-4 w-4 shrink-0 rounded-sm" />
                  <span className="truncate text-sm font-medium">{v.id}</span>
                </div>
                <div className="flex items-center gap-1.5">
                  <span className={cn('inline-flex items-center rounded-full border px-1.5 py-0.5 text-3xs font-medium', v.type === 'release' ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-400' : v.type === 'snapshot' ? 'border-amber-500/30 bg-amber-500/10 text-amber-400' : v.type === 'april_fools' ? 'border-pink-500/30 bg-pink-500/10 text-pink-400' : 'border-muted-foreground/20 bg-muted text-muted-foreground')}>{t(TYPE_LABEL[v.type] ?? v.type)}</span>
                </div>
                <span className="inline-flex items-center gap-1 text-3xs text-muted-foreground/60"><Calendar className="h-2.5 w-2.5 shrink-0" />{formatDate(v.releaseTime)}</span>
              </button>
            ))}
          </div>
        ) : (
          <div ref={remoteListAnimRef} data-testid="version-list-scroll" className="min-h-0 flex-1 space-y-2 overflow-y-auto pr-1">
            {sortedRemote.map((v) => (
              <div key={v.id} data-key={v.id} role="button" tabIndex={0} onClick={() => selectRemoteVersion(v)} onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); selectRemoteVersion(v) } }} className="group glass-surface flex w-full cursor-pointer items-center justify-between gap-4 rounded-xl border bg-card p-4 text-left anim-row hover:border-primary/30 hover:shadow-sm">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <div className="flex items-center gap-2">
                      <InstanceIcon icon={null} versionType={v.type} className="h-4 w-4 shrink-0 rounded-sm" />
                      <span className="text-sm font-medium text-foreground">{v.id}</span>
                    </div>
                    <span className={cn('inline-flex items-center rounded-full border px-2 py-0.5 text-3xs font-medium', v.type === 'release' ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-400' : v.type === 'snapshot' ? 'border-amber-500/30 bg-amber-500/10 text-amber-400' : v.type === 'april_fools' ? 'border-pink-500/30 bg-pink-500/10 text-pink-400' : 'border-muted-foreground/20 bg-muted text-muted-foreground')}>{t(TYPE_LABEL[v.type] ?? v.type)}</span>
                  </div>
                  <div className="mt-1 inline-flex items-center gap-1 text-xs text-muted-foreground/70">
                    <Calendar className="h-2.5 w-2.5 shrink-0" />
                    {t('instances.releaseDate', { date: formatDate(v.releaseTime) })}
                  </div>
                </div>
                <Button size="sm" className="shrink-0">{t('instances.select')}</Button>
              </div>
            ))}
          </div>
        )}
      </PageShell>
    )
  }

  if (step === 'configure') {
    const selectedVer = remoteVersions.find((v) => v.id === form.gameVersion)
    return (
      <PageShell className="page-scroll space-y-6 scroll-fade-mask">
        <PageHeader
          title={t('instances.configTitle')}
          onBack={() => { setStep('select-version'); setLoaderVersions([]) }}
        />
        <Card ref={configureRef}>
          <CardContent className="space-y-5 p-6">
            <div className="space-y-2">
              <Label htmlFor="iname">{t('instances.instanceName')}</Label>
              <div className="relative">
                <Pen className="absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
                <Input id="iname" value={form.name} onChange={(e) => setForm((p) => ({ ...p, name: e.target.value }))} className="pl-9" placeholder={t('instances.instanceNamePlaceholder')} />
              </div>
            </div>
            <div className="space-y-2">
              <Label>{t('instanceDetail.settingsTab.instanceIcon')}</Label>
              <InstanceIconPicker
                icon={form.icon}
                iconData={form.iconData}
                loader={form.loader}
                versionType={selectedVer?.type}
                onChange={({ icon }) => setForm((p) => ({ ...p, icon }))}
                onFile={async (file) => {
                  if (!file) return
                  const seq = ++iconPickSeqRef.current
                  try {
                    const iconData = await readInstanceIconFile(file)
                    if (seq !== iconPickSeqRef.current) return
                    setForm((p) => ({ ...p, icon: null, iconData }))
                  } catch (e) {
                    if (seq !== iconPickSeqRef.current) return
                    notify(e instanceof Error && e.message === 'ICON_TOO_LARGE' ? t('instanceDetail.settingsTab.iconTooLarge') : e instanceof Error ? e.message : String(e), 'error')
                  }
                }}
                pickSeqRef={iconPickSeqRef}
              />
            </div>
            <div className="space-y-2">
              <Label>{t('instances.gameVersion')}</Label>
              <div className="flex h-9 items-center gap-2 rounded-md border bg-muted/30 px-3 text-sm text-muted-foreground">
                <InstanceIcon icon={null} versionType={selectedVer?.type} className="h-4 w-4 shrink-0 rounded-sm" />
                <span className="font-medium text-foreground">{form.gameVersion}</span>
                {selectedVer && (
                  <span className={cn('inline-flex items-center rounded-full border px-1.5 py-0.5 text-3xs font-medium', selectedVer.type === 'release' ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-400' : selectedVer.type === 'snapshot' ? 'border-amber-500/30 bg-amber-500/10 text-amber-400' : selectedVer.type === 'april_fools' ? 'border-pink-500/30 bg-pink-500/10 text-pink-400' : 'border-muted-foreground/20 bg-muted text-muted-foreground')}>{t(TYPE_LABEL[selectedVer.type] || selectedVer.type)}</span>
                )}
              </div>
            </div>
           <div className="space-y-3">
              <Label>{t('instances.loader')}</Label>
              <div className="grid grid-cols-[1fr_1fr] gap-3">
                <Select
                  value={form.loader}
                  onChange={(v) => { setForm((p) => ({ ...p, loader: v, loaderVersion: '' })); setSelectedAddons([]) }}
                  placeholder={t('instances.loaderPlaceholder')}
                >
                  <SelectOption value="" icon={<InstanceIcon icon={null} versionType={selectedVer?.type} className="h-5 w-5 shrink-0 rounded-sm" />}>{t('instances.noneVanilla')}</SelectOption>
                  {LOADER_NAMES.map((loader) => (
                    <SelectOption key={loader} value={loader} icon={<InstanceIcon icon={null} loader={loader} className="h-5 w-5 shrink-0 rounded-sm" />}>{loader}</SelectOption>
                  ))}
                </Select>
                {form.loader ? (
                  <Select
                    value={form.loaderVersion || '__latest__'}
                    onChange={(v) => setForm((p) => ({ ...p, loaderVersion: v === '__latest__' ? '' : v }))}
                    placeholder={t('instances.versionPlaceholder')}
                  >
                    {loadingVersions ? (
                      <SelectOption value="__latest__" disabled>{t('instances.loadingVersions')}</SelectOption>
                    ) : loaderVersions.length === 0 ? (
                      <SelectOption value="__latest__" disabled>{t('instances.noVersionData')}</SelectOption>
                    ) : (
                      <>
                        <SelectOption value="__latest__">{t('instances.latestRecommended', { version: loaderVersions[0].version })}</SelectOption>
                        <SelectDivider />
                        {loaderVersions.map((lv) => (
                          <SelectOption key={lv.version} value={lv.version}>{lv.version}{lv.isRecommended ? t('instances.recommended') : ''}</SelectOption>
                        ))}
                      </>
                    )}
                  </Select>
                ) : (
                  <div className="flex h-9 items-center rounded-md border bg-muted/30 px-3 text-sm text-muted-foreground">{t('instances.selectLoaderFirst')}</div>
                )}
              </div>
              {form.loader && (
                <div className="flex items-center gap-2 text-xs text-muted-foreground">
                  <span className={cn('inline-flex items-center rounded-full border px-2 py-0.5 text-3xs font-medium', LOADER_COLORS[form.loader] || '')}>{form.loader}</span>
                  <span>{form.loaderVersion || t('instances.latestVersion', { version: loaderVersions.length > 0 ? loaderVersions[0].version : '...' })}</span>
                </div>
              )}
            </div>
            {/* 同时安装收藏夹（issue #223）：只在有可选收藏夹时出现；原版实例禁用并说明原因。 */}
            {favFolderOptions.length > 0 && (
              <div className="space-y-2">
                <Label>{t('instances.favoriteFolder.label')} <span className="text-xs font-normal text-muted-foreground">{t('instances.optional')}</span></Label>
                <Select
                  value={favoriteFolderId}
                  onChange={setFavoriteFolderId}
                  placeholder={t('instances.favoriteFolder.none')}
                  disabled={!form.loader}
                >
                  <SelectOption value="">{t('instances.favoriteFolder.none')}</SelectOption>
                  {favFolderOptions.map((f) => (
                    <SelectOption key={f.id} value={f.id}>
                      {t('instances.favoriteFolder.option', { name: f.name, count: favFolderModCounts.get(f.id) ?? 0 })}
                    </SelectOption>
                  ))}
                </Select>
                {!form.loader ? (
                  <p className="text-2xs text-muted-foreground">{t('instances.favoriteFolder.requiresLoader')}</p>
                ) : favoriteFolderId ? (
                  <p className="text-2xs text-muted-foreground">
                    {t('instances.favoriteFolder.scheduled', { name: favFolders.find((f) => f.id === favoriteFolderId)?.name ?? '' })}
                  </p>
                ) : null}
              </div>
            )}
            {form.loader && (loadingAddons || loaderAddons.length > 0) && (
              <div className="space-y-2.5">
                <div className="flex items-center gap-2">
                  <Label>{t('instances.addons')} <span className="text-xs font-normal text-muted-foreground">{t('instances.optional')}</span></Label>
                  {loadingAddons && <span className="text-xs text-muted-foreground animate-pulse">{t('common.loading')}</span>}
                </div>
                <div className="space-y-2">
                  {loadingAddons ? (
                    <div className="flex h-10 items-center rounded-lg border border-dashed border-border/60 px-3 text-xs text-muted-foreground/50">{t('instances.fetchingAddons')}</div>
                  ) : (
                    loaderAddons.map((addon) => {
                    const checked = selectedAddons.includes(addon.id)
                    return (
                      <div
                        key={addon.id}
                        role="checkbox"
                        aria-checked={checked}
                        tabIndex={0}
                        onClick={() => setSelectedAddons((prev) => prev.includes(addon.id) ? prev.filter((a) => a !== addon.id) : [...prev, addon.id])}
                        onKeyDown={(e) => { if (e.key === ' ' || e.key === 'Enter') { e.preventDefault(); setSelectedAddons((prev) => prev.includes(addon.id) ? prev.filter((a) => a !== addon.id) : [...prev, addon.id]) } }}
                        className={cn(
                          'flex cursor-pointer items-start gap-3 rounded-lg border p-3 transition-colors',
                          checked ? 'border-primary/30 bg-primary/5' : 'border-border/60 bg-transparent hover:bg-accent/30'
                        )}
                      >
                        <div className={cn(
                          'mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded border transition-colors',
                          checked ? 'border-primary bg-primary text-primary-foreground' : 'border-muted-foreground/40'
                        )}>
                          {checked && (
                            <svg className="h-3 w-3" viewBox="0 0 12 12" fill="none">
                              <path d="M2.5 6L5 8.5L9.5 3.5" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
                            </svg>
                          )}
                        </div>
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-1.5">
                            <span className="text-sm font-medium">{addon.label}</span>
                            {addon.recommended && (
                              <span className="inline-flex items-center rounded-full border border-emerald-500/30 bg-emerald-500/10 px-1.5 py-0.5 text-3xs font-medium text-emerald-400">{t('instances.recommended')}</span>
                            )}
                          </div>
                          <p className="mt-0.5 text-xs text-muted-foreground/70">{addon.description}</p>
                        </div>
                      </div>
                    )
                  }))}
                </div>
              </div>
            )}
            <div className="flex items-center justify-between gap-4 rounded-lg border border-border/40 bg-muted/10 p-3">
              <div className="flex items-center gap-2 text-xs text-muted-foreground">
                <Download className="h-3 w-3" />
                <span>{t('instances.onlyGameFiles')}</span>
              </div>
            </div>
            <div className="flex items-center justify-end gap-3">
              {form.loader && !loadingVersions && loaderVersions.length === 0 && (
                <span className="text-xs text-destructive/80">{t('instances.noLoaderAvailable')}</span>
              )}
              <Button variant="secondary" onClick={() => setStep('list')}>{t('instances.cancel')}</Button>
              <Button onClick={handleDownload} disabled={!form.gameVersion || !form.name.trim() || creating || loadingVersions || (!!form.loader && !loadingVersions && loaderVersions.length === 0)}>
                {creating
                  ? <RotateCw className="h-4 w-4 animate-spin" />
                  : <Download className="h-4 w-4" />}
                {t('instances.startDownload')}
              </Button>
            </div>
          </CardContent>
        </Card>
      </PageShell>
    )
  }

  /** 删除实例：二次确认后调用后端（后端会删除版本隔离目录，破坏性操作）。 */
  async function handleDeleteInstance(v: ScannedVersion) {
    const inst = getInstanceForVersion(v)
    if (!inst) return
    const ok = await msgConfirm(t('instances.deleteInstanceConfirm', { name: matchKeyOf(v) }))
    if (!ok) return
    try {
      await deleteInstance(inst.id)
      refreshInstances()
    } catch (e) {
      await msgAlert(t('dialogs.common.deleteFailed', { error: e instanceof Error ? e.message : String(e) }))
    }
  }

  /** 实例卡片右键菜单：启动游戏 / 测试游戏 / 实例详情 / 浏览文件夹 / 删除实例（运行中禁用）。 */
  function buildInstanceContextItems(v: ScannedVersion): ContextMenuItem[] {
    const inst = getInstanceForVersion(v)
    const running = inst ? runningInstances.some((r) => r.instanceId === inst.id) : false
    // 浏览路径必须用版本目录名（v.name 是版本 JSON 的 id，指向的目录可能不存在）
    const versionDir = `${currentDir.replace(/[/\\]+$/, '').replace(/\\/g, '/')}/versions/${matchKeyOf(v)}`
    return [
      { label: t('instances.launchGame'), onClick: () => handleLaunch(v), disabled: running },
      { label: t('instances.testGame'), onClick: () => handleTestGame(v), disabled: running },
      { label: t('instances.instanceDetail'), onClick: () => openVersionSettings(v) },
      { label: t('instances.browseFolder'), onClick: () => { openFolder(versionDir).catch(() => {}) } },
      { label: t('instances.deleteInstance'), onClick: () => handleDeleteInstance(v), disabled: !inst || running, danger: true },
    ]
  }

  function getLoadersForVersion(v: ScannedVersion) {
    const inst = getInstanceForVersion(v)
    if (inst?.loader) return [{ type: inst.loader, version: inst.loaderVersion ?? '' }]
    return v.loaders?.filter((l) => l.type) ?? []
  }

  async function handleRepairStart() {
    if (!settingsVersion) return
    const instance = getInstanceForVersion(settingsVersion)
    if (!instance) return
    if (getTasks().some((t) => t.instanceId === instance.id && t.type === 'repair' && (t.status === 'queued' || t.status === 'downloading' || t.status === 'paused'))) return

    const task: DownloadTask = {
      id: `repair-${instance.id}-${Date.now()}`,
      name: t('instances.repairName', { name: matchKeyOf(settingsVersion) }),
      type: 'repair',
      gameVersion: settingsVersion.gameVersion,
      status: 'queued',
      progress: 0,
      createdAt: new Date().toISOString(),
      instanceId: instance.id,
    }
    addTask(task)
    setRepairAdded(true)

    try {
      const threads = loadSettings().downloadThreads || 64
      await repairInstance(instance.id, threads)
    } catch (e) {
      updateTask(task.id, { status: 'failed', error: e instanceof Error ? e.message : String(e) })
    }
  }

  function handleCloseSettings() {
    setSettingsVersion(null)
    setRepairAdded(false)
    setSettingsTab('basic')
  }

  /** 分组操作失败统一用 toast 反馈：不再套一层二级对话框，也不打断当前编辑上下文 */
  function notifyGroupError(kind: 'create' | 'save' | 'delete', e: unknown) {
    const error = e instanceof ApiError ? e.displayMessage : t('dialogs.common.unknownError')
    const message = kind === 'delete'
      ? t('dialogs.common.deleteFailed', { error })
      : kind === 'create'
        ? t('instances.createFailed', { error })
        : t('instances.saveFailed', { error })
    notify(message, 'error')
  }

  async function handleCreateGroup(name: string, color: string) {
    const trimmed = name.trim()
    if (!trimmed) return
    try {
      await createInstanceGroup(trimmed, color)
      setGroupsDirty(d => d + 1)
    } catch (e) {
      notifyGroupError('create', e)
    }
  }

  async function handleRenameGroup(id: string, name: string, color: string) {
    const trimmed = name.trim()
    if (!trimmed) return
    try {
      await updateInstanceGroup(id, trimmed, color)
      setGroupsDirty(d => d + 1)
    } catch (e) {
      notifyGroupError('save', e)
    }
  }

  async function handleDeleteGroup(id: string) {
    try {
      await deleteInstanceGroup(id)
      if (groupFilter === id) setGroupFilter(null)
      setGroupsDirty(d => d + 1)
      refreshInstances()
    } catch (e) {
      notifyGroupError('delete', e)
    }
  }

  async function handleAssignGroup(v: ScannedVersion, groupId: string) {
    const inst = getInstanceForVersion(v)
    if (!inst) return
    const cur = inst.customGroupIds ?? []
    const next = cur.includes(groupId) ? cur.filter(g => g !== groupId) : [...cur, groupId]
    try {
      await updateInstance(inst.id, { customGroupIds: next } as Partial<CreateInstanceRequest>)
    } catch (e) {
      // 与上面分组保存共用同一条失败提示路径
      notifyGroupError('save', e)
    }
  }

  return (
      <PageShell className="page-scroll space-y-6 scroll-fade-mask">
        <PageHeader title={t('instances.title')} subtitle={t('instances.subtitle', { count: scannedLocal.length })}
          actions={
            <Tooltip content={t('instances.refresh')}>
              <button onClick={refreshInstances} className="flex h-8 w-8 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-accent hover:text-foreground">
                <RotateCw className={cn('h-3.5 w-3.5', loading && 'animate-spin')} />
              </button>
            </Tooltip>
          }
        />



      <Dialog open={dirManager} onClose={() => setDirManager(false)} className="max-w-2xl">
        <DialogHeader onClose={() => setDirManager(false)}>
          <DialogTitle>{t('instances.dirManagerTitle')}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          {managedDirs.length === 0 ? (
            <div className="flex flex-col items-center gap-2 py-8">
              <Folder className="h-10 w-10 text-muted-foreground/40" />
              <p className="text-sm text-muted-foreground">{t('instances.noDir')}</p>
              <p className="text-xs text-muted-foreground/60">{t('instances.noDirHint')}</p>
            </div>
          ) : (
            <div className="space-y-3">
              <p className="px-1 text-xs text-muted-foreground">{t('instances.dirCount', { count: managedDirs.length })}</p>
              {managedDirs.map((d, i) => {
                const active = currentDir === d.path
                const editing = !d.fixed && editingPath === d.path
                const contextItems: ContextMenuItem[] = [
                  { label: t('instances.setCurrent'), onClick: () => switchDir(d.path), disabled: active },
                  ...(d.fixed ? [] : [{ label: t('instances.rename'), onClick: () => startEdit(d) }]),
                  { label: t('instances.moveUp'), onClick: () => moveDir(i, i - 1), disabled: i === 0 },
                  { label: t('instances.moveDown'), onClick: () => moveDir(i, i + 1), disabled: i === managedDirs.length - 1 },
                  { label: t('instances.openDir'), onClick: () => { openFolder(d.path).catch(() => {}) } },
                  ...(d.fixed ? [] : [{ label: t('instances.remove'), onClick: () => removeDir(d.path), danger: true }]),
                ]
                return (
                  <div
                    key={dirKey(d)}
                    className={cn(
                      'rounded-lg border transition-colors',
                      active ? 'border-primary/40 bg-primary/5' : 'border-border bg-muted/20 hover:bg-muted/40'
                    )}
                  >
                    <ContextMenu items={contextItems}>
                      <div
                        role="button"
                        tabIndex={0}
                        onClick={() => switchDir(d.path)}
                        onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); switchDir(d.path) } }}
                        className="cursor-pointer p-3"
                      >
                        <div className="flex items-center gap-2">
                          <Folder className="h-4 w-4 shrink-0 text-muted-foreground" />
                          {/* 图标与整块（名称 + 路径）垂直居中，路径与名称同列。 */}
                          <div className="min-w-0 flex-1 space-y-0.5">
                            {editing ? (
                              <Input
                                autoFocus
                                value={editName}
                                onChange={(e) => setEditName(e.target.value)}
                                onBlur={commitEdit}
                                onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') commitEdit(); if (e.key === 'Escape') setEditingPath(null) }}
                                onClick={(e) => e.stopPropagation()}
                                className="h-7 text-sm font-medium"
                              />
                            ) : (
                              <div className="flex items-center gap-2">
                                <span className="min-w-0 flex-1 truncate text-sm font-medium">{dirLabel(d)}</span>
                                {!d.fixed && (
                                  <Tooltip content={t('instances.rename')}>
                                    <Button size="icon" variant="ghost" className="h-7 w-7 shrink-0" onClick={(e) => { e.stopPropagation(); startEdit(d) }}>
                                      <Pencil className="h-3 w-3" />
                                    </Button>
                                  </Tooltip>
                                )}
                                {active && (
                                  <span className="inline-flex items-center gap-1 shrink-0 rounded-full bg-green-500/10 px-2 py-0.5 text-xs font-medium text-green-600 dark:text-green-400">
                                    <Check className="h-3 w-3" />
                                    {t('instances.inUse')}
                                  </span>
                                )}
                              </div>
                            )}
                            <Tooltip content={d.path}>
                              <p className="truncate text-xs text-muted-foreground">{truncateMiddle(d.path, 48)}</p>
                            </Tooltip>
                          </div>
                          <Tooltip content={t('instances.openDir')}>
                            <Button size="icon" variant="ghost" className="h-7 w-7 shrink-0" onClick={(e) => { e.stopPropagation(); openFolder(d.path).catch(() => {}) }}>
                              <FolderOpen className="h-3.5 w-3.5" />
                            </Button>
                          </Tooltip>
                          {!d.fixed && (
                            <Tooltip content={t('instances.remove')}>
                              <Button size="icon" variant="ghost" className="h-7 w-7 shrink-0 text-destructive hover:bg-destructive/10 hover:text-destructive" onClick={(e) => { e.stopPropagation(); removeDir(d.path) }}>
                                <MorphActionIcon active={removingDir === d.path} busy={RotateCwData} rest={Trash2Data} className="h-3.5 w-3.5" />
                              </Button>
                            </Tooltip>
                          )}
                        </div>
                      </div>
                    </ContextMenu>
                  </div>
                )
              })}
            </div>
          )}
        </DialogBody>
        <DialogFooter className="justify-between">
          <Button variant="link" onClick={addDirManually} className="gap-1.5 px-2"><Plus className="h-4 w-4" />{t('instances.manualAdd')}</Button>
          <Button onClick={() => { handlePickDir(); setDirManager(false) }} className="gap-1.5"><FolderOpen className="h-4 w-4" />{t('instances.browseAdd')}</Button>
        </DialogFooter>
      </Dialog>

      <Dialog open={!!settingsVersion} onClose={handleCloseSettings} className="max-w-xl">
        <DialogHeader onClose={handleCloseSettings}>
          <DialogTitle>{settingsVersion?.name || t('instances.instanceSettings')}</DialogTitle>
        </DialogHeader>
        <DialogBody className="p-0">
          <div className="flex border-b border-border">
            <button
              onClick={() => setSettingsTab('basic')}
              className={`flex-1 border-b-2 px-4 py-2.5 text-sm font-medium transition-colors ${settingsTab === 'basic' ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground'}`}
            >{t('instances.basicInfo')}</button>
            <button
              onClick={() => setSettingsTab('repair')}
              className={`flex-1 border-b-2 px-4 py-2.5 text-sm font-medium transition-colors ${settingsTab === 'repair' ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground'}`}
            >{t('instances.repairFiles')}</button>
          </div>
          <div className="p-6">
            {settingsTab === 'basic' && settingsVersion && (
              <div className="space-y-4">
                <div>
                  <Label className="text-xs text-muted-foreground">{t('instances.versionName')}</Label>
                  <p className="mt-0.5 text-sm font-medium">{matchKeyOf(settingsVersion)}</p>
                </div>
                <div>
                  <Label className="text-xs text-muted-foreground">{t('instances.gameVersion')}</Label>
                  <p className="mt-0.5 text-sm font-medium">{settingsVersion.gameVersion}</p>
                </div>
                <div>
                  <Label className="text-xs text-muted-foreground">{t('instances.gameDir')}</Label>
                  <p className="mt-0.5 text-sm text-muted-foreground break-all">{currentDir}</p>
                </div>
                {settingsVersion.loaders && settingsVersion.loaders.length > 0 && (
                  <div>
                    <Label className="text-xs text-muted-foreground">{t('instances.loader')}</Label>
                    <div className="mt-1 flex flex-wrap gap-1.5">
                      {settingsVersion.loaders.map((l) => (
                        <span key={l.type} className={`inline-flex items-center rounded-full border px-2 py-0.5 text-3xs font-medium ${LOADER_COLORS[l.type] || 'text-muted-foreground bg-muted border-border'}`}>{l.type} {l.version}</span>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            )}
            {settingsTab === 'repair' && settingsVersion && (() => {
              const instance = getInstanceForVersion(settingsVersion)
              if (!instance) return <p className="py-8 text-center text-sm text-muted-foreground">{t('instances.notCreatedYet')}</p>
              const existingTask = getTasks().find((t) => t.instanceId === instance.id && t.type === 'repair')
              const hasActive = existingTask && (existingTask.status === 'queued' || existingTask.status === 'downloading' || existingTask.status === 'paused')
              const isDone = existingTask?.status === 'completed'
              const isFailed = existingTask?.status === 'failed'
              return (
                <div className="space-y-4">
                  <p className="text-sm text-muted-foreground">{t('instances.repairDesc')}</p>
                  {(repairAdded || hasActive) ? (
                    <div className="rounded-lg border border-primary/30 bg-primary/5 p-3 text-sm text-primary">
                      <Download className="mr-1.5 h-4 w-4" />{t('instances.addedToDownload')}
                      <button onClick={() => navigate('/downloads')} className="ml-2 text-xs underline hover:text-primary/80">{t('instances.goToDownloadCenter')}</button>
                    </div>
                  ) : isDone ? (
                    <div className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 p-3 text-sm text-emerald-400">
                      <Check className="mr-1.5 h-4 w-4" />{t('instances.repairCompleted')}
                    </div>
                  ) : isFailed ? (
                    <div className="space-y-2">
                      <div className="rounded-lg border border-destructive/30 bg-destructive/10 p-3 text-sm text-destructive">{existingTask.error || t('instances.repairFailed')}</div>
                      <Button variant="outline" size="sm" onClick={handleRepairStart}>{t('instances.retry')}</Button>
                    </div>
                  ) : (
                    <Button onClick={handleRepairStart} className="gap-2">
                      <Hammer className="h-4 w-4" />{t('instances.startRepair')}
                    </Button>
                  )}
                </div>
              )
            })()}
          </div>
        </DialogBody>
      </Dialog>

      <div className="flex items-center gap-3 [@media(max-width:560px)]:flex-wrap">
        <div className="flex items-center gap-3" ref={popoverRef}>
          <div className="relative">
            <button
              onClick={() => setDirPopover(!dirPopover)}
              className={cn(
                'flex items-center gap-2 rounded-lg border border-input bg-background h-9 px-3 text-xs transition-all hover:bg-accent',
                !currentDir && 'border-dashed text-muted-foreground'
              )}
            >
              <Folder className="h-3.5 w-3.5 text-muted-foreground" />
              <span className="max-w-36 truncate">
                {currentDir
                  ? (() => {
                      const fixed = managedDirs.find((d) => d.fixed && pathKey(d.path) === pathKey(currentDir))
                      return fixed ? dirLabel(fixed) : dirName(currentDir)
                    })()
                  : t('instances.selectGameDir')}
              </span>
              <ChevronDown className={cn('h-2.5 w-2.5 text-muted-foreground transition-transform', dirPopover && 'rotate-180')} />
            </button>
            {dirPopover && (
              <div ref={dirPopoverRef} className="absolute left-0 top-full z-50 mt-1 w-96 rounded-xl border bg-popover p-2 shadow-xl">
                <div className="mb-1 flex items-center justify-between px-2 py-1">
                  <span className="text-xs font-medium text-muted-foreground">{t('instances.savedDirs')}</span>
                  <button onClick={() => setDirManager(true)} className="text-xs text-muted-foreground hover:text-foreground">{t('instances.manage')}</button>
                </div>
                {managedDirs.length === 0 ? (
                  <div className="px-3 py-4 text-center text-sm text-muted-foreground">{t('instances.noDirInManager')}</div>
                ) : (
                  <div className="max-h-56 space-y-0.5 overflow-y-auto">
                    {managedDirs.map((d) => (
                      <button key={dirKey(d)} onClick={() => switchDir(d.path)} className={cn('flex w-full items-center gap-3 rounded-lg px-3 py-2.5 text-left transition-colors hover:bg-accent', currentDir === d.path && 'bg-accent/80')}>
                        <div className={cn('flex h-8 w-8 items-center justify-center rounded-lg', currentDir === d.path ? 'bg-primary text-primary-foreground' : 'bg-muted text-muted-foreground')}>
                          <Folder className="h-4 w-4" />
                        </div>
                        <div className="flex-1 truncate">
                          <div className="text-sm font-medium">{dirLabel(d)}</div>
                          <div className="truncate text-xs text-muted-foreground">{d.path}</div>
                        </div>
                        {currentDir === d.path && <Check className="h-3 w-3 text-primary" />}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            )}
          </div>
          {scanning && <span className="text-xs text-muted-foreground animate-pulse">{t('instances.scanning')}</span>}
        </div>
        <div className="relative min-w-0 max-w-sm flex-1 [@media(max-width:560px)]:min-w-40">
          <Search className="absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input placeholder={t('instances.searchPlaceholder')} value={search} onChange={(e) => setSearch(e.target.value)} className="pl-9" />
        </div>
        <Button onClick={gotoNewInstance}>
          <Download className="h-4 w-4" />{t('instances.downloadTitle')}
        </Button>
        <Button variant="outline" onClick={() => setImportOpen(true)}><FileInput className="h-4 w-4" />{t('instances.import')}</Button>
        {currentDir && (
          <Tooltip content={t('instances.openGameDir')}>
            <Button variant="outline" size="icon" className="h-9 w-9" onClick={() => openFolder(`${currentDir.replace(/[/\\]+$/, '')}/versions`).catch(() => {})}>
              <FolderOpen className="h-4 w-4" />
            </Button>
          </Tooltip>
        )}
        <Tooltip content={t('instances.manageGroups')}>
          <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={() => setManageGroupsOpen(true)}>
            <FolderPlus className="h-3.5 w-3.5" />
          </Button>
        </Tooltip>
        <button onClick={() => changeViewMode(viewMode === 'grid' ? 'list' : 'grid')} className={cn('flex h-9 w-9 items-center justify-center rounded-lg border border-input bg-background text-muted-foreground hover:bg-accent hover:text-foreground transition-colors', viewMode === 'grid' ? 'border-primary/30 text-primary' : 'border-input')}>
          <MorphIcon icon={viewMode === 'grid' ? GripData : ListData} className="h-3.5 w-3.5" spring="snappy" reducedMotion="user" />
        </button>
      </div>

      <div className="flex items-center gap-2">
        <Tabs
          tabs={[
            ...FILTER_OPTIONS.map(o => ({ id: o.key, label: t(`instances.loaderFilter.${o.key}`), icon: <o.icon className="h-3 w-3" /> })),
            ...groups.map(g => ({ id: `group:${g.id}`, label: g.name, icon: <span className="h-2.5 w-2.5 rounded-full" style={{ backgroundColor: g.color }} /> })),
          ]}
          activeTab={groupFilter ? `group:${groupFilter}` : filterType}
          onChange={(id) => {
            if (id.startsWith('group:')) {
              setGroupFilter(id.slice(6))
            } else {
              setGroupFilter(null)
              setFilterType(id)
            }
          }}
          className="[&>button]:px-3 [&>button]:py-1.5 [&>button]:text-xs"
        />
      </div>

      {!currentDir ? (
        <div className="flex flex-col items-center gap-3 py-24 text-center text-muted-foreground">
          <Folder className="h-12 w-12 opacity-20" />
          <p className="text-sm font-medium">{t('instances.selectMcDir')}</p>
          <p className="text-xs text-muted-foreground/70">{t('instances.selectMcDirHint')}</p>
          <Button variant="outline" onClick={handlePickDir} className="mt-2 gap-2">
            <FolderOpen className="h-4 w-4" />{t('instances.browseAndSelect')}
          </Button>
        </div>
      ) : null}

      {scanError && (
        <div
          data-scan-error
          className="flex items-center justify-between gap-3 rounded-lg border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive"
        >
          <span>{t('instances.scanFailed')}</span>
          <Button
            variant="outline"
            size="sm"
            onClick={() => void doScan(currentDir)}
            disabled={scanning}
          >
            {t('instances.retry')}
          </Button>
        </div>
      )}

      <ContentTransition loading={loading || scanning} skeletonVisible={showSkeleton} veil skeleton={viewMode === 'grid' ? (
          <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6">
            {Array.from({ length: 6 }).map((_, index) => (
              <Skeleton key={index} className="glass-surface rounded-xl border bg-card p-5 text-center">
                <div className="mx-auto mb-3 h-16 w-16 rounded-2xl bg-foreground/10" />
                <div className="mx-auto h-4 w-2/3 rounded bg-foreground/10" />
                <div className="mx-auto mt-2 h-3 w-1/3 rounded bg-foreground/10" />
              </Skeleton>
            ))}
          </div>
        ) : (
          <div className="space-y-3">
            {Array.from({ length: 5 }).map((_, index) => (
              <Skeleton key={index} className="glass-surface flex items-center gap-4 rounded-xl border bg-card px-5 py-4">
                <div className="h-12 w-12 shrink-0 rounded-xl bg-foreground/10" />
                <div className="flex-1 space-y-2">
                  <div className="h-4 w-1/4 rounded bg-foreground/10" />
                  <div className="flex gap-2">
                    <div className="h-3 w-1/6 rounded bg-foreground/10" />
                    <div className="h-3 w-1/8 rounded bg-foreground/10" />
                  </div>
                </div>
              </Skeleton>
            ))}
          </div>
        )}
      >
        {scannedLocal.length === 0 ? (
        <div className="flex flex-col items-center gap-3 py-24 text-center text-muted-foreground">
          <Box className="h-10 w-10 opacity-30" />
          <p className="text-sm">{search ? t('instances.noMatch') : t('instances.noVersionDetected')}</p>
          <p className="text-xs text-muted-foreground/70">{t('instances.needVersionsFolder')}</p>
          {currentDir && (
            <Button
              variant="outline"
              size="sm"
              className="mt-1 gap-1.5"
              onClick={() => void doScan(currentDir)}
              disabled={scanning}
            >
              <RotateCw className="h-3 w-3" />
              {t('instances.rescan')}
            </Button>
          )}
        </div>
      ) : (
        <div className="space-y-6">
          {scannedLocal.length > 0 && (viewMode === 'grid' ? (
          <div ref={gridAnimRef} className="grid grid-cols-2 gap-4 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 [@media(max-height:560px)]:gap-2">
            {filtered.map((v, vi) => {
              const cardKey = listKeyOf(v, vi)
              const revealed = touchMode && revealedCard === cardKey
              return (
              <ContextMenu key={cardKey} items={buildInstanceContextItems(v)}>
                <div data-key={cardKey} data-card-key={cardKey} className={cn("group glass-surface relative flex cursor-pointer flex-col items-center rounded-xl border bg-card p-5 text-center anim-row hover:border-primary/30 hover:shadow-lg hover:shadow-primary/5 [@media(max-height:560px)]:p-3", revealed && 'border-primary/40 shadow-md')} onClick={() => { if (touchMode && !revealed) { setRevealedCard(cardKey); return } openVersionSettings(v) }}>
                <InstanceIcon icon={getInstanceForVersion(v)?.icon ?? null} iconData={getInstanceForVersion(v)?.iconData ?? null} loader={getLoadersForVersion(v)[0]?.type} className="mb-3 h-16 w-16 rounded-2xl [@media(max-height:560px)]:mb-2 [@media(max-height:560px)]:h-12 [@media(max-height:560px)]:w-12" />
                <h3 className="w-full truncate text-sm font-medium leading-tight">{matchKeyOf(v)}</h3>
                {getInstanceForVersion(v)?.remark && (
                  <p className="mt-0.5 w-full truncate text-xs text-muted-foreground italic">{getInstanceForVersion(v)!.remark}</p>
                )}
                <div className="mt-1 flex flex-wrap justify-center gap-1">
                  {getLoadersForVersion(v).length > 0 ? (
                    getLoadersForVersion(v).map((l) => (
                      <span key={l.type} className={cn('inline-flex items-center rounded-full border px-1.5 py-0.5 text-3xs font-medium', LOADER_COLORS[l.type] || 'text-muted-foreground bg-muted border-border')}>{l.type}</span>
                    ))
                  ) : (
                    <span className={cn('inline-flex items-center rounded-full border px-1.5 py-0.5 text-3xs font-medium', LOADER_COLORS.Vanilla)}>Vanilla</span>
                  )}
                </div>
                <div className="mt-2 flex items-center gap-1 text-2xs text-muted-foreground/70">
                  <span className={cn('inline-flex items-center gap-0.5 rounded px-1.5 py-0.5 text-3xs font-medium', v.state === 'Available' ? 'bg-emerald-500/15 text-emerald-400' : 'bg-amber-500/15 text-amber-400')}>
                    {v.state === 'Available' ? <Check className="h-2.5 w-2.5" /> : <TriangleAlert className="h-2.5 w-2.5" />}
                    {v.state === 'Available' ? t('instances.available') : t('instances.unavailable')}
                  </span>
                </div>
                <div className={cn('absolute inset-0 flex flex-col items-center justify-center gap-2 rounded-xl bg-background/70 backdrop-blur-sm transition-opacity', touchMode ? (revealed ? 'opacity-100' : 'pointer-events-none opacity-0') : 'pointer-events-none opacity-0 group-hover:pointer-events-auto group-hover:opacity-100')} onClick={(e) => e.stopPropagation()}>
                    <Tooltip content={t('instances.launch')}>
                    <Button className="h-10 w-10 rounded-full bg-primary text-primary-foreground shadow-lg shadow-primary/30 hover:bg-primary/90" onClick={(e) => { e.stopPropagation(); handleLaunch(v) }}>
                      <Play className="h-5 w-5" />
                    </Button>
                  </Tooltip>
                  <div className="flex items-center gap-1">
                    <Tooltip content={t('instances.settings')}>
                      <Button size="icon" variant="ghost" className="h-8 w-8 text-foreground/70 hover:bg-accent hover:text-foreground" onClick={(e) => { e.stopPropagation(); openVersionSettings(v) }}><Settings className="h-3.5 w-3.5" /></Button>
                    </Tooltip>
                    <Tooltip content={t('instances.groups')}>
                      <Button size="icon" variant="ghost" className="h-8 w-8 text-foreground/70 hover:bg-accent hover:text-foreground" onClick={(e) => { e.stopPropagation(); setAssignGroupVersion(v) }}><Layers className="h-3.5 w-3.5" /></Button>
                    </Tooltip>
                    {(() => { const inst = getInstanceForVersion(v); return (
                      <Tooltip content={inst && defaultInstanceId === inst.id ? t('instances.unpin') : t('instances.pinToHome')}>
                        <Button size="icon" variant="ghost" className="h-8 w-8 text-foreground/70 hover:bg-accent hover:text-foreground" onClick={(e) => { e.stopPropagation(); handleToggleDefault(v) }}>
                          <Star className={cn('h-3.5 w-3.5', inst && defaultInstanceId === inst.id && 'text-yellow-400')} />
                        </Button>
                      </Tooltip>
                    )})()}
                    <Tooltip content={t('instances.openFolder')}>
                      <Button size="icon" variant="ghost" className="h-8 w-8 text-foreground/70 hover:bg-accent hover:text-foreground" onClick={(e) => { e.stopPropagation(); openFolder(`${currentDir.replace(/[/\\]+$/, '').replace(/\\/g, '/')}/versions/${matchKeyOf(v)}`).catch(() => {}) }}><FolderOpen className="h-3.5 w-3.5" /></Button>
                    </Tooltip>
                  </div>
                  </div>
                </div>
              </ContextMenu>
              )
            })}
          </div>
        ) : (
          <div ref={listAnimRef} className="space-y-3">
            {filtered.map((v, vi) => {
              const cardKey = listKeyOf(v, vi)
              const revealed = touchMode && revealedCard === cardKey
              return (
              <ContextMenu key={cardKey} items={buildInstanceContextItems(v)}>
                <div data-key={cardKey} data-card-key={cardKey} className={cn("group glass-surface flex items-center gap-4 rounded-xl border bg-card px-5 py-4 anim-row hover:border-primary/30 hover:shadow-sm", revealed && 'border-primary/40')} onClick={(e) => { if (!touchMode) return; if ((e.target as HTMLElement).closest('button')) return; setRevealedCard(revealed ? null : cardKey) }}>
                <InstanceIcon icon={getInstanceForVersion(v)?.icon ?? null} iconData={getInstanceForVersion(v)?.iconData ?? null} loader={getLoadersForVersion(v)[0]?.type} className="h-12 w-12 shrink-0 rounded-xl" />
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <h3 className="truncate text-sm font-medium">{matchKeyOf(v)}</h3>
                    {getLoadersForVersion(v).length > 0 ? (
                      getLoadersForVersion(v).map((l) => (
                        <span key={l.type} className={cn('inline-flex items-center rounded-full border px-1.5 py-0.5 text-3xs font-medium shrink-0', LOADER_COLORS[l.type] || 'text-muted-foreground bg-muted border-border')}>{l.type}</span>
                      ))
                    ) : (
                      <span className={cn('inline-flex items-center rounded-full border px-1.5 py-0.5 text-3xs font-medium shrink-0', LOADER_COLORS.Vanilla)}>Vanilla</span>
                    )}
                    <span className={cn('inline-flex items-center gap-0.5 rounded px-1.5 py-0.5 text-3xs font-medium', v.state === 'Available' ? 'bg-emerald-500/15 text-emerald-400' : 'bg-amber-500/15 text-amber-400')}>
                      {v.state === 'Available' ? <Check className="h-2.5 w-2.5" /> : <TriangleAlert className="h-2.5 w-2.5" />}
                    {v.state === 'Available' ? t('instances.available') : t('instances.unavailable')}
                    </span>
                    </div>
                    <div className="mt-0.5 flex items-center gap-3 text-xs text-muted-foreground">
                    {getLoadersForVersion(v).filter((l) => l.version).length > 0 && (
                      <span className="flex items-center gap-1">
                        <Tag className="h-3 w-3" />
                        {getLoadersForVersion(v).filter((l) => l.version).map((l) => l.version).join(', ')}
                      </span>
                    )}
                    <span className="flex items-center gap-1">
                      <Calendar className="h-3 w-3" />
                      {v.gameVersion}
                    </span>
                  </div>
                </div>
                <div className={cn('flex shrink-0 items-center gap-1 transition-opacity', touchMode ? (revealed ? 'opacity-100' : 'pointer-events-none opacity-0') : 'opacity-0 group-hover:opacity-100')}>
                  <Tooltip content={t('instances.launch')}>
                    <Button size="icon" variant="ghost" className="h-8 w-8" onClick={() => handleLaunch(v)}>
                      <Play className="h-4 w-4" />
                    </Button>
                  </Tooltip>
                  <Tooltip content={t('instances.settings')}>
                    <Button size="icon" variant="ghost" className="h-8 w-8" onClick={() => openVersionSettings(v)}><Settings className="h-3.5 w-3.5" /></Button>
                  </Tooltip>
                  <Tooltip content={t('instances.groups')}>
                    <Button size="icon" variant="ghost" className="h-8 w-8" onClick={() => setAssignGroupVersion(v)}><Layers className="h-3.5 w-3.5" /></Button>
                  </Tooltip>
                  {(() => { const inst = getInstanceForVersion(v); return (
                    <Tooltip content={inst && defaultInstanceId === inst.id ? t('instances.unpin') : t('instances.pinToHome')}>
                      <Button size="icon" variant="ghost" className="h-8 w-8" onClick={() => handleToggleDefault(v)}>
                        <Star className={cn('h-3.5 w-3.5', inst && defaultInstanceId === inst.id && 'text-yellow-400')} />
                      </Button>
                    </Tooltip>
                  )})()}
                   <Tooltip content={t('instances.openFolder')}>
                        <Button size="icon" variant="ghost" className="h-8 w-8" onClick={() => openFolder(`${currentDir.replace(/[/\\]+$/, '').replace(/\\/g, '/')}/versions/${matchKeyOf(v)}`).catch(() => {})}><FolderOpen className="h-3.5 w-3.5" /></Button>
</Tooltip>
                 </div>
               </div>
              </ContextMenu>
              )
            })}
          </div>
        ))}
        </div>
        )}
      </ContentTransition>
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
        onReauth={async () => {
          try {
            const list = await loadAccounts(true)
            const def = list.find((a) => a.isDefault)
            if (def) {
              try {
                await deleteAccount(def.uuid)
              } catch (e) {
                // 仅当账号已不存在（确认 404）时忽略；其它失败（网络/临时 API 错误）需上报，
                // 避免过期凭据残留并允许添加重复账号。
                if (e instanceof ApiError && e.status === 404) {
                  /* 账号已不存在，继续重新登录 */
                } else {
                  notify(
                    t('dialogs.common.deleteFailed', {
                      error: e instanceof ApiError ? e.displayMessage : t('dialogs.common.unknownError'),
                    }),
                    'error',
                  )
                  return
                }
              }
            }
          } catch (e) {
            notify(
              t('dialogs.common.deleteFailed', {
                error: e instanceof ApiError ? e.displayMessage : t('dialogs.common.unknownError'),
              }),
              'error',
            )
            return
          }
          navigate('/accounts?add=microsoft')
        }}
      />
      <ImportDialog
        open={importOpen}
        onClose={() => setImportOpen(false)}
        gameDir={loadSettings().gameDir || currentDir}
        versionIsolation={loadSettings().versionIsolation !== false}
      />
      <ManageGroupsDialog
        open={manageGroupsOpen}
        groups={groups}
        colors={GROUP_COLORS}
        groupCounts={groupCounts}
        onClose={() => setManageGroupsOpen(false)}
        onCreate={handleCreateGroup}
        onRename={handleRenameGroup}
        onDelete={handleDeleteGroup}
      />
      <AssignGroupDialog
        version={assignGroupVersion}
        groups={groups}
        instance={assignGroupVersion ? getInstanceForVersion(assignGroupVersion) : undefined}
        onClose={() => setAssignGroupVersion(null)}
        onToggle={handleAssignGroup}
      />
      </PageShell>
    )
  }

/** 选中态高亮环：1.5px 底色间隙 + 中性前景色描边（刻意避开品牌绿，防止与绿色系配色混淆） */
const SWATCH_RING_SELECTED = '0 0 0 1.5px hsl(var(--popover)), 0 0 0 3px hsl(var(--foreground) / 0.8)'
const SWATCH_RING_IDLE = '0 0 0 1px hsl(var(--foreground) / 0.14)'

/** 分组色板：圆点尺寸统一 h-4/w-4，外层 20px 热区保证可点击性，选中态用细环而非重描边 */
function GroupColorPicker({ colors, value, onChange, className }: {
  colors: string[]
  value: string
  onChange: (color: string) => void
  className?: string
}) {
  const { t } = useI18n()
  return (
    <div className={cn('flex items-center gap-1', className)}>
      {colors.map((c) => {
        const selected = c === value
        return (
          <button
            key={c}
            type="button"
            aria-label={`${t('instances.groupColor')} ${c}`}
            aria-pressed={selected}
            onClick={() => onChange(c)}
            className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full outline-none focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-foreground/60"
          >
            <span
              className={cn('h-4 w-4 rounded-full transition-[opacity,transform] duration-150', selected ? 'opacity-100' : 'opacity-70 hover:scale-110 hover:opacity-100')}
              style={{ backgroundColor: c, boxShadow: selected ? SWATCH_RING_SELECTED : SWATCH_RING_IDLE }}
            />
          </button>
        )
      })}
    </div>
  )
}

/** 管理自定义分组弹窗：创建 / 原位改名改色 / 删除（内联二次确认，不起二级弹窗） */
function ManageGroupsDialog({ open, groups, colors, groupCounts, onClose, onCreate, onRename, onDelete }: {
  open: boolean
  groups: InstanceGroup[]
  colors: string[]
  groupCounts?: Record<string, number>
  onClose: () => void
  onCreate: (name: string, color: string) => void | Promise<void>
  onRename: (id: string, name: string, color: string) => void | Promise<void>
  onDelete: (id: string) => void | Promise<void>
}) {
  const { t } = useI18n()
  const [name, setName] = useState('')
  const [color, setColor] = useState(colors[0] ?? '#22d3ee')
  const [editingId, setEditingId] = useState<string | null>(null)
  const [editName, setEditName] = useState('')
  const [editColor, setEditColor] = useState('')
  const [pendingDeleteId, setPendingDeleteId] = useState<string | null>(null)
  const [deletingGroup, setDeletingGroup] = useState<string | null>(null)
  const nameInputRef = useRef<HTMLInputElement>(null)
  const editInputRef = useRef<HTMLInputElement>(null)

  // 打开时重置瞬时状态；colors 为模块级常量，引用稳定，不会在父级重渲染时清掉正在输入的内容
  useEffect(() => {
    if (open) {
      setName('')
      setColor(colors[0] ?? '#22d3ee')
      setEditingId(null)
      setPendingDeleteId(null)
    }
  }, [open, colors])

  // 进入编辑态：聚焦并全选原名，可直接覆盖输入
  useEffect(() => {
    if (!editingId) return
    const el = editInputRef.current
    if (!el) return
    el.focus()
    el.select()
  }, [editingId])

  /** 与后端 GROUP_NAME_EXISTS 同规则（ASCII 大小写不敏感）的重名预检，避免提交后才报错 */
  function isDuplicate(value: string, excludeId?: string) {
    const v = value.trim().toLowerCase()
    return v.length > 0 && groups.some((g) => g.id !== excludeId && g.name.toLowerCase() === v)
  }

  const newName = name.trim()
  const canCreate = newName.length > 0 && !isDuplicate(newName)
  const editedName = editName.trim()
  const canSave = editedName.length > 0 && !isDuplicate(editedName, editingId ?? undefined)

  function startEdit(g: InstanceGroup) {
    setPendingDeleteId(null)
    setEditingId(g.id)
    setEditName(g.name)
    setEditColor(g.color)
  }

  async function submitCreate() {
    if (!canCreate) return
    await onCreate(newName, color)
    setName('')
    nameInputRef.current?.focus()
  }

  async function commitEdit(g: InstanceGroup) {
    if (!canSave) return
    await onRename(g.id, editedName, editColor)
    setEditingId(null)
  }

  async function confirmDelete(id: string) {
    setDeletingGroup(id)
    setPendingDeleteId(null)
    await onDelete(id)
    setDeletingGroup(null)
  }

  return (
    <Dialog open={open} onClose={onClose}>
      <DialogHeader onClose={onClose}>
        <DialogTitle className="flex items-center gap-2">
          <Layers className="h-4 w-4 text-muted-foreground" />
          {t('instances.manageGroups')}
        </DialogTitle>
      </DialogHeader>

      <DialogBody className="space-y-4">
        {/* 创建区：名称 + 颜色 + 主按钮收进同一个容器，视觉上是一件事 */}
        <div className="space-y-3 rounded-lg border bg-muted/20 p-4">
          <Input
            ref={nameInputRef}
            value={name}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault()
                void submitCreate()
              }
            }}
            placeholder={t('instances.groupNamePlaceholder')}
            aria-invalid={newName.length > 0 && !canCreate || undefined}
          />
          {newName.length > 0 && !canCreate && (
            <p className="-mt-2 text-xs text-destructive">{t('instances.groupNameDuplicate')}</p>
          )}
          <div className="flex items-center justify-between gap-3">
            <div className="flex min-w-0 items-center gap-2.5">
              <span className="shrink-0 text-xs text-muted-foreground">{t('instances.groupColor')}</span>
              <GroupColorPicker colors={colors} value={color} onChange={setColor} />
            </div>
            <Button size="sm" className="shrink-0" disabled={!canCreate} onClick={() => void submitCreate()}>
              {t('instances.createGroup')}
            </Button>
          </div>
        </div>

        {/* 已有分组：标题带数量，高度自适应，超出仅列表内部滚动 */}
        <div className="flex min-h-0 flex-col gap-2">
          <div className="flex items-center justify-between px-0.5">
            <p className="text-xs font-medium uppercase tracking-widest text-muted-foreground/70">
              {t('instances.existingGroups')}
            </p>
            {groups.length > 0 && (
              <span className="text-xs tabular-nums text-muted-foreground/60">{groups.length}</span>
            )}
          </div>

          {groups.length === 0 ? (
            <div className="flex flex-col items-center gap-1 rounded-lg border border-dashed px-4 py-6 text-center">
              <FolderPlus className="h-4 w-4 text-muted-foreground/40" />
              <p className="text-xs text-muted-foreground">{t('instances.noGroups')}</p>
              <p className="text-2xs leading-relaxed text-muted-foreground/60">{t('instances.noGroupsHint')}</p>
            </div>
          ) : (
            <ul className="scroll-fade-mask max-h-menu-sm space-y-1 overflow-y-auto pr-1">
              {groups.map((g) => {
                const count = groupCounts?.[g.id] ?? 0
                const editing = editingId === g.id
                const pending = pendingDeleteId === g.id
                return (
                  <li key={g.id} className="animate-in slide-up">
                    {editing ? (
                      <div className="rounded-lg border border-primary/25 bg-accent/50 p-2.5">
                        <div className="flex items-center gap-2">
                          <Input
                            ref={editInputRef}
                            value={editName}
                            onChange={(e) => setEditName(e.target.value)}
                            onKeyDown={(e) => {
                              if (e.key === 'Enter') {
                                e.preventDefault()
                                void commitEdit(g)
                              } else if (e.key === 'Escape') {
                                // 仅退出编辑态，不要把 Escape 冒泡给 Dialog 关掉整个弹窗
                                e.preventDefault()
                                e.stopPropagation()
                                setEditingId(null)
                              }
                            }}
                            className="h-8 min-w-0 flex-1 text-sm"
                          />
                          <Button size="sm" className="h-8 shrink-0" disabled={!canSave} onClick={() => void commitEdit(g)}>
                            {t('common.save')}
                          </Button>
                          <Button size="sm" variant="ghost" className="h-8 shrink-0" onClick={() => setEditingId(null)}>
                            {t('common.cancel')}
                          </Button>
                        </div>
                        {editedName.length > 0 && !canSave && (
                          <p className="mt-1.5 text-xs text-destructive">{t('instances.groupNameDuplicate')}</p>
                        )}
                        <GroupColorPicker colors={colors} value={editColor} onChange={setEditColor} className="mt-2" />
                      </div>
                    ) : (
                      <div
                        role="button"
                        tabIndex={0}
                        aria-label={t('common.edit')}
                        onClick={() => startEdit(g)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter' || e.key === ' ') {
                            e.preventDefault()
                            startEdit(g)
                          }
                        }}
                        className={cn(
                          'group/row flex w-full cursor-pointer items-center gap-2.5 rounded-lg border border-transparent px-2.5 py-2 outline-none transition-colors',
                          'hover:border-border hover:bg-accent/60 focus-visible:border-primary/40 focus-visible:bg-accent/60',
                          pending && 'border-destructive/30 bg-destructive/5',
                        )}
                      >
                        <span className="h-3 w-3 shrink-0 rounded-full ring-1 ring-inset ring-border/60" style={{ backgroundColor: g.color }} />
                        <span className="min-w-0 flex-1 truncate text-sm font-medium">{g.name}</span>
                        {count > 0 && (
                          <Tooltip content={t('instances.groupInstanceCount', { count })}>
                            <span className="shrink-0 rounded-md bg-muted px-1.5 py-0.5 text-2xs tabular-nums text-muted-foreground">{count}</span>
                          </Tooltip>
                        )}
                        {pending ? (
                          <div className="animate-in fade-in flex shrink-0 items-center gap-1.5">
                            <span className="whitespace-nowrap text-xs text-muted-foreground">{t('instances.confirmDeleteGroup')}</span>
                            <Button size="sm" variant="ghost" className="h-7 px-2 text-xs" onClick={(e) => { e.stopPropagation(); setPendingDeleteId(null) }}>
                              {t('common.cancel')}
                            </Button>
                            <Button size="sm" variant="destructive" className="h-7 px-2.5 text-xs" onClick={(e) => { e.stopPropagation(); void confirmDelete(g.id) }}>
                              {t('common.delete')}
                            </Button>
                          </div>
                        ) : (
                          <div className="flex shrink-0 items-center gap-0.5 opacity-60 transition-opacity group-hover/row:opacity-100 group-focus-within/row:opacity-100">
                            <Tooltip content={t('common.edit')}>
                              <Button size="icon" variant="ghost" className="h-7 w-7 text-muted-foreground" onClick={(e) => { e.stopPropagation(); startEdit(g) }}>
                                <Pencil className="h-3.5 w-3.5" />
                              </Button>
                            </Tooltip>
                            <Tooltip content={t('common.delete')}>
                              <Button size="icon" variant="ghost" className="h-7 w-7 text-muted-foreground hover:text-destructive" onClick={(e) => { e.stopPropagation(); setPendingDeleteId(g.id); setEditingId(null) }}>
                                <MorphActionIcon active={deletingGroup === g.id} busy={RotateCwData} rest={Trash2Data} className="h-3.5 w-3.5" />
                              </Button>
                            </Tooltip>
                          </div>
                        )}
                      </div>
                    )}
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      </DialogBody>
    </Dialog>
  )
}

/** 快捷分配分组弹窗：实例可加入多个自定义分组 */
function AssignGroupDialog({ version, groups, instance, onClose, onToggle }: {
  version: ScannedVersion | null
  groups: InstanceGroup[]
  instance: GameInstance | undefined
  onClose: () => void
  onToggle: (v: ScannedVersion, groupId: string) => void
}) {
  const { t } = useI18n()
  const selected = new Set(instance?.customGroupIds ?? [])

  return (
    <Dialog open={!!version} onClose={onClose}>
      <DialogHeader onClose={onClose}>
        <DialogTitle className="flex items-center gap-2">
          <Layers className="h-4 w-4 text-muted-foreground" />
          {t('instances.groups')}
        </DialogTitle>
      </DialogHeader>
      <DialogBody className="space-y-3">
        <p className="truncate text-sm font-medium">{version ? matchKeyOf(version) : ''}</p>
        {groups.length === 0 ? (
          <p className="py-4 text-center text-xs text-muted-foreground">{t('instances.noGroups')}</p>
        ) : (
          <div className="flex flex-wrap gap-2">
            {groups.map((g) => {
              const active = selected.has(g.id)
              return (
                <button
                  key={g.id}
                  type="button"
                  onClick={() => version && onToggle(version, g.id)}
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
      </DialogBody>
    </Dialog>
  )
}
