// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useCallback, useEffect, useState } from 'react'

export interface HideOnScrollResult {
  hidden: boolean
  show: () => void
}

/**
 * 监听指定滚动元素，控制一块内容收起 / 展开。
 *
 * 下滑累计超过 `hideAfter` 收起，上滑超过 `showAfter` 展开，回到顶部（< `topSafe`）强制展开；
 * 用 rAF 节流，滚动事件里不做布局读取。滚动元素由调用方显式给出（本视图真正滚动的是内嵌列表，
 * 不是页面容器）。
 */
export function useHideOnScroll(
  scroller: HTMLElement | null,
  { hideAfter = 24, showAfter = 8, topSafe = 48 }: { hideAfter?: number; showAfter?: number; topSafe?: number } = {},
): HideOnScrollResult {
  const [hidden, setHidden] = useState(false)
  const show = useCallback(() => setHidden(false), [])

  useEffect(() => {
    if (!scroller) return

    let raf = 0
    let lastTop = scroller.scrollTop
    let lastMax = scroller.scrollHeight - scroller.clientHeight
    let downAcc = 0
    let upAcc = 0

    // 换滚动元素（切网格/列表视图）时从展开状态开始，避免沿用上一份列表的收起状态
    setHidden(false)
    lastTop = scroller.scrollTop
    lastMax = scroller.scrollHeight - scroller.clientHeight

    const onScroll = () => {
      if (raf) return
      raf = requestAnimationFrame(() => {
        raf = 0
        const top = scroller.scrollTop
        const max = scroller.scrollHeight - scroller.clientHeight
        const delta = top - lastTop
        const clamped = max < lastMax && top >= max - 1 && lastTop > max
        lastTop = top
        lastMax = max
        // 筛选详情收起/展开会改变列表高度，浏览器夹紧超界的 scrollTop 并派发 scroll；
        // 这不是用户上滑，不能因此撤销收起。
        if (clamped) return

        if (top < topSafe) {
          downAcc = 0
          upAcc = 0
          setHidden(false)
          return
        }
        // 位移按方向累计：慢速滑动每帧只有几像素，只看单帧永远到不了阈值
        if (delta > 0) {
          upAcc = 0
          downAcc += delta
          if (downAcc >= hideAfter) {
            downAcc = 0
            setHidden(true)
          }
        } else if (delta < 0) {
          downAcc = 0
          upAcc += -delta
          if (upAcc >= showAfter) {
            upAcc = 0
            setHidden(false)
          }
        }
      })
    }

    scroller.addEventListener('scroll', onScroll, { passive: true })
    return () => {
      scroller.removeEventListener('scroll', onScroll)
      if (raf) cancelAnimationFrame(raf)
    }
  }, [scroller, hideAfter, showAfter, topSafe])

  return { hidden, show }
}
