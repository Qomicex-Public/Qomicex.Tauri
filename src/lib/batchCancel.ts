// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 资源下载批次的取消信号（快速安装 batch）。
 *
 * 下载中心的取消操作在批次启动期间可能先于全部子任务登记完成：
 * 批次启动循环需要知道已被取消，停止继续启动并取消迟到返回的子任务，
 * 而不是只删掉卡片让后续下载照常进行。
 */

export interface BatchCancelSignal {
  cancelled: boolean
}

const signals = new Map<string, BatchCancelSignal>()

/** 取得/创建该批次的取消信号。 */
export function batchCancelSignal(batchId: string): BatchCancelSignal {
  let signal = signals.get(batchId)
  if (!signal) {
    signal = { cancelled: false }
    signals.set(batchId, signal)
  }
  return signal
}

/** 下载中心发起取消：置位信号，启动循环随即停止。 */
export function requestBatchCancel(batchId: string): void {
  const signal = signals.get(batchId)
  if (signal) signal.cancelled = true
}

/** 批次启动循环结束后清理信号。 */
export function clearBatchCancel(batchId: string): void {
  signals.delete(batchId)
}
