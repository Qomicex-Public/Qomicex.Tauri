// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef } from 'react'
import { SkinViewer } from 'skinview3d'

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
}

function toSkinModel(model: SkinModel): 'default' | 'slim' | 'auto-detect' {
  return model === 'classic' ? 'default' : model === 'slim' ? 'slim' : 'auto-detect'
}

export function SkinViewer3D({ textureUrl, model = 'auto-detect', className, width = 300, height = 400, name, showNameTag = true, background = 'rgb(30,30,37)', panoramaUrl, zoom = 0.7, capeUrl = null, showCape = true }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const viewerRef = useRef<SkinViewer | null>(null)
  const loadChain = useRef<Promise<unknown>>(Promise.resolve())
  const loadGeneration = useRef(0)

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
    loadChain.current = Promise.resolve()
    loadGeneration.current++
    return () => {
      viewerRef.current = null
      viewer.dispose()
    }
  }, [width, height])

  useEffect(() => {
    const viewer = viewerRef.current
    if (!viewer) return
    const generation = ++loadGeneration.current
    // skinview3d 并发 loadSkin 时后完成者覆盖 model，串行化并按代次丢弃过期请求
    loadChain.current = loadChain.current
      .then(() => {
        if (generation !== loadGeneration.current || viewerRef.current !== viewer) return
        return viewer.loadSkin(textureUrl, { model: toSkinModel(model) })
      })
      .catch(() => {})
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
