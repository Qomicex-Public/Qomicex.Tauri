// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from 'react'
import type { ReactNode } from 'react'
import {
  BookmarkPlus,
  ChevronDown,
  Pencil,
  RotateCw,
  Search,
  Shirt,
  Trash2,
  Upload,
} from 'lucide-react'
import {
  Button,
  cn,
  Dialog,
  DialogHeader,
  DialogTitle,
  Input,
  Select,
  SelectOption,
  Skeleton,
  TabContent,
  Tabs,
  useMessageBox,
} from './ui'
import type { Tab } from './ui'
import { ContentTransition } from './ContentTransition.tsx'
import { useAnimatedList } from '../hooks/useGsapAnimations.ts'
import { useDelayedFlag } from '../hooks/useDelayedFlag.ts'
import { SkinViewer3D } from './SkinViewer3D.tsx'
import { useSkinThumbnail } from '../lib/skin-thumbnail.ts'
import { capeDisplayName } from '../lib/cape-names.ts'
import { useI18n } from '../i18n/index.tsx'
import {
  applySkinTexture,
  catalogSkinTextureUrl,
  deleteLibrarySkin,
  getCatalog,
  getPlayerTextureUrl,
  importLibrarySkin,
  librarySkinTextureUrl,
  listLibrarySkins,
  lookupPlayer,
  saveLibrarySkin,
  saveLibrarySkinFromCatalog,
  syncLibrarySkinsFromAccounts,
  updateLibrarySkin,
} from '../api/skin.ts'
import type { Account, CatalogSkin, LibrarySkin, McCape } from '../types/index.ts'

type TabId = 'library' | 'online' | 'player' | 'cape'
type CatalogSource = 'skinmc' | 'mineskin' | 'littleskin' | 'mczwlt'
type SkinModel = 'classic' | 'slim'

type Selection =
  | { kind: 'library'; id: string; name: string; model: string; textureUrl: string }
  | {
      kind: 'catalog'
      source: CatalogSource
      id: string
      name: string
      model: string
      textureUrl: string
    }
  | { kind: 'player'; name: string; model: string; textureUrl: string; rawUrl: string }

interface Props {
  open: boolean
  onClose: () => void
  account: Account | null
  currentTextureUrl: string
  currentModel: string | null
  onApplied: () => void
  mcCapes: McCape[]
  capeImages: Map<string, string>
  capeBusy: boolean
  capeError: boolean
  onCapeTabOpen: () => void
  onCapeToggle: (cape: McCape) => void
}

const TAGS = ['girl', 'boy', 'steve', 'suit', 'cute', 'anime', 'knight', 'fox', 'cat', 'dog']

function asModel(value: string): SkinModel {
  return value === 'slim' ? 'slim' : 'classic'
}

/** 按 id 去重后前插，后端去重返回已有条目时不会出现重复卡片。 */
function prependItem(list: LibrarySkin[], item: LibrarySkin): LibrarySkin[] {
  return [item, ...list.filter((entry) => entry.id !== item.id)]
}

