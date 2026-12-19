#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 端到端校验「设置 → 外观 → 侧边栏顺序」的重新排序（issue #427）。
 *
 * 覆盖箭头、指针拖动、FLIP 过渡、刷新保留与恢复默认。单测只验证纯函数，
 * 这里补上真正挂载组件后的按钮/拖动接线，防止「下移按钮无效」这类回归。
 *
 * 用法：pnpm run harness:verify-sidebar-order [--headed]
 * 退出码：0 全部通过；1 有断言失败。
 */
import {
  TAURI_MOCK,
  VITE_URL,
  createProcessGroup,
  launchChromium,
  routeApiToStub,
  startServices,
} from './lib.mjs'

const headed = process.argv.includes('--headed')
const group = createProcessGroup()
let browser
const results = []

const DEFAULT = ['/', '/instances', '/downloads', '/accounts', '/resource-center', '/connect', '/log-analysis']

function check(name, ok, detail = '') {
  results.push({ name, ok, detail })
  console.log(`${ok ? '  ok  ' : ' FAIL '} ${name}${detail ? ` — ${detail}` : ''}`)
}

async function dismissModals(page) {
  for (let i = 0; i < 6; i += 1) {
    const clicked = await page.evaluate(() => {
      const labels = ['确定', '知道了', '关闭', 'OK']
      const el = [...document.querySelectorAll('button')].find((b) => labels.includes((b.textContent || '').trim()))
      if (!el) return false
      el.click()
      return true
    })
    if (!clicked) break
    await page.waitForTimeout(250)
  }
}

