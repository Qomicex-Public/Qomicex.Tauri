// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState, useRef, useMemo, type CSSProperties } from 'react'
import { Outlet, useNavigate, useLocation } from 'react-router-dom'
import Sidebar from './Sidebar.tsx'
import { TitleBar } from './TitleBar.tsx'
import ScrollToTop from './ScrollToTop.tsx'
import { getSettings, saveSettings, onSettingsChange } from '../api/settings.ts'
import { applySettingsToDom } from '../lib/applySettingsToDom.ts'
import { get, API_BASE } from '../api/client.ts'
import { useMessageBox } from './ui'
import { DebugProvider, useDebug } from './DebugContext.tsx'
import LogOverlay from './LogOverlay.tsx'
import FpsOverlay from './FpsOverlay.tsx'
import { openUrl } from '@tauri-apps/plugin-opener'
import { PluginEventBridge } from './PluginEventBridge.tsx'
import GlobalDropInstaller from './GlobalDropInstaller.tsx'
import { useI18n } from '../i18n/index.tsx'
import { setThemeBackground } from '../lib/themeColor.ts'
import { applyScrollContainment } from '@qomicex/plugin-ui'
import { useGlassRepaint } from '../hooks/useGlassRepaint.ts'
import { logWarn } from '../lib/frontendLog.ts'

/** 动图关闭时用 canvas 截取首帧静态渲染（GIF/APNG/WebP 无原生停帧能力）。
    跨源图片 drawImage 合法（仅读取像素受限），故无需 crossOrigin。 */
function FrozenAnimation({ src, className, style }: { src: string; className?: string; style?: CSSProperties }) {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const img = new Image()
    img.onload = () => {
      const canvas = canvasRef.current
      if (!canvas) return
      canvas.width = img.naturalWidth || 1
      canvas.height = img.naturalHeight || 1
      canvas.getContext('2d')?.drawImage(img, 0, 0)
    }
    img.src = src
    return () => { img.onload = null }
  }, [src])
  return <canvas ref={canvasRef} className={className} style={style} />
}

function DebugEffects() {
  const { state, unlock } = useDebug()
  const navigate = useNavigate()

  useEffect(() => {
    let count = 0
    let timer: ReturnType<typeof setTimeout> | null = null
    const handler = (e: KeyboardEvent) => {
      if (e.key === 'F8') {
        e.preventDefault()
        count++
        if (count >= 8) {
          count = 0
          if (timer) clearTimeout(timer)
          unlock()
          navigate('/settings?tab=debug')
          return
        }
        if (timer) clearTimeout(timer)
        timer = setTimeout(() => { count = 0 }, 2000)
      }
    }
    document.addEventListener('keydown', handler)
    return () => {
      document.removeEventListener('keydown', handler)
      if (timer) clearTimeout(timer)
    }
  }, [navigate, unlock])

  useEffect(() => {
    if (!state.disableAnimations) {
      // 恢复设置里的开关与倍速；此前写空字符串会把手动设置的倍速清掉，回到 1x
      applySettingsToDom(getSettings())
      return
    }
    const root = document.documentElement
    root.dataset.animEnabled = 'false'
    root.style.setProperty('--anim-duration-multiplier', '0')
  }, [state.disableAnimations])

  useEffect(() => {
    const id = 'debug-component-boundaries'
    if (state.showComponentBoundaries) {
      if (!document.getElementById(id)) {
        const style = document.createElement('style')
        style.id = id
        style.textContent = '* { outline: 1px solid rgba(255,0,0,0.3) !important }'
        document.head.appendChild(style)
      }
    } else {
      const el = document.getElementById(id)
      if (el) el.remove()
    }
  }, [state.showComponentBoundaries])

  return (
    <>
      {state.logOverlay && <LogOverlay />}
      {state.showFps && <FpsOverlay />}
    </>
  )
}

