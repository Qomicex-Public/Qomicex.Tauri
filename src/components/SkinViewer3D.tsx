// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef } from 'react'
import { SkinViewer } from 'skinview3d'
import { logError } from '../lib/frontendLog.ts'

type SkinModel = 'classic' | 'slim' | 'auto-detect'

interface Props {
  textureUrl: string
  model?: SkinModel
  className?: string
  width?: number
  height?: number
  name?: string
  showNameTag?: boolean
  background?: string | number
  panoramaUrl?: string
  zoom?: number
  capeUrl?: string | null
  showCape?: boolean
  onModelDetected?: (model: 'classic' | 'slim') => void
}

interface SkinRequest {
  textureUrl: string
  model: SkinModel
}

const SKIN_LOAD_TIMEOUT_MS = 10_000

function toSkinModel(model: SkinModel): 'default' | 'slim' | 'auto-detect' {
  return model === 'classic' ? 'default' : model === 'slim' ? 'slim' : 'auto-detect'
}

export function SkinViewer3D({ textureUrl, model = 'auto-detect', className, width = 300, height = 400, name, showNameTag = true, background = 'rgb(30,30,37)', panoramaUrl, zoom = 0.7, capeUrl = null, showCape = true, onModelDetected }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const viewerRef = useRef<SkinViewer | null>(null)
  const latestRequest = useRef<SkinRequest | null>(null)
  const pendingRef = useRef<SkinRequest | null>(null)
  const inFlightRef = useRef<{ generation: number; request: SkinRequest } | null>(null)
  const generationRef = useRef(0)
  const onModelDetectedRef = useRef(onModelDetected)

  useEffect(() => {
    onModelDetectedRef.current = onModelDetected
  }, [onModelDetected])

  useEffect(() => {
    if (!canvasRef.current) return
    // 不在构造器里传 skin：那次加载无法与后续 loadSkin 排序，慢的 classic 会盖掉后来的 slim
    const viewer = new SkinViewer({
      canvas: canvasRef.current,
      width,
      height,
      background,
      zoom,
    })
    viewer.autoRotate = true
    viewer.autoRotateSpeed = 0.5
    viewerRef.current = viewer
    return () => {
      viewerRef.current = null
      inFlightRef.current = null
      pendingRef.current = null
      viewer.dispose()
    }
  }, [width, height])

  useEffect(() => {
    const viewer = viewerRef.current
    if (!viewer) return
    generationRef.current++
    latestRequest.current = { textureUrl, model }
    pendingRef.current = latestRequest.current

    // 单飞：同一时刻只跑一个 loadSkin，期间的新请求只保留最新的一个
    const kick = () => {
      if (inFlightRef.current) return
      const next = pendingRef.current
      if (!next || viewerRef.current !== viewer) return
      pendingRef.current = null
      const requestGeneration = generationRef.current
      inFlightRef.current = { generation: requestGeneration, request: next }

      let completed = false
      const release = () => {
        clearTimeout(timer)
        if (inFlightRef.current?.generation === requestGeneration) inFlightRef.current = null
      }

      // 旧请求可能永不 settle：超时后继续处理待处理请求，不再无限等待
      const timer = setTimeout(() => {
        if (completed) return
        release()
        kick()
      }, SKIN_LOAD_TIMEOUT_MS)

      const superseded = () => requestGeneration !== generationRef.current
      const rearm = () => {
        pendingRef.current = latestRequest.current
        kick()
      }

      Promise.resolve(viewer.loadSkin(next.textureUrl, { model: toSkinModel(next.model) }))
        .then(() => {
          if (completed) return
          completed = true
          release()
          if (viewerRef.current !== viewer) return
          if (superseded()) {
            rearm()
            return
          }
          onModelDetectedRef.current?.(viewer.playerObject.skin.modelType === 'slim' ? 'slim' : 'classic')
        })
        .catch((error: unknown) => {
          if (completed) return
          completed = true
          release()
          if (viewerRef.current !== viewer) return
          logError('skin.viewer.load', error, { textureUrl: next.textureUrl, model: next.model })
          if (superseded()) rearm()
        })
    }
    kick()
  }, [textureUrl, model, width, height])

  useEffect(() => {
    if (viewerRef.current) {
      viewerRef.current.nameTag = name && showNameTag ? name : null
    }
  }, [name, showNameTag])

  useEffect(() => {
    if (viewerRef.current && panoramaUrl) {
      // loadPanorama 返回 Promise：加载失败（如 WebGL 纹理超限）时静默忽略，
      // 回落到 background 色，避免未处理 rejection
      viewerRef.current.loadPanorama(panoramaUrl).catch(() => {})
    }
  }, [panoramaUrl])

  // 披风加载/重置：源变化时重新加载，开关控制可见性
  useEffect(() => {
    if (!viewerRef.current) return
    const v = viewerRef.current
    if (!capeUrl) {
      v.resetCape()
      return
    }
    v.loadCape(capeUrl).catch(() => {})
    return () => { v.resetCape() }
  }, [capeUrl])

  useEffect(() => {
    if (viewerRef.current?.playerObject) {
      viewerRef.current.playerObject.cape.visible = showCape && !!capeUrl
    }
  }, [showCape, capeUrl])

  return <canvas ref={canvasRef} className={className} />
}
