// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { get, post } from './client.ts'

export interface PojavexecStatus {
  installed: boolean
  version?: string | null
  path?: string | null
  license?: { name: string; url: string } | null
}

export interface LwjglStatus {
  supported: boolean
  installed: boolean
  missing: number
  total: number
  error?: string | null
}

const RESOURCE_DOWNLOAD_TIMEOUT_MS = 5 * 60 * 1000

export function getPojavexecStatus(): Promise<PojavexecStatus> {
  return get<PojavexecStatus>('/pojavexec/status')
}

export function downloadPojavexec(): Promise<PojavexecStatus> {
  return post<PojavexecStatus>('/pojavexec/download', undefined, { timeoutMs: RESOURCE_DOWNLOAD_TIMEOUT_MS })
}

export function getLwjglStatus(): Promise<LwjglStatus> {
  return get<LwjglStatus>('/lwjgl/status')
}

export function downloadLwjgl(): Promise<LwjglStatus> {
  return post<LwjglStatus>('/lwjgl/download', undefined, { timeoutMs: RESOURCE_DOWNLOAD_TIMEOUT_MS })
}
