// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useState, useEffect, useCallback, useRef } from 'react'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faGithub, faJava } from '@fortawesome/free-brands-svg-icons'
import { ArrowUp, BookOpen, Boxes, Bot, Bug, Check, CheckCircle2, ChevronRight, Cloud, Coffee, Database, Download, ExternalLink, FileText, Film, Folder, FolderOpen, Globe, Heart, Image, Info, Key, Loader2, Minus, Monitor, Palette, PanelLeft, Plus, Puzzle, Rocket, RotateCw, Scale, Search, Server, Settings as SettingsIcon, ShieldHalf, SlidersHorizontal, Tag, Trash2, TriangleAlert, Users, Zap } from 'lucide-react'
import { ArrowUp as ArrowUpData, ChevronDown as ChevronDownData, ChevronRight as ChevronRightData, RotateCw as RotateCwData, Search as SearchData, Trash2 as Trash2Data, Zap as ZapData } from 'lucide'
import { MorphActionIcon } from '../components/MorphActionIcon.tsx'
import { CopyActionIcon } from '../components/CopyActionIcon.tsx'
import { MorphIcon } from 'morphicons/react'
import { Button } from '../components/ui'
import { Input } from '../components/ui'
import { Label } from '../components/ui'
import { Dialog, DialogHeader, DialogTitle, DialogBody, DialogFooter } from '../components/ui'
import { Badge } from '../components/ui'
import { Separator } from '../components/ui'
import { Select, SelectOption } from '../components/ui'
import { Tooltip } from '../components/ui'
import { Tabs, TabContent } from '../components/ui'
import { Switch } from '../components/ui'
import { PageHeader } from '../components/PageHeader.tsx'
import { PageShell } from '../components/PageShell.tsx'
import { SettingRow, SettingSection } from '../components/settings/SettingRow.tsx'
import { SidebarOrderSection } from '../components/settings/SidebarOrderSection.tsx'
import RelayNodesSection from '../components/settings/RelayNodesSection.tsx'
import DebugTab from '../components/DebugTab.tsx'
import DeepLinkSection from '../components/DeepLinkSection.tsx'
import LogTab from '../components/LogTab.tsx'
import ToolboxTab from '../components/ToolboxTab.tsx'
import SyncTab from '../components/SyncTab.tsx'
import PluginStoreTab from '../components/PluginStoreTab.tsx'
import LicenseActivationDialog from '../components/LicenseActivationDialog.tsx'
import { fetchLicenseStatus, getCachedLicenseStatus } from '../api/license.ts'
import { fetchUpdatePlan, clearPendingInstall as clearPendingUpdateInstall, type UpdatePlan } from '../api/update.ts'
import { exportAccountBackup, importAccountBackup } from '../api/account.ts'
import { isDevBuild, resolveChannel, trainLabelKey, trainOf, channelTrainOf, UPDATE_CHANNEL_KEY } from '../lib/updateChannel.ts'
import type { LicenseStatus } from '../api/license.ts'
import UpdateDialog from '../components/UpdateDialog.tsx'
import { useUpdaterStore } from '../stores/updaterStore.ts'
import { useDebug } from '../components/DebugContext.tsx'
import { useMessageBox } from '../components/ui'
import { useExpandAnimation, useAnimatedList } from '../hooks/useGsapAnimations.ts'
import { useI18n } from '../i18n/index.tsx'
import { LANGS } from '../i18n/lang.ts'
import type { LangChoice } from '../i18n/lang.ts'
import { cn } from '../lib/utils.ts'
import { memoryAutoMb, memorySliderMax, MEMORY_MIN_MB, MEMORY_STEP_MB } from '../lib/memory.ts'
import { normalizeHex, THEME_COLOR_MODE_BACKGROUND } from '../lib/themeColor.ts'
import { applySettingsToDom } from '../lib/applySettingsToDom.ts'
import { logError, logWarn } from '../lib/frontendLog.ts'
import { MEDIA_PLAYBACK_SUPPORTED } from '../lib/mediaSupport.ts'
import type { SystemInfo, JavaDownloadVendorInfo, DownloadTask } from '../types/index.ts'
import {
  addCustomJavaRuntime,
  removeCustomJavaRuntime,
  getJavaDownloadCatalog,
  startJavaDownload,
} from '../api/java.ts'
import { getRuntimes, addRuntime, removeRuntime, scanRuntimes, loadCustomRuntimes, useJavaRuntimes } from '../stores/javaStore.ts'
import { addTask } from '../stores/downloadStore.ts'
import { getSystemInfo } from '../api/system.ts'
import { ApiError, get, apiFetch, apiUrl } from '../api/client.ts'
import { invoke } from '@tauri-apps/api/core'
import { openUrl, revealItemInDir, openPath } from '@tauri-apps/plugin-opener'
import { DEFAULT_SETTINGS, saveSettings as apiSaveSettings, loadSettings as apiLoadSettings, getSettings, onSettingsChange, clearCache, clearCurseForgeCache, clearNeoForgeCache, clearFtbCache, clearModsListCache, clearModUpdatesCache, clearModpackTemp, getCacheStats, setDataDir, getSystemFonts, openFolder, getBackgroundsDir } from '../api/settings.ts'
import type { CacheStats, CacheDirStats } from '../api/settings.ts'
import { cacheInvalidate } from '../lib/simple-cache.ts'
import type { AppSettings } from '../api/settings.ts'
import { FILE_NAMING_OPTIONS } from '../lib/download-naming.ts'
import { APP_INFO, CONTRIBUTORS, DEPENDENCIES, BACKEND_DEPENDENCIES, SERVICES, LICENSE, REPOSITORY_URL, REFERENCE_PROJECTS, USER_AGREEMENT_URL } from '../constants/credits.ts'
import type { Dependency } from '../constants/credits.ts'
import { LegalDialog } from '../components/LegalDialog.tsx'
import { PrivacyDialog } from '../components/PrivacyDialog.tsx'
import { fetchSponsors, type Sponsor } from '../api/sponsors.ts'
import { resolveIsAndroid, IS_ANDROID_BUILD } from '../lib/platform.ts'
import { listRenderers, readInstalledRenderer, readInstalledRenderers, rendererLabel, saveInstalledRenderer } from '../api/renderers.ts'
import type { InstalledRenderer } from '../api/renderers.ts'
import RendererDownloadDialog from '../components/RendererDownloadDialog.tsx'
import { AnniversarySetting } from '../components/Anniversary.tsx'

const CATEGORIES = [
  { id: 'launcher', icon: Rocket },
  { id: 'java', icon: Coffee },
  { id: 'plugins', icon: Puzzle },
  { id: 'sync', icon: Cloud },
  { id: 'appearance', icon: Palette },
  { id: 'toolbox', icon: Download },
  { id: 'logs', icon: FileText },
  { id: 'about', icon: Info },
  { id: 'debug', icon: Bug },
] as const

/** 主题色默认值（未设置时回落到 CSS 默认绿，仅用于取色器占位显示）。 */
const DEFAULT_THEME_COLOR = '#22c55e'
/** 预设主题色板（默认绿 + Catppuccin Mocha）。 */
const THEME_COLOR_PRESETS: { value: string; label: string }[] = [
  { value: '#22c55e', label: 'Green' },
  { value: '#89b4fa', label: 'Blue' },
  { value: '#cba6f7', label: 'Mauve' },
  { value: '#fab387', label: 'Peach' },
  { value: '#f38ba8', label: 'Red' },
  { value: '#94e2d5', label: 'Teal' },
  { value: '#f5c2e7', label: 'Pink' },
  { value: '#f9e2af', label: 'Yellow' },
]
const THEME_PRESETS: { value: AppSettings['themePreset']; label: string }[] = [
  { value: 'latte', label: 'Catppuccin Latte' },
  { value: 'frappe', label: 'Catppuccin Frappé' },
  { value: 'macchiato', label: 'Catppuccin Macchiato' },
  { value: 'mocha', label: 'Catppuccin Mocha' },
]

// 关于页 credits 数据 → i18n key 映射（credits.ts 数据对象保持中文，渲染处查表翻译）
const SERVICE_DESC_KEYS: Record<string, string> = {
  Modrinth: 'settings.about.serviceModrinth',
  CurseForge: 'settings.about.serviceModrinth',
  FTB: 'settings.about.serviceModpack',
  bangbang93: 'settings.about.serviceBmclapi',
  mcmod: 'settings.about.serviceMcmod',
  'Minecraft官网': 'settings.about.serviceMinecraft',
  xphost008: 'settings.about.refLaunchFlow',
  '吸管解说': 'settings.about.serviceStrawxgDesc',
  OakChaser: 'settings.about.serviceOakChaserDesc',
  '飘飘白云': 'settings.about.servicePiaoPiaoBaiYunDesc',
  ECLTeam: 'settings.about.serviceEclTeamDesc',
  '所有为启动器提供反馈的人': 'settings.about.serviceAllContributorsDesc',
}
const SERVICE_NAME_KEYS: Record<string, string> = {
  Modrinth: 'settings.about.serviceModrinthName',
  CurseForge: 'settings.about.serviceCurseForgeName',
  FTB: 'settings.about.serviceFtbName',
  bangbang93: 'settings.about.serviceBmclapiName',
  mcmod: 'settings.about.serviceMcmodName',
  'Minecraft官网': 'settings.about.serviceMinecraftName',
  xphost008: 'settings.about.serviceXphost008Name',
  '所有为启动器提供反馈的人': 'settings.about.serviceAllContributorsName',
}
const REF_DESC_KEYS: Record<string, string> = {
  HMCL: 'settings.about.refVersionCheck',
  ProjBobcat: 'settings.about.refModloaderInstaller',
  'PCL-CE': 'settings.about.refModCnData',
}
const DEP_CATEGORY_KEYS: Record<string, string> = {
  'Rust 后端运行时': 'settings.about.depBackendRuntime',
  '核心库': 'settings.about.depCoreLibraries',
  '核心框架': 'settings.about.depCoreFramework',
  'UI 组件': 'settings.about.depUiComponents',
  '样式与工具': 'settings.about.depStylesTools',
  '动画': 'settings.about.depAnimation',
  '渲染与展示': 'settings.about.depRendering',
}

/**
 * 单个依赖分类。展开动画是 hook，必须落在组件实例上；在 map 回调里调用
 * 会让分类数量变化时 hook 顺序错乱。
 */
function DependencyCategory({
  category,
  deps,
  expanded,
  onToggle,
  variant,
}: {
  category: string
  deps: Dependency[]
  expanded: boolean
  onToggle: () => void
  variant: 'backend' | 'frontend'
}) {
  const { t } = useI18n()
  const expandRef = useExpandAnimation(expanded)
  return (
    <div>
      <button
        onClick={onToggle}
        className="flex w-full items-center justify-between rounded-lg px-3 py-2 text-sm font-medium hover:bg-accent"
      >
        <span>{t(DEP_CATEGORY_KEYS[category] ?? category)}</span>
        <div className="flex items-center gap-2">
          <Badge variant="secondary" className="h-5 text-[10px]">{deps.length}</Badge>
          <MorphIcon icon={expanded ? ChevronDownData : ChevronRightData} className="h-3 w-3 text-muted-foreground" spring="snappy" reducedMotion="user" />
        </div>
      </button>
      <div ref={expandRef} className="mt-1 space-y-1 pl-2">
        {variant === 'backend'
          ? deps.map((dep) => (
              <div
                key={dep.name}
                className={cn(
                  'flex w-full items-center justify-between rounded-lg px-3 py-1.5 text-xs',
                  dep.license === '自研' ? 'bg-primary/5' : 'hover:bg-accent'
                )}
              >
                <div className="flex items-center gap-2">
                  <span className="text-muted-foreground">{dep.name}</span>
                  {dep.license === '自研' && <Badge variant="outline" className="h-4 px-1 text-[9px] border-primary/30 text-primary">{t('settings.about.depInHouse')}</Badge>}
                </div>
                {dep.url.startsWith('http') ? (
                  <ExternalLink className="h-2.5 w-2.5 text-muted-foreground/50 cursor-pointer" onClick={() => openUrl(dep.url).catch(() => window.open(dep.url, '_blank'))} />
                ) : null}
              </div>
            ))
          : deps.map((dep) => (
              <button
                key={dep.name}
                onClick={() => openUrl(dep.url).catch(() => window.open(dep.url, '_blank'))}
                className="flex w-full items-center justify-between rounded-lg px-3 py-1.5 text-xs hover:bg-accent"
              >
                <span className="text-muted-foreground">{dep.name}</span>
                <div className="flex items-center gap-2">
                  <span className="text-muted-foreground/70">{dep.license}</span>
                  <ExternalLink className="h-2.5 w-2.5 text-muted-foreground/50" />
                </div>
              </button>
            ))}
      </div>
      <Separator className="my-1" />
    </div>
  )
}

/**
 * 保存设置并同步应用 UI 副作用。
 *
 * 返回落盘 Promise，让需要「先存完再做事」的调用方可以等待（联机节点区：
 * 保存后立刻 reload，不等就可能让后端读到旧 settings.json）。此前是
 * fire-and-forget，调用方 `await` 无效。
 */
function saveSettings(settings: AppSettings, throwOnError = false): Promise<void> {
  const persisted = apiSaveSettings(settings, { throwOnError })
  // 与 App.tsx 的 onSettingsChange 共用同一实现（#238）：此前两处各写一份，
  // 已经漂移到「animGpu 只在 App 设」——在设置页关掉 GPU 加速不会即时生效。
  applySettingsToDom(settings)
  window.dispatchEvent(new CustomEvent('qomicex-bg-change'))
  return persisted
}

/** 背景资源类型：按扩展名判定 */
function bgKind(name: string): 'video' | 'animation' | 'image' {
  const ext = name.split('?')[0].split('.').pop()?.toLowerCase() ?? ''
  if (['mp4', 'webm', 'mkv', 'ogv', 'ogg', 'mov'].includes(ext)) return 'video'
  if (['gif', 'webp', 'apng'].includes(ext)) return 'animation'
  return 'image'
}

/**
 * 背景预览缩略图：
 * - 视频：按索引逐个错峰挂载 `<video>` 渲染静态首帧（不自动播放、不循环）。
 *   一次创建 N 个解码管线会把弱机上的 WebView 顶住，所以每个隔 120ms 挂一个。
 * - 动图（GIF/APNG/WebP）：静态首帧 canvas，鼠标悬停时切换为 `<img>` 播放
 * - 静态图：直接 `<img>`
 */
function BackgroundPreview({ name, url, generation, index, className }: { name: string; url: string; generation: number; index: number; className?: string }) {
  const kind = bgKind(name)
  const [hover, setHover] = useState(false)
  const [videoFailed, setVideoFailed] = useState(false)
  // 逐个错峰挂载（第 N 个延迟 N×120ms）：不用 Math.min 封顶，否则索引 20 之后
  // 会在同一时刻一起挂载，弱机上又变成一次创建 N 个解码管线。
  const [armed, setArmed] = useState(false)
  const canvasRef = useRef<HTMLCanvasElement>(null)

  useEffect(() => {
    if (kind !== 'video') return
    setArmed(false)
    const timer = setTimeout(() => setArmed(true), index * 120)
    return () => clearTimeout(timer)
  }, [kind, url, generation, index])

  useEffect(() => {
    if (kind !== 'animation') return
    const img = new window.Image()
    img.onload = () => {
      const canvas = canvasRef.current
      if (!canvas) return
      canvas.width = img.naturalWidth || 1
      canvas.height = img.naturalHeight || 1
      canvas.getContext('2d')?.drawImage(img, 0, 0)
    }
    img.src = url
    return () => { img.onload = null }
  }, [kind, url])

  // 同名文件被替换后 url 不变：显式刷新会推进 generation，据此重试预览
  useEffect(() => { setVideoFailed(false) }, [url, generation])

  if (kind === 'video') {
    // 宿主没有可用的媒体后端时不挂解码器：WebKit 建管线失败会挂死整个窗口
    if (!MEDIA_PLAYBACK_SUPPORTED) {
      return (
        <div className={cn('relative flex items-center justify-center bg-muted/40', className)}>
          <Film className="h-4 w-4 text-muted-foreground" />
        </div>
      )
    }
    // 首帧缩略图直接由 <video> 渲染（`#t=0.1` 强制定位到第一帧，部分引擎
    // preload=metadata 下会黑屏）。这是唯一能把视频与视频区分开的信息，
    // 只做静态首帧，不自动播放；解码失败才退回图标。
    return (
      <div className={cn('relative flex items-center justify-center bg-muted/40', className)}>
        <Film className="absolute h-4 w-4 text-muted-foreground" />
        {armed && !videoFailed && (
          <video
            src={`${url}#t=0.1`}
            muted
            preload="metadata"
            playsInline
            onError={() => {
              setVideoFailed(true)
              logWarn('appearance.background.preview', new Error('背景预览无法解码'), { name })
            }}
            className="relative h-full w-full object-cover"
          />
        )}
      </div>
    )
  }
  if (kind === 'animation') {
    return hover
      ? <img src={url} alt={name} className={className} onMouseLeave={() => setHover(false)} />
      : <canvas ref={canvasRef} className={className} onMouseEnter={() => setHover(true)} />
  }
  return <img src={url} alt={name} className={className} />
}

