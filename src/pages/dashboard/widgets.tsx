// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState, useCallback, useRef } from 'react'
import { useNavigate } from 'react-router-dom'
import { createPortal } from 'react-dom'
import { Check, ChevronDown, Megaphone, Play, User, X } from 'lucide-react'
import { cn } from '../../lib/utils.ts'
import { Button } from '../../components/ui'
import { setDefaultAccount } from '../../api/account.ts'
import { loadAccounts } from '../../stores/accountsStore.ts'
import { getSettings, onSettingsChange } from '../../api/settings.ts'
import { fetchAnnouncements, dismissAnnouncement } from '../../api/announcements.ts'
import { AnnouncementDialog } from '../../components/AnnouncementDialog.tsx'
import type { Announcement } from '../../api/announcements.ts'
import type { Account } from '../../types/index.ts'
import { AccountAvatar } from '../../components/AccountAvatar.tsx'
import { getAccountIcon, getAccountTypeLabel } from '../../components/AccountType.tsx'
import { InstanceIcon } from '../../components/InstanceIcon.tsx'
import { useI18n } from '../../i18n/index.tsx'
import { useDashboard, useWidgetSize } from './context.tsx'

export function WatermarkWidget() {
  const { t } = useI18n()
  const { h } = useWidgetSize()
  const [watermarkEnabled, setWatermarkEnabled] = useState(true)
  const [watermarkText, setWatermarkText] = useState('Qomicex')
  const [watermarkSubtext, setWatermarkSubtext] = useState(() => t('settings.appearance.watermarkSubtextPlaceholder'))

  useEffect(() => {
    function load(s = getSettings()) {
      setWatermarkEnabled(s.watermarkEnabled !== false)
      setWatermarkText(s.watermarkText || 'Qomicex')
      setWatermarkSubtext(s.watermarkSubtext || t('settings.appearance.watermarkSubtextPlaceholder'))
    }
    load()
    return onSettingsChange(load)
  }, [t])

  if (!watermarkEnabled) return null

  if (h < 2) {
    return (
      <div className="flex h-full select-none items-center justify-center gap-3 overflow-hidden">
        <span className="truncate text-2xl font-bold tracking-widest text-foreground/90 [@media(max-height:560px)]:text-xl">{watermarkText}</span>
        <span className="truncate text-xs font-semibold tracking-[0.3em] text-primary/60">{watermarkSubtext}</span>
      </div>
    )
  }

  return (
    <div className="flex h-full select-none flex-col items-center justify-center overflow-hidden">
      <h1 className={cn(
        'max-w-full truncate px-2 text-center font-bold tracking-widest text-foreground/90',
        h >= 3 ? 'text-7xl' : 'text-6xl',
        '[@media(max-height:560px)]:text-3xl',
      )}>{watermarkText}</h1>
      <p className="mt-2 max-w-full truncate px-2 text-xs font-semibold tracking-[0.5em] text-primary/60 [@media(max-height:560px)]:mt-1">{watermarkSubtext}</p>
    </div>
  )
}

