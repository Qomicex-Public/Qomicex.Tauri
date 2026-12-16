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

interface OpenFolderOptions {
  create?: boolean
}

interface FolderBrowserState {
  open: boolean
  path: string
  parent: string | null
  entries: DirEntry[]
  loading: boolean
  error: string | null
  openAt: (path: string, options?: OpenFolderOptions) => Promise<void>
  reload: () => Promise<void>
  close: () => void
}

async function fetchDir(path: string, create: boolean): Promise<DirListResponse> {
  return post<DirListResponse>('/settings/list-dir', { path, create })
}

let requestSeq = 0

export const useFolderBrowserStore = create<FolderBrowserState>((set, get) => ({
  open: false,
  path: '',
  parent: null,
  entries: [],
  loading: false,
  error: null,
  async openAt(path, options) {
    const seq = ++requestSeq
    const prev = get()
    set({ open: true, loading: true, error: null, entries: [] })
    try {
      const result = await fetchDir(path, options?.create ?? true)
      if (seq !== requestSeq || !get().open) return
      set({ path: result.path, parent: result.parent, entries: result.entries, loading: false, error: null })
    } catch (e) {
      if (seq !== requestSeq || !get().open) return
      const message = e instanceof Error ? e.message : String(e)
      if (prev.open && prev.path) {
        set({ path: prev.path, parent: prev.parent, entries: prev.entries, loading: false, error: message })
      } else {
        set({ path, parent: null, entries: [], loading: false, error: message })
      }
    }
  },
  async reload() {
    const path = get().path
    if (!path || !get().open) return
    const seq = ++requestSeq
    set({ loading: true, error: null })
    try {
      const result = await fetchDir(path, false)
      if (seq !== requestSeq || !get().open) return
      set({ path: result.path, parent: result.parent, entries: result.entries, loading: false, error: null })
    } catch (e) {
      if (seq !== requestSeq || !get().open) return
      const message = e instanceof Error ? e.message : String(e)
      set({ loading: false, error: message })
    }
  },
  close() {
    requestSeq += 1
    set({ open: false, error: null, loading: false })
  },
}))

export function openFolderBrowser(path: string, options?: OpenFolderOptions): Promise<void> {
  return useFolderBrowserStore.getState().openAt(path, options)
}
