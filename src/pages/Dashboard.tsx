// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useMemo } from 'react'
import { Pencil } from 'lucide-react'
import { usePluginStore } from '../stores/pluginStore.ts'
import { useSlotContent } from '../plugins/slots.tsx'
import { useMessageBox } from '../components/ui'
import { PageShell } from '../components/PageShell.tsx'
import { MicrosoftReauthDialog } from '../components/MicrosoftReauthDialog.tsx'
import { AccountSelectDialog } from '../components/AccountSelectDialog.tsx'
import { NoAccountDialog } from '../components/NoAccountDialog.tsx'
import { useI18n } from '../i18n/index.tsx'
import { DashboardProvider, useDashboard, DEFAULT_WIDGETS } from './dashboard/context.tsx'
import type { WidgetId, WidgetLayoutItem } from './dashboard/context.tsx'
import { WidgetGrid, type WidgetEntry } from './dashboard/WidgetGrid.tsx'
import { WatermarkWidget, AccountWidget, InstanceWidget, AnnouncementWidget } from './dashboard/widgets.tsx'
import { CustomWidget } from './dashboard/custom/CustomWidget.tsx'
import { AnniversaryCard } from './dashboard/AnniversaryCard.tsx'
import { useCustomWidgetStore } from './dashboard/custom/store.ts'

function DashboardContent() {
  const { t } = useI18n()
  const plugins = usePluginStore(s => s.plugins)
  // 订阅槽位注册表：插件运行时可向 dashboard:widgets 追加入口（addMenuItem），
  // 只依赖 plugins 会漏掉这类更新
  const dashboardWidgets = useSlotContent('dashboard:widgets')
  const customWidgets = useCustomWidgetStore((s) => s.defs)
  const { layout, setLayout, editing, setEditing, showMicrosoftReauth, setShowMicrosoftReauth, defaultAccount, showNoAccount, showSelectAccount, handleAddAccount, handleGoToAccounts, handleCancelNoAccount, handleCancelSelect, handleSelectAccount } = useDashboard()

  const widgets = useMemo<WidgetEntry[]>(() => {
    const staticEntries: WidgetEntry[] = [
      { id: 'watermark', label: t('dashboard.widget.watermark'), node: <WatermarkWidget /> },
      { id: 'account', label: t('dashboard.widget.account'), node: <AccountWidget /> },
      { id: 'instance', label: t('dashboard.widget.instance'), node: <InstanceWidget /> },
      { id: 'announcements', label: t('dashboard.widget.announcements'), node: <AnnouncementWidget /> },
    ]
    const pluginEntries: WidgetEntry[] = dashboardWidgets.map((reg, i) => ({
      id: `plugin:${reg.pluginId}:${i}` as WidgetId,
      label: reg.pluginId,
      node: (
        <div className="glass-surface h-full overflow-hidden rounded-xl border border-border/30 bg-card/70 backdrop-blur-md [&>*]:h-full">
          {reg.render()}
        </div>
      ),
    }))
    const customEntries: WidgetEntry[] = customWidgets.map((def) => ({
      id: `custom:${def.id}` as WidgetId,
      label: def.name,
      literal: true,
      node: <CustomWidget def={def} />,
    }))
    return [...staticEntries, ...customEntries, ...pluginEntries]
  }, [plugins, t, dashboardWidgets, customWidgets])

  useEffect(() => {
    const known = new Set<string>(widgets.map(w => w.id))
    const inLayout = new Set(layout.map(it => it.i))
    const missing = widgets.filter(w => !inLayout.has(w.id))
    // 隐藏项不算 stale：Dashboard 先于插件激活挂载，此时插件槽位尚未注册，
    // 清掉隐藏项会导致插件激活后按 missing 重新追加（用户隐藏的组件每次启动复活）
    // 插件项（plugin:*）也不算 stale：同理，槽位注册晚于本 effect 首跑，
    // 提前清理会把用户摆好的插件组件位置重置（随后按默认位置重新追加，#86）
    const stale = layout.some(it =>
      (typeof it.i === 'string' && it.i.startsWith('custom:') && !known.has(it.i)) ||
      (!it.hidden && (typeof it.i !== 'string' || !it.i.startsWith('plugin:')) && !known.has(it.i))
    )
    if (missing.length === 0 && !stale) return
    // plugin:* 保留：同上，等插件激活后自然对上（卸载插件的残留项不渲染、无 UI 影响）
    const cleaned = layout.filter(it =>
      typeof it.i === 'string' && it.i.startsWith('custom:')
        ? known.has(it.i)
        : known.has(it.i) || it.hidden || (typeof it.i === 'string' && it.i.startsWith('plugin:'))
    )
    // 追加位置只按可渲染条目算：不可见的 plugin:* 残留不参与，避免新组件被挤到空隙下方
    let y = cleaned.filter(it => !it.hidden && known.has(it.i)).reduce((m, it) => Math.max(m, it.y + it.h), 0)
    const appended: WidgetLayoutItem[] = missing.map(w => {
      const def = DEFAULT_WIDGETS.find(d => d.id === w.id)
      const item: WidgetLayoutItem = {
        i: w.id, x: 0, y, w: def?.defaultLayout.w ?? 2, h: def?.defaultLayout.h ?? 1,
      }
      y += item.h
      return item
    })
    setLayout([...cleaned, ...appended])
  }, [widgets, layout, setLayout])

  return (
    <>
      <AnniversaryCard />
      <div className="mb-2 flex justify-end">
        {!editing && (
          <button
            onClick={() => setEditing(true)}
            className="flex h-7 items-center gap-1.5 rounded-md px-2 text-xs text-muted-foreground/50 transition-colors hover:bg-accent hover:text-foreground"
          >
            <Pencil className="h-3.5 w-3.5" />
            {t('dashboard.editLayout')}
          </button>
        )}
      </div>
      <WidgetGrid widgets={widgets} />
      <AccountSelectDialog open={showSelectAccount} onClose={handleCancelSelect} onSelect={handleSelectAccount} />
      <NoAccountDialog open={showNoAccount} onClose={handleCancelNoAccount} onAddAccount={handleAddAccount} onGoToAccounts={handleGoToAccounts} />
      <MicrosoftReauthDialog open={showMicrosoftReauth} onClose={() => setShowMicrosoftReauth(false)} expiredAccountUuid={defaultAccount?.uuid} />
    </>
  )
}

export default function Dashboard() {
  useMessageBox()

  return (
    <PageShell className="relative overflow-y-auto scroll-fade-mask p-8">
      <DashboardProvider>
        <DashboardContent />
      </DashboardProvider>
    </PageShell>
  )
}