function AboutTab({ sysInfo, licenseStatus, onOpenLicenseDialog, autoInstall, onAutoInstallChange, onUnlockDebug }: {
  sysInfo: SystemInfo | null
  licenseStatus: LicenseStatus | null
  onOpenLicenseDialog: () => void
  onUnlockDebug: () => void
  /**
   * 自动更新开关的当前值（由父级 `settings` state 下发，**不由本组件自己持有**）。
   *
   * 为什么必须走父级：父级 `update()` 会以 `{ ...settings, [key]: value }` 整体
   * 重建并落盘。若本组件只调 `saveSettings` 改 `updateAutoInstall`，父级的
   * `settings` 快照仍是旧值（父级并不订阅 `onSettingsChange`），用户之后改任何
   * 其他设置都会用旧快照把 `updateAutoInstall` 覆盖回去——自动安装被悄悄重新打开。
   */
  autoInstall: boolean
  onAutoInstallChange: (next: boolean) => void
}) {
  const [expandedDep, setExpandedDep] = useState<string | null>(null)
  const [updateState, setUpdateState] = useState<'idle' | 'checking' | 'available' | 'downloading' | 'installing' | 'uptodate' | 'error'>('idle')
  const [pendingUpdate, setPendingUpdate] = useState<UpdatePlan | null>(null)
  const [updateError, setUpdateError] = useState<string>()
  // 默认通道跟随已安装构建所属列车（beta 构建默认 beta），不再硬编码 stable。
  const [channel, setChannel] = useState(() => resolveChannel(APP_INFO.version) ?? 'stable')
  /**
   * 本会话内用户是否**显式**选过通道（区分 state 的真实选择与 `?? 'stable'` 占位）。
   * 见 `channelForCheck`。
   */
  const [channelChosen, setChannelChosen] = useState(false)
  const [licenseCopied, setLicenseCopied] = useState(false)
  const [updateDialogOpen, setUpdateDialogOpen] = useState(false)
  const [pendingRequired, setPendingRequired] = useState(false)
  const [legalDialogOpen, setLegalDialogOpen] = useState(false)
  const [privacyDialogOpen, setPrivacyDialogOpen] = useState(false)
  const [sponsors, setSponsors] = useState<Sponsor[]>([])
  const [sponsorsFailed, setSponsorsFailed] = useState(false)
  const isAndroid = resolveIsAndroid(sysInfo?.osName)
  const [installedRenderer, setInstalledRenderer] = useState<InstalledRenderer | null>(() => readInstalledRenderer())
  const [rendererLoading, setRendererLoading] = useState(false)
  const versionTapCount = useRef(0)
  const versionTapTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const handleVersionTap = () => {
    versionTapCount.current += 1
    if (versionTapTimer.current) clearTimeout(versionTapTimer.current)
    if (versionTapCount.current >= 8) {
      versionTapCount.current = 0
      onUnlockDebug()
      return
    }
    versionTapTimer.current = setTimeout(() => { versionTapCount.current = 0 }, 2000)
  }
  useEffect(() => () => {
    if (versionTapTimer.current) clearTimeout(versionTapTimer.current)
  }, [])
  /**
   * 「有可用更新」的唯一事实源（#147）：App.tsx 启动时的后台检查与本页「检查更新」
   * 都写入 store，本页更新行据此常驻提示。此前该事实只存在于 App 局部 state，
   * 用户点「下次再说」后设置页便无从得知有新版本。
   */
  const availableUpdate = useUpdaterStore((s) => s.available)
  const setUpdateAvailable = useUpdaterStore((s) => s.setAvailable)
  /**
   * 提示必须与**当前所选通道**一致。`guard_train_plan`（后端 `update.rs`）保证
   * `plan.channel` 恒等于**该次检查所用通道**，而切换选择器不会自动重新检查——
   * 若不加这层过滤，用户「发现 beta32 → 切到稳定版」后提示仍显示 beta32，点击
   * 还会打开 beta 的更新弹窗，等于绕过了 ADR-085「永不跨列车自动更新」。
   * `channel` 用 `channelTrainOf` 归一后再比（选择器是 `stable`，Train 是 `release`）；
   * 类型显式收窄出必存在的 `version`，供下面占位符使用。
   */
  const hintUpdate: (UpdatePlan & { version: string }) | null =
    availableUpdate?.version && channelTrainOf(channel) === (availableUpdate.channel ?? '')
      ? { ...availableUpdate, version: availableUpdate.version }
      : null
  const { t } = useI18n()

  useEffect(() => {
    fetchSponsors()
      .then(setSponsors)
      .catch(() => setSponsorsFailed(true))
  }, [])
  useEffect(() => {
    if (!isAndroid) return
    let cancelled = false
    setRendererLoading(true)
    listRenderers()
      .then((list) => {
        if (cancelled) return
        const local = readInstalledRenderer()
        const selectedId = getSettings().androidRenderer || 'ng-gl4es'
        const plugin = list.find((p) => p.plugin && p.renderer === selectedId)
        let next: InstalledRenderer | null = null
        if (plugin) {
          next = {
            renderer: plugin.renderer,
            version: plugin.version,
            abi: plugin.abi,
            license: plugin.license,
          }
        } else if (local) {
          const pkg = list.find((p) => p.renderer === local.renderer)
          if (pkg) {
            next = {
              ...local,
              version: pkg.version,
              abi: pkg.abi,
              license: pkg.license,
            }
          } else if (local.renderer !== 'mobileglues') {
            next = local
          }
        }
        if (next) saveInstalledRenderer(next)
        setInstalledRenderer(next)
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) setRendererLoading(false)
      })
    return () => { cancelled = true }
  }, [isAndroid])
  // 版本徽章按发布列车渲染。旧实现用 `/-/ && !includes('release')` 判定，
  // 会把正式版 `1.2.3-release5.0` 之外的所有带 `-` 版本都算 beta，
  // 且 alpha 显示"测试版"、裸版本（开发构建）显示"稳定版"。
  const installedTrain = trainOf(APP_INFO.version)
  const versionType = t(trainLabelKey(installedTrain))
  const devBuild = isDevBuild(APP_INFO.version)
  useEffect(() => {
    if (licenseStatus?.valid && licenseStatus?.channel === 'alpha') {
      setChannelAndSave('alpha')
    }
  }, [licenseStatus?.valid, licenseStatus?.channel])

  /**
   * 切换发布通道并**立即**持久化。
   *
   * 原先对 localStorage 写入做了 500ms 防抖（channelTimerRef）。但
   * `checkForUpdate` 经 `resolveChannel` → `storedChannel()` 读 localStorage 取通道，
   * 防抖会让「刚切通道就点检查更新」读到**旧**通道（实测：选中稳定版后同一同步块内
   * localStorage 仍是 beta，请求实际带 `channel=beta`）。后端 `guard_train_plan` 会把
   * `plan.channel` 盖成该旧列车，且 `channelSwitch` 按「已安装列车」而非「当前选择」
   * 计算 → 弹窗既不标注"切换通道"，用户点更新还完成了一次**无提示的跨列车安装**，
   * 正是 ADR-085 要拦的场景（#147 评审）。
   *
   * 同步写入让 localStorage 恒定等于选择器显示值，成为"当前通道"的唯一来源；
   * 一次 setItem 的成本可忽略（选择是离散的用户动作，非高频输入）。
   * 写入失败（隐私模式/配额）只丢持久化，不影响本次会话内的 state。
   */
  function setChannelAndSave(v: string) {
    setChannel(v)
    // 标记"本会话已有显式选择"：手动检查据此直接用选择器值，不再依赖存储。
    setChannelChosen(true)
    try {
      localStorage.setItem(UPDATE_CHANNEL_KEY, v)
    } catch {
      // 写不进去只意味着重启后不记忆，不能因此阻断本次切换，
      // 更不能让本次会话的手动检查退回旧通道（见 channelForCheck）。
    }
  }

  /**
   * 手动检查该用哪个通道。
   *
   * 优先用**本会话的显式选择**（`channel` state），而不是回读 localStorage：
   * 后者会把"写入成功"变成"选择生效"的前提，一旦 `setItem` 抛错（隐私模式/配额）
   * 或写入尚未落地，选择器已显示新通道、检查却按旧通道请求，弹窗与选择器自相矛盾
   * （#147 第三轮评审）。
   *
   * 但**不能无条件**用 state：`channel` 的初值是 `resolveChannel(...) ?? 'stable'`，
   * 对无法识别的构建（如 `0.1.0-rc1`）那个 `'stable'` 只是显示占位、并非用户选择，
   * 而既有语义是这种构建**不检查更新**。`channelChosen` 正是用来区分这两者，
   * 从而在修掉本缺陷的同时保持未知构建行为不变。
   */
  function channelForCheck(): string | undefined {
    if (channelChosen) return channel
    return resolveChannel(APP_INFO.version)
  }

  /**
   * 打开更新弹窗并同步「有可用更新」提示（#147）。
   *
   * 手动检查与后台检查共用同一份 store 状态，任一路径发现的新版本都会在
   * 更新行右侧留下常驻提示；用户关掉弹窗（「下次再说」/「稍后」）不会清除它。
   */
  function showUpdate(plan: UpdatePlan) {
    // required 由上游随 plan 一并给出。
    setPendingUpdate(plan)
    setPendingRequired(plan.required === true)
    setUpdateState('available')
    setUpdateDialogOpen(true)
    setUpdateAvailable(plan)
  }

  async function checkForUpdate() {
    // 开发构建（裸 X.Y.Z）不属于任何已发布列车，不检查更新。
    if (devBuild) {
      setUpdateState('uptodate')
      return
    }
    setUpdateState('checking')
    setUpdateError(undefined)
    try {
      const channel = channelForCheck()
      if (!channel) {
        setUpdateState('uptodate')
        return
      }
      const plan = await fetchUpdatePlan(channel)
      if (!plan.hasUpdate || !plan.version) {
        setUpdateState('uptodate')
        // 本次检查是权威结论（用户可能刚切换了通道，或版本已被别的途径装上）：
        // 清掉此前的提示，避免指向一个已不存在的"新版本"。请求失败走 catch，
        // 不走到这里，因此网络异常不会误清提示。
        setUpdateAvailable(null)
        return
      }
      showUpdate(plan)
    } catch (e) {
      setUpdateState('error')
      setUpdateError(String(e instanceof Error ? e.message : e))
    }
  }

  return (
    <div key="about" className="animate-in slide-up space-y-4">
      {/* Header */}
      <SettingSection title={t('settings.about.aboutApp', { name: APP_INFO.name })} icon={<Info className="h-4 w-4" />}>
        <div className="space-y-4 p-4">
          <div className="flex items-center gap-4">
            <img src="/logo.svg" alt={APP_INFO.name} className="h-14 w-14 rounded-2xl" />
            <div className="flex-1 min-w-0">
              <div className="text-lg font-semibold">{APP_INFO.name}</div>
              <div className="flex items-center gap-2">
                <button type="button" onClick={handleVersionTap} className="text-sm text-muted-foreground text-left select-none">
                  {t('common.version')} {APP_INFO.version}
                </button>
                <span className="rounded-full border px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wider text-muted-foreground bg-muted">{versionType}</span>
              </div>
            </div>
            <div className="flex items-center gap-1 shrink-0">
              <Button size="sm" variant="ghost" onClick={() => openUrl('https://github.com/Qomicex-Public/Qomicex.Tauri/issues').catch(() => window.open('https://github.com/Qomicex-Public/Qomicex.Tauri/issues', '_blank'))} className="gap-1.5 h-7 text-xs">
                <Bug className="h-3 w-3" />{t('settings.about.feedback')}
              </Button>
              <Button size="sm" variant="ghost" onClick={() => openUrl(REPOSITORY_URL).catch(() => window.open(REPOSITORY_URL, '_blank'))} className="gap-1.5 h-7 text-xs">
                <FontAwesomeIcon icon={faGithub} className="h-3 w-3" />{t('settings.about.viewRepository')}
              </Button>
            </div>
          </div>
          <p className="text-sm leading-relaxed text-muted-foreground">{t('settings.about.appDescription')}</p>
        </div>
      </SettingSection>

      {/* Version Info */}
      <SettingSection title={t('settings.about.versionInfo')} icon={<Tag className="h-4 w-4" />}>
        <div className="p-4">
          <div className="glass-surface rounded-lg bg-card p-4 text-sm">
            <div className="grid grid-cols-2 gap-3">
              <div><div className="text-xs text-muted-foreground">{t('settings.about.appVersion')}</div><div className="mt-0.5 flex items-center gap-2 font-medium"><button type="button" onClick={handleVersionTap} className="select-none">{APP_INFO.version}</button><span className="rounded-full border px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wider text-muted-foreground bg-muted">{versionType}</span></div></div>
              <div><div className="text-xs text-muted-foreground">{t('settings.about.versionHash')}</div><div className="mt-0.5 font-medium text-xs font-mono">{sysInfo?.gitCommit && sysInfo.gitCommit !== 'unknown' ? sysInfo.gitCommit : __GIT_SHA__}</div></div>
              <div><div className="text-xs text-muted-foreground">{t('settings.about.os')}</div><div className="mt-0.5 font-medium">{sysInfo?.osDisplayName || (sysInfo ? `${sysInfo.osName} ${sysInfo.osVersion}` : t('common.loading'))}</div></div>
              <div><div className="text-xs text-muted-foreground">{t('settings.about.architecture')}</div><div className="mt-0.5 font-medium">{sysInfo?.architecture ?? t('common.loading')}</div></div>
              <div><div className="text-xs text-muted-foreground">{t('settings.about.memory')}</div><div className="mt-0.5 font-medium">{sysInfo ? `${(sysInfo.memory / 1024).toFixed(1)} GB` : t('common.loading')}</div></div>
            </div>
          </div>
        </div>
      </SettingSection>

      {isAndroid && (
        <SettingSection title={t('settings.about.renderer')} icon={<Zap className="h-4 w-4" />}>
          <div className="p-4">
            {rendererLoading && !installedRenderer ? (
              <div className="text-sm text-muted-foreground">{t('common.loading')}</div>
            ) : installedRenderer ? (
              <div className="glass-surface rounded-lg bg-card p-4 text-sm space-y-1.5">
                <div className="flex justify-between gap-4">
                  <span className="text-muted-foreground">{t('settings.about.rendererId')}</span>
                  <span className="font-mono">{installedRenderer.renderer}</span>
                </div>
                <div className="flex justify-between gap-4">
                  <span className="text-muted-foreground">{t('settings.about.rendererVersion')}</span>
                  <span>{installedRenderer.version}</span>
                </div>
                <div className="flex justify-between gap-4">
                  <span className="text-muted-foreground">{t('settings.about.rendererLicense')}</span>
                  <button
                    type="button"
                    onClick={() => openUrl(installedRenderer.license.url).catch(() => window.open(installedRenderer.license.url, '_blank'))}
                    className="inline-flex items-center gap-1 text-primary hover:underline"
                  >
                    {installedRenderer.license.name}
                    <ExternalLink className="h-3 w-3" />
                  </button>
                </div>
                <div className="flex justify-between gap-4">
                  <span className="text-muted-foreground">{t('settings.about.rendererSource')}</span>
                  <button
                    type="button"
                    onClick={() => openUrl(installedRenderer.license.url).catch(() => window.open(installedRenderer.license.url, '_blank'))}
                    className="inline-flex min-w-0 items-center gap-1 text-primary hover:underline"
                  >
                    <span className="max-w-[240px] truncate">{installedRenderer.license.url}</span>
                    <ExternalLink className="h-3 w-3 shrink-0" />
                  </button>
                </div>
              </div>
            ) : (
              <div className="text-sm text-muted-foreground">{t('settings.about.rendererNotInstalled')}</div>
            )}
          </div>
        </SettingSection>
      )}

      {licenseStatus && !(licenseStatus.valid && !licenseStatus.licenseId) && (
      <SettingSection title={t('settings.about.license')} icon={<ShieldHalf className="h-4 w-4" />}>
        <div className="space-y-3 p-4">
          <div className="flex items-center gap-3">
            {licenseStatus.valid ? (
              <Badge variant="default" className="gap-1">
                <Check className="h-3 w-3" />
                {t('settings.about.licenseActivated')}
              </Badge>
            ) : (
              <Badge variant="destructive" className="gap-1">
                {licenseStatus.error === 'LICENSE_NOT_FOUND' ? t('settings.about.licenseNotActivated') : t('settings.about.licenseInvalid')}
              </Badge>
            )}
            {licenseStatus.licenseId && (
              <span className="text-sm text-muted-foreground">ID: {licenseStatus.licenseId}</span>
            )}
          </div>
          <div className="rounded-lg bg-muted/50 p-3 text-sm space-y-1.5">
            <div className="flex justify-between text-xs">
              <span className="text-muted-foreground">{t('settings.about.channel')}</span>
              <span>{licenseStatus.channel || '-'}</span>
            </div>
            <div className="flex justify-between text-xs">
              <span className="text-muted-foreground">{t('settings.about.expiry')}</span>
              <span>{licenseStatus.isPermanent ? t('settings.about.permanent') : (licenseStatus.expireAt || '-')}</span>
            </div>
            <div className="flex justify-between text-xs">
              <span className="text-muted-foreground">{t('settings.about.machineCode')}</span>
              <span className="font-mono text-[10px] max-w-[200px] truncate select-all">{licenseStatus.machineCode || '-'}</span>
            </div>
          </div>
          <div className="flex items-center gap-2">
            <Button size="sm" variant="outline" onClick={onOpenLicenseDialog} className="gap-1.5">
              <Key className="h-3 w-3" />
              {licenseStatus.valid ? t('settings.about.changeLicense') : t('settings.about.activateLicense')}
            </Button>
            <Tooltip content={licenseCopied ? t('common.copied') : t('settings.about.copyMachineCode')}>
              <Button
                size="sm"
                variant="ghost"
                className="h-8 px-2"
                onClick={async () => {
                  if (!licenseStatus.machineCode) return
                  await navigator.clipboard.writeText(licenseStatus.machineCode)
                  setLicenseCopied(true)
                  setTimeout(() => setLicenseCopied(false), 2000)
                }}
              >
                <CopyActionIcon copied={licenseCopied} className="h-3 w-3" />
              </Button>
            </Tooltip>
          </div>
        </div>
      </SettingSection>
      )}

      {/* Update */}
      <SettingSection title={t('settings.about.update')} icon={<ArrowUp className="h-4 w-4" />}>
        <div className="space-y-3 p-4">
          <div className="flex items-center gap-3">
<Select value={channel} onChange={setChannelAndSave} className="w-28">
  <SelectOption value="stable">{t('settings.about.stable')}</SelectOption>
  <SelectOption value="beta">{t('settings.about.beta')}</SelectOption>
  <SelectOption value="alpha">{t('settings.about.alpha')}</SelectOption>
</Select>
            <Button size="sm" onClick={checkForUpdate} disabled={devBuild || updateState === 'checking' || updateState === 'downloading'}>
              <MorphActionIcon active={updateState === 'checking'} busy={RotateCwData} rest={ArrowUpData} className="mr-1 h-3 w-3" />
              {updateState === 'checking' ? t('settings.about.checking') : t('settings.about.checkUpdate')}
            </Button>
            {devBuild ? (
              <span className="text-sm text-muted-foreground">{t('settings.about.devBuildNoUpdate')}</span>
            ) : updateState === 'uptodate' && (
              <span className="flex items-center gap-1 text-sm text-muted-foreground">
                <CheckCircle2 className="h-3.5 w-3.5 text-primary" />
                {t('settings.about.upToDate')}
              </span>
            )}
            {updateState === 'error' && (
              <Tooltip content={updateError}>
                <span className="text-sm text-destructive cursor-help">{t('settings.about.checkUpdateFailed')}</span>
              </Tooltip>
            )}
            {/* #147：已知有可用更新时常驻提示，点它重新打开更新弹窗。
                与弹窗的「下次再说」解耦——延迟只抑制弹窗，不再让提示消失。
                仅当计划所属通道与当前所选通道一致时渲染（见 hintUpdate）。
                文案复用 dialogs.update.foundNew（与弹窗标题同口径，带版本号），
                不新增 i18n key，避免为一句提示动 7 种语言。 */}
            {!devBuild && hintUpdate && updateState !== 'checking' && (
              <button
                type="button"
                onClick={() => showUpdate(hintUpdate)}
                className="inline-flex min-w-0 items-center gap-1 text-sm text-primary hover:underline"
              >
                <Download className="h-3.5 w-3.5 shrink-0" />
                <span className="truncate">{t('dialogs.update.foundNew', { version: hintUpdate.version })}</span>
              </button>
            )}
          </div>

          {/* 自动更新开关。`!== false` 的口径与后端
              SettingsResponse::default() 的 Some(true) 对齐，避免老配置升级后
              被误解为关闭。 */}
          <SettingRow
            label={t('settings.about.updateAutoInstall')}
            description={t('settings.about.updateAutoInstallDesc')}
            control={
              <Switch
                checked={autoInstall}
                onCheckedChange={(c) => {
                  const next = c === true
                  // 经父级 update() 写入：父级会以最新 settings 快照整体重建并落盘，
                  // 保证后续任何设置改动都不会用陈旧快照把本项覆盖回旧值（review 指出）。
                  onAutoInstallChange(next)
                  if (!next) {
                    // 关闭自动更新时，磁盘记录**和** store 里的 staged 都要清掉：
                    // - 磁盘记录不清，下次启动会被 `installStagedOnLaunch` 读到并静默
                    //   装完，用户会以为开关没生效；
                    // - store 不清，本次会话里 Toast 仍挂在屏幕上、仍能点着立即安装，
                    //   与「已关闭自动更新」自相矛盾（review 指出）。
                    // 清掉后要更新只能走「检查更新 → 弹窗 → 立即更新」。
                    useUpdaterStore.getState().discardStaged()
                    void clearPendingUpdateInstall((getSettings().dataDir || '').replace(/[\\/]+$/, ''))
                  }
                }}
              />
            }
          />

        </div>
      </SettingSection>

      <UpdateDialog
        open={updateDialogOpen}
        plan={pendingUpdate}
        required={pendingRequired}
        onClose={() => {
          setUpdateDialogOpen(false)
          setPendingRequired(false)
        }}
      />

      {/* Contributors */}
      <SettingSection title={t('settings.about.developers')} icon={<Users className="h-4 w-4" />}>
        <div className="p-2">
          <div className="space-y-3">
            {CONTRIBUTORS.map((c) => (
                <div key={c.name} className="flex items-center gap-3 px-2 py-1">
                  {c.avatar ? (
                    <img src={c.avatar} alt={c.name} className="h-10 w-10 rounded-full object-cover" />
                  ) : (
                    <div className="flex h-10 w-10 items-center justify-center rounded-full bg-primary/10 text-sm font-bold text-primary">
                      {c.name.slice(0, 1).toUpperCase()}
                    </div>
                  )}
                  <div className="flex-1 min-w-0">
                    <div className="font-medium text-sm">{c.name}</div>
                    <div className="text-xs text-muted-foreground">{t('settings.about.roleProjectLead')}</div>
                  </div>
                  <Button size="sm" variant="ghost" onClick={() => openUrl(c.url).catch(() => window.open(c.url, '_blank'))} className="gap-1.5 h-7 text-xs">
                    <FontAwesomeIcon icon={faGithub} className="h-3 w-3" />GitHub
                  </Button>
                </div>
                ))}
          </div>
        </div>
      </SettingSection>

      {/* Services Credits */}
      <SettingSection title={t('settings.about.acknowledgements')} icon={<Heart className="h-4 w-4 text-destructive" />}>
        <div className="p-4">
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            {SERVICES.map((svc) => {
              const clickable = !!svc.url
              return (
              <button
                key={svc.name}
                disabled={!clickable}
                onClick={clickable ? () => openUrl(svc.url!).catch(() => window.open(svc.url!, '_blank')) : undefined}
                className={cn(
                  'flex items-center gap-3 rounded-lg px-3 py-2.5 text-left text-sm',
                  clickable ? 'hover:bg-accent' : 'cursor-default'
                )}
              >
                {svc.icon ? (
                  <img src={svc.icon} alt={svc.name} className="h-6 w-6 shrink-0 rounded object-contain" />
                ) : (
                  <Users className="h-4 w-4 shrink-0 text-muted-foreground" />
                )}
                <div className="min-w-0 flex-1">
                  <div className="font-medium">{SERVICE_NAME_KEYS[svc.name] ? t(SERVICE_NAME_KEYS[svc.name]) : svc.name}</div>
                  <Tooltip content={SERVICE_DESC_KEYS[svc.name] ? t(SERVICE_DESC_KEYS[svc.name]) : svc.description} side="top" className="max-w-[280px] whitespace-normal leading-relaxed">
                    <div className="truncate text-xs text-muted-foreground">{SERVICE_DESC_KEYS[svc.name] ? t(SERVICE_DESC_KEYS[svc.name]) : svc.description}</div>
                  </Tooltip>
                </div>
                {clickable && <ExternalLink className="h-3 w-3 shrink-0 text-muted-foreground/50" />}
              </button>
              )
            })}
          </div>
        </div>
      </SettingSection>

      {/* Sponsors (鸣谢赞助者) */}
      {(sponsors.length > 0 || sponsorsFailed) && (
        <SettingSection title={t('settings.about.sponsors')} icon={<Heart className="h-4 w-4 text-destructive" />}>
          {sponsorsFailed ? (
            <div className="p-4 text-sm text-muted-foreground">{t('settings.about.sponsorsFailed')}</div>
          ) : (
            <div className="grid grid-cols-1 gap-2 p-4 sm:grid-cols-2">
              {sponsors.map((s, i) => (
                <div key={`${s.name}-${i}`} className="flex items-center gap-3 rounded-lg px-3 py-2">
                  {s.avatar ? (
                    <img src={s.avatar} alt={s.name} className="h-9 w-9 shrink-0 rounded-full object-cover" />
                  ) : (
                    <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-primary/10 text-sm font-bold text-primary">
                      {s.name.slice(0, 1).toUpperCase()}
                    </div>
                  )}
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-sm font-medium">{s.name}</div>
                    <div className="truncate text-xs text-muted-foreground">{t('settings.about.sponsorsAmount', { amount: `￥${s.amount}` })}</div>
                  </div>
                </div>
              ))}
            </div>
          )}
        </SettingSection>
      )}

      {/* Reference Projects */}      <SettingSection title={t('settings.about.referenceProjects')} icon={<BookOpen className="h-4 w-4" />}>
        <div className="p-2">
          <div className="space-y-2">
            {REFERENCE_PROJECTS.map((proj) => (
              <button
                key={proj.name}
                onClick={() => openUrl(proj.url).catch(() => window.open(proj.url, '_blank'))}
                className="flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left text-sm hover:bg-accent"
              >
                <FontAwesomeIcon icon={faGithub} className="h-4 w-4 shrink-0 text-muted-foreground" />
                <div className="flex-1 min-w-0">
                  <div className="font-medium">{proj.name}</div>
                  <div className="truncate text-xs text-muted-foreground">{t(REF_DESC_KEYS[proj.name] ?? proj.description)}</div>
                </div>
                <ExternalLink className="h-3 w-3 shrink-0 text-muted-foreground/50" />
              </button>
            ))}
          </div>
        </div>
      </SettingSection>

      {/* Backend Dependencies */}
      <SettingSection title={t('settings.about.backendDependencies')} icon={<Server className="h-4 w-4" />}>
        <div className="p-2">
          <div className="space-y-1">
            {Object.entries(BACKEND_DEPENDENCIES).map(([category, deps]) => (
              <DependencyCategory
                key={category}
                category={category}
                deps={deps}
                variant="backend"
                expanded={expandedDep === category}
                onToggle={() => setExpandedDep(expandedDep === category ? null : category)}
              />
            ))}
          </div>
        </div>
      </SettingSection>

      {/* Frontend Dependencies */}
      <SettingSection title={t('settings.about.frontendDependencies')} icon={<Boxes className="h-4 w-4" />}>
        <div className="p-2">
          <div className="space-y-1">
            {Object.entries(DEPENDENCIES).map(([category, deps]) => (
              <DependencyCategory
                key={category}
                category={category}
                deps={deps}
                variant="frontend"
                expanded={expandedDep === category}
                onToggle={() => setExpandedDep(expandedDep === category ? null : category)}
              />
            ))}
          </div>
        </div>
      </SettingSection>

      {/* License */}
      <SettingSection title={t('settings.about.openSourceLicense')} icon={<Scale className="h-4 w-4" />}>
        <div className="p-4">
          <div className="flex items-center justify-between">
            <div>
              <div className="text-sm font-medium">{LICENSE.name}</div>
              <div className="text-xs text-muted-foreground">{t('settings.about.licenseNotice', { name: LICENSE.name })}</div>
            </div>
            <Button size="sm" variant="outline" onClick={() => openUrl(LICENSE.url).catch(() => window.open(LICENSE.url, '_blank'))} className="gap-1.5 h-8 text-xs">
              <ExternalLink className="h-3 w-3" />{t('settings.about.viewLicense')}
            </Button>
          </div>
        </div>
      </SettingSection>

      {/* 版权与隐私 */}
      <SettingSection title={t('settings.about.copyrightPrivacy')} icon={<Scale className="h-4 w-4" />}>
        <SettingRow
          label={t('settings.about.copyrightStatement')}
          description={t('settings.about.copyrightStatementDesc')}
          onClick={() => setLegalDialogOpen(true)}
          control={<ChevronRight className="h-3 w-3 text-muted-foreground/50" />}
        />
        <SettingRow
          label={t('settings.about.userAgreement')}
          description="qomicex.top/legal/user-agreement"
          onClick={() => openUrl(USER_AGREEMENT_URL).catch(() => window.open(USER_AGREEMENT_URL, '_blank'))}
          control={<ExternalLink className="h-3 w-3 text-muted-foreground/50" />}
        />
        <SettingRow
          label={t('settings.about.privacyPolicy')}
          description={t('settings.about.privacyPolicy')}
          onClick={() => setPrivacyDialogOpen(true)}
          control={<ChevronRight className="h-3 w-3 text-muted-foreground/50" />}
        />
      </SettingSection>

      <LegalDialog open={legalDialogOpen} onClose={() => setLegalDialogOpen(false)} />
      <PrivacyDialog open={privacyDialogOpen} onClose={() => setPrivacyDialogOpen(false)} />
    </div>
  )
}

