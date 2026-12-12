// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { API_BASE, apiFetch, setApiBase } from './client.ts'

/**
 * 传输层选择：
 * - 移动端（ADR-146）：没有 sidecar，后端跑在启动器进程内。经 `backend_base_url`
 *   命令拿回环 base URL 与 token，直接走 HTTP（SSE 用 fetch reader，不设
 *   `__QOMICEX_IPC__`）。
 * - Tauri 内：端到端探测（fetch 协议 URL 的 /ping 断言 pong）成功后把 API_BASE
 *   切到 qomicex:// 协议地址。Windows origin 形态是 http://qomicex.localhost，
 *   其余平台 qomicex://localhost；两种候选都试，首个通过者胜出。
 *   端到端而非仅 invoke：协议转发器→管道→后端整链路可用才算数。
 * - 纯浏览器/IPC 不可用：保持 HTTP :5000（Playwright 调试、CI 脚本依赖此路径）。
 */
const PROBE_TIMEOUT_MS = 2_000

let transportResolved = false

function ipcBaseCandidates(): string[] {
  return navigator.userAgent.includes('Windows')
    ? ['http://qomicex.localhost/api', 'qomicex://localhost/api']
    : ['qomicex://localhost/api', 'http://qomicex.localhost/api']
}

/** Android / iOS WebView：桌面没有这两个平台标识。 */
function isMobileRuntime(): boolean {
  return '__TAURI_INTERNALS__' in window && /Android|iPhone|iPad|iPod/i.test(navigator.userAgent)
}

async function probeIpcBase(base: string): Promise<boolean> {
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), PROBE_TIMEOUT_MS)
  try {
    const res = await fetch(`${base}/ping`, { signal: controller.signal })
    return res.ok && (await res.text()) === 'pong'
  } catch {
    return false
  } finally {
    clearTimeout(timer)
  }
}

/** 幂等：已解析直接返回；未解析时逐候选端到端尝试。由健康轮询每轮调用以重试。 */
export async function initApiTransport(): Promise<void> {
  if (!('__TAURI_INTERNALS__' in window) || transportResolved) return
  if (isMobileRuntime()) {
    try {
      const { invoke } = await import('@tauri-apps/api/core')
      const endpoint = await invoke<{ baseUrl: string; token: string }>('backend_base_url')
      setApiBase(`${endpoint.baseUrl}/api`, endpoint.token)
      transportResolved = true
      console.log('[ipc] transport switched to embedded backend:', API_BASE)
    } catch (e) {
      // 后端还没起来：不置 transportResolved，健康轮询下一轮重试。
      console.error('[ipc] embedded backend unavailable:', e)
    }
    return
  }
  for (const base of ipcBaseCandidates()) {
    if (await probeIpcBase(base)) {
      transportResolved = true
      ;(globalThis as Record<string, unknown>).__QOMICEX_IPC__ = true
      setApiBase(base)
      console.log('[ipc] transport switched to pipe:', API_BASE)
      return
    }
  }
}

export function isIpcMode(): boolean {
  return Boolean((globalThis as Record<string, unknown>).__QOMICEX_IPC__)
}

// --- 流式通道 ---

/** 非 2xx 流响应的统一错误（与 fetch !res.ok 语义对齐） */
export class StreamStatusError extends Error {
  readonly status: number
  constructor(status: number) {
    super(`Stream failed: ${status}`)
    this.name = 'StreamStatusError'
    this.status = status
  }
}

export interface StreamHandle {
  done: Promise<void>
  close: () => void
}

export interface StreamOptions {
  method?: string
  headers?: Record<string, string>
  body?: string
  signal?: AbortSignal
}

/** SSE 行解析器：喂原始 chunk，按空行切分 data: 事件；flush 在流结束时吐出残留尾行 */
export function createSseParser(onData: (data: string) => void): { feed: (text: string) => void; flush: () => void } {
  let buffer = ''
  const emitLine = (line: string) => {
    const l = line.trim()
    if (l.startsWith('data:')) onData(l.slice(5).trim())
  }
  return {
    feed: text => {
      buffer += text
      let idx: number
      while ((idx = buffer.indexOf('\n')) >= 0) {
        const line = buffer.slice(0, idx)
        buffer = buffer.slice(idx + 1)
        emitLine(line)
      }
    },
    flush: () => {
      if (buffer.trim()) {
        const rest = buffer
        buffer = ''
        emitLine(rest)
      }
    },
  }
}

