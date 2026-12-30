// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import * as React from "react"
import { createPortal } from "react-dom"
import { cn } from "../lib/cn.js"
import { readAnimConfig } from "../lib/anim.js"
import { isAndroidRuntime } from "../lib/platform.js"

import { Button } from "./Button.js"
import { Input } from "./Input.js"
import { Dialog, DialogHeader, DialogTitle, DialogBody, DialogFooter } from "./Dialog.js"

type MessageBoxType = "info" | "error" | "warning" | "success"

interface MessageBoxState {
  open: boolean
  type: MessageBoxType
  title: string
  message: string
  confirmText: string
  cancelText?: string
  resolve: ((value: boolean) => void) | null
}

interface PromptState {
  open: boolean
  title: string
  message: string
  defaultValue: string
  confirmText: string
  cancelText: string
  resolve: ((value: string | null) => void) | null
}

const ICON_CLASS: Record<MessageBoxType, string> = {
  info: "text-blue-400",
  error: "text-red-400",
  warning: "text-amber-400",
  success: "text-emerald-400",
}

interface ToastState {
  open: boolean
  message: string
  type: MessageBoxType
  count: number
}

interface MessageBoxMessages {
  ok: string
  cancel: string
  error: string
  warning: string
  success: string
  info: string
  input: string
  inputPlaceholder: string
}

const defaultMessages: MessageBoxMessages = {
  ok: 'OK',
  cancel: 'Cancel',
  error: 'Error',
  warning: 'Warning',
  success: 'Success',
  info: 'Info',
  input: 'Input',
  inputPlaceholder: 'Enter...',
}

interface MessageBoxContextValue {
  alert: (message: string, title?: string) => Promise<void>
  confirm: (message: string, title?: string) => Promise<boolean>
  choose: (message: string, confirmText: string, cancelText: string, title?: string) => Promise<boolean>
  error: (message: string, title?: string) => Promise<void>
  success: (message: string, title?: string) => Promise<void>
  prompt: (message: string, title?: string, defaultValue?: string) => Promise<string | null>
  notify: (message: string, type?: MessageBoxType) => void
}

const MessageBoxContext = React.createContext<MessageBoxContextValue>({
  alert: async () => {},
  confirm: async () => false,
  choose: async () => false,
  error: async () => {},
  success: async () => {},
  prompt: async () => null,
  notify: () => {},
})