export function AccountWidget() {
  const navigate = useNavigate()
  const { t } = useI18n()
  const { defaultAccount, refresh } = useDashboard()
  const { h } = useWidgetSize()
  const [allAccounts, setAllAccounts] = useState<Account[]>([])
  const [accountsOpen, setAccountsOpen] = useState(false)
  const accountRef = useRef<HTMLDivElement>(null)
  const dropdownRef = useRef<HTMLDivElement>(null)
  /** 下拉 portal 到 body（grid item 的 transform/backdrop-blur 会创建 stacking context，内部 z-50 逃不出被相邻 widget 遮挡） */
  const [dropdownPos, setDropdownPos] = useState<{ top: number; right: number } | null>(null)

  useEffect(() => {
    function handleClick(e: MouseEvent) {
      if (accountRef.current?.contains(e.target as Node)) return
      if (dropdownRef.current?.contains(e.target as Node)) return
      setAccountsOpen(false)
    }
    if (accountsOpen) document.addEventListener('mousedown', handleClick)
    return () => document.removeEventListener('mousedown', handleClick)
  }, [accountsOpen])

  // 下拉打开期间跟随 anchor（页面滚动/窗口尺寸变化时重算 fixed 定位）
  useEffect(() => {
    if (!accountsOpen) return
    const update = () => {
      const rect = accountRef.current?.getBoundingClientRect()
      if (rect) setDropdownPos({ top: rect.bottom + 4, right: window.innerWidth - rect.right })
    }
    update()
    window.addEventListener('scroll', update, true)
    window.addEventListener('resize', update)
    return () => {
      window.removeEventListener('scroll', update, true)
      window.removeEventListener('resize', update)
    }
  }, [accountsOpen])

  const openAccountDropdown = useCallback(async () => {
    if (accountsOpen) { setAccountsOpen(false); return }
    try {
      const list = await loadAccounts()
      setAllAccounts(list)
      setAccountsOpen(true)
    } catch { /* ignore */ }
  }, [accountsOpen])

  async function handleSwitchAccount(uuid: string) {
    try {
      await setDefaultAccount(uuid)
      refresh()
      setAccountsOpen(false)
    } catch { /* ignore */ }
  }

  return (
    <div className={cn(
      'glass-surface relative flex h-full flex-col rounded-xl border border-border/30 bg-card/70 backdrop-blur-md',
      h > 1 ? 'p-4' : 'justify-center px-3',
      '[@media(max-height:560px)]:px-1.5',
    )}>
      {h > 1 && <p className="mb-3 truncate text-[10px] font-semibold uppercase tracking-widest text-muted-foreground/60 [@media(max-height:560px)]:mb-1.5">{t('dashboard.account')}</p>}
      <div ref={accountRef} className="flex min-w-0 items-center gap-3 [@media(max-height:560px)]:gap-1">
        {/* 短屏隐藏头像：123dp 卡宽内头像会挤掉「名字 + 状态」；状态图标保留，卡片不至于只剩文字 */}
        {defaultAccount ? (
          <AccountAvatar account={defaultAccount} className={cn('shrink-0', h > 1 ? 'h-9 w-9' : 'h-8 w-8', '[@media(max-height:560px)]:h-6 [@media(max-height:560px)]:w-6 [@media(max-height:560px)]:hidden')} />
        ) : (
          <div className={cn('flex shrink-0 items-center justify-center rounded-full bg-muted', h > 1 ? 'h-9 w-9' : 'h-8 w-8', '[@media(max-height:560px)]:h-6 [@media(max-height:560px)]:w-6 [@media(max-height:560px)]:hidden')}>
            <User className="h-4 w-4 text-muted-foreground" />
          </div>
        )}
        {/* 桌面：名字一行 + 登录方式一行（名字 w-full 触发换行），与改前一致；
            短屏：名字 + 状态图标/文字单行（nowrap），登录方式不再单独占一行 */}
        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-1.5 [@media(max-height:560px)]:flex-nowrap [@media(max-height:560px)]:gap-x-1">
          <p className="w-full min-w-0 truncate text-sm font-medium [@media(max-height:560px)]:w-auto [@media(max-height:560px)]:flex-1 [@media(max-height:560px)]:whitespace-normal [@media(max-height:560px)]:break-words [@media(max-height:560px)]:text-clip [@media(max-height:560px)]:text-xs [@media(max-height:560px)]:leading-tight">{defaultAccount ? defaultAccount.name : t('dashboard.noDefaultAccount')}</p>
          {defaultAccount ? (
            <span className="flex min-w-0 shrink-0 items-center gap-1 text-[10px] text-muted-foreground/60">
              <span className={cn('flex h-3 w-3 shrink-0 items-center justify-center', getAccountIcon(defaultAccount.loginMethod).color)}>
                {getAccountIcon(defaultAccount.loginMethod).icon}
              </span>
              {/* 短屏只保留状态图标：账户类型文字会挤掉名字宽度 */}
              <span className="truncate [@media(max-height:560px)]:hidden">{getAccountTypeLabel(defaultAccount.loginMethod, t)}</span>
            </span>
          ) : (
            <p className="truncate text-[10px] text-muted-foreground/60">{t('dashboard.addInSettings')}</p>
          )}
        </div>
        <Button variant="ghost" size="sm" onClick={openAccountDropdown} className="h-6 w-6 shrink-0 p-0 [@media(max-height:560px)]:h-4 [@media(max-height:560px)]:w-4">
          <ChevronDown className={cn('h-3 w-3 transition-transform duration-200', accountsOpen && 'rotate-180')} />
        </Button>
      </div>
      {accountsOpen && dropdownPos && createPortal(
        <div
          ref={dropdownRef}
          style={{ position: 'fixed', top: dropdownPos.top, right: dropdownPos.right, zIndex: 9999 }}
          className="no-drag w-56 rounded-lg border bg-popover p-1 shadow-lg animate-zoom-fade-in"
        >
          <div className="max-h-60 overflow-y-auto">
            {allAccounts.map((acc) => {
              const isDefault = acc.uuid === defaultAccount?.uuid
              const icon = getAccountIcon(acc.loginMethod)
              return (
                <button
                  key={acc.uuid}
                  onMouseDown={() => handleSwitchAccount(acc.uuid)}
                  className="flex w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-xs hover:bg-accent transition-colors"
                >
                  <AccountAvatar account={acc} className="h-6 w-6 shrink-0" />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate">{acc.name}</span>
                    <span className="flex items-center gap-1 text-[10px] leading-none text-muted-foreground">
                      <span className={cn('flex h-3 w-3 shrink-0 items-center justify-center', icon.color)}>{icon.icon}</span>
                      {getAccountTypeLabel(acc.loginMethod, t)}
                    </span>
                  </span>
                  {isDefault && <Check className="h-3 w-3 shrink-0 text-primary" />}
                </button>
              )
            })}
          </div>
          <div className="mt-1 border-t border-border pt-1">
            <button
              onMouseDown={() => navigate('/accounts')}
              className="flex w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-xs text-muted-foreground hover:bg-accent transition-colors"
            >
              <User className="h-3 w-3" />
              {t('dashboard.manageAccounts')}
            </button>
          </div>
        </div>,
        document.body
      )}
    </div>
  )
}

