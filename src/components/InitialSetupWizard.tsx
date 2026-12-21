// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useMemo, useState, useCallback } from 'react'
import { Button } from './ui'
import { useMessageBox } from './ui'
import { Input } from './ui'
import { Label } from './ui'
import { Select, SelectOption, Switch } from './ui'
import { useI18n } from '../i18n/index.tsx'
import { LANGS } from '../i18n/lang.ts'
import type { LangChoice } from '../i18n/lang.ts'
import { cn } from '../lib/utils.ts'
import { memoryAutoMb, memorySliderMax, MEMORY_MIN_MB, MEMORY_STEP_MB } from '../lib/memory.ts'
import { saveSettings, setDataDir } from '../api/settings.ts'
import type { AppSettings } from '../api/settings.ts'
import { scanRuntimes, refreshCustomRuntimes, useJavaRuntimes } from '../stores/javaStore.ts'
import { getJavaDownloadCatalog, startJavaDownload, getJavaDownloadProgress } from '../api/java.ts'
import { getSystemInfo } from '../api/system.ts'
import type { SystemInfo } from '../types/index.ts'
import { resolveIsAndroid } from '../lib/platform.ts'
import { ApiError } from '../api/client.ts'
import { listRenderers, downloadRenderer, rendererLabel, saveInstalledRenderer } from '../api/renderers.ts'
import type { RendererPackage, InstalledRenderer } from '../api/renderers.ts'
import {
  downloadLwjgl,
  downloadPojavexec,
  getLwjglStatus,
  getPojavexecStatus,
} from '../api/androidResources.ts'
import type { LwjglStatus, PojavexecStatus } from '../api/androidResources.ts'

/** 向导必需的四档 Java 主版本（Minecraft 26.1+ 需要 Java 25） */
const REQUIRED_JAVA_VERSIONS = [8, 17, 21, 25]

const JAVA_DOWNLOAD_ACTIVE_STATUSES = new Set([
  'queued',
  'resolving',
  'downloading',
  'extracting',
  'registering',
  'paused',
])

function isJavaDownloadActive(status: string | undefined): boolean {
  return !!status && JAVA_DOWNLOAD_ACTIVE_STATUSES.has(status)
}

function javaDownloadStatusKey(status: string): string {
  switch (status) {
    case 'queued':
      return 'wizard.javaDownloadQueued'
    case 'resolving':
      return 'wizard.javaDownloadResolving'
    case 'downloading':
      return 'wizard.javaDownloading'
    case 'extracting':
      return 'wizard.javaDownloadExtracting'
    case 'registering':
      return 'wizard.javaDownloadRegistering'
    case 'paused':
      return 'wizard.javaDownloadPaused'
    case 'failed':
      return 'wizard.javaDownloadFailed'
    case 'cancelled':
      return 'wizard.javaDownloadCancelled'
    default:
      return 'wizard.javaDownloadQueued'
  }
}

function errorMessage(e: unknown): string {
  return e instanceof ApiError ? e.displayMessage : e instanceof Error ? e.message : String(e)
}

function detectPlatform(): string {
  const ua = navigator.userAgent
  if (/Windows/i.test(ua)) return 'windows'
  if (/Mac|iPhone|iPad/i.test(ua)) return 'macos'
  return 'linux'
}

function detectArch(): string {
  const ua = navigator.userAgent
  if (/arm64|aarch64/i.test(ua)) return 'arm64'
  return 'x64'
}

interface JavaDownloadState {
  taskId: string
  status: string
  progress: number
}

interface InitialSetupWizardProps {
  /** 向导是否可见（首次启动且未完成初始化时由 App 打开） */
  open: boolean
  /** 当前设置快照（含默认值） */
  settings: AppSettings
  /** 向导完成并保存成功后回调（App 由此进入主界面） */
  onComplete: () => void
}