export default function Settings() {
  const { error: msgError, confirm: msgConfirm, notify } = useMessageBox()
  // 账号备份 / 还原：口令只用于这次文件加解密，不写进设置。
  const [backupMode, setBackupMode] = useState<'export' | 'import' | null>(null)
  const [backupPath, setBackupPath] = useState('')
  const [backupPassword, setBackupPassword] = useState('')
  const [backupPassword2, setBackupPassword2] = useState('')
  const [backupBusy, setBackupBusy] = useState(false)
  const { t, setLanguage } = useI18n()
  const [clearingCache, setClearingCache] = useState(false)
  const [clearingCurseForgeCache, setClearingCurseForgeCache] = useState(false)
  const [clearingNeoForgeCache, setClearingNeoForgeCache] = useState(false)
  const [clearingFtbCache, setClearingFtbCache] = useState(false)
  const [clearingModsListCache, setClearingModsListCache] = useState(false)
  const [clearingModUpdatesCache, setClearingModUpdatesCache] = useState(false)
  const [clearingModpackTemp, setClearingModpackTemp] = useState(false)
  const [cacheStats, setCacheStats] = useState<CacheStats | null>(null)

  function refreshCacheStats() {
    getCacheStats().then(setCacheStats).catch(() => {})
  }

  function formatCacheSize(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`
    return `${(bytes / 1024 / 1024 / 1024).toFixed(2)} GB`
  }

  function cacheStatText(s?: CacheDirStats): string {
    if (!s) return t('settings.launcher.cacheStatsLoading')
    if (s.files === 0) return t('settings.launcher.cacheStatsEmpty')
    return t('settings.launcher.cacheStatsFiles', { count: s.files, size: formatCacheSize(s.bytes) })
  }
  const { state: debugState, unlock: unlockDebug } = useDebug()
  const [category, setCategory] = useState(() => {
    const params = new URLSearchParams(window.location.search)
    return params.get('tab') ?? 'launcher'
  })
  // 深链锚点（?section=xxx）：跳到指定 SettingSection，如联机页设置入口 → relayNodes
  const [section] = useState(() => new URLSearchParams(window.location.search).get('section'))
  const [settings, setSettings] = useState<AppSettings>({ ...DEFAULT_SETTINGS })
  const settingsRef = useRef(settings)
  settingsRef.current = settings
  const [sysInfo, setSysInfo] = useState<SystemInfo | null>(null)
  const [androidRenderers, setAndroidRenderers] = useState<string[]>([])
  const [rendererDialogOpen, setRendererDialogOpen] = useState(false)
  const [rendererDialogInstalled, setRendererDialogInstalled] = useState<Record<string, InstalledRenderer>>(() => readInstalledRenderers())
  const runtimes = useJavaRuntimes()
  const [showInvalid, setShowInvalid] = useState(false)
  const listRuntimes = showInvalid ? runtimes : runtimes.filter((j) => j.state === 'Valid')
  const [scanning, setScanning] = useState<'idle' | 'quick' | 'deep'>('idle')
  const javaAnimRef = useAnimatedList<HTMLDivElement>([listRuntimes.length, scanning], { y: 12, scale: 0.95 })
  const [javaStatus, setJavaStatus] = useState(() => t('settings.java.ready'))
  const [addDialogOpen, setAddDialogOpen] = useState(false)
  const [addPath, setAddPath] = useState('')
  const [adding, setAdding] = useState(false)
  const [downloadDialogOpen, setDownloadDialogOpen] = useState(false)
  const [licenseDialogOpen, setLicenseDialogOpen] = useState(false)
  const [licenseStatus, setLicenseStatus] = useState<LicenseStatus | null>(() => getCachedLicenseStatus())
  const [downloadVendors, setDownloadVendors] = useState<JavaDownloadVendorInfo[]>([])
  const [downloadLoading, setDownloadLoading] = useState(false)
  const [startDownloadLoading, setStartDownloadLoading] = useState(false)
  const [downloadVendor, setDownloadVendor] = useState('temurin')
  const [downloadVersion, setDownloadVersion] = useState('17')
  const [downloadPlatform, setDownloadPlatform] = useState('windows')
  const [downloadArch, setDownloadArch] = useState('x64')
  const selectedVendor = downloadVendors.find((vendor) => vendor.id === downloadVendor)
  const [removingPath, setRemovingPath] = useState<string | null>(null)
  const autoScanRef = useRef(false)
  const loadedRef = useRef(false)
  // 锚点滚动用：loadedRef 是给同步 handler 用的，effect 需要能触发重跑的状态
  const [settingsLoaded, setSettingsLoaded] = useState(false)
  const [backgrounds, setBackgrounds] = useState<string[]>([])
  const [backgroundsGeneration, setBackgroundsGeneration] = useState(0)
  const bgRequestRef = useRef(0)
  const [fontList, setFontList] = useState<string[]>([])

  // 背景列表只有一个加载入口：初始加载与「刷新」按钮共用。
  // 请求序号丢弃迟到响应，避免旧列表覆盖刚刷新出来的结果。
  const loadBackgrounds = useCallback(async () => {
    const seq = ++bgRequestRef.current
    try {
      const list = await get<string[]>('/settings/backgrounds')
      if (seq !== bgRequestRef.current) return
      setBackgrounds(list)
      // 文件可能被同名覆盖，推进代次让预览重新尝试解码
      setBackgroundsGeneration((g) => g + 1)
    } catch {
      // 读取失败保持现状：失败不等于「列表里没有这个文件」
    }
  }, [])

  useEffect(() => {
    apiLoadSettings().then((s) => {
      setSettings(s)
      loadedRef.current = true
    }).catch(() => {}).finally(() => setSettingsLoaded(true))
    // 外部写入（如关闭弹窗「记住我的选择」）同步到本页快照，避免旧快照覆盖新值。
    const unsub = onSettingsChange((s) => {
      if (!loadedRef.current) return
      setSettings(s)
      settingsRef.current = s
    })
    void loadBackgrounds()
    getSystemFonts().then(setFontList).catch(() => {})
    return unsub
  }, [loadBackgrounds])

  useEffect(() => {
    if (category === 'about') {
      fetchLicenseStatus().then(setLicenseStatus).catch(() => {})
    }
  }, [category])

  // ?section= 锚点：目标分区随 tab 首挂载渲染。必须等 apiLoadSettings 落定后再滚动——
  // launcher tab 有依赖已保存设置的条件渲染（如 effectiveSources 段落），设置加载完
  // 会改变锚点上方高度；再叠双 rAF 等首帧布局稳定
  useEffect(() => {
    if (!section || !settingsLoaded) return
    let raf2 = 0
    const raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => {
        document.getElementById(section)?.scrollIntoView({ block: 'start' })
      })
    })
    return () => { cancelAnimationFrame(raf1); cancelAnimationFrame(raf2) }
  }, [section, settingsLoaded])

  // 插件 openPluginSettings API：已挂载时监听事件切到插件 tab（未挂载时由 URL ?tab=plugins 初始化兜底）
  useEffect(() => {
    const open = () => setCategory('plugins')
    window.addEventListener('plugin:open-settings', open)
    return () => window.removeEventListener('plugin:open-settings', open)
  }, [])

  function update<K extends keyof AppSettings>(key: K, value: AppSettings[K]) {
    const next = { ...settings, [key]: value }
    setSettings(next)
    saveSettings(next)
    if (key === 'themePreset') {
      localStorage.setItem('qomicex-theme-preset', value as string)
    }
    notify(t('settings.saved'), 'success')
  }

  /** 一次写多个键：连续 update() 会各自基于同一份旧快照重建并互相覆盖。 */
  function patchSettings(patch: Partial<AppSettings>) {
    const next = { ...settings, ...patch }
    setSettings(next)
    saveSettings(next)
    notify(t('settings.saved'), 'success')
  }

  async function updateAndroidSetting<K extends keyof AppSettings>(key: K, value: AppSettings[K]) {
    const previous = settingsRef.current
    const next = { ...previous, [key]: value }
    setSettings(next)
    try {
      await saveSettings(next, true)
      notify(t('settings.saved'), 'success')
    } catch (e) {
      setSettings(previous)
      notify(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : String(e), 'error')
    }
  }

  const validCount = runtimes.filter((j) => j.state === 'Valid').length

  const isWindows = !navigator.userAgent.includes('Mac') && !navigator.userAgent.includes('Linux')
  const isMacos = navigator.userAgent.includes('Mac')
  const isAndroid = resolveIsAndroid(sysInfo?.osName)
  const androidRendererValue = settings.androidRenderer || 'ng-gl4es'
  const androidRendererChoices = Array.from(new Set([
    androidRendererValue,
    ...(androidRenderers.length > 0 ? androidRenderers : ['ng-gl4es']),
  ]))
  const androidResolutionScaleValue = settings.androidResolutionScale ?? 100
  const androidResolutionScaleChoices = Array.from(
    new Set([androidResolutionScaleValue, 100, 75, 50, 25]),
  ).sort((a, b) => b - a)
  const androidMaxFrameRateValue = settings.androidMaxFrameRate ?? 0
  const androidMaxFrameRateChoices = Array.from(
    new Set([androidMaxFrameRateValue, 0, 30, 60, 90, 120, 144, 240]),
  ).sort((a, b) => a - b)

  useEffect(() => {
    if (!isAndroid) return
    let cancelled = false
    listRenderers()
      .then((list) => {
        if (!cancelled) setAndroidRenderers(list.map((p) => p.renderer))
      })
      .catch(() => {})
    return () => { cancelled = true }
  }, [isAndroid])

  // 非 Windows 上提升档位需要 root（后端会按 normal 执行），所以只给可用的两档。
  const prioritySelect = (
    <Select value={settings.processPriority ?? 'normal'} onChange={(v) => update('processPriority', v as AppSettings['processPriority'])}>
      <SelectOption value="normal">{t('settings.launcher.priorityNormal')}</SelectOption>
      <SelectOption value="below_normal">{t('settings.launcher.priorityBelowNormal')}</SelectOption>
      {isWindows && <SelectOption value="above_normal">{t('settings.launcher.priorityAboveNormal')}</SelectOption>}
      {isWindows && <SelectOption value="high">{t('settings.launcher.priorityHigh')}</SelectOption>}
    </Select>
  )

  useEffect(() => {
    function refresh() {
      if (!loadedRef.current) return
      getSystemInfo().then((info) => {
        setSysInfo(info)
        const cur = settingsRef.current
        if (cur.memoryMode === 'auto') {
          const autoVal = memoryAutoMb(info.memory)
          if (autoVal !== cur.defaultMaxMemory) {
            const next = { ...cur, defaultMaxMemory: autoVal }
            setSettings(next)
            saveSettings(next)
          }
        }
      }).catch(() => {})
    }
    refresh()
    const timer = setInterval(refresh, 5000)
    return () => clearInterval(timer)
  }, [])

  useEffect(() => {
    if (!loadedRef.current) return
    if (settings.memoryMode === 'auto' && sysInfo) {
      const autoVal = memoryAutoMb(sysInfo.memory)
      if (autoVal !== settings.defaultMaxMemory) {
        const next = { ...settings, defaultMaxMemory: autoVal }
        setSettings(next)
        saveSettings(next)
      }
    }
  }, [settings.memoryMode])

  useEffect(() => {
    if (category === 'launcher') {
      getCacheStats().then(setCacheStats).catch(() => {})
    }
  }, [category])

  useEffect(() => {
    if (category === 'java' && !autoScanRef.current) {
      autoScanRef.current = true
      loadCustomRuntimes().catch(() => {})
      if (getRuntimes().length === 0) {
        handleScan('quick')
      }
    }
  }, [category])

  const handleScan = useCallback(async (mode: 'quick' | 'deep') => {
    setScanning(mode)
    setJavaStatus(mode === 'quick' ? t('settings.java.scanningQuick') : t('settings.java.scanningDeep'))
    try {
      const prev = getRuntimes()
      const result = await scanRuntimes(mode)
      const newCount = prev.length === 0 ? result.length : result.filter((r) => !prev.some((m) => m.path === r.path)).length
      setJavaStatus(newCount > 0 ? t('settings.java.scanDoneFound', { count: newCount }) : t('settings.java.scanDoneNone'))
    } catch (e) {
      setJavaStatus(t('settings.java.scanFailed'))
      logError('settings.java.scan', e, { mode })
    } finally {
      setScanning('idle')
    }
  }, [t])

  function handleRefresh() {
    setJavaStatus(t('settings.java.refreshing'))
    handleScan('quick')
  }

  function handleOpenFolder(path: string) {
    const dir = path.replace(/[/\\][^/\\]+$/i, '')
    if (IS_ANDROID_BUILD || /Android/i.test(navigator.userAgent)) {
      openFolder(dir).catch((e) => {
        logError('settings.openFolder', e, { path: dir })
        notify(t('dialogs.common.openFailed'), 'error')
      })
      return
    }
    revealItemInDir(path).catch(() => {
      openPath(dir).catch(() => {})
    })
  }

  async function handleOpenBackgrounds() {
    try {
      if (IS_ANDROID_BUILD || /Android/i.test(navigator.userAgent)) {
        const dir = await getBackgroundsDir()
        await openFolder(dir)
      } else {
        await apiFetch('/settings/open-backgrounds', { method: 'POST' })
      }
    } catch (e) {
      // 用户点了按钮却没有任何反应；复用 dialogs.common.openFailed，不新增翻译 key。
      notify(t('dialogs.common.openFailed'), 'error')
    }
  }

  function handleManualAdd() {
    setAddPath('')
    setAddDialogOpen(true)
  }

  async function handleBrowseJava() {
    try {
      const selected = await invoke<string | null>('pick_dialog', {
        options: {
          title: t('settings.java.pickJavaExecutable'),
          filters: navigator.platform?.includes('Win')
            ? [{ name: 'Java', extensions: ['exe'] }]
            : undefined,
        },
      })
      if (selected) setAddPath(selected)
    } catch (e) {
      // 系统文件选择器打不开时，用户点「浏览…」没有任何反应。
      notify(t('dialogs.common.openFailed'), 'error')
    }
  }

  async function confirmAddJava() {
    if (!addPath) return
    setAdding(true)
    try {
      const result = await addCustomJavaRuntime(addPath)
      addRuntime(result)
      setJavaStatus(t('settings.java.added', { name: result.name, version: result.version }))
      setAddDialogOpen(false)
    } catch (e: unknown) {
      setJavaStatus(e instanceof ApiError ? e.displayMessage : t('settings.java.unrecognizedPath'))
      await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.java.unrecognizedPath'))
    } finally {
      setAdding(false)
    }
  }

  async function handleOpenJavaDownload() {
    setDownloadLoading(true)
    try {
      const catalog = await getJavaDownloadCatalog()
      setDownloadVendors(catalog.vendors)
      const preferred = catalog.vendors.find(v => v.isRecommended) ?? catalog.vendors[0]
      if (preferred) {
        setDownloadVendor(preferred.id)
        setDownloadVersion(String(preferred.versions[0] ?? 17))
        setDownloadPlatform(preferred.platforms[0] ?? 'windows')
        setDownloadArch(preferred.architectures[0] ?? 'x64')
      }
      setDownloadDialogOpen(true)
    } catch (e: unknown) {
      await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.java.loadCatalogFailed'))
    } finally {
      setDownloadLoading(false)
    }
  }

  async function handleStartJavaDownload() {
    if (!selectedVendor || startDownloadLoading) return
    setStartDownloadLoading(true)
    try {
      const task = await startJavaDownload({
        vendor: downloadVendor,
        version: parseInt(downloadVersion, 10),
        platform: downloadPlatform,
        architecture: downloadArch,
      })
      const dlTask: DownloadTask = {
        id: task.taskId,
        name: `${selectedVendor.name} ${downloadVersion} (${downloadPlatform}-${downloadArch})`,
        type: 'java',
        gameVersion: downloadVersion,
        status: 'queued',
        progress: 0,
        createdAt: new Date().toISOString(),
        taskId: task.taskId,
      }
      addTask(dlTask)
      setDownloadDialogOpen(false)
      setJavaStatus(t('settings.java.addedToDownload', { name: dlTask.name }))
    } catch (e: unknown) {
      await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.java.downloadFailed'))
    } finally {
      setStartDownloadLoading(false)
    }
  }



  useEffect(() => {
    if (!selectedVendor) return

    setDownloadVersion(String(selectedVendor.versions[0] ?? 17))
    setDownloadPlatform(selectedVendor.platforms[0] ?? 'windows')
    setDownloadArch(selectedVendor.architectures[0] ?? 'x64')
  }, [selectedVendor])

  function resetBackupDialog() {
    setBackupMode(null)
    setBackupPath('')
    setBackupPassword('')
    setBackupPassword2('')
  }

  function openBackupExport() {
    setBackupPath('')
    setBackupPassword('')
    setBackupPassword2('')
    setBackupMode('export')
  }

  async function openBackupImport() {
    const { open } = await import('@tauri-apps/plugin-dialog')
    const path = await open({
      multiple: false,
      filters: [{ name: 'Qomicex Backup', extensions: ['qenc'] }],
    })
    if (typeof path !== 'string') return
    setBackupPath(path)
    setBackupPassword('')
    setBackupMode('import')
  }

  async function handleBackupConfirm() {
    if (backupPassword.length < 8) {
      await msgError(t('settings.accountBackup.weakPassword'))
      return
    }

    if (backupMode === 'export') {
      if (backupPassword !== backupPassword2) {
        await msgError(t('settings.accountBackup.passwordMismatch'))
        return
      }
      if (!(await msgConfirm(t('settings.accountBackup.exportConfirm')))) return

      const { save } = await import('@tauri-apps/plugin-dialog')
      const path = await save({
        defaultPath: `qomicex-accounts-${new Date().toISOString().slice(0, 10)}.qenc`,
        filters: [{ name: 'Qomicex Backup', extensions: ['qenc'] }],
      })
      if (!path) return

      setBackupBusy(true)
      try {
        const { accounts } = await exportAccountBackup(path, backupPassword)
        notify(t('settings.accountBackup.exportDone', { count: accounts }), 'success')
        resetBackupDialog()
      } catch (e) {
        await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.accountBackup.failed'))
      } finally {
        setBackupBusy(false)
      }
      return
    }

    if (!backupPath) return
    if (!(await msgConfirm(t('settings.accountBackup.importConfirm')))) return

    setBackupBusy(true)
    try {
      const { accounts } = await importAccountBackup(backupPath, backupPassword)
      notify(t('settings.accountBackup.importDone', { count: accounts }), 'success')
      resetBackupDialog()
    } catch (e) {
      await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.accountBackup.failed'))
    } finally {
      setBackupBusy(false)
    }
  }

  async function handleClearCache() {
    setClearingCache(true)
    try {
      const { deleted } = await clearCache()
      notify(t('settings.launcher.cacheCleared', { count: deleted }), 'success')
      refreshCacheStats()
    } catch (e) {
      await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.launcher.cacheClearFailed'))
    } finally {
      setClearingCache(false)
    }
  }

  async function handleClearCurseForgeCache() {
    setClearingCurseForgeCache(true)
    try {
      await clearCurseForgeCache()
      notify(t('settings.launcher.curseforgeCacheCleared'), 'success')
    } catch (e) {
      await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.launcher.curseforgeCacheClearFailed'))
    } finally {
      setClearingCurseForgeCache(false)
    }
  }

  async function handleClearNeoForgeCache() {    setClearingNeoForgeCache(true)
    try {
      const { deleted } = await clearNeoForgeCache()
      notify(t('settings.launcher.neoforgeCacheCleared', { count: deleted }), 'success')
      refreshCacheStats()
    } catch (e) {
      await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.launcher.neoforgeCacheClearFailed'))
    } finally {
      setClearingNeoForgeCache(false)
    }
  }

  async function handleClearFtbCache() {
    setClearingFtbCache(true)
    try {
      const { deleted } = await clearFtbCache()
      notify(t('settings.launcher.ftbCacheCleared', { count: deleted }), 'success')
      refreshCacheStats()
    } catch (e) {
      await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.launcher.ftbCacheClearFailed'))
    } finally {
      setClearingFtbCache(false)
    }
  }

  async function handleClearModsListCache() {
    setClearingModsListCache(true)
    try {
      const { deleted } = await clearModsListCache()
      cacheInvalidate('api-instance-')
      notify(t('settings.launcher.modsListCacheCleared', { count: deleted }), 'success')
      refreshCacheStats()
    } catch (e) {
      await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.launcher.modsListCacheClearFailed'))
    } finally {
      setClearingModsListCache(false)
    }
  }

  async function handleClearModUpdatesCache() {
    setClearingModUpdatesCache(true)
    try {
      const { deleted } = await clearModUpdatesCache()
      notify(t('settings.launcher.modUpdatesCacheCleared', { count: deleted }), 'success')
      refreshCacheStats()
    } catch (e) {
      await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.launcher.modUpdatesCacheClearFailed'))
    } finally {
      setClearingModUpdatesCache(false)
    }
  }

  async function handleClearModpackTemp() {
    setClearingModpackTemp(true)
    try {
      const { deleted } = await clearModpackTemp()
      notify(t('settings.launcher.modpackTempCleared', { count: deleted }), 'success')
      refreshCacheStats()
    } catch (e) {
      await msgError(e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : t('settings.launcher.modpackTempClearFailed'))
    } finally {
      setClearingModpackTemp(false)
    }
  }

  async function handleDelete(path: string) {
    const name = runtimes.find((j) => j.path === path)?.name || ''
    const ok = await msgConfirm(t('settings.java.deleteConfirm', { name }), t('settings.java.deleteTitle'))
    if (!ok) return
    setRemovingPath(path)
    try {
      await removeCustomJavaRuntime(path)
      removeRuntime(path)
      if (settings.defaultJavaPath === path) {
        update('defaultJavaPath', '')
      }
      setJavaStatus(t('settings.java.deleted', { name }))
    } catch {
      setJavaStatus(t('settings.java.deleteFailed'))
    } finally {
      setRemovingPath(null)
    }
  }

  return (
    <PageShell className="page-panes space-y-6">
      <PageHeader title={t('layout.sidebar.settings')} />

      <div className="flex min-h-0 flex-1 gap-4">
        <div className="flex w-48 shrink-0 flex-col overflow-y-auto scroll-fade-mask [@media(max-height:560px)]:w-32">
          <Tabs
            tabs={CATEGORIES.filter(cat => cat.id !== 'debug' || debugState.unlocked).map(cat => ({ id: cat.id, label: t(`settings.category.${cat.id}`), icon: <cat.icon className="h-4 w-4" /> }))}
            activeTab={category}
            onChange={(id) => setCategory(id)}
            orientation="vertical"
          />
        </div>

        <div data-scroll-root className="min-h-0 flex-1 min-w-0 space-y-4 overflow-y-auto pb-6 pr-1 scroll-fade-mask">
          <TabContent direction="vertical" activeTab={category} tabId="launcher">
            <div className="space-y-6">
            <SettingSection title={t('settings.category.basic')} icon={<SettingsIcon className="h-4 w-4" />}>
              <SettingRow
                label={t('settings.appearance.language')}
                control={
                  <Select
                    value={settings.language}
                    onChange={(v) => {
                      update('language', v)
                      setLanguage(v as LangChoice)
                    }}
                    className="w-48"
                  >
                    {LANGS.map((l) => (
                      <SelectOption key={l.value} value={l.value}>{l.label}</SelectOption>
                    ))}
                    <SelectOption value="system">{t('settings.appearance.followSystem')}</SelectOption>
                  </Select>
                }
              />
              <SettingRow
                label={t('settings.launcher.translationProvider')}
                description={t('settings.launcher.translationProviderDesc')}
                control={
                  <Select
                    value={settings.translationProvider}
                    onChange={(v) => update('translationProvider', v)}
                    className="w-48"
                  >
                    <SelectOption value="index">{t('settings.launcher.translationIndex')}</SelectOption>
                    <SelectOption value="mymemory">{t('settings.launcher.translationDefault')}</SelectOption>
                    <SelectOption value="google">{t('settings.launcher.translationGoogle')}</SelectOption>
                    <SelectOption value="bing">Bing Translator</SelectOption>
                  </Select>
                }
              />
              {settings.translationProvider === 'bing' && (
                <div className="space-y-2 px-4 py-3">
                  <Label htmlFor="bingApiKey">Bing API Key</Label>
                  <Input
                    id="bingApiKey"
                    type="password"
                    value={settings.bingApiKey || ''}
                    onChange={(e) => update('bingApiKey', e.target.value)}
                    placeholder={t('settings.launcher.bingApiKeyPlaceholder')}
                    className="max-w-sm"
                  />
                  <p className="text-xs text-muted-foreground">
                    {t('settings.launcher.bingApiKeyDesc')}
                  </p>
                </div>
              )}
              <SettingRow
                label={t('settings.launcher.autoReportErrors')}
                description={t('settings.launcher.autoReportErrorsDesc')}
                control={
                  <Switch
                    checked={settings.autoReportErrors !== false}
                    onCheckedChange={(c) => update('autoReportErrors', c === true)}
                  />
                }
              />
              <SettingRow
                label={t('settings.launcher.telemetry')}
                description={t('settings.launcher.telemetryDesc')}
                control={
                  <Switch
                    checked={settings.telemetryEnabled === true}
                    onCheckedChange={(c) => update('telemetryEnabled', c === true)}
                  />
                }
              />
              <SettingRow
                label={t('settings.launcher.logLevelLabel')}
                description={t('settings.launcher.logLevelDesc')}
                control={
                  <Select
                    value={settings.logLevel}
                    onChange={(v) => update('logLevel', v)}
                    className="w-48"
                  >
                    <SelectOption value="error">{t('settings.launcher.logLevel.error')}</SelectOption>
                    <SelectOption value="warn">{t('settings.launcher.logLevel.warn')}</SelectOption>
                    <SelectOption value="info">{t('settings.launcher.logLevel.info')}</SelectOption>
                    <SelectOption value="debug">{t('settings.launcher.logLevel.debug')}</SelectOption>
                    <SelectOption value="trace">{t('settings.launcher.logLevel.trace')}</SelectOption>
                  </Select>
                }
              />
            </SettingSection>

            <SettingSection title={t('settings.category.launch')} icon={<Rocket className="h-4 w-4" />}>
              <SettingRow
                label={t('settings.launcher.versionIsolation')}
                description={t('settings.launcher.versionIsolationDesc')}
                control={
                  <Switch
                    checked={settings.versionIsolation}
                    onCheckedChange={(c) => update('versionIsolation', c === true)}
                  />
                }
              />
              <SettingRow
                label={t('settings.launcher.closeAfterLaunch')}
                description={t('settings.launcher.closeAfterLaunchDesc')}
                control={
                  <Switch
                    checked={settings.closeAfterLaunch}
                    onCheckedChange={(c) => update('closeAfterLaunch', c === true)}
                  />
                }
              />
              <SettingRow
                label={t('settings.launcher.closeAction')}
                description={t('settings.launcher.closeActionDesc')}
                control={
                  <Select
                    value={settings.closeAction ?? 'ask'}
                    onChange={(v) => update('closeAction', v as AppSettings['closeAction'])}
                    className="w-48"
                  >
                    <SelectOption value="ask">{t('settings.launcher.closeActionAsk')}</SelectOption>
                    <SelectOption value="tray">{t('settings.launcher.closeActionTray')}</SelectOption>
                    <SelectOption value="exit">{t('settings.launcher.closeActionExit')}</SelectOption>
                  </Select>
                }
              />
              <SettingRow
                label={t('settings.launcher.gpuBoost')}
                description={t('settings.launcher.gpuBoostDesc')}
                control={
                  isWindows ? (
                    <Switch
                      checked={settings.launchHardwareBoost !== false}
                      onCheckedChange={(c) => update('launchHardwareBoost', c === true)}
                    />
                  ) : (
                    <Tooltip content={t('settings.launcher.gpuBoostUnsupported')}>
                      <Switch checked={settings.launchHardwareBoost !== false} disabled />
                    </Tooltip>
                  )
                }
              />
              <SettingRow
                label={t('settings.launcher.macGameMode')}
                description={t('settings.launcher.macGameModeDesc')}
                control={
                  isMacos ? (
                    <Switch
                      checked={settings.launchHardwareBoost !== false}
                      onCheckedChange={(c) => update('launchHardwareBoost', c === true)}
                    />
                  ) : (
                    <Tooltip content={t('settings.launcher.macGameModeUnsupported')}>
                      <Switch checked={settings.launchHardwareBoost !== false} disabled />
                    </Tooltip>
                  )
                }
              />
              <SettingRow
                label={t('settings.launcher.processPriority')}
                description={t('settings.launcher.processPriorityDesc')}
                control={
                  isWindows ? (
                    prioritySelect
                  ) : (
                    <Tooltip content={t('settings.launcher.priorityBoostUnsupported')}>
                      {prioritySelect}
                    </Tooltip>
                  )
                }
              />
              <SettingRow
                label={t('settings.launcher.gameWindow')}
                description={t('settings.launcher.gameWindowDesc')}
                control={
                  <Select
                    value={settings.gameWindowMode ?? 'unspecified'}
                    onChange={(v) => {
                      if (v === 'custom') {
                        // 一次写入三个键：连续 update() 会用同一份旧快照互相覆盖。
                        patchSettings({
                          gameWindowMode: 'custom',
                          gameWindowWidth: settings.gameWindowWidth ?? 1280,
                          gameWindowHeight: settings.gameWindowHeight ?? 720,
                        })
                        return
                      }
                      update('gameWindowMode', v === 'unspecified' ? null : v)
                    }}
                  >
                    <SelectOption value="unspecified">{t('settings.launcher.gameWindowUnspecified')}</SelectOption>
                    <SelectOption value="default">{t('settings.launcher.gameWindowDefault')}</SelectOption>
                    <SelectOption value="small">{t('settings.launcher.gameWindowSmall')}</SelectOption>
                    <SelectOption value="medium">{t('settings.launcher.gameWindowMedium')}</SelectOption>
                    <SelectOption value="large">{t('settings.launcher.gameWindowLarge')}</SelectOption>
                    <SelectOption value="fullscreen">{t('settings.launcher.gameWindowFullscreen')}</SelectOption>
                    <SelectOption value="custom">{t('settings.launcher.gameWindowCustom')}</SelectOption>
                  </Select>
                }
              />
              {settings.gameWindowMode === 'custom' && (
                <SettingRow
                  label={t('settings.launcher.gameWindowWidth')}
                  description={t('settings.launcher.gameWindowCustomInvalid')}
                  control={
                    <Input
                      type="number"
                      min={1}
                      value={settings.gameWindowWidth ?? ''}
                      onChange={(e) => update('gameWindowWidth', parseInt(e.target.value, 10) || null)}
                      className="w-32"
                    />
                  }
                />
              )}
              {settings.gameWindowMode === 'custom' && (
                <SettingRow
                  label={t('settings.launcher.gameWindowHeight')}
                  control={
                    <Input
                      type="number"
                      min={1}
                      value={settings.gameWindowHeight ?? ''}
                      onChange={(e) => update('gameWindowHeight', parseInt(e.target.value, 10) || null)}
                      className="w-32"
                    />
                  }
                />
              )}
            </SettingSection>

            {isAndroid && (
              <SettingSection title={t('settings.androidRenderer.title')} icon={<Zap className="h-4 w-4" />}>
                <SettingRow
                  label={t('settings.androidRenderer.renderer')}
                  description={t('settings.androidRenderer.rendererDesc')}
                  control={
                    <div className="flex items-center gap-2">
                      <Select
                        value={androidRendererValue}
                        onChange={(v) => void updateAndroidSetting('androidRenderer', v)}
                        className="w-40"
                      >
                        {androidRendererChoices.map((id) => (
                          <SelectOption key={id} value={id}>{rendererLabel(id)}</SelectOption>
                        ))}
                      </Select>
                      <Button
                        variant="outline"
                        size="sm"
                        className="shrink-0 gap-1"
                        onClick={() => {
                          setRendererDialogInstalled(readInstalledRenderers())
                          setRendererDialogOpen(true)
                        }}
                      >
                        <Download className="h-3.5 w-3.5" />
                        {t('settings.androidRenderer.download')}
                      </Button>
                    </div>
                  }
                />
                <SettingRow
                  label={t('settings.androidRenderer.resolutionScale')}
                  description={t('settings.androidRenderer.resolutionScaleDesc')}
                  control={
                    <Select
                      value={String(androidResolutionScaleValue)}
                      onChange={(v) => void updateAndroidSetting('androidResolutionScale', Number(v))}
                      className="w-32"
                    >
                      {androidResolutionScaleChoices.map((v) => (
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
                      value={String(androidMaxFrameRateValue)}
                      onChange={(v) => void updateAndroidSetting('androidMaxFrameRate', Number(v))}
                      className="w-36"
                    >
                      {androidMaxFrameRateChoices.map((v) => (
                        <SelectOption key={v} value={String(v)}>
                          {v === 0 ? t('settings.androidRenderer.unlimited') : `${v} FPS`}
                        </SelectOption>
                      ))}
                    </Select>
                  }
                />
              </SettingSection>
            )}

            <SettingSection title={t('settings.category.download')} icon={<Download className="h-4 w-4" />}>
              <SettingRow
                label={t('settings.launcher.downloadThreads')}
                description={t('settings.launcher.downloadThreadsDesc')}
                control={
                  <div className="flex items-center gap-2">
                    <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={() => update('downloadThreads', Math.max(1, settings.downloadThreads - 1))} disabled={settings.downloadThreads <= 1}>
                      <Minus className="h-3.5 w-3.5" />
                    </Button>
                    <Input
                      id="downloadThreads"
                      type="number"
                      min={1}
                      max={512}
                      value={settings.downloadThreads}
                      onChange={(e) => update('downloadThreads', Math.max(1, Math.min(512, parseInt(e.target.value) || 1)))}
                      className="w-20 text-center [appearance:textfield] [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                    />
                    <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={() => update('downloadThreads', Math.min(512, settings.downloadThreads + 1))} disabled={settings.downloadThreads >= 512}>
                      <Plus className="h-3.5 w-3.5" />
                    </Button>
                  </div>
                }
              />
              <SettingRow
                label={t('settings.launcher.fileChunkThreads')}
                description={t('settings.launcher.fileChunkThreadsDesc')}
                control={
                  <Select
                    value={String(settings.fileChunkThreads)}
                    onChange={(v) => update('fileChunkThreads', Number(v))}
                    className="w-48"
                  >
                    <SelectOption value="-1">{t('settings.launcher.fileChunkThreadsOff')}</SelectOption>
                    <SelectOption value="0">{t('settings.launcher.fileChunkThreadsAuto')}</SelectOption>
                    {Array.from({ length: 16 }, (_, i) => i + 1).map((n) => (
                      <SelectOption key={n} value={String(n)}>{n}</SelectOption>
                    ))}
                  </Select>
                }
              />
              <SettingRow
                label={t('settings.launcher.downloadTimeout')}
                description={t('settings.launcher.downloadTimeoutDesc')}
                control={
                  <div className="flex items-center gap-2">
                    <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={() => update('downloadTimeout', Math.max(0, settings.downloadTimeout - 5))} disabled={settings.downloadTimeout <= 0}>
                      <Minus className="h-3.5 w-3.5" />
                    </Button>
                    <Input
                      id="downloadTimeout"
                      type="number"
                      min={0}
                      max={120}
                      value={settings.downloadTimeout}
                      onChange={(e) => {
                        // 注意不能用 `parseInt(v) || 15`：0 是文档里的「不超时」，
                        // `0 || 15` 会把它吃掉，导致 0 永远输不进去（issue #133）。
                        const parsed = parseInt(e.target.value, 10)
                        update('downloadTimeout', Number.isNaN(parsed) ? settings.downloadTimeout : Math.max(0, Math.min(120, parsed)))
                      }}
                      className="w-20 text-center [appearance:textfield] [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                    />
                    <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={() => update('downloadTimeout', Math.min(120, settings.downloadTimeout + 5))} disabled={settings.downloadTimeout >= 120}>
                      <Plus className="h-3.5 w-3.5" />
                    </Button>
                  </div>
                }
              />
              <SettingRow
                label={t('settings.launcher.enableHttp3')}
                description={t('settings.launcher.enableHttp3Desc')}
                control={
                  <Switch
                    checked={settings.enableHttp3 === true}
                    onCheckedChange={(c) => update('enableHttp3', c === true)}
                  />
                }
              />
              <SettingRow
                label={t('settings.launcher.http1Parallel')}
                description={t('settings.launcher.http1ParallelDesc')}
                control={
                  <Switch
                    checked={settings.http1Parallel === true}
                    onCheckedChange={(c) => update('http1Parallel', c === true)}
                  />
                }
              />
              <SettingRow
                label={t('settings.launcher.scanSkipJarProbe')}
                description={t('settings.launcher.scanSkipJarProbeDesc')}
                control={
                  <Switch
                    checked={settings.scanSkipJarProbe === true}
                    onCheckedChange={(c) => update('scanSkipJarProbe', c === true)}
                  />
                }
              />
              <SettingRow
                label={t('settings.launcher.fileNaming')}
                description={t('settings.launcher.fileNamingDesc')}
                control={
                  <Select
                    value={settings.fileNaming || (settings.language.startsWith('zh') ? '[{cn}]{name}-{version}' : '{name}-{version}')}
                    onChange={(v) => update('fileNaming', v)}
                    className="w-56"
                  >
                    {(settings.language.startsWith('zh') ? FILE_NAMING_OPTIONS : FILE_NAMING_OPTIONS.filter(o => o.key === '{name}-{version}' || o.key === '{name}')).map((opt) => (
                      <SelectOption key={opt.key} value={opt.key}>{t(`settings.launcher.${opt.label}`)}</SelectOption>
                    ))}
                  </Select>
                }
              />
            </SettingSection>

            <SettingSection title={t('settings.launcher.downloadSource')} icon={<Globe className="h-4 w-4" />}>
              <div className="space-y-3 px-4 py-3">
                {([
                  { key: 'vanillaSourcePreference', value: settings.vanillaSourcePreference },
                  { key: 'modSourcePreference', value: settings.modSourcePreference },
                ] as const).map((row) => (
                  <div key={row.key} className="space-y-2">
                    <Label>{t(`settings.launcher.${row.key}`)}</Label>
                    <div className="flex flex-wrap items-center gap-2">
                      {(['official', 'mirror'] as const).map((pref) => (
                        <button
                          key={pref}
                          disabled={settings.autoSelectSource}
                          onClick={() => update(row.key, pref)}
                          className={cn(
                            'rounded-lg border px-4 py-2 text-sm transition-colors',
                            settings.autoSelectSource && 'pointer-events-none opacity-60',
                            row.value === pref
                              ? 'border-primary bg-primary/10 font-medium text-primary'
                              : 'border-border hover:border-muted-foreground/30',
                          )}
                        >
                          {t(`settings.launcher.sourcePreferenceName.${pref}`)}
                        </button>
                      ))}
                    </div>
                  </div>
                ))}
                <p className="text-xs text-muted-foreground">{t('settings.launcher.sourcePreferenceDesc')}</p>

                <label className="flex cursor-pointer items-center gap-3 pt-1">
                  <Switch
                    checked={settings.autoSelectSource}
                    onCheckedChange={(c) => update('autoSelectSource', c === true)}
                  />
                  <div className="flex items-center gap-1.5">
                    <Zap className="h-3.5 w-3.5 text-amber-400" />
                    <span className="text-sm font-medium">{t('settings.launcher.autoSelectSource')}</span>
                  </div>
                </label>
                <p className="text-xs text-muted-foreground">{t('settings.launcher.autoSelectSourceDesc')}</p>

                {!settings.autoSelectSource && (
                  <p className="text-xs text-muted-foreground">
                    {t('settings.launcher.effectiveSources', {
                      vanilla: t(`settings.launcher.sourceName.${settings.vanillaSourcePreference === 'mirror' ? 'bmclapi' : 'official'}`),
                      mods: t(`settings.launcher.sourceName.${settings.modSourcePreference === 'mirror' ? 'mirror' : 'official'}`),
                    })}
                  </p>
                )}
              </div>
            </SettingSection>

            <SettingSection id="relayNodes" title={t('settings.relayNodes.title')} icon={<Globe className="h-4 w-4" />}>
              <RelayNodesSection
                value={settings.relayNodes}
                // 必须**返回并等待**保存 Promise：`saveSettings` 是 async 的 PUT /settings，
                // 不 await 就调 reload，后端可能在 PUT 落盘前读到旧 settings.json，
                // 用旧节点列表重建客户端却报告成功（评审 finding）。
                onSave={async (nodes) => {
                  const next = { ...settings, relayNodes: nodes }
                  setSettings(next)
                  // throwOnError：保存失败必须抛错，否则会继续 reload 并谎报成功。
                  await saveSettings(next, true)
                }}
              />
            </SettingSection>

            <DeepLinkSection />

            <SettingSection title={t('settings.network.proxy')} icon={<Globe className="h-4 w-4" />}>
              <SettingRow
                label={t('settings.network.proxyMode')}
                description={t('settings.network.proxyModeDesc')}
                control={
                  <Select
                    value={settings.proxyMode}
                    onChange={(v) => update('proxyMode', v as AppSettings['proxyMode'])}
                    className="w-48"
                  >
                    <SelectOption value="off">{t('settings.network.proxyOff')}</SelectOption>
                    <SelectOption value="system">{t('settings.network.proxySystem')}</SelectOption>
                    <SelectOption value="http">HTTP(S)</SelectOption>
                    <SelectOption value="socks5">SOCKS5</SelectOption>
                  </Select>
                }
              />
              {(settings.proxyMode === 'http' || settings.proxyMode === 'socks5') && (
                <SettingRow
                  label={t('settings.network.proxyHost')}
                  description={t('settings.network.proxyHostDesc')}
                  control={
                    <Input
                      id="proxyHost"
                      value={settings.proxyHost}
                      onChange={(e) => update('proxyHost', e.target.value)}
                      placeholder={t('settings.network.proxyHostPlaceholder')}
                      className="max-w-sm font-mono"
                    />
                  }
                />
              )}
              <SettingRow
                label={t('settings.network.ignoreSslCert')}
                description={t('settings.network.ignoreSslCertDesc')}
                control={
                  <Switch
                    checked={settings.ignoreSslCert === true}
                    onCheckedChange={(c) => update('ignoreSslCert', c === true)}
                  />
                }
              />
            </SettingSection>

            <SettingSection title={t('settings.accountBackup.title')} icon={<Key className="h-4 w-4" />}>
              <SettingRow
                label={t('settings.accountBackup.exportLabel')}
                description={t('settings.accountBackup.exportDesc')}
                control={
                  <Button size="sm" variant="outline" onClick={openBackupExport}>
                    {t('settings.accountBackup.exportButton')}
                  </Button>
                }
              />
              <SettingRow
                label={t('settings.accountBackup.importLabel')}
                description={t('settings.accountBackup.importDesc')}
                control={
                  <Button size="sm" variant="outline" onClick={() => { openBackupImport().catch(() => {}) }}>
                    {t('settings.accountBackup.importButton')}
                  </Button>
                }
              />
            </SettingSection>

            <SettingSection title={t('settings.category.storage')} icon={<Database className="h-4 w-4" />}>
              <SettingRow
                label={t('settings.launcher.dataDir')}
                description={t('settings.launcher.dataDirDesc')}
                control={
                  <div className="flex items-center gap-2">
                    <Input value={settings.dataDir} readOnly className="font-mono text-xs" />
                    <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={async () => {
                      const { open } = await import('@tauri-apps/plugin-dialog')
                      const result = await open({ directory: true, multiple: false })
                      if (result) {
                        try {
                          const newPath = await setDataDir(result)
                          update('dataDir', newPath)
                          notify(t('settings.launcher.dataDirChanged'), 'success')
                        } catch {
                          notify(t('settings.launcher.saveFailed'), 'error')
                        }
                      }
                    }}>
                      <FolderOpen className="h-3.5 w-3.5" />
                    </Button>
                  </div>
                }
              />
              <SettingRow
                label={t('settings.launcher.versionListCache')}
                description={[t('settings.launcher.versionListCacheDesc'), cacheStatText(cacheStats?.forgeVersions)].filter(Boolean).join('\n')}
                control={
                  <Button size="sm" variant="outline" onClick={handleClearCache} disabled={clearingCache}>
                    <MorphActionIcon active={clearingCache} busy={RotateCwData} rest={Trash2Data} className="h-4 w-4" />
                    {t('settings.launcher.clearCache')}
                  </Button>
                }
              />
              <SettingRow
                label={t('settings.launcher.curseforgeConcurrency')}
                description={t('settings.launcher.curseforgeConcurrencyDesc')}
                control={
                  <div className="flex items-center gap-2">
                    <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={() => update('curseforgeVersionFetchConcurrency', Math.max(1, Math.min(20, settings.curseforgeVersionFetchConcurrency - 1)))} disabled={settings.curseforgeVersionFetchConcurrency <= 1}>
                      <Minus className="h-3.5 w-3.5" />
                    </Button>
                    <Input
                      id="curseforgeVersionFetchConcurrency"
                      type="number"
                      min={1}
                      max={20}
                      value={settings.curseforgeVersionFetchConcurrency}
                      onChange={(e) => update('curseforgeVersionFetchConcurrency', Math.max(1, Math.min(20, parseInt(e.target.value) || 1)))}
                      className="w-20 text-center [appearance:textfield] [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                    />
                    <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={() => update('curseforgeVersionFetchConcurrency', Math.min(20, settings.curseforgeVersionFetchConcurrency + 1))} disabled={settings.curseforgeVersionFetchConcurrency >= 20}>
                      <Plus className="h-3.5 w-3.5" />
                    </Button>
                  </div>
                }
              />
              <SettingRow
                label={t('settings.launcher.curseforgeTtl')}
                description={t('settings.launcher.curseforgeTtlDesc')}
                control={
                  <div className="flex items-center gap-2">
                    <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={() => update('curseforgeVersionCacheTtlSeconds', Math.max(0, settings.curseforgeVersionCacheTtlSeconds - 10))} disabled={settings.curseforgeVersionCacheTtlSeconds <= 0}>
                      <Minus className="h-3.5 w-3.5" />
                    </Button>
                    <Input
                      id="curseforgeVersionCacheTtlSeconds"
                      type="number"
                      min={0}
                      max={3600}
                      value={settings.curseforgeVersionCacheTtlSeconds}
                      onChange={(e) => update('curseforgeVersionCacheTtlSeconds', Math.max(0, Math.min(3600, parseInt(e.target.value) || 0)))}
                      className="w-20 text-center [appearance:textfield] [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                    />
                    <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={() => update('curseforgeVersionCacheTtlSeconds', Math.min(3600, settings.curseforgeVersionCacheTtlSeconds + 10))} disabled={settings.curseforgeVersionCacheTtlSeconds >= 3600}>
                      <Plus className="h-3.5 w-3.5" />
                    </Button>
                  </div>
                }
              />
              <SettingRow
                label={t('settings.launcher.curseforgeCache')}
                description={t('settings.launcher.curseforgeCacheDesc')}
                control={
                  <Button size="sm" variant="outline" onClick={handleClearCurseForgeCache} disabled={clearingCurseForgeCache}>
                    <MorphActionIcon active={clearingCurseForgeCache} busy={RotateCwData} rest={Trash2Data} className="h-4 w-4" />
                    {t('settings.launcher.clearCurseforgeCache')}
                  </Button>
                }
              />
              <SettingRow
                label={t('settings.launcher.neoforgeCache')}
                description={[t('settings.launcher.neoforgeCacheDesc'), cacheStatText(cacheStats?.neoforge)].filter(Boolean).join('\n')}
                control={
                  <Button size="sm" variant="outline" onClick={handleClearNeoForgeCache} disabled={clearingNeoForgeCache}>
                    <MorphActionIcon active={clearingNeoForgeCache} busy={RotateCwData} rest={Trash2Data} className="h-4 w-4" />
                    {t('settings.launcher.clearNeoforgeCache')}
                  </Button>
                }
              />
              <SettingRow
                label={t('settings.launcher.ftbCache')}
                description={[t('settings.launcher.ftbCacheDesc'), cacheStatText(cacheStats?.ftb)].filter(Boolean).join('\n')}
                control={
                  <Button size="sm" variant="outline" onClick={handleClearFtbCache} disabled={clearingFtbCache}>
                    <MorphActionIcon active={clearingFtbCache} busy={RotateCwData} rest={Trash2Data} className="h-4 w-4" />
                    {t('settings.launcher.clearFtbCache')}
                  </Button>
                }
              />
              <SettingRow
                label={t('settings.launcher.modsListCache')}
                description={[t('settings.launcher.modsListCacheDesc'), cacheStatText(cacheStats?.modsList)].filter(Boolean).join('\n')}
                control={
                  <Button size="sm" variant="outline" onClick={handleClearModsListCache} disabled={clearingModsListCache}>
                    <MorphActionIcon active={clearingModsListCache} busy={RotateCwData} rest={Trash2Data} className="h-4 w-4" />
                    {t('settings.launcher.clearModsListCache')}
                  </Button>
                }
              />
              <SettingRow
                label={t('settings.launcher.modUpdatesCache')}
                description={[t('settings.launcher.modUpdatesCacheDesc'), cacheStatText(cacheStats?.modUpdates)].filter(Boolean).join('\n')}
                control={
                  <Button size="sm" variant="outline" onClick={handleClearModUpdatesCache} disabled={clearingModUpdatesCache}>
                    <MorphActionIcon active={clearingModUpdatesCache} busy={RotateCwData} rest={Trash2Data} className="h-4 w-4" />
                    {t('settings.launcher.clearModUpdatesCache')}
                  </Button>
                }
              />
              <SettingRow
                label={t('settings.launcher.modpackTemp')}
                description={[t('settings.launcher.modpackTempDesc'), cacheStatText(cacheStats?.modpackTemp)].filter(Boolean).join('\n')}
                control={
                  <Button size="sm" variant="outline" onClick={handleClearModpackTemp} disabled={clearingModpackTemp}>
                    <MorphActionIcon active={clearingModpackTemp} busy={RotateCwData} rest={Trash2Data} className="h-4 w-4" />
                    {t('settings.launcher.clearModpackTemp')}
                  </Button>
                }
              />
            </SettingSection>

            </div>
          </TabContent>
          <TabContent direction="vertical" activeTab={category} tabId="java">
            <div className="space-y-6">
              <SettingSection title={t('settings.java.title')} icon={<Coffee className="h-4 w-4" />}>
                <div className="flex items-center justify-between gap-4 px-4 py-3">
                  <div className="flex flex-wrap items-center gap-2">
                    <Button size="sm" onClick={() => handleScan('quick')} disabled={scanning !== 'idle'}>
                      <MorphActionIcon active={scanning === 'quick'} busy={RotateCwData} rest={SearchData} className="h-4 w-4" />
                      {t('settings.java.quickScan')}
                    </Button>
                    <Button size="sm" variant="secondary" onClick={() => handleScan('deep')} disabled={scanning !== 'idle'}>
                      <MorphActionIcon active={scanning === 'deep'} busy={RotateCwData} rest={ZapData} className="h-4 w-4" />
                      {t('settings.java.deepScan')}
                    </Button>
                    <Button size="sm" variant="outline" onClick={handleManualAdd} disabled={scanning !== 'idle'}>
                      <Plus className="h-4 w-4" />
                      {t('settings.java.manualAdd')}
                    </Button>
                    <Button size="sm" variant="ghost" onClick={handleOpenJavaDownload} disabled={downloadLoading}>
                      <Download className="h-4 w-4" />
                      {t('settings.java.downloadJava')}
                    </Button>
                    <Tooltip content={t('settings.java.refreshList')}>
                      <Button size="sm" variant="ghost" onClick={handleRefresh} disabled={scanning !== 'idle'}>
                        <RotateCw className={cn('h-4 w-4', scanning !== 'idle' && 'animate-spin')} />
                      </Button>
                    </Tooltip>
                    <label className="flex items-center gap-2 text-sm text-muted-foreground">
                      <Switch checked={showInvalid} onCheckedChange={(v) => setShowInvalid(v === true)} />
                      {t('settings.java.showInvalid')}
                    </label>
                  </div>
                  <div className="flex shrink-0 items-center gap-3 text-sm">
                    <span className="text-muted-foreground">{t('settings.java.detected')} <span className="font-medium text-foreground">{runtimes.length}</span></span>
                    <span className="text-muted-foreground">{t('settings.java.available')} <span className="font-medium text-primary">{validCount}</span></span>
                  </div>
                </div>

                  {scanning !== 'idle' && (
                    <div className="flex items-center gap-3 rounded-lg bg-muted/50 px-4 py-3">
                      <RotateCw className="h-4 w-4 animate-spin text-primary" />
                      <span className="text-sm text-muted-foreground">{t('settings.java.scanningRuntime')}</span>
                    </div>
                  )}

                  {scanning === 'idle' && listRuntimes.length === 0 && (
                    <div className="flex flex-col items-center gap-4 py-12 text-center">
                      <div className="flex h-16 w-16 items-center justify-center rounded-2xl bg-muted">
                        <Coffee className="h-7 w-7 text-muted-foreground" />
                      </div>
                      <div>
                        <p className="text-sm font-medium text-foreground">{t('settings.java.noRuntimeDetected')}</p>
                        <p className="mt-1 text-xs text-muted-foreground">{t('settings.java.noRuntimeHint')}</p>
                      </div>
                      <Button size="sm" onClick={() => handleScan('quick')}>
                        <Search className="h-4 w-4" />
                        {t('settings.java.startScan')}
                      </Button>
                    </div>
                  )}

                  {scanning === 'idle' && listRuntimes.length > 0 && (
                    <div ref={javaAnimRef} className="space-y-1 p-4">
                      {listRuntimes.map((j, i) => (
                        <div
                          key={i}
                          data-key={j.path}
                          className="glass-surface flex items-center gap-3 rounded-lg border border-border bg-card px-4 py-3 transition-colors hover:!border-muted-foreground/30"
                        >
                          <div className={cn('flex h-9 w-9 shrink-0 items-center justify-center rounded-lg', j.state === 'Valid' ? 'bg-green-500/10 text-green-600' : 'bg-destructive/15 text-destructive')}>
                            <FontAwesomeIcon icon={faJava} className="h-5 w-5" />
                          </div>

                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2 min-w-0">
                              <Tooltip content={j.name}><span className="min-w-0 truncate text-sm font-medium">{j.name}</span></Tooltip>
                              <Badge variant="outline" className="h-5 px-1.5 text-[10px]">{j.type}</Badge>
                              {j.discoveredBy === 'Custom' && <Badge variant="secondary" className="h-5 px-1.5 text-[10px]">{t('settings.java.manualAdd')}</Badge>}
                              {j.state === 'Valid' ? (
                                <span className="rounded-full bg-primary/10 px-2 py-0.5 text-[10px] font-medium text-primary">{t('settings.java.usable')}</span>
                              ) : (
                                <span className="rounded-full bg-destructive/10 px-2 py-0.5 text-[10px] font-medium text-destructive">{t('settings.java.unusable')}</span>
                              )}
                            </div>
                            <div className="mt-0.5 flex items-center gap-3 text-xs text-muted-foreground">
                              <span className="flex items-center gap-1">
                                <Tag className="h-3 w-3" />
                                {t('common.version')} {j.version}
                              </span>
                              <span className="flex items-center gap-1">
                                <Monitor className="h-3 w-3" />
                                {j.arch}
                              </span>
                            </div>
                            <div className="mt-1 flex items-center gap-1.5 text-xs text-muted-foreground/60">
                              <Folder className="h-3 w-3 shrink-0" />
                              <span className="truncate">{j.path}</span>
                            </div>
                          </div>

                          <div className="flex shrink-0 items-center gap-0.5">
                            <Tooltip content={t('settings.java.openFolder')}>
                              <Button size="icon" variant="ghost" className="h-8 w-8" onClick={() => handleOpenFolder(j.path)}>
                                <FolderOpen className="h-3.5 w-3.5" />
                              </Button>
                            </Tooltip>
                            {j.discoveredBy === 'Custom' && (
                              <Tooltip content={t('common.delete')}>
                                <Button size="icon" variant="ghost" className="h-8 w-8 text-destructive/70 hover:text-destructive" onClick={() => handleDelete(j.path)} disabled={removingPath === j.path}>
                                  <Trash2 className="h-3.5 w-3.5" />
                                </Button>
                              </Tooltip>
                            )}
                          </div>
                        </div>
                      ))}
                    </div>
                  )}

                  <div className="mx-4 mb-4 flex items-center gap-2 rounded-lg bg-muted/50 px-4 py-2.5 text-xs text-muted-foreground">
                    <Info className="h-3.5 w-3.5 text-primary" />
                    <span>{javaStatus}</span>
                    <span className="ml-auto">
                      {runtimes.length > 0 && t('settings.java.availableCount', { valid: validCount, total: runtimes.length })}
                    </span>
                  </div>
              </SettingSection>

              <SettingSection title={t('settings.java.defaultConfig')} icon={<SlidersHorizontal className="h-4 w-4" />}>
                <SettingRow
                  label={t('settings.java.defaultRuntime')}
                  description={t('settings.java.defaultRuntimeDesc')}
                  control={
                    <Select value={settings.defaultJavaPath} onChange={(v) => update('defaultJavaPath', v)}>
                      <SelectOption value="">{t('settings.java.autoSelect')}</SelectOption>
                      {runtimes.filter((j) => j.state === 'Valid').map((j, i) => (
                        <SelectOption key={i} value={j.path}>{j.name} - {j.version} ({j.arch})</SelectOption>
                      ))}
                    </Select>
                  }
                />
                <div className="space-y-2 px-4 py-3">
                  <Label>{t('settings.java.memoryAllocation')}</Label>
                    <div className="flex items-center gap-2">
                      <button onClick={() => {
                        const next = { ...settings, memoryMode: 'auto' as const }
                        if (sysInfo) next.defaultMaxMemory = memoryAutoMb(sysInfo.memory)
                        setSettings(next)
                        saveSettings(next)
                        notify(t('settings.saved'), 'success')
                      }} className={cn('inline-flex items-center gap-1.5 h-9 rounded-lg border px-3.5 text-sm transition-colors', settings.memoryMode === 'auto' ? 'border-primary bg-primary/10 font-medium text-primary' : 'border-border hover:border-muted-foreground/30')}>
                        <Bot className="h-3.5 w-3.5" />{t('settings.java.memoryAuto')}
                      </button>
                      <button onClick={() => update('memoryMode', 'custom')} className={cn('inline-flex items-center gap-1.5 h-9 rounded-lg border px-3.5 text-sm transition-colors', settings.memoryMode === 'custom' ? 'border-primary bg-primary/10 font-medium text-primary' : 'border-border hover:border-muted-foreground/30')}>
                        <SlidersHorizontal className="h-3.5 w-3.5" />{t('settings.java.memoryCustom')}
                      </button>
                    </div>

                    {sysInfo ? (
                      <>
                        <div className="flex items-center gap-3 py-1">
                          <input
                            type="range"
                            min={MEMORY_MIN_MB}
                            max={memorySliderMax(sysInfo.memory)}
                            step={MEMORY_STEP_MB}
                            value={settings.defaultMaxMemory}
                            disabled={settings.memoryMode === 'auto'}
                            onChange={(e) => update('defaultMaxMemory', parseInt(e.target.value))}
                            className={cn('flex-1', settings.memoryMode === 'auto' && 'pointer-events-none opacity-60')}
                          />
                          <span className="w-28 shrink-0 text-right text-sm tabular-nums text-muted-foreground">
                            {settings.defaultMaxMemory >= 1024 ? `${(settings.defaultMaxMemory / 1024).toFixed(1)} GiB` : `${settings.defaultMaxMemory} MiB`}
                          </span>
                        </div>

                        {(() => {
                          const totalMb = sysInfo.memory
                          const availMb = sysInfo.availableMemory
                          const usedMb = Math.max(0, totalMb - availMb)
                          const gameMb = Math.min(settings.defaultMaxMemory, totalMb)
                          const totalPx = totalMb
                          const usedPct = (usedMb / totalPx) * 100
                          const gamePct = Math.min((gameMb / totalPx) * 100, Math.max(0, 100 - usedPct))
                          return (
                            <div className="space-y-1">
                              <div className="flex h-2 overflow-hidden rounded-full bg-muted">
                                <div className="rounded-l-full bg-primary/30 transition-all" style={{ width: `${usedPct}%` }} />
                                <div className="bg-primary transition-all" style={{ width: `${gamePct}%` }} />
                              </div>
                              <div className="flex justify-between text-[11px] text-muted-foreground">
                                <span>{t('settings.java.totalMemory', { value: (totalMb / 1024).toFixed(1) })}</span>
                                <span>{t('settings.java.usedMemory', { value: (usedMb / 1024).toFixed(1) })}</span>
                                <span>{t('settings.java.gameMemory', { value: (gameMb / 1024).toFixed(1) })}</span>
                                <span>{t('settings.java.remainingMemory', { value: (Math.max(0, availMb - settings.defaultMaxMemory) / 1024).toFixed(1) })}</span>
                              </div>
                            </div>
                          )
                        })()}
                      </>
                    ) : (
                      <div className="flex items-center gap-3">
                        <input
                          type="range"
                          min={MEMORY_MIN_MB}
                          max={memorySliderMax(16384)}
                          step={MEMORY_STEP_MB}
                          value={settings.defaultMaxMemory}
                          disabled={settings.memoryMode === 'auto'}
                          onChange={(e) => update('defaultMaxMemory', parseInt(e.target.value))}
                          className={cn('flex-1', settings.memoryMode === 'auto' && 'pointer-events-none opacity-60')}
                        />
                        <span className="w-28 shrink-0 text-right text-sm tabular-nums text-muted-foreground">
                          {settings.defaultMaxMemory >= 1024 ? `${(settings.defaultMaxMemory / 1024).toFixed(1)} GiB` : `${settings.defaultMaxMemory} MiB`}
                        </span>
                      </div>
                    )}
                  </div>

                <div className="px-4 py-3">
                  <div className="mb-2 flex items-start gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 p-2.5 text-xs text-amber-600 dark:text-amber-400">
                    <TriangleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                    <span>{t('settings.java.jvmArgsWarning')}</span>
                  </div>
                  <textarea
                    value={settings.jvmArgs}
                    onChange={(e) => update('jvmArgs', e.target.value)}
                    placeholder="-Xmx2G -XX:+UseG1GC"
                    rows={4}
                    className="w-full rounded-md border border-input bg-background px-3 py-2 text-sm shadow-sm focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring resize-y font-mono"
                  />
                </div>
              </SettingSection>
            </div>
          </TabContent>

          <TabContent direction="vertical" activeTab={category} tabId="appearance">
            <div className="space-y-6">
              <SettingSection title={t('settings.appearance.theme')} icon={<Palette className="h-4 w-4" />}>
                <SettingRow
                  label={t('settings.appearance.themeMode')}
                  control={
                    <Select value={settings.theme} onChange={(v) => update('theme', v as AppSettings['theme'])} className="w-48">
                      <SelectOption value="dark">{t('settings.appearance.dark')}</SelectOption>
                      <SelectOption value="light">{t('settings.appearance.light')}</SelectOption>
                      <SelectOption value="system">{t('settings.appearance.themeSystem')}</SelectOption>
                    </Select>
                  }
                />

                <SettingRow
                  label={t('settings.appearance.themePreset')}
                  control={
                    <Select value={settings.themePreset} onChange={(v) => update('themePreset', v as AppSettings['themePreset'])} className="w-56">
                      <SelectOption value="default">Qomicex Default</SelectOption>
                      {THEME_PRESETS.map((preset) => <SelectOption key={preset.value} value={preset.value}>{preset.label}</SelectOption>)}
                    </Select>
                  }
                />

                <SettingRow
                  label={t('settings.appearance.themeColor')}
                  description={t('settings.appearance.themeColorDesc')}
                  control={
                    <div className="flex flex-wrap items-center justify-end gap-2">
                      <Tooltip content={t('settings.appearance.themeColorBackground')}>
                        <button
                          type="button"
                          onClick={() => update('themeColor', THEME_COLOR_MODE_BACKGROUND)}
                          className={cn(
                            'flex h-7 w-7 items-center justify-center rounded-full border-2 transition',
                            settings.themeColor === THEME_COLOR_MODE_BACKGROUND
                              ? 'border-foreground ring-2 ring-primary/40'
                              : 'border-border/60 hover:border-foreground/50'
                          )}
                          style={{ background: 'conic-gradient(#f87171,#fbbf24,#34d399,#60a5fa,#a78bfa,#f87171)' }}
                        >
                          <Image className="h-3 w-3 text-foreground" />
                        </button>
                      </Tooltip>
                        {THEME_COLOR_PRESETS.map((p) => (
                          <Tooltip key={p.value} content={p.label}>
                            <button
                              type="button"
                              onClick={() => update('themeColor', p.value)}
                              className={cn(
                                'h-7 w-7 rounded-full border-2 transition',
                                (settings.themeColor && settings.themeColor.toLowerCase() === p.value)
                                  ? 'border-foreground ring-2 ring-primary/40'
                                  : 'border-border/60 hover:border-foreground/50'
                              )}
                              style={{ backgroundColor: p.value }}
                            />
                          </Tooltip>
                        ))}
                      <Tooltip content={t('settings.appearance.themeColorCustom')}>
                        <div className="relative h-7 w-7 overflow-hidden rounded-full border border-border/60">
                          <input
                            type="color"
                            value={(settings.themeColor && normalizeHex(settings.themeColor)) || DEFAULT_THEME_COLOR}
                            onChange={(e) => update('themeColor', e.target.value)}
                            className="absolute -inset-2 h-12 w-12 cursor-pointer"
                          />
                        </div>
                      </Tooltip>
                      <Tooltip content={t('settings.appearance.themeColorReset')}>
                        <Button
                          size="sm"
                          variant="ghost"
                          className="h-7 px-2 text-xs"
                          onClick={() => update('themeColor', '')}
                        >
                          {t('settings.appearance.themeColorReset')}
                        </Button>
                      </Tooltip>
                    </div>
                  }
                />
              </SettingSection>

              <SettingSection title={t('settings.appearance.componentMaterial')} icon={<SlidersHorizontal className="h-4 w-4" />}>
                <SettingRow
                  label={t('settings.appearance.componentMaterial')}
                  control={
                    <Select
                      value={settings.componentMaterial ?? 'default'}
                      onChange={(v) => {
                        update('componentMaterial', v as 'default' | 'frosted' | 'acrylic' | 'aero')
                      }}
                      className="w-48"
                    >
                      <SelectOption value="default">{t('settings.appearance.componentMaterialDefault')}</SelectOption>
                      <SelectOption value="frosted">{t('settings.appearance.componentMaterialFrosted')}</SelectOption>
                      <SelectOption value="acrylic">{t('settings.appearance.componentMaterialAcrylic')}</SelectOption>
                      <SelectOption value="aero">{t('settings.appearance.componentMaterialAero')}</SelectOption>
                    </Select>
                  }
                />
                {settings.componentMaterial !== 'default' && (
                  <div className="space-y-2 px-4 py-3">
                    <div className="flex items-center gap-3">
                      <input
                        type="range"
                        min={2}
                        max={40}
                        step={1}
                        value={settings.glassBlur ?? 18}
                        onChange={(e) => update('glassBlur', parseInt(e.target.value))}
                        className="flex-1"
                      />
                      <span className="w-12 shrink-0 text-sm tabular-nums text-muted-foreground">{settings.glassBlur ?? 18}px</span>
                    </div>
                    <div className="flex justify-between text-[11px] text-muted-foreground">
                      <span>{t('settings.appearance.glassBlurLow')}</span>
                      <span>{t('settings.appearance.glassBlurHigh')}</span>
                    </div>
                  </div>
                )}
                {(settings.componentMaterial ?? 'default') === 'default' && (
                  <>
                    <SettingRow
                      label={t('settings.appearance.cardOpacity')}
                      description={t('settings.appearance.cardOpacityDesc')}
                      control={
                        <div className="w-44 space-y-1">
                          <div className="flex items-center gap-3">
                            <input
                              type="range"
                              min={0}
                              max={100}
                              step={1}
                              value={settings.cardOpacity ?? 50}
                              onChange={(e) => update('cardOpacity', parseInt(e.target.value))}
                              className="flex-1"
                            />
                            <span className="w-12 shrink-0 text-right text-sm tabular-nums text-muted-foreground">{settings.cardOpacity ?? 50}%</span>
                          </div>
                          <div className="flex justify-between text-[11px] text-muted-foreground">
                            <span>{t('settings.appearance.transparent')}</span>
                            <span>{t('settings.appearance.opaque')}</span>
                          </div>
                        </div>
                      }
                    />
                    <SettingRow
                      label={t('settings.appearance.cardBorderColor')}
                      description={t('settings.appearance.cardBorderColorDesc')}
                      control={
                        <div className="flex items-center gap-2">
                          <div className="relative h-7 w-7 overflow-hidden rounded-full border border-border/60">
                            <input
                              type="color"
                              value={(settings.cardBorderColor && normalizeHex(settings.cardBorderColor)) || '#888888'}
                              onChange={(e) => update('cardBorderColor', e.target.value)}
                              className="absolute -inset-2 h-12 w-12 cursor-pointer"
                            />
                          </div>
                          <Button
                            size="sm"
                            variant="ghost"
                            className="h-7 px-2 text-xs"
                            onClick={() => update('cardBorderColor', '')}
                          >
                            {t('settings.appearance.themeColorReset')}
                          </Button>
                        </div>
                      }
                    />
                    <SettingRow
                      label={t('settings.appearance.cardBorderWidth')}
                      description={t('settings.appearance.cardBorderWidthDesc')}
                      control={
                        <div className="w-44 space-y-1">
                          <div className="flex items-center gap-3">
                            <input
                              type="range"
                              min={0}
                              max={4}
                              step={1}
                              value={settings.cardBorderWidth ?? 1}
                              onChange={(e) => update('cardBorderWidth', parseInt(e.target.value))}
                              className="flex-1"
                            />
                            <span className="w-12 shrink-0 text-right text-sm tabular-nums text-muted-foreground">{settings.cardBorderWidth ?? 1}px</span>
                          </div>
                          <div className="flex justify-between text-[11px] text-muted-foreground">
                            <span>{t('settings.appearance.borderNone')}</span>
                            <span>{t('settings.appearance.borderThick')}</span>
                          </div>
                        </div>
                      }
                    />
                  </>
                )}
                <SettingRow
                  label={t('settings.appearance.dialogOpacity')}
                  description={t('settings.appearance.dialogOpacityDesc')}
                  control={
                    <div className="w-44 space-y-1">
                      <div className="flex items-center gap-3">
                        <input
                          type="range"
                          min={0}
                          max={100}
                          step={1}
                          value={settings.dialogOpacity ?? 75}
                          onChange={(e) => update('dialogOpacity', parseInt(e.target.value))}
                          className="flex-1"
                        />
                        <span className="w-12 shrink-0 text-right text-sm tabular-nums text-muted-foreground">{settings.dialogOpacity ?? 75}%</span>
                      </div>
                      <div className="flex justify-between text-[11px] text-muted-foreground">
                        <span>{t('settings.appearance.transparent')}</span>
                        <span>{t('settings.appearance.opaque')}</span>
                      </div>
                    </div>
                  }
                />
              </SettingSection>

              <SettingSection title={t('settings.appearance.cornerRadius')} icon={<Monitor className="h-4 w-4" />}>
                <SettingRow
                  label={t('settings.appearance.windowCorners')}
                  description={t('settings.appearance.windowCornersDesc')}
                  control={
                    <Switch
                      checked={settings.windowCorners}
                      onCheckedChange={(c) => update('windowCorners', c === true)}
                    />
                  }
                />
                <SettingRow
                  label={t('settings.appearance.cornerRadius')}
                  control={
                    <div className="w-44 space-y-1">
                      <div className="flex items-center gap-3">
                        <input
                          type="range"
                          min={0}
                          max={16}
                          step={1}
                          value={settings.cornerRadius}
                          onChange={(e) => update('cornerRadius', parseInt(e.target.value))}
                          className="flex-1"
                        />
                        <span className="w-10 shrink-0 text-right text-sm tabular-nums text-muted-foreground">{settings.cornerRadius}px</span>
                      </div>
                      <div className="flex justify-between text-[11px] text-muted-foreground">
                        <span>{t('settings.appearance.cornerSharp')}</span>
                        <span>{t('settings.appearance.cornerDefault')}</span>
                        <span>{t('settings.appearance.cornerLarge')}</span>
                      </div>
                    </div>
                  }
                />
              </SettingSection>

              <SettingSection title={t('settings.appearance.font')} icon={<Palette className="h-4 w-4" />}>
                <SettingRow
                  label={t('settings.appearance.fontFamily')}
                  description={t('settings.appearance.fontDesc')}
                  control={
                    <Select
                      value={settings.fontFamily || ''}
                      onChange={(v) => update('fontFamily', v || '')}
                      placeholder={t('settings.appearance.fontDefault')}
                      className="w-full max-w-sm"
                    >
                      {fontList.length === 0 ? (
                        <SelectOption value="" disabled>{t('common.loading')}</SelectOption>
                      ) : (
                        fontList.map((f) => (
                          <SelectOption key={f} value={f}>{f}</SelectOption>
                        ))
                      )}
                    </Select>
                  }
                />
                <div className="px-4 py-3">
                  <div className="rounded-lg border px-4 pb-4 pt-3"
                    style={{ fontFamily: settings.fontFamily ? `'${settings.fontFamily.replace(/['"]/g, '')}', sans-serif` : undefined }}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-sm font-medium">{t('settings.appearance.fontPreviewTitle')}</span>
                      {settings.fontFamily && (
                        <Button variant="ghost" size="sm" className="h-7 px-2 text-xs" onClick={() => update('fontFamily', '')}>
                          <RotateCw className="mr-1 h-3 w-3" />
                          {t('settings.appearance.fontReset')}
                        </Button>
                      )}
                    </div>
                    <div className="mt-1 text-xs leading-relaxed text-muted-foreground">
                      {t('settings.appearance.fontPreviewText')}
                    </div>
                  </div>
                </div>
              </SettingSection>

              <SettingSection title={t('settings.appearance.background')} icon={<Palette className="h-4 w-4" />}>
                <div className="space-y-2 px-4 py-3">
                  <div className="flex items-center justify-between">
                    <Label>{t('settings.appearance.backgroundImage')}</Label>
                    <Button variant="ghost" size="sm" onClick={() => void loadBackgrounds()}>
                      <RotateCw className="h-3 w-3" />
                    </Button>
                  </div>
                  <div className="flex flex-wrap gap-2">
                    {backgrounds.length === 0 ? (
                      <p className="w-full text-xs text-muted-foreground">{t('settings.appearance.noBackgrounds')}</p>
                    ) : (
                      backgrounds.map((name, index) => (
                        <button
                          key={name}
                          title={
                            bgKind(name) === 'video' && !MEDIA_PLAYBACK_SUPPORTED
                              ? t('settings.appearance.videoUnsupported')
                              : undefined
                          }
                          onClick={() => {
                            const next = { ...settings, backgroundImage: name, backgroundRandom: false }
                            setSettings(next)
                            saveSettings(next)
                            notify(t('settings.saved'), 'success')
                          }}
                          className={cn(
                            'group relative h-16 w-28 overflow-hidden rounded-lg border-2 transition-colors',
                            !settings.backgroundRandom && settings.backgroundImage === name
                              ? 'border-primary'
                              : 'border-border hover:border-muted-foreground/30'
                          )}
                        >
                          <BackgroundPreview
                            name={name}
                            url={apiUrl(`/settings/backgrounds/${encodeURIComponent(name)}`)}
                            generation={backgroundsGeneration}
                            index={index}
                            className="h-full w-full object-cover transition-opacity group-hover:opacity-80"
                          />
                          <span className="absolute inset-x-0 bottom-0 truncate bg-gradient-to-t from-black/60 to-transparent px-1 pb-0.5 pt-3 text-[10px] leading-tight text-white">
                            {name}
                          </span>
                        </button>
                      ))
                    )}
                  </div>
                  <div className="flex items-center gap-2 pt-0.5">
                    <Button variant="outline" size="sm" onClick={handleOpenBackgrounds}>
                      <FolderOpen className="mr-1 h-3 w-3" /> {t('settings.appearance.openFolder')}
                    </Button>
                    <p className="text-xs text-muted-foreground">{t('settings.appearance.backgroundsHint')}</p>
                  </div>
                </div>

                <SettingRow
                  label={t('settings.appearance.backgroundRandom')}
                  description={t('settings.appearance.backgroundRandomDesc')}
                  control={
                    <Switch
                      checked={settings.backgroundRandom}
                      onCheckedChange={(c) => {
                        update('backgroundRandom', c === true)
                        if (c && !settings.backgroundImage) update('backgroundImage', 'random')
                      }}
                    />
                  }
                />

                <SettingRow
                  label={t('settings.appearance.backgroundAnimations')}
                  description={t('settings.appearance.backgroundAnimationsDesc')}
                  control={
                    <Switch
                      checked={settings.backgroundAnimationsEnabled !== false}
                      onCheckedChange={(c) => update('backgroundAnimationsEnabled', c === true)}
                    />
                  }
                />

                <SettingRow
                  label={t('settings.appearance.backgroundVideo')}
                  // 没有解码后端时直接把原因写在行里，开关同时禁用（否则打开也没反应）
                  description={
                    MEDIA_PLAYBACK_SUPPORTED
                      ? t('settings.appearance.backgroundVideoDesc')
                      : t('settings.appearance.videoUnsupported')
                  }
                  control={
                    <Tooltip
                      content={
                        MEDIA_PLAYBACK_SUPPORTED
                          ? t('settings.appearance.backgroundVideoDesc')
                          : t('settings.appearance.videoUnsupported')
                      }
                    >
                      <span className="inline-flex">
                        <Switch
                          checked={MEDIA_PLAYBACK_SUPPORTED && settings.backgroundVideoEnabled === true}
                          disabled={!MEDIA_PLAYBACK_SUPPORTED}
                          onCheckedChange={(c) => update('backgroundVideoEnabled', c === true)}
                        />
                      </span>
                    </Tooltip>
                  }
                />

                {settings.backgroundImage && (
                  <div className="px-4 py-3">
                    <>
                      {!settings.backgroundRandom && (
                        <Button variant="ghost" size="sm" onClick={() => update('backgroundImage', '')}>
                          <Trash2 className="mr-1 h-3 w-3" /> {t('settings.appearance.clearBackground')}
                        </Button>
                      )}
                      <div className="grid grid-cols-2 gap-4 pt-1">
                        <div className="space-y-1.5">
                          <div className="flex items-center justify-between">
                            <Label>{t('settings.appearance.opacity')}</Label>
                            <span className="text-xs tabular-nums text-muted-foreground">{settings.bgOverlayOpacity}%</span>
                          </div>
                          <input type="range" min={0} max={100} value={settings.bgOverlayOpacity} onChange={(e) => update('bgOverlayOpacity', parseInt(e.target.value))} className="w-full" />
                          <div className="flex justify-between text-[11px] text-muted-foreground">
                            <span>{t('settings.appearance.transparent')}</span>
                            <span>{t('settings.appearance.opaque')}</span>
                          </div>
                        </div>
                        <div className="space-y-1.5">
                          <div className="flex items-center justify-between">
                            <Label>{t('settings.appearance.blur')}</Label>
                            <span className="text-xs tabular-nums text-muted-foreground">{settings.bgBlur}px</span>
                          </div>
                          <input type="range" min={0} max={20} step={0.5} value={settings.bgBlur} onChange={(e) => update('bgBlur', parseFloat(e.target.value))} className="w-full" />
                          <div className="flex justify-between text-[11px] text-muted-foreground">
                            <span>{t('settings.appearance.sharp')}</span>
                            <span>{t('settings.appearance.blur')}</span>
                          </div>
                        </div>
                      </div>
                    </>
                  </div>
                )}
              </SettingSection>

              <SettingSection title={t('settings.appearance.watermark')} icon={<Palette className="h-4 w-4" />}>
                <SettingRow
                  label={t('settings.appearance.watermarkEnabled')}
                  description={t('settings.appearance.watermarkEnabledDesc')}
                  control={
                    <Switch
                      checked={settings.watermarkEnabled}
                      onCheckedChange={(c) => update('watermarkEnabled', c === true)}
                    />
                  }
                />
                {settings.watermarkEnabled && (
                  <div className="space-y-2 px-4 py-3">
                    <Label htmlFor="watermarkText">{t('settings.appearance.watermarkText')}</Label>
                    <Input id="watermarkText" value={settings.watermarkText} onChange={(e) => update('watermarkText', e.target.value)} placeholder="Qomicex" />
                    <Label htmlFor="watermarkSubtext">{t('settings.appearance.watermarkSubtext')}</Label>
                    <Input id="watermarkSubtext" value={settings.watermarkSubtext} onChange={(e) => update('watermarkSubtext', e.target.value)} placeholder={t('settings.appearance.watermarkSubtextPlaceholder')} />
                  </div>
                )}
              </SettingSection>

              <SettingSection title={t('settings.appearance.animations')} icon={<Palette className="h-4 w-4" />}>
                <AnniversarySetting />
                <SettingRow
                  label={t('settings.appearance.animations')}
                  description={t('settings.appearance.animationsDesc')}
                  control={
                    <Switch
                      checked={settings.animationsEnabled}
                      onCheckedChange={(c) => update('animationsEnabled', c === true)}
                    />
                  }
                />
                {settings.animationsEnabled && (
                  <div className="space-y-2 px-4 py-3">
                    <div className="flex items-center gap-3">
                      <input
                        type="range"
                        min={0.25}
                        max={2}
                        step={0.25}
                        value={settings.animationSpeed}
                        onChange={(e) => update('animationSpeed', parseFloat(e.target.value))}
                        className="flex-1"
                      />
                      <span className="w-12 shrink-0 text-sm tabular-nums text-muted-foreground">{settings.animationSpeed}x</span>
                    </div>
                    <div className="flex justify-between text-[11px] text-muted-foreground">
                      <span>{t('settings.appearance.slow')}</span>
                      <span>{t('settings.appearance.normal')}</span>
                      <span>{t('settings.appearance.fast')}</span>
                    </div>
                  </div>
                )}

                {settings.animationsEnabled && (
                  <SettingRow
                    label={t('settings.appearance.gpuAcceleration')}
                    description={t('settings.appearance.gpuAccelerationDesc')}
                    control={
                      <Switch
                        checked={settings.gpuAcceleration !== false}
                        onCheckedChange={(c) => update('gpuAcceleration', c === true)}
                      />
                    }
                  />
                )}

                <SettingRow
                  label={t('settings.appearance.maxFrameRate')}
                  description={t('settings.appearance.maxFrameRateDesc')}
                  control={
                    <Select value={String(settings.maxFrameRate ?? 0)} onChange={(v) => update('maxFrameRate', Number(v))} className="w-48">
                      <SelectOption value="0">{t('settings.appearance.maxFrameRateUnlimited')}</SelectOption>
                      <SelectOption value="30">30 FPS</SelectOption>
                      <SelectOption value="60">60 FPS</SelectOption>
                      <SelectOption value="120">120 FPS</SelectOption>
                      <SelectOption value="144">144 FPS</SelectOption>
                    </Select>
                  }
                />
              </SettingSection>

              <SettingSection title={t('settings.appearance.sidebarStyle')} icon={<PanelLeft className="h-4 w-4" />}>
                <SettingRow
                  label={t('settings.appearance.sidebarStyle')}
                  description={t('settings.appearance.sidebarStyleDesc')}
                  control={
                    <Select
                      value={settings.sidebarStyle ?? 'capsule'}
                      onChange={(v) => update('sidebarStyle', v === 'classic' ? 'classic' : 'capsule')}
                      className="w-48"
                    >
                      <SelectOption value="capsule">{t('settings.appearance.sidebarStyleCapsule')}</SelectOption>
                      <SelectOption value="classic">{t('settings.appearance.sidebarStyleClassic')}</SelectOption>
                    </Select>
                  }
                />
              </SettingSection>

              <SidebarOrderSection />
            </div>
          </TabContent>

          <TabContent direction="vertical" activeTab={category} tabId="toolbox"><ToolboxTab /></TabContent>
          <TabContent direction="vertical" activeTab={category} tabId="sync"><SyncTab /></TabContent>
          <TabContent direction="vertical" activeTab={category} tabId="plugins"><PluginStoreTab /></TabContent>
          <TabContent direction="vertical" activeTab={category} tabId="about"><AboutTab sysInfo={sysInfo} licenseStatus={licenseStatus} onOpenLicenseDialog={() => setLicenseDialogOpen(true)} autoInstall={settings.updateAutoInstall !== false} onAutoInstallChange={(next) => update('updateAutoInstall', next)} onUnlockDebug={() => { unlockDebug(); setCategory('debug') }} /></TabContent>
          <TabContent direction="vertical" activeTab={category} tabId="logs"><LogTab /></TabContent>
          <TabContent direction="vertical" activeTab={category} tabId="debug"><DebugTab /></TabContent>

          <Dialog open={addDialogOpen} onClose={() => setAddDialogOpen(false)}>
            <DialogHeader onClose={() => setAddDialogOpen(false)}>
              <DialogTitle>{t('settings.java.manualAddTitle')}</DialogTitle>
            </DialogHeader>
            <DialogBody className="space-y-3">
              <div className="space-y-1.5">
                <Label>{t('settings.java.executablePath')}</Label>
                <div className="flex gap-2">
                  <Input value={addPath} onChange={(e) => setAddPath(e.target.value)} placeholder={navigator.platform?.includes('Win') ? 'C:\\Program Files\\Java\\jdk-17\\bin\\java.exe' : '/usr/lib/jvm/java-17-openjdk/bin/java'} className="flex-1" />
                  <Button variant="outline" onClick={handleBrowseJava}>{t('settings.java.browse')}</Button>
                </div>
                <p className="text-xs text-muted-foreground">{t('settings.java.executablePathDesc')}</p>
              </div>
            </DialogBody>
            <DialogFooter>
              <Button variant="ghost" onClick={() => setAddDialogOpen(false)}>{t('common.cancel')}</Button>
              <Button onClick={confirmAddJava} disabled={!addPath || adding}>
                {adding ? t('settings.java.verifying') : t('settings.java.add')}
              </Button>
            </DialogFooter>
          </Dialog>

          <Dialog open={downloadDialogOpen} onClose={() => setDownloadDialogOpen(false)}>
            <DialogHeader onClose={() => setDownloadDialogOpen(false)}>
              <DialogTitle>{t('settings.java.downloadJava')}</DialogTitle>
            </DialogHeader>
            <DialogBody className="space-y-4">
              <div className="space-y-2">
                <Label>{t('settings.java.distribution')}</Label>
                <Select value={downloadVendor} onChange={setDownloadVendor} placeholder={t('common.select')}>
                  {downloadVendors.map((vendor) => (
                    <SelectOption key={vendor.id} value={vendor.id}>
                      {vendor.name}{vendor.isRecommended ? ` ${t('settings.java.recommended')}` : ''}
                    </SelectOption>
                  ))}
                </Select>
              </div>
              <div className="space-y-2">
                <Label>{t('settings.java.mainVersion')}</Label>
                <Select value={downloadVersion} onChange={setDownloadVersion} placeholder={t('common.select')}>
                  {(selectedVendor?.versions ?? []).map((version) => (
                    <SelectOption key={version} value={String(version)}>{version}</SelectOption>
                  ))}
                </Select>
              </div>
              <div className="space-y-2">
                <Label>{t('settings.java.platform')}</Label>
                <Select value={downloadPlatform} onChange={setDownloadPlatform} placeholder={t('common.select')}>
                  {(selectedVendor?.platforms ?? []).map((platform) => (
                    <SelectOption key={platform} value={platform}>{platform}</SelectOption>
                  ))}
                </Select>
              </div>
              <div className="space-y-2">
                <Label>{t('settings.java.architecture')}</Label>
                <Select value={downloadArch} onChange={setDownloadArch} placeholder={t('common.select')}>
                  {(selectedVendor?.architectures ?? []).map((arch) => (
                    <SelectOption key={arch} value={arch}>{arch}</SelectOption>
                  ))}
                </Select>
              </div>
              <div className="space-y-2">
                <Label>{t('settings.java.targetDir')}</Label>
                <Input value="QML/Runtime/Java" disabled />
              </div>
            </DialogBody>
            <DialogFooter>
              <Button onClick={handleStartJavaDownload} disabled={!selectedVendor || startDownloadLoading}>
                {startDownloadLoading ? <><Loader2 className="h-4 w-4 animate-spin mr-2" />{t('settings.java.resolving')}</> : t('settings.java.startDownload')}
              </Button>
            </DialogFooter>
          </Dialog>

          <Dialog
            open={backupMode !== null}
            onClose={() => { if (!backupBusy) resetBackupDialog() }}
            closeOnBackdrop={!backupBusy}
          >
            <DialogHeader onClose={() => { if (!backupBusy) resetBackupDialog() }}>
              <DialogTitle>
                {t(backupMode === 'import' ? 'settings.accountBackup.importTitle' : 'settings.accountBackup.exportTitle')}
              </DialogTitle>
            </DialogHeader>
            <DialogBody className="space-y-4">
              <div className="space-y-2">
                <Label>{t('settings.accountBackup.password')}</Label>
                <Input
                  type="password"
                  value={backupPassword}
                  onChange={(e) => setBackupPassword(e.target.value)}
                  autoFocus
                />
              </div>
              {backupMode === 'export' && (
                <div className="space-y-2">
                  <Label>{t('settings.accountBackup.password2')}</Label>
                  <Input
                    type="password"
                    value={backupPassword2}
                    onChange={(e) => setBackupPassword2(e.target.value)}
                  />
                </div>
              )}
              <p className="text-xs text-muted-foreground leading-relaxed">
                {t(backupMode === 'import' ? 'settings.accountBackup.importHint' : 'settings.accountBackup.exportHint')}
              </p>
            </DialogBody>
            <DialogFooter>
              <Button variant="outline" onClick={() => resetBackupDialog()} disabled={backupBusy}>
                {t('common.cancel')}
              </Button>
              <Button onClick={() => { handleBackupConfirm().catch(() => {}) }} disabled={backupBusy}>
                {backupBusy ? <Loader2 className="h-4 w-4 animate-spin" /> : t('settings.accountBackup.confirm')}
              </Button>
            </DialogFooter>
          </Dialog>

          <LicenseActivationDialog
            open={licenseDialogOpen}
            onActivated={() => {
              setLicenseDialogOpen(false)
              fetchLicenseStatus().then(setLicenseStatus).catch(() => {})
            }}
            onClose={() => setLicenseDialogOpen(false)}
          />

          <RendererDownloadDialog
            open={rendererDialogOpen}
            onClose={() => setRendererDialogOpen(false)}
            currentId={androidRendererValue}
            installedRenderers={rendererDialogInstalled}
            onInstalled={(installed) => {
              setRendererDialogInstalled((prev) => ({ ...prev, [installed.renderer]: installed }))
              listRenderers().then((items) => setAndroidRenderers(items.map((p) => p.renderer))).catch(() => {})
            }}
            onSelect={(id) => {
              void updateAndroidSetting('androidRenderer', id)
              setRendererDialogOpen(false)
            }}
          />
        </div>
      </div>
    </PageShell>
  )
}







