// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 存档同步的实例选择列表。
 *
 * 实例数量可能上百，平铺会让整页失控，因此按 **Minecraft 版本**分组折叠，
 * 组内每个实例压成单行（名称 + Loader）。公共说明只在标题下方出现一次。
 *
 * 批量选择的作用范围刻意**只在当前筛选结果内**：
 * 「全选」= 选中当前筛选出的实例，不是选中全部实例。筛选状态下误点全选
 * 会连带改掉看不见的实例的同步开关，那种错误在提交时完全无感，代价却是
 * 下次同步多传几十个世界。
 */
import { useMemo, useState } from 'react'
import { ChevronRight, Search, X } from 'lucide-react'
import { Button, Checkbox, Input, Select, SelectOption, Tooltip } from './ui'
import { useAnimatedList, useExpandAnimation } from '../hooks/useGsapAnimations.ts'
import { useI18n } from '../i18n/index.tsx'
import type { GameInstance } from '../types/index.ts'

/** 一个版本分组。 */
interface VersionGroup {
  /** 分组键：`gameVersion/loader`。 */
  key: string
  gameVersion: string
  loader: string
  instances: GameInstance[]
}

/** Loader 归一化：后端存的是小写标识，空值代表原版。 */
function loaderLabel(loader: string | null | undefined): string {
  return loader && loader.trim() ? loader.trim() : ''
}

function groupKey(inst: GameInstance): string {
  return `${inst.gameVersion}\u0000${loaderLabel(inst.loader)}`
}

