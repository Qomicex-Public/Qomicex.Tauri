// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 节日主题的 DOM 应用层。
 *
 * 注入 `<style id="qomicex-festival-theme">`，选择器 `:root:root:root`（特异性 0,3,0）——
 * 高于插件覆盖（`:root:root`）与 `.qtheme` 自定义主题（`:root`），但**低于
 * `<html>` inline style**，故用户显式设置的主题色永远优先，节日层不覆盖它。
 *
 * 移除 `<style>` 后用户的 `.qtheme` 自动恢复：它的
 * `<style id="qomicex-theme-custom">` 始终留在 DOM 里，只是被更高特异性盖住，
 * 不需要任何迁移动作。
 */

import { validateTheme, themeToCssBlock, type ColorTheme } from './schema.ts'
import { getFestival, resolveActiveFestival, type FestivalId } from './festivals.ts'
import anniversary1 from './festivals/anniversary-1.json'
import christmas from './festivals/christmas.json'
import halloween from './festivals/halloween.json'
import newYear from './festivals/new-year.json'
import springFestival from './festivals/spring-festival.json'

const STYLE_ID = 'qomicex-festival-theme'

/**
 * 选择器：`:root:root:root`。
 *
 * 不用 `data-festival` 属性选择器：既有主题流会 `delete root.dataset.theme`
 * （见 `manager.ts` 注释），属性挂载在生命周期上不可靠；重复 `:root` 的
 * 特异性与选择器顺序无关，稳态可控。
 */
const SELECTOR = ':root:root:root'

/** 节日 id → 已校验的色板。 */
const palettes = new Map<FestivalId, ColorTheme>()

for (const raw of [anniversary1, newYear, christmas, springFestival, halloween]) {
  const theme = validateTheme(raw)
  palettes.set(theme.id as FestivalId, theme)
}

/** 取某节日的色板（已校验）；未知 id 返回 null。 */
export function getFestivalPalette(id: string): ColorTheme | null {
  return palettes.get(id as FestivalId) ?? null
}

/**
 * 应用节日主题；`id` 为 null 时清除。
 *
 * 清除时同时删 `dataset.festival` 与 `<style>`，不留任何残留。
 */
export function applyFestival(id: FestivalId | null): void {
  const root = document.documentElement
  const existing = document.getElementById(STYLE_ID) as HTMLStyleElement | null
  const palette = id ? palettes.get(id) : null

  if (!id || !palette) {
    existing?.remove()
    delete root.dataset.festival
    return
  }

  const style =
    existing ??
    Object.assign(document.createElement('style'), { id: STYLE_ID })
  style.textContent = themeToCssBlock(palette, SELECTOR)
  if (!existing) document.head.appendChild(style)
  root.dataset.festival = id
}

export function clearFestival(): void {
  applyFestival(null)
}

/**
 * 解析设置值 → 实际应应用的节日 id。
 *
 * `preference` 为 `'off'` 时返回 null；为具体节日 id 时锁定该节日（预览/调试）；
 * 其余（含 `'auto'` / undefined）按日期自动判定。
 */
export function resolveFestivalPreference(
  preference: string | undefined,
  now: Date = new Date(),
): FestivalId | null {
  if (preference === 'off') return null
  if (preference && preference !== 'auto' && getFestival(preference)) {
    return preference as FestivalId
  }
  return resolveActiveFestival(now)
}
