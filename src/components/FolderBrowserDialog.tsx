// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { Folder, File, ArrowUp, RotateCw } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Button, Dialog, DialogBody, DialogFooter, DialogHeader, DialogTitle } from './ui'
import { CopyActionIcon } from './CopyActionIcon.tsx'
import { useFolderBrowserStore } from '../stores/folderBrowserStore.ts'
import { useI18n } from '../i18n/index.tsx'

export function FolderBrowserDialog() {
  const { t } = useI18n()
  const { open, path, parent, entries, loading, error, openAt, reload, close } = useFolderBrowserStore()
  const [copied, setCopied] = useState(false)

  useEffect(() => {
    if (!copied) return
    const timer = window.setTimeout(() => setCopied(false), 1500)
    return () => window.clearTimeout(timer)
  }, [copied])

  async function copyPath() {
    if (loading || !path) return
    try {
      await navigator.clipboard.writeText(path)
      setCopied(true)
    } catch {
      // clipboard unavailable
    }
  }

  return (
    <Dialog open={open} onClose={close} className="max-w-lg">
      <DialogHeader onClose={close}>
        <DialogTitle>{t('instances.folderBrowserTitle')}</DialogTitle>
      </DialogHeader>
      <DialogBody className="space-y-3">
        <div className="flex items-center gap-1.5">
          <Button
            size="icon"
            variant="ghost"
            className="h-8 w-8 shrink-0"
            disabled={!parent || loading}
            onClick={() => parent && void openAt(parent)}
            aria-label={t('instances.folderBrowserParent')}
          >
            <ArrowUp className="h-4 w-4" />
          </Button>
          <div className="min-w-0 flex-1 truncate rounded-md border border-border bg-muted/40 px-2.5 py-1.5 text-xs text-muted-foreground" title={path}>
            {path || '-'}
          </div>
          <Button size="icon" variant="ghost" className="h-8 w-8 shrink-0" onClick={() => void reload()} disabled={loading} aria-label={t('instances.folderBrowserRefresh')}>
            <RotateCw className="h-3.5 w-3.5" />
          </Button>
        </div>
        <div className="max-h-[55vh] min-h-[180px] overflow-y-auto rounded-lg border border-border bg-background/50 p-1">
          {loading ? (
            <p className="py-8 text-center text-xs text-muted-foreground">{t('instances.folderBrowserLoading')}</p>
          ) : error ? (
            <p className="py-8 text-center text-xs text-destructive">{error}</p>
          ) : entries.length === 0 ? (
            <p className="py-8 text-center text-xs text-muted-foreground">{t('instances.folderBrowserEmpty')}</p>
          ) : (
            entries.map((entry) => (
              <button
                key={entry.path}
                type="button"
                disabled={!entry.isDir}
                onClick={() => { if (entry.isDir) void openAt(entry.path) }}
                className="flex w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-sm transition-colors enabled:hover:bg-accent disabled:cursor-default"
              >
                {entry.isDir ? (
                  <Folder className="h-4 w-4 shrink-0 text-muted-foreground" />
                ) : (
                  <File className="h-4 w-4 shrink-0 text-muted-foreground/60" />
                )}
                <span className="min-w-0 flex-1 truncate">{entry.name}</span>
                {entry.isDir && <span className="text-xs text-muted-foreground">›</span>}
              </button>
            ))
          )}
        </div>
      </DialogBody>
      <DialogFooter>
        <Button variant="ghost" onClick={() => void copyPath()} disabled={loading || !path}>
          <CopyActionIcon copied={copied} className="mr-2 h-4 w-4" />
          {copied ? t('common.copied') : t('instances.folderBrowserCopyPath')}
        </Button>
        <Button onClick={close}>{t('common.close')}</Button>
      </DialogFooter>
    </Dialog>
  )
}
