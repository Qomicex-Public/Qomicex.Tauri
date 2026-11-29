// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 设置页「同步与云」分区。
 *
 * 三块：
 * 1. 同步目标：用户自建、可并存多个、顺序自定（代码里没有默认 Provider）。
 * 2. 自动化：间隔、仅变化时同步、运行中跳过存档、保留快照数。
 * 3. 历史快照：按目标列出，可回滚。
 *
 * 存档同步是**逐实例显式勾选**的，默认全部关闭 —— 存档体积大、
 * 冲突后果重，不能默认替用户决定。
 */
import { useEffect, useMemo, useState } from 'react'
import { Cloud, Play, Plus, RefreshCw, Trash2, TriangleAlert } from 'lucide-react'
import { RefreshCw as RefreshCwData, RotateCw as RotateCwData } from 'lucide'
import { Button, Checkbox, Label, Select, SelectOption, Switch, Tooltip, useMessageBox } from './ui'
import { MorphActionIcon } from './MorphActionIcon.tsx'
import { SettingRow, SettingSection } from './settings/SettingRow.tsx'
import { useI18n } from '../i18n/index.tsx'
import { ApiError } from '../api/client.ts'
import type { SyncProviderInput, SyncKind, SyncProvider } from '../api/sync.ts'
import {
  addProvider,
  editProvider,
  isSavesSynced,
  loadSyncConfig,
  removeProvider,
  testSyncProvider,
  updateSyncSettings,
  useSyncStore,
} from '../stores/syncStore.ts'
import { SyncProviderDialog } from './SyncProviderDialog.tsx'
import { SyncRunDialog } from './SyncRunDialog.tsx'
import { SyncSnapshotList } from './SyncSnapshotList.tsx'
import { useInstancesStore } from '../stores/instancesStore.ts'

/** 间隔选项（分钟）。与后端 `ScheduleConfig::clamp` 的 5~1440 对齐。 */
const INTERVAL_OPTIONS = [5, 15, 30, 60, 180, 360, 720, 1440] as const
const KEEP_OPTIONS = [3, 5, 10, 20, 50] as const

function describeError(e: unknown): string {
  if (e instanceof ApiError) return e.displayMessage
  return e instanceof Error ? e.message : String(e)
}

