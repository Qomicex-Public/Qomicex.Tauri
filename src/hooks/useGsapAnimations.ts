// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { useCallback, useLayoutEffect, useMemo, useRef, type RefObject } from 'react'
import gsap from 'gsap'
import { containsGlass, gpuVars, readMotion, sec } from '../lib/motion.ts'
import { queueGlassRepaint } from './useGlassRepaint.ts'
import { computeListDiff, isTailAppend, type ListRectInput } from './listDiff.ts'
/** 单次最多逐项动画的条目数：覆盖首屏（网格 6 列 × 5~6 行） */
const MAX_ANIMATE_ITEMS = 35
/** 滚动后多久内不播动画（毫秒）：避免滚动与补间抢主线程 */
const SCROLL_QUIET_MS = 150

interface AnimatedListOptions {
  /** 仅用于没有自身 transform 的实例菜单外层。 */
  batchWrapperMoves?: boolean
  x?: number
  y?: number
  scale?: number
  /** 秒，未乘倍率 */
  stagger?: number
  /** 秒，未乘倍率 */
  duration?: number
  /** 秒，未乘倍率 */
  exitDuration?: number
}

interface SnapshotEntry {
  el: HTMLElement
  top: number
  left: number
  width: number
  height: number
}

function keyOf(el: Element, index: number): string {
  const own = (el as HTMLElement).dataset.key
  if (own) return own
  // 卡片常被 ContextMenu 之类的无 key 包装器裹一层：取第一个带 data-key 的后代，
  // 否则退化为下标 key，头/中插入时会误判成整组替换
  const nested = el.querySelector('[data-key]')?.getAttribute('data-key')
  return nested ?? `\u0000idx-${index}`
}

function measure(el: HTMLElement): SnapshotEntry {
  const rect = el.getBoundingClientRect()
  return { el, top: rect.top, left: rect.left, width: rect.width, height: rect.height }
}

function inViewport(entry: SnapshotEntry): boolean {
  return entry.top < window.innerHeight && entry.top + entry.height > 0
}

function findScrollParent(start: HTMLElement | null): HTMLElement | null {
  // 从列表节点自身开始：Instances 的远程网格/列表把 ref 直接绑在 overflow-y-auto 容器上
  let node: HTMLElement | null = start
  while (node) {
    const style = getComputedStyle(node)
    if (/(auto|scroll|overlay)/.test(style.overflowY)) return node
    node = node.parentElement
  }
  return null
}

/**
 * 列表动效：DOM 变更驱动（MutationObserver）+ 位置快照 FLIP。
 *
 * 与旧实现的区别（ADR 见 docs/juni-dev-docs/6-UI/UI动画优化方案.md 3.5.1）：
 * - 不再依赖调用方手写 deps：任何子节点增删都会重新差分，忘记声明依赖不会再丢动画
 * - 头/中/尾插入都播；已有条目用 FLIP 让位，不再瞬移
 * - 删除是逐项退场（按旧位置克隆），不是整块重播
 * - 新旧 key 交集 < 35% 判为整组替换，改为快淡入，避免几十条 tween 打架
 * - 玻璃卡只做 opacity（祖先 transform 会让 backdrop-filter 停止采样，见 ADR-141 5.1）
 *
 * `deps` 参数保留只为兼容现有调用点，已不再参与判定。
 */