/**
 * 打开流式请求。IPC 模式走 invoke+Channel；HTTP 模式走 fetch reader。
 * 统一消费文本 chunk（SSE 字节流原样透传，行解析交给调用方）。
 */
export function openStream(path: string, onChunk: (text: string) => void, opts?: StreamOptions): StreamHandle {
  if (!isIpcMode()) return httpStream(path, onChunk, opts)
  return ipcStream(path, onChunk, opts)
}

function httpStream(path: string, onChunk: (text: string) => void, opts?: StreamOptions): StreamHandle {
  const controller = new AbortController()
  if (opts?.signal) opts.signal.addEventListener('abort', () => controller.abort(), { once: true })
  const done = (async () => {
    const res = await apiFetch(path, {
      method: opts?.method ?? 'GET',
      headers: withDefaultContentType(opts?.headers),
      body: opts?.body,
      signal: controller.signal,
    })
    if (!res.ok || !res.body) throw new StreamStatusError(res.status)
    const reader = res.body.getReader()
    const decoder = new TextDecoder()
    for (;;) {
      const { done: finished, value } = await reader.read()
      if (finished) break
      onChunk(decoder.decode(value, { stream: true }))
    }
  })()
  return { done, close: () => controller.abort() }
}

interface StreamEvent {
  t: 'head' | 'chunk' | 'end' | 'error'
  status?: number
  h?: string[]
  d?: string
}

// 管道直连后端 axum 路由（挂在 /api 下），而调用方传的是与 HTTP 模式一致的
// 相对路径（如 '/progress/stream'）——必须补上 API_BASE 的路径前缀，
// 否则后端 404，SSE 消费者（下载进度/游戏日志/插件流）与 multipart 上传全部静默失效。
function ipcApiPath(path: string): string {
  return new URL(API_BASE).pathname.replace(/\/$/, '') + path
}

/**
 * 给流式请求头补默认 Content-Type。
 *
 * HTTP 头名大小写不敏感：调用方写成 content-type / Content-type 时必须覆盖默认值
 * 而不是并存两个；连调用方自己同时给出多个大小写变体时也只保留第一个，否则下游
 * 服务端可能取到冲突值。
 */
function withDefaultContentType(headers?: Record<string, string>): Record<string, string> {
  const merged: Record<string, string> = { 'Content-Type': 'application/json' }
  let seenContentType = false
  for (const [key, value] of Object.entries(headers ?? {})) {
    if (key.toLowerCase() === 'content-type') {
      // 第一个调用方变体覆盖默认值；后续变体丢弃（避免同一头出现多个值）
      if (seenContentType) continue
      seenContentType = true
      delete merged['Content-Type']
      merged[key] = value
    } else {
      merged[key] = value
    }
  }
  return merged
}

function ipcStream(path: string, onChunk: (text: string) => void, opts?: StreamOptions): StreamHandle {
  let closeFn: (() => void) | null = null
  // close 可能发生在动态导入/setup 完成之前：必须记住请求，否则旧流会在清理后启动
  let closed = false
  const close = () => {
    closed = true
    closeFn?.()
  }
  const done = (async () => {
    const { invoke, Channel } = await import('@tauri-apps/api/core')
    if (closed) return
    const id = Math.random().toString(36).slice(2)
    await new Promise<void>((resolve, reject) => {
      let dead = false
      const channel = new Channel<string>()
      channel.onmessage = msg => {
        if (dead) return
        let e: StreamEvent
        try { e = JSON.parse(msg) as StreamEvent } catch { return }
        if (e.t === 'head') {
          // 统一契约：非 2xx 视为失败，停掉后端流任务并 reject（对齐 fetch !res.ok）
          const s = e.status ?? 0
          if (s < 200 || s >= 300) {
            dead = true
            invoke('ipc_stream_abort', { id }).catch(() => {})
            reject(new StreamStatusError(s))
          }
        }
        else if (e.t === 'chunk') onChunk(e.d ?? '')
        else if (e.t === 'error') {
          dead = true
          reject(new Error(e.d || 'stream failed'))
        }
        else if (e.t === 'end') resolve()
      }
      closeFn = () => {
        // 清理后排队到达的 chunk 不再交给消费者
        dead = true
        invoke('ipc_stream_abort', { id }).catch(() => {})
        resolve()
      }
      if (opts?.signal) {
        opts.signal.addEventListener('abort', () => closeFn?.(), { once: true })
      }
      // import 结束到 closeFn 赋值之间也可能被 close()：先放手再启动
      if (closed) {
        closeFn()
        return
      }
      invoke('ipc_stream', {
        id,
        req: {
          method: opts?.method,
          path: ipcApiPath(path),
          // 与 httpStream 保持一致：默认补 Content-Type。Axum 的 Json 提取器要求它，
          // 缺了直接 415；IPC 帧不会像浏览器 fetch 那样自动生成（issue #262）。
          // 按大小写不敏感去重：调用方写 content-type / Content-type 时不能同时存在
          // 两个 Content-Type（HTTP 头名大小写不敏感，重复会让部分服务端取错值）。
          headers: withDefaultContentType(opts?.headers),
          body: opts?.body ? Array.from(new TextEncoder().encode(opts.body)) : undefined,
        },
        onEvent: channel,
      }).catch(reject)
    })
  })()
  return { done, close }
}