export default function SyncTab() {
  const { t } = useI18n()
  const { confirm, notify } = useMessageBox()

  const instances = useInstancesStore((s) => s.instances)
  const providers = useSyncStore((s) => s.providers)
  const config = useSyncStore((s) => s.config)
  const loading = useSyncStore((s) => s.loading)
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

  async function toggleInstanceSaves(instanceId: string, include: boolean) {
    if (!config) return
    const next = [...config.instances]
    const idx = next.findIndex((i) => i.instanceId === instanceId)
    if (idx >= 0) next[idx] = { ...next[idx], includeSaves: include }
    else if (include) next.push({ instanceId, includeSaves: true })
    try {
      await updateSyncSettings({
        instances: next.filter((i) => i.includeSaves || i.instanceId !== instanceId),
      })
    } catch (e) {
      notify(describeError(e), 'error')
    }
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

  return (
    <div className="flex flex-col gap-4">
      {error && (
        <div className="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 p-3">
          <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0 text-destructive" />
          <p className="text-xs text-destructive">{error}</p>
        </div>
      )}

      <SettingSection
        title={t('settings.sync.providers.title')}
        icon={<Cloud className="h-4 w-4" />}
      >
        <p className="px-4 pb-2 text-xs text-muted-foreground">
          {t('settings.sync.providers.desc')}
        </p>

        {providers.length === 0 && !loading && (
          <p className="px-4 pb-3 text-xs text-muted-foreground">
            {t('settings.sync.providers.empty')}
          </p>
        )}

        {[...providers]
          .sort((a, b) => a.order - b.order)
          .map((provider) => (
            <SettingRow
              key={provider.id}
              label={`${provider.name}（${t(`settings.sync.kind.${provider.kind}`)}${provider.hasSecret ? ` · ${t('settings.sync.provider.secretSet')}` : ''}）`}
              description={provider.kind === 'local' ? (provider.path ?? '') : (provider.url ?? '')}
              control={
                <div className="flex items-center gap-1.5">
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
                  />
                  <Tooltip content={t('settings.sync.provider.moveUp')}>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      onClick={() => void moveProvider(provider, -1)}
                      disabled={provider.order === 0}
                    >
                      ↑
                    </Button>
                  </Tooltip>
                  <Tooltip content={t('settings.sync.provider.moveDown')}>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      onClick={() => void moveProvider(provider, 1)}
                    >
                      ↓
                    </Button>
                  </Tooltip>
                  <Tooltip content={t('settings.sync.provider.test')}>
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={() => void handleTest(provider)}
                      disabled={testing === provider.id}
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
                    variant="outline"
                    size="sm"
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
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </Button>
                  </Tooltip>
                </div>
              }
            />
          ))}

        <div className="flex items-center gap-2 px-4 py-3">
          <Button
            size="sm"
            variant="outline"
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
            disabled={enabledProviders.length === 0}
            onClick={() => setRunOpen(true)}
          >
            <Play className="mr-1 h-3.5 w-3.5" />
            {t('settings.sync.runNow')}
          </Button>
        </div>
      </SettingSection>

      <SettingSection
        title={t('settings.sync.schedule.title')}
        icon={<RefreshCw className="h-4 w-4" />}
      >
        <SettingRow
          label={t('settings.sync.schedule.enabled')}
          description={t('settings.sync.schedule.enabledDesc')}
          control={
            <Switch
              checked={config?.schedule.enabled ?? false}
              onCheckedChange={(v) => void patchSchedule('enabled', v === true)}
            />
          }
        />
        <SettingRow
          label={t('settings.sync.schedule.interval')}
          description={t('settings.sync.schedule.intervalDesc')}
          control={
            <Select
              value={String(config?.schedule.intervalMinutes ?? 30)}
              onChange={(v) => void patchSchedule('intervalMinutes', Number(v))}
              className="w-36"
            >
              {INTERVAL_OPTIONS.map((m) => (
                <SelectOption key={m} value={String(m)}>
                  {t('settings.sync.schedule.minutes', { count: m })}
                </SelectOption>
              ))}
            </Select>
          }
        />
        <SettingRow
          label={t('settings.sync.schedule.onlyWhenChanged')}
          description={t('settings.sync.schedule.onlyWhenChangedDesc')}
          control={
            <Switch
              checked={config?.schedule.onlyWhenChanged ?? true}
              onCheckedChange={(v) => void patchSchedule('onlyWhenChanged', v === true)}
            />
          }
        />
        <SettingRow
          label={t('settings.sync.schedule.skipRunning')}
          description={t('settings.sync.schedule.skipRunningDesc')}
          control={
            <Switch
              checked={config?.schedule.skipSavesWhileRunning ?? true}
              onCheckedChange={(v) => void patchSchedule('skipSavesWhileRunning', v === true)}
            />
          }
        />
        <SettingRow
          label={t('settings.sync.schedule.keepSnapshots')}
          description={t('settings.sync.schedule.keepSnapshotsDesc')}
          control={
            <Select
              value={String(config?.schedule.keepSnapshots ?? 10)}
              onChange={(v) => void patchSchedule('keepSnapshots', Number(v))}
              className="w-28"
            >
              {KEEP_OPTIONS.map((n) => (
                <SelectOption key={n} value={String(n)}>
                  {String(n)}
                </SelectOption>
              ))}
            </Select>
          }
        />
        <SettingRow
          label={t('settings.sync.direction.title')}
          description={t('settings.sync.direction.desc')}
          control={
            <Select
              value={config?.direction ?? 'twoWay'}
              onChange={(v) =>
                void updateSyncSettings({
                  direction: v as 'twoWay' | 'pushOnly' | 'pullOnly',
                }).catch((e) => notify(describeError(e), 'error'))
              }
              className="w-40"
            >
              <SelectOption value="twoWay">{t('settings.sync.direction.twoWay')}</SelectOption>
              <SelectOption value="pushOnly">{t('settings.sync.direction.pushOnly')}</SelectOption>
              <SelectOption value="pullOnly">{t('settings.sync.direction.pullOnly')}</SelectOption>
            </Select>
          }
        />
      </SettingSection>

      <SettingSection title={t('settings.sync.saves.title')} icon={<Cloud className="h-4 w-4" />}>
        <p className="px-4 pb-2 text-xs text-muted-foreground">{t('settings.sync.saves.desc')}</p>
        {instances.length === 0 && (
          <p className="px-4 pb-3 text-xs text-muted-foreground">
            {t('settings.sync.saves.noInstances')}
          </p>
        )}
        {instances.map((inst) => (
          <SettingRow
            key={inst.id}
            label={inst.name}
            description={t('settings.sync.saves.instanceDesc')}
            control={
              <Checkbox
                checked={isSavesSynced(config?.instances, inst.id)}
                onCheckedChange={(c) => void toggleInstanceSaves(inst.id, c === true)}
              />
            }
          />
        ))}
      </SettingSection>

      {snapshotProviderId && (
        <SettingSection
          title={t('settings.sync.snapshots.section')}
          icon={<RefreshCw className="h-4 w-4" />}
        >
          <div className="px-4 py-3">
            {enabledProviders.length > 1 && (
              <div className="mb-3 flex items-center gap-2">
                <Label className="text-xs text-muted-foreground">
                  {t('settings.sync.snapshots.provider')}
                </Label>
                <Select
                  value={snapshotProviderId}
                  onChange={setSnapshotProviderId}
                  className="w-48"
                >
                  {enabledProviders.map((p) => (
                    <SelectOption key={p.id} value={p.id}>
                      {p.name}
                    </SelectOption>
                  ))}
                </Select>
              </div>
            )}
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