export function InstanceWidget() {
  const navigate = useNavigate()
  const { t, lang } = useI18n()
  const { defaultInstance, launch } = useDashboard()
  const { w, h } = useWidgetSize()
  const compact = h < 2

  return (
    <div className={cn('glass-surface flex h-full items-center justify-between gap-4 rounded-xl border border-border/30 bg-card/70 backdrop-blur-md', compact ? 'px-4' : 'px-6')}>
      <div className="flex min-w-0 items-center gap-4">
        <InstanceIcon icon={defaultInstance?.icon} iconData={defaultInstance?.iconData} loader={defaultInstance?.loader} className={cn('shrink-0 rounded-xl', compact ? 'h-10 w-10' : 'h-12 w-12')} imgClassName="rounded-xl" />
        {defaultInstance ? (
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <button onClick={() => navigate(`/instances/${defaultInstance.id}`)} className="truncate text-base font-semibold hover:underline">
                {defaultInstance.name}
              </button>
              <span className="shrink-0 rounded bg-primary/10 px-1.5 py-0.5 text-[10px] font-medium text-primary">
                {defaultInstance.loader || 'Vanilla'}
              </span>
            </div>
            {compact ? (
              <p className="mt-0.5 truncate text-xs text-muted-foreground/70">{defaultInstance.gameVersion}</p>
            ) : (
              <p className="mt-0.5 truncate text-xs text-muted-foreground/70">
                {defaultInstance.gameVersion}
                {defaultInstance.loader && ` · ${defaultInstance.loader} ${defaultInstance.loaderVersion}`}
                {defaultInstance.lastPlayed && ` · ${t('dashboard.lastPlayed', { date: new Date(defaultInstance.lastPlayed).toLocaleDateString(lang) })}`}
              </p>
            )}
          </div>
        ) : (
          <div className="min-w-0">
            <p className="truncate text-sm font-medium text-muted-foreground">{t('dashboard.noPinnedInstance')}</p>
            <button onClick={() => navigate('/instances')} className="text-xs text-muted-foreground/70 hover:text-foreground hover:underline">
              {t('dashboard.goToInstances')}
            </button>
          </div>
        )}
      </div>
      <div className="flex shrink-0 items-center gap-4">
        {!compact && w >= 4 && (
          <div className="hidden text-right md:block">
            <p className="text-[10px] font-semibold uppercase tracking-wider text-muted-foreground/60">{t('dashboard.status')}</p>
            <p className="text-sm text-muted-foreground">{t('dashboard.ready')}</p>
          </div>
        )}
        <Button
          onClick={() => defaultInstance && launch(defaultInstance)}
          disabled={!defaultInstance}
          className={cn('flex items-center gap-2 rounded-xl font-bold tracking-widest transition-[filter,transform] duration-150 hover:brightness-110 active:scale-95', compact ? 'h-10 px-5 text-sm' : 'h-14 gap-3 px-10 text-lg [@media(max-height:560px)]:h-10 [@media(max-height:560px)]:gap-2 [@media(max-height:560px)]:px-5 [@media(max-height:560px)]:text-base')}
        >
          <Play className={compact ? 'h-4 w-4' : 'h-5 w-5'} />
          {t('dashboard.launch')}
        </Button>
      </div>
    </div>
  )
}

