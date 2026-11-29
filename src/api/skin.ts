// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { get, post, put, del, API_BASE, ApiError } from './client.ts'
import { uploadFile } from './ipc.ts'
import type { SkinProfile, McCape, LibrarySkin, CatalogPage, PlayerLookup } from '../types/index.ts'
import { cropHeadFromSkin } from '../lib/skin-avatar.ts'

// ponytail: global in-memory avatar blob cache, cleared on manual refresh
const avatarCache = new Map<string, string>()

export function tryGetCachedAvatar(uuid: string): string | null {
  return avatarCache.get(uuid) ?? null
}

export async function fetchAndCacheAvatar(uuid: string, type: string, server?: string | null): Promise<string> {
  const cached = avatarCache.get(uuid)
  if (cached) return cached

  const params = new URLSearchParams({ type })
  if (server) params.set('server', server)
  const resp = await fetch(`${API_BASE}/skin/texture/${uuid}?${params}`)
  if (!resp.ok) throw new Error('Failed to fetch skin texture')
  const skinBlob = await resp.blob()
  const headBlob = await cropHeadFromSkin(skinBlob, 64)
  const blobUrl = URL.createObjectURL(headBlob)
  avatarCache.set(uuid, blobUrl)
  return blobUrl
}

export function invalidateAvatarCache(): void {
  for (const url of avatarCache.values()) URL.revokeObjectURL(url)
  avatarCache.clear()
}

export async function getSkinProfile(uuid: string, type: string, server?: string | null): Promise<SkinProfile | null> {
  const params = new URLSearchParams({ type })
  if (server) params.set('server', server)
  return get<SkinProfile | null>(`/skin/profile/${uuid}?${params}`)
}

export function getSkinTextureUrl(uuid: string, type: string, server?: string | null): string {
  const params = new URLSearchParams({ type })
  if (server) params.set('server', server)
  return `${API_BASE}/skin/texture/${uuid}?${params}`
}

export async function uploadSkin(uuid: string, file: File, type: string, server?: string | null, model?: string | null): Promise<void> {
  const params = new URLSearchParams({ type })
  if (server) params.set('server', server)
  if (model) params.set('model', model)
  const resp = await uploadFile(`/skin/upload/${uuid}?${params.toString()}`, file)
  if (!resp.ok) throw new ApiError({ code: 'SKIN_UPLOAD_FAILED', message: '上传失败', detail: null, traceId: '', timestamp: new Date().toISOString(), status: resp.status })
}

export async function saveSkinTo(uuid: string, path: string, type: string, server?: string | null): Promise<void> {
  const resp = await fetch(`${API_BASE}/skin/save-to`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path, uuid, type, server }),
  })
  if (!resp.ok) throw new ApiError({ code: 'SKIN_SAVE_FAILED', message: '保存失败', detail: null, traceId: '', timestamp: new Date().toISOString(), status: resp.status })
}

export async function resetSkin(uuid: string, type: string, server?: string | null): Promise<void> {
  const params = new URLSearchParams({ type })
  if (server) params.set('server', server)
  const resp = await fetch(`${API_BASE}/skin/upload/${uuid}?${params.toString()}`, { method: 'DELETE' })
  if (!resp.ok) throw new ApiError({ code: 'SKIN_RESET_FAILED', message: '重置失败', detail: null, traceId: '', timestamp: new Date().toISOString(), status: resp.status })
}

/**
 * 披风图源 URL：桌面端直接返回后端 URL（同源，loadCape 可加载）。
 * 无披风返回 null。
 */
export async function getCapeBlobUrl(uuid: string, type: string, server?: string | null): Promise<string | null> {
  const params = new URLSearchParams({ type })
  if (server) params.set('server', server)
  const url = `${API_BASE}/skin/cape/${uuid}?${params.toString()}`
  const resp = await fetch(url)
  return resp.ok ? url : null
}

// ---------- 微软披风管理（仅 Microsoft 账户；桌面端需要后端实现 /skin/mc-capes） ----------

/** 微软披风列表。 */
export async function getMcCapes(uuid: string): Promise<McCape[]> {
  const data = await get<{ capes: McCape[] }>(`/skin/mc-capes/${uuid}`)
  return data?.capes ?? []
}

/**
 * 披风缩略图：后端返回完整 PNG，这里裁剪左上 64×32（标准披风纹理区域），
 * 与移动端后端 cropCape 语义一致。返回 blob URL；失败返回 null。
 */
export async function getMcCapeImageUrl(uuid: string, capeId: string): Promise<string | null> {
  const url = `${API_BASE}/skin/mc-cape/${uuid}/${capeId}`
  let blob: Blob
  try {
    const resp = await fetch(url)
    if (!resp.ok) return null
    blob = await resp.blob()
  } catch {
    return null
  }
  try {
    const bmp = await createImageBitmap(blob)
    const canvas = document.createElement('canvas')
    canvas.width = 64
    canvas.height = 32
    const ctx = canvas.getContext('2d')
    if (!ctx) {
      bmp.close()
      return null
    }
    const w = Math.min(64, bmp.width)
    const h = Math.min(32, bmp.height)
    ctx.drawImage(bmp, 0, 0, w, h, 0, 0, w, h)
    bmp.close()
    const out = await new Promise<Blob | null>((res) => canvas.toBlob(res, 'image/png'))
    return out ? URL.createObjectURL(out) : null
  } catch {
    return URL.createObjectURL(blob)
  }
}

