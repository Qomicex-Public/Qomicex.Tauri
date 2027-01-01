// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect } from 'react'

const REPAINT_CLASS = 'glass-repaint'

function needsRepaint(): boolean {
  return (document.documentElement.dataset.material ?? 'default') !== 'default'
}

/**
 * 强制玻璃表面重新采样背景（WebView2/Chromium 的 backdrop-filter 首帧问题）。
 *
 * 症状：`.glass-surface` 首帧/动态插入时不显示 blur，鼠标移入触发一次重绘才恢复。
 * 这里把 `backdrop-filter` 临时设为 none 再恢复，强制合成器重建 backdrop 效果
 * ——等价于 hover 触发的那次重绘，但只在少数时机执行一次。
 */
function repaintGlass(): void {
  const root = document.documentElement
  // 默认材质本来就没有 blur，跳过。
  if (!needsRepaint()) return
  root.classList.add(REPAINT_CLASS)
  // 读取布局强制样式重算；add/remove 在同一任务内完成，不会实际画出一帧无 blur 的状态。
  void document.body.offsetHeight
  root.classList.remove(REPAINT_CLASS)
}

let repaintScheduled = 0

/**
 * 动画结束时立即补一次重采样（rAF 合批）。
 *
 * `useGlassRepaint` 里的 450ms 定时器是在「猜」动画结束时间；动画原语
 * （Reveal / Presence / useAnimatedList / ContentTransition）在完成回调里
 * 调用本函数，模糊恢复时机才准确，不再依赖鼠标移入。
 */
export function queueGlassRepaint(): void {
  if (repaintScheduled || !needsRepaint()) return
  repaintScheduled = window.requestAnimationFrame(() => {
    repaintScheduled = 0
    repaintGlass()
  })
}

/**
 * 在 Layout 调用：路由切换、背景媒体加载、玻璃表面动态插入、材质切换后
 * 各补一次重采样。不依赖具体页面的动画实现，覆盖所有页面的卡片。
 */
export function useGlassRepaint(routeKey: string): void {
  // 路由切换：入场动画期间（约 150-300ms）合成层在变，动画结束后再补一次。
  useEffect(() => {
    const first = window.setTimeout(queueGlassRepaint, 0)
    const settled = window.setTimeout(queueGlassRepaint, 450)
    return () => {
      clearTimeout(first)
      clearTimeout(settled)
    }
  }, [routeKey])

  useEffect(() => {
    const onMediaLoad = (e: Event) => {
      if (e.target instanceof HTMLImageElement || e.target instanceof HTMLVideoElement) queueGlassRepaint()
    }

    const cards = new MutationObserver((mutations) => {
      if (repaintScheduled) return
      for (const mutation of mutations) {
        for (const node of mutation.addedNodes) {
          if (
            node instanceof Element &&
            (node.matches('.glass-surface') || node.querySelector('.glass-surface'))
          ) {
            queueGlassRepaint()
            return
          }
        }
      }
    })

    const stopWatching = () => {
      cards.disconnect()
      document.removeEventListener('load', onMediaLoad, true)
    }
    const watchMaterial = () => {
      if (!needsRepaint()) {
        stopWatching()
        return
      }
      cards.observe(document.body, { childList: true, subtree: true })
      document.addEventListener('load', onMediaLoad, true)
    }

    const material = new MutationObserver(() => {
      watchMaterial()
      queueGlassRepaint()
    })
    material.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-material'],
    })
    watchMaterial()

    return () => {
      material.disconnect()
      stopWatching()
    }
  }, [])
}
