// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { GridLayout, useContainerWidth, noCompactor } from 'react-grid-layout'
import type { Layout } from 'react-grid-layout'
import { Eye, Pencil, Plus, RotateCcw, X } from 'lucide-react'
import 'react-grid-layout/css/styles.css'
import { cn } from '../../lib/utils.ts'
import { Button, Tooltip } from '../../components/ui'
import { useDashboard, DEFAULT_WIDGETS, WidgetSizeProvider } from './context.tsx'
import type { WidgetId } from './context.tsx'
import { useI18n } from '../../i18n/index.tsx'
import { useCustomWidgetStore } from './custom/store.ts'
import { WidgetEditorDialog } from './custom/WidgetEditorDialog.tsx'

const COLS = 4
const ROW_HEIGHT = 72
/** 拖动位移超过该值（px）的 mouseup 不视为 click（与 RGL 3px drag threshold 配合） */
const DRAG_CLICK_SLOP = 4

export interface WidgetEntry {
  id: WidgetId
  label: string
  /** label 是用户起的名字而不是 i18n key（自定义组件）。 */
  literal?: boolean
  node: React.ReactNode
}

export function WidgetGrid({ widgets }: { widgets: WidgetEntry[] }) {
  const { t } = useI18n()
  const { layout, setLayout, editing, setEditing, hiddenWidgets, hideWidget, restoreWidget, resetLayout } = useDashboard()
  const customDefs = useCustomWidgetStore((s) => s.defs)
  const [addPanelOpen, setAddPanelOpen] = useState(false)
  const [editor, setEditor] = useState<{ open: boolean; id: string | null }>({ open: false, id: null })
  const dragStartRef = useRef<{ x: number; y: number; consumed: boolean } | null>(null)
  const { containerRef, width, mounted } = useContainerWidth()
  const [areaH, setAreaH] = useState(0)
  const areaRef = useRef<HTMLDivElement>(null)

  const labelOf = (entry: WidgetEntry) => (entry.literal ? entry.label : t(entry.label))

  useLayoutEffect(() => {
    const el = areaRef.current
    if (!el) return
    const measure = () => setAreaH(el.clientHeight)
    const ro = new ResizeObserver(measure)
    ro.observe(el)
    measure()
    // 初始布局/动画/字体加载可能改变容器高度，延迟重测兜底
    const t1 = setTimeout(measure, 300)
    const t2 = setTimeout(measure, 1200)
    window.addEventListener('resize', measure)
    return () => {
      ro.disconnect()
      clearTimeout(t1)
      clearTimeout(t2)
      window.removeEventListener('resize', measure)
    }
  }, [])

  const widgetMap = useMemo(() => new Map(widgets.map(w => [w.id, w])), [widgets])

  const gridLayout: Layout = useMemo(
    () => layout
      .filter(it => !it.hidden && widgetMap.has(it.i as WidgetId))
      .map(it => {
        const def = DEFAULT_WIDGETS.find(d => d.id === it.i)
        return {
          i: it.i, x: it.x, y: it.y, w: it.w, h: it.h,
          minW: def?.minW, minH: def?.minH, maxW: def?.maxW, maxH: def?.maxH,
        }
      }),
    [layout, widgetMap]
  )

  const onLayoutChange = (newLayout: Layout) => {
    if (!editing) return
    setLayout(layout.map(it => {
      const upd = newLayout.find(nl => nl.i === it.i)
      return upd ? { ...it, x: upd.x, y: upd.y, w: upd.w, h: upd.h } : it
    }))
  }

  const hiddenEntries = widgets.filter(w => hiddenWidgets.includes(w.id))

  // 行高动态填满可视区：rows 取布局最低边界，clamp 64~84px。
  // 下限按视口分级：短屏（<560px 高）4 行即可一屏放完，桌面保留 8 行细粒度画布 (issue #552)。
  // 短屏卡片整体再缩到 75%（44~63px）；画布会矮于可视区、底部留空，这是预期。
  const compact = typeof window !== 'undefined' && window.matchMedia('(max-height:560px)').matches
  const rows = Math.max(compact ? 4 : 8, ...gridLayout.map(it => it.y + it.h))
  const baseRowHeight = areaH > 0 ? Math.min(84, Math.max(64, Math.floor((areaH - (rows + 1) * 12) / rows))) : ROW_HEIGHT
  const rowHeight = compact ? Math.min(63, Math.max(44, Math.floor(baseRowHeight * 0.75))) : baseRowHeight

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {editing && (
        <div className="glass-surface mb-4 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/30 bg-card/70 px-4 py-2.5 backdrop-blur-md">
          <div className="flex items-center gap-2 text-sm text-muted-foreground">
            <Pencil className="h-3.5 w-3.5" />
            {t('dashboard.editMode')}
          </div>
          <div className="flex flex-wrap items-center gap-1">
            {hiddenEntries.map(w => (
              <Tooltip key={w.id} content={labelOf(w)}>
                <button
                  onClick={() => restoreWidget(w.id)}
                  className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
                >
                  <Eye className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
            ))}
            <Tooltip content={t('dashboard.addWidget')}>
              <Button variant="ghost" size="sm" onClick={() => setAddPanelOpen(v => !v)} className="h-7 w-7 p-0">
                <Plus className="h-3.5 w-3.5" />
              </Button>
            </Tooltip>
            <Tooltip content={t('dashboard.resetLayout')}>
              <Button variant="ghost" size="sm" onClick={() => { resetLayout(); setAddPanelOpen(false) }} className="h-7 w-7 p-0">
                <RotateCcw className="h-3.5 w-3.5" />
              </Button>
            </Tooltip>
            <Button size="sm" onClick={() => { setEditing(false); setAddPanelOpen(false) }} className="ml-1">
              {t('dashboard.done')}
            </Button>
          </div>
        </div>
      )}

      {addPanelOpen && editing && (
        <div className="glass-surface mb-4 rounded-xl border border-border/30 bg-card/70 p-4 backdrop-blur-md">
          <p className="mb-2 text-[10px] font-semibold uppercase tracking-widest text-muted-foreground/60">{t('dashboard.addWidget')}</p>
          <div className="flex flex-wrap gap-2">
            {hiddenEntries.length > 0 ? hiddenEntries.map(w => (
              <button
                key={w.id}
                onClick={() => restoreWidget(w.id)}
                className="rounded-lg border border-border/40 px-3 py-1.5 text-xs hover:bg-accent"
              >
                <Plus className="mr-1 inline h-3 w-3" />
                {labelOf(w)}
              </button>
            )) : (
              <p className="text-xs text-muted-foreground/60">{t('dashboard.allWidgetsVisible')}</p>
            )}
          </div>

          <div className="mt-4 border-t border-border/30 pt-3">
            <div className="mb-2 flex items-center justify-between gap-2">
              <p className="text-[10px] font-semibold uppercase tracking-widest text-muted-foreground/60">
                {t('dashboard.custom.section')}
              </p>
              <Button size="sm" variant="outline" onClick={() => setEditor({ open: true, id: null })}>
                <Plus className="mr-1 h-3 w-3" />
                {t('dashboard.custom.add')}
              </Button>
            </div>
            {customDefs.length === 0 ? (
              <p className="text-xs text-muted-foreground/60">{t('dashboard.custom.empty')}</p>
            ) : (
              <div className="flex flex-wrap gap-2">
                {customDefs.map(def => (
                  <button
                    key={def.id}
                    onClick={() => setEditor({ open: true, id: def.id })}
                    className="rounded-lg border border-border/40 px-3 py-1.5 text-xs hover:bg-accent"
                  >
                    {def.name}
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>
      )}

      <div ref={areaRef} className="flex min-h-0 flex-1 flex-col">
        <div ref={containerRef}>
          {mounted && (
            <GridLayout
              className={cn('dashboard-grid', editing && 'dashboard-editing')}
              width={width}
              layout={gridLayout}
              gridConfig={{ cols: COLS, rowHeight: rowHeight, margin: [12, 12] }}
              dragConfig={{ enabled: editing, cancel: '.no-drag' }}
              resizeConfig={{ enabled: editing, handles: ['se', 'e', 's'] }}
              compactor={noCompactor}
              onLayoutChange={onLayoutChange}
            >
            {gridLayout.map(it => {
              const w = widgetMap.get(it.i as WidgetId)
              if (!w) return null
              return (
                <div
                  key={it.i}
                  className="group relative h-full"
                  onMouseDownCapture={e => { dragStartRef.current = { x: e.clientX, y: e.clientY, consumed: false } }}
                  onClickCapture={e => {
                    const start = dragStartRef.current
                    if (start && !start.consumed) {
                      start.consumed = true
                      if (Math.abs(e.clientX - start.x) > DRAG_CLICK_SLOP || Math.abs(e.clientY - start.y) > DRAG_CLICK_SLOP) {
                        e.stopPropagation()
                        e.preventDefault()
                      }
                    }
                  }}
                >
                  <WidgetSizeProvider size={{ w: it.w, h: it.h }}>
                    {editing && (
                      <button
                        onClick={() => hideWidget(it.i as WidgetId)}
                        className="absolute right-2 top-2 z-20 flex h-6 w-6 items-center justify-center rounded-full bg-destructive/80 text-white opacity-0 transition-opacity group-hover:opacity-100"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    )}
                    {w.node}
                  </WidgetSizeProvider>
                </div>
              )
            })}
            </GridLayout>
          )}
        </div>
      </div>

      <WidgetEditorDialog
        open={editor.open}
        widgetId={editor.id}
        onClose={() => setEditor({ open: false, id: null })}
      />
    </div>
  )
}