export function SaveInstancePicker({
  instances,
  selectedIds,
  onToggle,
  onToggleMany,
}: {
  instances: GameInstance[]
  selectedIds: Set<string>
  onToggle: (instanceId: string, include: boolean) => void
  /** 批量修改。调用方负责按「可见范围」过滤后的 id 列表。 */
  onToggleMany: (instanceIds: string[], include: boolean) => void
}) {
  const { t } = useI18n()
  const [search, setSearch] = useState('')
  const [versionFilter, setVersionFilter] = useState('')
  const [loaderFilter, setLoaderFilter] = useState('')
  const [onlySelected, setOnlySelected] = useState(false)
  const [collapsed, setCollapsed] = useState<Set<string>>(() => new Set())

  const allVersions = useMemo(
    () => [...new Set(instances.map((i) => i.gameVersion))].sort(),
    [instances],
  )
  const allLoaders = useMemo(
    () => [...new Set(instances.map((i) => loaderLabel(i.loader)))].sort(),
    [instances],
  )

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase()
    return instances.filter((inst) => {
      if (versionFilter && inst.gameVersion !== versionFilter) return false
      if (loaderFilter === '__vanilla' && loaderLabel(inst.loader)) return false
      if (loaderFilter && loaderFilter !== '__vanilla' && loaderLabel(inst.loader) !== loaderFilter)
        return false
      if (onlySelected && !selectedIds.has(inst.id)) return false
      if (q && !inst.name.toLowerCase().includes(q)) return false
      return true
    })
  }, [instances, search, versionFilter, loaderFilter, onlySelected, selectedIds])

  const groups = useMemo<VersionGroup[]>(() => {
    const map = new Map<string, VersionGroup>()
    for (const inst of filtered) {
      const key = groupKey(inst)
      const existing = map.get(key)
      if (existing) {
        existing.instances.push(inst)
      } else {
        map.set(key, {
          key,
          gameVersion: inst.gameVersion,
          loader: loaderLabel(inst.loader),
          instances: [inst],
        })
      }
    }
    const list = [...map.values()]
    for (const g of list) g.instances.sort((a, b) => a.name.localeCompare(b.name))
    // 版本倒序（新的在上），同版本内未装 Loader 的排前面。
    list.sort((a, b) => {
      const v = b.gameVersion.localeCompare(a.gameVersion, undefined, { numeric: true })
      if (v !== 0) return v
      return a.loader.localeCompare(b.loader)
    })
    return list
  }, [filtered])

  const listRef = useAnimatedList<HTMLDivElement>()

  const visibleIds = useMemo(() => filtered.map((i) => i.id), [filtered])
  const selectedVisible = visibleIds.filter((id) => selectedIds.has(id))
  const allVisibleSelected = visibleIds.length > 0 && selectedVisible.length === visibleIds.length
  const totalSelected = instances.filter((i) => selectedIds.has(i.id)).length

  /** 是否存在影响作用范围的筛选条件（用于提示「只作用于筛选结果」）。 */
  const scopeNarrowed =
    Boolean(search.trim()) || Boolean(versionFilter) || Boolean(loaderFilter) || onlySelected

  function toggleGroup(key: string) {
    setCollapsed((prev) => {
      const next = new Set(prev)
      if (next.has(key)) next.delete(key)
      else next.add(key)
      return next
    })
  }

  return (
    <div className="flex flex-col">
      <p className="px-4 pb-3 text-xs text-muted-foreground">{t('settings.sync.saves.desc')}</p>

      {/* 筛选与批量操作：与列表同宽，滚动时保持在列表上方 */}
      <div className="flex flex-col gap-2 border-b border-border/50 px-4 pb-3">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative min-w-[10rem] flex-1">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder={t('settings.sync.saves.search')}
              className="h-8 pl-8 text-xs"
            />
            {search && (
              <button
                type="button"
                aria-label={t('settings.sync.saves.clearSearch')}
                onClick={() => setSearch('')}
                className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-muted-foreground hover:text-foreground"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
          <Select
            value={versionFilter}
            onChange={setVersionFilter}
            placeholder={t('settings.sync.saves.allVersions')}
            className="w-32"
          >
            <SelectOption value="">{t('settings.sync.saves.allVersions')}</SelectOption>
            {allVersions.map((v) => (
              <SelectOption key={v} value={v}>
                {v}
              </SelectOption>
            ))}
          </Select>
          <Select
            value={loaderFilter}
            onChange={setLoaderFilter}
            placeholder={t('settings.sync.saves.allLoaders')}
            className="w-32"
          >
            <SelectOption value="">{t('settings.sync.saves.allLoaders')}</SelectOption>
            {allLoaders.some((l) => l === '') && (
              <SelectOption value="__vanilla">{t('settings.sync.saves.vanilla')}</SelectOption>
            )}
            {allLoaders
              .filter((l) => l)
              .map((l) => (
                <SelectOption key={l} value={l}>
                  {l}
                </SelectOption>
              ))}
          </Select>
        </div>

        <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
          <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted-foreground">
            <Checkbox
              checked={onlySelected}
              onCheckedChange={(c) => setOnlySelected(c === true)}
              className="h-3.5 w-3.5"
            />
            {t('settings.sync.saves.onlySelected')}
          </label>

          <span className="text-xs text-muted-foreground">
            {t('settings.sync.saves.selectedCount', {
              selected: totalSelected,
              total: instances.length,
            })}
          </span>

          <div className="ml-auto flex items-center gap-1.5">
            <Button
              size="sm"
              variant="ghost"
              className="h-7 px-2 text-xs"
              disabled={allVisibleSelected || visibleIds.length === 0}
              onClick={() => onToggleMany(visibleIds, true)}
            >
              {t('settings.sync.saves.selectAll')}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              className="h-7 px-2 text-xs"
              disabled={selectedVisible.length === 0}
              onClick={() => onToggleMany(visibleIds, false)}
            >
              {t('settings.sync.saves.selectNone')}
            </Button>
          </div>
        </div>

        {scopeNarrowed && (
          <p className="text-[11px] text-muted-foreground/80">
            {t('settings.sync.saves.scopeHint', { count: visibleIds.length })}
          </p>
        )}
      </div>

      {instances.length === 0 ? (
        <p className="px-4 py-4 text-xs text-muted-foreground">
          {t('settings.sync.saves.noInstances')}
        </p>
      ) : filtered.length === 0 ? (
        <p className="px-4 py-4 text-xs text-muted-foreground">
          {t('settings.sync.saves.noMatch')}
        </p>
      ) : (
        <div ref={listRef} className="max-h-[26rem] overflow-y-auto">
          {groups.map((group) => (
            <VersionGroupBlock
              key={group.key}
              group={group}
              selectedIds={selectedIds}
              expanded={!collapsed.has(group.key)}
              onToggleExpand={() => toggleGroup(group.key)}
              onToggle={onToggle}
              onToggleMany={onToggleMany}
            />
          ))}
        </div>
      )}
    </div>
  )
}

function VersionGroupBlock({
  group,
  selectedIds,
  expanded,
  onToggleExpand,
  onToggle,
  onToggleMany,
}: {
  group: VersionGroup
  selectedIds: Set<string>
  expanded: boolean
  onToggleExpand: () => void
  onToggle: (instanceId: string, include: boolean) => void
  onToggleMany: (instanceIds: string[], include: boolean) => void
}) {
  const { t } = useI18n()
  const expandRef = useExpandAnimation(expanded)

  const ids = group.instances.map((i) => i.id)
  const selectedCount = ids.filter((id) => selectedIds.has(id)).length
  const allSelected = selectedCount === ids.length && ids.length > 0

  return (
    <div className="border-b border-border/40 last:border-b-0">
      <div className="flex items-center gap-2 bg-muted/20 px-4 py-1.5">
        <button
          type="button"
          onClick={onToggleExpand}
          aria-expanded={expanded}
          className="flex min-w-0 flex-1 items-center gap-2 text-left anim-row rounded px-1 py-1 hover:bg-accent/40"
        >
          <ChevronRight
            className="h-3.5 w-3.5 shrink-0 text-muted-foreground transition-transform duration-150"
            style={{ transform: expanded ? 'rotate(90deg)' : 'none' }}
          />
          <span className="shrink-0 text-xs font-medium tabular-nums">{group.gameVersion}</span>
          {group.loader && (
            <span className="shrink-0 rounded bg-accent/60 px-1.5 py-0.5 text-[10px] text-muted-foreground">
              {group.loader}
            </span>
          )}
          <span className="shrink-0 text-[11px] tabular-nums text-muted-foreground">
            {t('settings.sync.saves.groupCount', {
              selected: selectedCount,
              total: ids.length,
            })}
          </span>
        </button>
        <Tooltip
          content={
            allSelected
              ? t('settings.sync.saves.deselectGroup')
              : t('settings.sync.saves.selectGroup')
          }
        >
          <button
            type="button"
            onClick={() => onToggleMany(ids, !allSelected)}
            aria-label={t('settings.sync.saves.groupToggle')}
            aria-pressed={allSelected}
            className="mr-1 flex h-5 w-5 shrink-0 items-center justify-center rounded hover:bg-accent/50"
          >
            <Checkbox
              checked={allSelected}
              tabIndex={-1}
              className="pointer-events-none h-3.5 w-3.5"
              aria-hidden
            />
          </button>
        </Tooltip>
      </div>

      <div ref={expandRef}>
        {group.instances.map((inst) => (
          <label
            key={inst.id}
            className="flex cursor-pointer items-center gap-3 px-4 py-1.5 pl-8 anim-row hover:bg-accent/30"
          >
            <Checkbox
              checked={selectedIds.has(inst.id)}
              onCheckedChange={(c) => onToggle(inst.id, c === true)}
              className="h-3.5 w-3.5 shrink-0"
            />
            <span className="min-w-0 flex-1 truncate text-xs" title={inst.name}>
              {inst.name}
            </span>
            {inst.loaderVersion && (
              <span className="shrink-0 font-mono text-[10px] text-muted-foreground/70">
                {inst.loaderVersion}
              </span>
            )}
            {inst.isHidden && (
              <span className="shrink-0 rounded bg-muted/60 px-1.5 py-0.5 text-[10px] text-muted-foreground">
                {t('settings.sync.saves.hidden')}
              </span>
            )}
          </label>
        ))}
      </div>
    </div>
  )
}