try {
  await startServices({ group })
  ;({ browser } = await launchChromium({ headed }))
  const page = await browser.newPage()
  await page.addInitScript(TAURI_MOCK)
  await page.addInitScript(() => localStorage.setItem('qomicex-language', 'zh-CN'))
  await routeApiToStub(page)

  await page.goto(`${VITE_URL}/settings`, { waitUntil: 'domcontentloaded' })
  await page.waitForSelector('#sidebar-nav', { timeout: 30000 })
  await dismissModals(page)

  const opened = await page.evaluate(async () => {
    const el = [...document.querySelectorAll('button')].find((b) => (b.textContent || '').trim() === '外观')
    if (!el) return { opened: false, minCard: 1 }
    el.click()
    let minCard = 1
    const start = performance.now()
    while (performance.now() - start < 450) {
      const section = document.querySelector('[data-scroll-root] [data-setting-section]')
      const card = section?.lastElementChild
      if (card) minCard = Math.min(minCard, Number(getComputedStyle(card).opacity))
      await new Promise((resolve) => requestAnimationFrame(resolve))
    }
    return { opened: true, minCard }
  })
  if (!opened.opened) throw new Error('找不到「外观」分类按钮')
  check('外观页切换有入场动画', opened.minCard < 0.99, `minCardOpacity=${opened.minCard.toFixed(2)}`)
  await page.waitForSelector('#sidebar-order', { timeout: 20000 })
  await dismissModals(page)

  const rows = page.locator('#sidebar-order ul > li')
  const navHrefs = () => page.$$eval('#sidebar-nav a', (as) => as.map((a) => a.getAttribute('href')))
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b)

  const styleGrouped = await page.evaluate(() => {
    const section = [...document.querySelectorAll('[data-scroll-root] [data-setting-section]')]
      .find((s) => s.querySelector('h3')?.textContent?.trim() === '侧边栏样式')
    const card = section?.querySelector(':scope > .glass-surface')
    const row = card
      ? [...card.querySelectorAll('.text-sm.font-medium')].find((d) => d.textContent?.trim() === '侧边栏样式')
      : null
    return !!section && !!card && !!row && card.contains(row)
  })
  check('侧边栏样式位于卡片分组内', styleGrouped, String(styleGrouped))

  const glassUntransformed = await page.evaluate(() => {
    const wrap = document.querySelector('[data-scroll-root] > div')
    return !!wrap && wrap.style.transform === '' && !/animate-slide/.test(wrap.className) && !!wrap.querySelector('.glass-surface')
  })
  check('外观 tab 容器不对玻璃做 transform', glassUntransformed, String(glassUntransformed))

  check('默认顺序', same(await navHrefs(), DEFAULT), JSON.stringify(await navHrefs()))
  check('列出 7 个内置项', (await rows.count()) === 7, `${await rows.count()} 行`)

  // 下移：第 1 行应落到第 2 位
  // 先滚到可见并等过滚动静默期（useAnimatedList 滚动后 150ms 内跳过 FLIP）
  await rows.nth(0).scrollIntoViewIfNeeded()
  await page.waitForTimeout(350)
  await rows.nth(0).locator('button').nth(1).click()
  const afterDown = ['/instances', '/', '/downloads', '/accounts', '/resource-center', '/connect', '/log-analysis']
  check('下移按钮生效', same(await navHrefs(), afterDown), JSON.stringify(await navHrefs()))

  // FLIP：换位期间应有非单位 transform
  const sawFlip = await page.evaluate(() => new Promise((resolve) => {
    let seen = false
    const start = performance.now()
    const tick = () => {
      for (const li of document.querySelectorAll('#sidebar-order ul > li')) {
        const transform = getComputedStyle(li).transform
        if (transform && transform !== 'none' && transform !== 'matrix(1, 0, 0, 1, 0, 0)') seen = true
      }
      if (performance.now() - start < 400) requestAnimationFrame(tick)
      else resolve(seen)
    }
    requestAnimationFrame(tick)
  }))
  check('换位有 FLIP 过渡', sawFlip, String(sawFlip))

  // 上移复原
  await rows.nth(1).locator('button').nth(0).click()
  check('上移按钮复原', same(await navHrefs(), DEFAULT), JSON.stringify(await navHrefs()))

  // 指针拖动：首页拖到下载行下半区（先把列表滚进视口，等 FLIP 结束）
  await page.locator('#sidebar-order ul').scrollIntoViewIfNeeded()
  await page.waitForTimeout(350)
  const grip = rows.nth(0).locator('[data-sidebar-order-grip]')
  const gripBox = await grip.boundingBox()
  const targetBox = await rows.nth(2).boundingBox()
  if (!gripBox || !targetBox) throw new Error('抓不到拖动握把/目标行')
  await page.mouse.move(gripBox.x + gripBox.width / 2, gripBox.y + gripBox.height / 2)
  await page.mouse.down()
  await page.mouse.move(targetBox.x + targetBox.width / 2, targetBox.y + targetBox.height * 0.8, { steps: 8 })
  await page.mouse.up()
  await page.waitForTimeout(300)
  const afterDrag = ['/instances', '/downloads', '/', '/accounts', '/resource-center', '/connect', '/log-analysis']
  check('拖动换位', same(await navHrefs(), afterDrag), JSON.stringify(await navHrefs()))

  await page.reload({ waitUntil: 'domcontentloaded' })
  await page.waitForSelector('#sidebar-nav', { timeout: 30000 })
  check('刷新后顺序保留', same(await navHrefs(), afterDrag), JSON.stringify(await navHrefs()))

  await dismissModals(page)
  await page.evaluate(() => {
    const el = [...document.querySelectorAll('button')].find((b) => (b.textContent || '').trim() === '外观')
    el?.click()
  })
  await page.waitForSelector('#sidebar-order', { timeout: 20000 })
  await page.locator('#sidebar-order button').first().click()
  check('恢复默认', same(await navHrefs(), DEFAULT), JSON.stringify(await navHrefs()))
} catch (e) {
  check('运行', false, e.message)
} finally {
  if (browser) await browser.close().catch(() => {})
  group.killAll()
}

const failed = results.filter((r) => !r.ok)
console.log(`\n[verify] ${results.length - failed.length}/${results.length} 通过`)
for (const f of failed) console.error(`[verify] FAIL ${f.name}${f.detail ? ` — ${f.detail}` : ''}`)
process.exitCode = failed.length ? 1 : 0
