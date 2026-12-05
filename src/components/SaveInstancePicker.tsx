// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 存档同步的实例选择列表。
 *
 * 实例数量可能上百，平铺会让整页失控，因此按固定规则分层，**层级随数据自适应**：
 *
 * | 情况 | 结构 |
 * |---|---|
 * | 只有 1 个实例 | 直接是实例行，不加任何父级 |
 * | 同版本同 Loader 的多个实例 | 版本作父级，实例直接做子级（不再插 Loader 层） |
 * | 同版本有多个 Loader | 版本 → Loader → 实例 |
 *
 * 目的只有一个：不为「只有一条」的情况造父级（父级与子级同名是纯冗余），
 * 也不为「同 Loader 多条」多插一层。父级行的计数与勾选覆盖其全部后代。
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

/** Loader 归一化：后端存的是小写标识，空值代表原版。 */
function loaderLabel(loader: string | null | undefined): string {
  return loader && loader.trim() ? loader.trim() : ''
}

/** 一层的子节点：要么是实例叶子，要么是更下一层。 */
type Node =
  | { kind: 'instance'; id: string; inst: GameInstance }
  | { kind: 'group'; key: string; label: string; badge?: string; children: Node[] }

/** 树节点上的统计（选中数 / 总数），用于父级计数与三态勾选。 */
function tally(node: Node, selected: Set<string>): { on: number; total: number } {
  if (node.kind === 'instance') return { on: selected.has(node.id) ? 1 : 0, total: 1 }
  let on = 0
  let total = 0
  for (const child of node.children) {
    const t = tally(child, selected)
    on += t.on
    total += t.total
  }
  return { on, total }
}

function leafIds(node: Node, out: string[] = []): string[] {
  if (node.kind === 'instance') out.push(node.id)
  else for (const c of node.children) leafIds(c, out)
  return out
}