export function useAnimatedList<T extends HTMLElement>(
  _deps: unknown[] = [],
  options?: AnimatedListOptions,
): RefObject<T | null> {
  const elementRef = useRef<T | null>(null)
  const optionsRef = useRef(options)
  optionsRef.current = options

  const snapshotRef = useRef<Map<string, SnapshotEntry>>(new Map())
  const targetRef = useRef<HTMLElement | null>(null)
  const observerRef = useRef<MutationObserver | null>(null)
  const tweensRef = useRef(new Map<gsap.core.Tween, HTMLElement>())
  const clonesRef = useRef(new Map<string, { clone: HTMLElement; tween: gsap.core.Tween }>())
  const lastScrollAtRef = useRef(0)
  const scrollTopRef = useRef(0)
  const scrollerRef = useRef<HTMLElement | null>(null)
  const detachRef = useRef<() => void>(() => {})
  const stopMoves = useRef<(() => void) | null>(null)

  const animate = useCallback((el: HTMLElement) => {
    const interrupted = !!stopMoves.current
    stopMoves.current?.()
    const motion = readMotion()
    const opts = optionsRef.current ?? {}

    const children = Array.from(el.children).filter(
      (child): child is HTMLElement => child instanceof HTMLElement,
    )
    const next = new Map<string, SnapshotEntry>()
    children.forEach((child, index) => next.set(keyOf(child, index), measure(child)))

    const prevSnapshot = snapshotRef.current
    snapshotRef.current = next

    const tweens = tweensRef.current
    const clones = clonesRef.current
    for (const [key, { clone, tween }] of clones) {
      if (!next.has(key)) continue
      tween.kill()
      clone.remove()
      clones.delete(key)
    }
    for (const [tween, owner] of tweens) {
      if (owner.parentElement === el || owner.isConnected) continue
      tween.kill()
      tweens.delete(tween)
    }
    const track = (owner: HTMLElement, tween: gsap.core.Tween) => {
      // 无延迟的零时长补间在构造时已经同步执行了 onComplete。
      if (tween.totalDuration() === 0 && tween.delay() === 0) return
      const complete = tween.eventCallback('onComplete')
      tweens.set(tween, owner)
      tween.eventCallback('onInterrupt', () => { tweens.delete(tween) })
      tween.eventCallback('onComplete', () => {
        tweens.delete(tween)
        complete?.()
      })
    }

    // 关闭动画 / reduced-motion：不写任何内联样式，直接落终态
    if (!motion.enabled) return
    if (children.length === 0 && prevSnapshot.size === 0) return

    // 滚动期间的变更：只跳过 FLIP 与退场（它们会与滚动抢帧），新增项仍要淡入——
    // 自动翻页恰好发生在「用户正在滚到底部」时，一刀切会让新内容直接跳出来。
    const initial = prevSnapshot.size === 0
    // 两次快照之间可能发生过滚动：旧快照的 top 用的是当时的 scrollTop。
    // 先补偿滚动位移再算 FLIP，否则「滚动后删除一项」会把没动过的行拉回原处。
    const currentScroll = scrollerRef.current?.scrollTop ?? 0
    const scrollDelta = initial ? 0 : currentScroll - scrollTopRef.current
    scrollTopRef.current = currentScroll

    const scrolling = !initial && performance.now() - lastScrollAtRef.current < SCROLL_QUIET_MS

    const prevRects: ListRectInput[] = [...prevSnapshot.entries()].map(([key, entry]) => ({
      key, top: entry.top - scrollDelta, left: entry.left,
    }))
    const nextRects: ListRectInput[] = [...next.entries()].map(([key, entry]) => ({
      key, top: entry.top, left: entry.left,
    }))
    const diff = computeListDiff(prevRects, nextRects)

    const staggerBase = opts.stagger ?? 0.05
    const enterDuration = sec((opts.duration ?? 0.25) * 1000, motion)
    const exitDuration = sec((opts.exitDuration ?? 0.23) * 1000, motion)
    const replaceDuration = sec(140, motion)
    const moveDuration = sec(220, motion)

    // ---- 整组替换：不做逐项位移/退场，只把新内容淡进来 ----
    if (diff.replace) {
      const targets = [...next.values()].filter(inViewport).slice(0, MAX_ANIMATE_ITEMS)
      targets.forEach((entry) => {
        const node = entry.el
        gsap.killTweensOf(node)
        track(node, gsap.fromTo(node,
          { opacity: 0 },
          {
            opacity: 1,
            duration: replaceDuration,
            ease: 'power2.out',
            overwrite: 'auto',
            onComplete: () => {
              gsap.set(node, { clearProps: 'opacity' })
              queueGlassRepaint()
            },
          }))
      })
      return
    }

    // ---- 逐项退场：按旧位置克隆到 body，播完移除 ----
    // 搜索/筛选会让大量条目同时消失，逐条克隆会飞出几十块碎片：
    // 只有「少量删除」才播退场，大量消失交给 replace/静默处理。
    const animatedExitLimit = Math.max(3, Math.round(prevSnapshot.size * 0.3))
    const exitTargets = !scrolling && diff.exit.length <= animatedExitLimit
      ? diff.exit
        .flatMap((key) => {
          const entry = prevSnapshot.get(key)
          return entry && inViewport(entry) ? [{ key, entry }] : []
        })
        .slice(0, MAX_ANIMATE_ITEMS)
      : []

    for (const { key, entry } of exitTargets) {
      const clone = entry.el.cloneNode(true) as HTMLElement
      clone.removeAttribute('id')
      // 克隆体不应进入键盘焦点顺序（行内有 tabIndex/按钮）
      clone.inert = true
      clone.setAttribute('aria-hidden', 'true')
      clone.style.position = 'fixed'
      clone.style.left = `${entry.left}px`
      clone.style.top = `${entry.top}px`
      clone.style.width = `${entry.width}px`
      clone.style.height = `${entry.height}px`
      clone.style.margin = '0'
      clone.style.transform = 'none'
      clone.style.opacity = '1'
      clone.style.pointerEvents = 'none'
      clone.style.zIndex = '9999'
      clone.dataset.animClone = ''
      document.body.appendChild(clone)
      const tween = gsap.to(clone, {
        opacity: 0,
        y: -8,
        scale: 0.96,
        duration: exitDuration,
        ease: 'power2.in',
        force3D: motion.gpu,
        onComplete: () => {
          clone.remove()
          if (clones.get(key)?.clone === clone) clones.delete(key)
          queueGlassRepaint()
        },
      })
      if (clone.isConnected) clones.set(key, { clone, tween })
    }

    // ---- 逐项入场：新增 key，按 DOM 顺序错位 ----
    // 只有「旧序列仍是新序列的前缀」才算真正的尾部追加；头部/中间插入也要跑 FLIP。
    const prevKeysOrdered = prevRects.map((rect) => rect.key)
    const nextKeysOrdered = nextRects.map((rect) => rect.key)
    const isAppend =
      diff.enter.length > 0 &&
      diff.exit.length === 0 &&
      isTailAppend(prevKeysOrdered, nextKeysOrdered)
    const enterKeys = diff.enter.slice(0, MAX_ANIMATE_ITEMS)
    enterKeys.forEach((key, index) => {
      const entry = next.get(key)
      if (!entry) return
      const node = entry.el
      const glass = containsGlass(node)
      const delay = Math.min(staggerBase, 0.5 / Math.max(enterKeys.length, 1)) * index * motion.multiplier


      const from: gsap.TweenVars = { opacity: 0 }
      const opacityOnly = glass && opts.batchWrapperMoves
      const to: gsap.TweenVars = {
        opacity: 1,
        duration: enterDuration,
        delay,
        ease: 'power3.out',
        overwrite: 'auto',
        ...(opacityOnly ? {} : gpuVars(motion)),
        onComplete: () => {
          gsap.set(node, { clearProps: opacityOnly ? 'opacity' : 'transform,opacity' })
          queueGlassRepaint()
        },
      }

      if (glass) {
        // 玻璃卡不能整体位移（祖先 transform 会打断 backdrop 采样），
        // 改为让卡「内容」上滑：卡片淡入 + 内部文字/图标位移，既有层次又不丢模糊。
        const glassEl = node.matches('.glass-surface')
          ? node
          : node.querySelector<HTMLElement>('.glass-surface')
        if (glassEl) {
          const content = Array.from(glassEl.children).filter(
            (child): child is HTMLElement => child instanceof HTMLElement,
          ).slice(0, 6)
          if (content.length > 0) {
            track(node, gsap.fromTo(content,
              { y: opts.y ?? 10 },
              {
                y: 0,
                duration: enterDuration * 1.1,
                delay,
                stagger: 0.01 * motion.multiplier,
                ease: 'power3.out',
                overwrite: 'auto',
                ...gpuVars(motion),
                onComplete: () => gsap.set(content, { clearProps: 'transform' }),
              }))
          }
        }
      } else {
        if (opts.x !== undefined) { from.x = opts.x; to.x = 0 }
        if (opts.y !== undefined) { from.y = opts.y; to.y = 0 }
        if (opts.scale !== undefined) { from.scale = opts.scale; to.scale = 1 }
      }
      track(node, gsap.fromTo(node, from, to))
    })

    // ---- FLIP：位置变化的旧条目补间到新位置 ----
    if (opts.batchWrapperMoves) {
      if (scrolling || (isAppend && !interrupted)) return
      const moves: { entry: SnapshotEntry; dx: number; dy: number; content?: HTMLElement[] }[] = []
      const blur = (document.documentElement.dataset.material ?? 'default') !== 'default'
      for (const move of diff.move) {
        const entry = next.get(move.key)
        if (!entry || !inViewport(entry)) continue
        const glass = blur && entry.el.querySelector<HTMLElement>('.glass-surface')
        const content = glass
          ? Array.from(glass.children).filter((child): child is HTMLElement =>
            child instanceof HTMLElement && !containsGlass(child))
          : undefined
        moves.push({ ...move, entry, content })
        if (moves.length === MAX_ANIMATE_ITEMS) break
      }
      if (!moves.length) return

      const state = { remaining: 1 }
      const render = () => {
        for (const { entry, dx, dy, content } of moves) {
          const x = dx * state.remaining
          const y = dy * state.remaining
          if (content) {
            for (const child of content) child.style.translate = `${x}px ${y}px`
            continue
          }
          entry.el.style.transform = motion.gpu
            ? `translate3d(${x}px,${y}px,0)`
            : `translate(${x}px,${y}px)`
        }
      }
      const clear = () => {
        for (const { entry, content } of moves) {
          if (content) {
            for (const child of content) child.style.translate = ''
          } else entry.el.style.transform = ''
        }
        stopMoves.current = null
      }
      render()
      const tween = gsap.to(state, {
        remaining: 0,
        duration: moveDuration,
        ease: 'power3.out',
        onUpdate: render,
        onComplete: () => {
          clear()
          queueGlassRepaint()
        },
      })
      stopMoves.current = () => {
        tween.kill()
        // 连续筛选时从当前屏幕位置接续，清除旧位移后再测新布局。
        for (const { entry, dx, dy } of moves) {
          entry.left += dx * state.remaining
          entry.top += dy * state.remaining
        }
        clear()
      }
      return
    }
    if (!isAppend && !scrolling) for (const move of diff.move) {
      const entry = next.get(move.key)
      if (!entry || !inViewport(entry)) continue
      const node = entry.el
      // 只停位移补间：保留可能还在跑的入场 opacity（否则该行会停在半透明）
      gsap.killTweensOf(node, 'x,y')
      track(node, gsap.fromTo(node,
        { x: move.dx, y: move.dy },
        {
          x: 0,
          y: 0,
          duration: moveDuration,
          ease: 'power3.out',
          overwrite: 'auto',
          ...gpuVars(motion),
          onComplete: () => {
            gsap.set(node, { clearProps: 'transform' })
            queueGlassRepaint()
          },
        }))
    }
  }, [])

  const attach = useCallback((el: HTMLElement) => {
    if (targetRef.current === el) return
    detachRef.current()

    targetRef.current = el
    snapshotRef.current = new Map()

    const scroller = findScrollParent(el)
    scrollerRef.current = scroller
    scrollTopRef.current = scroller?.scrollTop ?? 0
    const onScroll = () => { lastScrollAtRef.current = performance.now() }
    scroller?.addEventListener('scroll', onScroll, { passive: true })

    // DOM 变更即差分：mutation 回调在 paint 前执行，不会先闪一帧终态
    const observer = new MutationObserver(() => animate(el))
    observer.observe(el, { childList: true })
    observerRef.current = observer

    detachRef.current = () => {
      stopMoves.current?.()
      observer.disconnect()
      observerRef.current = null
      scroller?.removeEventListener('scroll', onScroll)
      for (const tween of tweensRef.current.keys()) tween.kill()
      tweensRef.current.clear()
      for (const { clone, tween } of clonesRef.current.values()) {
        tween.kill()
        clone.remove()
      }
      clonesRef.current.clear()
      targetRef.current = null
      snapshotRef.current = new Map()
      scrollerRef.current = null
    }

    // 首屏：把已有子节点当作一次「全部新增」，播放入场（不播退场）
    animate(el)
  }, [animate])

  // 用带 setter 的 ref 对象而不是普通 useRef：列表被 ContentTransition 拖到骨架
  // 退场之后才挂载时，页面组件不会再渲染一次，layout effect 不会再跑；setter 在
  // commit 阶段立即挂载，不会漏掉首屏入场，也不需要定时轮询。
  const ref = useMemo<RefObject<T | null>>(() => ({
    get current() {
      return elementRef.current
    },
    set current(el) {
      elementRef.current = el
      if (el) attach(el)
      else detachRef.current()
    },
  }), [attach])

  // 卸载时断开观察者、终止补间、清掉残留克隆
  useLayoutEffect(() => () => detachRef.current(), [])

  return ref
}

