// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from 'react'
import { Check, Download, Loader2, RotateCw } from 'lucide-react'
import { Badge, Button, Dialog, DialogBody, DialogFooter, DialogHeader, DialogTitle } from './ui'
import { listRenderers, downloadRenderer, rendererLabel, saveInstalledRenderer } from '../api/renderers.ts'
import type { InstalledRenderer, RendererPackage } from '../api/renderers.ts'
import { ApiError } from '../api/client.ts'
import { useI18n } from '../i18n/index.tsx'

// 清单接口失败时后端只返回插件渲染器（MobileGlues），补一个默认渲染器兜底，
// 保证装了 MobileGlues 后仍能主动下载/切回 ng-gl4es。
const FALLBACK_RENDERER: RendererPackage = {
  renderer: 'ng-gl4es',
  version: '',
  abi: '',
  files: [],
  env: {},
  license: { name: 'MIT', url: 'https://github.com/BZLZHH/NG-GL4ES' },
}

interface Props {
  open: boolean
  onClose: () => void
  currentId: string
  installedRenderers: Record<string, InstalledRenderer>
  onInstalled: (installed: InstalledRenderer) => void
  onSelect: (id: string) => void
}

export default function RendererDownloadDialog({
  open,
  onClose,
  currentId,
  installedRenderers,
  onInstalled,
  onSelect,
}: Props) {
  const { t } = useI18n()
  const [list, setList] = useState<RendererPackage[]>([])
  const [loading, setLoading] = useState(false)
  const [downloading, setDownloading] = useState<string | null>(null)
  const [error, setError] = useState('')
  const loadSeqRef = useRef(0)

  const load = useCallback(async () => {
    const seq = ++loadSeqRef.current
    setLoading(true)
    try {
      const items = await listRenderers()
      if (seq !== loadSeqRef.current) return
      setList(items.some((p) => p.renderer === FALLBACK_RENDERER.renderer) ? items : [...items, FALLBACK_RENDERER])
    } catch {
      if (seq !== loadSeqRef.current) return
      setList([FALLBACK_RENDERER])
    } finally {
      if (seq === loadSeqRef.current) setLoading(false)
    }
  }, [])

  useEffect(() => {
    if (!open) return
    setError('')
    void load()
    return () => {
      loadSeqRef.current += 1
    }
  }, [open, load])

  async function handleDownload(pkg: RendererPackage, force: boolean) {
    if (downloading) return
    setDownloading(pkg.renderer)
    setError('')
    try {
      const result = await downloadRenderer(pkg.renderer, force)
      const installed: InstalledRenderer = {
        renderer: pkg.renderer,
        version: result.version,
        abi: pkg.abi,
        license: result.license,
      }
      saveInstalledRenderer(installed)
      onInstalled(installed)
    } catch (e) {
      const message = e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : String(e)
      setError(`${rendererLabel(pkg.renderer)}: ${message}`)
    } finally {
      setDownloading(null)
    }
  }

  function isInstalled(pkg: RendererPackage): boolean {
    return !!pkg.plugin || !!installedRenderers[pkg.renderer]
  }

  return (
    <Dialog open={open} onClose={onClose}>
      <DialogHeader>
        <DialogTitle>
          <Download className="mr-2 inline h-4 w-4 text-muted-foreground" />
          {t('settings.androidRenderer.downloadTitle')}
        </DialogTitle>
      </DialogHeader>
      <DialogBody className="space-y-3">
        <div className="flex items-start justify-between gap-2">
          <p className="text-xs text-muted-foreground">{t('settings.androidRenderer.downloadDesc')}</p>
          <Button
            size="sm"
            variant="ghost"
            className="h-6 shrink-0 gap-1 px-2 text-xs"
            disabled={loading}
            onClick={() => void load()}
          >
            <RotateCw className={`h-3 w-3 ${loading ? 'animate-spin' : ''}`} />
            {t('common.refresh')}
          </Button>
        </div>
        {loading ? (
          <div className="flex items-center gap-2 py-6 text-sm text-muted-foreground">
            <Loader2 className="h-4 w-4 animate-spin" />
            {t('common.loading')}
          </div>
        ) : list.length === 0 ? (
          <p className="py-4 text-sm text-muted-foreground">{t('settings.androidRenderer.downloadEmpty')}</p>
        ) : (
          <div className="space-y-2">
            {list.map((pkg) => {
              const installed = isInstalled(pkg)
              const downloadingThis = downloading === pkg.renderer
              return (
                <div key={pkg.renderer} className="flex items-center gap-3 rounded-lg border border-border/70 bg-background/60 p-3">
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-sm font-medium">{rendererLabel(pkg.renderer)}</span>
                      {pkg.version && <span className="text-xs text-muted-foreground">{pkg.version}</span>}
                      {pkg.abi && <span className="text-[10px] uppercase text-muted-foreground">{pkg.abi}</span>}
                      {pkg.plugin && <Badge variant="secondary" className="h-4 px-1.5 text-[10px]">{t('settings.androidRenderer.downloadPluginInstalled')}</Badge>}
                      {installed && !pkg.plugin && <Badge variant="secondary" className="h-4 px-1.5 text-[10px]">{t('settings.androidRenderer.downloadInstalled')}</Badge>}
                    </div>
                    <div className="text-[11px] text-muted-foreground">
                      {pkg.license.name} · {pkg.license.url}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1.5">
                    {installed && currentId !== pkg.renderer && (
                      <Button size="sm" variant="outline" onClick={() => onSelect(pkg.renderer)}>
                        <Check className="mr-1 h-3.5 w-3.5" />
                        {t('settings.androidRenderer.downloadUse')}
                      </Button>
                    )}
                    {!pkg.plugin && (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={!!downloading}
                        onClick={() => void handleDownload(pkg, installed)}
                      >
                        {downloadingThis ? (
                          <Loader2 className="mr-1 h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <Download className="mr-1 h-3.5 w-3.5" />
                        )}
                        {downloadingThis
                          ? t('settings.androidRenderer.downloadDownloading')
                          : installed
                            ? t('settings.androidRenderer.downloadRedownload')
                            : t('settings.androidRenderer.download')}
                      </Button>
                    )}
                  </div>
                </div>
              )
            })}
          </div>
        )}
        {error && <p className="text-xs text-destructive break-all">{error}</p>}
      </DialogBody>
      <DialogFooter>
        <Button variant="outline" size="sm" onClick={onClose}>{t('common.close')}</Button>
      </DialogFooter>
    </Dialog>
  )
}
