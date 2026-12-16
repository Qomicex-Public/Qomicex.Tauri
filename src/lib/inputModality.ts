// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useSyncExternalStore } from 'react'

export type InputModality = 'mouse' | 'touch'

function initialModality(): InputModality {
  if (typeof window === 'undefined') return 'mouse'
  const coarse = typeof window.matchMedia === 'function' &&
    window.matchMedia('(hover: none), (pointer: coarse)').matches
  const uaTouch = /Android|iPhone|iPad|iPod/i.test(navigator.userAgent)
  return coarse || uaTouch ? 'touch' : 'mouse'
}

let modality: InputModality = initialModality()
let installed = false
let lastTouchAt = 0
const listeners = new Set<() => void>()

function apply(next: InputModality) {
  if (modality === next) return
  modality = next
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.inputModality = next
  }
  listeners.forEach((fn) => fn())
}

/** 输入模式跟随实际指针类型：触摸/笔切 touch，鼠标移动或点击切 mouse（外接鼠标恢复 PC hover 行为）。 */
export function installInputModality() {
  if (installed || typeof window === 'undefined') return
  installed = true
  document.documentElement.dataset.inputModality = modality
  const onPointer = (event: PointerEvent) => {
    if (event.pointerType === 'touch' || event.pointerType === 'pen') {
      lastTouchAt = Date.now()
      apply('touch')
      return
    }
    if (event.pointerType === 'mouse' && Date.now() - lastTouchAt > 700) {
      apply('mouse')
    }
  }
  window.addEventListener('pointerdown', onPointer, true)
  window.addEventListener('pointermove', onPointer, true)
}

function subscribe(fn: () => void) {
  listeners.add(fn)
  return () => listeners.delete(fn)
}

export function useInputModality(): InputModality {
  return useSyncExternalStore(subscribe, () => modality, () => modality)
}
