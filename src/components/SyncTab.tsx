// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 设置页「同步与云」分区。
 *
 * 二级导航（Tabs）+ 五个页面：
 * - 概览：每个目标的上次同步结果与时间，以及当前策略摘要。
 * - 同步目标：增删改、排序、启用、连通性测试。
 * - 策略：自动同步开关、间隔、保留份数、同步方向、运行中跳过。
 * - 存档：逐实例勾选，默认全关。
 * - 快照：按目标查看历史快照并回滚。
 *
 * 「概览」存在的理由：用户回来最想先知道「上次同步成功了吗、什么时候」，
 * 而这个信息在旧版四分区布局里没有任何一处直接可见。
 */
import { useEffect, useMemo, useState } from 'react'
import {
  ArrowDown,
  ArrowUp,
  Cloud,
  HardDrive,
  History,
  Info,
  KeyRound,
  Play,
  Plus,
  RefreshCw,
  Server,
  SlidersHorizontal,
  Trash2,
  TriangleAlert,
} from 'lucide-react'
import { RefreshCw as RefreshCwData, RotateCw as RotateCwData } from 'lucide'
import {
  Button,
  Label,
  Select,
  SelectOption,
  Switch,
  Tabs,
  TabContent,
  Tooltip,
  useMessageBox,
} from './ui'
import { MorphActionIcon } from './MorphActionIcon.tsx'
import { SettingSection } from './settings/SettingRow.tsx'
import { useI18n } from '../i18n/index.tsx'
import { ApiError } from '../api/client.ts'
import type { SyncProviderInput, SyncKind, SyncProvider } from '../api/sync.ts'
import {
  addProvider,
  editProvider,
  loadSyncConfig,
  removeProvider,
  testSyncProvider,
  updateSyncSettings,
  useSyncStore,
} from '../stores/syncStore.ts'
import { SyncProviderDialog } from './SyncProviderDialog.tsx'
import { SyncRunDialog } from './SyncRunDialog.tsx'
import { SyncSnapshotList } from './SyncSnapshotList.tsx'
import { SaveInstancePicker } from './SaveInstancePicker.tsx'
import { useInstancesStore } from '../stores/instancesStore.ts'

/** 间隔选项（分钟）。与后端 `ScheduleConfig::clamp` 的 5~1440 对齐。 */
const INTERVAL_OPTIONS = [5, 15, 30, 60, 180, 360, 720, 1440] as const
const KEEP_OPTIONS = [3, 5, 10, 20, 50] as const

type TabId = 'overview' | 'targets' | 'policy' | 'saves' | 'snapshots'

function describeError(e: unknown): string {
  if (e instanceof ApiError) return e.displayMessage
  return e instanceof Error ? e.message : String(e)
}

/** 把后端回写的结果摘要映射成展示文案。未知值原样透出，不静默吞掉。 */
function resultLabel(
  t: (k: string, p?: Record<string, string | number>) => string,
  raw: string | undefined,
): { text: string; tone: 'ok' | 'warn' | 'bad' | 'muted' } {
  if (!raw) return { text: t('settings.sync.overview.never'), tone: 'muted' }
  if (raw === 'ok') return { text: t('settings.sync.overview.result.ok'), tone: 'ok' }
  if (raw === 'unchanged')
    return { text: t('settings.sync.overview.result.unchanged'), tone: 'muted' }
  if (raw === 'conflict') return { text: t('settings.sync.overview.result.conflict'), tone: 'warn' }
  if (raw === 'cancelled')
    return { text: t('settings.sync.overview.result.cancelled'), tone: 'muted' }
  if (raw.startsWith('failed:'))
    return { text: t('settings.sync.overview.result.failed'), tone: 'bad' }
  return { text: raw, tone: 'muted' }
}

const TONE_CLASS: Record<'ok' | 'warn' | 'bad' | 'muted', string> = {
  ok: 'text-emerald-600 dark:text-emerald-500',
  warn: 'text-amber-600 dark:text-amber-500',
  bad: 'text-destructive',
  muted: 'text-muted-foreground',
}

/** 组内小标题：把一组相关配置隔开，不再套一层卡片。
 *
 * 视觉权重刻意压低（小号、次要色、很短的上下留白）：它只做分区提示，
 * 不该和配置项标题争夺注意力。 */
