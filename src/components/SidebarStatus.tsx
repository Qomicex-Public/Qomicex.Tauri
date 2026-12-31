// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import type { ComponentType, ReactNode } from 'react'
import { useDownloadSummary } from '../hooks/useDownloadTasks.ts'
import { useI18n } from '../i18n/index.tsx'
import { useRunningInstanceCount } from '../stores/runningStore.ts'
import { badgeVariants, cn } from './ui'

export interface SidebarItemProps {
  to: string
  label: string
  icon: ReactNode
  description?: string
  end?: boolean
  active?: boolean
  bottom?: boolean
}

function StatusIcon({ icon, count, progress }: { icon: ReactNode; count: number; progress?: number }) {
  if (!count) return icon
  return (
    <span aria-hidden="true" className="pointer-events-none relative flex h-full w-full items-center justify-center">
      <span className={cn(
        'relative flex items-center justify-center',
        progress !== undefined && 'h-7 w-7 [&>svg:first-child]:h-4 [&>svg:first-child]:w-4 [@media(max-height:560px)]:h-6 [@media(max-height:560px)]:w-6',
        count > 9 && '-translate-x-1',
        '[@media(max-height:560px)]:translate-y-0.5',
      )}>
        {icon}
        {progress !== undefined && (
          <svg className="absolute inset-0 h-full w-full -rotate-90" viewBox="0 0 28 28" fill="none" stroke="currentColor" strokeWidth="2">
            <circle cx="14" cy="14" r="13" opacity="0.2" />
            <circle cx="14" cy="14" r="13" pathLength="100" strokeDasharray="100" strokeDashoffset={100 - progress} />
          </svg>
        )}
      </span>
      <span className={cn(badgeVariants(), 'absolute right-0.5 top-0.5 h-3.5 min-w-3.5 justify-center rounded-full border-0 px-0.5 py-0 text-3xs leading-none tabular-nums shadow-none ring-1 ring-card [@media(max-height:560px)]:right-0 [@media(max-height:560px)]:top-0')}>
        <span className="[text-box:trim-both_cap_alphabetic]">{count > 99 ? '99+' : count}</span>
      </span>
    </span>
  )
}

type StatusItemProps = { item: ComponentType<SidebarItemProps>; icon: ReactNode }

export function DownloadNavItem({ item: Item, icon, to, label }: StatusItemProps & Pick<SidebarItemProps, 'to' | 'label'>) {
  const { t } = useI18n()
  const { remaining, progress } = useDownloadSummary()
  return (
    <Item
      to={to}
      label={label}
      description={remaining ? `${t('downloads.groups.inProgress', { count: remaining })} · ${progress}%` : undefined}
      icon={<StatusIcon icon={icon} count={remaining} progress={progress} />}
    />
  )
}

export function RunningNavItem({ item: Item, icon }: StatusItemProps) {
  const { t } = useI18n()
  const count = useRunningInstanceCount()
  return (
    <Item
      to="/running"
      bottom
      label={t('layout.sidebar.running')}
      description={count ? t('running.instancesRunning', { count }) : undefined}
      icon={<StatusIcon icon={icon} count={count} />}
    />
  )
}
