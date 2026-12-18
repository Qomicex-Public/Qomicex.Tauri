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

export async function listRenderers(): Promise<RendererPackage[]> {
  const res = await get<{ data?: RendererPackage[] }>('/renderer')
  return Array.isArray(res?.data) ? res.data : []
}

export function downloadRenderer(id: string): Promise<RendererInstallResult> {
  return post<RendererInstallResult>(`/renderer/${encodeURIComponent(id)}/download`)
}

export function readInstalledRenderer(): InstalledRenderer | null {
  try {
    const raw = localStorage.getItem(INSTALLED_STORAGE_KEY)
    if (!raw) return null
    const value = JSON.parse(raw) as Partial<InstalledRenderer>
    if (!value.renderer || !value.version || !value.license?.name || !value.license?.url) return null
    return {
      renderer: value.renderer,
      version: value.version,
      abi: value.abi ?? '',
      license: { name: value.license.name, url: value.license.url },
    }
  } catch {
    return null
  }
}

export function saveInstalledRenderer(installed: InstalledRenderer): void {
  try {
    localStorage.setItem(INSTALLED_STORAGE_KEY, JSON.stringify(installed))
  } catch {
    // 本地记录仅供关于页展示，写入失败不影响已完成的安装
  }
}
