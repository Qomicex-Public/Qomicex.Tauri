// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState } from 'react'
import { SkinViewer } from 'skinview3d'

const WIDTH = 96
const HEIGHT = 168
const CACHE_LIMIT = 300

const cache = new Map<string, string>()
const pending = new Map<string, Promise<string>>()
let viewer: SkinViewer | null = null
let queue: Promise<unknown> = Promise.resolve()

function getViewer(): SkinViewer | null {
  if (viewer) return viewer
  try {
    const canvas = document.createElement('canvas')
    viewer = new SkinViewer({
      canvas,
      width: WIDTH,
      height: HEIGHT,
      renderPaused: true,
    })
    viewer.autoRotate = false
    viewer.zoom = 0.9
    viewer.controls.enabled = false
    return viewer
  } catch {
    return null
  }
}

function remember(key: string, url: string) {
  if (cache.size >= CACHE_LIMIT) {
    const oldest = cache.keys().next().value
    if (oldest) cache.delete(oldest)
  }
  cache.set(key, url)
}

/**
 * 单个离屏 SkinViewer 顺序渲染皮肤缩略图并转成 PNG data URL。
 * 共享一个 WebGL 上下文，避免每个卡片各建一个 viewer（浏览器上下文数量有限）。
 */
export function skinThumbnailDataUrl(textureUrl: string, model: string): Promise<string> {
  const key = `${model}:${textureUrl}`
  const cached = cache.get(key)
  if (cached) return Promise.resolve(cached)
  const inFlight = pending.get(key)
  if (inFlight) return inFlight

  const task = () =>
    new Promise<string>((resolve) => {
      const active = getViewer()
      if (!active) {
        // 没有 WebGL：直接用原始纹理兜底，别让卡片一直停在占位骨架。
        remember(key, textureUrl)
        resolve(textureUrl)
        return
      }
      const loading = active.loadSkin(textureUrl, { model: model === 'slim' ? 'slim' : model === 'classic' ? 'default' : 'auto-detect' })
      Promise.resolve(loading)
        .then(() => {
          active.render()
          const url = active.canvas.toDataURL('image/png')
          remember(key, url)
          resolve(url)
        })
        .catch(() => {
          // WebGL/纹理加载失败时退回原始纹理，至少不让卡片一直空着。
          remember(key, textureUrl)
          resolve(textureUrl)
        })
    })

  const run = queue.then(task, task)
  queue = run.catch(() => {})
  pending.set(key, run)
  void run.finally(() => pending.delete(key))
  return run
}

/** 组件用：异步生成/复用缩略图；渲染完成前返回 null。 */
export function useSkinThumbnail(textureUrl: string, model: string): string | null {
  const key = `${model}:${textureUrl}`
  const [url, setUrl] = useState<string | null>(() => cache.get(key) ?? null)
  useEffect(() => {
    let cancelled = false
    // 卡片换了贴图时先清空，别继续显示上一张。
    setUrl(cache.get(key) ?? null)
    skinThumbnailDataUrl(textureUrl, model)
      .then((value) => {
        if (!cancelled) setUrl(value)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [key, textureUrl, model])
  return url
}
