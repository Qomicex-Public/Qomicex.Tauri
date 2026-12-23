// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState, useRef } from 'react'
import { useParams, useNavigate } from 'react-router-dom'
import { ArrowLeft, Download, Globe, LayoutGrid, Trash2, Undo2, Upload } from 'lucide-react'
import { RotateCw as RotateCwData } from 'lucide'
import { MorphActionIcon } from '../components/MorphActionIcon.tsx'
import { getAccount, deleteAccount } from '../api/account.ts'
import { getSkinProfile, uploadSkin, resetSkin, saveSkinTo, getCapeBlobUrl, getMcCapes, getMcCapeImageUrl, equipMcCape, unequipMcCape, invalidateAvatarCache } from '../api/skin.ts'
import { save } from '@tauri-apps/plugin-dialog'
import { apiUrl, ApiError } from '../api/client.ts'
import { openUrl } from '@tauri-apps/plugin-opener'
import { SkinViewer3D } from '../components/SkinViewer3D.tsx'
import { SkinLibraryDrawer } from '../components/SkinLibraryDrawer.tsx'
import { MicrosoftReauthDialog } from '../components/MicrosoftReauthDialog.tsx'
import { useMessageBox } from '../components/ui'
import { Button, Dialog, DialogHeader, DialogTitle, DialogBody } from '../components/ui'
import { PageShell } from '../components/PageShell.tsx'
import { capeDisplayName } from '../lib/cape-names.ts'
import { useI18n } from '../i18n/index.tsx'
import type { Account, SkinProfile, McCape } from '../types/index.ts'

// 后端 skin 端点已先自动续期；走到这两种错误说明 refresh_token 失效或断网
function isMicrosoftAuthError(e: unknown): boolean {
  return e instanceof ApiError && (e.code === 'TOKEN_EXPIRED' || e.code === 'NETWORK_ERROR')
}