export function InitialSetupWizard({ open, settings, onComplete }: InitialSetupWizardProps) {
  const { t, setLanguage } = useI18n()
  const { confirm } = useMessageBox()
  const [mode, setMode] = useState<'quick' | 'custom' | null>(null)
  const [step, setStep] = useState(0)
  const [lang, setLang] = useState<LangChoice>((settings.language === 'en' ? 'en-US' : settings.language) as LangChoice)
  const [theme, setTheme] = useState<'dark' | 'light'>(settings.theme === 'light' ? 'light' : 'dark')
  const [dataDir, setDataDirState] = useState(settings.dataDir || '')
  const [gameDir, setGameDir] = useState(settings.gameDir || '.minecraft')
  const [vanillaSourcePreference, setVanillaSourcePreference] = useState<'official' | 'mirror'>(
    settings.vanillaSourcePreference ?? 'official',
  )
  const [modSourcePreference, setModSourcePreference] = useState<'official' | 'mirror'>(
    settings.modSourcePreference ?? 'official',
  )
  // 自动选择默认开：开着重时必须能关掉，否则下面两项偏好不会生效。
  const [autoSelectSource, setAutoSelectSource] = useState(settings.autoSelectSource !== false)
  const [memoryMode, setMemoryMode] = useState<'auto' | 'custom'>(settings.memoryMode || 'auto')
  const [defaultMaxMemory, setDefaultMaxMemory] = useState(settings.defaultMaxMemory)
  const javaRuntimes = useJavaRuntimes()
  const [javaScanning, setJavaScanning] = useState(false)
  const [javaDownloads, setJavaDownloads] = useState<Record<number, JavaDownloadState>>({})
  const [saving, setSaving] = useState(false)
  const [saveError, setSaveError] = useState('')
  const [sysInfo, setSysInfo] = useState<SystemInfo | null>(null)
  const [rendererList, setRendererList] = useState<RendererPackage[]>([])
  const [rendererLoading, setRendererLoading] = useState(false)
  const [rendererListError, setRendererListError] = useState<'empty' | 'failed' | null>(null)
  const [rendererId, setRendererId] = useState('ng-gl4es')
  const [rendererInstalled, setRendererInstalled] = useState<InstalledRenderer | null>(null)
  const [rendererInstalling, setRendererInstalling] = useState(false)
  const [rendererInstallError, setRendererInstallError] = useState('')
  const [lwjglStatus, setLwjglStatus] = useState<LwjglStatus | null>(null)
  const [lwjglLoading, setLwjglLoading] = useState(false)
  const [lwjglInstalling, setLwjglInstalling] = useState(false)
  const [lwjglError, setLwjglError] = useState('')
  const [pojavexecStatus, setPojavexecStatus] = useState<PojavexecStatus | null>(null)
  const [pojavexecLoading, setPojavexecLoading] = useState(false)
  const [pojavexecInstalling, setPojavexecInstalling] = useState(false)
  const [pojavexecError, setPojavexecError] = useState('')
  const [batchDownloading, setBatchDownloading] = useState(false)

  // 步骤序列：quick 6 步（模式/语言/主题/Java/内存/完成），custom 9 步
  const stepCount = mode === 'custom' ? 9 : 6

  const isJavaStep = mode === 'quick' ? step === 3 : step === 6
  const isDoneStep = step === stepCount - 1
  const isAndroid = resolveIsAndroid(sysInfo?.osName)

  // 主题即时生效（与 App.tsx setTheme 保持一致）
  useEffect(() => {
    if (!open) return
    document.documentElement.classList.toggle('dark', theme === 'dark')
    document.documentElement.classList.toggle('light', theme === 'light')
    localStorage.setItem('qomicex-theme', theme)
  }, [theme, open])

  // Java 步骤：深度扫描
  useEffect(() => {
    if (!open || !isJavaStep) return
    let cancelled = false
    setJavaScanning(true)
    scanRuntimes('deep')
      .catch(() => {})
      .finally(() => {
        if (!cancelled) setJavaScanning(false)
      })
    return () => { cancelled = true }
  }, [open, isJavaStep])

  function rescanJava() {
    setJavaScanning(true)
    scanRuntimes('deep')
      .catch(() => {})
      .finally(() => setJavaScanning(false))
  }

  const loadRendererList = useCallback(async () => {
    setRendererLoading(true)
    setRendererListError(null)
    try {
      const list = await listRenderers()
      setRendererList(list)
      if (list.length === 0) {
        setRendererListError('empty')
      } else {
        setRendererId((cur) =>
          list.some((p) => p.renderer === cur)
            ? cur
            : list.find((p) => p.renderer === 'ng-gl4es')?.renderer ?? list[0].renderer,
        )
      }
    } catch {
      setRendererList([])
      setRendererListError('failed')
    } finally {
      setRendererLoading(false)
    }
  }, [])

  useEffect(() => {
    if (!open || !isJavaStep || !isAndroid) return
    void loadRendererList()
  }, [open, isJavaStep, isAndroid, loadRendererList])

  const loadLwjglStatus = useCallback(async () => {
    setLwjglLoading(true)
    try {
      const status = await getLwjglStatus()
      setLwjglStatus(status)
      setLwjglError(status.error ?? '')
    } catch (e) {
      setLwjglStatus({ supported: isAndroid, installed: false, missing: 0, total: 0, error: errorMessage(e) })
      setLwjglError(errorMessage(e))
    } finally {
      setLwjglLoading(false)
    }
  }, [isAndroid])

  const loadPojavexecStatus = useCallback(async () => {
    setPojavexecLoading(true)
    try {
      const status = await getPojavexecStatus()
      setPojavexecStatus(status)
      setPojavexecError('')
    } catch (e) {
      setPojavexecError(errorMessage(e))
    } finally {
      setPojavexecLoading(false)
    }
  }, [])

  useEffect(() => {
    if (!open || !isJavaStep) return
    void loadLwjglStatus()
    if (isAndroid) void loadPojavexecStatus()
  }, [open, isJavaStep, isAndroid, loadLwjglStatus, loadPojavexecStatus])

  // 下载源步骤：测速

  // 系统信息：内存步骤的滑块上界与占用条
  useEffect(() => {
    if (!open) return
    let cancelled = false
    getSystemInfo()
      .then((info) => {
        if (!cancelled) setSysInfo(info)
      })
      .catch(() => {})
    return () => { cancelled = true }
  }, [open])

  // auto 内存模式：同步为系统总内存的 70%（与设置页一致）
  useEffect(() => {
    if (!open || memoryMode !== 'auto' || !sysInfo) return
    const autoVal = memoryAutoMb(sysInfo.memory)
    setDefaultMaxMemory((cur) => (cur === autoVal ? cur : autoVal))
  }, [open, memoryMode, sysInfo])

  const byVersion = useCallback(
    (v: number) => javaRuntimes.find((r) => (r.majorVersion ?? r.versionID) === v && r.state === 'Valid'),
    [javaRuntimes]
  )
  const javaReady = useMemo(
    () => REQUIRED_JAVA_VERSIONS.every((v) => !!byVersion(v)),
    [byVersion]
  )
  const selectedRenderer = rendererList.find((p) => p.renderer === rendererId)
  const activeRenderer = rendererInstalled?.renderer === rendererId ? rendererInstalled : selectedRenderer
  const selectedRendererInstalled =
    (!!rendererInstalled && rendererInstalled.renderer === rendererId) || !!selectedRenderer?.plugin
  const lwjglInstalled = !!lwjglStatus?.installed
  const pojavexecInstalled = !!pojavexecStatus?.installed
  const resourcesReady = javaReady && selectedRendererInstalled && lwjglInstalled && pojavexecInstalled
  const javaAnyActive = REQUIRED_JAVA_VERSIONS.some((v) => isJavaDownloadActive(javaDownloads[v]?.status))
  const resourceStatusLoading = rendererLoading || lwjglLoading || pojavexecLoading
  const anyResourceBusy = javaAnyActive || rendererInstalling || lwjglInstalling || pojavexecInstalling || batchDownloading

  const applyTheme = useCallback((next: 'dark' | 'light') => {
    setTheme(next)
  }, [])

  function pickFolder(): Promise<string | null> {
    return import('@tauri-apps/plugin-dialog').then(({ open }) =>
      open({ directory: true, multiple: false })
    )
  }

  async function handlePickDataDir() {
    try {
      const result = await pickFolder()
      if (result) setDataDirState(result)
    } catch { /* 非 Tauri 环境忽略 */ }
  }

  async function handlePickGameDir() {
    try {
      const result = await pickFolder()
      if (result) setGameDir(result)
    } catch { /* 非 Tauri 环境忽略 */ }
  }

  function canNext(): boolean {
    if (step === 1) return !!mode
    if (isJavaStep) return !javaScanning && (isAndroid ? resourcesReady : javaReady)
    return true
  }

  function handleNext() {
    if (isJavaStep && (isAndroid ? !resourcesReady : !javaReady)) return
    setSaveError('')
    setStep((s) => Math.min(stepCount - 1, s + 1))
  }

  function handleBack() {
    setSaveError('')
    setStep((s) => Math.max(0, s - 1))
  }

  async function handleSkipJava() {
    if (isAndroid) return
    const ok = await confirm(t('wizard.javaSkipConfirm'), t('wizard.javaSkipConfirmTitle'))
    if (!ok) return
    setSaveError('')
    setStep((s) => Math.min(stepCount - 1, s + 1))
  }

  async function installRenderer() {
    if (rendererInstalling) return
    const pkg = rendererList.find((p) => p.renderer === rendererId)
    if (!pkg) return
    setRendererInstalling(true)
    setRendererInstallError('')
    try {
      const result = await downloadRenderer(pkg.renderer)
      const installed: InstalledRenderer = {
        renderer: pkg.renderer,
        version: result.version,
        abi: pkg.abi,
        license: result.license ?? pkg.license,
      }
      saveInstalledRenderer(installed)
      setRendererInstalled(installed)
    } catch (e) {
      setRendererInstallError(errorMessage(e))
    } finally {
      setRendererInstalling(false)
    }
  }

  async function installLwjgl() {
    if (lwjglInstalling) return
    setLwjglInstalling(true)
    setLwjglError('')
    try {
      const status = await downloadLwjgl()
      setLwjglStatus(status)
      setLwjglError(status.error ?? '')
    } catch (e) {
      setLwjglError(errorMessage(e))
    } finally {
      setLwjglInstalling(false)
    }
  }

  async function installPojavexec() {
    if (pojavexecInstalling) return
    setPojavexecInstalling(true)
    setPojavexecError('')
    try {
      const status = await downloadPojavexec()
      setPojavexecStatus(status)
    } catch (e) {
      setPojavexecError(errorMessage(e))
    } finally {
      setPojavexecInstalling(false)
    }
  }

  async function downloadAllResources() {
    if (batchDownloading || resourceStatusLoading) return
    setBatchDownloading(true)
    const jobs: Promise<void>[] = []
    for (const v of REQUIRED_JAVA_VERSIONS) {
      if (!byVersion(v) && !isJavaDownloadActive(javaDownloads[v]?.status)) {
        jobs.push(downloadJava(v))
      }
    }
    if (!selectedRendererInstalled && !rendererInstalling && rendererList.length > 0) {
      jobs.push(installRenderer())
    }
    if (isAndroid && lwjglStatus?.supported !== false && !lwjglStatus?.installed && !lwjglInstalling) {
      jobs.push(installLwjgl())
    }
    if (isAndroid && !pojavexecStatus?.installed && !pojavexecInstalling) {
      jobs.push(installPojavexec())
    }
    try {
      await Promise.allSettled(jobs)
    } finally {
      setBatchDownloading(false)
    }
  }

  async function downloadJava(version: number) {
    if (isJavaDownloadActive(javaDownloads[version]?.status)) return
    try {
      const catalog = await getJavaDownloadCatalog()
      const vendor = catalog.vendors.find((v) => v.versions.includes(version)) ?? catalog.vendors[0]
      if (!vendor) return
      const res = await startJavaDownload({
        vendor: vendor.id,
        version,
        platform: vendor.platforms[0] ?? detectPlatform(),
        architecture: vendor.architectures[0] ?? detectArch(),
      })
      setJavaDownloads((d) => ({ ...d, [version]: { taskId: res.taskId, status: 'queued', progress: 0 } }))
      await pollJavaDownload(res.taskId, version)
    } catch {
      setJavaDownloads((d) => ({ ...d, [version]: { taskId: '', status: 'failed', progress: 0 } }))
    }
  }

  async function pollJavaDownload(taskId: string, version: number) {
    for (;;) {
      await new Promise((r) => setTimeout(r, 1200))
      try {
        const p = await getJavaDownloadProgress(taskId)
        if (!p) {
          setJavaDownloads((d) => ({ ...d, [version]: { taskId, status: 'failed', progress: 0 } }))
          return
        }
        setJavaDownloads((d) => ({ ...d, [version]: { taskId, status: p.status, progress: p.progress } }))
        if (p.status === 'completed') {
          await refreshCustomRuntimes()
          return
        }
        if (p.status === 'failed' || p.status === 'cancelled') return
      } catch {
        setJavaDownloads((d) => ({ ...d, [version]: { taskId, status: 'failed', progress: 0 } }))
        return
      }
    }
  }

  async function handleFinish() {
    setSaving(true)
    setSaveError('')
    try {
      const next: AppSettings = {
        ...settings,
        language: lang,
        theme,
        memoryMode,
        defaultMaxMemory,
        initialized: true,
      }
      if (isAndroid && rendererId) {
        next.androidRenderer = rendererId
      }
      if (mode === 'custom') {
        next.gameDir = gameDir
        next.vanillaSourcePreference = vanillaSourcePreference
        next.modSourcePreference = modSourcePreference
        next.autoSelectSource = autoSelectSource
        if (dataDir && dataDir !== settings.dataDir) {
          const normalized = dataDir.replace(/\\/g, '/')
          try {
            const result = await setDataDir(normalized)
            next.dataDir = result
          } catch { /* 数据目录写入失败时保留原值 */ }
        }
      }
      await saveSettings(next)
      onComplete()
    } catch {
      setSaveError(t('wizard.saveFailed'))
    } finally {
      setSaving(false)
    }
  }

  if (!open) return null

  const javaStepTitle = isAndroid ? t('wizard.resourcesTitle') : t('wizard.javaTitle')
  const javaStepDesc = isAndroid ? t('wizard.resourcesDesc') : t('wizard.javaDesc')

  const stepTitle =
    step === 0
      ? t('wizard.languageTitle')
      : step === 1
        ? t('wizard.modeTitle')
        : step === 2
          ? t('wizard.themeTitle')
          : step === 3 && mode === 'custom'
            ? t('wizard.dirTitle')
            : step === 3 && mode === 'quick'
              ? javaStepTitle
              : step === 4 && mode === 'custom'
                ? t('wizard.dirTitle')
                : step === 5 && mode === 'custom'
                  ? t('wizard.downloadTitle')
                  : step === 6 && mode === 'custom'
                    ? javaStepTitle
                    : step === 7 && mode === 'custom'
                      ? t('wizard.memoryTitle')
                      : step === 4 && mode === 'quick'
                        ? t('wizard.memoryTitle')
                        : t('wizard.doneTitle')

  const stepDesc =
    step === 0
      ? t('wizard.languageDesc')
      : step === 1
        ? t('wizard.modeDesc')
        : step === 2
          ? t('wizard.themeDesc')
          : step === 3 && mode === 'custom'
            ? t('wizard.dirDesc')
            : step === 3 && mode === 'quick'
              ? javaStepDesc
              : step === 4 && mode === 'custom'
                ? t('wizard.dirDesc')
                : step === 5 && mode === 'custom'
                  ? t('wizard.downloadDesc')
                  : step === 6 && mode === 'custom'
                    ? javaStepDesc
                    : step === 7 && mode === 'custom'
                      ? t('wizard.memoryDesc')
                      : step === 4 && mode === 'quick'
                        ? t('wizard.memoryDesc')
                        : t('wizard.doneDesc')

  return (
    <div
      className="fixed inset-0 z-40 flex flex-col bg-background cursor-default select-none overflow-hidden"
      style={{
        paddingTop: 'env(safe-area-inset-top, 0px)',
        paddingRight: 'env(safe-area-inset-right, 0px)',
        paddingBottom: 'env(safe-area-inset-bottom, 0px)',
        paddingLeft: 'env(safe-area-inset-left, 0px)',
      }}
    >
      {/* 顶部品牌栏（拖动条，唯一可拖区）
          根容器不再挂拖动属性：整屏可拖会让触控板在引导页任意位置"按住带位移"
          就拖动整个窗口（ADR-044 已记录该属性被子容器全覆盖、实际并不生效） */}
      <div data-qomicex-drag-region className="flex items-center gap-3 px-8 pt-6 select-none">
        <img src="/logo.svg" alt="Qomicex" className="pointer-events-none h-10 w-10" />
        <div className="pointer-events-none flex flex-col">
          <span className="text-base font-semibold">{t('wizard.title')}</span>
          <span className="text-xs text-muted-foreground">{t('wizard.subtitle')}</span>
        </div>
      </div>

      {/* 步骤进度 */}
      <div className="px-8 pt-4">
        <div className="flex items-center gap-1">
          {Array.from({ length: stepCount }, (_, i) => (
            <div
              key={i}
              className={cn(
                'h-1 flex-1 rounded-full transition-colors',
                i <= step ? 'bg-primary' : 'bg-muted'
              )}
            />
          ))}
        </div>
        <div className="mt-2 text-xs text-muted-foreground">
          {t('wizard.stepLabel', { current: String(step + 1), total: String(stepCount) })}
        </div>
      </div>

      {/* 内容区 */}
      <div className="flex flex-1 min-h-0 overflow-y-auto px-8 py-6">
        <div className="m-auto w-full max-w-lg space-y-5 animate-in slide-up">
          <div>
            <h2 className="text-xl font-semibold">{stepTitle}</h2>
            <p className="mt-1 text-sm text-muted-foreground">{stepDesc}</p>
          </div>

          {/* 步骤 0：语言 */}
          {step === 0 && (
            <div className="space-y-2">
              <Label>{t('settings.appearance.language')}</Label>
              <Select
                value={lang}
                onChange={(v) => {
                  const next = v as LangChoice
                  setLang(next)
                  setLanguage(next)
                }}
                className="w-48"
              >
                {LANGS.map((l) => (
                  <SelectOption key={l.value} value={l.value}>{l.label}</SelectOption>
                ))}
                <SelectOption value="system">{t('settings.appearance.followSystem')}</SelectOption>
              </Select>
            </div>
          )}

          {/* 步骤 1：模式选择 */}
          {step === 1 && (
            <div className="grid grid-cols-2 gap-3">
              <button
                type="button"
                onClick={() => { setMode('quick'); setStep(2) }}
                className={cn(
                  'rounded-xl border p-5 text-left transition-colors hover:border-primary hover:bg-accent/50',
                  mode === 'quick' && 'border-primary bg-primary/5'
                )}
              >
                <div className="text-base font-semibold">{t('wizard.quickTitle')}</div>
                <div className="mt-1 text-xs text-muted-foreground leading-relaxed">{t('wizard.quickDesc')}</div>
              </button>
              <button
                type="button"
                onClick={() => { setMode('custom'); setStep(2) }}
                className={cn(
                  'rounded-xl border p-5 text-left transition-colors hover:border-primary hover:bg-accent/50',
                  mode === 'custom' && 'border-primary bg-primary/5'
                )}
              >
                <div className="text-base font-semibold">{t('wizard.customTitle')}</div>
                <div className="mt-1 text-xs text-muted-foreground leading-relaxed">{t('wizard.customDesc')}</div>
              </button>
            </div>
          )}

          {/* 步骤 2：主题 */}
          {step === 2 && (
            <div className="grid grid-cols-2 gap-3">
              {(['dark', 'light'] as const).map((t2) => (
                <button
                  key={t2}
                  type="button"
                  onClick={() => applyTheme(t2)}
                  className={cn(
                    'rounded-xl border p-4 text-left transition-colors hover:border-primary',
                    theme === t2 ? 'border-primary bg-primary/5' : 'hover:bg-accent/50'
                  )}
                >
                  <div className="flex items-center gap-2">
                    <span
                      className={cn(
                        'h-4 w-4 rounded-full border',
                        theme === t2 && 'border-primary bg-primary ring-2 ring-primary/30'
                      )}
                    />
                    <span className="text-sm font-medium">{t(t2 === 'dark' ? 'wizard.dark' : 'wizard.light')}</span>
                  </div>
                </button>
              ))}
            </div>
          )}

          {/* 步骤 3（自定义）：数据目录 */}
          {mode === 'custom' && step === 3 && (
            <div className="space-y-3">
              <div className="space-y-2">
                <Label>{t('wizard.dataDir')}</Label>
                <div className="flex items-center gap-2">
                  <Input
                    value={dataDir}
                    onChange={(e) => setDataDirState(e.target.value)}
                    placeholder="%LocalAppData%/qomicex-launcher"
                    className="font-mono text-xs"
                  />
                  <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={handlePickDataDir}>
                    <svg className="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
                  </Button>
                </div>
                <p className="text-xs text-muted-foreground">{t('wizard.dataDirDesc')}</p>
              </div>
            </div>
          )}

          {/* 步骤 4（自定义）：游戏目录 */}
          {mode === 'custom' && step === 4 && (
            <div className="space-y-3">
              <div className="space-y-2">
                <Label>{t('wizard.gameDir')}</Label>
                <div className="flex items-center gap-2">
                  <Input
                    value={gameDir}
                    onChange={(e) => setGameDir(e.target.value)}
                    placeholder=".minecraft"
                    className="font-mono text-xs"
                  />
                  <Button variant="outline" size="icon" className="h-9 w-9 shrink-0" onClick={handlePickGameDir}>
                    <svg className="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
                  </Button>
                </div>
                <p className="text-xs text-muted-foreground">{t('wizard.gameDirDesc')}</p>
              </div>
            </div>
          )}

          {/* 步骤 5（自定义）：下载源 */}
          {mode === 'custom' && step === 5 && (
            <div className="space-y-4">
              {([
                { key: 'vanillaSourcePreference', value: vanillaSourcePreference, set: setVanillaSourcePreference },
                { key: 'modSourcePreference', value: modSourcePreference, set: setModSourcePreference },
              ] as const).map((row) => (
                <div key={row.key} className="space-y-2">
                  <Label>{t(`settings.launcher.${row.key}`)}</Label>
                  <div className="flex flex-wrap gap-2">
                    {(['official', 'mirror'] as const).map((pref) => (
                      <button
                        key={pref}
                        type="button"
                        disabled={autoSelectSource}
                        onClick={() => row.set(pref)}
                        className={cn(
                          'rounded-lg border px-3 py-2 text-sm transition-colors',
                          autoSelectSource && 'pointer-events-none opacity-60',
                          row.value === pref ? 'border-primary bg-primary/5' : 'hover:bg-accent/50',
                        )}
                      >
                        {t(`settings.launcher.sourcePreferenceName.${pref}`)}
                      </button>
                    ))}
                  </div>
                </div>
              ))}
              <label className="flex cursor-pointer items-center gap-3">
                <Switch
                  checked={autoSelectSource}
                  onCheckedChange={(c) => setAutoSelectSource(c === true)}
                />
                <span className="text-sm font-medium">{t('settings.launcher.autoSelectSource')}</span>
              </label>
              <p className="text-xs text-muted-foreground">
                {autoSelectSource
                  ? t('settings.launcher.autoSelectSourceDesc')
                  : t('settings.launcher.sourcePreferenceDesc')}
              </p>
            </div>
          )}

          {/* Java / Android 资源初始化步骤 */}
          {isJavaStep && (
            <div className="space-y-3">
              {isAndroid && <div className="text-sm font-medium">{t('wizard.javaItemTitle')}</div>}
              <div className="space-y-3">
                {javaScanning ? (
                  <div className="flex items-center gap-3 rounded-lg border px-4 py-3 text-sm text-muted-foreground">
                    <svg className="h-4 w-4 animate-spin" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>
                    {t('wizard.javaScanning')}
                  </div>
                ) : (
                  <div className="space-y-2">
                    {REQUIRED_JAVA_VERSIONS.map((v) => {
                      const found = byVersion(v)
                      const dl = javaDownloads[v]
                      const active = isJavaDownloadActive(dl?.status)
                      const statusLabel = dl
                        ? t(javaDownloadStatusKey(dl.status), { progress: String(Math.round(dl.progress)) })
                        : t('wizard.javaMissing')
                      const failed = dl?.status === 'failed' || dl?.status === 'cancelled'
                      return (
                        <div key={v} className="flex items-center gap-3 rounded-lg border px-4 py-3">
                          <div className="flex-1 min-w-0">
                            <div className="text-sm font-medium">{t(`wizard.javaVersion${v}`)}</div>
                            <div className="truncate text-xs text-muted-foreground font-mono">
                              {found ? found.path : statusLabel}
                            </div>
                          </div>
                          {found ? (
                            <span className="flex items-center gap-1 rounded-full bg-primary/10 px-2.5 py-1 text-xs text-primary">
                              <svg className="h-3 w-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5"><path d="M20 6L9 17l-5-5"/></svg>
                              {t('wizard.javaFound')}
                            </span>
                          ) : active ? (
                            <div className="flex items-center gap-2">
                              <div className="h-1.5 w-24 overflow-hidden rounded-full bg-muted">
                                <div className="h-full w-full origin-left rounded-full bg-primary transition-transform" style={{ transform: `scaleX(${Math.max(0, Math.min(100, dl.progress)) / 100})` }} />
                              </div>
                              <span className="whitespace-nowrap text-xs text-muted-foreground">{statusLabel}</span>
                            </div>
                          ) : dl && dl.status === 'completed' ? (
                            <span className="flex items-center gap-1 rounded-full bg-primary/10 px-2.5 py-1 text-xs text-primary">
                              <svg className="h-3 w-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5"><path d="M20 6L9 17l-5-5"/></svg>
                              {t('wizard.javaDownloaded')}
                            </span>
                          ) : (
                            <div className="flex shrink-0 items-center gap-2">
                              {failed && (
                                <span className="text-xs text-destructive">{statusLabel}</span>
                              )}
                              <Button
                                size="sm"
                                variant="outline"
                                onClick={() => void downloadJava(v)}
                                disabled={batchDownloading}
                                className="gap-1"
                              >
                                <svg className="h-3 w-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="M7 10l5 5 5-5"/><path d="M12 15V3"/></svg>
                                {failed ? t('common.retry') : t('wizard.javaDownload')}
                              </Button>
                            </div>
                          )}
                        </div>
                      )
                    })}
                  </div>
                )}
                {!javaScanning && (
                  <div className="flex items-center justify-between gap-2">
                    <span className={cn('text-xs', (isAndroid ? resourcesReady : javaReady) ? 'text-primary' : 'text-muted-foreground')}>
                      {isAndroid
                        ? resourcesReady
                          ? t('wizard.resourcesReady')
                          : t('wizard.resourcesRequired')
                        : javaReady
                          ? t('wizard.javaReady')
                          : t('wizard.javaRequired')}
                    </span>
                    <div className="flex items-center gap-1">
                      {isAndroid && (
                        <Button
                          size="sm"
                          variant="outline"
                          onClick={() => void downloadAllResources()}
                          disabled={resourcesReady || anyResourceBusy || resourceStatusLoading}
                          className="gap-1"
                        >
                          {batchDownloading && (
                            <svg className="h-3 w-3 animate-spin" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>
                          )}
                          {batchDownloading ? t('wizard.resourcesDownloadingAll') : t('wizard.resourcesOneClick')}
                        </Button>
                      )}
                      <Button size="sm" variant="ghost" onClick={rescanJava}>
                        {t('wizard.javaScanAgain')}
                      </Button>
                    </div>
                  </div>
                )}
              </div>
              {isAndroid && (
                <div className="space-y-3">
                  <div className="text-sm font-medium">{t('wizard.rendererItemTitle')}</div>
                  {rendererLoading || (!rendererListError && rendererList.length === 0) ? (
                    <div className="flex items-center gap-3 rounded-lg border px-4 py-3 text-sm text-muted-foreground">
                      <svg className="h-4 w-4 animate-spin" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>
                      {t('wizard.rendererLoading')}
                    </div>
                  ) : rendererListError ? (
                    <div className="space-y-2 rounded-lg border border-destructive/40 px-4 py-3">
                      <p className="text-sm text-destructive">
                        {rendererListError === 'empty'
                          ? t('wizard.rendererListEmpty')
                          : t('wizard.rendererListFailed')}
                      </p>
                      <Button size="sm" variant="outline" onClick={() => void loadRendererList()}>
                        {t('common.retry')}
                      </Button>
                    </div>
                  ) : (
                    <div className="space-y-2">
                      <Label>{t('wizard.rendererSelect')}</Label>
                      <Select
                        value={rendererId}
                        onChange={(v) => {
                          setRendererId(v)
                          setRendererInstallError('')
                        }}
                        className="w-full"
                      >
                        {rendererList.map((p) => (
                          <SelectOption key={p.renderer} value={p.renderer}>
                            {rendererLabel(p.renderer)} {p.version}
                          </SelectOption>
                        ))}
                      </Select>
                      {selectedRendererInstalled ? (
                        <div className="flex items-center justify-between gap-3 rounded-lg border px-4 py-3">
                          <div className="truncate text-xs text-muted-foreground font-mono">
                            {rendererLabel(activeRenderer?.renderer ?? rendererId)}{' '}
                            {activeRenderer?.version}
                          </div>
                          <span className="flex items-center gap-1 shrink-0 rounded-full bg-primary/10 px-2.5 py-1 text-xs text-primary">
                            <svg className="h-3 w-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5"><path d="M20 6L9 17l-5-5"/></svg>
                            {t('wizard.rendererInstalled')}
                          </span>
                        </div>
                      ) : rendererInstalling ? (
                        <div className="flex items-center gap-3 rounded-lg border px-4 py-3 text-sm text-muted-foreground">
                          <svg className="h-4 w-4 animate-spin" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>
                          {t('wizard.rendererInstalling')}
                        </div>
                      ) : (
                        <div className="space-y-2">
                          {rendererInstallError && (
                            <p className="text-xs text-destructive">
                              {t('wizard.rendererInstallFailed')}：{rendererInstallError}
                            </p>
                          )}
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={() => void installRenderer()}
                            className="gap-1"
                          >
                            <svg className="h-3 w-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="M7 10l5 5 5-5"/><path d="M12 15V3"/></svg>
                            {rendererInstallError ? t('common.retry') : t('wizard.rendererInstall')}
                          </Button>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}
              {(isAndroid || lwjglStatus?.supported) && (
                <div className="space-y-2">
                  <div className="text-sm font-medium">{t('wizard.lwjglItemTitle')}</div>
                  {lwjglLoading || (!lwjglStatus && !lwjglError) ? (
                    <div className="flex items-center gap-3 rounded-lg border px-4 py-3 text-sm text-muted-foreground">
                      <svg className="h-4 w-4 animate-spin" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>
                      {t('wizard.lwjglLoading')}
                    </div>
                  ) : lwjglInstalling ? (
                    <div className="flex items-center gap-3 rounded-lg border px-4 py-3 text-sm text-muted-foreground">
                      <svg className="h-4 w-4 animate-spin" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>
                      {t('wizard.lwjglInstalling')}
                    </div>
                  ) : (
                    <div className="space-y-2">
                      {lwjglError && (
                        <p className="text-xs text-destructive">
                          {t('wizard.lwjglInstallFailed')}：{lwjglError}
                        </p>
                      )}
                      <div className="flex items-center justify-between gap-3 rounded-lg border px-4 py-3">
                        <span className="min-w-0 truncate text-xs text-muted-foreground">
                          {lwjglInstalled
                            ? `${lwjglStatus?.total ?? 0} ${t('wizard.lwjglReady')}`
                            : lwjglError
                              ? ''
                              : t('wizard.lwjglMissing', {
                                  missing: String(lwjglStatus?.missing ?? 0),
                                  total: String(lwjglStatus?.total ?? 0),
                                })}
                        </span>
                        {lwjglInstalled ? (
                          <span className="flex shrink-0 items-center gap-1 rounded-full bg-primary/10 px-2.5 py-1 text-xs text-primary">
                            <svg className="h-3 w-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5"><path d="M20 6L9 17l-5-5"/></svg>
                            {t('wizard.rendererInstalled')}
                          </span>
                        ) : (
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={() => void installLwjgl()}
                            disabled={batchDownloading}
                            className="shrink-0 gap-1"
                          >
                            <svg className="h-3 w-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="M7 10l5 5 5-5"/><path d="M12 15V3"/></svg>
                            {lwjglError ? t('common.retry') : t('wizard.lwjglInstall')}
                          </Button>
                        )}
                      </div>
                    </div>
                  )}
                </div>
              )}
              {isAndroid && (
                <div className="space-y-2">
                  <div className="text-sm font-medium">{t('wizard.pojavexecItemTitle')}</div>
                  {pojavexecLoading || (!pojavexecStatus && !pojavexecError) ? (
                    <div className="flex items-center gap-3 rounded-lg border px-4 py-3 text-sm text-muted-foreground">
                      <svg className="h-4 w-4 animate-spin" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>
                      {t('wizard.pojavexecLoading')}
                    </div>
                  ) : pojavexecInstalling ? (
                    <div className="flex items-center gap-3 rounded-lg border px-4 py-3 text-sm text-muted-foreground">
                      <svg className="h-4 w-4 animate-spin" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>
                      {t('wizard.pojavexecInstalling')}
                    </div>
                  ) : (
                    <div className="space-y-2">
                      {pojavexecError && (
                        <p className="text-xs text-destructive">
                          {t('wizard.pojavexecInstallFailed')}：{pojavexecError}
                        </p>
                      )}
                      <div className="flex items-center justify-between gap-3 rounded-lg border px-4 py-3">
                        <span className="min-w-0 truncate text-xs text-muted-foreground">
                          {pojavexecInstalled
                            ? `libpojavexec.so${pojavexecStatus?.version ? ` ${pojavexecStatus.version}` : ''}`
                            : t('wizard.pojavexecMissing')}
                        </span>
                        {pojavexecInstalled ? (
                          <span className="flex shrink-0 items-center gap-1 rounded-full bg-primary/10 px-2.5 py-1 text-xs text-primary">
                            <svg className="h-3 w-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5"><path d="M20 6L9 17l-5-5"/></svg>
                            {t('wizard.rendererInstalled')}
                          </span>
                        ) : (
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={() => void installPojavexec()}
                            disabled={batchDownloading}
                            className="shrink-0 gap-1"
                          >
                            <svg className="h-3 w-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="M7 10l5 5 5-5"/><path d="M12 15V3"/></svg>
                            {pojavexecError ? t('common.retry') : t('wizard.pojavexecInstall')}
                          </Button>
                        )}
                      </div>
                    </div>
                  )}
                </div>
              )}
            </div>
          )}

          {/* 内存步骤 */}
          {(mode === 'quick' ? step === 4 : step === 7) && !isDoneStep && (
            <div className="space-y-4">
              <div className="grid grid-cols-2 gap-3">
                <button
                  type="button"
                  onClick={() => setMemoryMode('auto')}
                  className={cn(
                    'rounded-xl border p-4 text-left transition-colors hover:border-primary',
                    memoryMode === 'auto' ? 'border-primary bg-primary/5' : 'hover:bg-accent/50'
                  )}
                >
                  <div className="text-sm font-medium">{t('wizard.memoryAuto')}</div>
                  <div className="mt-1 text-xs text-muted-foreground leading-relaxed">{t('wizard.memoryAutoDesc')}</div>
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setMemoryMode('custom')
                    // 对齐到 step=256 网格，保证滑块与输入框初始数值一致
                    setDefaultMaxMemory((cur) => Math.max(512, Math.round(cur / 256) * 256))
                  }}
                  className={cn(
                    'rounded-xl border p-4 text-left transition-colors hover:border-primary',
                    memoryMode === 'custom' ? 'border-primary bg-primary/5' : 'hover:bg-accent/50'
                  )}
                >
                  <div className="text-sm font-medium">{t('wizard.memoryCustom')}</div>
                  <div className="mt-1 text-xs text-muted-foreground leading-relaxed">{t('wizard.memoryCustomDesc')}</div>
                </button>
              </div>
              {memoryMode === 'custom' && (
                <div className="space-y-3">
                  {/* 滑块 + 输入框（数值双向同步；上界=总内存，允许分配超过可用内存） */}
                  <div className="flex items-center gap-3">
                    <input
                      type="range"
                      min={MEMORY_MIN_MB}
                      max={sysInfo ? memorySliderMax(sysInfo.memory) : memorySliderMax(16384)}
                      step={MEMORY_STEP_MB}
                      value={defaultMaxMemory}
                      onChange={(e) => setDefaultMaxMemory(parseInt(e.target.value) || 4096)}
                      className="flex-1"
                    />
                    <Input
                      type="number"
                      min={MEMORY_MIN_MB}
                      max={sysInfo ? memorySliderMax(sysInfo.memory) : memorySliderMax(16384)}
                      step={MEMORY_STEP_MB}
                      value={defaultMaxMemory}
                      onChange={(e) => setDefaultMaxMemory(parseInt(e.target.value) || 4096)}
                      className="w-24 text-center tabular-nums"
                    />
                    <span className="w-24 shrink-0 text-right text-sm tabular-nums text-muted-foreground">
                      {defaultMaxMemory >= 1024 ? `${(defaultMaxMemory / 1024).toFixed(1)} GiB` : `${defaultMaxMemory} MiB`}
                    </span>
                  </div>
                  {/* 内存占用进度条（与设置页一致） */}
                  {sysInfo && (() => {
                    const totalMb = sysInfo.memory
                    const availMb = sysInfo.availableMemory
                    const usedMb = Math.max(0, totalMb - availMb)
                    const gameMb = Math.min(defaultMaxMemory, totalMb)
                    const totalPx = totalMb
                    const usedPct = (usedMb / totalPx) * 100
                    const gamePct = Math.min((gameMb / totalPx) * 100, Math.max(0, 100 - usedPct))
                    return (
                      <div className="space-y-1">
                        <div className="flex h-2 overflow-hidden rounded-full bg-muted">
                          <div className="rounded-l-full bg-primary/30 transition-all" style={{ width: `${usedPct}%` }} />
                          <div className="bg-primary transition-all" style={{ width: `${gamePct}%` }} />
                        </div>
                        <div className="flex justify-between text-[11px] text-muted-foreground">
                          <span>{t('settings.java.totalMemory', { value: (totalMb / 1024).toFixed(1) })}</span>
                          <span>{t('settings.java.usedMemory', { value: (usedMb / 1024).toFixed(1) })}</span>
                          <span>{t('settings.java.gameMemory', { value: (gameMb / 1024).toFixed(1) })}</span>
                          <span>{t('settings.java.remainingMemory', { value: (Math.max(0, availMb - defaultMaxMemory) / 1024).toFixed(1) })}</span>
                        </div>
                      </div>
                    )
                  })()}
                </div>
              )}
              {memoryMode === 'auto' && (
                <div className="rounded-lg bg-muted px-4 py-3 text-xs text-muted-foreground">
                  {sysInfo
                    ? `${t('wizard.memoryAutoDesc')}：${memoryAutoMb(sysInfo.memory)} ${t('wizard.memoryMb')}`
                    : t('common.loading')}
                </div>
              )}
            </div>
          )}

          {/* 完成步骤 */}
          {isDoneStep && (
            <div className="space-y-4">
              <div className="flex items-center gap-3 rounded-xl border border-primary/20 bg-primary/5 px-4 py-3">
                <svg className="h-6 w-6 shrink-0 text-primary" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M22 11.08V12a10 10 0 1 1-5.93-9.14"/><path d="M22 4L12 14.01l-3-3"/></svg>
                <div>
                  <div className="text-sm font-medium">{t('wizard.doneTitle')}</div>
                  <div className="text-xs text-muted-foreground">{t('wizard.doneDesc')}</div>
                </div>
              </div>
              <div className="rounded-lg border px-4 py-3 text-sm space-y-1.5">
                <div className="flex justify-between"><span className="text-muted-foreground">{t('wizard.stepLanguage')}</span><span>{lang === 'system' ? t('settings.appearance.followSystem') : LANGS.find((l) => l.value === lang)?.label ?? lang}</span></div>
                <div className="flex justify-between"><span className="text-muted-foreground">{t('wizard.stepTheme')}</span><span>{t(theme === 'dark' ? 'wizard.dark' : 'wizard.light')}</span></div>
                <div className="flex justify-between"><span className="text-muted-foreground">{t('wizard.stepJava')}</span><span>{REQUIRED_JAVA_VERSIONS.filter((v) => byVersion(v)).length}/{REQUIRED_JAVA_VERSIONS.length}</span></div>
                <div className="flex justify-between"><span className="text-muted-foreground">{t('wizard.stepMemory')}</span><span>{memoryMode === 'auto' ? t('wizard.memoryAuto') : `${defaultMaxMemory} ${t('wizard.memoryMb')}`}</span></div>
                {mode === 'custom' && (
                  <>
                    <div className="flex justify-between gap-4"><span className="shrink-0 text-muted-foreground">{t('wizard.stepDirectories')}</span><span className="truncate text-right font-mono text-xs">{dataDir || t('wizard.default')}</span></div>
                    <div className="flex justify-between gap-4"><span className="shrink-0 text-muted-foreground">{t('settings.launcher.vanillaSourcePreference')}</span><span className="truncate text-right font-mono text-xs">{t(`settings.launcher.sourcePreferenceName.${vanillaSourcePreference}`)}</span></div>
                    <div className="flex justify-between gap-4"><span className="shrink-0 text-muted-foreground">{t('settings.launcher.modSourcePreference')}</span><span className="truncate text-right font-mono text-xs">{t(`settings.launcher.sourcePreferenceName.${modSourcePreference}`)}</span></div>
                  </>
                )}
              </div>
              {saveError && (
                <p className="rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive">{saveError}</p>
              )}
            </div>
          )}
        </div>
      </div>

      {/* 底部操作栏 */}
      <div className="flex items-center justify-between px-8 pb-6">
        <Button variant="ghost" onClick={handleBack} disabled={step === 0 || saving} className="gap-1">
          <svg className="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M19 12H5"/><path d="M12 19l-7-7 7-7"/></svg>
          {t('common.back')}
        </Button>
        {isDoneStep ? (
          <Button onClick={handleFinish} disabled={saving} className="gap-1.5 min-w-28">
            {saving && <svg className="h-3.5 w-3.5 animate-spin" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>}
            {saving ? t('wizard.saving') : t('wizard.finish')}
          </Button>
        ) : (
          <div className="flex items-center gap-2">
            {isJavaStep && !isAndroid && !javaReady && !javaScanning && (
              <Button variant="ghost" onClick={handleSkipJava} disabled={saving} className="gap-1">
                {t('wizard.javaSkip')}
              </Button>
            )}
            <Button onClick={handleNext} disabled={!canNext()} className="gap-1 min-w-24">
              {t('common.next')}
              <svg className="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M5 12h14"/><path d="M12 5l7 7-7 7"/></svg>
            </Button>
          </div>
        )}
      </div>
    </div>
  )
}