/** 装备披风。 */
export async function equipMcCape(uuid: string, capeId: string): Promise<void> {
  const resp = await fetch(`${API_BASE}/skin/mc-capes/${uuid}/${capeId}`, { method: 'PUT' })
  if (!resp.ok) throw new Error(`装备失败 (${resp.status})`)
}

/** 卸下披风。 */
export async function unequipMcCape(uuid: string, capeId: string): Promise<void> {
  const resp = await fetch(`${API_BASE}/skin/mc-capes/${uuid}/${capeId}`, { method: 'DELETE' })
  if (!resp.ok) throw new Error(`卸下失败 (${resp.status})`)
}

// ---------- 皮肤库 ----------

export function listLibrarySkins(): Promise<LibrarySkin[]> {
  return get<LibrarySkin[]>('/skin/library')
}

/** 本地文件入库；name/model 走查询参数，文件走 multipart 的 `file` 字段。 */
export async function saveLibrarySkin(file: File, name: string, model: string): Promise<LibrarySkin> {
  const params = new URLSearchParams({ name, model })
  const resp = await uploadFile(`/skin/library?${params.toString()}`, file)
  if (!resp.ok) {
    throw new ApiError({ code: 'SKIN_SAVE_FAILED', message: '保存失败', detail: null, traceId: '', timestamp: new Date().toISOString(), status: resp.status })
  }
  return resp.json() as Promise<LibrarySkin>
}

export function importLibrarySkin(url: string, name?: string, model?: string): Promise<LibrarySkin> {
  return post<LibrarySkin>('/skin/library/import', { url, name, model })
}

export function saveLibrarySkinFromPlayer(query: string): Promise<LibrarySkin> {
  return post<LibrarySkin>('/skin/library/from-player', { query })
}

/** 把账户列表里正在使用的皮肤批量导入皮肤库（按内容哈希去重）。 */
export function syncLibrarySkinsFromAccounts(): Promise<{ added: number; items: LibrarySkin[] }> {
  return post<{ added: number; items: LibrarySkin[] }>('/skin/library/sync-accounts')
}

export function saveLibrarySkinFromCatalog(source: string, id: string, name?: string, model?: string): Promise<LibrarySkin> {
  return post<LibrarySkin>('/skin/library/from-catalog', { source, id, name, model })
}

export function updateLibrarySkin(id: string, patch: { name?: string; model?: string }): Promise<LibrarySkin> {
  return put<LibrarySkin>(`/skin/library/${encodeURIComponent(id)}`, patch)
}

export function deleteLibrarySkin(id: string): Promise<void> {
  return del(`/skin/library/${encodeURIComponent(id)}`)
}

export function librarySkinTextureUrl(id: string): string {
  return `${API_BASE}/skin/library/${encodeURIComponent(id)}/texture`
}

/** 正版玩家官方纹理；不读本地覆盖，避免预览成自己上传的皮肤。 */
export function getPlayerTextureUrl(uuid: string): string {
  return `${API_BASE}/skin/player-texture/${encodeURIComponent(uuid)}`
}

export function getCatalog(query: { source: string; sort?: string; tag?: string; keyword?: string; page?: number; after?: string }): Promise<CatalogPage> {
  const params = new URLSearchParams({ source: query.source })
  if (query.sort) params.set('sort', query.sort)
  if (query.tag) params.set('tag', query.tag)
  // URLSearchParams 负责关键词的百分号编码（中文同理）。
  if (query.keyword) params.set('keyword', query.keyword)
  if (query.page) params.set('page', String(query.page))
  if (query.after) params.set('after', query.after)
  return get<CatalogPage>(`/skin/catalog?${params.toString()}`)
}

export function catalogSkinTextureUrl(source: string, id: string): string {
  return `${API_BASE}/skin/catalog/texture?source=${encodeURIComponent(source)}&id=${encodeURIComponent(id)}`
}

/** 在线玩家查询：昵称或 UUID → 官方皮肤信息（后端代查 Mojang）。 */
export function lookupPlayer(query: string): Promise<PlayerLookup> {
  return get<PlayerLookup>(`/skin/lookup?query=${encodeURIComponent(query)}`)
}

/** 取贴图原图后复用现有上传端点（微软/Yggdrasil 上传，Offline 本地保存）。 */
export async function applySkinTexture(textureUrl: string, uuid: string, type: string, server: string | null | undefined, model: string): Promise<void> {
  const resp = await fetch(textureUrl)
  if (!resp.ok) throw new Error(`读取皮肤失败 (${resp.status})`)
  const blob = await resp.blob()
  const file = new File([blob], 'skin.png', { type: 'image/png' })
  await uploadSkin(uuid, file, type, server, model)
}

/** 把库中皮肤应用到账户。 */
export function applyLibrarySkin(id: string, uuid: string, type: string, server: string | null | undefined, model: string): Promise<void> {
  return applySkinTexture(librarySkinTextureUrl(id), uuid, type, server, model)
}