function GroupHeading({ label }: { label: string }) {
  return (
    <div className="px-4 pb-0.5 pt-2.5 first:pt-0.5">
      <span className="text-[11px] font-medium uppercase tracking-wide text-muted-foreground/70">
        {label}
      </span>
    </div>
  )
}

/**
 * 比 `SettingRow` 更紧凑的行：标题单行，补充说明收进标题旁的提示图标。
 *
 * 用图标而不是第二行灰字：这些说明是「设置一次就懂」的内容，逐行铺开会把
 * 整个分区的信息密度拉低一倍，而用户真正要对比的是开关状态。
 */
function CompactRow({
  label,
  hint,
  control,
}: {
  label: string
  hint?: string
  control?: React.ReactNode
}) {
  return (
    <div className="flex items-center justify-between gap-4 px-4 py-1.5">
      <div className="flex min-w-0 flex-1 items-center gap-1.5">
        <span className="truncate text-xs leading-5">{label}</span>
        {hint && (
          <Tooltip content={hint}>
            <span
              tabIndex={0}
              role="img"
              aria-label={hint}
              className="flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded-full text-muted-foreground/60 hover:text-foreground focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
            >
              <Info className="h-3 w-3" />
            </span>
          </Tooltip>
        )}
      </div>
      {control && <div className="flex shrink-0 items-center">{control}</div>}
    </div>
  )
}

/** 概览里的一条「标签 + 值」。 */
function SummaryRow({ label, value }: { label: string; value: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 px-4 py-1.5">
      <span className="text-xs text-muted-foreground">{label}</span>
      <span className="text-xs">{value}</span>
    </div>
  )
}

