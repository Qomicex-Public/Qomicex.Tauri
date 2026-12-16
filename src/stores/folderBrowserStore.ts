// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { create } from 'zustand'
import { post } from '../api/client.ts'

export interface DirEntry {
  name: string
  path: string
  isDir: boolean
  size: number
}

interface DirListResponse {
  path: string
  parent: string | null
  entries: DirEntry[]
}

interface FolderBrowserState {
  open: boolean
  path: string
  parent: string | null
  entries: DirEntry[]
  loading: boolean
  error: string | null
  openAt: (path: string) => Promise<void>
  reload: () => Promise<void>
  close: () => void
}

async function fetchDir(path: string): Promise<DirListResponse> {
  return post<DirListResponse>('/settings/list-dir', { path })
}

export const useFolderBrowserStore = create<FolderBrowserState>((set, get) => ({
  open: false,
  path: '',
  parent: null,
  entries: [],
  loading: false,
  error: null,
  async openAt(path) {
    set({ open: true, loading: true, error: null, entries: [] })
    try {
      const result = await fetchDir(path)
      set({ path: result.path, parent: result.parent, entries: result.entries, loading: false })
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e)
      set({ loading: false, error: message, path })
    }
  },
  async reload() {
    const path = get().path
    if (!path) return
    set({ loading: true, error: null })
    try {
      const result = await fetchDir(path)
      set({ path: result.path, parent: result.parent, entries: result.entries, loading: false })
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e)
      set({ loading: false, error: message })
    }
  },
  close() {
    set({ open: false, error: null, loading: false })
  },
}))

export function openFolderBrowser(path: string): Promise<void> {
  return useFolderBrowserStore.getState().openAt(path)
}