export default function Layout() {
  const [bg, setBg] = useState('')
  const [bgFailed, setBgFailed] = useState(false)
  const [opacity, setOpacity] = useState(() => getSettings().bgOverlayOpacity ?? 78)
  const [blur, setBlur] = useState(() => getSettings().bgBlur ?? 0)
  const [bgAnim, setBgAnim] = useState(() => getSettings().backgroundAnimationsEnabled !== false)
  const [bgVideo, setBgVideo] = useState(() => getSettings().backgroundVideoEnabled === true)
  const randomBgRef = useRef('')
  const prevBgRef = useRef({ image: '', random: false })
  const { confirm: msgConfirm } = useMessageBox()
  const { t } = useI18n()
  const location = useLocation()
  // WebView2 的 backdrop-filter 首帧/动态插入不采样：统一在路由/背景/卡片变化后补重绘。
  useGlassRepaint(location.pathname)

  async function resolveBg(s = getSettings()) {
    let filename = s.backgroundImage || randomBgRef.current || ''
    if (s.backgroundRandom && !randomBgRef.current) {
      try {
        const list = await get<string[]>('/settings/backgrounds')
        if (list.length > 0) {
          filename = list[Math.floor(Math.random() * list.length)]
          randomBgRef.current = filename
        }
      } catch { filename = '' }
    } else if (filename) {
      // 背景文件被改名/删除后设置仍指向旧名字：每次启动都会 404 且背景空白。
      // 在启动链路里校验（不依赖设置页挂载），失效则清掉，让用户重新选。
      const list = await get<string[]>('/settings/backgrounds').catch(() => null)
      if (list && !list.includes(filename)) {
        filename = ''
        void saveSettings({ ...s, backgroundImage: '' })
      }
    }
    const url = filename ? `${API_BASE}/settings/backgrounds/${encodeURIComponent(filename)}` : ''
    setBg(url)
    setBgFailed(false)
    setThemeBackground(url)
  }

  useEffect(() => {
    const s = getSettings()
    prevBgRef.current = { image: s.backgroundImage, random: s.backgroundRandom }
    resolveBg()
    return onSettingsChange((s) => {
      setOpacity(s.bgOverlayOpacity ?? 78)
      setBlur(s.bgBlur ?? 0)
      setBgAnim(s.backgroundAnimationsEnabled !== false)
      setBgVideo(s.backgroundVideoEnabled === true)
      // `--radius` 由 applySettingsToDom（App/Settings 共用实现）负责写入；
      // 此处不再重复设置，避免第三份「裸设置值 → CSS 变量」的拷贝（#238）。
      const prev = prevBgRef.current
      if (s.backgroundImage !== prev.image || s.backgroundRandom !== prev.random) {
        prevBgRef.current = { image: s.backgroundImage, random: s.backgroundRandom }
        resolveBg(s)
      }
    })
  }, [])

  // 换页后重扫滚动容器（ADR-087：双指滑动 = 滚轮滚动，内层滚动不外溢）。
  // 页面入场动画由 PageShell 独占（见 components/PageShell.tsx），此处不再动 main。
  useEffect(() => {
    applyScrollContainment()
  }, [location.pathname])

  useEffect(() => {
    function handleClick(e: MouseEvent) {
      const a = (e.target as HTMLElement).closest('a')
      if (!a?.href) return
      try {
        const url = new URL(a.href)
        if (url.protocol === 'http:' || url.protocol === 'https:') {
          if (url.origin !== window.location.origin) {
            e.preventDefault()
            msgConfirm(t('layout.externalLinkConfirm', { url: url.href })).then(ok => {
              if (ok) openUrl(url.href).catch(() => window.open(url.href, '_blank'))
            })
          }
        }
      } catch { /* ignore invalid URLs */ }
    }
    document.addEventListener('click', handleClick)
    return () => document.removeEventListener('click', handleClick)
  }, [msgConfirm, t])

  const isLinux = useMemo(() => navigator.userAgent.includes('Linux'), [])
  const isMacos = useMemo(() => navigator.userAgent.includes('Mac'), [])

  // 背景类型：按扩展名判定。视频需「播放视频」开关；动图（GIF/APNG/WebP）需「播放动图」开关，
  // 关闭时用 canvas 截首帧静态渲染（这些格式无原生停帧能力）。
  const bgType = useMemo<'video' | 'animation' | 'image' | 'none'>(() => {
    if (!bg) return 'none'
    const ext = bg.split('?')[0].split('.').pop()?.toLowerCase() ?? ''
    if (['mp4', 'webm', 'mkv', 'ogv', 'ogg', 'mov'].includes(ext)) return 'video'
    if (['gif', 'webp', 'apng'].includes(ext)) return 'animation'
    return 'image'
  }, [bg])

  const bgFilter = blur > 0 ? `blur(${blur}px)` : undefined
  // 渲染背景：静态图恒显示；视频仅在「播放视频」开启时显示（关闭则不渲染，仅留遮罩底色）；
  // 动图在「播放动图」开启时显示，关闭时用 canvas 截首帧静态渲染。
  // 解码失败（宿主缺编解码器 / 文件损坏）后不再挂载，避免 <video> 反复重试。
  const renderBg =
    !(bgType === 'video' && bgFailed) &&
    (bgType === 'image' || (bgType === 'video' && bgVideo) || bgType === 'animation')

  return (
    <DebugProvider>
    <div className="flex h-screen">
      <DebugEffects />
      <PluginEventBridge />
      <GlobalDropInstaller />
      {bg && renderBg && (
        <>
          {bgType === 'video' ? (
            <video
              key={bg}
              src={bg}
              autoPlay
              muted
              loop
              playsInline
              onError={() => {
                // 不在这里弹提示：背景是装饰层，日志里留证据即可（issue #426 的卡死排查入口）
                setBgFailed(true)
                logWarn('appearance.background.video', new Error('背景视频无法播放'), { src: bg })
              }}
              className="fixed inset-0 z-0 h-full w-full object-cover"
              style={{ filter: bgFilter }}
            />
          ) : bgType === 'animation' && !bgAnim ? (
            <FrozenAnimation src={bg} className="fixed inset-0 z-0 h-full w-full object-cover" style={{ filter: bgFilter }} />
          ) : (
            <img src={bg} alt="" className="fixed inset-0 z-0 h-full w-full object-cover" style={{ filter: bgFilter }} />
          )}
          <div className="fixed inset-0 z-0" style={{ backgroundColor: `hsl(var(--background)/${(opacity / 100).toFixed(2)})` }} />
        </>
      )}
      <div className="relative z-10 flex flex-1 min-w-0">
        <Sidebar />
        <div className="flex flex-1 flex-col min-w-0">
          {!isLinux && !isMacos && <TitleBar />}
          <div className="relative flex flex-1 min-w-0 overflow-hidden">
            <div className="absolute inset-0 bg-background/50" style={{ backdropFilter: blur > 0 ? `blur(${blur}px)` : 'none' }} />
            <main className="relative z-10 flex min-h-0 overflow-hidden flex-1">
              <Outlet />
            </main>
          </div>
        </div>
      </div>
      <ScrollToTop />
    </div>
    </DebugProvider>
  )
}