export function SkinLibraryDrawer({
  open,
  onClose,
  account,
  currentTextureUrl,
  currentModel,
  onApplied,
  mcCapes,
  capeImages,
  capeBusy,
  capeError,
  onCapeTabOpen,
  onCapeToggle,
}: Props) {
  const { t, lang } = useI18n()
  const { confirm: msgConfirm, notify } = useMessageBox()
  const fileRef = useRef<HTMLInputElement>(null)
  // 账户皮肤同步在打开抽屉时后台执行；用 ref 取最新文案，避免 effect 依赖抖动。
  const notifyRef = useRef(notify)
  notifyRef.current = notify
  const tRef = useRef(t)
  tRef.current = t

  const [tab, setTab] = useState<TabId>('library')
  const [items, setItems] = useState<LibrarySkin[]>([])
  const [libraryLoading, setLibraryLoading] = useState(false)
  const [libraryError, setLibraryError] = useState(false)
  const [selection, setSelection] = useState<Selection | null>(null)
  const [applyModel, setApplyModel] = useState<SkinModel>('classic')
  const [busy, setBusy] = useState(false)

  const [source, setSource] = useState<CatalogSource>('skinmc')
  const [sort, setSort] = useState('latest')
  const [tag, setTag] = useState<string | null>(null)
  const [keywordInput, setKeywordInput] = useState('')
  const [keyword, setKeyword] = useState('')
  const [catalog, setCatalog] = useState<CatalogSkin[]>([])
  const [catalogNext, setCatalogNext] = useState<string | null>(null)
  const [catalogLoading, setCatalogLoading] = useState(false)
  const [catalogError, setCatalogError] = useState(false)
  // 追加失败只影响页脚：复用一个整页错误态会把已加载的列表换成错误横幅。
  const [loadMoreError, setLoadMoreError] = useState(false)
  // 哨兵用 state：ContentTransition 在骨架退场后才挂载列表，effect 首次运行时还没有这个节点。
  const [sentinelEl, setSentinelEl] = useState<HTMLDivElement | null>(null)
  // 同步闸门：IO 回调可能在 setCatalogLoading 生效前连续触发，只靠状态会重复请求同一页。
  const loadMoreBusyRef = useRef(false)
  const [fallback, setFallback] = useState(false)
  // 后端降级后会自动把 source 改成 mineskin；这次 effect 重跑直接跳过，
  // 复用降级响应，避免重复请求，也避免把 fallback 提示覆盖掉。
  const skipNextCatalogLoad = useRef(false)
  // 来源/排序/标签/关键词每变一次 +1；分页响应回来时若不是当前版本就丢弃。
  const catalogQueryVersion = useRef(0)
  // 本次打开期间删掉的条目：初始化列表返回旧快照时不能把它们加回来。
  const deletedIdsRef = useRef<Set<string>>(new Set())
  // 异步完成时读取最新选择，避免把用户后来选中的条目切回去。
  const selectionRef = useRef<Selection | null>(selection)
  selectionRef.current = selection
  // 玩家查询也带版本号，切走标签后旧结果不再覆盖选择。
  const playerQueryVersion = useRef(0)
  const onCapeTabOpenRef = useRef(onCapeTabOpen)
  onCapeTabOpenRef.current = onCapeTabOpen

  const [playerQuery, setPlayerQuery] = useState('')
  const [playerLoading, setPlayerLoading] = useState(false)
  const [playerError, setPlayerError] = useState(false)

  // 骨架只在「新一轮加载且列表为空」时出现：追加时列表还在，不遮挡已加载内容。
  const librarySkeletonLoading = libraryLoading && items.length === 0
  const catalogSkeletonLoading = catalogLoading && catalog.length === 0
  const librarySkeletonVisible = useDelayedFlag(librarySkeletonLoading)
  const catalogSkeletonVisible = useDelayedFlag(catalogSkeletonLoading)
  const libraryListRef = useAnimatedList<HTMLDivElement>()
  const catalogListRef = useAnimatedList<HTMLDivElement>([], { y: 10 })
  const capeListRef = useAnimatedList<HTMLDivElement>()

  const [renameTarget, setRenameTarget] = useState<LibrarySkin | null>(null)
  const [renameName, setRenameName] = useState('')
  const [renameModel, setRenameModel] = useState<SkinModel>('classic')

  useEffect(() => {
    if (!open) {
      playerQueryVersion.current += 1
      return
    }
    let cancelled = false
    setLibraryLoading(true)
    setLibraryError(false)
    listLibrarySkins()
      .then((list) => {
        if (cancelled) return
        // 初始化期间可能已保存了新皮肤；按 id 合并，别用旧列表覆盖。
        setItems((prev) => {
          const known = new Set(list.map((item) => item.id))
          return [
            ...prev.filter(
              (item) => !known.has(item.id) && !deletedIdsRef.current.has(item.id),
            ),
            ...list.filter((item) => !deletedIdsRef.current.has(item.id)),
          ]
        })
        // 账户列表里正在使用的皮肤自动入库；失败不影响本地库展示。
        syncLibrarySkinsFromAccounts()
          .then((res) => {
            if (cancelled || res.added === 0) return
            setItems((prev) => {
              const known = new Set(prev.map((item) => item.id))
              return [
                ...res.items.filter(
                  (item) => !known.has(item.id) && !deletedIdsRef.current.has(item.id),
                ),
                ...prev,
              ]
            })
            notifyRef.current(
              tRef.current('dialogs.skinLibrary.syncedFromAccounts', { count: res.added }),
              'success',
            )
          })
          .catch(() => {})
      })
      .catch(() => {
        if (!cancelled) setLibraryError(true)
      })
      .finally(() => {
        if (!cancelled) setLibraryLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [open])

  useEffect(() => {
    if (open && tab === 'cape') onCapeTabOpenRef.current()
  }, [open, tab])

  useEffect(() => {
    if (!open || tab !== 'online') return
    if (skipNextCatalogLoad.current) {
      skipNextCatalogLoad.current = false
      return
    }
    catalogQueryVersion.current += 1
    let cancelled = false
    // 新一代请求接管：放行闸门（上一代追加的 finally 因版本不匹配不会再清）。
    loadMoreBusyRef.current = false
    setCatalogLoading(true)
    setCatalogError(false)
    setLoadMoreError(false)
    // 切换来源/排序/标签/关键词时清空旧列表，避免上一源的首项残留。
    setCatalog([])
    setCatalogNext(null)
    getCatalog({
      source,
      sort: source === 'skinmc' || source === 'littleskin' ? sort : undefined,
      tag: source === 'skinmc' ? (tag ?? undefined) : undefined,
      keyword: supportsKeyword(source) ? keyword.trim() || undefined : undefined,
      page: 1,
    })
      .then((res) => {
        if (cancelled) return
        setCatalog(res.items)
        setCatalogNext(res.next)
        setFallback(res.fallback)
        if (res.fallback) {
          // 复用本次降级响应，避免自动切换 source 后重复请求并覆盖提示。
          skipNextCatalogLoad.current = true
          setSource('mineskin')
        }
      })
      .catch(() => {
        if (!cancelled) setCatalogError(true)
      })
      .finally(() => {
        if (!cancelled) setCatalogLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [open, tab, source, sort, tag, keyword])

  function selectLibrary(item: LibrarySkin) {
    setApplyModel(asModel(item.model))
    setSelection({
      kind: 'library',
      id: item.id,
      name: item.name,
      model: item.model,
      textureUrl: librarySkinTextureUrl(item.id),
    })
  }

  function selectCatalog(item: CatalogSkin) {
    setApplyModel(asModel(item.model))
    setSelection({
      kind: 'catalog',
      source: asSource(item.source),
      id: item.id,
      name: item.name,
      model: item.model,
      textureUrl: catalogSkinTextureUrl(item.source, item.id),
    })
  }

  async function handleApply() {
    if (!selection || !account) return
    setBusy(true)
    try {
      await applySkinTexture(
        selection.textureUrl,
        account.uuid,
        account.loginMethod,
        account.serverUrl,
        applyModel,
      )
      notify(t('dialogs.skinLibrary.applied'), 'success')
      onApplied()
    } catch {
      notify(t('dialogs.skinLibrary.applyFailed'), 'error')
    } finally {
      setBusy(false)
    }
  }

  async function handleSave() {
    if (!selection || selection.kind === 'library') return
    setBusy(true)
    try {
      const saved =
        selection.kind === 'catalog'
          ? await saveLibrarySkinFromCatalog(
              selection.source,
              selection.id,
              selection.name,
              applyModel,
            )
          : await importLibrarySkin(selection.rawUrl, selection.name, applyModel)
      deletedIdsRef.current.delete(saved.id)
      setItems((prev) => prependItem(prev, saved))
      notify(t('dialogs.skinLibrary.saved'), 'success')
    } catch {
      notify(t('dialogs.skinLibrary.saveFailed'), 'error')
    } finally {
      setBusy(false)
    }
  }

  async function handleImportFile(file: File) {
    setBusy(true)
    try {
      const name = file.name.replace(/\.png$/i, '').trim() || t('dialogs.skinLibrary.untitled')
      const saved = await saveLibrarySkin(file, name, applyModel)
      deletedIdsRef.current.delete(saved.id)
      setItems((prev) => prependItem(prev, saved))
      notify(t('dialogs.skinLibrary.saved'), 'success')
    } catch {
      notify(t('dialogs.skinLibrary.saveFailed'), 'error')
    } finally {
      setBusy(false)
    }
  }

  async function handleSaveCurrent() {
    if (!account || !currentModel) return
    setBusy(true)
    try {
      const resp = await fetch(currentTextureUrl)
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`)
      const blob = await resp.blob()
      const file = new File([blob], 'skin.png', { type: 'image/png' })
      const saved = await saveLibrarySkin(file, account.name, currentModel)
      deletedIdsRef.current.delete(saved.id)
      setItems((prev) => prependItem(prev, saved))
      notify(t('dialogs.skinLibrary.saved'), 'success')
    } catch {
      notify(t('dialogs.skinLibrary.saveFailed'), 'error')
    } finally {
      setBusy(false)
    }
  }

  async function handleDelete() {
    if (!selection || selection.kind !== 'library') return
    if (!(await msgConfirm(t('dialogs.skinLibrary.deleteConfirm')))) return
    setBusy(true)
    try {
      await deleteLibrarySkin(selection.id)
      deletedIdsRef.current.add(selection.id)
      setItems((prev) => prev.filter((item) => item.id !== selection.id))
      setSelection(null)
    } catch {
      notify(t('dialogs.skinLibrary.deleteFailed'), 'error')
    } finally {
      setBusy(false)
    }
  }

  function openRename() {
    if (!selection || selection.kind !== 'library') return
    const item = items.find((entry) => entry.id === selection.id)
    if (!item) return
    setRenameName(item.name)
    setRenameModel(asModel(item.model))
    setRenameTarget(item)
  }

  async function handleRenameSave() {
    if (!renameTarget) return
    setBusy(true)
    try {
      const updated = await updateLibrarySkin(renameTarget.id, {
        name: renameName.trim() || renameTarget.name,
        model: renameModel,
      })
      setItems((prev) => prev.map((item) => (item.id === updated.id ? updated : item)))
      // 完成时以最新选择为准：用户可能已改选别的条目。
      setSelection((prev) =>
        prev && prev.kind === 'library' && prev.id === updated.id
          ? { ...prev, name: updated.name, model: updated.model }
          : prev,
      )
      const current = selectionRef.current
      if (current && current.kind === 'library' && current.id === updated.id) {
        setApplyModel(asModel(updated.model))
      }
      setRenameTarget(null)
    } catch {
      notify(t('dialogs.skinLibrary.saveFailed'), 'error')
    } finally {
      setBusy(false)
    }
  }

  /**
   * 追加下一页。`catalogNext` 是统一游标：页码来源当页码用，MineSkin 当 `after` 用，
   * 后端对四类来源都返回同一个字段，前端不需要分支维护两套分页语义。
   *
   * 追加失败只写 `loadMoreError`（页脚提示 + 重试）：已加载的列表必须留在屏幕上。
   */
  const loadMore = useCallback(async () => {
    if (loadMoreBusyRef.current || catalogLoading || !catalogNext) return
    const version = catalogQueryVersion.current
    loadMoreBusyRef.current = true
    setCatalogLoading(true)
    setLoadMoreError(false)
    try {
      const res =
        source === 'mineskin'
          ? await getCatalog({ source, after: catalogNext })
          : await getCatalog({
              source,
              sort: source === 'skinmc' || source === 'littleskin' ? sort : undefined,
              tag: source === 'skinmc' ? (tag ?? undefined) : undefined,
              keyword: supportsKeyword(source) ? keyword.trim() || undefined : undefined,
              page: Number(catalogNext),
            })
      if (version !== catalogQueryVersion.current) return
      if (res.fallback) {
        // 分页时 SkinMC 失败：整体切到 fallback 结果，别把 MineSkin 首页追加到 SkinMC 列表后面。
        setFallback(true)
        setCatalog(res.items)
        setCatalogNext(res.next)
        skipNextCatalogLoad.current = true
        setSource('mineskin')
        return
      }
      // 页码来源跨页会重复（SkinMC 随机排序尤其明显），重复 key 会撞车。
      const seen = new Set(catalog.map((item) => `${item.source}:${item.id}`))
      const fresh = res.items.filter((item) => !seen.has(`${item.source}:${item.id}`))
      setCatalog((prev) => [...prev, ...fresh])
      // 空页、整页都是重复、next 回环（与当前游标相同）= 后端没有更多了。
      // 不在这里停：游标会一直前进，用户滚到底却看不到新增，IO 也可能反复打同一页。
      setCatalogNext(fresh.length === 0 || res.next === catalogNext ? null : res.next)
    } catch {
      if (version === catalogQueryVersion.current) setLoadMoreError(true)
    } finally {
      // 版本不匹配说明新一轮筛选已接管：闸门由新一轮重置，这里不能清，
      // 否则新旧两代请求可能同时放行同一页。
      if (version === catalogQueryVersion.current) {
        setCatalogLoading(false)
        loadMoreBusyRef.current = false
      }
    }
  }, [catalog, catalogLoading, catalogNext, keyword, sort, source, tag])

  // IntersectionObserver 回调走 ref：effect 只按「观察目标 / 闸门状态」重建，
  // 不因 loadMore 每次渲染换身份而反复断开重连。
  const loadMoreRef = useRef(loadMore)
  loadMoreRef.current = loadMore

  // 无限滚动：观察列表底部哨兵，进入视口（预取 300px）即追加下一页。
  // root 取最近的可滚动祖先（抽屉 body）；用 viewport 作 root 的哨兵永远不会相交。
  useEffect(() => {
    if (!open || tab !== 'online') return
    const target = sentinelEl
    if (!target) return
    if (!catalogNext || catalogLoading || loadMoreError) return
    let node: HTMLElement | null = target.parentElement
    while (node) {
      const style = getComputedStyle(node)
      if (/(auto|scroll|overlay)/.test(style.overflowY)) break
      node = node.parentElement
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) void loadMoreRef.current()
      },
      { root: node, rootMargin: '300px 0px' },
    )
    observer.observe(target)
    return () => observer.disconnect()
    // 哨兵由 ContentTransition 在骨架退场后挂载，sentinelEl 变化会重新触发本 effect；
    // catalogLoading 进依赖是为了加载结束后重新挂载观察者（哨兵可能仍在预取区内）。
  }, [open, tab, sentinelEl, catalogNext, catalogLoading, loadMoreError])

  async function handlePlayerSearch() {
    const query = playerQuery.trim()
    if (!query) return
    const version = ++playerQueryVersion.current
    setPlayerLoading(true)
    setPlayerError(false)
    try {
      const found = await lookupPlayer(query)
      if (version !== playerQueryVersion.current) return
      setApplyModel(asModel(found.model))
      setSelection({
        kind: 'player',
        name: found.name,
        model: found.model,
        textureUrl: getPlayerTextureUrl(found.uuid),
        rawUrl: found.skinUrl,
      })
    } catch {
      if (version === playerQueryVersion.current) setPlayerError(true)
    } finally {
      if (version === playerQueryVersion.current) setPlayerLoading(false)
    }
  }

  const tabs: Tab[] = [
    { id: 'library', label: t('dialogs.skinLibrary.tabLibrary'), count: items.length },
    { id: 'online', label: t('dialogs.skinLibrary.tabOnline') },
    { id: 'player', label: t('dialogs.skinLibrary.tabPlayer') },
    ...(account?.loginMethod === 'Microsoft'
      ? [{ id: 'cape', label: t('accountDetail.cape') }]
      : []),
  ]

  return (
    <Dialog open={open} onClose={onClose} side="right">
      <DialogHeader onClose={onClose} closeLabel={t('common.close')}>
        <DialogTitle>{t('dialogs.skinLibrary.title')}</DialogTitle>
      </DialogHeader>

      <div className="px-4 pt-3" data-skin-tabs>
        <Tabs
          tabs={tabs}
          activeTab={tab}
          onChange={(id) => {
            setTab(id as TabId)
            setSelection(null)
            setPlayerError(false)
            playerQueryVersion.current += 1
          }}
        />
      </div>

      <div className="flex-1 space-y-3 overflow-y-auto px-4 py-4">
        <TabContent activeTab={tab} tabId="library">
          <div className="space-y-3">
            <div className="flex flex-wrap items-center gap-2">
              <input
                ref={fileRef}
                type="file"
                accept="image/png"
                className="hidden"
                onChange={(e) => {
                  const file = e.target.files?.[0]
                  if (file) void handleImportFile(file)
                  e.target.value = ''
                }}
              />
              <Button size="sm" onClick={() => fileRef.current?.click()} disabled={busy}>
                <Upload className="mr-1 h-3.5 w-3.5" />
                {t('dialogs.skinLibrary.importFile')}
              </Button>
              <Button
                size="sm"
                variant="outline"
                onClick={handleSaveCurrent}
                disabled={busy || !account || !currentModel}
              >
                <BookmarkPlus className="mr-1 h-3.5 w-3.5" />
                {t('dialogs.skinLibrary.saveCurrent')}
              </Button>
            </div>
            {libraryError && <ErrorBanner text={t('dialogs.skinLibrary.loadFailed')} />}
            <ContentTransition
              loading={librarySkeletonLoading}
              skeletonVisible={librarySkeletonVisible}
              veil
              skeleton={<GridSkeleton />}
            >
              {items.length === 0 ? (
                <EmptyState
                  icon={<BookmarkPlus className="h-5 w-5" />}
                  text={t('dialogs.skinLibrary.empty')}
                />
              ) : (
                <div
                  ref={libraryListRef}
                  data-skin-grid="library"
                  className="grid grid-cols-3 gap-3"
                >
                  {items.map((item) => (
                    <SkinCard
                      key={item.id}
                      dataKey={`lib:${item.id}`}
                      name={item.name}
                      model={item.model}
                      textureUrl={librarySkinTextureUrl(item.id)}
                      selected={selection?.kind === 'library' && selection.id === item.id}
                      onClick={() => selectLibrary(item)}
                    />
                  ))}
                </div>
              )}
            </ContentTransition>
          </div>
        </TabContent>

        <TabContent activeTab={tab} tabId="online">
          <div className="space-y-3">
            <div className="flex flex-wrap items-center gap-2">
              <Select
                value={source}
                onChange={(value) => {
                  const next = asSource(value)
                  setSource(next)
                  setFallback(false)
                  setSelection(null)
                  if (!supportsSort(next, sort)) setSort('latest')
                }}
                className="w-36"
              >
                <SelectOption value="skinmc">SkinMC</SelectOption>
                <SelectOption value="mineskin">MineSkin</SelectOption>
                <SelectOption value="littleskin">LittleSkin</SelectOption>
                <SelectOption value="mczwlt">{t('dialogs.skinLibrary.sourceMczwlt')}</SelectOption>
              </Select>
              <Select
                value={sort}
                onChange={setSort}
                className="w-32"
                disabled={source === 'mineskin' || source === 'mczwlt'}
              >
                <SelectOption value="latest">{t('dialogs.skinLibrary.sortLatest')}</SelectOption>
                <SelectOption value="popular">{t('dialogs.skinLibrary.sortPopular')}</SelectOption>
                <SelectOption value="random" disabled={source === 'littleskin'}>
                  {t('dialogs.skinLibrary.sortRandom')}
                </SelectOption>
                <SelectOption value="today" disabled={source === 'littleskin'}>
                  {t('dialogs.skinLibrary.sortToday')}
                </SelectOption>
              </Select>
            </div>

            {supportsKeyword(source) && (
              <form
                className="flex gap-2"
                onSubmit={(e) => {
                  e.preventDefault()
                  setKeyword(keywordInput.trim())
                  setSelection(null)
                }}
              >
                <Input
                  value={keywordInput}
                  onChange={(e) => setKeywordInput(e.target.value)}
                  placeholder={t('dialogs.skinLibrary.searchPlaceholder')}
                />
                <Button type="submit" size="sm" variant="outline">
                  <Search className="mr-1 h-3.5 w-3.5" />
                  {t('common.search')}
                </Button>
              </form>
            )}

            {source === 'skinmc' && (
              <div className="flex gap-1.5 overflow-x-auto pb-1">
                {TAGS.map((slug) => (
                  <button
                    key={slug}
                    onClick={() => {
                      setTag(tag === slug ? null : slug)
                      setSelection(null)
                    }}
                    className={cn(
                      'shrink-0 rounded-full border px-2.5 py-1 text-xs transition-colors',
                      tag === slug
                        ? 'border-primary bg-primary/10 text-primary'
                        : 'border-input text-muted-foreground hover:border-primary/50',
                    )}
                  >
                    #{slug}
                  </button>
                ))}
              </div>
            )}

            {fallback && (
              <div className="rounded-md bg-amber-500/10 px-3 py-2 text-xs text-amber-600 dark:text-amber-400">
                {t('dialogs.skinLibrary.fallback')}
              </div>
            )}
            {catalogError && <ErrorBanner text={t('dialogs.skinLibrary.loadFailed')} />}

            <ContentTransition
              loading={catalogSkeletonLoading}
              skeletonVisible={catalogSkeletonVisible}
              veil
              skeleton={<GridSkeleton />}
            >
              {catalog.length === 0 ? (
                <EmptyState
                  icon={<Search className="h-5 w-5" />}
                  text={
                    supportsKeyword(source) && keyword
                      ? t('dialogs.skinLibrary.noResults')
                      : t('dialogs.skinLibrary.emptyOnline')
                  }
                />
              ) : (
                <div
                  ref={catalogListRef}
                  data-skin-grid="catalog"
                  className="grid grid-cols-3 gap-3"
                >
                  {catalog.map((item) => (
                    <SkinCard
                      key={`${item.source}:${item.id}`}
                      dataKey={`${item.source}:${item.id}`}
                      name={item.name}
                      model={item.model}
                      textureUrl={catalogSkinTextureUrl(item.source, item.id)}
                      selected={
                        selection?.kind === 'catalog' &&
                        selection.id === item.id &&
                        selection.source === asSource(item.source)
                      }
                      onClick={() => selectCatalog(item)}
                    />
                  ))}
                </div>
              )}

              {catalog.length > 0 && (
                /* 哨兵常驻：条件渲染会让 IO 目标消失、自动续接断链；状态文案叠在它上面。 */
                <div
                  ref={setSentinelEl}
                  data-load-more-sentinel
                  className="flex min-h-[32px] flex-col items-center justify-center gap-2 pt-1"
                >
                  {loadMoreError ? (
                    <>
                      <p className="text-xs text-destructive">
                        {t('dialogs.skinLibrary.loadFailed')}
                      </p>
                      <Button variant="outline" size="sm" onClick={() => void loadMore()}>
                        <RotateCw className="mr-1 h-3 w-3" />
                        {t('resource.retry')}
                      </Button>
                    </>
                  ) : !catalogNext ? (
                    <p className="text-center text-xs text-muted-foreground/50">
                      {t('resource.allShown', { count: catalog.length })}
                    </p>
                  ) : catalogLoading ? (
                    <p className="flex items-center gap-1.5 text-xs text-muted-foreground/70">
                      <RotateCw className="h-3 w-3 animate-spin" />
                      {t('resource.loading')}
                    </p>
                  ) : (
                    <Button variant="outline" size="sm" onClick={() => void loadMore()}>
                      {t('dialogs.skinLibrary.loadMore')}
                      <ChevronDown className="ml-1 h-3.5 w-3.5" />
                    </Button>
                  )}
                </div>
              )}
            </ContentTransition>
          </div>
        </TabContent>

        <TabContent activeTab={tab} tabId="player">
          <div className="space-y-3">
            <form
              className="flex gap-2"
              onSubmit={(e) => {
                e.preventDefault()
                void handlePlayerSearch()
              }}
            >
              <Input
                value={playerQuery}
                onChange={(e) => setPlayerQuery(e.target.value)}
                placeholder={t('dialogs.skinLibrary.playerPlaceholder')}
              />
              <Button type="submit" size="sm" disabled={playerLoading || !playerQuery.trim()}>
                <Search className="mr-1 h-3.5 w-3.5" />
                {t('common.search')}
              </Button>
            </form>
            {playerError && <ErrorBanner text={t('dialogs.skinLibrary.playerNotFound')} />}
            <p className="text-xs text-muted-foreground">{t('dialogs.skinLibrary.playerHint')}</p>
          </div>
        </TabContent>

        <TabContent activeTab={tab} tabId="cape">
          <div className="space-y-3">
            {capeError && <ErrorBanner text={t('dialogs.skinLibrary.loadFailed')} />}
            {mcCapes.length === 0 ? (
              capeError ? null : (
                <EmptyState
                  icon={<Shirt className="h-5 w-5" />}
                  text={capeBusy ? t('common.loading') : t('dialogs.cape.noCapes')}
                />
              )
            ) : (
              <div ref={capeListRef} data-cape-grid className="grid grid-cols-3 gap-3">
                {mcCapes.map((c) => {
                  const active = c.state === 'ACTIVE'
                  const label = capeDisplayName(c.id, c.alias, lang)
                  const imageUrl = capeImages.get(c.id)
                  return (
                    <button
                      key={c.id}
                      data-key={c.id}
                      onClick={() => onCapeToggle(c)}
                      disabled={capeBusy}
                      className={cn(
                        'group anim-row relative flex aspect-square flex-col overflow-hidden rounded-xl border bg-muted/40',
                        active
                          ? 'border-primary ring-2 ring-primary/40'
                          : 'border-input hover:border-primary/50',
                      )}
                    >
                      <div className="flex min-h-0 flex-1 items-center justify-center p-1.5">
                        {imageUrl ? (
                          <img
                            src={imageUrl}
                            alt={label}
                            className="h-full w-full object-contain"
                          />
                        ) : (
                          <span className="text-[10px] text-muted-foreground">
                            {t('dialogs.cape.loadingShort')}
                          </span>
                        )}
                      </div>
                      <span className="truncate px-1.5 pb-1.5 text-center text-[11px]">
                        {label}
                      </span>
                      {active && (
                        <span className="absolute right-1.5 top-1.5 rounded-full bg-primary px-1.5 py-0.5 text-[10px] text-primary-foreground">
                          {t('dialogs.cape.inUse')}
                        </span>
                      )}
                      {!active && (
                        <span className="absolute inset-0 flex items-center justify-center bg-black/45 text-xs font-medium text-white opacity-0 transition-opacity group-hover:opacity-100">
                          {t('dialogs.cape.clickToEquip')}
                        </span>
                      )}
                    </button>
                  )
                })}
              </div>
            )}
          </div>
        </TabContent>
      </div>

      {selection && (
        <div className="shrink-0 border-t border-border bg-popover/95 p-4">
          <div className="flex gap-3">
            <div className="shrink-0 overflow-hidden rounded-lg bg-black/20">
              <SkinViewer3D
                textureUrl={selection.textureUrl}
                model={applyModel}
                width={104}
                height={144}
                zoom={0.5}
                name={selection.name}
                showNameTag={false}
              />
            </div>
            <div className="min-w-0 flex-1 space-y-2">
              <div className="truncate text-sm font-medium" title={selection.name}>
                {selection.name}
              </div>
              <div className="inline-flex rounded-md border border-input p-0.5">
                {(['classic', 'slim'] as const).map((model) => (
                  <button
                    key={model}
                    onClick={() => setApplyModel(model)}
                    className={cn(
                      'rounded px-2 py-0.5 text-xs transition-colors',
                      applyModel === model
                        ? 'bg-primary/10 text-primary'
                        : 'text-muted-foreground hover:text-foreground',
                    )}
                  >
                    {t(model === 'classic' ? 'accountDetail.classicArm' : 'accountDetail.slimArm')}
                  </button>
                ))}
              </div>
              <div className="flex flex-wrap gap-2">
                <Button size="sm" onClick={handleApply} disabled={busy || !account}>
                  {t('dialogs.skinLibrary.apply')}
                </Button>
                {selection.kind !== 'library' && (
                  <Button size="sm" variant="outline" onClick={handleSave} disabled={busy}>
                    {t('dialogs.skinLibrary.saveToLibrary')}
                  </Button>
                )}
                {selection.kind === 'library' && (
                  <>
                    <Button size="sm" variant="outline" onClick={openRename} disabled={busy}>
                      <Pencil className="mr-1 h-3.5 w-3.5" />
                      {t('dialogs.skinLibrary.rename')}
                    </Button>
                    <Button size="sm" variant="outline" onClick={handleDelete} disabled={busy}>
                      <Trash2 className="mr-1 h-3.5 w-3.5" />
                      {t('common.delete')}
                    </Button>
                  </>
                )}
              </div>
            </div>
          </div>
        </div>
      )}

      <Dialog
        open={renameTarget !== null}
        onClose={() => setRenameTarget(null)}
        className="max-w-sm"
      >
        <DialogHeader onClose={() => setRenameTarget(null)} closeLabel={t('common.close')}>
          <DialogTitle>{t('dialogs.skinLibrary.rename')}</DialogTitle>
        </DialogHeader>
        <div className="space-y-3 px-6 py-4">
          <Input
            value={renameName}
            onChange={(e) => setRenameName(e.target.value)}
            placeholder={t('dialogs.skinLibrary.namePlaceholder')}
          />
          <div className="inline-flex rounded-md border border-input p-0.5">
            {(['classic', 'slim'] as const).map((model) => (
              <button
                key={model}
                onClick={() => setRenameModel(model)}
                className={cn(
                  'rounded px-2.5 py-1 text-xs transition-colors',
                  renameModel === model
                    ? 'bg-primary/10 text-primary'
                    : 'text-muted-foreground hover:text-foreground',
                )}
              >
                {t(model === 'classic' ? 'accountDetail.classicArm' : 'accountDetail.slimArm')}
              </button>
            ))}
          </div>
          <div className="flex justify-end gap-2">
            <Button variant="outline" size="sm" onClick={() => setRenameTarget(null)}>
              {t('common.cancel')}
            </Button>
            <Button size="sm" onClick={handleRenameSave} disabled={busy}>
              {t('common.save')}
            </Button>
          </div>
        </div>
      </Dialog>
    </Dialog>
  )
}

function asSource(value: string): CatalogSource {
  if (value === 'mineskin' || value === 'littleskin' || value === 'mczwlt') return value
  return 'skinmc'
}

/** 只有 LittleSkin / 红石中继站 支持关键词搜索。 */
function supportsKeyword(source: CatalogSource): boolean {
  return source === 'littleskin' || source === 'mczwlt'
}

/** MineSkin / 红石中继站 没有排序参数；LittleSkin 只有最新与热门。 */
function supportsSort(source: CatalogSource, sort: string): boolean {
  if (source === 'skinmc') return true
  if (source === 'littleskin') return sort === 'latest' || sort === 'popular'
  return false
}

function SkinCard({
  name,
  model,
  textureUrl,
  selected,
  onClick,
  dataKey,
}: {
  name: string
  model: string
  textureUrl: string
  selected: boolean
  onClick: () => void
  /** useAnimatedList 靠它做差分：必须与 React key 同值。 */
  dataKey: string
}) {
  // 列表用离屏 3D 渲染的缩略图。渲染串行排队，未完成前用 shimmer 占位；
  // 原始纹理不再直接顶上去，避免「先看到平铺贴图，几秒后变成 3D 模型」。
  const thumbnail = useSkinThumbnail(textureUrl, model)
  return (
    <button
      data-key={dataKey}
      onClick={onClick}
      className={cn(
        // anim-row 而不是 anim-lift：hover 的 transform 过渡会和 useAnimatedList 的
        // FLIP transform 补间互相覆盖，进场/让位时卡片会发飘。
        'group anim-row relative flex flex-col overflow-hidden rounded-xl border bg-muted/40',
        selected
          ? 'border-primary ring-2 ring-primary/40'
          : 'border-input hover:border-primary/50 hover:shadow-md hover:shadow-primary/10',
      )}
    >
      <div className="relative aspect-[4/7]">
        {thumbnail ? (
          <img
            src={thumbnail}
            alt={name}
            loading="lazy"
            className="animate-in fade-in absolute inset-0 h-full w-full object-contain p-1"
          />
        ) : (
          <Skeleton className="absolute inset-1 rounded-lg" />
        )}
      </div>
      <span className="truncate px-1.5 pb-1.5 text-[11px]" title={name}>
        {name}
      </span>
    </button>
  )
}

/**
 * 骨架复刻 SkinCard 结构（4:7 图片区 + 名称行 + 同一套边框/圆角），
 * 尺寸与真实卡片一致，加载完成时不跳高度。
 */
function GridSkeleton() {
  return (
    <div className="grid grid-cols-3 gap-3" data-skin-skeleton>
      {Array.from({ length: 9 }, (_, index) => (
        <div key={index} className="overflow-hidden rounded-xl border border-input bg-muted/40">
          <div className="relative aspect-[4/7]">
            <Skeleton className="absolute inset-1 rounded-lg" />
          </div>
          <div className="px-1.5 pb-1.5">
            <Skeleton className="h-4 w-2/3" />
          </div>
        </div>
      ))}
    </div>
  )
}

function EmptyState({ icon, text }: { icon: ReactNode; text: string }) {
  return (
    <div className="flex flex-col items-center gap-2 py-10 text-center text-sm text-muted-foreground">
      {icon}
      <span>{text}</span>
    </div>
  )
}

function ErrorBanner({ text }: { text: string }) {
  return (
    <div className="rounded-md bg-destructive/10 px-3 py-2 text-xs text-destructive">{text}</div>
  )
}
