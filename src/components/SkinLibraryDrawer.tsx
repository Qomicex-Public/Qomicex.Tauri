// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from 'react'
import type { ReactNode } from 'react'
import {
  BookmarkPlus,
  ChevronLeft,
  ChevronRight,
  Pencil,
  Search,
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
  Tabs,
  useMessageBox,
} from './ui'
import type { Tab } from './ui'
import { SkinViewer3D } from './SkinViewer3D.tsx'
import { useSkinThumbnail } from '../lib/skin-thumbnail.ts'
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
import type { Account, CatalogSkin, LibrarySkin } from '../types/index.ts'

type TabId = 'library' | 'online' | 'player'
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
  currentModel: string
  onApplied: () => void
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
}: Props) {
  const { t } = useI18n()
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
  const [page, setPage] = useState(1)
  const [catalog, setCatalog] = useState<CatalogSkin[]>([])
  const [catalogNext, setCatalogNext] = useState<string | null>(null)
  const [catalogLoading, setCatalogLoading] = useState(false)
  const [catalogError, setCatalogError] = useState(false)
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

  const [playerQuery, setPlayerQuery] = useState('')
  const [playerLoading, setPlayerLoading] = useState(false)
  const [playerError, setPlayerError] = useState(false)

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
    if (!open || tab !== 'online') return
    if (skipNextCatalogLoad.current) {
      skipNextCatalogLoad.current = false
      return
    }
    catalogQueryVersion.current += 1
    let cancelled = false
    setCatalogLoading(true)
    setCatalogError(false)
    // 切换来源/排序/标签/关键词时清空旧列表，避免上一源的首项残留。
    setCatalog([])
    setCatalogNext(null)
    setPage(1)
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
    if (!account) return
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

  async function handleMore() {
    if (!catalogNext || catalogLoading) return
    const version = catalogQueryVersion.current
    setCatalogLoading(true)
    setCatalogError(false)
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
        setPage(1)
        skipNextCatalogLoad.current = true
        setSource('mineskin')
        return
      }
      setCatalog((prev) => [...prev, ...res.items])
      setCatalogNext(res.next)
      if (source !== 'mineskin') setPage(Number(catalogNext))
    } catch {
      if (version === catalogQueryVersion.current) setCatalogError(true)
    } finally {
      if (version === catalogQueryVersion.current) setCatalogLoading(false)
    }
  }

  async function handlePrevPage() {
    if (source === 'mineskin' || page <= 1 || catalogLoading) return
    const version = catalogQueryVersion.current
    setCatalogLoading(true)
    setCatalogError(false)
    try {
      const target = page - 1
      const res = await getCatalog({
        source,
        sort: source === 'skinmc' || source === 'littleskin' ? sort : undefined,
        tag: source === 'skinmc' ? (tag ?? undefined) : undefined,
        keyword: supportsKeyword(source) ? keyword.trim() || undefined : undefined,
        page: target,
      })
      if (version !== catalogQueryVersion.current) return
      if (res.fallback) {
        setFallback(true)
        setCatalog(res.items)
        setCatalogNext(res.next)
        setPage(1)
        skipNextCatalogLoad.current = true
        setSource('mineskin')
        return
      }
      setCatalog(res.items)
      setCatalogNext(res.next)
      setPage(target)
    } catch {
      if (version === catalogQueryVersion.current) setCatalogError(true)
    } finally {
      if (version === catalogQueryVersion.current) setCatalogLoading(false)
    }
  }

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
  ]

  return (
    <Dialog open={open} onClose={onClose} side="right">
      <DialogHeader onClose={onClose} closeLabel={t('common.close')}>
        <DialogTitle>{t('dialogs.skinLibrary.title')}</DialogTitle>
      </DialogHeader>

      <div className="px-4 pt-3">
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
        {tab === 'library' && (
          <>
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
                disabled={busy || !account}
              >
                <BookmarkPlus className="mr-1 h-3.5 w-3.5" />
                {t('dialogs.skinLibrary.saveCurrent')}
              </Button>
            </div>
            {libraryError && <ErrorBanner text={t('dialogs.skinLibrary.loadFailed')} />}
            {libraryLoading ? (
              <GridSkeleton />
            ) : items.length === 0 ? (
              <EmptyState
                icon={<BookmarkPlus className="h-5 w-5" />}
                text={t('dialogs.skinLibrary.empty')}
              />
            ) : (
              <div className="grid grid-cols-3 gap-3">
                {items.map((item) => (
                  <SkinCard
                    key={item.id}
                    name={item.name}
                    model={item.model}
                    textureUrl={librarySkinTextureUrl(item.id)}
                    selected={selection?.kind === 'library' && selection.id === item.id}
                    onClick={() => selectLibrary(item)}
                  />
                ))}
              </div>
            )}
          </>
        )}

        {tab === 'online' && (
          <>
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

            {catalogLoading && catalog.length === 0 ? (
              <GridSkeleton />
            ) : catalog.length === 0 ? (
              <EmptyState
                icon={<Search className="h-5 w-5" />}
                text={
                  supportsKeyword(source) && keyword
                    ? t('dialogs.skinLibrary.noResults')
                    : t('dialogs.skinLibrary.emptyOnline')
                }
              />
            ) : (
              <div className="grid grid-cols-3 gap-3">
                {catalog.map((item) => (
                  <SkinCard
                    key={`${item.source}:${item.id}`}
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

            <div className="flex items-center justify-center gap-2 pt-1">
              {source !== 'mineskin' && (
                <Button
                  variant="outline"
                  size="sm"
                  onClick={handlePrevPage}
                  disabled={page <= 1 || catalogLoading}
                >
                  <ChevronLeft className="mr-1 h-3.5 w-3.5" />
                  {t('dialogs.skinLibrary.prevPage')}
                </Button>
              )}
              {catalogNext && (
                <Button variant="outline" size="sm" onClick={handleMore} disabled={catalogLoading}>
                  {source === 'mineskin'
                    ? t('dialogs.skinLibrary.loadMore')
                    : t('dialogs.skinLibrary.nextPage')}
                  <ChevronRight className="ml-1 h-3.5 w-3.5" />
                </Button>
              )}
            </div>
          </>
        )}

        {tab === 'player' && (
          <>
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
          </>
        )}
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
}: {
  name: string
  model: string
  textureUrl: string
  selected: boolean
  onClick: () => void
}) {
  // 列表用离屏 3D 渲染的缩略图，原始纹理只在渲染完成前短暂兜底。
  const thumbnail = useSkinThumbnail(textureUrl, model)
  return (
    <button
      onClick={onClick}
      className={cn(
        'group relative flex flex-col overflow-hidden rounded-xl border bg-muted/40 transition-colors',
        selected ? 'border-primary ring-2 ring-primary/40' : 'border-input hover:border-primary/50',
      )}
    >
      <div className="flex aspect-square items-center justify-center p-1">
        {thumbnail ? (
          <img src={thumbnail} alt={name} loading="lazy" className="h-full w-full object-contain" />
        ) : (
          <div className="h-full w-full animate-pulse rounded-lg bg-muted/60" />
        )}
      </div>
      <span className="truncate px-1.5 pb-1.5 text-[11px]" title={name}>
        {name}
      </span>
    </button>
  )
}

function GridSkeleton() {
  return (
    <div className="grid grid-cols-3 gap-3">
      {Array.from({ length: 9 }, (_, index) => (
        <Skeleton key={index} className="aspect-square rounded-xl" />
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