/**
 * multipart 文件上传（统一入口）。
 *
 * 背景：WebView2 的 custom protocol（http://qomicex.localhost）对
 * `multipart/form-data` Content-Type 的请求会丢弃 body（实测：后端收到空文件，
 * 报 "invalid Zip archive: Could not find EOCD"；而 JSON/octet-stream body 完整）。
 * 因此 IPC 模式下不能走 fetch + FormData，改为构造 multipart 字节经
 * `ipc_stream` 命令（invoke 通道，不经过 custom protocol fetch）发送。
 * HTTP 模式（纯浏览器/CI）保持原生 FormData。
 *
 * 返回与 fetch 对齐的 Response 对象，调用方用 res.ok / res.json() 消费。
 */
export async function uploadFile(path: string, file: File, fieldName = 'file'): Promise<Response> {
  if (!isIpcMode()) {
    const fd = new FormData()
    fd.append(fieldName, file)
    return apiFetch(path, { method: 'POST', body: fd })
  }

  const boundary = `----qomicex-ipc-${Math.random().toString(36).slice(2)}`
  const encoder = new TextEncoder()
  const fileBytes = new Uint8Array(await file.arrayBuffer())
  const head = encoder.encode(
    `--${boundary}\r\n` +
    `Content-Disposition: form-data; name="${fieldName}"; filename="${file.name}"\r\n` +
    `Content-Type: ${file.type || 'application/octet-stream'}\r\n\r\n`,
  )
  const tail = encoder.encode(`\r\n--${boundary}--\r\n`)
  const body = new Uint8Array(head.length + fileBytes.length + tail.length)
  body.set(head, 0)
  body.set(fileBytes, head.length)
  body.set(tail, head.length + fileBytes.length)

  const { invoke, Channel } = await import('@tauri-apps/api/core')
  const id = Math.random().toString(36).slice(2)
  const chunks: string[] = []
  let status = 0
  const respHeaders: Record<string, string> = {}
  await new Promise<void>((resolve, reject) => {
    let dead = false
    const channel = new Channel<string>()
    channel.onmessage = msg => {
      if (dead) return
      let e: StreamEvent
      try { e = JSON.parse(msg) as StreamEvent } catch { return }
      if (e.t === 'head') {
        status = e.status ?? 0
        for (const h of e.h ?? []) {
          const idx = h.indexOf(':')
          if (idx > 0) respHeaders[h.slice(0, idx).trim().toLowerCase()] = h.slice(idx + 1).trim()
        }
        // 非 2xx 也要读完再由 end 正常完成 Promise（与浏览器 fetch 语义一致），
        // 供调用方读 code/message。这里 abort/置 dead 会吞掉 end，Promise 永远不结束。
      } else if (e.t === 'chunk') {
        if (!dead && chunks.length < 256) chunks.push(e.d ?? '')
      } else if (e.t === 'error') {
        dead = true
        reject(new Error(e.d || 'stream failed'))
      } else if (e.t === 'end') {
        resolve()
      }
    }
    invoke('ipc_stream', {
      id,
      req: {
        method: 'POST',
        path: ipcApiPath(path),
        headers: { 'Content-Type': `multipart/form-data; boundary=${boundary}` },
        // 直接传 Uint8Array（Tauri v2 以原始字节转给 Rust Vec<u8>），
        // 避免 Array.from 把整个大文件（如 GTNH 595MB）转成巨型 JS 数字数组
        // 触发 `RangeError: Invalid array length` / 内存爆炸。
        body,
      },
      onEvent: channel,
    }).catch(reject)
  })
  const text = chunks.join('')
  return new Response(text, { status, headers: respHeaders })
}
