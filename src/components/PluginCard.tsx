// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import type { PluginInfo } from '../plugins/types.ts'
import { cn } from '../lib/utils.ts'
import { useI18n } from '../i18n/index.tsx'
import { PluginIcon } from './PluginIcon.tsx'
import { resolvePluginAssetUrl } from '../plugins/plugin-loader.tsx'

interface PluginCardProps {
  plugin: PluginInfo
  onToggle: (id: string, active: boolean) => void
  onUninstall: (id: string) => void
  onClick: () => void
  /** 打开详情弹窗的「权限」tab（卡片上的快捷入口） */
  onOpenPermissions?: () => void
  /** 有可升级版本时显示升级按钮 */
  upgradeTo?: string
  upgrading?: boolean
  onUpgrade?: (id: string) => void
  /** 存在升级快照时显示回滚按钮 */
  rollingBack?: boolean
  onRollback?: (id: string) => void
}

export function PluginCard({ plugin, onToggle, onUninstall, onClick, onOpenPermissions, upgradeTo, upgrading, onUpgrade, rollingBack, onRollback }: PluginCardProps) {
  const { t } = useI18n()
  const { manifest, state } = plugin
  const isActive = state === 'active'

  return (
    <div
      className="glass-surface flex cursor-pointer items-center gap-3 rounded-lg border border-border bg-card px-4 py-3"
      onClick={onClick}
    >
      <div
        className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-sm font-semibold text-primary cursor-pointer select-none"
        onClick={onClick}
      >
        <PluginIcon
          icon={resolvePluginAssetUrl(plugin.manifest.id, manifest.contributes?.menuItems?.[0]?.icon ?? manifest.icon ?? '')}
          fallback=""
          className="h-5 w-5 text-sm font-semibold text-primary"
        />
      </div>
      <div className="flex-1 min-w-0 cursor-pointer" onClick={onClick}>
        <div className="font-medium text-sm truncate">{manifest.name}</div>
        <div className="text-xs text-muted-foreground truncate">{manifest.id}@{manifest.version}</div>
      </div>
      {plugin.systemSupported === false && (
        <span className="shrink-0 rounded border border-destructive/30 px-1.5 py-0.5 text-[10px] text-destructive">
          {t('settings.plugins.store.unsupportedSystem')}
        </span>
      )}
      {plugin.hasRollback && onRollback && (
        <button
          type="button"
          disabled={rollingBack}
          onClick={(e) => { e.stopPropagation(); onRollback(manifest.id) }}
          className="shrink-0 rounded-md border border-border px-2 py-1 text-xs text-muted-foreground transition-colors hover:bg-secondary disabled:opacity-60"
        >
          {rollingBack ? t('settings.plugins.store.installing') : t('settings.plugins.store.rollbackBtn')}
        </button>
      )}
      {upgradeTo && onUpgrade && (
        <button
          type="button"
          disabled={upgrading}
          onClick={(e) => { e.stopPropagation(); onUpgrade(manifest.id) }}
          className="shrink-0 rounded-md border border-primary/40 px-2 py-1 text-xs text-primary transition-colors hover:bg-primary/10 disabled:opacity-60"
        >
          {upgrading ? t('settings.plugins.store.installing') : t('settings.plugins.store.updateBtn')}
        </button>
      )}
      {onOpenPermissions && (
        <button
          type="button"
          onClick={(e) => { e.stopPropagation(); onOpenPermissions() }}
          className="shrink-0 rounded-md border border-border px-2 py-1 text-xs text-muted-foreground transition-colors hover:bg-secondary"
        >
          {t('settings.plugins.detailPermissions')}
        </button>
      )}
      <button
        type="button"
        role="switch"
        aria-checked={isActive}
        onClick={(e) => { e.stopPropagation(); onToggle(manifest.id, !isActive) }}
        className={cn(
          'relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full border-2 border-transparent transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2',
          isActive ? 'bg-primary' : 'bg-input'
        )}
      >
        <span className={cn('pointer-events-none block h-4 w-4 rounded-full bg-background shadow-sm ring-0 transition-transform', isActive ? 'translate-x-4' : 'translate-x-0')} />
      </button>
      <button
        type="button"
        onClick={(e) => { e.stopPropagation(); onUninstall(manifest.id) }}
        className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:text-destructive hover:bg-destructive/10 transition-colors"
      >
        <svg className="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M3 6h18M19 6v14a2 2 0 01-2 2H7a2 2 0 01-2-2V6m3 0V4a2 2 0 012-2h4a2 2 0 012 2v2M10 11v6M14 11v6"/></svg>
      </button>
    </div>
  )
}
