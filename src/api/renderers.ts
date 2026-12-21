// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { get, post } from './client.ts'

export interface RendererFile {
  name: string
  url: string
  sha1: string
  size: number
}

export interface RendererLicense {
  name: string
  url: string
}

export interface RendererPackage {
  renderer: string
  version: string
  abi: string
  files: RendererFile[]
  env: Record<string, string>
  license: RendererLicense
  plugin?: boolean
}

export function rendererLabel(id: string): string {
  return id === 'mobileglues' ? 'MobileGlues (MG)' : id
}

export interface RendererInstallResult {
  dir: string
  libPath: string
  version: string
  license: RendererLicense
}

/** 安装成功后的本地记录（后端没有安装状态查询端点，供关于页展示用） */
export interface InstalledRenderer {
  renderer: string
  version: string
  abi: string
  license: RendererLicense
}

const INSTALLED_STORAGE_KEY = 'qomicex-renderer-installed'
const INSTALLED_MAP_STORAGE_KEY = 'qomicex-renderer-installed-map'
// 前端预算覆盖后端流程：清单 10s + 安装锁等待 30s + 下载 5 分钟 + 收尾余量。
const RENDERER_DOWNLOAD_TIMEOUT_MS = 6 * 60 * 1000

export async function listRenderers(): Promise<RendererPackage[]> {
  const res = await get<{ data?: RendererPackage[] }>('/renderer')
  return Array.isArray(res?.data) ? res.data : []
}

export function downloadRenderer(id: string, force = false): Promise<RendererInstallResult> {
  const query = force ? '?force=true' : ''
  return post<RendererInstallResult>(`/renderer/${encodeURIComponent(id)}/download${query}`, undefined, {
    timeoutMs: RENDERER_DOWNLOAD_TIMEOUT_MS,
  })
}

function parseInstalled(value: unknown, fallbackRenderer?: string): InstalledRenderer | null {
  if (!value || typeof value !== 'object') return null
  const raw = value as Partial<InstalledRenderer>
  const renderer = raw.renderer || fallbackRenderer
  if (!renderer || !raw.version || !raw.license?.name || !raw.license?.url) return null
  return {
    renderer,
    version: raw.version,
    abi: raw.abi ?? '',
    license: { name: raw.license.name, url: raw.license.url },
  }
}

export function readInstalledRenderer(): InstalledRenderer | null {
  try {
    const raw = localStorage.getItem(INSTALLED_STORAGE_KEY)
    if (!raw) return null
    return parseInstalled(JSON.parse(raw))
  } catch {
    return null
  }
}

/** 所有已下载渲染器的本地记录（按 renderer id 索引），与关于页单条记录分开存。 */
export function readInstalledRenderers(): Record<string, InstalledRenderer> {
  try {
    const raw = localStorage.getItem(INSTALLED_MAP_STORAGE_KEY)
    const parsed = raw ? JSON.parse(raw) : null
    const map: Record<string, InstalledRenderer> = {}
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      for (const [id, value] of Object.entries(parsed)) {
        const item = parseInstalled(value, id)
        if (item) map[item.renderer] = item
      }
    }
    if (Object.keys(map).length === 0) {
      const single = readInstalledRenderer()
      if (single) map[single.renderer] = single
    }
    return map
  } catch {
    const single = readInstalledRenderer()
    return single ? { [single.renderer]: single } : {}
  }
}

export function saveInstalledRenderer(installed: InstalledRenderer): void {
  try {
    const map = readInstalledRenderers()
    map[installed.renderer] = installed
    localStorage.setItem(INSTALLED_MAP_STORAGE_KEY, JSON.stringify(map))
    localStorage.setItem(INSTALLED_STORAGE_KEY, JSON.stringify(installed))
  } catch {
    // 本地记录仅供展示，写入失败不影响已完成的安装
  }
}
