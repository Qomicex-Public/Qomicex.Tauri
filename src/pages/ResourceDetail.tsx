// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useMemo, useRef, useState, useCallback } from 'react'
import { Link, useParams, useSearchParams, useLocation } from 'react-router-dom'
import { ArrowLeft, BookOpen, ChevronDown, Download, ExternalLink, Folder, Heart, Languages, Layers, Pencil, RotateCw, Save, Share2, StickyNote, Tag, User } from 'lucide-react'
import { RotateCw as RotateCwData } from 'lucide'
import { MorphActionIcon } from '../components/MorphActionIcon.tsx'
import { CopyActionIcon } from '../components/CopyActionIcon.tsx'
import ReactMarkdown from 'react-markdown'
import rehypeRaw from 'rehype-raw'
import rehypeSanitize, { defaultSchema } from 'rehype-sanitize'
import remarkGfm from 'remark-gfm'
import { PageHeader } from '../components/PageHeader.tsx'
import { PageShell } from '../components/PageShell.tsx'
import { ContentTransition } from '../components/ContentTransition.tsx'
import { useDelayedFlag } from '../hooks/useDelayedFlag.ts'
import { Button } from '../components/ui'
import { MinecraftText } from '../components/MinecraftText.tsx'
import { Select, SelectOption } from '../components/ui'
import { Card, CardContent } from '../components/ui'
import { Badge } from '../components/ui'
import { Tooltip } from '../components/ui'
import { useMessageBox } from '../components/ui'
import { Skeleton } from '../components/ui'
import { get, post, apiUrl, ApiError } from '../api/client.ts'
import { getResourceDetail, getResourceVersionDownloads, getResourceVersions, getResourceDependencies, startCurseForgeVersionFetch, getCurseForgeVersionFetchProgress, getCurseForgeVersionFetchResult } from '../api/resource.ts'
import { lookupChineseEntry } from '../api/mcmod.ts'
import type { McmodLookupResult } from '../api/mcmod.ts'
import { openUrl } from '@tauri-apps/plugin-opener'
import { translateCategory } from '../lib/categoryTranslations.ts'
import { normalizeResourceKind } from '../lib/downloadGroups.ts'
import { downloadTo } from '../api/resource-download.ts'
import { getInstance } from '../api/instance.ts'
import { loadDefaultInstance } from '../stores/instancesStore.ts'
import type { ResourceDetail, ResourceFile, ResourceVersion, GameInstance, ResolvedDependency } from '../types/index.ts'
import { addTask } from '../stores/downloadStore.ts'
import { useFavoritesStore, useFavoriteKeys, useFolderMap, favoriteKey } from '../stores/favoritesStore.ts'
import FavoriteEditDialog from '../components/FavoriteEditDialog.tsx'
import { cn } from '../lib/utils.ts'
import { logError } from '../lib/frontendLog.ts'
import { cacheGet, cacheSet, cacheInvalidate } from '../lib/simple-cache.ts'
import { save } from '@tauri-apps/plugin-dialog'
import { loadSettings } from '../api/settings.ts'
import ModpackInstallDialog from '../components/ModpackInstallDialog.tsx'
import ResourceInstallDialog from '../components/ResourceInstallDialog.tsx'
import { useI18n } from '../i18n/index.tsx'
import { ShareLinkDialog } from '../components/ShareLinkDialog.tsx'
import { buildResourceShareUrl, normalizeShareSource, shareProjectId } from '../lib/share.ts'
import { compareGameVersions } from '../lib/game-version-sort.ts'
import { supportedModLoaders } from '../lib/supportedLoaders.ts'

/** 资源详情 Markdown 正文与译文的统一排版。 */
const MARKDOWN_PROSE_CLASS = 'prose max-w-none dark:prose-invert prose-headings:mt-5 prose-headings:mb-3 prose-headings:font-semibold prose-headings:text-foreground prose-h1:text-2xl prose-h2:text-xl prose-h3:text-lg prose-p:my-3 prose-p:leading-7 prose-ul:my-3 prose-ul:list-disc prose-ul:pl-5 prose-ol:my-3 prose-ol:pl-5 prose-li:my-1.5 prose-strong:text-foreground prose-code:rounded prose-code:bg-background/50 prose-code:px-1 prose-code:py-0.5 prose-code:text-foreground prose-pre:whitespace-pre-wrap prose-pre:break-words prose-pre:rounded-xl prose-pre:border prose-pre:border-border/60 prose-pre:bg-background/50 prose-a:text-primary hover:prose-a:text-primary/80 prose-img:max-w-full prose-img:h-auto prose-img:rounded-xl prose-img:border prose-img:border-border/60 prose-img:shadow-sm prose-hr:border-border/60 prose-blockquote:border-l-primary prose-blockquote:text-muted-foreground break-words [overflow-wrap:anywhere]'

/** 脚注 id 已由 remark-gfm 加过 user-content-，sanitize 默认会再加一次导致链接指空。 */
const SANITIZE_SCHEMA = { ...defaultSchema, clobberPrefix: '' }

/**
 * 解析一个资源的 mcmod 词条：优先用标题精确匹配（CurseForge 标题常带括号后缀，
 * 后端 lookup 已对末尾括号后缀做剥离 fallback），标题未命中时退回用 slug。
 *
 * 返回中文名与 mcmod.cn 词条 id：id 只有词条收录且带 id 时才有值，用于「跳 MC百科」。
 */
async function resolveMcmodEntry(title: string, slug?: string): Promise<McmodLookupResult> {
  const byTitle = await lookupChineseEntry(title)
  if (byTitle.cnName) return byTitle
  if (slug && slug.trim()) {
    const bySlug = await lookupChineseEntry(slug)
    // 标题未命中中文名时，slug 命中的 id 同样可信（同一词条）。
    return bySlug
  }
  return byTitle
}