function MessageIcon({ type, className }: { type: MessageBoxType; className?: string }) {
  const cls = cn('h-4 w-4 shrink-0', ICON_CLASS[type], className)
  switch (type) {
    case 'info':
      return <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4M12 8h.01"/></svg>
    case 'error':
      return <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><circle cx="12" cy="12" r="10"/><path d="M15 9l-6 6M9 9l6 6"/></svg>
    case 'warning':
      return <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="M10.29 3.86L1.82 18a2 2 0 001.71 3h16.94a2 2 0 001.71-3L13.71 3.86a2 2 0 00-3.42 0z"/><path d="M12 9v4M12 17h.01"/></svg>
    case 'success':
      return <svg className={cls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><circle cx="12" cy="12" r="10"/><path d="M9 12l2 2 4-4"/></svg>
  }
}

function MessageBoxProvider({ children, messages = defaultMessages }: { children: React.ReactNode; messages?: MessageBoxMessages }) {
  const [state, setState] = React.useState<MessageBoxState>({
    open: false, type: "info", title: "", message: "", confirmText: messages.ok, cancelText: undefined, resolve: null,
  })
  const [promptState, setPromptState] = React.useState<PromptState>({
    open: false, title: "", message: "", defaultValue: "", confirmText: messages.ok, cancelText: messages.cancel, resolve: null,
  })
  const promptInputRef = React.useRef<HTMLInputElement>(null)
  const [promptValue, setPromptValue] = React.useState("")
  const [toast, setToast] = React.useState<ToastState>({ open: false, message: '', type: 'info', count: 0 })
  const toastTimer = React.useRef<number | undefined>(undefined)
  // 退场期间保持挂载：open 变 false 后先播 120ms 淡出，再卸载
  const [toastMounted, setToastMounted] = React.useState(false)

  React.useEffect(() => {
    if (toast.open) {
      setToastMounted(true)
      return
    }
    if (!toastMounted) return
    const { enabled, multiplier } = readAnimConfig()
    if (!enabled) {
      setToastMounted(false)
      return
    }
    const timer = window.setTimeout(() => setToastMounted(false), 120 * multiplier)
    return () => window.clearTimeout(timer)
  }, [toast.open, toastMounted])

  const notify = React.useCallback((message: string, type: MessageBoxType = 'info') => {
    if (toastTimer.current !== undefined) clearTimeout(toastTimer.current)
    setToast((prev) => {
      if (prev.open && prev.message === message && prev.type === type) {
        return { ...prev, count: prev.count + 1 }
      }
      return { open: true, message, type, count: 1 }
    })
    toastTimer.current = window.setTimeout(() => setToast((t) => ({ ...t, open: false })), 3000)
  }, [])

  const show = React.useCallback((type: MessageBoxType, message: string, title?: string, confirmText = messages.ok, cancelText?: string): Promise<boolean> => {
    return new Promise((resolve) => {
      setState({
        open: true, type,
        title: title || (type === "error" ? messages.error : type === "warning" ? messages.warning : type === "success" ? messages.success : messages.info),
        message, confirmText, cancelText, resolve,
      })
    })
  }, [messages])

  const alert = React.useCallback((message: string, title?: string) => show("info", message, title).then(() => {}), [show])
  const confirm = React.useCallback((message: string, title?: string) => show("warning", message, title, messages.ok, messages.cancel), [show, messages])
  const choose = React.useCallback((message: string, confirmText: string, cancelText: string, title?: string) => show("info", message, title, confirmText, cancelText), [show])
  const error = React.useCallback((message: string, title?: string) => show("error", message, title).then(() => {}), [show])
  const success = React.useCallback((message: string, title?: string) => show("success", message, title).then(() => {}), [show])

  const prompt = React.useCallback((message: string, title?: string, defaultValue = ""): Promise<string | null> => {
    return new Promise((resolve) => {
      setPromptValue(defaultValue)
      setPromptState({
        open: true, title: title || messages.input, message, defaultValue, confirmText: messages.ok, cancelText: messages.cancel, resolve,
      })
    })
  }, [messages])

  React.useEffect(() => {
    if (promptState.open && !isAndroidRuntime()) {
      setTimeout(() => promptInputRef.current?.focus(), 50)
    }
  }, [promptState.open])

  function handleMessageBoxClose(result: boolean) {
    state.resolve?.(result)
    setState((prev) => ({ ...prev, open: false, resolve: null }))
  }

  function handlePromptClose(value: string | null) {
    promptState.resolve?.(value)
    setPromptState((prev) => ({ ...prev, open: false, resolve: null }))
  }

  const ctx = React.useMemo(() => ({ alert, confirm, choose, error, success, prompt, notify }), [alert, confirm, choose, error, success, prompt, notify])

  return (
    <MessageBoxContext.Provider value={ctx}>
      {children}

      <Dialog open={state.open} onClose={() => handleMessageBoxClose(false)} overlayClassName="z-top">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <MessageIcon type={state.type} />
            {state.title}
          </DialogTitle>
        </DialogHeader>
        <DialogBody>
          <p className="text-sm leading-relaxed">{state.message}</p>
        </DialogBody>
        <DialogFooter>
          {state.cancelText && (
            <Button variant="secondary" onClick={() => handleMessageBoxClose(false)}>
              {state.cancelText}
            </Button>
          )}
          <Button
            variant={state.type === "error" ? "destructive" : "default"}
            onClick={() => handleMessageBoxClose(true)}
          >
            {state.confirmText}
          </Button>
        </DialogFooter>
      </Dialog>

      <Dialog open={promptState.open} onClose={() => handlePromptClose(null)} overlayClassName="z-top" initialFocus={isAndroidRuntime() ? "container" : "first"}>
        <DialogHeader>
          <DialogTitle>{promptState.title}</DialogTitle>
        </DialogHeader>
        <DialogBody className="space-y-3">
          <p className="text-sm leading-relaxed text-muted-foreground">{promptState.message}</p>
          <Input
            ref={promptInputRef}
            value={promptValue}
            onChange={(e) => setPromptValue(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                handlePromptClose(promptValue)
              }
            }}
            placeholder={messages.inputPlaceholder}
          />
        </DialogBody>
        <DialogFooter>
          <Button variant="secondary" onClick={() => handlePromptClose(null)}>
            {promptState.cancelText}
          </Button>
          <Button onClick={() => handlePromptClose(promptValue)}>
            {promptState.confirmText}
          </Button>
        </DialogFooter>
      </Dialog>
      {toastMounted && createPortal(
        <div
          key={toast.count}
          className={cn(
            'fixed bottom-6 right-6 z-toast flex w-fit max-w-toast-sm items-center gap-2.5 rounded-xl border border-border/50 bg-popover/90 px-4 py-3 text-sm shadow-2xl backdrop-blur-lg glass-surface',
            toast.open ? 'animate-zoom-fade-in' : 'animate-zoom-fade-out pointer-events-none'
          )}
        >
          <MessageIcon type={toast.type} />
          <span>{toast.count > 1 ? `${toast.message} x${toast.count}` : toast.message}</span>
        </div>,
        document.body
      )}
    </MessageBoxContext.Provider>
  )
}

function useMessageBox(): MessageBoxContextValue {
  return React.useContext(MessageBoxContext)
}

export { MessageBoxProvider, useMessageBox }
