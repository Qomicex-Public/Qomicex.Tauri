// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import type { PluginInfo, PluginPermissionConfig } from '../plugins/types.ts'
import { API_BASE, apiFetch, post } from './client.ts'

// 惰性求值：API_BASE 是活绑定（IPC 探测后才切换），模块级常量会捕获旧值
const base = () => `${API_BASE}/plugins`

export async function fetchPlugins(): Promise<PluginInfo[]> {
  const res = await apiFetch(base())
  if (!res.ok) throw new Error(`Failed to fetch plugins: ${res.status}`)
  return res.json()
}

export async function fetchPlugin(id: string): Promise<PluginInfo> {
  const res = await apiFetch(`${base()}/${encodeURIComponent(id)}`)
  if (!res.ok) throw new Error(`Plugin ${id} not found`)
  return res.json()
}

export async function setPluginState(id: string, state: string): Promise<void> {
  const res = await apiFetch(`${base()}/${encodeURIComponent(id)}/state`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ state }),
  })
  if (!res.ok) throw new Error(`Failed to set plugin state: ${res.status}`)
  window.dispatchEvent(new CustomEvent('plugin:state-change', { detail: { id, state } }))
}

export async function rescanPlugins(): Promise<{ scanned: number }> {
  const res = await apiFetch(`${base()}/rescan`, { method: 'POST' })
  return res.json()
}

export async function fetchPluginPermissions(id: string): Promise<PluginPermissionConfig> {
  const res = await apiFetch(`${base()}/${encodeURIComponent(id)}/permissions`)
  if (!res.ok) throw new Error(`Failed to fetch plugin permissions: ${res.status}`)
  return res.json()
}

export async function savePluginPermissions(
  id: string,
  config: PluginPermissionConfig,
): Promise<PluginPermissionConfig> {
  const res = await apiFetch(`${base()}/${encodeURIComponent(id)}/permissions`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(config),
  })
  if (!res.ok) throw new Error(`Failed to save plugin permissions: ${res.status}`)
  return res.json()
}

export async function rollbackPlugin(id: string): Promise<PluginInfo> {
  const res = await apiFetch(`${base()}/${encodeURIComponent(id)}/rollback`, { method: 'POST' })
  if (!res.ok) throw new Error(`Plugin rollback failed: ${res.status}`)
  return res.json()
}

/**
 * 从 URL 下载 `.qplugin` 并安装（深链快捷安装，issue #127）。
 *
 * 后端复用 `/plugins/proxy` 的 SSRF 校验（拒内网/保留地址），默认要求有效签名；
 * `allowUnsigned` 仅在用户已确认风险时传 true（与 `/plugins/upload` 语义一致）。
 * 下载可能超过全局 15s 超时，这里显式放宽。
 */
export async function installPluginFromUrl(
  url: string,
  options: { allowUnsigned?: boolean; timeoutMs?: number } = {},
): Promise<PluginInfo> {
  const query = options.allowUnsigned ? '?allowUnsigned=true' : ''
  return post<PluginInfo>(
    `${base()}/install-url${query}`,
    { url },
    { timeoutMs: options.timeoutMs ?? 60_000 },
  )
}