function formatDownloads(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`
  return String(n)
}

function getSourceLabel(source: string): string {
  const map: Record<string, string> = {
    modrinth: 'Modrinth',
    curseforge: 'CurseForge',
    ftb: 'FTB',
    technic: 'Technic',
  }
  return map[source] ?? source
}

/**
 * 把任意文本清成可作存档文件夹名的字符串（#162）。
 *
 * 地图下载会解压成 `saves/<名称>/`，该名称直接成为磁盘目录名：必须去掉路径
 * 分隔符、Windows 非法字符**与控制字符**（后端 `validate_world_name` 会拒绝
 * 码点 < 0x20 的字符，若只清空白类，`\x01` 这类会让请求以 400 失败，而 400
 * 不走改名重试分支）。后端会再校验一次，这里是前置清理。
 */
function sanitizeWorldName(raw: string): string {
  return (
    raw
      // eslint-disable-next-line no-control-regex -- 有意匹配控制字符：后端会拒绝它们
      .replace(/[\u0000-\u001f\u007f\\/:*?"<>|]/g, ' ')
      .replace(/\.\./g, ' ')
      .replace(/\s+/g, ' ')
      .trim()
      .slice(0, 64)
  )
}

function LoaderBadge({ loader }: { loader: string }) {
  const colorMap: Record<string, string> = {
    forge: 'bg-orange-500/10 text-orange-500 border-orange-500/25',
    fabric: 'bg-cyan-500/10 text-cyan-400 border-cyan-400/25',
    neoforge: 'bg-green-500/10 text-green-500 border-green-500/25',
    quilt: 'bg-purple-500/10 text-purple-400 border-purple-400/25',
    liteloader: 'bg-sky-500/10 text-sky-400 border-sky-400/25',
    rift: 'bg-rose-500/10 text-rose-400 border-rose-400/25',
  }

  return (
    <span className={`inline-flex items-center rounded border px-1.5 py-0.5 text-[10px] font-medium leading-none ${colorMap[loader.toLowerCase()] ?? 'bg-muted text-muted-foreground border-border'}`}>
      {loader}
    </span>
  )
}

function DependenciesCard({ resourceId, source, versions, gameVersion, loader, fromCategory, fromSource, instanceId }: {
  resourceId: string
  source: string
  versions: ResourceVersion[]
  gameVersion: string
  loader: string
  /** 指定实例：前置详情与返回都必须继续带着它，否则安装目标会丢。 */
  instanceId?: string
  /**
   * 来源列表的筛选值：前置模组链是「列表 → 详情 → 前置详情」的第二跳，若不继续
   * 透传，用户在第二跳后返回就彻底丢失聚合上下文。
   */
  fromCategory: string
  fromSource: string
}) {
  const [deps, setDeps] = useState<ResolvedDependency[] | null>(null)
  const { t } = useI18n()
  const latest = versions[0]
  const latestId = latest?.id
  const latestNumber = latest?.versionNumber

  useEffect(() => {
    if (!latestId) { setDeps(null); return }
    let cancelled = false
    setDeps(null)
    getResourceDependencies(
      resourceId, source, latestId,
      gameVersion === 'all' ? '' : gameVersion,
      loader === 'all' ? undefined : loader
    )
      .then(d => { if (!cancelled) setDeps(d.filter(x => x.projectId !== resourceId)) })
      .catch(() => { if (!cancelled) setDeps([]) })
    return () => { cancelled = true }
  }, [resourceId, source, latestId, gameVersion, loader])

  if (!latestId) return null
  return (
    <Card>
      <CardContent className="space-y-3 p-6">
        <div className="flex items-baseline justify-between">
          <h3 className="text-lg font-semibold">{t('resourceDetail.prereqMods')}</h3>
          <span className="text-[11px] text-muted-foreground/60">{t('resourceDetail.basedOn', { version: latestNumber ?? '' })}</span>
        </div>
        {deps === null ? (
          <div className="flex items-center gap-2 text-xs text-muted-foreground">
            <RotateCw className="h-3 w-3 animate-spin" />
            {t('resourceDetail.parsingPrereq')}
          </div>
        ) : deps.length === 0 ? (
          <p className="text-xs text-muted-foreground">{t('resourceDetail.noPrereq')}</p>
        ) : (
          <div className="grid gap-1.5">
            {deps.map(d => {
              // 与列表页 buildDetailUrl 同一口径：只在与该前置模组自身值不同时才写，
              // 非聚合场景 URL 保持原样（前置模组恒为 mod/category=mod）。
              const dSource = d.source || 'modrinth'
              const dn = new URLSearchParams()
              if (fromCategory !== 'mod') dn.set('fromCategory', fromCategory)
              if (fromSource !== dSource) dn.set('fromSource', fromSource)
              if (instanceId) dn.set('instanceId', instanceId)
              const depFrom = dn.toString() ? `&${dn.toString()}` : ''
              return (
              <Link
                key={d.projectId}
                to={`/resource-center/${encodeURIComponent(d.projectId)}?source=${dSource}&category=mod${depFrom}`}
                className="glass-surface anim-row flex items-center gap-2.5 rounded-lg border border-border/60 bg-card px-3 py-2 text-xs transition-colors hover:!bg-accent/30"
              >
                {d.iconUrl ? (
                  <img src={d.iconUrl} alt="" className="h-6 w-6 rounded object-cover" loading="lazy" />
                ) : (
                  <div className="flex h-6 w-6 items-center justify-center rounded bg-muted text-muted-foreground">
                    <Layers className="h-3 w-3" />
                  </div>
                )}
                <span className="min-w-0 flex-1 truncate font-medium">{d.name}</span>
                <span className="max-w-[45%] shrink-0 truncate text-muted-foreground">{d.versionNumber}</span>
              </Link>
              )
            })}
          </div>
        )}
      </CardContent>
    </Card>
  )
}

export default function ResourceDetailPage() {
  const { resourceId } = useParams()
  const [searchParams] = useSearchParams()
  const location = useLocation()
  const navIconUrl = (location.state as { iconUrl?: string } | null)?.iconUrl
  const { notify, prompt } = useMessageBox()
  const { t, lang } = useI18n()
  const source = searchParams.get('source') ?? 'modrinth'
  const category = searchParams.get('category') ?? 'mod'
  const keyword = searchParams.get('keyword') ?? ''
  const sort = searchParams.get('sort') ?? 'relevance'
  const instanceIdParam = searchParams.get('instanceId') ?? ''
  const fromInstanceMods = searchParams.get('from') === 'instance'

  const [detail, setDetail] = useState<ResourceDetail | null>(null)
  /** 详情加载完成时对应的路由键（`source:category:id`）。与当前路由不一致时不提供分享。 */
  const [detailLoadedKey, setDetailLoadedKey] = useState('')
  const [versions, setVersions] = useState<ResourceVersion[]>([])
  const [instance, setInstance] = useState<GameInstance | null>(null)
  const [loading, setLoading] = useState(true)
  const showSkeleton = useDelayedFlag(loading)
  const [loadingVersions, setLoadingVersions] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [versionsError, setVersionsError] = useState<string | null>(null)
  const [versionFetchProgress, setVersionFetchProgress] = useState<{ loaded: number; total: number } | null>(null)
  const urlGameVersion = searchParams.get('gameVersion') || ''
  const urlLoader = (searchParams.get('loader') || '').toLowerCase()
  const [selectedGameVersion, setSelectedGameVersion] = useState(urlGameVersion || 'all')
  const [selectedLoader, setSelectedLoader] = useState(urlLoader || 'all')
  const [downloadsByVersion, setDownloadsByVersion] = useState<Record<string, ResourceFile[]>>({})
  const [loadingDownloadsFor, setLoadingDownloadsFor] = useState<string | null>(null)

  const [modpackInstallVersion, setModpackInstallVersion] = useState<ResourceVersion | null>(null)
  const [installVersion, setInstallVersion] = useState<ResourceVersion | null>(null)
  const [modpackGameDir, setModpackGameDir] = useState('')
  const [modpackIsolation, setModpackIsolation] = useState(true)
  const [cnName, setCnName] = useState<string | null>(null)
  /**
   * mcmod.cn 词条 id（`/class/{id}`，与实例模组卡片同一口径）。
   * null = 未收录 / 词条无 id → **不渲染** MC百科入口（宁缺勿误导）。
   */
  const [mcmodId, setMcmodId] = useState<number | null>(null)
  /** 复制名称后的短暂勾选态（图标 Copy → Check，800ms 后复原）。 */
  const [nameCopied, setNameCopied] = useState(false)
  /** 勾选态复位定时器句柄（连点时先清旧的，避免旧定时器提前抹掉新状态）。 */
  const copiedTimerRef = useRef<number | null>(null)
  const [translation, setTranslation] = useState<string | null>(null)
  const [translating, setTranslating] = useState(false)
  const [bodyTranslation, setBodyTranslation] = useState<string | null>(null)
  const [translatingBody, setTranslatingBody] = useState(false)
  /** 翻译请求序号：简介与正文各自独立，切资源时都作废，避免旧结果覆盖当前资源。 */
  const introSeq = useRef(0)
  const bodySeq = useRef(0)
  const [visibleCount, setVisibleCount] = useState(0)
  const [detailRefreshKey, setDetailRefreshKey] = useState(0)
  const PAGE_SIZE = 30

  // 收藏（#132）：与资源中心共享同一份 store，唯一键 source + id + category。
  const favoriteKeys = useFavoriteKeys()
  const loadFavorites = useFavoritesStore((s) => s.load)
  const toggleFavorite = useFavoritesStore((s) => s.toggleFavorite)
  const favorites = useFavoritesStore((s) => s.favorites)
  const loadFolders = useFavoritesStore((s) => s.loadFolders)
  const folderMap = useFolderMap()
  const [favBusy, setFavBusy] = useState(false)
  const isFavorited = favoriteKeys.has(favoriteKey(source, resourceId ?? '', category))
  /** 本条收藏的原始条目（含 folderIds / note / tags），未收藏时为 undefined。 */
  const favoriteEntry = favorites.find((f) => favoriteKey(f.source, f.id, f.category) === favoriteKey(source, resourceId ?? '', category))
  /** 本条收藏所属的收藏夹名（多归属时可多个；悬空 id 静默忽略）。 */
  const favoriteFolderNames = (favoriteEntry?.folderIds ?? [])
    .filter((fid) => folderMap.has(fid))
    .map((fid) => folderMap.get(fid)!.name)
  const [editOpen, setEditOpen] = useState(false)
  /** 分享链接弹窗内容（保留最后一次内容，避免关闭动画期间闪空框）。 */
  const [share, setShare] = useState<{ url: string; title: string } | null>(null)
  const [shareOpen, setShareOpen] = useState(false)

  /**
   * 分享页 `/r/{source}/{projectId}[/{fileId}]` 的链接。
   * `fileId` 只在「分享此版本」时给，给了分享页就能一键安装该版本。
   */
  const buildShareUrl = useCallback(
    (fileId?: string): string | null => {
      if (!detail) return null
      const source = normalizeShareSource(detail.source)
      if (!source) return null
      return buildResourceShareUrl({
        source,
        projectId: shareProjectId(detail.source, detail.id, detail.slug),
        fileId,
        type: detail.category ?? category,
        name: detail.title,
        icon: detail.iconUrl || undefined,
        summary: detail.description || undefined,
        link: detail.projectUrl || undefined,
      })
    },
    [detail, category],
  )

  /** 分享页不支持存档（地图）类型：给出链接也只会被当成模组解析。 */
  const detailReady = !!detail && detailLoadedKey === `${source}:${category}:${resourceId ?? ''}`
  const shareable =
    detailReady &&
    detail !== null &&
    (detail.category ?? category) !== 'save' &&
    normalizeShareSource(detail.source) !== null

  useEffect(() => { void loadFavorites() }, [loadFavorites])
  // 切换资源或来源时作废在途翻译，并清掉上一个资源的译文与加载态。
  // 同一个 id 可能在不同平台/类别下指向不同资源（source/category 变化不触发路由卸载）。
  useEffect(() => {
    introSeq.current += 1
    bodySeq.current += 1
    setTranslating(false)
    setTranslatingBody(false)
    setTranslation(null)
    setBodyTranslation(null)
  }, [resourceId, source, category])
  // 收藏夹列表只在「已收藏」时才需要（未收藏时没有编辑入口，不产生额外请求）。
  useEffect(() => {
    if (isFavorited) void loadFolders()
  }, [isFavorited, loadFolders])

  const handleToggleFavorite = useCallback(async () => {
    if (!detail || favBusy) return
    setFavBusy(true)
    try {
      const nowFavorite = await toggleFavorite(detail, category)
      notify(t(nowFavorite ? 'resource.favorites.added' : 'resource.favorites.removed'), 'success')
    } catch (e) {
      notify(e instanceof Error ? e.message : t('resource.favorites.failed'), 'error')
    }
    setFavBusy(false)
  }, [detail, favBusy, toggleFavorite, category, notify, t])

  const refreshDetail = useCallback(() => {
    cacheInvalidate('api-resource-detail')
    cacheInvalidate('api-resource-versions')
    setDetailRefreshKey(k => k + 1)
  }, [])

  /**
   * 复制资源名称（原标题，跨语言一致：粘到任意地方都能搜到该资源）。
   * 失败必须可见——剪贴板在无权限/非安全上下文时会拒绝，静默失败等于按钮没反应。
   */
  const handleCopyName = useCallback(async () => {
    const name = detail?.title
    if (!name) return
    try {
      await navigator.clipboard.writeText(name)
      setNameCopied(true)
      notify(t('common.copied'), 'success')
      // 句柄存起来：连点会起多个定时器，后到者可能提前把新一次的勾选态抹掉；
      // 且卸载后仍会 setState（React 19 不报警，但属无谓更新）。
      if (copiedTimerRef.current) window.clearTimeout(copiedTimerRef.current)
      copiedTimerRef.current = window.setTimeout(() => {
        copiedTimerRef.current = null
        setNameCopied(false)
      }, 800)
    } catch {
      notify(t('resourceDetail.copyNameFailed'), 'error')
    }
  }, [detail, notify, t])

  // 卸载时清掉在飞的勾选态定时器，避免卸载后回调仍触发 setState。
  useEffect(() => () => {
    if (copiedTimerRef.current) window.clearTimeout(copiedTimerRef.current)
  }, [])

  /** MC百科入口：仅当解析出词条 id 时可用（与实例模组卡片同一跳转口径）。 */
  const handleOpenMcmod = useCallback(() => {
    if (!mcmodId) return
    openUrl(`https://www.mcmod.cn/class/${mcmodId}`).catch((e) => {
      logError('resource.openMcmod', e, { mcmodId })
      notify(t('dialogs.common.openFailed'), 'error')
    })
  }, [mcmodId, notify, t])

  const handleDownload = useCallback(async (versionId: string, url: string, fileName: string) => {
    // Everything awaited must stay inside the try: a rejection from the CurseForge
    // URL refresh or from the save dialog would otherwise be an unhandled rejection
    // and the button would silently do nothing.
    try {
      let downloadUrl = url
      let targetName = fileName
      if (source === 'curseforge' && resourceId) {
        const fresh = await getResourceVersionDownloads(resourceId, versionId, source)
        if (fresh?.[0]?.url) downloadUrl = fresh[0].url
        // The backend resolves the authoritative file name alongside the fresh URL;
        // prefer it over the (possibly cached) name from the version list.
        if (fresh?.[0]?.fileName) targetName = fresh[0].fileName
      }
      const folderMap: Record<string, string> = { mod: 'mods', resourcepack: 'resourcepacks', shader: 'shaderpacks', save: 'saves', datapack: 'datapacks' }
      const subDir = folderMap[category] || ''
      let defaultPath = targetName
      if (instance && subDir) {
        const base = instance.gameDir.replace(/\\/g, '/')
        const isolated = instance.versionIsolation ?? true
        const vn = instance.name
        const dir = isolated ? `${base}/versions/${vn}/${subDir}` : `${base}/${subDir}`
        defaultPath = `${dir}/${targetName}`
      }
      const targetPath = await save({ defaultPath })
      if (!targetPath) return
      // #162：地图（save）下载的是压缩包，必须解压成 saves/<存档名>/ 才能被
      // Minecraft 识别；其余类型（模组/资源包/光影/数据包）保持原样直接落盘。
      const isSave = category === 'save'
      // 存档名默认取资源标题（用户看到的名字）；标题全是非法字符时回退到文件名
      // 主干，再不行用 `world`——绝不能送空白名（后端会 400，前端要能自愈）。
      const fallbackName = targetName.replace(/\.zip$/i, '')
      let worldName = isSave
        ? (sanitizeWorldName(detail?.title || '') || sanitizeWorldName(fallbackName) || 'world')
        : undefined
      let taskId: string
      for (;;) {
        try {
          const res = await downloadTo(downloadUrl, targetPath, isSave, worldName)
          taskId = res.taskId
          break
        } catch (e) {
          // 同名冲突 → 弹对话框让用户改名后重试（不覆盖已有存档）。
          if (isSave && e instanceof ApiError && (e.code === 'SAVE_NAME_CONFLICT' || e.status === 409)) {
            const input = await prompt(
              t('resourceDetail.saveNameConflictHint'),
              t('resourceDetail.saveNameTitle'),
              worldName ?? '',
            )
            if (input === null) return
            // 清成空串说明输入全是非法字符：重新弹一次，不要把空白名发给后端。
            const cleaned = sanitizeWorldName(input)
            if (!cleaned) continue
            worldName = cleaned
            continue
          }
          throw e
        }
      }
      addTask({
        id: taskId,
        name: worldName ? `${worldName}.zip` : targetName,
        type: 'file',
        gameVersion: '',
        status: 'queued',
        progress: 0,
        taskId,
        currentFile: targetName,
        icon: detail?.iconUrl,
        createdAt: new Date().toISOString(),
        resourceKind: normalizeResourceKind(category),
      })
      notify(t('resourceDetail.addedToDownload'), 'success')
    } catch {
      notify(t('resourceDetail.downloadFailed'), 'error')
    }
  }, [source, resourceId, category, instance, detail, notify, t, prompt])

  const handleFtbExportJson = useCallback(async (versionId: string, versionName: string) => {
    const exportUrl = apiUrl(`/resources/ftb/${resourceId}/export?versionId=${encodeURIComponent(versionId)}`)
    const fileName = `${detail?.title || 'modpack'}-${versionName}.json`
    try {
      const targetPath = await save({ defaultPath: fileName })
      if (!targetPath) return
      const { taskId } = await downloadTo(exportUrl, targetPath)
      addTask({
        id: taskId,
        name: fileName,
        type: 'file',
        gameVersion: '',
        status: 'queued',
        progress: 0,
        taskId,
        currentFile: fileName,
        icon: detail?.iconUrl,
        createdAt: new Date().toISOString(),
        // FTB 导出的 JSON 描述的是整合包内容，归入整合包组。
        resourceKind: 'modpack',
      })
      notify(t('resourceDetail.addedToDownload'), 'success')
    } catch {
      notify(t('resourceDetail.exportFailed'), 'error')
    }
  }, [resourceId, detail, notify, t])

  // Effect A: load detail only — show page ASAP, versions load independently
  useEffect(() => {
    if (!resourceId) return
    const id = resourceId
    const key = `${source}:${category}:${id}`

    let cancelled = false

    async function loadDetail() {
      setLoading(true)
      setError(null)
      setTranslation(null)
      setBodyTranslation(null)
      setMcmodId(null)
      // 先失效：请求未回来前不能拿上一个资源的 detail 生成分享链接。
      setDetailLoadedKey('')
      // mcmod 词条查询与详情请求并行、失败静默（增强项，不阻塞详情渲染）。
      // 序号防竞态：缓存命中时会先查一次、详情返回后再查一次，两次的返回顺序不确定，
      // 若不加序号，先发后到的旧结果会覆盖新结果（中文名与跳转入口都写错）。
      let mcmodSeq = 0
      const loadMcmod = (title: string, slug?: string) => {
        const seq = ++mcmodSeq
        resolveMcmodEntry(title, slug)
          .then((entry) => {
            if (cancelled || seq !== mcmodSeq) return
            setCnName(entry.cnName)
            setMcmodId(entry.mcmodId)
          })
          // 增强项失败静默；显式 catch 以免将来 resolveMcmodEntry 改为抛错时变成未处理拒绝。
          .catch(() => { /* 中文名与 MC百科入口都是增强项，失败不影响详情可用 */ })
      }
      try {
        const cacheKey = `api-resource-detail-${id}-${source}`
        const cached = cacheGet<ResourceDetail>(cacheKey)
        if (cached) {
          setDetail(cached); setLoading(false); setDetailLoadedKey(key)
          // 缓存命中时立即查 mcmod：网络请求失败/慢时标题也不缺翻译与跳转入口
          if (category === 'mod') loadMcmod(cached.title, cached.slug)
        }
        const resourceDetail = await getResourceDetail(id, source, category)
        if (cancelled) return
        setDetail(resourceDetail)
        setDetailLoadedKey(key)
        cacheSet(cacheKey, resourceDetail)
        if (category === 'mod') loadMcmod(resourceDetail.title, resourceDetail.slug)
        setLoading(false)
      } catch (e) {
        if (cancelled) return
        setError(e instanceof Error ? e.message : t('resourceDetail.loadDetailFailed'))
        setLoading(false)
      }
    }

    loadDetail()
    return () => { cancelled = true }
  }, [resourceId, source, category, detailRefreshKey])

  // Effect B: load versions + default instance filters (independent of detail)
  useEffect(() => {
    if (!resourceId) return
    const id = resourceId

    let cancelled = false
    let abortController: AbortController | undefined

    async function loadVersions() {
      setLoadingVersions(true)
      setVersionsError(null)
      setDownloadsByVersion({})
      setLoadingDownloadsFor(null)

      const cacheKey = `api-resource-versions-${id}-${source}`
      const cached = cacheGet<ResourceVersion[]>(cacheKey)
      if (cached) setVersions(cached)

      let versionList: ResourceVersion[] = []
      if (source === 'curseforge') {
        try {
          const { taskId, totalVersionCount, loadedVersionCount } = await startCurseForgeVersionFetch(id)
          if (cancelled) return
          setVersionFetchProgress({ loaded: loadedVersionCount, total: totalVersionCount })

          // Poll progress every 500ms, with a hard deadline so a backend task that
          // never reaches `done` (e.g. a panicked worker) can't leave us polling forever.
          const pollMs = 500
          const pollDeadline = Date.now() + 5 * 60 * 1000
          abortController = new AbortController()
          const poll = async (): Promise<ResourceVersion[]> => {
            while (true) {
              await new Promise((resolve, reject) => {
                const timer = setTimeout(resolve, pollMs)
                abortController!.signal.addEventListener('abort', () => {
                  clearTimeout(timer)
                  reject(new Error('cancelled'))
                }, { once: true })
              })
              if (abortController!.signal.aborted) throw new Error('cancelled')
              const p = await getCurseForgeVersionFetchProgress(taskId)
              if (abortController!.signal.aborted) throw new Error('cancelled')
              setVersionFetchProgress({ loaded: p.loadedVersionCount, total: p.totalVersionCount })
              // A failed fetch reports done with an error; treating it as success
              // would render an empty list as "this resource has no versions".
              if (p.error) throw new Error(p.error)
              if (p.done) {
                return getCurseForgeVersionFetchResult(taskId)
              }
              if (Date.now() > pollDeadline) throw new Error(t('resourceDetail.loadVersionsTimeout'))
            }
          }
          versionList = await poll()
          if (cancelled) return
          setVersions(versionList)
          cacheSet(cacheKey, versionList)
        } catch (e) {
          if (cancelled) return
          setVersionsError(e instanceof Error ? e.message : t('resourceDetail.loadVersionsFailed'))
        }
        setVersionFetchProgress(null)
        if (!cancelled) setLoadingVersions(false)
      } else {
        try {
          versionList = await getResourceVersions(id, source)
          if (cancelled) return
          setVersions(versionList)
          cacheSet(cacheKey, versionList)
        } catch (e) {
          if (cancelled) return
          setVersionsError(e instanceof Error ? e.message : t('resourceDetail.loadVersionsFailed'))
        }
        if (!cancelled) setLoadingVersions(false)
      }

      // fetch instance to default version/loader filters and download path
      if (!cancelled) {
        try {
          const inst = instanceIdParam
            ? await getInstance(instanceIdParam)
            : await loadDefaultInstance()
          if (inst && !cancelled) {
            setInstance(inst)
            if (inst.loader) {
              const loader = inst.loader.toLowerCase().trim()
              const hasVersion = !inst.gameVersion || versionList.some(v => v.gameVersions.includes(inst.gameVersion))
              const hasLoader = (l: string) => versionList.some(v => v.loaders.length === 0 || v.loaders.includes(l))
              if (!urlGameVersion && inst.gameVersion && hasVersion) setSelectedGameVersion(inst.gameVersion)
              // 自动匹配加载器：URL/实例指定加载器 → 实例支持的兼容加载器（Cleanroom→Forge、Quilt→Fabric、NeoForge 1.20.1→Forge 等）→ 全部加载器兜底
              const desired = (urlLoader || loader).toLowerCase()
              const supported = supportedModLoaders(loader, inst.gameVersion)
              const matched = supported.find((l) => hasLoader(l))
              if (matched && hasLoader(desired)) {
                if (!urlLoader) setSelectedLoader(loader)
              } else {
                setSelectedLoader(matched ?? 'all')
              }
            }
          }
        } catch { /* no instance available */ }
      }
    }

    loadVersions()
    return () => { cancelled = true; abortController?.abort() }
  }, [resourceId, source, instanceIdParam, urlGameVersion, urlLoader, detailRefreshKey])

  // 路由切到另一个资源（深链直达）时重置筛选：沿用旧资源的版本/加载器选择，
  // 新资源可能一条都不匹配，页面会表现成「没有可用版本」。
  useEffect(() => {
    setSelectedGameVersion(urlGameVersion || 'all')
    setSelectedLoader(urlLoader || 'all')
  }, [resourceId, urlGameVersion, urlLoader])

  const gameVersionOptions = useMemo(() => {
    return ['all', ...new Set(versions.flatMap((version) => version.gameVersions).filter(Boolean))].sort((a, b) => {
      if (a === 'all') return -1
      if (b === 'all') return 1
      return compareGameVersions(b, a)
    })
  }, [versions])

  const loaderOptions = useMemo(() => {
    return ['all', ...new Set(versions.flatMap((version) => version.loaders).filter(Boolean))]
  }, [versions])

  const filteredVersions = useMemo(() => {
    return versions.filter((version) => {
      const matchesGameVersion = selectedGameVersion === 'all' || version.gameVersions.includes(selectedGameVersion)
      const matchesLoader = selectedLoader === 'all' || version.loaders.length === 0 || version.loaders.includes(selectedLoader)
      return matchesGameVersion && matchesLoader
    })
  }, [selectedGameVersion, selectedLoader, versions])

  useEffect(() => {
    setVisibleCount(PAGE_SIZE)
  }, [versions, selectedGameVersion, selectedLoader])

  const displayedVersions = filteredVersions.slice(0, visibleCount)

  const expandBody = searchParams.get('expandBody') === '1'
  const [bodyCollapsed, setBodyCollapsed] = useState(!expandBody)

  // 返回链接要回到**来源筛选列表**，而不是条目自身的类型。
  // 本页的 source/category 是条目自身的（用于拉详情、拼收藏唯一键），默认落聚合
  // 后从聚合列表点进某个模组时它们是 modrinth/mod；若照搬回去就会从聚合列表跳到
  // 「模组 / Modrinth」。列表页因此额外带了 fromCategory / fromSource（仅在与条目
  // 自身值不同时才写），这里优先采用，非聚合场景两者相同、行为不变。
  const fromCategory = searchParams.get('fromCategory') ?? category
  const fromSource = searchParams.get('fromSource') ?? source
  const backQuery = new URLSearchParams()
  backQuery.set('source', fromSource)
  backQuery.set('category', fromCategory)
  if (keyword) backQuery.set('keyword', keyword)
  backQuery.set('sort', sort)
  if (urlGameVersion) backQuery.set('gameVersion', urlGameVersion)
  if (urlLoader) backQuery.set('loader', urlLoader)
  if (instanceIdParam) backQuery.set('instanceId', instanceIdParam)

  const backHref = fromInstanceMods && instanceIdParam
    ? `/instances/${instanceIdParam}?tab=mods`
    : `/resource-center?${backQuery.toString()}`

  const handleLoadDownloads = async (versionId: string) => {
    if (!resourceId || source !== 'ftb' || downloadsByVersion[versionId]) return

    setLoadingDownloadsFor(versionId)
    try {
      const downloads = await getResourceVersionDownloads(resourceId, versionId, source)
      setDownloadsByVersion((current) => ({ ...current, [versionId]: downloads }))
    } finally {
      setLoadingDownloadsFor((current) => current === versionId ? null : current)
    }
  }

  return (
    <PageShell>
      <div className="shrink-0 px-8 pt-8">
        <PageHeader
          title={
            <>
              <Link to={backHref} className="inline-flex h-8 w-8 items-center justify-center rounded-md text-muted-foreground transition-all duration-200 hover:bg-accent hover:text-foreground active:scale-95">
                <ArrowLeft className="h-4 w-4" />
              </Link>
              <span className="ml-2">{t('resourceDetail.title')}</span>
            </>
          }
          actions={
            <div className="flex items-center gap-2">
              <Tooltip content={t('resourceDetail.refresh')}>
                <Button variant="outline" size="sm" onClick={refreshDetail}>
                  <MorphActionIcon active={loading} busy={RotateCwData} rest={RotateCwData} className="h-3.5 w-3.5" />
                </Button>
              </Tooltip>
              {/* MC百科：只在 mcmod 词库收录（拿到词条 id）时出现 —— 拿不到 id 时
                  不渲染，避免点了跳到搜索页/空页给用户错觉（与实例模组卡片口径一致）。 */}
              {mcmodId ? (
                <Tooltip content={t('resourceDetail.mcmod')}>
                  <Button variant="outline" size="sm" aria-label={t('resourceDetail.mcmod')} onClick={handleOpenMcmod}>
                    <BookOpen className="h-3.5 w-3.5" />
                    {t('resourceDetail.mcmod')}
                  </Button>
                </Tooltip>
              ) : null}
              {detail?.projectUrl ? (
                <Button asChild variant="outline" size="sm">
                  <a href={detail.projectUrl} target="_blank" rel="noopener noreferrer">
                    <ExternalLink className="h-3.5 w-3.5" />
                    {t('resourceDetail.originalPage')}
                  </a>
                </Button>
              ) : null}
              {shareable && (
                <Tooltip content={t('common.share')}>
                  <Button
                    variant="outline"
                    size="sm"
                    aria-label={t('common.share')}
                    disabled={!detail}
                    onClick={() => {
                      const url = buildShareUrl()
                      if (url) {
                        setShare({ url, title: t('common.shareResource') })
                        setShareOpen(true)
                      }
                    }}
                  >
                    <Share2 className="h-3.5 w-3.5" />
                    {t('common.share')}
                  </Button>
                </Tooltip>
              )}
            </div>
          }
        />
      </div>
      
      <div className="flex-1 min-h-0 overflow-y-auto scroll-fade-mask">
        <div className="space-y-6 p-8">

      <ContentTransition className="space-y-6" loading={loading} skeletonVisible={showSkeleton} skeleton={
        <div className="space-y-6">
          <Card className="overflow-hidden">
            <CardContent className="p-0">
              <div className="grid gap-0 lg:grid-cols-[220px_minmax(0,1fr)]">
                <div className="flex items-start justify-center bg-muted/30 p-6">
                  <Skeleton className="h-36 w-36 rounded-2xl" />
                </div>
                <div className="space-y-5 p-6">
                  <div className="space-y-3">
                    <Skeleton className="h-7 w-2/3 rounded" />
                    <Skeleton className="h-4 w-full rounded" />
                    <Skeleton className="h-4 w-5/6 rounded" />
                  </div>
                  <div className="flex gap-2">
                    <Skeleton className="h-8 w-24 rounded-lg" />
                    <Skeleton className="h-8 w-24 rounded-lg" />
                  </div>
                </div>
              </div>
            </CardContent>
          </Card>

          <div className="grid grid-cols-1 gap-6 xl:grid-cols-[minmax(0,1fr)_420px]">
            <Card>
              <CardContent className="space-y-4 p-6">
                <Skeleton className="h-6 w-28 rounded" />
                <div className="space-y-2">
                  <Skeleton className="h-3 w-full rounded" />
                  <Skeleton className="h-3 w-5/6 rounded" />
                  <Skeleton className="h-3 w-2/3 rounded" />
                </div>
              </CardContent>
            </Card>
            <Card>
              <CardContent className="space-y-4 p-6">
                <Skeleton className="h-6 w-32 rounded" />
                <div className="space-y-2">
                  {Array.from({ length: 4 }).map((_, i) => (
                    <Skeleton key={i} className="h-16 rounded-xl" />
                  ))}
                </div>
              </CardContent>
            </Card>
          </div>
        </div>
      }>
      {error || !detail ? (
        <Card className="p-8">
          <div className="space-y-2 text-center">
            <p className="text-sm font-medium text-foreground">{t('resourceDetail.loadFailed')}</p>
            <p className="text-xs text-muted-foreground">{error ?? t('resourceDetail.notFound')}</p>
          </div>
        </Card>
      ) : (
        <div className="space-y-6">
          <Card className="overflow-hidden">
            <CardContent className="p-0">
              <div className="grid gap-0 lg:grid-cols-[220px_minmax(0,1fr)]">
                <div className="flex items-start justify-center bg-muted/30 p-6">
                  {detail.iconUrl || navIconUrl ? (
                    <img src={detail.iconUrl || navIconUrl} alt={detail.title} className="h-36 w-36 rounded-2xl object-cover ring-1 ring-border/50" />
                  ) : (
                    <div className="flex h-36 w-36 items-center justify-center rounded-2xl bg-muted text-muted-foreground">
                      <Layers className="h-10 w-10 opacity-50" />
                    </div>
                  )}
                </div>

                <div className="space-y-5 p-6">
                  <div className="space-y-3">
                    <div className="flex flex-wrap items-center gap-2">
                      <h2 className="text-2xl font-semibold leading-tight">{lang.startsWith('zh') && cnName ? <>{cnName}<span className="ml-1.5 text-sm font-normal text-muted-foreground/60">| {detail.title}</span></> : detail.title}</h2>
                      {/* 复制资源名称：紧贴标题（复制的是标题本身，位置与语义一致）。
                          图标用 CopyActionIcon（内含 MorphIcon 形变动画：Copy ⇄ Check），
                          与联机房间码等复制入口同一实现，不自行做三元硬切换。 */}
                      <Tooltip content={t('resourceDetail.copyName')}>
                        <button
                          type="button"
                          onClick={handleCopyName}
                          aria-label={t('resourceDetail.copyName')}
                          className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                        >
                          <CopyActionIcon copied={nameCopied} className="h-3.5 w-3.5" />
                        </button>
                      </Tooltip>
                      <Badge variant="secondary">{getSourceLabel(detail.source)}</Badge>
                      {detail.latestVersion && <Badge variant="outline">{t('resourceDetail.latest', { version: detail.latestVersion })}</Badge>}
                    </div>
                    <MinecraftText text={detail.description || t('resourceDetail.noDescription')} className="text-sm leading-7 text-muted-foreground" />
                    {detail.source !== 'ftb' && (
                      <div className="space-y-2">
                        <button
                          onClick={async () => {
                            if (translation) {
                              setTranslation(null)
                              return
                            }
                            const seq = ++introSeq.current
                            setTranslating(true)
                            try {
                              const data = await get<{ translated: string | null }>(`/resources/${resourceId}/translate?source=${detail.source}`).catch(() => null)
                              let text = data?.translated?.trim() ?? ''
                              // 镜像只覆盖部分资源：缺译文时用设置里的翻译接口兜底。
                              if (!text) {
                                const description = detail.description?.trim()
                                if (description) {
                                  const fallback = await post<{ translated: string | null }>('/resources/translate-text', { text: description }, { timeoutMs: 240_000 })
                                  text = fallback?.translated?.trim() ?? ''
                                }
                              }
                              if (seq !== introSeq.current) return
                              if (text) setTranslation(text)
                              else notify(t('resourceDetail.translateFailed'), 'error')
                            } catch {
                              if (seq !== introSeq.current) return
                              notify(t('resourceDetail.translateFailed'), 'error')
                            }
                            setTranslating(false)
                          }}
                          className="inline-flex items-center gap-1 text-xs text-muted-foreground hover:text-foreground transition-colors"
                        >
                          <Languages className="h-3 w-3" />
                          {translating ? t('resourceDetail.translating') : translation ? t('resourceDetail.collapseTranslation') : t('resourceDetail.translateDescription')}
                        </button>
                        {translation && (
                          <div className="rounded-lg border border-border/60 bg-muted/20 p-3 text-sm leading-7 text-foreground">
                            <span className="mr-1.5 rounded bg-primary/10 px-1.5 py-0.5 text-[10px] font-medium text-primary">{t('resourceDetail.translatedMark')}</span>
                            <article className={MARKDOWN_PROSE_CLASS}>
                              <ReactMarkdown remarkPlugins={[remarkGfm]} rehypePlugins={[rehypeRaw, [rehypeSanitize, SANITIZE_SCHEMA]]}>
                                {translation}
                              </ReactMarkdown>
                            </article>
                          </div>
                        )}
                      </div>
                    )}
                  </div>

                  <div className="flex flex-wrap gap-2 text-xs text-muted-foreground">
                    <span className="inline-flex items-center gap-1 rounded-lg bg-muted px-3 py-1.5">
                      <User className="h-3 w-3" />
                      {detail.author || t('resourceDetail.unknownAuthor')}
                    </span>
                    <span className="inline-flex items-center gap-1 rounded-lg bg-muted px-3 py-1.5">
                      <Download className="h-3 w-3" />
                      {formatDownloads(detail.downloadCount)}
                    </span>
                    <button
                      type="button"
                      onClick={handleToggleFavorite}
                      disabled={favBusy}
                      aria-pressed={isFavorited}
                      aria-label={t(isFavorited ? 'resource.favorites.remove' : 'resource.favorites.add')}
                      className={cn(
                        'inline-flex items-center gap-1 rounded-lg px-3 py-1.5 transition-colors disabled:opacity-50',
                        isFavorited
                          ? 'bg-primary/10 text-primary hover:bg-primary/15'
                          : 'bg-muted hover:bg-accent hover:text-foreground',
                      )}
                    >
                      <Heart className={cn('h-3 w-3', isFavorited && 'fill-current')} />
                      {t(isFavorited ? 'resource.favorites.remove' : 'resource.favorites.add')}
                    </button>
                    {/* P2：已收藏时才提供编辑入口（收藏夹 / 备注 / 标签） */}
                    {isFavorited && (
                      <button
                        type="button"
                        onClick={() => setEditOpen(true)}
                        aria-label={t('resource.favorites.edit.open')}
                        className="inline-flex items-center gap-1 rounded-lg bg-muted px-3 py-1.5 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                      >
                        <Pencil className="h-3 w-3" />
                        {t('resource.favorites.edit.open')}
                      </button>
                    )}
                  </div>

                  {/* 所属收藏夹（可多个）/ 自定义标签 / 备注 */}
                  {isFavorited && ((favoriteFolderNames.length > 0) || favoriteEntry?.note || (favoriteEntry?.tags?.length ?? 0) > 0) && (
                    <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                      {favoriteFolderNames.map((name) => (
                        <span key={name} className="inline-flex items-center gap-1 rounded-lg bg-muted px-3 py-1.5">
                          <Folder className="h-3 w-3" />
                          {name}
                        </span>
                      ))}
                      {(favoriteEntry?.tags ?? []).map((tag) => (
                        <Badge key={tag} variant="secondary" className="rounded-full px-3 py-1">{tag}</Badge>
                      ))}
                      {favoriteEntry?.note && (
                        <span className="inline-flex max-w-full items-center gap-1 rounded-lg bg-muted/60 px-3 py-1.5">
                          <StickyNote className="h-3 w-3 shrink-0" />
                          <span className="truncate">{favoriteEntry.note}</span>
                        </span>
                      )}
                    </div>
                  )}

                  {detail.categories.length > 0 && (
                    <div className="space-y-2">
                      <p className="text-sm font-medium text-foreground">{t('resourceDetail.categoryTags')}</p>
                      <div className="flex flex-wrap gap-2">
                        {detail.categories.map((item) => (
                          <Badge key={item} variant="outline" className="gap-1 rounded-full px-3 py-1">
                            <Tag className="h-2.5 w-2.5" />
                            {translateCategory(item, detail.source, lang)}
                          </Badge>
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              </div>
            </CardContent>
          </Card>

          <div className="grid grid-cols-1 gap-6 xl:grid-cols-[minmax(0,1fr)_420px]">
            <Card>
              <CardContent className="space-y-4 p-6">
                <div className="space-y-1 flex items-center justify-between">
                  <h3 className="text-lg font-semibold">{t('resourceDetail.detailedIntro')}</h3>
                  <div className="flex items-center gap-2">
                    <button
                      onClick={async () => {
                        if (bodyTranslation) {
                          setBodyTranslation(null)
                          return
                        }
                        const bodyText = detail.body?.trim() || detail.description
                        if (!bodyText) return
                        setTranslatingBody(true)
                        const seq = ++bodySeq.current
                        try {
                          const data = await post<{ translated: string | null }>('/resources/translate-text', { text: bodyText }, { timeoutMs: 240_000 })
                          const text = data?.translated?.trim() ?? ''
                          if (seq !== bodySeq.current) return
                          if (text) setBodyTranslation(text)
                          else notify(t('resourceDetail.translateFailed'), 'error')
                        } catch {
                          if (seq !== bodySeq.current) return
                          notify(t('resourceDetail.translateFailed'), 'error')
                        }
                        setTranslatingBody(false)
                      }}
                      className="flex h-7 items-center gap-1 text-xs text-muted-foreground hover:text-foreground transition-colors"
                    >
                      <Languages className="h-3 w-3" />
                      {translatingBody ? t('resourceDetail.translating') : bodyTranslation ? t('resourceDetail.showOriginal') : t('resourceDetail.translateBody')}
                    </button>
                    <button onClick={() => setBodyCollapsed(!bodyCollapsed)} className="flex h-7 items-center gap-1 text-xs text-muted-foreground hover:text-foreground transition-colors">
                      {bodyCollapsed ? t('resourceDetail.expand') : t('resourceDetail.collapse')}
                      <ChevronDown className={cn('h-3 w-3 transition-transform', !bodyCollapsed && 'rotate-180')} />
                    </button>
                  </div>
                </div>
                <div className={cn('rounded-xl border border-border/60 bg-muted/20 p-4 overflow-hidden transition-all', bodyCollapsed ? 'max-h-[180px] relative' : '')}>
                  {bodyCollapsed && <div className="absolute inset-x-0 bottom-0 h-12 bg-gradient-to-t from-muted/20 to-transparent pointer-events-none" />}
                  {bodyTranslation ? (
                    <article className={MARKDOWN_PROSE_CLASS}>
                      <ReactMarkdown remarkPlugins={[remarkGfm]} rehypePlugins={[rehypeRaw, [rehypeSanitize, SANITIZE_SCHEMA]]}>
                        {bodyTranslation}
                      </ReactMarkdown>
                    </article>
                  ) : (
                    <article className={MARKDOWN_PROSE_CLASS}>
                      <ReactMarkdown remarkPlugins={[remarkGfm]} rehypePlugins={[rehypeRaw]}>
                        {detail.body?.trim() || detail.description || t('resourceDetail.noMoreContent')}
                      </ReactMarkdown>
                    </article>
                  )}
                </div>
              </CardContent>
            </Card>

            <div className="space-y-6">
              {category === 'mod' && !loadingVersions && !versionsError && resourceId && (
                <DependenciesCard
                  resourceId={resourceId}
                  source={source}
                  versions={filteredVersions}
                  gameVersion={selectedGameVersion}
                  loader={selectedLoader}
                  fromCategory={fromCategory}
                  fromSource={fromSource}
                  instanceId={instanceIdParam || undefined}
                />
              )}

            <Card>
              <CardContent className="space-y-4 p-6">
                <div className="space-y-1">
                  <h3 className="text-lg font-semibold">{t('resourceDetail.selectVersionInstall')}</h3>
                </div>

                <div className="grid gap-3 sm:grid-cols-2">
                  <div className="space-y-1.5">
                    <span className="text-xs text-muted-foreground">{t('resourceDetail.gameVersion')}</span>
                    <Select value={selectedGameVersion} onChange={setSelectedGameVersion}>
                      {gameVersionOptions.map((option) => (
                        <SelectOption key={option} value={option}>{option === 'all' ? t('resourceDetail.allVersions') : option}</SelectOption>
                      ))}
                    </Select>
                  </div>

                  <div className="space-y-1.5">
                    <span className="text-xs text-muted-foreground">{t('resourceDetail.loader')}</span>
                    <Select value={selectedLoader} onChange={setSelectedLoader}>
                      {loaderOptions.map((option) => (
                        <SelectOption key={option} value={option}>{option === 'all' ? t('resourceDetail.allLoaders') : option}</SelectOption>
                      ))}
                    </Select>
                  </div>
                </div>

                <div className="max-h-[540px] space-y-2 overflow-y-auto pr-1">
                  {loadingVersions ? (
                    <div className="space-y-2">
                      {versionFetchProgress && (
                        <div className="flex items-center gap-2 rounded-xl border border-border/60 bg-muted/20 px-3 py-2 text-xs text-muted-foreground">
                          <RotateCw className="h-3 w-3 animate-spin" />
                          {t('resourceDetail.fetchingVersions')}
                          <span className="font-medium text-foreground/80">
                            {versionFetchProgress.loaded} / {versionFetchProgress.total}
                          </span>
                        </div>
                      )}
                      {Array.from({ length: 4 }).map((_, i) => (
                        <Skeleton key={i} className="glass-surface rounded-xl border border-border/60 bg-card p-3">
                          <div className="flex items-start justify-between gap-3">
                            <div className="min-w-0 flex-1 space-y-2">
                              <div className="h-4 w-3/5 rounded bg-foreground/10" />
                              <div className="h-3 w-2/5 rounded bg-foreground/10" />
                              <div className="flex gap-1.5">
                                <div className="h-5 w-14 rounded-full bg-foreground/10" />
                                <div className="h-5 w-16 rounded-full bg-foreground/10" />
                                <div className="h-5 w-12 rounded-full bg-foreground/10" />
                              </div>
                            </div>
                            <div className="h-8 w-16 shrink-0 rounded-lg bg-foreground/10" />
                          </div>
                        </Skeleton>
                      ))}
                    </div>
                  ) : versionsError ? (
                    <div className="rounded-xl border border-dashed border-border/60 p-6 text-center text-xs text-muted-foreground">
                      {versionsError}
                    </div>
                  ) : (
                    <>
                      <div className="flex items-center justify-between text-xs text-muted-foreground">
                        <span>{t('resourceDetail.versionCount', { count: versions.length })}</span>
                        <span>{t('resourceDetail.filteredCount', { count: filteredVersions.length })}</span>
                      </div>

                      {filteredVersions.length === 0 ? (
                        <div className="rounded-xl border border-dashed border-border/60 p-6 text-center text-xs text-muted-foreground">
                          {t('resourceDetail.noVersionUnderFilter')}
                        </div>
                      ) : (
                        <>
                        {displayedVersions.map((version) => (
                          <div key={version.id} className="glass-surface anim-row rounded-xl border border-border/60 bg-card p-3 transition-colors hover:!bg-accent/30">
                            <div className="flex items-start justify-between gap-3">
                              <div className="min-w-0 flex-1 space-y-2">
                                <div>
                                  <p className="truncate text-sm font-semibold text-foreground">{version.name || version.versionNumber}</p>
                                  <p className="mt-1 text-xs text-muted-foreground">{version.versionNumber}</p>
                                </div>

                                <div className="flex flex-wrap gap-1.5">
                                  {version.gameVersions.map((gameVersion) => (
                                    <Badge key={gameVersion} variant="outline" className="rounded-full px-2 py-0.5 text-[10px] font-medium">
                                      {gameVersion}
                                    </Badge>
                                  ))}
                                  {version.loaders.map((loader) => (
                                    <LoaderBadge key={loader} loader={loader} />
                                  ))}
                                </div>
                              </div>

                              <div className="flex shrink-0 items-start gap-1.5">
                                {shareable && (
                                  <Tooltip content={t('common.shareVersion')}>
                                    <Button
                                      size="sm"
                                      variant="outline"
                                      aria-label={t('common.shareVersion')}
                                      onClick={() => {
                                        const url = buildShareUrl(version.id)
                                        if (url) {
                                          setShare({ url, title: t('common.shareVersion') })
                                          setShareOpen(true)
                                        }
                                      }}
                                    >
                                      <Share2 className="h-3 w-3" />
                                    </Button>
                                  </Tooltip>
                                )}
                                {category === 'modpack' ? (
                                <div className="flex shrink-0 gap-1.5">
                                  <Button
                                    size="sm"
                                    onClick={async () => {
                                      const settings = await loadSettings()
                                      setModpackGameDir(settings.gameDir)
                                      setModpackIsolation(settings.versionIsolation ?? true)
                                      setModpackInstallVersion(version)
                                    }}
                                  >
                                    <Download className="h-3 w-3" />
                                    {t('resourceDetail.install')}
                                  </Button>
                                  <Tooltip content={t('resourceDetail.saveAs')}>
                                    {source === 'ftb' ? (
                                      <Button
                                        size="sm"
                                        variant="outline"
                                        onClick={() => handleFtbExportJson(version.id, version.name)}
                                      >
                                        <Save className="h-3 w-3" />
                                      </Button>
                                    ) : version.downloads?.[0]?.url ? (
                                      <Button
                                        size="sm"
                                        variant="outline"
                                        onClick={() => handleDownload(version.id, version.downloads[0].url, version.downloads[0].fileName)}
                                      >
                                        <Save className="h-3 w-3" />
                                      </Button>
                                    ) : null}
                                  </Tooltip>
                                </div>
                              ) : source === 'ftb' ? (
                                downloadsByVersion[version.id]?.[0]?.url ? (
                                  <Button
                                    size="sm"
                                    className="shrink-0"
                                    onClick={() => handleDownload(version.id, downloadsByVersion[version.id][0].url, downloadsByVersion[version.id][0].fileName)}
                                  >
                                    <Download className="h-3 w-3" />
                                    {t('resourceDetail.install')}
                                  </Button>
                                ) : (
                                  <Button
                                    size="sm"
                                    className="shrink-0"
                                    disabled={loadingDownloadsFor === version.id}
                                    onClick={() => handleLoadDownloads(version.id)}
                                  >
                                    <Download className="h-3 w-3" />
                                    {loadingDownloadsFor === version.id ? t('resourceDetail.loading') : t('resourceDetail.getDownload')}
                                  </Button>
                                )
                              ) : version.downloads?.[0]?.url ? (
                                <div className="flex shrink-0 gap-1.5">
                                  <Button
                                    size="sm"
                                    onClick={() => setInstallVersion(version)}
                                  >
                                    <Download className="h-3 w-3" />
                                    {t('resourceDetail.install')}
                                  </Button>
                                  <Tooltip content={t('resourceDetail.saveAs')}>
                                    <Button
                                      size="sm"
                                      variant="outline"
                                      onClick={() => handleDownload(version.id, version.downloads[0].url, version.downloads[0].fileName)}
                                    >
                                      <Save className="h-3 w-3" />
                                    </Button>
                                  </Tooltip>
                                </div>
                              ) : (
                                <Button
                                  size="sm"
                                  className="shrink-0"
                                  disabled
                                >
                                  <Download className="h-3 w-3" />
                                  {t('resourceDetail.noDownload')}
                                </Button>
                              )}
                              </div>
                            </div>
                          </div>
                        ))}
                        {visibleCount < filteredVersions.length && (
                          <button
                            onClick={() => setVisibleCount(prev => prev + PAGE_SIZE)}
                            className="flex w-full items-center justify-center gap-2 rounded-xl border border-dashed border-border/60 p-3 text-xs text-muted-foreground transition-colors hover:border-primary/30 hover:text-primary"
                          >
                            <ChevronDown className="h-3 w-3" />
                            {t('resourceDetail.loadMore', { count: filteredVersions.length - visibleCount })}
                          </button>
                        )}
                        </>
                      )}
                    </>
                  )}
                </div>
              </CardContent>
            </Card>
            </div>
          </div>
        </div>
      )}
      </ContentTransition>
        </div>
      </div>

      {modpackInstallVersion && (
        <ModpackInstallDialog
          open={!!modpackInstallVersion}
          onClose={() => setModpackInstallVersion(null)}
          modpackName={detail?.title || modpackInstallVersion.name || ''}
          projectId={resourceId || ''}
          source={source}
          selectedVersion={modpackInstallVersion}
          gameDir={modpackGameDir}
          versionIsolation={modpackIsolation}
          iconUrl={detail?.iconUrl}
        />
      )}

      {installVersion && (
        <ResourceInstallDialog
          open={!!installVersion}
          onClose={() => setInstallVersion(null)}
          resourceId={resourceId || ''}
          resourceTitle={detail?.title || ''}
          resourceIcon={detail?.iconUrl || ''}
          source={source}
          category={category}
          instanceId={instanceIdParam || undefined}
          initialVersion={installVersion}
          resourceCnName={cnName}
        />
      )}

      {editOpen && favoriteEntry && (
        <FavoriteEditDialog
          open={true}
          onClose={() => setEditOpen(false)}
          favorite={favoriteEntry}
          category={category}
          onSaved={() => notify(t('resource.favorites.edit.saved'), 'success')}
        />
      )}

      <ShareLinkDialog
        open={shareOpen}
        onClose={() => setShareOpen(false)}
        title={share?.title ?? ''}
        url={share?.url ?? ''}
      />
    </PageShell>
  )
}