export default function SyncTab() {
  const { t } = useI18n()
  const { confirm, notify } = useMessageBox()

  const instances = useInstancesStore((s) => s.instances)
  const providers = useSyncStore((s) => s.providers)
  const config = useSyncStore((s) => s.config)
  const error = useSyncStore((s) => s.error)
  const testing = useSyncStore((s) => s.testing)

  // 深链（`?tab=sync&section=saves`）：从实例详情的「存档未同步」跳进来时直接落到存档页。
  // 与设置页其它深链同口径（`?section=` 由 Settings 读，这里只取自己认得的那个值）。
  const [tab, setTab] = useState<TabId>(() => {
    const section = new URLSearchParams(window.location.search).get('section')
    const known: TabId[] = ['overview', 'targets', 'policy', 'saves', 'snapshots']
    return known.includes(section as TabId) ? (section as TabId) : 'overview'
  })
  const [dialogOpen, setDialogOpen] = useState(false)
  const [editing, setEditing] = useState<SyncProvider | null>(null)
  const [saving, setSaving] = useState(false)
  const [runOpen, setRunOpen] = useState(false)
  const [snapshotProviderId, setSnapshotProviderId] = useState<string>('')

  useEffect(() => {
    void loadSyncConfig()
  }, [])

  const enabledProviders = useMemo(
    () => providers.filter((p) => p.enabled).sort((a, b) => a.order - b.order),
    [providers],
  )

  const sortedProviders = useMemo(
    () => [...providers].sort((a, b) => a.order - b.order),
    [providers],
  )

  const selectedInstanceIds = useMemo(
    () => new Set((config?.instances ?? []).filter((i) => i.includeSaves).map((i) => i.instanceId)),
    [config],
  )

  const autoSyncOn = config?.schedule.enabled ?? false

  // 快照面板默认指向第一个已启用目标；目标增删后自动修正，避免指向不存在的 id。
  useEffect(() => {
    if (enabledProviders.length === 0) {
      setSnapshotProviderId('')
      return
    }
    if (!enabledProviders.some((p) => p.id === snapshotProviderId)) {
      setSnapshotProviderId(enabledProviders[0].id)
    }
  }, [enabledProviders, snapshotProviderId])

  async function handleSubmit(input: SyncProviderInput) {
    setSaving(true)
    try {
      if (editing) {
        await editProvider(editing.id, input)
      } else {
        await addProvider(input)
      }
      setDialogOpen(false)
      setEditing(null)
      notify(t('settings.saved'), 'success')
    } catch (e) {
      notify(describeError(e), 'error')
    } finally {
      setSaving(false)
    }
  }

  async function handleDelete(provider: SyncProvider) {
    const ok = await confirm(
      t('settings.sync.provider.deleteConfirm', { name: provider.name }),
      t('settings.sync.provider.deleteTitle'),
    )
    if (!ok) return
    try {
      await removeProvider(provider.id)
      notify(t('settings.sync.provider.deleted'), 'success')
    } catch (e) {
      notify(describeError(e), 'error')
    }
  }

  async function handleTest(provider: SyncProvider) {
    const failure = await testSyncProvider(provider.id)
    if (failure) notify(t('settings.sync.provider.testFailed', { error: failure }), 'error')
    else notify(t('settings.sync.provider.testOk'), 'success')
  }

  async function patchSchedule<K extends keyof NonNullable<typeof config>['schedule']>(
    key: K,
    value: NonNullable<typeof config>['schedule'][K],
  ) {
    try {
      // updater 在写链内执行时基于**最新**配置计算，连点两个开关不会互相覆盖。
      await updateSyncSettings((cfg) =>
        cfg ? { schedule: { ...cfg.schedule, [key]: value } } : null,
      )
    } catch (e) {
      notify(describeError(e), 'error')
    }
  }

  /**
   * 批量修改实例的存档同步开关。
   *
   * 只改动传入的 id，其余实例保持原样 —— 调用方已经按当前筛选结果算好范围，
   * 这里不能顺手把看不见的实例也重置。必须在写链内基于最新配置算：入队前算好
   * 的列表会被前一次写入整份覆盖（表现是「勾了 A 再勾 B，A 自动变回未勾」）。
   */
  async function toggleInstancesMany(instanceIds: string[], include: boolean) {
    try {
      await updateSyncSettings((cfg) => {
        if (!cfg) return null
        const target = new Set(instanceIds)
        const next = cfg.instances.map((i) =>
          target.has(i.instanceId) ? { ...i, includeSaves: include } : i,
        )
        const known = new Set(next.map((i) => i.instanceId))
        if (include) {
          for (const id of instanceIds) {
            if (!known.has(id)) next.push({ instanceId: id, includeSaves: true })
          }
        }
        return { instances: next.filter((i) => i.includeSaves) }
      })
    } catch (e) {
      notify(describeError(e), 'error')
    }
  }

  async function toggleInstanceSaves(instanceId: string, include: boolean) {
    await toggleInstancesMany([instanceId], include)
  }

  async function moveProvider(provider: SyncProvider, delta: number) {
    const ordered = [...providers].sort((a, b) => a.order - b.order)
    const index = ordered.findIndex((p) => p.id === provider.id)
    const swapWith = index + delta
    if (index < 0 || swapWith < 0 || swapWith >= ordered.length) return
    const reordered = [...ordered]
    ;[reordered[index], reordered[swapWith]] = [reordered[swapWith], reordered[index]]
    try {
      await updateSyncSettings({
        order: reordered.map((p, i) => ({ id: p.id, order: i })),
      })
    } catch (e) {
      notify(describeError(e), 'error')
    }
  }

  const kinds = config?.kinds ?? ['local', 'webdav']
  const noProvider = sortedProviders.length === 0

  const tabs = [
    {
      id: 'overview',
      label: t('settings.sync.tabs.overview'),
      icon: <Cloud className="h-3.5 w-3.5" />,
    },
    {
      id: 'targets',
      label: t('settings.sync.tabs.targets'),
      icon: <Server className="h-3.5 w-3.5" />,
      count: sortedProviders.length || undefined,
    },
    {
      id: 'policy',
      label: t('settings.sync.tabs.policy'),
      icon: <SlidersHorizontal className="h-3.5 w-3.5" />,
    },
    {
      id: 'saves',
      label: t('settings.sync.tabs.saves'),
      icon: <HardDrive className="h-3.5 w-3.5" />,
      count: selectedInstanceIds.size || undefined,
    },
    {
      id: 'snapshots',
      label: t('settings.sync.tabs.snapshots'),
      icon: <History className="h-3.5 w-3.5" />,
    },
  ]

  return (
    <div className="flex flex-col gap-4">
      {error && (
        <div className="flex items-start gap-2 rounded-lg border border-destructive/40 bg-destructive/10 p-3">
          <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0 text-destructive" />
          <p className="text-xs text-destructive">{error}</p>
        </div>
      )}

      <Tabs tabs={tabs} activeTab={tab} onChange={(id) => setTab(id as TabId)} />

      {/* ── 概览 ─────────────────────────────────────────────── */}
      <TabContent activeTab={tab} tabId="overview">
        <div className="flex flex-col gap-4">
          <SettingSection
            title={t('settings.sync.providers.title')}
            icon={<Cloud className="h-4 w-4" />}
            action={
              <Button
                size="sm"
                className="h-7 px-2.5"
                disabled={enabledProviders.length === 0}
                onClick={() => setRunOpen(true)}
              >
                <Play className="mr-1 h-3.5 w-3.5" />
                {t('settings.sync.runNow')}
              </Button>
            }
          >
            {noProvider ? (
              <div className="flex flex-col items-center gap-3 px-6 py-10 text-center">
                <span className="flex h-10 w-10 items-center justify-center rounded-full bg-muted/50">
                  <Cloud className="h-5 w-5 text-muted-foreground" />
                </span>
                <div className="flex flex-col gap-1">
                  <p className="text-sm font-medium">{t('settings.sync.overview.noTarget')}</p>
                  <p className="max-w-md text-xs text-muted-foreground">
                    {t('settings.sync.overview.noTargetDesc')}
                  </p>
                </div>
                <Button
                  size="sm"
                  className="mt-1"
                  onClick={() => {
                    setEditing(null)
                    setDialogOpen(true)
                  }}
                >
                  <Plus className="mr-1 h-3.5 w-3.5" />
                  {t('settings.sync.provider.add')}
                </Button>
              </div>
            ) : (
              <div className="flex flex-col divide-y divide-border/60">
                {sortedProviders.map((provider) => {
                  const Icon = provider.kind === 'local' ? HardDrive : Server
                  const { text, tone } = resultLabel(t, provider.lastResult)
                  return (
                    <div key={provider.id} className="flex items-center gap-3 px-4 py-2.5">
                      <span className="relative flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-muted/50">
                        <Icon className="h-4 w-4 text-muted-foreground" />
                        <span
                          className={`absolute -right-0.5 -top-0.5 h-2 w-2 rounded-full ring-2 ring-card ${
                            provider.enabled ? 'bg-emerald-500' : 'bg-muted-foreground/40'
                          }`}
                          aria-hidden
                        />
                      </span>
                      <div className="min-w-0 flex-1">
                        <p
                          className={`truncate text-xs font-medium ${
                            provider.enabled ? '' : 'text-muted-foreground'
                          }`}
                          title={provider.name}
                        >
                          {provider.name}
                        </p>
                        <p className={`truncate text-[11px] ${TONE_CLASS[tone]}`}>{text}</p>
                      </div>
                      <span className="shrink-0 text-[11px] tabular-nums text-muted-foreground">
                        {provider.lastSyncAt
                          ? new Date(provider.lastSyncAt).toLocaleString()
                          : t('settings.sync.overview.never')}
                      </span>
                    </div>
                  )
                })}
              </div>
            )}
          </SettingSection>

          <SettingSection
            title={t('settings.sync.tabs.policy')}
            icon={<SlidersHorizontal className="h-4 w-4" />}
            hint={t('settings.sync.overview.runsNote')}
          >
            <SummaryRow
              label={t('settings.sync.overview.direction')}
              value={t(`settings.sync.direction.${config?.direction ?? 'twoWay'}`)}
            />
            <SummaryRow
              label={t('settings.sync.overview.autoSync')}
              value={
                autoSyncOn
                  ? `${t('settings.sync.schedule.on')} · ${t('settings.sync.schedule.minutes', {
                      count: config?.schedule.intervalMinutes ?? 30,
                    })}`
                  : t('settings.sync.schedule.off')
              }
            />
            <SummaryRow
              label={t('settings.sync.providers.title')}
              value={
                enabledProviders.length > 0
                  ? t('settings.sync.overview.targetsEnabled', { count: enabledProviders.length })
                  : t('settings.sync.overview.targetsNone')
              }
            />
            <SummaryRow
              label={t('settings.sync.saves.title')}
              value={
                selectedInstanceIds.size > 0
                  ? t('settings.sync.overview.savesSelected', { count: selectedInstanceIds.size })
                  : t('settings.sync.overview.savesNone')
              }
            />
          </SettingSection>
        </div>
      </TabContent>

      {/* ── 同步目标 ─────────────────────────────────────────── */}
      <TabContent activeTab={tab} tabId="targets">
        <SettingSection
          title={t('settings.sync.providers.title')}
          icon={<Cloud className="h-4 w-4" />}
          hint={t('settings.sync.providers.desc')}
          action={
            <Button
              size="sm"
              variant="ghost"
              className="h-7 px-2"
              onClick={() => {
                setEditing(null)
                setDialogOpen(true)
              }}
            >
              <Plus className="mr-1 h-3.5 w-3.5" />
              {t('settings.sync.provider.add')}
            </Button>
          }
        >
          {noProvider ? (
            <div className="flex flex-col items-center gap-3 px-6 py-10 text-center">
              <span className="flex h-10 w-10 items-center justify-center rounded-full bg-muted/50">
                <Cloud className="h-5 w-5 text-muted-foreground" />
              </span>
              <p className="max-w-md text-xs text-muted-foreground">
                {t('settings.sync.providers.empty')}
              </p>
              <Button
                size="sm"
                className="mt-1"
                onClick={() => {
                  setEditing(null)
                  setDialogOpen(true)
                }}
              >
                <Plus className="mr-1 h-3.5 w-3.5" />
                {t('settings.sync.provider.add')}
              </Button>
            </div>
          ) : (
            <div className="flex flex-col gap-1.5 p-3">
              {sortedProviders.map((provider, index) => {
                const kindLabel = t(`settings.sync.kind.${provider.kind}`)
                const location =
                  provider.kind === 'local' ? (provider.path ?? '') : (provider.url ?? '')
                const Icon = provider.kind === 'local' ? HardDrive : Server
                return (
                  <div
                    key={provider.id}
                    className="flex items-center gap-3 rounded-lg border border-border/50 bg-background/40 px-3 py-2"
                  >
                    <span className="relative flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-muted/50">
                      <Icon className="h-4 w-4 text-muted-foreground" />
                      <span
                        className={`absolute -right-0.5 -top-0.5 h-2 w-2 rounded-full ring-2 ring-card ${
                          provider.enabled ? 'bg-emerald-500' : 'bg-muted-foreground/40'
                        }`}
                        aria-hidden
                      />
                    </span>

                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        <span
                          className={`truncate text-sm font-medium ${
                            provider.enabled ? '' : 'text-muted-foreground'
                          }`}
                          title={provider.name}
                        >
                          {provider.name}
                        </span>
                        {provider.hasSecret && (
                          <Tooltip content={t('settings.sync.provider.secretSet')}>
                            <KeyRound
                              className="h-3 w-3 shrink-0 text-muted-foreground/70"
                              aria-label={t('settings.sync.provider.secretShort')}
                            />
                          </Tooltip>
                        )}
                      </div>
                      <p
                        className="truncate text-[11px] text-muted-foreground"
                        title={location || kindLabel}
                      >
                        {kindLabel}
                        {location ? ` · ${location}` : ''}
                      </p>
                    </div>

                    <div className="flex shrink-0 items-center gap-0.5">
                      <Tooltip content={t('settings.sync.provider.moveUp')}>
                        <Button
                          variant="ghost"
                          size="icon"
                          className="h-7 w-7"
                          onClick={() => void moveProvider(provider, -1)}
                          disabled={index === 0}
                          aria-label={t('settings.sync.provider.moveUp')}
                        >
                          <ArrowUp className="h-3.5 w-3.5" />
                        </Button>
                      </Tooltip>
                      <Tooltip content={t('settings.sync.provider.moveDown')}>
                        <Button
                          variant="ghost"
                          size="icon"
                          className="h-7 w-7"
                          onClick={() => void moveProvider(provider, 1)}
                          disabled={index === sortedProviders.length - 1}
                          aria-label={t('settings.sync.provider.moveDown')}
                        >
                          <ArrowDown className="h-3.5 w-3.5" />
                        </Button>
                      </Tooltip>
                      <Tooltip content={t('settings.sync.provider.test')}>
                        <Button
                          variant="ghost"
                          size="icon"
                          className="h-7 w-7"
                          onClick={() => void handleTest(provider)}
                          disabled={testing.includes(provider.id)}
                          aria-label={t('settings.sync.provider.test')}
                        >
                          <MorphActionIcon
                            active={testing.includes(provider.id)}
                            busy={RotateCwData}
                            rest={RefreshCwData}
                            className="h-3.5 w-3.5"
                          />
                        </Button>
                      </Tooltip>
                      <Button
                        variant="ghost"
                        size="sm"
                        className="h-7 px-2 text-xs"
                        onClick={() => {
                          setEditing(provider)
                          setDialogOpen(true)
                        }}
                      >
                        {t('settings.sync.provider.edit')}
                      </Button>
                      <Tooltip content={t('settings.sync.provider.delete')}>
                        <Button
                          variant="ghost"
                          size="icon"
                          className="h-7 w-7 text-destructive"
                          onClick={() => void handleDelete(provider)}
                          aria-label={t('settings.sync.provider.delete')}
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </Button>
                      </Tooltip>
                      <span className="mx-1 h-5 w-px bg-border/60" aria-hidden />
                      <Tooltip content={t('settings.sync.provider.enabled')}>
                        <span>
                          <Switch
                            checked={provider.enabled}
                            onCheckedChange={(v) => {
                              void editProvider(provider.id, {
                                name: provider.name,
                                kind: provider.kind,
                                enabled: v === true,
                                order: provider.order,
                                path: provider.path,
                                url: provider.url,
                              }).catch((e) => notify(describeError(e), 'error'))
                            }}
                            aria-label={t('settings.sync.provider.enabled')}
                          />
                        </span>
                      </Tooltip>
                    </div>
                  </div>
                )
              })}
            </div>
          )}
        </SettingSection>
      </TabContent>

      {/* ── 策略 ─────────────────────────────────────────────── */}
      <TabContent activeTab={tab} tabId="policy">
        <SettingSection
          title={t('settings.sync.schedule.title')}
          icon={<RefreshCw className="h-4 w-4" />}
          hint={t('settings.sync.schedule.enabledDesc')}
          action={
            <div className="flex items-center gap-2">
              <span className="text-[11px] text-muted-foreground">
                {autoSyncOn ? t('settings.sync.schedule.on') : t('settings.sync.schedule.off')}
              </span>
              <Switch
                checked={autoSyncOn}
                onCheckedChange={(v) => void patchSchedule('enabled', v === true)}
                aria-label={t('settings.sync.schedule.enabled')}
              />
            </div>
          }
        >
          {/* 关闭时置灰但保持可见、可读：直接隐藏会让用户以为这些选项不存在。
              只有**受自动同步计划驱动**的一组（策略）置灰；「安全策略」与
              「同步模式」手动同步也生效，任何时候都可改 —— 后端
              `req.direction.unwrap_or(cfg.direction)` 与 `skip_saves_while_running`
              在手动路径同样读取。 */}
          <div className={autoSyncOn ? '' : 'opacity-55'}>
            <GroupHeading label={t('settings.sync.schedule.group.policy')} />
            <CompactRow
              label={t('settings.sync.schedule.interval')}
              hint={t('settings.sync.schedule.intervalDesc')}
              control={
                <Select
                  value={String(config?.schedule.intervalMinutes ?? 30)}
                  onChange={(v) => void patchSchedule('intervalMinutes', Number(v))}
                  className="w-32"
                  disabled={!autoSyncOn}
                >
                  {INTERVAL_OPTIONS.map((m) => (
                    <SelectOption key={m} value={String(m)}>
                      {t('settings.sync.schedule.minutes', { count: m })}
                    </SelectOption>
                  ))}
                </Select>
              }
            />
            <CompactRow
              label={t('settings.sync.schedule.onlyWhenChanged')}
              hint={t('settings.sync.schedule.onlyWhenChangedDesc')}
              control={
                <Switch
                  checked={config?.schedule.onlyWhenChanged ?? true}
                  onCheckedChange={(v) => void patchSchedule('onlyWhenChanged', v === true)}
                  disabled={!autoSyncOn}
                />
              }
            />
            <CompactRow
              label={t('settings.sync.schedule.keepSnapshots')}
              hint={t('settings.sync.schedule.keepSnapshotsDesc')}
              control={
                <Select
                  value={String(config?.schedule.keepSnapshots ?? 10)}
                  onChange={(v) => void patchSchedule('keepSnapshots', Number(v))}
                  className="w-24"
                  disabled={!autoSyncOn}
                >
                  {KEEP_OPTIONS.map((n) => (
                    <SelectOption key={n} value={String(n)}>
                      {String(n)}
                    </SelectOption>
                  ))}
                </Select>
              }
            />
          </div>

          <GroupHeading label={t('settings.sync.schedule.group.safety')} />
          <CompactRow
            label={t('settings.sync.schedule.skipRunning')}
            hint={t('settings.sync.schedule.skipRunningDesc')}
            control={
              <Switch
                checked={config?.schedule.skipSavesWhileRunning ?? true}
                onCheckedChange={(v) => void patchSchedule('skipSavesWhileRunning', v === true)}
              />
            }
          />

          <GroupHeading label={t('settings.sync.schedule.group.mode')} />
          <CompactRow
            label={t('settings.sync.direction.title')}
            hint={t('settings.sync.direction.desc')}
            control={
              <Select
                value={config?.direction ?? 'twoWay'}
                onChange={(v) =>
                  void updateSyncSettings({
                    direction: v as 'twoWay' | 'pushOnly' | 'pullOnly',
                  }).catch((e) => notify(describeError(e), 'error'))
                }
                className="w-32"
              >
                <SelectOption value="twoWay">{t('settings.sync.direction.twoWay')}</SelectOption>
                <SelectOption value="pushOnly">
                  {t('settings.sync.direction.pushOnly')}
                </SelectOption>
                <SelectOption value="pullOnly">
                  {t('settings.sync.direction.pullOnly')}
                </SelectOption>
              </Select>
            }
          />
        </SettingSection>
      </TabContent>

      {/* ── 存档 ─────────────────────────────────────────────── */}
      <TabContent activeTab={tab} tabId="saves">
        <SettingSection
          title={t('settings.sync.saves.title')}
          icon={<HardDrive className="h-4 w-4" />}
          hint={t('settings.sync.saves.desc')}
          action={
            <span className="text-[11px] text-muted-foreground">
              {t('settings.sync.saves.headerCount', {
                selected: selectedInstanceIds.size,
                total: instances.length,
              })}
            </span>
          }
        >
          <SaveInstancePicker
            instances={instances}
            selectedIds={selectedInstanceIds}
            onToggle={(id, include) => void toggleInstanceSaves(id, include)}
            onToggleMany={(ids, include) => void toggleInstancesMany(ids, include)}
          />
        </SettingSection>
      </TabContent>

      {/* ── 快照 ─────────────────────────────────────────────── */}
      <TabContent activeTab={tab} tabId="snapshots">
        {snapshotProviderId ? (
          <SettingSection
            title={t('settings.sync.snapshots.section')}
            icon={<History className="h-4 w-4" />}
            action={
              enabledProviders.length > 1 ? (
                <div className="flex items-center gap-2">
                  <Label className="text-[11px] text-muted-foreground">
                    {t('settings.sync.snapshots.provider')}
                  </Label>
                  <Select
                    value={snapshotProviderId}
                    onChange={setSnapshotProviderId}
                    className="w-40"
                  >
                    {enabledProviders.map((p) => (
                      <SelectOption key={p.id} value={p.id}>
                        {p.name}
                      </SelectOption>
                    ))}
                  </Select>
                </div>
              ) : undefined
            }
          >
            <div className="px-4 py-3">
              <SyncSnapshotList
                providerId={snapshotProviderId}
                providerName={providers.find((p) => p.id === snapshotProviderId)?.name ?? ''}
              />
            </div>
          </SettingSection>
        ) : (
          <div className="flex flex-col items-center gap-2 px-6 py-10 text-center">
            <span className="flex h-10 w-10 items-center justify-center rounded-full bg-muted/50">
              <History className="h-5 w-5 text-muted-foreground" />
            </span>
            <p className="max-w-md text-xs text-muted-foreground">
              {t('settings.sync.overview.targetsNone')}
            </p>
          </div>
        )}
      </TabContent>

      <SyncProviderDialog
        open={dialogOpen}
        provider={editing}
        defaultKind={(kinds[0] ?? 'local') as SyncKind}
        busy={saving}
        onCancel={() => {
          setDialogOpen(false)
          setEditing(null)
        }}
        onSubmit={(input) => void handleSubmit(input)}
      />

      <SyncRunDialog
        open={runOpen}
        providerIds={enabledProviders.map((p) => p.id)}
        includeSaves
        onClose={() => {
          setRunOpen(false)
          void loadSyncConfig()
        }}
      />
    </div>
  )
}
