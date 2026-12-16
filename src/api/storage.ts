// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core'

export async function hasPublicStorageAccess(): Promise<boolean> {
  try {
    return await invoke<boolean>('has_public_storage_access')
  } catch {
    return true
  }
}

export async function requestPublicStorageAccess(): Promise<void> {
  try {
    await invoke('request_public_storage_access')
  } catch {
    // Android-only command; non-Android or mocked runtime ignores.
  }
}
