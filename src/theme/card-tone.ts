// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 把 :root 实际生效的 --card 明暗写到 data-card-dark，供材质下限规则匹配。
 * CSS 无法按变量值判断明暗，任一来源（预设、自定义主题、插件覆盖）改写
 * --card 或主题后都需要调用本函数同步标记。
 */
export function syncCardTone(): void {
  const root = document.documentElement
  const value = getComputedStyle(root).getPropertyValue('--card').trim()
  const match = value.match(/^[\d.]+\s+[\d.]+%\s+([\d.]+)%$/)
  const lightness = match ? Number(match[1]) : null
  if (lightness === null) {
    delete root.dataset.cardDark
    return
  }
  root.dataset.cardDark = lightness < 50 ? 'true' : 'false'
}