/**
 * 展开/折叠：先测内容高度，再动画自身高度。
 *
 * 修复：旧实现未 killTweensOf，快速连点时上一轮的 onComplete 会把
 * `display/height` 写成相反的终态。现在每轮先终止旧补间，并在结束时统一
 * 复位四个内联值；动画关闭时直接落终值。
 */
export function useExpandAnimation(
  isExpanded: boolean,
  options?: { duration?: number },
): RefObject<HTMLDivElement | null> {
  const ref = useRef<HTMLDivElement>(null)
  const mountedRef = useRef(false)
  const prevExpandedRef = useRef(isExpanded)

  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return

    const settle = (expanded: boolean) => {
      el.style.overflow = ''
      el.style.opacity = expanded ? '1' : '0'
      el.style.height = expanded ? 'auto' : ''
      el.style.display = expanded ? 'block' : 'none'
    }

    // 首次挂载只落终态，不播动画（否则进入设置页时所有折叠面板会先展开一次）
    if (!mountedRef.current) {
      mountedRef.current = true
      prevExpandedRef.current = isExpanded
      settle(isExpanded)
      return
    }

    if (prevExpandedRef.current === isExpanded) return
    prevExpandedRef.current = isExpanded

    const motion = readMotion()
    const durationMs = (options?.duration ?? 0.25) * 1000

    gsap.killTweensOf(el)

    if (!motion.enabled) {
      settle(isExpanded)
      return
    }

    el.style.overflow = 'hidden'

    if (isExpanded) {
      el.style.display = 'block'
      const height = el.scrollHeight
      gsap.fromTo(el,
        { height: 0, opacity: 0 },
        {
          height,
          opacity: 1,
          duration: sec(durationMs * 0.88, motion),
          ease: 'power4.out',
          overwrite: 'auto',
          onComplete: () => {
            el.style.height = 'auto'
            el.style.overflow = ''
          },
        })
      return
    }

    gsap.to(el, {
      height: 0,
      opacity: 0,
      duration: sec(durationMs * 0.64, motion),
      ease: 'power3.in',
      overwrite: 'auto',
      onComplete: () => {
        el.style.display = 'none'
        el.style.height = ''
        el.style.overflow = ''
      },
    })
  }, [isExpanded, options?.duration])

  return ref
}
