// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useState, useRef, useEffect, useCallback } from 'react'
import { createPortal } from 'react-dom'
import { cn } from '../lib/cn.js'
import gsap from 'gsap'
import { readAnimConfig, EASE_IN, EASE_OUT, withGpu } from '../lib/anim.js'
import { useFloatingPosition } from '../hooks/useFloatingPosition.js'
import { isAndroidRuntime } from '../lib/platform.js'

interface SelectOptionProps {
  value: string
  children: React.ReactNode
  disabled?: boolean
  icon?: React.ReactNode
}

export function SelectOption({ children }: SelectOptionProps) {
  return <>{children}</>
}

export function SelectDivider() {
  return null
}

interface SelectProps {
  value: string
  onChange: (value: string) => void
  children: React.ReactNode
  className?: string
  placeholder?: string
  disabled?: boolean
}

export function Select({ value, onChange, children, className, placeholder, disabled }: SelectProps) {
  const [open, setOpen] = useState(false)
  const [isClosing, setIsClosing] = useState(false)
  const [search, setSearch] = useState('')
  const triggerRef = useRef<HTMLButtonElement>(null)
  const popupRef = useRef<HTMLDivElement>(null)
  const searchRef = useRef<HTMLInputElement>(null)
  const popupAnimRef = useRef<HTMLDivElement>(null)
  const closeAnimRef = useRef<gsap.core.Tween | null>(null)
  const floating = useFloatingPosition(triggerRef, { maxHeight: 288 }, open || isClosing)

  const options: { value: string; label: string; disabled: boolean; isDivider: boolean; icon?: React.ReactNode }[] = []
  let selectedLabel: React.ReactNode = placeholder || ''

  function collect(el: React.ReactNode) {
    React.Children.forEach(el, (child) => {
      if (!React.isValidElement(child)) return
      const p = child.props as Record<string, unknown>
      if (child.type === React.Fragment) {
        collect(p.children as React.ReactNode)
      } else if (child.type === SelectDivider) {
        options.push({ value: '', label: '', disabled: true, isDivider: true })
      } else if (child.type === SelectOption) {
        const label = React.Children.toArray(p.children as React.ReactNode).join('')
        options.push({ value: String(p.value), label, disabled: !!p.disabled, isDivider: false, icon: p.icon as React.ReactNode })
        if (String(p.value) === value && !p.disabled) {
          selectedLabel = <>{p.icon as React.ReactNode}<span className="truncate">{label}</span></>
        }
      }
    })
  }
  collect(children)

  const close = useCallback(() => {
    // 防重入：退出动画进行中再次 close 直接忽略
    if (closeAnimRef.current) return

    const popup = popupAnimRef.current
    const { enabled, multiplier } = readAnimConfig()
    if (!popup || !enabled) {
      setOpen(false)
      setSearch('')
      return
    }

    setIsClosing(true)

    const duration = 0.12 * multiplier
    closeAnimRef.current = gsap.to(popup, {
      opacity: 0,
      scale: 0.94,
      y: -4,
      duration,
      ease: EASE_OUT,
      ...withGpu({}),
      onComplete: () => {
        closeAnimRef.current = null
        setIsClosing(false)
        setOpen(false)
        setSearch('')
      }
    })
  }, [])

  const handleClickOutside = useCallback((e: MouseEvent) => {
    if (triggerRef.current?.contains(e.target as Node)) return
    if (popupRef.current?.contains(e.target as Node)) return
    close()
  }, [close])

  useEffect(() => {
    if (!open) return
    document.addEventListener('mousedown', handleClickOutside)
    return () => document.removeEventListener('mousedown', handleClickOutside)
  }, [open, handleClickOutside])

  // GSAP 弹出动画
  useEffect(() => {
    if (!open) return
    // 退出动画中重开：终止退出动画并复位状态
    if (closeAnimRef.current) {
      closeAnimRef.current.kill()
      closeAnimRef.current = null
      setIsClosing(false)
    }
    if (!popupAnimRef.current) return

    const { enabled, multiplier } = readAnimConfig()
    if (!enabled) return

    const duration = 0.15 * multiplier

    gsap.fromTo(popupAnimRef.current,
      { opacity: 0, scale: 0.94, y: -4 },
      {
        opacity: 1,
        scale: 1,
        y: 0,
        duration,
        ease: EASE_IN,
        ...withGpu({})
      }
    )
  }, [open])

  function openPopup() {
    setOpen(true)
    // 安卓打开下拉时不自动聚焦搜索框，避免未点击输入框就弹出软键盘。
    if (!isAndroidRuntime()) requestAnimationFrame(() => searchRef.current?.focus())
  }

  const handleSelect = (optValue: string) => {
    onChange(optValue)
    close()
    triggerRef.current?.focus()
  }

  return (
    <div className={cn('relative', className)}>
      <button
        ref={triggerRef}
        type="button"
        disabled={disabled}
        onClick={() => open ? close() : openPopup()}
        className={cn(
          'flex h-9 w-full items-center justify-between gap-1 rounded-md border border-input bg-background/60 px-3 py-1 text-sm shadow-sm backdrop-blur-sm transition-colors',
          'focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring',
          'disabled:cursor-not-allowed disabled:opacity-50',
          open && 'ring-1 ring-ring',
          !value && 'text-muted-foreground'
        )}
      >
        <span className="flex min-w-0 items-center gap-2 truncate">{selectedLabel}</span>
        <svg className={cn('h-3 w-3 shrink-0 text-muted-foreground transition-transform', open && 'rotate-180')} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M6 9l6 6 6-6"/></svg>
      </button>

      {(open || isClosing) && createPortal(
        <div
          ref={(el) => {
            popupRef.current = el
            popupAnimRef.current = el
          }}
          style={floating.style}
          className="rounded-lg border border-border/50 bg-popover p-1 shadow-xl"
        >
          <div className="max-h-72 overflow-y-auto">
            {options.length > 6 && (
              <div className="relative mb-1">
                <svg className="pointer-events-none absolute left-2.5 top-1/2 h-3 w-3 -translate-y-1/2 text-muted-foreground" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><circle cx="11" cy="11" r="8"/><path d="M21 21l-4.35-4.35"/></svg>
                <input
                  ref={searchRef}
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  placeholder=""
                  className="h-8 w-full rounded-md border-0 bg-muted pl-7 pr-2 text-xs text-foreground outline-none ring-1 ring-inset ring-border focus:ring-primary"
                />
              </div>
            )}
            {(() => {
              const filtered = options.filter((o) => o.isDivider || !search || o.label.toLowerCase().includes(search.toLowerCase()))
              return filtered.length === 0 ? (
                <div className="px-3 py-2 text-xs text-muted-foreground" />
              ) : (
                filtered.map((opt, i) =>
                  opt.isDivider ? (
                    <div key={`div-${i}`} className="my-1 border-t border-border" />
                  ) : (
                      <button
                          key={opt.value}
                          type="button"
                          disabled={opt.disabled}
                          onClick={() => !opt.disabled && handleSelect(opt.value)}
                          className={cn(
                            'animate-zoom-fade-in flex w-full items-center gap-2 rounded-md px-3 py-1.5 text-left text-sm transition-colors',
                            opt.disabled
                              ? 'cursor-not-allowed text-muted-foreground/50'
                              : opt.value === value
                                ? 'bg-primary/10 text-primary font-medium'
                                : 'text-foreground hover:bg-accent'
                          )}
                          style={{ animationDelay: `${Math.min(i * 12, 120)}ms`, animationFillMode: 'both' }}
                        >
                          {opt.icon}
                          <span className="min-w-0 truncate">{opt.label}</span>
                        </button>
                  )
                )
              )
            })()}
          </div>
        </div>,
        document.body
      )}
    </div>
  )
}
