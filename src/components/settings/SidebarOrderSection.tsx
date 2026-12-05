// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useRef, useState } from 'react'
import { ChevronDown, ChevronUp, GripVertical, Menu } from 'lucide-react'
import { Button, Tooltip } from '../ui'
import { useI18n } from '../../i18n/index.tsx'
import { cn } from '../../lib/utils.ts'
import { useAnimatedList } from '../../hooks/useGsapAnimations.ts'
import { mergeVisibleOrder, moveToIndex, pluginEntryIds, sortByStoredOrder } from '../../lib/sidebar-order.ts'
import { useSlotContent } from '../../plugins/slots.tsx'
import { useSidebarOrderStore } from '../../stores/sidebarOrderStore.ts'
import { NAV_LINKS } from '../Sidebar.tsx'
import { SettingSection } from './SettingRow.tsx'

export function SidebarOrderSection() {
  const { t } = useI18n()
  const order = useSidebarOrderStore((s) => s.order)
  const setOrder = useSidebarOrderStore((s) => s.setOrder)
  const reset = useSidebarOrderStore((s) => s.reset)
  const pluginRegistrations = useSlotContent('sidebar:bottom')
  const [draggingId, setDraggingId] = useState<string | null>(null)
  const [saveError, setSaveError] = useState(false)
  // duration 0：首屏淡入交给 SettingSection，避免父子两层 opacity 叠加。
  const listRef = useAnimatedList<HTMLUListElement>([], { duration: 0 })
  const draggingIdRef = useRef<string | null>(null)

  const pluginIds = pluginEntryIds(pluginRegistrations)
  const entries = sortByStoredOrder(
    [
      ...NAV_LINKS.map((link) => ({ id: link.key, label: t(`layout.sidebar.${link.key}`) })),
      ...pluginRegistrations.map((registration, index) => ({
        id: pluginIds[index],
        label: registration.label || registration.pluginId,
      })),
    ],
    order,
  )

  const persist = (nextVisible: string[]) => {
    const visibleIds = entries.map((entry) => entry.id)
    // order 为空时以当前可见顺序为基线；未渲染的 ID 由 mergeVisibleOrder 保留槽位。
    const saved = order.length > 0 ? order : visibleIds
    const next = mergeVisibleOrder(saved, visibleIds, nextVisible)
    if (next.join('\n') !== saved.join('\n')) setSaveError(!setOrder(next))
  }

  const handleReset = () => setSaveError(!reset())

  const moveBy = (movingId: string, index: number, delta: number) => {
    const current = entries.map((entry) => entry.id)
    persist(moveToIndex(current, movingId, index + delta))
  }

  // 用指针事件而不是 HTML5 拖放：WebView2 下原生 dragstart 不触发。
  const beginDrag = (e: React.PointerEvent<HTMLElement>, id: string) => {
    e.preventDefault()
    e.currentTarget.setPointerCapture(e.pointerId)
    draggingIdRef.current = id
    setDraggingId(id)
  }

  const handlePointerMove = (e: React.PointerEvent<HTMLUListElement>) => {
    const movingId = draggingIdRef.current
    if (!movingId) return
    const rows = Array.from(listRef.current?.querySelectorAll<HTMLElement>('[data-sidebar-order-id]') ?? [])
    const currentIds = rows.map((row) => row.dataset.sidebarOrderId ?? '')
    const movingIndex = currentIds.indexOf(movingId)
    for (let i = 0; i < rows.length; i++) {
      // 跳过被拖行：换位后它可能滑到指针下方，继续处理会自己多走一格。
      if (i === movingIndex) continue
      const rect = rows[i].getBoundingClientRect()
      if (e.clientY < rect.top || e.clientY > rect.bottom) continue
      let insertAt = i
      if (movingIndex >= 0 && movingIndex < insertAt) insertAt -= 1
      if (e.clientY > rect.top + rect.height / 2) insertAt += 1
      const next = moveToIndex(currentIds, movingId, insertAt)
      if (next.join('\n') !== currentIds.join('\n')) persist(next)
      break
    }
  }

  const endDrag = () => {
    draggingIdRef.current = null
    setDraggingId(null)
  }

  return (
    <SettingSection
      id="sidebar-order"
      title={t('settings.appearance.sidebarOrder')}
      icon={<Menu className="h-4 w-4" />}
      action={
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={handleReset}
          disabled={order.length === 0}
        >
          {t('settings.appearance.sidebarOrderReset')}
        </Button>
      }
    >
      <div className="px-3 py-3">
        <p className="px-1 pb-2 text-xs text-muted-foreground">
          {t('settings.appearance.sidebarOrderDesc')}
        </p>
        <ul
          ref={listRef}
          className="space-y-0.5"
          onPointerMove={handlePointerMove}
          onPointerUp={endDrag}
          onPointerCancel={endDrag}
        >
          {entries.map((entry, index) => {
            const dragging = draggingId === entry.id
            const moveUpLabel = t('settings.appearance.sidebarOrderMoveUp')
            const moveDownLabel = t('settings.appearance.sidebarOrderMoveDown')
            return (
              <li
                key={entry.id}
                data-key={entry.id}
                data-sidebar-order-id={entry.id}
                className={cn(
                  'flex items-center gap-2 rounded-lg px-2 py-1.5 anim-hover',
                  dragging ? 'z-10 bg-primary/10 shadow-md ring-1 ring-primary/40' : 'hover:bg-accent/50',
                )}
              >
                <span
                  aria-hidden
                  data-sidebar-order-grip
                  className="touch-none cursor-grab text-muted-foreground active:cursor-grabbing"
                  onPointerDown={(e) => beginDrag(e, entry.id)}
                >
                  <GripVertical className="h-4 w-4 shrink-0" />
                </span>
                <span className="min-w-0 flex-1 truncate text-sm">{entry.label}</span>
                <Tooltip content={moveUpLabel}>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    className="h-7 w-7 anim-tap"
                    disabled={index === 0}
                    onClick={() => index > 0 && moveBy(entry.id, index, -1)}
                    aria-label={moveUpLabel}
                  >
                    <ChevronUp className="h-4 w-4" />
                  </Button>
                </Tooltip>
                <Tooltip content={moveDownLabel}>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    className="h-7 w-7 anim-tap"
                    disabled={index === entries.length - 1}
                    onClick={() => index < entries.length - 1 && moveBy(entry.id, index, 1)}
                    aria-label={moveDownLabel}
                  >
                    <ChevronDown className="h-4 w-4" />
                  </Button>
                </Tooltip>
              </li>
            )
          })}
        </ul>
        {saveError && (
          <p role="alert" className="px-1 pt-2 text-xs text-destructive">
            {t('settings.appearance.sidebarOrderSaveFailed')}
          </p>
        )}
      </div>
    </SettingSection>
  )
}