export function AnnouncementWidget() {
  const { h } = useWidgetSize()
  const [announcements, setAnnouncements] = useState<Announcement[]>([])
  const [index, setIndex] = useState(0)
  const [dialogOpen, setDialogOpen] = useState(false)
  const [loaded, setLoaded] = useState(false)

  useEffect(() => {
    fetchAnnouncements().then((data) => {
      setAnnouncements(data)
      setLoaded(true)
    })
  }, [])

  if (!loaded || announcements.length === 0) return null

  const current = announcements[index]
  const plainText = current.content.replace(/[#*_`[\]()>~]/g, '').trim()
  const summary = plainText.length > 60 ? plainText.slice(0, 60) + '…' : plainText

  function handleClose(e: React.MouseEvent) {
    e.stopPropagation()
    dismissAnnouncement(current.id)
    const next = announcements.filter((a) => a.id !== current.id)
    setAnnouncements(next)
    setIndex((i) => Math.min(i, next.length - 1))
  }

  function handleNext() {
    setIndex((i) => Math.min(i + 1, announcements.length - 1))
  }

  function handlePrev() {
    setIndex((i) => Math.max(i - 1, 0))
  }

  return (
    <>
      <div
        onClick={() => setDialogOpen(true)}
        className={cn(
          'glass-surface flex h-full cursor-pointer flex-col overflow-hidden rounded-xl border border-border/30 bg-card/70 backdrop-blur-md transition-colors hover:bg-card/80',
          h > 1 ? 'p-4' : 'justify-center px-4 py-2',
          '[@media(max-height:560px)]:max-h-[22vh] [@media(max-height:560px)]:px-3 [@media(max-height:560px)]:py-1.5',
        )}
      >
        <div className="flex items-start gap-2 [@media(max-height:560px)]:gap-1">
          {/* 短屏隐藏喇叭图标：22vh 卡片里优先把宽度让给完整标题 */}
          <Megaphone className="mt-0.5 h-3.5 w-3.5 shrink-0 text-muted-foreground [@media(max-height:560px)]:hidden" />
          <p className="min-w-0 flex-1 truncate text-sm font-medium [@media(max-height:560px)]:whitespace-normal [@media(max-height:560px)]:pr-1 [@media(max-height:560px)]:text-xs">{current.title}</p>
          <button
            onClick={handleClose}
            className="flex h-5 w-5 shrink-0 items-center justify-center rounded text-muted-foreground/50 hover:text-muted-foreground [@media(max-height:560px)]:h-4 [@media(max-height:560px)]:w-4"
          >
            <X className="h-3 w-3 [@media(max-height:560px)]:h-2.5 [@media(max-height:560px)]:w-2.5" />
          </button>
        </div>
        {/* 短屏卡高 22vh 只够放完整标题，摘要不再占位（标题完整优先） */}
        {h > 1 && <p className="mt-1.5 line-clamp-3 text-xs text-muted-foreground [@media(max-height:560px)]:hidden">{summary}</p>}
      </div>
      <AnnouncementDialog
        open={dialogOpen}
        onClose={() => setDialogOpen(false)}
        announcement={current}
        onNext={handleNext}
        hasNext={index < announcements.length - 1}
        onPrev={handlePrev}
        hasPrev={index > 0}
      />
    </>
  )
}
