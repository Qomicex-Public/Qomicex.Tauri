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
  onModelDetected?: (model: 'classic' | 'slim', textureUrl: string) => void
  /** 该纹理最终加载失败（请求错误或超时重试用尽）；调用方据此显示失败态与重试入口 */
  onLoadFailed?: (textureUrl: string) => void
}

interface SkinRequest {
  textureUrl: string
  model: SkinModel
  /** 超时重试标记：每个请求最多重试一次，避免同一请求无限超时重试 */
  retried?: boolean
}

const SKIN_LOAD_TIMEOUT_MS = 10_000

function toSkinModel(model: SkinModel): 'default' | 'slim' | 'auto-detect' {
  return model === 'classic' ? 'default' : model === 'slim' ? 'slim' : 'auto-detect'
}

export function SkinViewer3D({ textureUrl, model = 'auto-detect', className, width = 300, height = 400, name, showNameTag = true, background = 'rgb(30,30,37)', panoramaUrl, zoom = 0.7, capeUrl = null, showCape = true, onModelDetected, onLoadFailed }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const viewerRef = useRef<SkinViewer | null>(null)
  const latestRequest = useRef<SkinRequest | null>(null)
  const pendingRef = useRef<SkinRequest | null>(null)
  const inFlightRef = useRef<{ attemptId: number; generation: number; request: SkinRequest } | null>(null)
  const attemptRef = useRef(0)
  const generationRef = useRef(0)
  const onModelDetectedRef = useRef(onModelDetected)
  const onLoadFailedRef = useRef(onLoadFailed)

  useEffect(() => {
    onModelDetectedRef.current = onModelDetected
  }, [onModelDetected])

  useEffect(() => {
    onLoadFailedRef.current = onLoadFailed
  }, [onLoadFailed])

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
      const attemptId = ++attemptRef.current
      const requestGeneration = generationRef.current
      inFlightRef.current = { attemptId, generation: requestGeneration, request: next }

      let timedOut = false
      let finished = false
      const finish = () => {
        finished = true
        clearTimeout(timer)
        if (inFlightRef.current?.attemptId === attemptId) inFlightRef.current = null
      }
      // 迟到完成可能用旧纹理覆盖当前画面；没有在途请求时按最新请求重载。
      // 保持现状：该路径无需调用方介入，重载完成后最终状态正确。
      const rearmLatest = () => {
        if (inFlightRef.current) return
        pendingRef.current = latestRequest.current
        kick()
      }

      // 旧请求可能永不 settle：超时后继续处理待处理请求，不再无限等待
      const timer = setTimeout(() => {
        if (finished) return
        timedOut = true
        if (inFlightRef.current?.attemptId === attemptId) inFlightRef.current = null
        if (viewerRef.current !== viewer) return
        if (pendingRef.current) {
          kick()
          return
        }
        // 没有更新请求：当前请求重试一次，避免永久丢失；重试后仍超时则交给调用方显示失败态
        if (!next.retried && requestGeneration === generationRef.current) {
          const retry: SkinRequest = { ...next, retried: true }
          latestRequest.current = retry
          pendingRef.current = retry
          kick()
          return
        }
        if (requestGeneration === generationRef.current) onLoadFailedRef.current?.(next.textureUrl)
      }, SKIN_LOAD_TIMEOUT_MS)

      const superseded = () => requestGeneration !== generationRef.current

      Promise.resolve(viewer.loadSkin(next.textureUrl, { model: toSkinModel(next.model) }))
        .then(() => {
          if (finished) return
          finish()
          if (viewerRef.current !== viewer) return
          // 超时后迟到或已被新请求取代：不报告模型；只剩过期纹理覆盖时才需要重载最新
          if (timedOut) {
            if (superseded()) rearmLatest()
            return
          }
          if (superseded()) {
            rearmLatest()
            return
          }
          onModelDetectedRef.current?.(viewer.playerObject.skin.modelType === 'slim' ? 'slim' : 'classic', next.textureUrl)
          kick()
        })
        .catch((error: unknown) => {
          if (finished) return
          finish()
          if (viewerRef.current !== viewer) return
          if (timedOut) {
            if (superseded()) rearmLatest()
            return
          }
          logError('skin.viewer.load', error, { textureUrl: next.textureUrl, model: next.model })
          if (superseded()) {
            rearmLatest()
            return
          }
          // 最新请求自身失败：交给调用方显示失败态并提供重试
          onLoadFailedRef.current?.(next.textureUrl)
          kick()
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