export default function AccountDetail() {
  const { uuid } = useParams<{ uuid: string }>()
  const navigate = useNavigate()
  const { confirm: msgConfirm, notify } = useMessageBox()
  const { t, lang } = useI18n()
  const [account, setAccount] = useState<Account | null>(null)
  const [profile, setProfile] = useState<SkinProfile | null>(null)
  const [loading, setLoading] = useState(true)
  const [showNameTag, setShowNameTag] = useState(true)
  const [showCape, setShowCape] = useState(true)
  const [capeUrl, setCapeUrl] = useState<string | null>(null)
  const [mcCapes, setMcCapes] = useState<McCape[]>([])
  const [capeImages, setCapeImages] = useState<Map<string, string>>(new Map())
  const [capeBusy, setCapeBusy] = useState(false)
  const [capeError, setCapeError] = useState(false)
  const [libraryOpen, setLibraryOpen] = useState(false)
  const [skinVersion, setSkinVersion] = useState(0)
  const [pendingFile, setPendingFile] = useState<File | null>(null)
  const [modelDialogOpen, setModelDialogOpen] = useState(false)
  const [showMicrosoftReauth, setShowMicrosoftReauth] = useState(false)
  const [skinRefreshing, setSkinRefreshing] = useState(false)
  const [detectedModel, setDetectedModel] = useState<{ textureUrl: string; model: 'classic' | 'slim' } | null>(null)
  const [failedTextureUrl, setFailedTextureUrl] = useState<string | null>(null)
  const capeImagesRef = useRef<Map<string, string>>(new Map())
  const capeRequestIdRef = useRef(0)
  const fileRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (!uuid) return
    setLoading(true)
    getAccount(uuid).then((acc) => {
      setAccount(acc)
      setLoading(false)
      getSkinProfile(uuid, acc?.loginMethod ?? 'Microsoft', acc?.serverUrl).then((prof) => setProfile(prof)).catch(() => {})
    }).catch(() => setLoading(false))
  }, [uuid])

  const textureUrl = apiUrl(`/skin/texture/${uuid}?type=${account?.loginMethod ?? 'Microsoft'}${account?.serverUrl ? `&server=${encodeURIComponent(account.serverUrl)}` : ''}&t=${skinVersion}`)

  // 账号或纹理变化后，旧检测结果不再对应当前预览
  useEffect(() => {
    setDetectedModel(null)
    setFailedTextureUrl(null)
  }, [uuid, textureUrl])

  // 披风图源：非微软 → /skin/cape（profile capeUrl）；微软 → mcCapes 的 ACTIVE 披风裁剪图（见下方）。
  useEffect(() => {
    if (!uuid || !account || account.loginMethod === 'Microsoft') return
    let cancelled = false
    getCapeBlobUrl(uuid, account.loginMethod, account.serverUrl).then((url) => {
      if (!cancelled) setCapeUrl(url)
    }).catch(() => {})
    return () => { cancelled = true }
  }, [uuid, account?.loginMethod, account?.serverUrl])

  // 微软披风列表 + 缩略图加载
  async function loadMcCapes() {
    if (!uuid || account?.loginMethod !== 'Microsoft') return
    const requestId = ++capeRequestIdRef.current
    setCapeBusy(true)
    setCapeError(false)
    try {
      const capes = await getMcCapes(uuid)
      if (requestId !== capeRequestIdRef.current) return
      const entries = await Promise.all(
        capes.map(async (c) => [c.id, await getMcCapeImageUrl(uuid, c.id)] as const),
      )
      if (requestId !== capeRequestIdRef.current) {
        for (const [, url] of entries) if (url) URL.revokeObjectURL(url)
        return
      }
      const previous = capeImagesRef.current
      const next = new Map<string, string>()
      let imageFailed = false
      for (const [id, url] of entries) {
        if (url) {
          next.set(id, url)
        } else {
          imageFailed = true
          const previousUrl = previous.get(id)
          if (previousUrl) next.set(id, previousUrl)
        }
      }
      for (const [id, previousUrl] of previous) {
        if (next.get(id) === previousUrl) continue
        URL.revokeObjectURL(previousUrl)
      }
      capeImagesRef.current = next
      setMcCapes(capes)
      setCapeImages(next)
      setCapeError(imageFailed)
    } catch {
      if (requestId !== capeRequestIdRef.current) return
      // 后台刷新失败保留上次成功的披风与预览，不用空列表覆盖；认证提示只在显式操作失败时弹
      setCapeError(true)
    } finally {
      if (requestId === capeRequestIdRef.current) setCapeBusy(false)
    }
  }

  useEffect(() => {
    // 切换账户时让旧请求失效并清掉上一账户的披风快照；同一账户刷新失败才保留
    capeRequestIdRef.current += 1
    setCapeBusy(false)
    setMcCapes([])
    setCapeImages(new Map())
    setCapeError(false)
    loadMcCapes()
  }, [uuid, account?.loginMethod])

  // 卸载时释放披风 blob URL
  useEffect(() => () => {
    capeRequestIdRef.current += 1
    for (const url of capeImagesRef.current.values()) URL.revokeObjectURL(url)
  }, [])

  // 微软：3D viewer 披风源 = 当前 ACTIVE 披风的裁剪图
  const activeCape = mcCapes.find((c) => c.state === 'ACTIVE') ?? null
  useEffect(() => {
    if (!uuid || !account || account.loginMethod !== 'Microsoft') return
    setCapeUrl(activeCape ? (capeImages.get(activeCape.id) ?? null) : null)
  }, [mcCapes, capeImages])

  async function handleCapeToggle(cape: McCape) {
    if (!uuid || capeBusy) return
    setCapeBusy(true)
    try {
      if (cape.state === 'ACTIVE') {
        await unequipMcCape(uuid, cape.id)
        notify(t('accountDetail.capeUnequipped'), 'success')
      } else {
        await equipMcCape(uuid, cape.id)
        notify(t('accountDetail.capeEquipped'), 'success')
      }
      await loadMcCapes()
    } catch (e) {
      if (isMicrosoftAuthError(e)) { setShowMicrosoftReauth(true); return }
      notify(t('accountDetail.capeSwitchFailed'), 'error')
    } finally {
      setCapeBusy(false)
    }
  }

  async function handleSkinRefresh() {
    if (!uuid) return
    setSkinRefreshing(true)
    invalidateAvatarCache()
    const prof = await getSkinProfile(uuid, account?.loginMethod ?? 'Microsoft', account?.serverUrl).catch(() => null)
    setProfile(prof)
    setSkinVersion((v) => v + 1)
    setTimeout(() => setSkinRefreshing(false), 800)
  }

  async function handleSkinUpload(e: React.ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0]
    if (!file || !uuid) return
    setPendingFile(file)
    setModelDialogOpen(true)
    if (fileRef.current) fileRef.current.value = ''
  }

  async function confirmUploadSkin(model: 'slim' | 'classic') {
    if (!pendingFile || !uuid) return
    setModelDialogOpen(false)
    try {
      await uploadSkin(uuid, pendingFile, account?.loginMethod ?? 'Microsoft', account?.serverUrl, model)
      notify(t('accountDetail.skinUploaded'), 'success')
      handleSkinRefresh()
    } catch (e) {
      if (isMicrosoftAuthError(e)) setShowMicrosoftReauth(true)
      else notify(t('accountDetail.skinUploadFailed'), 'error')
    } finally {
      setPendingFile(null)
    }
  }

  async function handleSkinReset() {
    if (!uuid) return
    const ok = await msgConfirm(t('accountDetail.resetSkinConfirm'))
    if (!ok) return
    try {
      await resetSkin(uuid, account?.loginMethod ?? 'Microsoft', account?.serverUrl)
      notify(t('accountDetail.skinReset'), 'success')
      handleSkinRefresh()
    } catch (e) {
      if (isMicrosoftAuthError(e)) { setShowMicrosoftReauth(true); return }
      notify(t('accountDetail.skinResetFailed'), 'error')
    }
  }

  async function handleSkinDownload() {
    if (!uuid) return
    try {
      // Desktop (Tauri): native "另存为" dialog, backend writes the file.
      const dest = await save({ defaultPath: `${account?.name ?? uuid}.png`, filters: [{ name: 'PNG', extensions: ['png'] }] })
      if (!dest) return
      await saveSkinTo(uuid, dest, account?.loginMethod ?? 'Microsoft', account?.serverUrl)
      notify(t('accountDetail.skinSavedTo', { dest }), 'success')
      return
    } catch { /* not in Tauri — fall back to browser download */ }
    try {
      const resp = await fetch(`${textureUrl}&download=1`)
      if (!resp.ok) throw new Error('下载失败')
      const blob = await resp.blob()
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = `${account?.name ?? uuid}.png`
      document.body.appendChild(a)
      a.click()
      document.body.removeChild(a)
      setTimeout(() => URL.revokeObjectURL(url), 1000)
      notify(t('accountDetail.skinDownloaded'), 'success')
    } catch { notify(t('accountDetail.skinDownloadFailed'), 'error') }
  }

  async function handleDelete() {
    if (!uuid) return
    const ok = await msgConfirm(t('accountDetail.deleteAccountConfirm'))
    if (!ok) return
    await deleteAccount(uuid)
    navigate('/accounts')
  }

  if (loading || !account) {
    return <div className="flex flex-1 h-full items-center justify-center overflow-y-auto text-muted-foreground">{t('accountDetail.loading')}</div>
  }

  // 预览：已知模型直传，未知才交给 skinview3d 检测；检测结果只对当前纹理有效
  const previewModel = profile?.model === 'slim' ? 'slim' : profile?.model === 'classic' ? 'classic' : 'auto-detect'
  const currentModel = previewModel === 'auto-detect'
    ? (detectedModel?.textureUrl === textureUrl ? detectedModel.model : null)
    : previewModel
  const skinLoadFailed = failedTextureUrl === textureUrl

  return (
    <PageShell className="page-scroll space-y-6 scroll-fade-mask">
      <div className="flex items-center gap-3">
        <Button variant="ghost" size="icon" onClick={() => navigate('/accounts')}>
          <ArrowLeft className="h-4 w-4" />
        </Button>
        <h1 className="text-2xl font-semibold tracking-tight">{account.name}</h1>
      </div>

      <div className="grid grid-cols-1 gap-6 lg:grid-cols-3">
        <div className="lg:col-span-1">
            <div className="glass-surface flex flex-col items-center gap-3 rounded-xl border bg-card p-6">
              <SkinViewer3D textureUrl={textureUrl} model={previewModel} onModelDetected={(model, url) => { if (url === textureUrl) { setDetectedModel({ textureUrl: url, model }); setFailedTextureUrl(null) } }} onLoadFailed={(url) => { if (url === textureUrl) setFailedTextureUrl(url) }} width={280} height={380} className="rounded-lg" name={account.name} showNameTag={showNameTag} panoramaUrl="/panorama.png" capeUrl={capeUrl} showCape={showCape} />
              {skinLoadFailed && (
                <div data-skin-load-failed className="flex flex-wrap items-center justify-center gap-2 text-xs text-destructive">
                  <span>{t('accountDetail.skinLoadFailed')}</span>
                  <Button data-skin-retry variant="outline" size="sm" onClick={handleSkinRefresh} disabled={skinRefreshing}>
                    <MorphActionIcon active={skinRefreshing} busy={RotateCwData} rest={RotateCwData} className="mr-1 h-3 w-3" /> {t('common.retry')}
                  </Button>
                </div>
              )}
              <div className="flex flex-wrap items-center justify-center gap-4">
                <button onClick={() => setShowNameTag(v => !v)} className={`flex items-center gap-2 text-xs ${showNameTag ? 'text-primary' : 'text-muted-foreground'}`}>
                  <div className={`h-3.5 w-7 rounded-full p-0.5 transition-colors ${showNameTag ? 'bg-primary' : 'bg-input'}`}>
                    <div className={`h-2.5 w-2.5 rounded-full bg-background transition-transform ${showNameTag ? 'translate-x-3' : ''}`} />
                  </div>
                  {t('accountDetail.showNameTag')}
                </button>
                <button onClick={() => setShowCape(v => !v)} disabled={!capeUrl} className={`flex items-center gap-2 text-xs ${showCape && capeUrl ? 'text-primary' : 'text-muted-foreground'} ${!capeUrl ? 'opacity-40' : ''}`}>
                  <div className={`h-3.5 w-7 rounded-full p-0.5 transition-colors ${showCape && capeUrl ? 'bg-primary' : 'bg-input'}`}>
                    <div className={`h-2.5 w-2.5 rounded-full bg-background transition-transform ${showCape && capeUrl ? 'translate-x-3' : ''}`} />
                  </div>
                  {t('accountDetail.showCape')}
                </button>
                <Button variant="ghost" size="sm" onClick={handleSkinDownload} className="text-xs">
                  <Download className="h-3.5 w-3.5" />
                  {t('accountDetail.downloadSkin')}
                </Button>

              </div>
            </div>
        </div>

        <div className="space-y-4 lg:col-span-2">
          <div className="glass-surface rounded-xl border bg-card p-5">
            <h2 className="mb-3 text-sm font-semibold">{t('accountDetail.accountInfo')}</h2>
            <dl className="space-y-2 text-sm">
              <div className="flex justify-between">
                <dt className="text-muted-foreground">{t('accountDetail.name')}</dt>
                <dd>{account.name}</dd>
              </div>
              <div className="flex justify-between">
                <dt className="text-muted-foreground">UUID</dt>
                <dd className="font-mono text-xs">{account.uuid}</dd>
              </div>
              <div className="flex justify-between">
                <dt className="text-muted-foreground">{t('accountDetail.type')}</dt>
                <dd>{account.loginMethod}</dd>
              </div>
              {account.serverUrl && (
                <div className="flex justify-between">
                  <dt className="text-muted-foreground">{t('accountDetail.authServer')}</dt>
                  <dd className="text-xs">{account.serverUrl}</dd>
                </div>
              )}
              {profile && (
                <>
                  <div className="flex justify-between">
                    <dt className="text-muted-foreground">{t('accountDetail.skinModel')}</dt>
                    <dd>{profile.model === 'slim' ? t('accountDetail.slim') : t('accountDetail.classic')}</dd>
                  </div>
                  {account.loginMethod === 'Microsoft' ? (
                    <div className="flex justify-between">
                      <dt className="text-muted-foreground">{t('accountDetail.cape')}</dt>
                      <dd>{activeCape ? capeDisplayName(activeCape.id, activeCape.alias, lang) : t('accountDetail.none')}</dd>
                    </div>
                  ) : profile.capeUrl ? (
                    <div className="flex justify-between">
                      <dt className="text-muted-foreground">{t('accountDetail.cape')}</dt>
                      <dd>{t('accountDetail.hasSkin')}</dd>
                    </div>
                  ) : null}
                </>
              )}
            </dl>
          </div>

          <div className="flex gap-2 flex-wrap">
            <Button variant="outline" size="sm" onClick={handleSkinRefresh}>
              <MorphActionIcon active={skinRefreshing} busy={RotateCwData} rest={RotateCwData} className="mr-1 h-3 w-3" /> {t('accountDetail.refreshSkin')}
            </Button>
            <Button
              variant="outline"
              size="sm"
              data-skin-library-open
              onClick={() => setLibraryOpen(true)}
            >
              <LayoutGrid className="mr-1 h-3 w-3" /> {t('accountDetail.skinLibrary')}
            </Button>
            {(account.loginMethod === 'Microsoft' || account.loginMethod === 'Offline') && (
              <>
                <input ref={fileRef} type="file" accept="image/png" className="hidden" onChange={handleSkinUpload} />
                <Button variant="outline" size="sm" onClick={() => fileRef.current?.click()}>
                  <Upload className="mr-1 h-3 w-3" /> {t('accountDetail.uploadSkin')}
                </Button>
                <Dialog open={modelDialogOpen} onClose={() => setModelDialogOpen(false)} className="max-w-sm">
                  <DialogHeader onClose={() => setModelDialogOpen(false)}>
                    <DialogTitle>{t('accountDetail.chooseArmModel')}</DialogTitle>
                  </DialogHeader>
                  <DialogBody>
                    {pendingFile && (
                      <img src={URL.createObjectURL(pendingFile)} alt={t('accountDetail.skinPreview')} className="mx-auto h-28 w-28 object-contain rounded-md border" />
                    )}
                    <div className="mt-4 grid grid-cols-2 gap-3">
                      <Button variant="outline" onClick={() => confirmUploadSkin('classic')}>{t('accountDetail.classicArm')}</Button>
                      <Button variant="outline" onClick={() => confirmUploadSkin('slim')}>{t('accountDetail.slimArm')}</Button>
                    </div>
                  </DialogBody>
                </Dialog>
                {profile?.skinSource === 'local' && (
                  <Button variant="outline" size="sm" onClick={handleSkinReset}>
                    <Undo2 className="mr-1 h-3 w-3" /> {t('accountDetail.resetSkin')}
                  </Button>
                )}
              </>
            )}
            {account.loginMethod !== 'Microsoft' && account.loginMethod !== 'Offline' && account.serverUrl && (
              <Button variant="outline" size="sm" onClick={() => { const url = new URL(account.serverUrl!).origin; openUrl(url).catch(() => window.open(url, '_blank')) }}>
                <Globe className="mr-1 h-3 w-3" /> {t('accountDetail.goToSkinSite')}
              </Button>
            )}
            <Button variant="destructive" size="sm" onClick={handleDelete}>
              <Trash2 className="mr-1 h-3 w-3" /> {t('accountDetail.deleteAccount')}
            </Button>
          </div>
        </div>
      </div>
      <SkinLibraryDrawer
        open={libraryOpen}
        onClose={() => setLibraryOpen(false)}
        account={account}
        currentTextureUrl={textureUrl}
        currentModel={currentModel}
        onApplied={handleSkinRefresh}
        mcCapes={mcCapes}
        capeImages={capeImages}
        capeBusy={capeBusy}
        capeError={capeError}
        onCapeTabOpen={() => { void loadMcCapes() }}
        onCapeToggle={handleCapeToggle}
      />
      <MicrosoftReauthDialog
        open={showMicrosoftReauth}
        onClose={() => setShowMicrosoftReauth(false)}
        expiredAccountUuid={uuid}
      />
    </PageShell>
  )
}
