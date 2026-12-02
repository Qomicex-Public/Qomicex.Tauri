// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 设置页「同步与云」分区。
 *
 * 四块，按「先做什么、怎么自动做、同步什么、想回退到哪个版本」排列：
 * 1. 同步目标：用户自建、可并存多个、顺序自定（代码里没有默认 Provider）。
 * 2. 自动同步：拆成同步策略 / 安全策略 / 同步模式三组，便于按意图查找。
 * 3. 存档同步：逐实例显式勾选，默认全关（存档体积大、冲突后果重）。
 * 4. 历史快照：按目标列出，可回滚。
 *
 * 分组内部只用一层容器（`SettingSection` 的卡片），不再嵌套 Card：
 * 组与组之间靠标题间距区分，组内配置组用一条小标题 + 分隔线。
 */
import { useEffect, useMemo, useState } from 'react'
import {
  Cloud,
  HardDrive,
  History,
  Info,
  KeyRound,
  Play,
  Plus,
  RefreshCw,
  Server,
  Trash2,
  TriangleAlert,
} from 'lucide-react'
import { RefreshCw as RefreshCwData, RotateCw as RotateCwData } from 'lucide'
import { Button, Label, Select, SelectOption, Switch, Tooltip, useMessageBox } from './ui'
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

function describeError(e: unknown): string {
  if (e instanceof ApiError) return e.displayMessage
  return e instanceof Error ? e.message : String(e)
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

export default function SyncTab() {
  const { t } = useI18n()
  const { confirm, notify } = useMessageBox()

  const instances = useInstancesStore((s) => s.instances)
  const providers = useSyncStore((s) => s.providers)
  const config = useSyncStore((s) => s.config)
  const error = useSyncStore((s) => s.error)
  const testing = useSyncStore((s) => s.testing)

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
    if (!config) return
    try {
      await updateSyncSettings({ schedule: { ...config.schedule, [key]: value } })
    } catch (e) {
      notify(describeError(e), 'error')
    }
  }

  /**
   * 批量修改实例的存档同步开关。
   *
   * 只改动传入的 id，其余实例保持原样 —— 调用方已经按当前筛选结果算好范围，
   * 这里不能顺手把看不见的实例也重置。
   */
  async function toggleInstancesMany(instanceIds: string[], include: boolean) {
    if (!config) return
    const target = new Set(instanceIds)
    const next = config.instances.map((i) =>
      target.has(i.instanceId) ? { ...i, includeSaves: include } : i,
    )
    const known = new Set(next.map((i) => i.instanceId))
    if (include) {
      for (const id of instanceIds) {
        if (!known.has(id)) next.push({ instanceId: id, includeSaves: true })
      }
    }
    try {
      await updateSyncSettings({ instances: next.filter((i) => i.includeSaves) })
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

  return (
    <div className="flex flex-col gap-5">
      {error && (
        <div className="flex items-start gap-2 rounded-lg border border-destructive/40 bg-destructive/10 p-3">
          <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0 text-destructive" />
          <p className="text-xs text-destructive">{error}</p>
        </div>
      )}

      {/* ── 同步目标 ───────────────────────────────────────────── */}
      <SettingSection
        title={t('settings.sync.providers.title')}
        icon={<Cloud className="h-4 w-4" />}
        hint={t('settings.sync.providers.desc')}
        action={
          <div className="flex items-center gap-1.5">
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
            <Button
              size="sm"
              className="h-7 px-2.5"
              disabled={enabledProviders.length === 0}
              onClick={() => setRunOpen(true)}
            >
              <Play className="mr-1 h-3.5 w-3.5" />
              {t('settings.sync.runNow')}
            </Button>
          </div>
        }
      >
        {noProvider ? (
          <div className="flex flex-col items-center gap-3 px-6 py-10 text-center">
            <span className="flex h-10 w-10 items-center justify-center rounded-full bg-muted/50">
              <Cloud className="h-5 w-5 text-muted-foreground" />
            </span>
            <div className="flex flex-col gap-1">
              <p className="text-sm font-medium">{t('settings.sync.providers.emptyTitle')}</p>
              <p className="max-w-md text-xs text-muted-foreground">
                {t('settings.sync.providers.empty')}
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
                  {/* 图标底板 + 状态点：一眼看出「哪一个是通的」，
                      比在名字后面挂一串文字更快扫读。 */}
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
                        <span aria-hidden className="text-xs">
                          ↑
                        </span>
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
                        <span aria-hidden className="text-xs">
                          ↓
                        </span>
                      </Button>
                    </Tooltip>
                    <Tooltip content={t('settings.sync.provider.test')}>
                      <Button
                        variant="ghost"
                        size="icon"
                        className="h-7 w-7"
                        onClick={() => void handleTest(provider)}
                        disabled={testing === provider.id}
                        aria-label={t('settings.sync.provider.test')}
                      >
                        <MorphActionIcon
                          active={testing === provider.id}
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

      {/* ── 自动同步 ───────────────────────────────────────────── */}
      <SettingSection
        title={t('settings.sync.schedule.title')}
        icon={<RefreshCw className="h-4 w-4" />}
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
            只有**受自动同步计划驱动**的两组（策略、模式）置灰；
            「安全策略」是手动同步也生效的守卫，任何时候都可改。 */}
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

        <div className={autoSyncOn ? '' : 'opacity-55'}>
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
        </div>
      </SettingSection>

      {/* ── 存档同步 ───────────────────────────────────────────── */}
      <SettingSection
        title={t('settings.sync.saves.title')}
        icon={<Cloud className="h-4 w-4" />}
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

      {/* ── 历史快照 ───────────────────────────────────────────── */}
      {snapshotProviderId && (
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
      )}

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