/** 按「版本 → Loader（必要时）→ 实例」构树。 */
function buildTree(instances: GameInstance[]): Node[] {
  // 版本 → Loader → 实例
  const byVersion = new Map<string, Map<string, GameInstance[]>>()
  for (const inst of instances) {
    const version = inst.gameVersion || '—'
    const loader = loaderLabel(inst.loader)
    const loaders = byVersion.get(version) ?? new Map<string, GameInstance[]>()
    const list = loaders.get(loader) ?? []
    list.push(inst)
    loaders.set(loader, list)
    byVersion.set(version, loaders)
  }

  const versionKeys = [...byVersion.keys()].sort((a, b) =>
    b.localeCompare(a, undefined, { numeric: true }),
  )

  const roots: Node[] = []
  for (const version of versionKeys) {
    const loaders = byVersion.get(version)!
    const loaderKeys = [...loaders.keys()].sort((a, b) => a.localeCompare(b))
    const totalInstances = [...loaders.values()].reduce((n, l) => n + l.length, 0)

    const makeInstances = (list: GameInstance[]): Node[] =>
      [...list]
        .sort((a, b) => a.name.localeCompare(b.name))
        .map((inst) => ({ kind: 'instance', id: inst.id, inst }))

    // 该版本下只有 1 个实例 → 不加父级，直接暴露实例行。
    if (totalInstances === 1) {
      roots.push(makeInstances([...loaders.values()][0])[0])
      continue
    }

    // 该版本只有 1 个 Loader → 版本作父级，实例直接做子级（省掉 Loader 层）。
    if (loaderKeys.length === 1) {
      roots.push({
        kind: 'group',
        key: `v:${version}`,
        label: version,
        children: makeInstances(loaders.get(loaderKeys[0])!),
      })
      continue
    }

    // 多 Loader → 版本 → Loader → 实例。
    roots.push({
      kind: 'group',
      key: `v:${version}`,
      label: version,
      children: loaderKeys.map((loader) => ({
        kind: 'group' as const,
        key: `v:${version}|l:${loader}`,
        label: loader || 'vanilla',
        badge: loader ? undefined : 'vanilla',
        children: makeInstances(loaders.get(loader)!),
      })),
    })
  }
  return roots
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
    () => [...new Set(instances.map((i) => i.gameVersion || '—'))].sort(),
    [instances],
  )
  const allLoaders = useMemo(
    () => [...new Set(instances.map((i) => loaderLabel(i.loader)))].sort(),
    [instances],
  )

  const filtering =
    Boolean(search.trim()) || Boolean(versionFilter) || Boolean(loaderFilter) || onlySelected

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase()
    return instances.filter((inst) => {
      // 与 `allVersions` / `buildTree` 同口径：空版本号归一成 `—`，否则下拉里的
      // 空选项筛不到任何实例。
      if (versionFilter && (inst.gameVersion || '—') !== versionFilter) return false
      const loader = loaderLabel(inst.loader)
      if (loaderFilter === '__vanilla' && loader) return false
      if (loaderFilter && loaderFilter !== '__vanilla' && loader !== loaderFilter) return false
      if (onlySelected && !selectedIds.has(inst.id)) return false
      if (q && !inst.name.toLowerCase().includes(q)) return false
      return true
    })
  }, [instances, search, versionFilter, loaderFilter, onlySelected, selectedIds])

  const tree = useMemo(() => buildTree(filtered), [filtered])
  const listRef = useAnimatedList<HTMLDivElement>()

  const visibleIds = useMemo(() => filtered.map((i) => i.id), [filtered])
  const selectedVisible = visibleIds.filter((id) => selectedIds.has(id))
  const allVisibleSelected = visibleIds.length > 0 && selectedVisible.length === visibleIds.length
  const totalSelected = instances.filter((i) => selectedIds.has(i.id)).length

  function toggleCollapse(key: string) {
    setCollapsed((prev) => {
      const next = new Set(prev)
      if (next.has(key)) next.delete(key)
      else next.add(key)
      return next
    })
  }

  /** 搜索命中但被折叠的分组：搜索时自动展开，避免「搜到了却看不见」。 */
  const effectiveCollapsed = filtering ? new Set<string>() : collapsed

  return (
    <div className="flex flex-col">
      {/* 工具栏：单行优先，窄窗口才换行；压在列表上方不随列表滚动 */}
      <div className="flex flex-col gap-1.5 px-4 py-2.5">
        <div className="flex flex-wrap items-center gap-1.5">
          <div className="relative min-w-[9rem] flex-1">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder={t('settings.sync.saves.search')}
              className="h-8 pl-8 pr-7 text-xs"
              aria-label={t('settings.sync.saves.search')}
            />
            {search && (
              <button
                type="button"
                aria-label={t('settings.sync.saves.clearSearch')}
                onClick={() => setSearch('')}
                className="absolute right-1.5 top-1/2 flex h-5 w-5 -translate-y-1/2 items-center justify-center rounded text-muted-foreground hover:bg-accent/60 hover:text-foreground"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
          <Select
            value={versionFilter}
            onChange={setVersionFilter}
            placeholder={t('settings.sync.saves.allVersions')}
            className="w-[7.5rem] shrink-0"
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
            className="w-[7.5rem] shrink-0"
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

        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted-foreground">
            <Checkbox
              checked={onlySelected}
              onCheckedChange={(c) => setOnlySelected(c === true)}
              className="h-3.5 w-3.5"
            />
            {t('settings.sync.saves.onlySelected')}
          </label>

          <span className="text-xs tabular-nums text-muted-foreground">
            {t('settings.sync.saves.selectedCount', {
              selected: totalSelected,
              total: instances.length,
            })}
          </span>

          <div className="ml-auto flex items-center gap-1">
            <Button
              size="sm"
              variant="ghost"
              className="h-6 px-1.5 text-[11px]"
              onClick={() => onToggleMany(visibleIds, true)}
              disabled={allVisibleSelected || visibleIds.length === 0}
            >
              {t('settings.sync.saves.selectAll')}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              className="h-6 px-1.5 text-[11px]"
              disabled={selectedVisible.length === 0}
              onClick={() => onToggleMany(visibleIds, false)}
            >
              {t('settings.sync.saves.selectNone')}
            </Button>
          </div>
        </div>

        {filtering && (
          <p className="text-[11px] text-muted-foreground/75">
            {t('settings.sync.saves.scopeHint', { count: visibleIds.length })}
          </p>
        )}
      </div>

      {instances.length === 0 ? (
        <p className="border-t border-border/40 px-4 py-4 text-xs text-muted-foreground">
          {t('settings.sync.saves.noInstances')}
        </p>
      ) : filtered.length === 0 ? (
        <p className="border-t border-border/40 px-4 py-4 text-xs text-muted-foreground">
          {t('settings.sync.saves.noMatch')}
        </p>
      ) : (
        <div ref={listRef} className="max-h-[24rem] overflow-y-auto border-t border-border/40 py-1">
          {tree.map((node) => (
            <TreeNode
              key={node.kind === 'group' ? node.key : `i:${node.id}`}
              node={node}
              depth={0}
              selectedIds={selectedIds}
              collapsed={effectiveCollapsed}
              onToggleCollapse={toggleCollapse}
              onToggle={onToggle}
              onToggleMany={onToggleMany}
            />
          ))}
        </div>
      )}

      {/* 过滤后某些已选实例被隐藏时，提示一次，避免「勾了却看不见」的困惑 */}
      {filtering && totalSelected > selectedVisible.length && (
        <p className="border-t border-border/40 px-4 py-1.5 text-[11px] text-muted-foreground/75">
          {t('settings.sync.saves.hiddenSelected', {
            count: totalSelected - selectedVisible.length,
          })}
        </p>
      )}
    </div>
  )
}

/** 一层节点：分组行可折叠，实例行可直接勾选。 */
function TreeNode({
  node,
  depth,
  selectedIds,
  collapsed,
  onToggleCollapse,
  onToggle,
  onToggleMany,
}: {
  node: Node
  depth: number
  selectedIds: Set<string>
  collapsed: Set<string>
  onToggleCollapse: (key: string) => void
  onToggle: (instanceId: string, include: boolean) => void
  onToggleMany: (instanceIds: string[], include: boolean) => void
}) {
  const { t } = useI18n()

  if (node.kind === 'instance') {
    const inst = node.inst
    const checked = selectedIds.has(inst.id)
    return (
      <div
        // 实例行：左侧缩进按层级，hover/选中用背景区分，不用额外描边。
        // 顶层实例（没有父级包裹）与分组行的勾选框左缘对齐。
        className={`group/row flex items-center gap-2.5 py-1 pr-4 anim-row hover:bg-accent/40 ${
          checked ? 'bg-primary/[0.06]' : ''
        }`}
        style={{ paddingLeft: `${0.75 + depth * 1.05}rem` }}
      >
        <Checkbox
          id={`sync-inst-${inst.id}`}
          checked={checked}
          onCheckedChange={(c) => onToggle(inst.id, c === true)}
          className="h-3.5 w-3.5 shrink-0"
        />
        <label
          htmlFor={`sync-inst-${inst.id}`}
          className="min-w-0 flex-1 cursor-pointer truncate text-xs"
          title={inst.name}
        >
          {inst.name}
        </label>
        {inst.loaderVersion && (
          <span className="shrink-0 font-mono text-[10px] tabular-nums text-muted-foreground/70">
            {inst.loaderVersion}
          </span>
        )}
        {inst.isHidden && (
          <span className="shrink-0 rounded bg-muted/60 px-1.5 py-0.5 text-[10px] text-muted-foreground">
            {t('settings.sync.saves.hidden')}
          </span>
        )}
      </div>
    )
  }

  // 分组行
  const expanded = !collapsed.has(node.key)
  return (
    <GroupRow
      node={node}
      depth={depth}
      selectedIds={selectedIds}
      expanded={expanded}
      collapsed={collapsed}
      onToggleCollapse={onToggleCollapse}
      onToggle={onToggle}
      onToggleMany={onToggleMany}
    />
  )
}

function GroupRow({
  node,
  depth,
  selectedIds,
  expanded,
  collapsed,
  onToggleCollapse,
  onToggle,
  onToggleMany,
}: {
  node: Extract<Node, { kind: 'group' }>
  depth: number
  selectedIds: Set<string>
  expanded: boolean
  collapsed: Set<string>
  onToggleCollapse: (key: string) => void
  onToggle: (instanceId: string, include: boolean) => void
  onToggleMany: (instanceIds: string[], include: boolean) => void
}) {
  const { t } = useI18n()
  const expandRef = useExpandAnimation(expanded)
  const { on, total } = tally(node, selectedIds)
  const allSelected = total > 0 && on === total
  const someSelected = on > 0 && on < total

  return (
    <div>
      <div
        className="flex items-center gap-1.5 py-1 pr-4 anim-row hover:bg-accent/30"
        style={{ paddingLeft: `${0.75 + depth * 1.05}rem` }}
      >
        <button
          type="button"
          onClick={() => onToggleCollapse(node.key)}
          aria-expanded={expanded}
          className="flex min-w-0 flex-1 items-center gap-1.5 rounded text-left focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
        >
          <ChevronRight
            className={`h-3.5 w-3.5 shrink-0 text-muted-foreground/80 transition-transform duration-150 ${
              expanded ? 'rotate-90' : ''
            }`}
          />
          <span
            className={`shrink-0 truncate ${
              depth === 0
                ? 'text-xs font-medium text-foreground/90'
                : 'text-[11px] font-medium text-foreground/70'
            } tabular-nums`}
            title={node.label}
          >
            {node.label}
          </span>
          {node.badge && (
            <span className="shrink-0 rounded bg-muted/50 px-1 py-px text-[10px] text-muted-foreground">
              {node.badge}
            </span>
          )}
          <span className="shrink-0 text-[10px] tabular-nums text-muted-foreground/70">
            {on}/{total}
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
            onClick={() => onToggleMany(leafIds(node), !allSelected)}
            aria-label={t('settings.sync.saves.groupToggle')}
            aria-pressed={allSelected}
            className="flex h-5 w-5 shrink-0 items-center justify-center rounded hover:bg-accent/60"
          >
            <span className="pointer-events-none">
              <Checkbox
                checked={allSelected ? true : someSelected ? 'indeterminate' : false}
                tabIndex={-1}
                className="h-3.5 w-3.5"
                aria-hidden
              />
            </span>
          </button>
        </Tooltip>
      </div>

      <div ref={expandRef}>
        {node.children.map((child) => (
          <TreeNode
            key={child.kind === 'group' ? child.key : `i:${child.id}`}
            node={child}
            depth={depth + 1}
            selectedIds={selectedIds}
            collapsed={collapsed}
            onToggleCollapse={onToggleCollapse}
            onToggle={onToggle}
            onToggleMany={onToggleMany}
          />
        ))}
      </div>
    </div>
  )
}
