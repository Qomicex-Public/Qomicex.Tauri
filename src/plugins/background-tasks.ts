// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import type { PluginBackgroundTask } from './types.ts'

/** 任务间隔下限：更短会持续占用渲染进程。 */
export const MIN_BACKGROUND_INTERVAL_SECONDS = 30
/** 单插件任务数上限，防止 manifest 把调度器当循环用。 */
export const MAX_BACKGROUND_TASKS = 16

/**
 * 规范化 manifest 的 `contributes.backgroundTasks`：丢弃非法项、重复 id 与
 * 超出上限的任务。纯函数，调度器与静态测试共用。
 */
export function normalizeBackgroundTasks(raw: unknown, pluginId: string): PluginBackgroundTask[] {
  if (raw === undefined) return []
  if (!Array.isArray(raw)) {
    console.warn(`[plugin] ${pluginId} 的 contributes.backgroundTasks 必须是数组，已忽略`)
    return []
  }

  const tasks: PluginBackgroundTask[] = []
  const seen = new Set<string>()
  for (const item of raw) {
    if (!item || typeof item !== 'object') {
      console.warn(`[plugin] ${pluginId} 有后台任务声明不是对象，已跳过`)
      continue
    }
    const { id, intervalSeconds, method } = item as Record<string, unknown>
    if (typeof id !== 'string' || !id.trim() || typeof method !== 'string' || !method.trim()) {
      console.warn(`[plugin] ${pluginId} 有后台任务缺少 id/method，已跳过`)
      continue
    }
    if (seen.has(id)) {
      console.warn(`[plugin] ${pluginId} 的后台任务 id 重复: ${id}，已跳过重复项`)
      continue
    }
    if (
      typeof intervalSeconds !== 'number' ||
      !Number.isFinite(intervalSeconds) ||
      intervalSeconds < MIN_BACKGROUND_INTERVAL_SECONDS
    ) {
      console.warn(
        `[plugin] ${pluginId} 的后台任务 ${id} 间隔小于 ${MIN_BACKGROUND_INTERVAL_SECONDS}s，已跳过`,
      )
      continue
    }
    if (tasks.length >= MAX_BACKGROUND_TASKS) {
      console.warn(`[plugin] ${pluginId} 的后台任务超过 ${MAX_BACKGROUND_TASKS} 个，其余已忽略`)
      break
    }
    seen.add(id)
    tasks.push({ id, intervalSeconds, method: method.trim() })
  }
  return tasks
}
