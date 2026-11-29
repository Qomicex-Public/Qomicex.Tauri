// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 同步目标的新建/编辑对话框。
 *
 * 凭据字段是「只写」的：打开编辑时不回填任何明文（后端只给掩码），
 * 留空表示保持原凭据不变，勾「清除凭据」才会删掉。
 */
import { useEffect, useState } from 'react'
import { FolderOpen } from 'lucide-react'
import {
  Button,
  Checkbox,
  Dialog,
  DialogBody,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  Label,
  Select,
  SelectOption,
} from './ui'
import { useI18n } from '../i18n/index.tsx'
import type { SyncKind, SyncProvider, SyncProviderInput, SyncSecretInput } from '../api/sync.ts'

interface Props {
  open: boolean
  /** 编辑时的原记录；新建时为 null。 */
  provider: SyncProvider | null
  /** 新建时的默认类型。 */
  defaultKind?: SyncKind
  busy?: boolean
  onCancel: () => void
  onSubmit: (input: SyncProviderInput) => void
}

export function SyncProviderDialog({
  open,
  provider,
  defaultKind = 'local',
  busy,
  onCancel,
  onSubmit,
}: Props) {
  const { t } = useI18n()
  const editing = provider !== null

  const [name, setName] = useState('')
  const [kind, setKind] = useState<SyncKind>(defaultKind)
  const [enabled, setEnabled] = useState(true)
  const [path, setPath] = useState('')
  const [url, setUrl] = useState('')
  const [user, setUser] = useState('')
  const [password, setPassword] = useState('')
  const [bearer, setBearer] = useState('')
  const [clearSecret, setClearSecret] = useState(false)
  const [error, setError] = useState<string | null>(null)

  // 每次打开都重置：同一个对话框在「新建」与「编辑」之间复用时，
  // 残留的上一次输入很容易被误提交到另一条记录上。
  useEffect(() => {
    if (!open) return
    setName(provider?.name ?? '')
    setKind(provider?.kind ?? defaultKind)
    setEnabled(provider?.enabled ?? true)
    setPath(provider?.path ?? '')
    setUrl(provider?.url ?? '')
    setUser('')
    setPassword('')
    setBearer('')
    setClearSecret(false)
    setError(null)
  }, [open, provider, defaultKind])

  async function pickDirectory() {
    const { open: openDialog } = await import('@tauri-apps/plugin-dialog')
    const picked = await openDialog({ directory: true, multiple: false })
    if (typeof picked === 'string') setPath(picked)
  }

  function submit() {
    if (!name.trim()) {
      setError(t('settings.sync.provider.nameRequired'))
      return
    }
    if (kind === 'local' && !path.trim()) {
      setError(t('settings.sync.provider.pathRequired'))
      return
    }
    if (kind === 'webdav' && !url.trim()) {
      setError(t('settings.sync.provider.urlRequired'))
      return
    }

    // 编辑既有目标时，只填新密码不能丢掉已保存的用户名：
    // 后端 `secrets::set` 是整条替换，缺用户名会让 Basic 认证直接失效。
    // 因此把「服务端已存的用户名」作为默认值带上（用户改了就用新值）。
    const secret: SyncSecretInput = {}
    const savedUser = provider?.secret?.user?.trim() ?? ''
    const effectiveUser = user.trim() || savedUser
    if (effectiveUser) secret.user = effectiveUser
    if (password) secret.password = password
    if (bearer.trim()) secret.bearer = bearer.trim()
    // 三种情况要提交凭据：填了密码、填了令牌、或者用户名被改动过。
    // 只看密码/令牌的话，「只改用户名」会被静默丢弃。
    const userChanged = Boolean(user.trim()) && user.trim() !== savedUser
    const hasSecretInput = userChanged || Boolean(password) || Boolean(bearer.trim())

    onSubmit({
      name: name.trim(),
      kind,
      enabled,
      order: provider?.order ?? 0,
      path: kind === 'local' ? path.trim() : undefined,
      url: kind === 'webdav' ? url.trim() : undefined,
      secret: hasSecretInput ? secret : undefined,
      clearSecret: clearSecret || undefined,
    })
  }

  return (
    <Dialog open={open} onClose={onCancel}>
      <DialogHeader>
        <DialogTitle>
          {editing ? t('settings.sync.provider.editTitle') : t('settings.sync.provider.addTitle')}
        </DialogTitle>
      </DialogHeader>
      <DialogBody className="flex flex-col gap-4">
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="sync-provider-name">{t('settings.sync.provider.name')}</Label>
          <Input
            id="sync-provider-name"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={t('settings.sync.provider.namePlaceholder')}
          />
        </div>

        <div className="flex flex-col gap-1.5">
          <Label>{t('settings.sync.provider.kind')}</Label>
          <Select
            value={kind}
            onChange={(v) => setKind(v as SyncKind)}
            /* 类型不可变更：目录/凭据语义完全不同，改类型应删掉重建。 */
            disabled={editing}
          >
            <SelectOption value="local">{t('settings.sync.kind.local')}</SelectOption>
            <SelectOption value="webdav">{t('settings.sync.kind.webdav')}</SelectOption>
          </Select>
          {editing && (
            <p className="text-xs text-muted-foreground">
              {t('settings.sync.provider.kindLocked')}
            </p>
          )}
        </div>

        {kind === 'local' ? (
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="sync-provider-path">{t('settings.sync.provider.path')}</Label>
            <div className="flex items-center gap-2">
              <Input
                id="sync-provider-path"
                value={path}
                onChange={(e) => setPath(e.target.value)}
                className="font-mono text-xs"
                placeholder={t('settings.sync.provider.pathPlaceholder')}
              />
              <Button
                variant="outline"
                size="icon"
                className="h-9 w-9 shrink-0"
                onClick={() => void pickDirectory()}
              >
                <FolderOpen className="h-3.5 w-3.5" />
              </Button>
            </div>
          </div>
        ) : (
          <>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="sync-provider-url">{t('settings.sync.provider.url')}</Label>
              <Input
                id="sync-provider-url"
                value={url}
                onChange={(e) => setUrl(e.target.value)}
                className="font-mono text-xs"
                placeholder="https://dav.example.com/dav/qomicex/"
              />
              <p className="text-xs text-muted-foreground">{t('settings.sync.provider.urlHint')}</p>
            </div>

            <div className="flex flex-col gap-1.5">
              <Label htmlFor="sync-provider-user">{t('settings.sync.provider.user')}</Label>
              <Input
                id="sync-provider-user"
                value={user}
                onChange={(e) => setUser(e.target.value)}
                autoComplete="off"
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="sync-provider-password">{t('settings.sync.provider.password')}</Label>
              <Input
                id="sync-provider-password"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete="new-password"
                placeholder={
                  provider?.hasSecret ? t('settings.sync.provider.passwordKeep') : undefined
                }
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="sync-provider-bearer">{t('settings.sync.provider.bearer')}</Label>
              <Input
                id="sync-provider-bearer"
                type="password"
                value={bearer}
                onChange={(e) => setBearer(e.target.value)}
                autoComplete="new-password"
                placeholder={
                  provider?.hasSecret ? t('settings.sync.provider.passwordKeep') : undefined
                }
              />
              <p className="text-xs text-muted-foreground">
                {t('settings.sync.provider.bearerHint')}
              </p>
            </div>
          </>
        )}

        <label className="flex cursor-pointer items-center gap-2">
          <Checkbox checked={enabled} onCheckedChange={(c) => setEnabled(c === true)} />
          <span className="text-sm">{t('settings.sync.provider.enabled')}</span>
        </label>

        {editing && provider?.hasSecret && (
          <label className="flex cursor-pointer items-center gap-2">
            <Checkbox checked={clearSecret} onCheckedChange={(c) => setClearSecret(c === true)} />
            <span className="text-sm text-destructive">
              {t('settings.sync.provider.clearSecret')}
            </span>
          </label>
        )}

        {error && <p className="text-xs text-destructive">{error}</p>}
      </DialogBody>
      <DialogFooter>
        <Button variant="ghost" onClick={onCancel} disabled={busy}>
          {t('common.cancel')}
        </Button>
        <Button onClick={submit} disabled={busy}>
          {t('common.save')}
        </Button>
      </DialogFooter>
    </Dialog>
  )
}
