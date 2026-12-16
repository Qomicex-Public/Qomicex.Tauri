// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core'
import { IS_ANDROID_BUILD } from '../lib/platform.ts'

function isAndroidRuntime(): boolean {
  return IS_ANDROID_BUILD || (typeof navigator !== 'undefined' && /Android/i.test(navigator.userAgent))
}

export async function hasPublicStorageAccess(): Promise<boolean> {
  if (!isAndroidRuntime()) return true
  return invoke<boolean>('has_public_storage_access')
}

export async function requestPublicStorageAccess(): Promise<void> {
  if (!isAndroidRuntime()) return
  await invoke('request_public_storage_access')
}
