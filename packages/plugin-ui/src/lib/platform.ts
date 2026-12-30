// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

export function isAndroidRuntime(): boolean {
  if (typeof document === 'undefined') return false
  if (document.documentElement.dataset.platform === 'android') return true
  return typeof navigator !== 'undefined' && /Android/i.test(navigator.userAgent)
}
