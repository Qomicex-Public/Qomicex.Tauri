// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { apiFetch, apiUrl, get, getDefaultRequestTimeout, post } from './client.ts'
import type { WorldInfo, WorldBlockInfo } from '../types/index.ts'
import type { StructureKind } from '../lib/world-structures.ts'

export function biomeTileUrl(instanceId: string, key: string, dim: number, height: number) {
  return apiUrl(`/instance/${instanceId}/world/biomes/${key}/${dim}/{z}/{x}/{y}?height=${height}`)
}

export function checkStructureChunks(
  instanceId: string,
  key: string,
  kind: StructureKind,
  points: { x: number; z: number }[],
  signal: AbortSignal,
): Promise<{ x: number; z: number; confirmed: boolean }[]> {
  return post(`/instance/${instanceId}/world/structure/${key}/${kind}`, points.map(({ x, z }) => [x, z]), {
    signal, timeoutMs: getDefaultRequestTimeout(),
  })
}

/**
 * 打开实例下的一个存档，后端返回世界元信息（维度 / 玩家 / 路径点 / 种子）。
 * `key` 参与瓦片 URL 与缓存键，后端会校验它与当前会话一致。
 */
export function openWorld(
  instanceId: string,
  name: string,
  key: string,
): Promise<{ key: string; info: WorldInfo }> {
  return postJson(`/instance/${instanceId}/world/open`, { name, key })
}

/**
 * 关闭会话并释放后端的区块缓存。
 *
 * 带 `key` 时只关该会话 —— 多窗口预览时不会误关其他窗口的会话（#233）。
 * 省略 `key` 则关闭全部（兼容旧调用方）。
 */
export async function closeWorld(instanceId: string, key?: string): Promise<void> {
  const suffix = key ? `?key=${encodeURIComponent(key)}` : ''
  await apiFetch(`/instance/${instanceId}/world/close${suffix}`, { method: 'POST' })
}

async function postJson<T>(path: string, body: unknown): Promise<T> {
  const res = await apiFetch(path, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  })
  if (!res.ok) {
    let message = `请求失败 (${res.status})`
    let code = 'WORLD_REQUEST_FAILED'
    try {
      const json = await res.json()
      if (json && typeof json.message === 'string') {
        message = json.message
        code = typeof json.code === 'string' ? json.code : code
      }
    } catch { /* 非 JSON 响应，保留默认信息 */ }
    throw new WorldApiError(code, message, res.status)
  }
  return (await res.json()) as T
}

/** 世界预览接口的结构化错误（与 ApiError 同形，但走原生 fetch 以复用自定义头）。 */
export class WorldApiError extends Error {
  readonly code: string
  readonly status: number
  constructor(code: string, message: string, status: number) {
    super(message)
    this.name = 'WorldApiError'
    this.code = code
    this.status = status
  }
}

/**
 * 渲染开关，与瓦片 URL 查询参数一一对应。
 *
 * 三者都**写进 URL**，因此 `CachedTileLayer` 的模板比较会自动清缓存重绘，
 * 不需要额外的失效逻辑。
 */
export type RenderFlags = {
  /** 透视水面（显示水底）。关则水渲染为单色平面。 */
  water: boolean
  /** 地形浮雕着色。关则完全不做浮雕着色。 */
  shading: boolean
  /** 高度明暗项（`shading` 的子项）。关则去掉高度项，只保留坡度项。 */
  altitude: boolean
}

export const DEFAULT_RENDER_FLAGS: RenderFlags = {
  water: true,
  shading: true,
  altitude: true,
}

/**
 * 瓦片 URL 模板。`key` 参与缓存键，避免前端缓存按存档隔离——否则切换存档后
 * 会复用上一个世界的地图。
 *
 * `maxY` 是该维度自身的最高天花板：1.20+ 主世界到 Y=319，固定用 255 判定
 * 「全高」会漏掉高处的方块，所以需要传进来。
 */
export function tileUrlTemplate(
  instanceId: string,
  key: string,
  dim: number,
  ymax: number,
  maxY: number,
  flags: RenderFlags = DEFAULT_RENDER_FLAGS,
): string {
  const yPart = ymax >= maxY ? '4294967295' : String(ymax)
  const f = `water=${flags.water ? 1 : 0}&shade=${flags.shading ? 1 : 0}&alt=${
    flags.altitude ? 1 : 0
  }`
  return apiUrl(
    `/instance/${instanceId}/world/tile/${key}/${dim}/{z}/{x}/{y}?ymax=${yPart}&${f}`,
  )
}


/**
 * 探测某个世界列最顶层的非空气方块（状态栏悬停显示 Y 与方块名）。
 *
 * 地图是二维平面，方块 Y 不在平面内，前端推不出来，只能问后端。
 */
export function probeBlock(
  instanceId: string,
  key: string,
  dim: number,
  x: number,
  z: number,
  ymax: number,
  maxY: number,
  signal?: AbortSignal,
): Promise<WorldBlockInfo> {
  const yPart = ymax >= maxY ? '4294967295' : String(ymax)
  const path = `/instance/${instanceId}/world/probe/${key}/${dim}/${x}/${z}?ymax=${yPart}`
  return get(path, { signal, timeoutMs: getDefaultRequestTimeout() })
}

/**
 * 存档路径 → 短且文件系统安全的键。
 * 与后端 `all_saves_smoke::tile_path_carries_a_world_key` 的镜像实现保持一致
 * （32 位回绕哈希 + base36），两端不能各自漂移。
 */
export function worldKeyOf(savePath: string): string {
  let h = 0
  for (let i = 0; i < savePath.length; i++) {
    h = (Math.imul(31, h) + savePath.charCodeAt(i)) | 0
  }
  return 'w' + (h >>> 0).toString(36)
}
