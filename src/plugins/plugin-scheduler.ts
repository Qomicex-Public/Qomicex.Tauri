// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import type { PluginBackgroundTask, PluginInfo } from './types.ts'
import { isPermissionGranted } from './permissions.ts'
import { normalizeBackgroundTasks } from './background-tasks.ts'

/** 单次任务调用的超时提示阈值。插件桥自身也有超时，这里只负责兜底告警。 */
export const BACKGROUND_TASK_TIMEOUT_MS = 60_000

interface TaskState {
  task: PluginBackgroundTask
  timer: ReturnType<typeof setTimeout> | null
  running: boolean
  stopped: boolean
  warned: boolean
}

interface PluginRegistryLike {
  call: (pluginId: string, method: string, args: unknown[]) => Promise<unknown>
}

/** pluginId → taskId → 运行态。每个任务一个独立 timer。 */
const pluginTasks = new Map<string, Map<string, TaskState>>()

function getRegistry(): PluginRegistryLike | undefined {
  return (window as unknown as { __pluginRegistry?: PluginRegistryLike }).__pluginRegistry
}

function schedule(pluginId: string, state: TaskState): void {
  if (state.stopped) return
  state.timer = setTimeout(() => {
    void run(pluginId, state)
  }, state.task.intervalSeconds * 1000)
}

async function run(pluginId: string, state: TaskState): Promise<void> {
  state.timer = null
  if (state.stopped) return
  // 上一次超时后仍未返回：跳过本轮，避免同一任务叠加执行。
  if (state.running) {
    schedule(pluginId, state)
    return
  }

  state.running = true
  const timeout = setTimeout(() => {
    if (state.warned) return
    state.warned = true
    console.warn(
      `[plugin] ${pluginId} 的后台任务 ${state.task.id} 超过 ${BACKGROUND_TASK_TIMEOUT_MS}ms 未返回`,
    )
  }, BACKGROUND_TASK_TIMEOUT_MS)

  try {
    const registry = getRegistry()
    if (!registry) throw new Error('Plugin registry not initialized')
    await registry.call(pluginId, state.task.method, [])
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e)
    // 插件刚激活、方法还没注册时只告警一次；下一次间隔继续尝试，不终止调度。
    if (!state.warned && /未提供方法|未就绪|未注册|not initialized/.test(message)) {
      state.warned = true
      console.warn(
        `[plugin] ${pluginId} 的后台任务 ${state.task.id} 暂不可执行，跳过本次：${message}`,
      )
    } else {
      console.error(`[plugin] ${pluginId} 的后台任务 ${state.task.id} 执行失败`, e)
    }
  } finally {
    clearTimeout(timeout)
    state.running = false
    schedule(pluginId, state)
  }
}

/** 读取 manifest 任务并启动调度；重复调用会先停掉旧 timer。 */
export function startPluginTasks(plugin: PluginInfo): void {
  const pluginId = plugin.manifest.id
  stopPluginTasks(pluginId)

  const declared = plugin.manifest.contributes?.backgroundTasks ?? []
  if (declared.length === 0) return
  if (!isPermissionGranted(pluginId, 'background:run')) {
    console.warn(`[plugin] ${pluginId} 声明了后台任务但未启用 background:run，任务不注册`)
    return
  }

  const tasks = normalizeBackgroundTasks(declared, pluginId)
  if (tasks.length === 0) return

  const states = new Map<string, TaskState>()
  for (const task of tasks) {
    const state: TaskState = { task, timer: null, running: false, stopped: false, warned: false }
    states.set(task.id, state)
    schedule(pluginId, state)
  }
  pluginTasks.set(pluginId, states)
}

/** 停止单个插件的全部任务；在途调用返回后不会再排下一轮。 */
export function stopPluginTasks(pluginId: string): void {
  const states = pluginTasks.get(pluginId)
  if (!states) return
  for (const state of states.values()) {
    state.stopped = true
    if (state.timer !== null) {
      clearTimeout(state.timer)
      state.timer = null
    }
  }
  pluginTasks.delete(pluginId)
}

export function stopAllPluginTasks(): void {
  for (const pluginId of [...pluginTasks.keys()]) stopPluginTasks(pluginId)
}
