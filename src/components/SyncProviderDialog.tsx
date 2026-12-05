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
    if (kind === 'webdav') {
      const raw = url.trim()
      if (!raw) {
        setError(t('settings.sync.provider.urlRequired'))
        return
      }
      // 与服务端同口径提前拦：只接受 http/https，且不接受地址里内嵌凭据。
      let parsed: URL | null
      try {
        parsed = new URL(raw)
      } catch {
        parsed = null
      }
      if (!parsed || !/^https?:$/.test(parsed.protocol) || !parsed.hostname) {
        setError(t('settings.sync.provider.urlInvalid'))
        return
      }
      if (parsed.username || parsed.password) {
        setError(t('settings.sync.provider.urlHasCredentials'))
        return
      }
      // 与后端同口径：只看**本次提交**的凭据字段（`sync.rs` 的 `has_secret`）。
      // 早先这里还并上「已存有凭据」，于是编辑一个已有 http 目标时哪怕只改名称
      // 也会被这条拦下 —— 用户除删除外无法做任何修改，而后端本来会放行。
      const sendingSecret = Boolean(bearer.trim()) || Boolean(password) || Boolean(user.trim())
      if (parsed.protocol === 'http:' && sendingSecret) {
        setError(t('settings.sync.provider.urlPlaintext'))
        return
      }
    }

    // 后端按字段合并：只覆盖本次提供的字段，未提供的保留原值。
    // 因此这里只提交用户**真的填了**的字段，不要为了「保留用户名」而把
    // 后端存的用户名回填再送回去（那等于把凭据明文在链路里多传一遍）。
    const secret: SyncSecretInput = {}
    if (user.trim()) secret.user = user.trim()
    if (password) secret.password = password
    if (bearer.trim()) secret.bearer = bearer.trim()
    const hasSecretInput = Object.keys(secret).length > 0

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
