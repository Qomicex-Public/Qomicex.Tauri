#!/usr/bin/env node
// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * 动效冒烟验证（Playwright + Tauri mock + harness stub，不需要 Rust 后端）。
 *
 * 断言的是「有没有动」，不比对像素：
 *   1. 页面入场：PageShell 的顶层块在 t=0 时 opacity < 1，t=700ms 后回到 1 且无内联 transform 残留
 *   2. 列表入场：实例列表容器首帧存在 opacity < 1 的卡片（玻璃卡只做 opacity）
 *   3. 骨架溶解：ContentTransition 先出骨架、再出内容（若接口返回慢于 400ms）
 *   4. 实例扫描失败：显示错误行、点重试恢复；列表不等远程版本清单
 *   5. 资源详情：长不可断内容不撑破页面（单列 grid 轨道不被 min-content 撑开）
 *   6. 皮肤库抽屉：骨架与真实卡片同高、缩略图有占位、滚动到底自动续接第二页
 *   7. 账户详情：皮肤加载失败显示重试，重试再发请求且成功后清除提示
 *   8. 全局门控：data-anim-enabled=false 时入场块 t=0 即 opacity=1
 *
 * 运行：node scripts/verify-anim.mjs [--headed]
 */
import { TAURI_MOCK, VITE_URL, createProcessGroup, launchChromium, routeApiToStub, startServices } from './harness/lib.mjs'

const headed = process.argv.includes('--headed')
const group = createProcessGroup()
let failed = 0

function check(name, ok, detail = '') {
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ` — ${detail}` : ''}`)
  if (!ok) failed += 1
}

/**
 * 从 document 起点常驻的帧记录器（addInitScript 安装）。
 *
 * 首屏渲染会阻塞主线程一两百毫秒，Node 端的 "等待 main 后再采样" 往往错过
 * 动画窗口；把采样器放进页面，从第一帧就开始记录，才能可靠判定「有没有动」。
 */
const FRAME_RECORDER = () => {
  window.__qmxFrames = []
  window.__qmxSkeletonFrames = []
  window.__qmxSettingsNav = []
  const start = performance.now()
  const tick = () => {
    const samplingNav = location.pathname === '/settings' && !window.__qmxSettingsNavDone
    if (samplingNav) {
      const nav = document.querySelector('main .flex-col > .anim-indicator')?.parentElement
      const buttons = nav?.querySelectorAll(':scope > button')
      if (buttons?.length) {
        window.__qmxSettingsNav.push(Array.from(buttons, (button) => Number(getComputedStyle(button).opacity)))
      }
    }
    const skeleton = document.querySelector('main [data-skeleton]')
    if (skeleton) {
      window.__qmxSkeletonFrames.push({
        t: Math.round(performance.now() - start),
        opacity: Number(getComputedStyle(skeleton).opacity),
      })
    }
    const node = document.querySelector('main [data-key]')
    let target = node
    if (node) {
      // 与 useAnimatedList 一致：动画目标是「列表根的直接子元素」，
      // 它可能是带 data-key 的节点，也可能是包了一层的无 key 包装器。
      let current = node
      while (current.parentElement && current.parentElement.querySelectorAll('[data-key]').length === 1) {
        current = current.parentElement
      }
      target = current
    }
    if (target) {
      window.__qmxFrames.push({
        t: Math.round(performance.now() - start),
        opacity: Number(getComputedStyle(target).opacity),
      })
    }
    // 窗口要覆盖 Vite 冷启动：首次访问 /instances 时现场编译该页模块图，
    // 实测骨架要到 25s 才出现。窗口短于等待时长会让骨架帧为空，断言必挂。
    if (performance.now() - start < (samplingNav ? 92000 : 45000)) requestAnimationFrame(tick)
  }
  requestAnimationFrame(tick)
}

/** 读取选择器集合的即时样式（getComputedStyle 是同步的，采样精度足够判断「是否在动」） */
async function sample(page, selector) {
  return page.$$eval(selector, (nodes) => nodes.map((n) => {
    const cs = getComputedStyle(n)
    return {
      opacity: Number(cs.opacity),
      transform: cs.transform,
      hasInlineTransform: n.style.transform !== '',
    }
  }))
}

try {
  await startServices({ group })
  const { browser, context } = await launchChromium({ headed })

  // --- 场景 1：正常入场 ---
  const page = await context.newPage()
  await page.addInitScript(TAURI_MOCK)
  await page.addInitScript(FRAME_RECORDER)
  // stub 的 java/search 为空会弹出「未检测到 Java」全屏遮罩拦截后续点击
  const mockJava = target => target.route('**/api/java/search*', route => route.fulfill({
    json: [{ path: '/stub/java', version: '21.0.1', majorVersion: 21, state: 'Valid' }],
  }))
  await routeApiToStub(page)
  await mockJava(page)

  const errors = []
  // pageerror 有时不是 Error（可能是 Event / 字符串）：优先留 stack，否则留 message。
  page.on('pageerror', (err) => errors.push(err?.stack ?? err?.message ?? String(err)))

  // 先落在设置页，等首屏稳定后再用 SPA 点击切页——这样能从动画第一帧开始采样
  await page.goto(`${VITE_URL}/settings`, { waitUntil: 'domcontentloaded' })
  // 冷启动时 Vite 要现场编译设置页整张模块图，实测 53.7s 才出现首个入场区块。
  // 30s 只够热缓存，CI 与新机器必挂。
  await page.waitForSelector('main [data-reveal]', { timeout: 90000 })
  await page.waitForTimeout(900)
  const navFrames = await page.evaluate(() => {
    window.__qmxSettingsNavDone = true
    return window.__qmxSettingsNav
  })
  check('设置二级导航：首帧隐藏，逐项入场期间无回闪',
    navFrames.length > 1 &&
    navFrames[0].every((opacity) => opacity === 0) &&
    navFrames.every((frame, i) => !i || frame.every((opacity, j) => opacity >= (navFrames[i - 1][j] ?? 0))) &&
    navFrames.at(-1).every((opacity) => opacity === 1),
    `首帧 ${navFrames[0]} / 末帧 ${navFrames.at(-1)}`)
  // 首次启动可能有 EULA/引导弹窗挡住点击：连续 Esc 关掉
  for (let i = 0; i < 5; i++) {
    if (!(await page.$('div.fixed.inset-0.z-50'))) break
    await page.keyboard.press('Escape')
    await page.waitForTimeout(250)
  }

  const sidebarContext = await browser.newContext({ viewport: { width: 1440, height: 900 } })
  const sidebarPage = await sidebarContext.newPage()
  await sidebarPage.addInitScript(TAURI_MOCK)
  await routeApiToStub(sidebarPage)
  await mockJava(sidebarPage)
  sidebarPage.on('pageerror', (err) => errors.push(err?.stack ?? err?.message ?? String(err)))
  await sidebarPage.goto(VITE_URL + '/settings', { waitUntil: 'domcontentloaded' })
  await sidebarPage.waitForSelector('main [data-reveal]', { timeout: 90000 })
  await sidebarPage.waitForTimeout(900)
  for (let i = 0; i < 5; i++) {
    if (!(await sidebarPage.$('div.fixed.inset-0.z-50'))) break
    await sidebarPage.keyboard.press('Escape')
    await sidebarPage.waitForTimeout(250)
  }

  const downloadsLink = sidebarPage.locator('#sidebar-nav a[href="/downloads"]')
  const runningLink = sidebarPage.locator('nav a[href="/running"]')
  const ring = downloadsLink.locator('circle[stroke-dashoffset]')
  const badge = (link) => link.locator('[aria-hidden="true"] .tabular-nums')
  const badgeCentered = (link, expected) => badge(link).evaluate((el, value) => {
    const text = el.firstElementChild
    if (!text || text.textContent !== value) return false
    const box = el.getBoundingClientRect()
    const digits = text.getBoundingClientRect()
    const dx = digits.left + digits.width / 2 - (box.left + box.width / 2)
    const dy = digits.top + digits.height / 2 - (box.top + box.height / 2)
    return Math.abs(dx) <= 0.5 && Math.abs(dy) <= 0.5 &&
      digits.width > 0 && digits.width <= box.width && digits.height > 0 && digits.height <= box.height &&
      (!CSS.supports('text-box', 'trim-both cap alphabetic') || getComputedStyle(text).getPropertyValue('text-box-trim') === 'trim-both')
  }, expected)
  check('侧栏：空闲不显示进度和角标', !(await ring.count()) && !(await badge(downloadsLink).count()) && !(await badge(runningLink).count()))
  await sidebarPage.evaluate(async () => {
    const { addTask } = await import('/src/stores/downloadStore.ts')
    const { useRunningStore } = await import('/src/stores/runningStore.ts')
    for (const [id, progress] of [['sidebar-a', 80], ['sidebar-b', 20]]) {
      addTask({ id, name: id, type: 'batch', status: 'downloading', progress, gameVersion: '', createdAt: new Date().toISOString() })
      useRunningStore.getState().upsert({ instanceId: id, name: id, startedAt: Date.now(), stage: 'running' })
    }
  })
  check('胶囊：两个任务均值 50%', await ring.getAttribute('stroke-dashoffset') === '50' && await badge(downloadsLink).textContent() === '2')
  check('胶囊：两个游戏显示静态数字', await badge(runningLink).textContent() === '2' && !(await runningLink.locator('.animate-ping').count()))
  if (await sidebarPage.locator('.first-intro').count()) {
    await sidebarPage.keyboard.press('Escape')
    await sidebarPage.locator('.first-intro').waitFor({ state: 'detached', timeout: 5000 })
  }
  await downloadsLink.focus()
  await sidebarPage.evaluate(async () => {
    const { updateTask } = await import('/src/stores/downloadStore.ts')
    const { useRunningStore } = await import('/src/stores/runningStore.ts')
    updateTask('sidebar-a', { status: 'completed', progress: 100 })
    useRunningStore.getState().remove('sidebar-a')
  })
  check('胶囊：完成一项后保留本轮进度和焦点', await ring.getAttribute('stroke-dashoffset') === '40' &&
    await badge(downloadsLink).textContent() === '1' && await downloadsLink.evaluate((el) => el === document.activeElement && el.getAttribute('aria-description')?.includes('60%')))
  check('胶囊：下载和运行角标的个位数居中', await badgeCentered(downloadsLink, '1') && await badgeCentered(runningLink, '1'))
  const originalViewport = sidebarPage.viewportSize()
  await sidebarPage.setViewportSize({ width: 900, height: 500 })
  const setSidebarStyle = (sidebarStyle) => sidebarPage.evaluate(async (style) => {
    const { getSettings, saveSettings } = await import('/src/api/settings.ts')
    await saveSettings({ ...getSettings(), sidebarStyle: style, theme: style === 'classic' ? 'light' : 'dark' })
  }, sidebarStyle)
  await setSidebarStyle('classic')
  await sidebarPage.waitForSelector('.classic-sidebar')
  check('经典收起：切换保留进度与运行数', await ring.getAttribute('stroke-dashoffset') === '40' && await badge(runningLink).textContent() === '1')
  await sidebarPage.locator('button[aria-controls="sidebar-nav"]').click()
  check('经典展开：角标保留', await badge(downloadsLink).textContent() === '1' && await badge(runningLink).textContent() === '1')
  await sidebarPage.evaluate(async () => {
    const { removeTask } = await import('/src/stores/downloadStore.ts')
    const { useRunningStore } = await import('/src/stores/runningStore.ts')
    removeTask('sidebar-a')
    removeTask('sidebar-b')
    useRunningStore.getState().remove('sidebar-b')
  })
  await ring.waitFor({ state: 'detached' })
  check('经典：最后一项退出后恢复原图标', !(await badge(downloadsLink).count()) && !(await badge(runningLink).count()))
  const addRunningGames = (start, end) => sidebarPage.evaluate(async ([from, to]) => {
    const { useRunningStore } = await import('/src/stores/runningStore.ts')
    for (let i = from; i < to; i++) {
      useRunningStore.getState().upsert({ instanceId: `game-${i}`, name: `game-${i}`, startedAt: Date.now(), stage: 'running' })
    }
  }, [start, end])
  await addRunningGames(0, 10)
  check('经典短屏：两位数居中', await badgeCentered(runningLink, '10'))
  await addRunningGames(10, 100)
  check('经典短屏：99+ 居中', await badgeCentered(runningLink, '99+'))
  check('经典短屏：角标 99+ 完整可见，辅助描述保留真实数量', await badge(runningLink).evaluate((el) => {
    const link = el.closest('a')
    const row = link.getBoundingClientRect()
    const box = el.getBoundingClientRect()
    return el.textContent === '99+' && link.getAttribute('aria-description')?.includes('100') &&
      box.width > 0 && box.top >= row.top && box.bottom <= row.bottom && box.left >= row.left && box.right <= row.right
  }))
  await sidebarPage.evaluate(async () => {
    const { useRunningStore } = await import('/src/stores/runningStore.ts')
    for (let i = 0; i < 100; i++) useRunningStore.getState().remove(`game-${i}`)
  })
  await sidebarPage.locator('button[aria-controls="sidebar-nav"]').click()
  await sidebarPage.setViewportSize(originalViewport)
  await setSidebarStyle('capsule')
  await sidebarPage.waitForSelector('.capsule-sidebar')
  await sidebarContext.close()
  await page.bringToFront()

  // 给上一页的区块打标，用于在页面内区分「新路由的 DOM」。
  await page.evaluate(() => {
    for (const n of document.querySelectorAll('main [data-reveal]')) n.dataset.qmxOld = '1'
  })
  const indicatorSample = () =>
    page.evaluate(() => {
      const el = document.querySelector('#sidebar-nav > span[aria-hidden]')
      if (!el) return null
      const cs = getComputedStyle(el)
      return { transform: cs.transform, opacity: Number(cs.opacity) }
    })
  const indicatorBefore = await indicatorSample()
  await page.click('a[href="/instances"]')
  // 首帧必须在**页面内**捕获：`page.click` 只保证事件派发，React 还没提交新页面
  // 的 DOM；而「先 waitForFunction 再 sample」是两次浏览器往返，期间动画可能已经
  // 跑完，采到的全是 opacity=1。这里用一次求值完成「等新 DOM → 立刻记录首帧」，
  // 记录的才是真正的入场首帧，断言「首帧 < 1」也才有检测能力。
  const early = await page.evaluate(async () => {
    const deadline = performance.now() + 30000
    while (performance.now() < deadline) {
      const fresh = [...document.querySelectorAll('main [data-reveal]')].filter((n) => !n.dataset.qmxOld)
      if (fresh.length > 0) {
        return fresh.map((n) => {
          const cs = getComputedStyle(n)
          return {
            opacity: Number(cs.opacity),
            transform: cs.transform,
            hasInlineTransform: n.style.transform !== '',
          }
        })
      }
      await new Promise((r) => requestAnimationFrame(r))
    }
    return []
  })
  check('页面入场：存在参与动画的区块', early.length > 0, `${early.length} 块`)
  check('页面入场：首帧未到终态', early.some((s) => s.opacity < 0.99), JSON.stringify(early.map((s) => s.opacity)))

  await page.waitForTimeout(800)
  const settled = await sample(page, 'main [data-reveal]')
  check('页面入场：700ms 后全部不透明', settled.every((s) => s.opacity > 0.99))
  check('页面入场：结束后无内联 transform 残留', settled.every((s) => !s.hasInlineTransform))

  const indicatorAfter = await indicatorSample()
  check(
    '侧边栏指示器：路由切换后显示且位置已更新',
    !!indicatorAfter && indicatorAfter.opacity > 0.99 && indicatorAfter.transform !== indicatorBefore?.transform,
    `${JSON.stringify(indicatorBefore)} → ${JSON.stringify(indicatorAfter)}`,
  )

  // --- 场景 2：列表入场（实例页：stub 没有数据，这里补两条版本记录） ---
  await page.route('**/api/versions/scan**', async (route) => {
    // 慢接口：让骨架必然显示（400ms 延迟 + 最短停留），同时守住
    // 「加载完成后骨架必须切换成内容」这条回归（PR #387 审查修复引入过卡死）。
    await new Promise((resolve) => setTimeout(resolve, 1000))
    await route.fulfill({
      json: {
        path: '.minecraft',
        noJsonDirs: [],
        refineRequired: false,
        versions: [
          { name: '1.20.1', dirName: '1.20.1', gameVersion: '1.20.1', state: 'Available', stateDescribe: '', loaders: [] },
          { name: '1.20.1-Forge-47.1.0', dirName: '1.20.1-Forge-47.1.0', gameVersion: '1.20.1', state: 'Available', stateDescribe: '', loaders: [{ type: 'Forge', version: '47.1.0' }] },
        ],
      },
    })
  })
  await page.route('**/api/instance', (route) => {
    if (route.request().method() !== 'GET' || new URL(route.request().url()).pathname !== '/api/instance') {
      return route.fallback()
    }
    return route.fulfill({ json: [] })
  })

  await page.goto(`${VITE_URL}/instances`, { waitUntil: 'domcontentloaded' })
  // 首次访问 /instances 时 Vite 要现场编译这个页面的整张模块图，实测冷启动
  // 约 25s（二访 10s、三访 1.5s）。原先的 4s 只够热缓存，CI/新机器必挂。
  await page.waitForSelector('main .animate-shimmer', { timeout: 40000 })
  const skeletonDuring = await page.$$eval('main .animate-shimmer', (nodes) => nodes.length)
  const cardsDuring = await page.$$eval('main [data-key]', (nodes) => nodes.length)
  check('骨架溶解：慢接口时先出占位、不出内容', skeletonDuring > 0 && cardsDuring === 0, `${skeletonDuring} 占位 / ${cardsDuring} 卡片`)

  await page.waitForSelector('main [data-key]', { timeout: 8000 })
  const skeletonAfter = await page.$$eval('main .animate-shimmer', (nodes) => nodes.length)
  check('骨架溶解：加载完成后占位已移除', skeletonAfter === 0, `${skeletonAfter} 个残留`)

  const skeletonFrames = await page.evaluate(() => window.__qmxSkeletonFrames)
  const firstOpaque = skeletonFrames.findIndex((f) => f.opacity >= 0.99)
  const enterFrames = firstOpaque === -1 ? skeletonFrames : skeletonFrames.slice(0, firstOpaque + 1)
  const enterFirst = enterFrames[0]?.opacity ?? 1
  // 只截取「挂载 → 首次满不透明」这一段：退场淡出同样会经过中间值，不能混进来。
  const enterMid = enterFrames.filter((f) => f.opacity > 0.05 && f.opacity < 0.95).length
  // 后续帧必须真的比首帧更不透明，否则 `[0.5, 0.5]` 这种「卡住不动」的采样也会
  // 通过 —— 那恰恰是这条断言要抓的回归（动画没跑起来）。
  const enterRose = enterFrames.some((f, i) => i > 0 && f.opacity > enterFirst)
  // 判据是「确实从透明淡到不透明」，不是「采到多少帧」。headless 无 GPU 合成时
  // rAF 只有约 30fps（实测 32 帧/秒），200ms 动画本就只采到 3-6 帧；要求 ≥2 个
  // 中间帧会因机器与负载不同而随机失败。
  check(
    '骨架入场：首帧淡入且有中间帧',
    enterFrames.length >= 2 && enterFirst < 0.9 && enterMid >= 1 && enterRose,
    `${enterFrames.length} 帧，首帧 ${enterFirst.toFixed(2)}，中间帧 ${enterMid}，递增 ${enterRose}`,
  )

  await page.waitForTimeout(900)

  // --- 场景 2b：中途删除——剩余条目要 FLIP 让位、退场要有克隆 ---
  const flip = await page.evaluate(() => new Promise((resolve) => {
    const card = document.querySelector('main [data-key]')
    if (!card) return resolve({ moved: false, clone: 0 })
    let target = card
    while (target.parentElement && target.parentElement.querySelectorAll('[data-key]').length === 1) {
      target = target.parentElement
    }
    const root = target.parentElement
    root.removeChild(target)
    setTimeout(() => resolve({
      moved: Array.from(root.children).some((n) => n.style.transform !== '' ||
        Array.from(n.querySelectorAll('.glass-surface > *')).some((child) => child.style.translate)),
      clone: document.querySelectorAll('[data-anim-clone]').length,
    }), 120)
  }))
  check('列表退场：剩余条目有 FLIP 让位', flip.moved, JSON.stringify(flip))
  check('列表退场：出现退场克隆', flip.clone > 0, `${flip.clone} 个`)
  const frames = await page.evaluate(() => window.__qmxFrames ?? [])
  const withCards = frames.filter((f) => f.opacity !== null)
  const dipped = withCards.some((f) => f.opacity < 0.99)
  check('列表入场：fixture 卡片已渲染', withCards.length > 0, `${withCards.length} 帧`)
  if (withCards.length > 0) {
    check('列表入场：出现过未到终态的卡片', dipped, `${withCards.length} 帧 / 最低 ${Math.min(...withCards.map((f) => f.opacity)).toFixed(2)}`)
    const cardsSettled = await page.$$eval('main [data-key]', (nodes) => nodes.map((n) => {
      let target = n
      while (target.parentElement && target.parentElement.querySelectorAll('[data-key]').length === 1) {
        target = target.parentElement
      }
      return target.style.transform !== '' || target.style.opacity !== ''
    }))
    check('列表入场：结束后无内联样式残留', cardsSettled.every((has) => !has))
  }

  // --- 场景 2b：扫描失败可见可重试；实例列表不等远程版本清单 ---
  let failScans = true
  await page.route('**/api/versions/scan**', (route) => {
    if (failScans) {
      return route.fulfill({
        status: 500,
        json: {
          code: 'INTERNAL', message: 'scan boom', detail: null,
          traceId: 'verify-anim', timestamp: new Date().toISOString(), status: 500,
        },
      })
    }
    return route.fulfill({
      json: {
        path: '.minecraft', noJsonDirs: [], refineRequired: false,
        versions: [
          { name: '1.20.1', dirName: '1.20.1', gameVersion: '1.20.1', state: 'Available', stateDescribe: '', loaders: [] },
        ],
      },
    })
  })
  // 远程版本清单挂住，由测试显式放行：实例列表的显示不该依赖它。
  let remoteStarted = false
  let remoteSettled = false
  let releaseRemote = () => {}
  const remoteGate = new Promise((resolve) => { releaseRemote = resolve })
  await page.route('**/api/versions/remote**', async (route) => {
    remoteStarted = true
    await remoteGate
    remoteSettled = true
    await route.fulfill({ json: [] }).catch(() => {})
  })

  await page.goto(`${VITE_URL}/instances`, { waitUntil: 'domcontentloaded' })
  await page.waitForSelector('[data-scan-error]', { timeout: 15000 })
  const staleCards = await page.$$eval('main [data-key]', (nodes) => nodes.length)
  check('实例扫描失败：显示错误行而不是静默空态', staleCards === 0, `${staleCards} 张残留卡片`)

  failScans = false
  // 实例页可能带首启动提示弹层：先关掉，再用 DOM click 重试（遮罩不拦）。
  for (let i = 0; i < 5; i++) {
    if (!(await page.$('div.fixed.inset-0.z-50'))) break
    await page.keyboard.press('Escape')
    await page.waitForTimeout(250)
  }
  await page.$eval('[data-scan-error] button', (el) => el.click())
  await page.waitForSelector('main [data-key]', { timeout: 8000 })
  const retriedCards = await page.$$eval('main [data-key]', (nodes) => nodes.length)
  check('实例扫描失败：点重试后列表恢复', retriedCards > 0, `${retriedCards} 张卡片`)
  check(
    '实例列表：不等远程版本清单即可显示',
    remoteStarted && !remoteSettled,
    `started=${remoteStarted} settled=${remoteSettled}`,
  )
  // 放行远程请求，别让挂起的路由拖到后面的场景。
  releaseRemote()
  await page.waitForTimeout(150)

  // --- 场景 2c：资源详情里的宽内容不能撑破页面 ---
  await page.route('**/api/resources/**', (route) => {
    const url = new URL(route.request().url())
    if (url.pathname === '/api/resources/wide') {
      return route.fulfill({
        json: {
          id: 'wide', title: '宽内容', description: 'x', author: '', iconUrl: '',
          downloadCount: 0, source: 'modrinth', categories: [], projectUrl: '',
          slug: 'wide', latestVersion: '', category: 'mod',
          // 不可断行的长串：曾经会把单列 grid 轨道撑开、把内容裁在窗口外。
          // 再加多段正文，保证页面本身可滚动，用来验证滚轮不被正文框吞掉。
          body:
            '# 宽内容\n\n' +
            'a'.repeat(400) +
            '\n\n- 列表项一\n- 列表项二\n\n' +
            Array.from({ length: 30 }, (_, i) => `段落 ${i}：` + '文字内容'.repeat(20)).join('\n\n'),
        },
      })
    }
    return route.fulfill({ json: [] })
  })
  await page.route('**/api/resource-favorites**', (route) => route.fulfill({ json: [] }))
  await page.route('**/api/resource-favorite-folders**', (route) => route.fulfill({ json: [] }))
  await page.setViewportSize({ width: 1100, height: 900 })
  await page.goto(`${VITE_URL}/resource-center/wide?source=modrinth&category=mod`, { waitUntil: 'domcontentloaded' })
  await page.waitForSelector('article', { timeout: 15000 })
  // 首启动提示 / Java 警告是模态遮罩：不关掉的话滚轮打在被遮罩的对话框上。
  for (let i = 0; i < 5; i++) {
    if (!(await page.$('div.fixed.inset-0.z-50'))) break
    await page.keyboard.press('Escape')
    await page.waitForTimeout(250)
  }
  await page.waitForTimeout(300)
  const wideLayout = await page.evaluate(() => {
    const main = document.querySelector('main')
    const article = document.querySelector('article')
    return {
      mainScroll: main?.scrollWidth ?? 0,
      mainClient: main?.clientWidth ?? 0,
      docScroll: document.documentElement.scrollWidth,
      docClient: document.documentElement.clientWidth,
      article: Math.round(article?.getBoundingClientRect().width ?? 0),
    }
  })
  check(
    '资源详情：宽内容不撑破页面',
    wideLayout.mainScroll <= wideLayout.mainClient + 1 &&
      wideLayout.docScroll <= wideLayout.docClient + 1 &&
      wideLayout.article > 0 &&
      wideLayout.article <= wideLayout.mainClient,
    JSON.stringify(wideLayout),
  )

  // prose 类此前依赖未安装的 @tailwindcss/typography：列表圆点/缩进、段落间距全失效。
  const typo = await page.evaluate(() => {
    const li = document.querySelector('article li')
    const p = document.querySelector('article p')
    const pcs = p ? getComputedStyle(p) : null
    return {
      liStyle: li ? getComputedStyle(li).listStyleType : null,
      liIndent: li ? Math.round(li.getBoundingClientRect().left - (li.parentElement?.getBoundingClientRect().left ?? 0)) : -1,
      pMargin: pcs ? parseFloat(pcs.marginTop) + parseFloat(pcs.marginBottom) : 0,
      fontSize: pcs ? parseFloat(pcs.fontSize) : 0,
      lineHeight: pcs ? parseFloat(pcs.lineHeight) : 0,
    }
  })
  check(
    '资源详情：markdown 排版生效（列表圆点/缩进/段落间距/行高）',
    typo.liStyle === 'disc' && typo.liIndent > 0 && typo.pMargin > 0 && typo.lineHeight > typo.fontSize,
    JSON.stringify(typo),
  )

  // 正文框曾是 overflow-x-auto（横向滚动容器），会把垂直滚轮吞掉：鼠标停在正文上时页面滚不动。
  const scrollerInfo = () => page.evaluate(() => {
    const el = [...document.querySelectorAll('main div.overflow-y-auto')]
      .find((node) => node.scrollHeight > node.clientHeight + 4)
    return { top: el?.scrollTop ?? 0, max: el ? el.scrollHeight - el.clientHeight : 0 }
  })
  const wheelBefore = await scrollerInfo()
  const articleBox = await page.$eval('article', (el) => {
    const r = el.getBoundingClientRect()
    return { x: r.x + r.width / 2, y: r.y + Math.min(60, r.height / 2) }
  })
  await page.mouse.move(articleBox.x, articleBox.y)
  await page.mouse.wheel(0, 400)
  await page.waitForTimeout(400)
  const wheelAfter = await scrollerInfo()
  check(
    '资源详情：正文区域滚轮仍能滚动页面',
    wheelBefore.max > 0 && wheelAfter.top > wheelBefore.top,
    JSON.stringify({ wheelBefore, wheelAfter, articleBox }),
  )

  // --- 场景 2d：资源中心筛选区展开/收起动画 ---
  await page.evaluate(() => localStorage.removeItem('qomicex-resource-filter-collapsed'))
  await page.goto(`${VITE_URL}/resource-center?source=modrinth&category=mod`, { waitUntil: 'domcontentloaded' })
  await page.waitForSelector('[data-testid="resource-filter-details"]', { state: 'attached', timeout: 40000 })
  await page.waitForTimeout(250)
  const resourceFilterAnim = await page.evaluate(async () => {
    const wait = (ms) => new Promise((r) => setTimeout(r, ms))
    const details = document.querySelector('[data-testid="resource-filter-details"]')
    const toggle = () => [...document.querySelectorAll('button[aria-expanded]')]
      .find((b) => /筛选/.test(b.getAttribute('aria-label') || ''))
    if (!details || !toggle()) return null
    const snap = () => ({
      h: Math.round(details.getBoundingClientRect().height),
      display: getComputedStyle(details).display,
      inert: details.inert,
    })
    const initial = snap()
    const waitIntermediate = async (maxHeight) => {
      const start = performance.now()
      while (performance.now() - start < 400) {
        await new Promise((r) => requestAnimationFrame(r))
        const current = snap()
        if (current.h > 0 && current.h < maxHeight) return current
      }
      return snap()
    }
    toggle().click()
    const expanding = await waitIntermediate(10000)
    await wait(400)
    const expanded = snap()
    toggle().click()
    const collapsing = await waitIntermediate(expanded.h)
    await wait(400)
    const collapsed = snap()
    return { initial, expanding, expanded, collapsing, collapsed }
  })
  check(
    '资源中心：筛选区展开/收起带动画且收起后不可聚焦',
    !!resourceFilterAnim &&
      resourceFilterAnim.initial.h === 0 &&
      resourceFilterAnim.initial.display === 'none' &&
      resourceFilterAnim.initial.inert === true &&
      resourceFilterAnim.expanding.h > 0 &&
      resourceFilterAnim.expanding.h < resourceFilterAnim.expanded.h &&
      resourceFilterAnim.expanded.inert === false &&
      resourceFilterAnim.collapsing.h > 0 &&
      resourceFilterAnim.collapsing.h < resourceFilterAnim.expanded.h &&
      resourceFilterAnim.collapsed.h === 0 &&
      resourceFilterAnim.collapsed.display === 'none' &&
      resourceFilterAnim.collapsed.inert === true,
    JSON.stringify(resourceFilterAnim),
  )

  // --- 场景 3：皮肤库抽屉（骨架尺寸、缩略图占位、滚动自动续接） ---
  // 视口压矮一点，让首屏 20 张卡必然超出「底部 + 300px 预取区」，
  // 否则哨兵一挂载就自动翻页，测不出「滚动触发」这条。
  await page.setViewportSize({ width: 900, height: 500 })

  const accountId = '00000000000040008000000000000001'
  const accountFixture = {
    name: 'SkinTester',
    uuid: accountId,
    token: '',
    accessToken: '',
    refreshToken: '',
    loginMethod: 'Offline',
    hasToken: true,
  }
  const catalogPage = (pageNum, next) => ({
    source: 'skinmc',
    items: Array.from({ length: 20 }, (_, i) => ({
      source: 'skinmc',
      id: `${pageNum}${String(i).padStart(3, '0')}`,
      name: `skin-${pageNum}-${i}`,
      model: 'classic',
    })),
    next: next === null ? null : String(next),
    fallback: false,
  })

  await page.route('**/api/account/**', (route) => route.fulfill({ json: accountFixture }))
  await page.route('**/api/skin/profile/**', (route) => route.fulfill({ json: null }))
  await page.route('**/api/skin/library/sync-accounts', (route) =>
    route.fulfill({ json: { added: 0, items: [] } }))
  await page.route('**/api/skin/library', (route) => route.fulfill({ json: [] }))
  await page.route('**/api/skin/catalog**', async (route) => {
    const url = new URL(route.request().url())
    const pageNum = Number(url.searchParams.get('page') ?? '1')
    await new Promise((resolve) => setTimeout(resolve, pageNum === 1 ? 900 : 300))
    return route.fulfill({ json: pageNum === 1 ? catalogPage(1, 2) : catalogPage(2, null) })
  })
  // 贴图一律给一张合法的 64x64 PNG：abort 或 1x1 贴图会让 three/skinview3d 以
  // Event 拒绝 / 探测不到模型，变成 unhandledrejection 或立即失败态。
  const skinPng = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAYAAACqaXHeAAAAmElEQVR4nO3QMREAIBDAsJeNHOTgCmRkoEP2Xmftc382OkBrgA7QGqADtAboAK0BOkBrgA7QGqADtAboAK0BOkBrgA7QGqADtAboAK0BOkBrgA7QGqADtAboAK0BOkBrgA7QGqADtAboAK0BOkBrgA7QGqADtAboAK0BOkBrgA7QGqADtAboAO0B1JrypMWMkPYAAAAASUVORK5CYII=',
    'base64',
  )
  // 前几次贴图请求先挂起：组件 10s 超时后自动重试一次，20s 仍超时进入失败态；
  // 之后放行并点重试，验证重试真的再发请求、成功后失败提示清除。
  let holdTextures = true
  let releaseTextures = () => {}
  const textureGate = new Promise((resolve) => { releaseTextures = resolve })
  let textureRequests = 0
  // 在路由处理里通知（而不是靠 Node 侧读计数）：请求真正被 Playwright 处理后才算一次，
  // 否则点完重试立刻读计数会读到旧值。按 URL 去重，避免同 URL 的重复请求误报。
  const textureUrls = []
  let onNewTextureUrl = () => {}
  await page.route('**/texture**', async (route) => {
    textureRequests += 1
    const url = route.request().url()
    if (!textureUrls.includes(url)) {
      textureUrls.push(url)
      onNewTextureUrl()
    }
    if (holdTextures) await textureGate
    return route.fulfill({ status: 200, contentType: 'image/png', body: skinPng })
  })

  await page.goto(`${VITE_URL}/accounts/${accountId}`, { waitUntil: 'domcontentloaded' })
  await page.waitForSelector('[data-skin-library-open]', { timeout: 15000 })
  // 账户详情可能带首启动提示 / 错误弹层：先连续 Esc 关掉，再用 DOM click 打开抽屉
  // （即使还有遮罩也不会被指针事件拦下）。
  for (let i = 0; i < 5; i++) {
    const blocking = await page
      .$eval('div.fixed.inset-0.z-50', (node) => (node.textContent ?? '').trim().slice(0, 60))
      .catch(() => null)
    if (!blocking) break
    await page.keyboard.press('Escape')
    await page.waitForTimeout(250)
  }

  // 皮肤加载失败态：挂起的贴图超时（含自动重试一次）后出现提示；
  // 点重试应先发一次新请求并清除提示，之后不会再回到失败态。
  await page.waitForSelector('[data-skin-load-failed]', { timeout: 30000 })
  const requestsAtFailure = textureRequests
  // 点击前先挂上「新纹理请求」的通知，等它真的被路由处理后才能读计数
  const retryRequestHandled = new Promise((resolve) => { onNewTextureUrl = resolve })
  await page.$eval('[data-skin-retry]', (el) => el.click())
  await Promise.race([
    retryRequestHandled,
    page.waitForTimeout(5000).then(() => {
      throw new Error('点击重试后 5s 内没有新的纹理请求')
    }),
  ])
  const requestsAfterRetry = textureRequests
  await page.waitForSelector('[data-skin-load-failed]', { state: 'detached', timeout: 5000 })
  // 放行挂起的贴图，别让路由永远不 settle
  holdTextures = false
  releaseTextures()
  await page.waitForTimeout(1500)
  const failedAfterRetry = await page.$('[data-skin-load-failed]')
  check(
    '账户详情：皮肤加载失败显示重试，重试发起新请求后提示清除',
    requestsAfterRetry > requestsAtFailure && !failedAfterRetry,
    `${requestsAtFailure} → ${requestsAfterRetry} 次请求`,
  )

  await page.$eval('[data-skin-library-open]', (el) => el.click())
  await page.waitForSelector('[data-skin-tabs]', { timeout: 5000 })
  await page.click('[data-skin-tabs] button:nth-of-type(2)')

  await page.waitForSelector('[data-skin-skeleton]', { timeout: 5000 })
  const skinSkeletonCount = await page.$$eval('[data-skin-skeleton] > div', (nodes) => nodes.length)
  const skinCardsDuring = await page.$$eval('[data-skin-grid] [data-key]', (nodes) => nodes.length)
  const skeletonHeight = await page.$eval('[data-skin-skeleton] > div', (node) =>
    Math.round(node.getBoundingClientRect().height))
  check('皮肤骨架：慢接口时先出占位、不出卡片', skinSkeletonCount > 0 && skinCardsDuring === 0, `${skinSkeletonCount} 占位 / ${skinCardsDuring} 卡片`)

  await page.waitForSelector('[data-skin-grid="catalog"] [data-key]', { timeout: 8000 })
  const enterAnimated = await page.evaluate(() => new Promise((resolve) => {
    const started = performance.now()
    const tick = () => {
      const nodes = document.querySelectorAll('[data-skin-grid] [data-key]')
      // useAnimatedList 直接写内联 opacity/transform；有任一残留即在补间中。
      if (Array.from(nodes).some((n) => n.style.opacity !== '' || n.style.transform !== '')) return resolve(true)
      if (performance.now() - started > 900) return resolve(false)
      requestAnimationFrame(tick)
    }
    tick()
  }))
  check('皮肤列表：卡片有入场补间', enterAnimated)

  const cardHeight = await page.$eval('[data-skin-grid="catalog"] [data-key]', (node) =>
    Math.round(node.getBoundingClientRect().height))
  check('皮肤骨架：与真实卡片同高', Math.abs(skeletonHeight - cardHeight) <= 1, `骨架 ${skeletonHeight}px / 卡片 ${cardHeight}px`)

  const thumbs = await page.$$eval('[data-skin-grid="catalog"] [data-key]', (nodes) => nodes.map((n) => ({
    shimmer: !!n.querySelector('.animate-shimmer'),
    img: !!n.querySelector('img'),
  })))
  check(
    '皮肤缩略图：每张卡要么骨架高光要么已出图',
    thumbs.length > 0 && thumbs.every((t) => t.shimmer || t.img),
    `${thumbs.filter((t) => t.shimmer).length} 张在闪 / ${thumbs.filter((t) => t.img).length} 张已出图`,
  )

  const firstPageCount = await page.$$eval('[data-skin-grid="catalog"] [data-key]', (nodes) => nodes.length)
  // 先确认首屏没有自动续页：否则下面的「滚动后续接」可能只是哨兵挂载即翻页。
  await page.waitForTimeout(400)
  const idleCount = await page.$$eval('[data-skin-grid="catalog"] [data-key]', (nodes) => nodes.length)
  check(
    '皮肤列表：滚动前停留在第一页',
    firstPageCount === 20 && idleCount === 20,
    `${firstPageCount} → ${idleCount} 条`,
  )

  await page.evaluate(() => {
    document.querySelector('[data-load-more-sentinel]')?.scrollIntoView({ block: 'end' })
  })
  await page.waitForFunction(
    (expected) => document.querySelectorAll('[data-skin-grid="catalog"] [data-key]').length >= expected,
    firstPageCount + 20,
    { timeout: 8000 },
  )
  const keys = await page.$$eval('[data-skin-grid="catalog"] [data-key]', (nodes) =>
    nodes.map((n) => n.getAttribute('data-key')))
  check(
    '皮肤列表：滚动自动续接且无重复条目',
    keys.length === 40 && new Set(keys).size === keys.length,
    `${keys.length} 条 / ${new Set(keys).size} 唯一`,
  )
  // 到底后哨兵只应剩「已显示全部 N 个结果」：有按钮/转圈说明还停在加载更多或加载中。
  const footer = await page.$eval('[data-load-more-sentinel]', (node) => ({
    text: (node.textContent ?? '').trim(),
    hasButton: !!node.querySelector('button'),
    spinning: !!node.querySelector('.animate-spin'),
  }))
  check(
    '皮肤列表：到底后只显示已全部加载',
    footer.text.length > 0 && footer.text.includes(String(keys.length)) && !footer.hasButton && !footer.spinning,
    JSON.stringify(footer),
  )

  await page.keyboard.press('Escape')
  await page.waitForTimeout(200)
  await page.setViewportSize({ width: 1280, height: 720 })

  // --- 场景 4：全局门控 ---
  await page.evaluate(() => {
    document.documentElement.dataset.animEnabled = 'false'
    document.documentElement.style.setProperty('--anim-duration-multiplier', '0')
    for (const n of document.querySelectorAll('main [data-reveal]')) n.dataset.qmxOld = '1'
  })
  await page.click('a[href="/settings"]').catch(async () => {
    await page.evaluate(() => document.querySelector('a[href="/settings"]').click())
  })
  // 与场景 1 同理：点击只派发事件，新路由的 DOM 还没提交。固定等待 150ms 在冷启动
  // 或慢机器上会采到上一页（此时 `[]`，断言必挂）。改为在页面内等新区块出现。
  const gated = await page.evaluate(async () => {
    const deadline = performance.now() + 30000
    while (performance.now() < deadline) {
      const fresh = [...document.querySelectorAll('main [data-reveal]')].filter((n) => !n.dataset.qmxOld)
      if (fresh.length > 0) {
        return fresh.map((n) => ({ inlineOpacity: n.style.opacity, inlineTransform: n.style.transform }))
      }
      await new Promise((r) => requestAnimationFrame(r))
    }
    return []
  })
  check(
    '门控：关闭动画后不写入内联样式',
    gated.length > 0 && gated.every((s) => s.inlineOpacity === '' && s.inlineTransform === ''),
    JSON.stringify(gated),
  )

  // --- 场景 5：「下载新版本」分类卡随列表滚动收起/展开（useHideOnScroll）---
  // stub 默认没有远程版本清单，这里补一份，才能拿到可滚动的列表容器。
  const remoteVersions = [
    { id: '26.4.1', type: 'release' },
    { id: '26w14a', type: 'snapshot' },
    { id: '3D Shareware', type: 'april_fools' },
    { id: 'b1.7.3', type: 'old_beta' },
    { id: 'a1.2.6', type: 'old_alpha' },
    ...Array.from({ length: 60 }, (_, i) => ({ id: `1.20.${60 - i}`, type: 'release' })),
  ].map((v) => ({ ...v, releaseTime: '2026-12-17T00:00:00Z' }))
  for (const host of ['http://127.0.0.1:5000', 'http://localhost:5000']) {
    await page.route(`${host}/api/versions/remote*`, (route) =>
      route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(remoteVersions) }))
  }

  await page.click('a[href="/instances"]').catch(async () => {
    await page.evaluate(() => document.querySelector('a[href="/instances"]').click())
  })
  // 首启动可能有 Java/EULA 弹窗挡住点击：先连续 Esc 关掉，再用页面内点击绕过遮罩
  for (let i = 0; i < 5; i++) {
    if (!(await page.$('div.fixed.inset-0.z-50'))) break
    await page.keyboard.press('Escape')
    await page.waitForTimeout(250)
  }
  await page.waitForFunction(
    () => [...document.querySelectorAll('button')].some((b) => (b.textContent ?? '').includes('下载新版本')),
    undefined,
    { timeout: 30000 },
  )
  await page.evaluate(() => {
    const b = [...document.querySelectorAll('button')].find((x) => (x.textContent ?? '').includes('下载新版本'))
    b?.click()
  })
  await page.waitForSelector('[data-testid="version-filter-card"]', { timeout: 30000 })
  await page.waitForSelector('[data-testid="version-list-scroll"]', { timeout: 30000 })
  await page.waitForTimeout(600)

  const filterCard = () => page.evaluate(() => {
    const card = document.querySelector('[data-testid="version-filter-card"]')
    const details = document.querySelector('[data-testid="version-filter-details"]')
    const list = document.querySelector('[data-testid="version-list-scroll"]')
    return {
      h: card ? Math.round(card.getBoundingClientRect().height) : null,
      detailsHeight: details ? Math.round(details.getBoundingClientRect().height) : null,
      listHeight: list ? Math.round(list.getBoundingClientRect().height) : null,
      pointerEvents: card ? getComputedStyle(card).pointerEvents : null,
      scrollTop: list ? Math.round(list.scrollTop) : null,
      scrollable: list ? list.scrollHeight - list.clientHeight : null,
      detailsInert: details?.inert,
      searchVisible: !!document.querySelector('[data-testid="version-filter-card"] input'),
    }
  })

  const shown = await filterCard()
  check(
    '分类卡：进入下载新版本视图时可见',
    (shown.h ?? 0) > 0 && (shown.detailsHeight ?? 0) > 0 && shown.searchVisible,
    JSON.stringify(shown),
  )

  const typeIcons = await page.evaluate(() => {
    const result = {}
    for (const key of ['26.4.1', '26w14a', '3D Shareware', 'b1.7.3', 'a1.2.6']) {
      result[key] = document.querySelector(`[data-key="${key}"] img`)?.getAttribute('src')
    }
    return result
  })
  check('版本卡：五类版本使用对应默认图标', JSON.stringify(typeIcons) === JSON.stringify({
    '26.4.1': '/instances-icons/Grass.png',
    '26w14a': '/instances-icons/RedstoneLampOn.png',
    '3D Shareware': '/instances-icons/TNT.png',
    'b1.7.3': '/instances-icons/GoldBlock.png',
    'a1.2.6': '/instances-icons/CobbleStone.png',
  }), JSON.stringify(typeIcons))

  // 向下滚动列表（超过 24px 阈值）→ 卡片收起
  const hidden = await page.evaluate(async () => {
    const list = document.querySelector('[data-testid="version-list-scroll"]')
    if (!list) return null
    list.scrollTop = 200
    list.dispatchEvent(new Event('scroll'))
    await new Promise((r) => setTimeout(r, 500))
    const card = document.querySelector('[data-testid="version-filter-card"]')
    const details = document.querySelector('[data-testid="version-filter-details"]')
    return {
      h: card ? Math.round(card.getBoundingClientRect().height) : null,
      detailsHeight: details ? Math.round(details.getBoundingClientRect().height) : null,
      listHeight: list ? Math.round(list.getBoundingClientRect().height) : null,
      pointerEvents: card ? getComputedStyle(card).pointerEvents : null,
      detailsInert: details?.inert,
      searchVisible: !!document.querySelector('[data-testid="version-filter-card"] input'),
    }
  })
  check(
    '分类卡：下滑收起详情、工具行保留且列表补满空间',
    !!hidden && hidden.detailsHeight === 0 && hidden.detailsInert && hidden.searchVisible && (hidden.listHeight ?? 0) > (shown.listHeight ?? 0) + 50,
    JSON.stringify({ shown, hidden }),
  )

  // 反向滚回顶部 → 卡片展开
  const restored = await page.evaluate(async () => {
    const list = document.querySelector('[data-testid="version-list-scroll"]')
    if (!list) return null
    list.scrollTop = 0
    list.dispatchEvent(new Event('scroll'))
    await new Promise((r) => setTimeout(r, 500))
    const card = document.querySelector('[data-testid="version-filter-card"]')
    const details = document.querySelector('[data-testid="version-filter-details"]')
    return {
      h: card ? Math.round(card.getBoundingClientRect().height) : null,
      detailsHeight: details ? Math.round(details.getBoundingClientRect().height) : null,
      listHeight: Math.round(list.getBoundingClientRect().height),
      scrollTop: Math.round(list.scrollTop),
    }
  })
  check(
    '分类卡：上滑回顶后恢复高度',
    (restored?.detailsHeight ?? 0) > 0 && restored?.listHeight === shown.listHeight,
    JSON.stringify(restored),
  )

  const downloadFilterAnim = await page.evaluate(async () => {
    const wait = (ms) => new Promise((r) => setTimeout(r, ms))
    const details = document.querySelector('[data-testid="version-filter-details"]')
    const toggle = () => [...document.querySelectorAll('button')]
      .find((b) => ['收起筛选', '展开筛选'].includes(b.getAttribute('aria-label') || ''))
    if (!details || !toggle()) return null
    const snap = () => ({
      h: Math.round(details.getBoundingClientRect().height),
      inert: details.inert,
    })
    const expandedStart = snap()
    toggle().click()
    await wait(60)
    const collapsing = snap()
    await wait(400)
    const collapsed = snap()
    toggle().click()
    await wait(70)
    const expanding = snap()
    await wait(400)
    const expanded = snap()
    return { expandedStart, collapsing, collapsed, expanding, expanded, aria: toggle().getAttribute('aria-expanded') }
  })
  check(
    '分类卡：手动收起/展开带高度动画且收起后不可聚焦',
    !!downloadFilterAnim &&
      downloadFilterAnim.collapsing.h > 0 &&
      downloadFilterAnim.collapsing.h < downloadFilterAnim.expandedStart.h &&
      downloadFilterAnim.collapsed.h === 0 &&
      downloadFilterAnim.collapsed.inert === true &&
      downloadFilterAnim.expanding.h > 0 &&
      downloadFilterAnim.expanding.h < downloadFilterAnim.expanded.h &&
      downloadFilterAnim.expanded.inert === false &&
      downloadFilterAnim.expanded.h === downloadFilterAnim.expandedStart.h &&
      downloadFilterAnim.aria === 'true',
    JSON.stringify(downloadFilterAnim),
  )

  await page.evaluate(() => document.querySelector('[data-key="26.4.1"]')?.click())
  await page.waitForSelector('#iname')
  const iconTrigger = page.getByTestId('instance-icon-trigger')
  const defaultPreview = await iconTrigger.locator('img').getAttribute('src')
  await iconTrigger.click()
  await page.waitForSelector('[data-testid="instance-icon-panel"]')
  const iconPanelInfo = await page.evaluate(() => {
    const panel = document.querySelector('[data-testid="instance-icon-panel"]')
    if (!panel) return null
    const buttons = [...panel.querySelectorAll('button')]
    const defaultBtn = buttons.find((b) => b.getAttribute('aria-label') === '默认图标')
    const customBtn = buttons.find((b) => b.getAttribute('aria-label') === '自定义图标')
    const builtinBtns = buttons.filter((b) => b.hasAttribute('aria-pressed') && b !== defaultBtn)
    const grid = panel.querySelector('.grid')
    return {
      role: panel.getAttribute('role'),
      labels: [...panel.querySelectorAll('section > p')].map((p) => p.textContent),
      defaultPressed: defaultBtn?.getAttribute('aria-pressed'),
      defaultSize: defaultBtn ? Math.round(defaultBtn.getBoundingClientRect().width) : 0,
      defaultRadius: defaultBtn ? getComputedStyle(defaultBtn).borderRadius : '',
      defaultBgImage: defaultBtn ? getComputedStyle(defaultBtn).backgroundImage : '',
      triggerBgImage: getComputedStyle(document.querySelector('[data-testid="instance-icon-trigger"]')).backgroundImage,
      builtinCount: builtinBtns.length,
      gridCols: grid ? getComputedStyle(grid).gridTemplateColumns.split(' ').length : 0,
      custom: !!customBtn,
      arrow: !!panel.closest('[data-side]')?.querySelector(':scope > span[aria-hidden]'),
    }
  })
  check(
    '图标选择器：分组浮层与默认/内置/自定义入口',
    defaultPreview === '/instances-icons/Grass.png' &&
      !!iconPanelInfo &&
      iconPanelInfo.role === 'dialog' &&
      JSON.stringify(iconPanelInfo.labels) === JSON.stringify(['默认图标', '内置图标', '自定义图标']) &&
      iconPanelInfo.defaultPressed === 'true' &&
      iconPanelInfo.defaultSize >= 48 &&
      iconPanelInfo.defaultRadius === '12px' &&
      iconPanelInfo.defaultBgImage === 'none' &&
      iconPanelInfo.triggerBgImage === 'none' &&
      iconPanelInfo.builtinCount === 17 &&
      iconPanelInfo.gridCols === 6 &&
      iconPanelInfo.custom &&
      iconPanelInfo.arrow,
    JSON.stringify({ defaultPreview, iconPanelInfo }),
  )
  await page.keyboard.press('Escape')
  await page.waitForFunction(() => !document.querySelector('[data-testid="instance-icon-panel"]'))
  const pickerFocusBack = await iconTrigger.evaluate((el) => document.activeElement === el)
  check('图标选择器：Escape 关闭并回焦触发按钮', pickerFocusBack)

  let createBody
  for (const host of ['http://127.0.0.1:5000', 'http://localhost:5000']) {
    await page.route(`${host}/api/loaders/versions*`, (route) => route.fulfill({ json: [{ version: '68.0.2', isRecommended: true }] }))
    await page.route(`${host}/api/loaders/addons*`, (route) => route.fulfill({ json: [] }))
    await page.route(`${host}/api/instance`, async (route) => {
      if (route.request().method() !== 'POST') return route.fallback()
      createBody = route.request().postDataJSON()
      await route.fulfill({ json: {
        id: 'icon-test',
        name: createBody.name,
        gameVersion: createBody.gameVersion,
        loader: createBody.loader,
        icon: createBody.icon,
        iconData: createBody.iconData,
        gameDir: createBody.gameDir,
      } })
    })
    await page.route(`${host}/api/versions/scan*`, (route) => route.fulfill({ json: { versions: [], refineRequired: false } }))
    await page.route(`${host}/api/instance/sync-scan*`, (route) => route.fulfill({ json: [] }))
    await page.route(`${host}/api/instance/*/install`, (route) => route.fulfill({ json: {} }))
  }

  const loaderSelect = page.locator('button').filter({ hasText: '无（纯净原版）' }).first()
  await loaderSelect.click()
  const forgeOption = page.getByRole('button', { name: 'Forge', exact: true }).last()
  const optionGap = await forgeOption.evaluate((btn) => {
    const icon = btn.querySelector('img')
    const label = btn.querySelector('span')
    if (!icon || !label) return null
    return {
      gap: Math.round(label.getBoundingClientRect().left - icon.getBoundingClientRect().right),
      columnGap: getComputedStyle(btn).columnGap,
    }
  })
  check(
    '加载器下拉：图标与文字有间距',
    !!optionGap && optionGap.gap >= 6 && optionGap.columnGap === '8px',
    JSON.stringify(optionGap),
  )
  await forgeOption.click()
  await page.waitForTimeout(200)
  const forgeIcon = await iconTrigger.locator('img').getAttribute('src')
  check(
    '配置下载：默认图标随加载器变化',
    defaultPreview === '/instances-icons/Grass.png' && forgeIcon === '/instances-icons/Anvil.png',
    forgeIcon ?? '',
  )

  await iconTrigger.click()
  await page.waitForSelector('[data-testid="instance-icon-panel"]')
  const cobbleTile = page.getByRole('button', { name: 'CobbleStone', exact: true })
  const cobbleTileStyle = await cobbleTile.evaluate((el) => ({
    pressed: el.getAttribute('aria-pressed'),
    size: Math.round(el.getBoundingClientRect().width),
    radius: getComputedStyle(el).borderRadius,
    bgImage: getComputedStyle(el).backgroundImage,
  }))
  await cobbleTile.click()
  await page.waitForFunction(() => !document.querySelector('[data-testid="instance-icon-panel"]'))
  const selectedIcon = await iconTrigger.locator('img').getAttribute('src')
  const pickerSelectFocus = await iconTrigger.evaluate((el) => document.activeElement === el)
  await iconTrigger.click()
  await page.waitForSelector('[data-testid="instance-icon-panel"]')
  const cobblePressed = await page.getByRole('button', { name: 'CobbleStone', exact: true }).getAttribute('aria-pressed')
  await page.keyboard.press('Escape')
  await page.waitForFunction(() => !document.querySelector('[data-testid="instance-icon-panel"]'))
  check(
    '配置下载：可选择内置图标',
    cobbleTileStyle.pressed === 'false' &&
      cobbleTileStyle.size >= 40 &&
      cobbleTileStyle.radius === '12px' &&
      cobbleTileStyle.bgImage === 'none' &&
      selectedIcon === '/instances-icons/CobbleStone.png' &&
      pickerSelectFocus &&
      cobblePressed === 'true',
    JSON.stringify({ cobbleTileStyle, selectedIcon, pickerSelectFocus, cobblePressed }),
  )

  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64')
  await page.locator('input[type="file"][accept*="image/png"]').setInputFiles({ name: 'icon.png', mimeType: 'image/png', buffer: png })
  await page.waitForFunction(() => document.querySelector('[data-testid="instance-icon-trigger"] img')?.src.startsWith('data:image/png'))
  await iconTrigger.click()
  await page.waitForSelector('[data-testid="instance-icon-panel"]')
  const customPanelState = await page.evaluate(() => {
    const panel = document.querySelector('[data-testid="instance-icon-panel"]')
    const defaultBtn = panel?.querySelector('button[aria-label="默认图标"]')
    const customBtn = panel?.querySelector('button[aria-label="自定义图标"]')
    return {
      defaultPressed: defaultBtn?.getAttribute('aria-pressed'),
      customPreview: customBtn?.querySelector('img')?.getAttribute('src')?.slice(0, 22),
    }
  })
  await page.keyboard.press('Escape')
  await page.waitForFunction(() => !document.querySelector('[data-testid="instance-icon-panel"]'))
  check(
    '配置下载：自定义图片预览并跟随默认选中态',
    customPanelState.defaultPressed === 'true' && customPanelState.customPreview === 'data:image/png;base64,',
    JSON.stringify(customPanelState),
  )
  await page.waitForFunction(() => [...document.querySelectorAll('button')].some((b) => b.textContent?.includes('开始下载') && !b.disabled))
  await page.getByRole('button', { name: '开始下载', exact: true }).click()
  await page.waitForURL('**/downloads')
  check(
    '配置下载：自定义图片优先于默认图标',
    createBody?.icon === null && createBody?.iconData?.startsWith('data:image/png') && createBody?.loader === 'Forge',
    JSON.stringify({ icon: createBody?.icon, iconDataPrefix: createBody?.iconData?.slice(0, 30), loader: createBody?.loader }),
  )

  const instance = { id: 'graphics', name: 'graphics', gameDir: '.minecraft', gameVersion: '26.2', versionIsolation: true }
  const backend = {
    name: 'preferredGraphicsBackend',
    description: '',
    valueKind: 'Enum',
    validValuesRaw: 'default,opengl,vulkan',
    currentValue: 'default',
    isAvailableInCurrentVersion: false,
  }
  const writes = []
  await page.route('**/api/account', route => route.fulfill({ json: [] }))
  await page.route('**/api/instance', route => route.fulfill({ json: [instance] }))
  await page.route('**/api/instance/graphics', route => {
    if (route.request().method() === 'PUT') Object.assign(instance, route.request().postDataJSON())
    return route.fulfill({ json: instance })
  })
  await page.route('**/api/instance/graphics/files/options', route => route.fulfill({ json: [
    instance.versionIsolation ? backend : { ...backend, currentValue: 'vulkan' },
    { ...backend, name: 'otherOption', validValuesRaw: 'low,high', currentValue: 'low' },
  ] }))
  await page.route('**/api/instance/graphics/files/options/preferredGraphicsBackend', async route => {
    writes.push(route.request().postDataJSON().value)
    await route.fulfill({ json: {} })
  })
  const settingsUrl = `${VITE_URL}/instances/graphics?tab=gamesettings`
  await page.goto(settingsUrl)
  await page.getByText('otherOption', { exact: true }).waitFor()
  const label = page.getByText('渲染后端', { exact: true })
  check('游戏设置：低版本仅隐藏渲染后端', await label.count() === 0)
  backend.isAvailableInCurrentVersion = true
  await page.goto(settingsUrl)
  await label.waitFor()
  for (let i = 0; i < 3; i++) {
    await page.keyboard.press('Escape')
    await page.waitForTimeout(200)
  }
  await page.getByPlaceholder('搜索设置项...').fill('vulkan')
  await page.getByText('otherOption', { exact: true }).waitFor({ state: 'hidden' })
  check('游戏设置：搜索 Vulkan 显示渲染后端且加载时没有写入', await label.isVisible() && writes.length === 0)
  await page.getByRole('button', { name: '游戏默认' }).click()
  await page.getByRole('button', { name: 'OpenGL' }).waitFor()
  await Promise.all([
    page.waitForResponse('**/files/options/preferredGraphicsBackend'),
    page.getByRole('button', { name: 'Vulkan' }).click(),
  ])
  check('游戏设置：选择 Vulkan 只写入一次小写值', writes.length === 1 && writes[0] === 'vulkan')
  await page.locator('main').getByText('设置', { exact: true }).first().click()
  const priority = page.getByText('游戏进程优先级', { exact: true })
  await priority.waitFor()
  await page.getByRole('button', { name: 'Vulkan', exact: true }).waitFor()
  const rows = await Promise.all(['游戏窗口', '渲染后端', '游戏进程优先级'].map(async text =>
    (await page.getByText(text, { exact: true }).boundingBox())?.y))
  check('启动：渲染后端位于游戏窗口和进程优先级之间', rows[0] < rows[1] && rows[1] < rows[2])
  await page.getByRole('button', { name: 'Vulkan', exact: true }).click()
  await Promise.all([
    page.waitForResponse('**/files/options/preferredGraphicsBackend'),
    page.getByRole('button', { name: 'OpenGL', exact: true }).click(),
  ])
  await page.locator('main').getByText('游戏设置', { exact: true }).first().click()
  await page.getByText('otherOption', { exact: true }).waitFor()
  check('启动：切换 OpenGL 后游戏设置同步回显', writes.join(',') === 'vulkan,opengl' &&
    await page.getByRole('button', { name: 'OpenGL', exact: true }).isVisible())
  await page.locator('main').getByText('设置', { exact: true }).first().click()
  await page.getByRole('button', { name: '开启', exact: true }).click()
  await Promise.all([
    page.waitForResponse('**/instance/graphics/files/options'),
    page.getByRole('button', { name: '关闭', exact: true }).click(),
  ])
  await page.getByRole('button', { name: 'Vulkan', exact: true }).waitFor()
  check('启动：关闭版本隔离后读取共享配置且不写入', instance.versionIsolation === false && writes.length === 2)


  const worldApi = '**/api/instance/map-test'
  await page.route('**/api/account', (route) => route.fulfill({ json: [] }))
  await page.route(worldApi, (route) => route.fulfill({ json: {
    id: 'map-test', name: 'Map test', gameVersion: '1.20.1', loader: 'Vanilla', gameDir: '.minecraft',
  } }))
  await page.route(`${worldApi}/files/saves/metadata`, (route) => route.fulfill({
    json: [{ name: 'Test', filePath: '.minecraft/saves/Test', lastPlayed: 0 }],
  }))
  const saveGate = Promise.withResolvers()
  const tileGate = Promise.withResolvers()
  await page.route(`${worldApi}/world/open`, (route) => saveGate.promise.then(() => route.fulfill({ json: {
    key: route.request().postDataJSON().key,
    info: {
      saveDir: '.minecraft/saves/Test', levelName: 'Test', worldSeed: '-9123456789012345678',
      canPredictStructures: true, paletteMappedBlocks: 42,
      seedMap: { version: '1.20.1', dimensions: [0], palette: {
        1: ['plains', [141, 179, 96]], 4: ['forest', [5, 102, 33]],
      } },
      structureGeneration: { era: 'modern', largeBiomes: false },
      dimensions: [
        { id: -1, name: '下界', minY: 0, maxY: 127, chunkCount: 10, hasData: true },
        { id: 0, name: '主世界', minY: -64, maxY: 319, chunkCount: 90, hasData: true },
      ],
      player: { name: 'Player', dimension: 0, x: 32, y: 67, z: -32 },
      waypoints: [{ name: '矿道 <A>', dimension: 0, x: 400, y: 32, z: -120, color: '#4682b4', kind: 'normal', source: 'xaero' }],
    },
  } })))
  const terrain = Buffer.from(await page.evaluate(() => {
    const canvas = document.createElement('canvas')
    canvas.width = 2
    canvas.height = 1
    canvas.getContext('2d').fillRect(0, 0, 1, 1)
    return canvas.toDataURL().split(',')[1]
  }), 'base64')
  const netherRequests = []
  const biomeRequests = []
  await page.route(`${worldApi}/world/biomes/**`, (route) => {
    const url = new URL(route.request().url())
    biomeRequests.push(url)
    return route.fulfill({
      contentType: 'application/octet-stream',
      body: Buffer.alloc(64 * 64, url.searchParams.get('height') === '64' ? 1 : 4),
    })
  })
  await page.route(`${worldApi}/world/tile/**`, async (route) => {
    await tileGate.promise
    const path = new URL(route.request().url()).pathname
    if (path.split('/').at(-4) !== '-1') return route.fulfill({ body: terrain, contentType: 'image/png' })
    netherRequests.push(path)
    if (netherRequests.length === 1) return route.fulfill({ status: 503 })
    // 空响应没有可解码的图片，只有读取响应头跳过解码才能成功。
    return route.fulfill({
      body: '', contentType: 'image/png',
      headers: { 'X-Tile-Empty': '1', 'Access-Control-Expose-Headers': 'X-Tile-Empty' },
    })
  })
  await page.route(`${worldApi}/world/probe/**`, (route) => route.fulfill({
    json: new URL(route.request().url()).pathname.split('/').at(-3) === '-1'
      ? { y: null, name: null, id: null } : { y: 64, name: 'Stone', id: 'minecraft:stone' },
  }))
  let structureChecks = 0
  const structureRequests = []
  await page.route(`${worldApi}/world/structure/**`, (route) => {
    structureChecks++
    const path = new URL(route.request().url()).pathname
    const points = route.request().postDataJSON()
    structureRequests.push({ kind: path.split('/').at(-1), points })
    if (path.endsWith('/mansion')) return route.fulfill({ json: [] })
    const [[x, z]] = points
    const sx = path.endsWith('/stronghold') ? x + 16 : x
    return route.fulfill({ json: [{ x: sx, z, confirmed: true }] })
  })
  await page.route(`${worldApi}/world/close*`, (route) => route.fulfill({ status: 204 }))
  await page.goto(`${VITE_URL}/instances/map-test?tab=saves`)
  await page.getByRole('button', { name: '世界预览' }).click()
  const preview = page.getByRole('dialog', { name: /世界预览/ })
  const map = preview.locator('.world-map')
  const slice = preview.getByRole('slider')
  const parsing = preview.getByRole('status').filter({ hasText: '正在解析存档' })
  await parsing.waitFor()
  check('世界预览：解析只显示紧凑提示，不铺满灰色骨架', await parsing.evaluate((el) =>
    el.clientHeight < el.parentElement.clientHeight / 2 && !el.parentElement.querySelector('.skeleton-shimmer')))
  saveGate.resolve()
  const tileLoading = preview.getByRole('status', { name: '加载中...' })
  await tileLoading.waitFor()
  check('世界预览：加载时由同一层主题底图覆盖视口', await map.evaluate((el) =>
    el.ariaBusy === 'true' && getComputedStyle(el).backgroundColor === 'rgba(0, 0, 0, 0)' &&
    getComputedStyle(el.parentElement, '::before').maskImage !== 'none'))
  await page.emulateMedia({ reducedMotion: 'reduce' })
  check('世界预览：减少动态效果时保留提示但停止旋转', await tileLoading.locator('svg').evaluate((el) =>
    getComputedStyle(el).animationName === 'none'))
  await page.emulateMedia({ reducedMotion: null })
  tileGate.resolve()
  await tileLoading.waitFor({ state: 'detached' })
  check('世界预览：地形清晰绘制，透明部分不填色', await map.locator('.leaflet-tile-loaded').first().evaluate((tile) => {
    const ctx = tile.getContext('2d')
    return getComputedStyle(tile).imageRendering === 'pixelated' && ctx.getImageData(0, 0, 1, 1).data[3] === 255 &&
      ctx.getImageData(tile.width - 1, 0, 1, 1).data[3] === 0
  }))
  check('世界预览：首开跟随玩家维度', await slice.inputValue() === '319' && await slice.getAttribute('min') === '-64')
  const mapWidth = await map.evaluate((el) => el.clientWidth)
  await map.hover({ position: { x: 80, y: 100 } })
  await preview.getByText('Stone (minecraft:stone)').waitFor()
  await preview.getByRole('button', { name: '收起侧边栏' }).click()
  check('世界预览：移出地图清空方块探测', !(await preview.getByText('Stone (minecraft:stone)').count()))
  check('世界预览：地图操作不选中背后的存档', !(await page.locator('[data-select-item] [role="checkbox"]').isChecked()))
  check('世界预览：侧栏收起后地图占满空间', !(await slice.isVisible()) && await map.evaluate((el) => el.clientWidth) > mapWidth)
  await preview.getByRole('button', { name: '展开侧边栏' }).click()
  await preview.getByRole('switch', { name: '地形阴影' }).click()
  check('世界预览：关闭阴影时禁用高度明暗', await preview.getByRole('switch', { name: '高度明暗' }).isDisabled())
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
      writeText: async (text) => { window.__mapClipboard = text },
    } })
  })
  const mapCommand = map.locator('.leaflet-popup-content code')
  const pinInput = map.getByRole('textbox', { name: '标记名称' })
  const pinMenu = preview.getByRole('button', { name: '前往标记' })
  await map.click({ position: { x: 80, y: 100 } })
  const teleport = await mapCommand.innerText()
  await map.getByRole('button', { name: '复制传送命令' }).click()
  check('世界预览：点击复制探测方块上方的传送命令', /^\/tp -?\d+ 65 -?\d+$/.test(teleport) &&
    await page.evaluate(() => window.__mapClipboard) === teleport, teleport)
  await page.evaluate(() => { delete navigator.clipboard; delete window.__mapClipboard })
  await pinInput.fill('营地 <B>')
  await map.getByRole('button', { name: '添加标记' }).click()
  await pinMenu.waitFor()
  await preview.getByRole('button', { name: '关闭', exact: true }).click()
  await preview.waitFor({ state: 'detached' })
  await page.getByRole('button', { name: '世界预览' }).click()
  await map.locator('.leaflet-tile-loaded').first().waitFor()
  await pinMenu.click()
  await page.getByRole('button', { name: /营地 <B>/ }).click()
  check('世界预览：重开后定位本地标记并保留名称及高度', await pinInput.inputValue() === '营地 <B>' &&
    await mapCommand.innerText() === teleport && await map.locator('strong b').count() === 0)
  await pinInput.fill('新营地')
  await pinInput.press('Enter')
  await pinInput.waitFor({ state: 'detached' })
  const goToWaypoint = preview.getByRole('button', { name: '前往', exact: true })
  const waypoint = page.getByRole('button', { name: /矿道/ })
  await goToWaypoint.click()
  await waypoint.waitFor()
  await preview.getByRole('heading', { name: '高度切层' }).click()
  await waypoint.waitFor({ state: 'detached' })
  check('世界预览：点击菜单外只收起路径点列表', await goToWaypoint.isVisible())
  await goToWaypoint.click()
  await waypoint.click()
  check('世界预览：路径点保留原始高度并按纯文本显示名称',
    await map.locator('.leaflet-popup-content strong').innerText() === '矿道 <A>' && await mapCommand.innerText() === '/tp 400 32 -120')
  const waitForHeight = (y) => page.waitForRequest((req) =>
    req.url().includes('/world/tile/') && new URL(req.url()).searchParams.get('ymax') === y)
  await Promise.all([waitForHeight('-64'), slice.press('Home')])
  await Promise.all([waitForHeight('4294967295'), preview.getByRole('button', { name: '全高' }).click()])
  check('世界预览：切层后可一键回到全高', await slice.inputValue() === '319')
  await Promise.all([waitForHeight('-64'), slice.press('Home')])
  check('世界预览：切回同一高度后瓦片仍能绘制', await map.locator('.leaflet-tile-loaded').first().evaluate(
    (tile) => tile.getContext('2d').getImageData(0, 0, 1, 1).data[3] > 0,
  ))
  await preview.getByRole('button', { name: /主世界/ }).click()
  await page.getByRole('button', { name: /下界/ }).click()
  await map.locator('.leaflet-popup-content').waitFor({ state: 'detached' })
  check('世界预览：切维度重置全高和标记', await slice.inputValue() === '127' &&
    await preview.getByText('当前维度没有路径点').isVisible() && !await pinMenu.count() && !await preview.getByText('结构预测').count())
  const retryTiles = preview.getByRole('button', { name: '重新加载失败的地图区域' })
  await retryTiles.click()
  await retryTiles.waitFor({ state: 'detached' })
  await page.waitForFunction(() => document.querySelector('.world-map[aria-busy="false"] .leaflet-tile-loaded'))
  check('世界预览：只重试失败的请求，空结果仍命中缓存', netherRequests.length > 2 &&
    netherRequests.at(-1) === netherRequests[0] && new Set(netherRequests).size === netherRequests.length - 1 &&
    !(await retryTiles.count()))
  check('世界预览：空瓦片透明且不画棋盘格', await map.locator('.leaflet-tile').evaluateAll((tiles) =>
    tiles.length > 0 && tiles.every((tile) => tile.classList.contains('leaflet-tile-loaded') &&
      !tile.getContext('2d').getImageData(0, 0, 32, 32).data.some(Boolean))))
  await map.press('Enter')
  check('世界预览：未生成区域保留当前高度', await mapCommand.innerText() === '/tp 0 ~ 0')
  await preview.getByRole('button', { name: '玩家最后位置' }).click()
  check('世界预览：跨维度返回玩家位置', await slice.inputValue() === '319')
  await pinMenu.click()
  await page.getByRole('button', { name: /新营地/ }).click()
  check('世界预览：重命名后仍指向原位置', await pinInput.inputValue() === '新营地' && await mapCommand.innerText() === teleport)
  await map.getByRole('button', { name: '删除' }).click()
  const removedPin = await page.evaluate(() =>
    Object.keys(localStorage).filter((k) => k.startsWith('qomicex:world-pins:')).every((k) => localStorage.getItem(k) === '[]'))
  check('世界预览：删除最后一个本地标记', removedPin && !await pinMenu.count() && !(await preview.getByText('我的标记 · 1').count()))


  const structureMenu = preview.locator('section').filter({ has: page.getByRole('heading', { name: '结构预测' }) })
  const candidates = structureMenu.getByRole('button', { name: /查看 \d+ 个候选位置/ })
  const firstCandidate = page.getByRole('button', { name: /^X -?\d+ · Z -?\d+ · \d+ m/ }).first()
  await structureMenu.getByRole('button', { name: '已禁用' }).click()
  await page.getByRole('button', { name: '末地要塞', exact: true }).click()
  await candidates.waitFor()
  check('世界预览：预测 128 个要塞时不扫描存档', await candidates.innerText() === '查看 128 个候选位置' && structureChecks === 0)
  await candidates.click()
  const [targetX, targetZ] = (await firstCandidate.innerText()).match(/-?\d+/g).map(Number)
  await firstCandidate.click()
  await map.getByText('存档已确认 · 起始区块中心').waitFor()
  const confirmedTp = `/tp ${targetX + 16} 65 ${targetZ}`
  check('世界预览：只核对所选要塞并以实际起点传送', await mapCommand.innerText() === confirmedTp && structureChecks === 1)
  await pinInput.press('Escape')
  await firstCandidate.waitFor({ state: 'detached' })
  await candidates.click()
  await page.getByRole('button', { name: new RegExp(`^X ${targetX + 16} · Z ${targetZ} ·`) }).click()
  check('世界预览：列表同步起点且再次定位不扫描', await mapCommand.innerText() === confirmedTp && structureChecks === 1)
  async function switchStructure(from, to) {
    await structureMenu.getByRole('button', { name: from, exact: true }).click()
    await page.getByRole('button', { name: to, exact: true }).click()
  }
  const villageResponse = page.waitForResponse((response) =>
    response.request().method() === 'POST' && response.url().endsWith('/village'))
  const checksBeforeVillage = structureChecks
  await switchStructure('末地要塞', '村庄')
  await villageResponse
  await structureMenu.getByRole('button', { name: /查看 \d+ 个候选位置/ }).waitFor()
  const villageRequest = structureRequests.at(-1)
  const checksAfterVillage = structureChecks
  check('世界预览：村庄打开时批量核对多个候选',
    villageRequest?.kind === 'village' && villageRequest.points.length > 1 &&
    checksAfterVillage === checksBeforeVillage + 1)
  await candidates.click()
  await firstCandidate.click()
  await map.getByText('存档已确认 · 起始区块中心').waitFor()
  check('世界预览：批量确认优先于气候筛选，点击后不重复请求',
    !!await mapCommand.innerText() && structureChecks === checksAfterVillage)
  await switchStructure('村庄', '林地府邸')
  await structureMenu.getByText('查看 0 个候选位置').waitFor()
  check('世界预览：没有候选时结束加载', await candidates.isDisabled() && structureChecks === 3)
  await page.evaluate(() => {
    const original = window.fetch
    window.fetch = (url, init) => {
      if (!String(url).endsWith('/monument')) return original(url, init)
      window.fetch = original
      window.__mapCheck = init.signal
      return new Promise((_, reject) => init.signal.addEventListener('abort', () => reject(init.signal.reason)))
    }
  })
  await switchStructure('林地府邸', '海底神殿')
  await page.waitForFunction(() => !!window.__mapCheck)
  await switchStructure('海底神殿', '已禁用')
  await pinInput.waitFor({ state: 'detached' })
  check('世界预览：关闭预测图层中止待完成的核对', await page.evaluate(() => window.__mapCheck.aborted))
  const coords = preview.getByRole('textbox', { name: '坐标', exact: true })
  const jump = preview.getByRole('button', { name: '前往坐标' })
  const seedMap = preview.getByRole('button', { name: '种子地图' })
  const grid = preview.getByRole('switch', { name: '区块网格' })
  const slime = preview.getByRole('switch', { name: '史莱姆区块' })
  await coords.fill('30000000, 0')
  check('世界预览：越界坐标不能跳转', await jump.isDisabled())
  await grid.click()
  await slime.click()
  await coords.fill('-320，-304')
  await coords.press('Enter')
  await preview.getByText('区块 -20, -19 · 史莱姆区块').waitFor()
  check('世界预览：负坐标定位与史莱姆区块一致', await mapCommand.innerText() === '/tp -320 65 -304' &&
    await map.locator('.world-chunks canvas').count() > 0)
  await pinInput.press('Escape')
  await slime.click()
  await grid.click()
  await Promise.all([waitForHeight('-64'), slice.press('Home')])
  await seedMap.click()
  const plains = preview.getByRole('button', { name: /平原.*100%/ })
  await plains.waitFor()
  check('世界预览：种子图采用独立高度并按调色板绘制', await slice.inputValue() === '64' &&
    await seedMap.getAttribute('aria-pressed') === 'true' && await map.locator('.leaflet-tile-loaded').first().evaluate(
      (tile) => tile.getContext('2d').getImageData(0, 0, 1, 1).data.join() === '141,179,96,255'))
  await plains.click()
  await map.getByText('种子预测 · 平原').waitFor()
  await pinInput.press('Escape')
  await slice.press('Home')
  await preview.getByRole('button', { name: /森林.*100%/ }).waitFor()
  check('世界预览：取样高度更新时替换图例', !await plains.count() && biomeRequests.at(-1).searchParams.get('height') === '-64')
  const zoomOut = preview.getByRole('button', { name: '缩小', exact: true })
  await zoomOut.click()
  await preview.getByText('1×', { exact: true }).waitFor()
  await zoomOut.click()
  await preview.getByText('1:2', { exact: true }).waitFor()
  await Promise.all([waitForHeight('-64'), seedMap.click()])
  check('世界预览：种子概览可缩至负级别，回实景恢复范围和高度', biomeRequests.some((url) => url.pathname.split('/').at(-3) === '-1') &&
    await zoomOut.isDisabled() && await slice.inputValue() === '-64')
  await seedMap.click()
  await preview.getByRole('button', { name: /主世界/ }).click()
  await page.getByRole('button', { name: /下界/ }).click()
  check('世界预览：不支持预测的维度回到实景', await seedMap.isDisabled() && !await slime.count() &&
    !await preview.getByText('视野内的生物群系').count() && await slice.inputValue() === '127')
  await preview.getByRole('button', { name: '玩家最后位置' }).click()
  await page.setViewportSize({ width: 390, height: 560 })
  await preview.getByRole('button', { name: '展开侧边栏' }).waitFor()
  check('世界预览：窄屏不挤压地图、不横向溢出', await map.evaluate((el) => el.clientWidth > 300) &&
    await preview.evaluate((el) => el.scrollWidth <= el.clientWidth))
  await map.click({ position: { x: 96, y: 130 } })
  await mapCommand.waitFor()
  check('世界预览：窄屏侧栏收起时仍可选点', await pinInput.isVisible() && !await slice.isVisible())
  await pinInput.press('Escape')
  await pinInput.waitFor({ state: 'detached' })
  await page.keyboard.press('Escape')
  await preview.waitFor({ state: 'detached' })
  await page.setViewportSize(originalViewport)


  check(
    '无页面级 JS 异常',
    errors.length === 0,
    errors.slice(0, 3).join(' | '),
  )

  // 周年场景使用独立 context：前面的页面按真实日期运行，活动期内会播完片头并写入播放标记，
  // 共享 localStorage 会让这里的首次播放等不到片头
  const anniversary = await browser.newContext({ viewport: { width: 1440, height: 900 } })
  const event = await anniversary.newPage()
  await event.addInitScript(TAURI_MOCK)
  await routeApiToStub(event)
  await mockJava(event)
  await event.clock.install({ time: new Date(2026, 11, 28, 12) })
  await event.goto(`${VITE_URL}/`)
  await event.waitForSelector('.first-intro', { timeout: 90000 })
  const skip = event.locator('.first-intro > button')
  check('周年活动：右上角无框跳过按钮', await skip.evaluate(el => el.getBoundingClientRect().top < 60 && getComputedStyle(el).borderTopWidth === '0px'))
  await skip.click()
  await event.locator('a[href="/anniversary"]').first().click()
  await event.waitForURL('**/anniversary')
  await event.waitForSelector('main .anniversary-heading')
  check('周年活动：跳过片头、打开活动页', (await event.locator('main').innerText()).includes('623362446'))
  await event.locator('.winter-replay').click()
  await event.waitForSelector('.first-intro[open]')
  await event.waitForFunction(() => document.querySelector('.anniversary-signature')?.style.opacity === '1', null, { timeout: 60000 })
  check('周年活动：重播到品牌片尾', await event.locator('.anniversary-signature img').evaluate(img => img.naturalWidth > 0 && getComputedStyle(img.parentElement).color === getComputedStyle(document.querySelector('main')).color))
  await event.keyboard.press('Escape')
  await event.waitForSelector('.first-intro', { state: 'detached' })

  // 连点侧边栏 Logo：第 6 次不放烟花，第 7 次才放。逐次读取烟花计数并严格比较，
  // 不用等待条件成立的方式——阈值提前时该条件也会在某一刻成立
  const bursts = () => event.evaluate(async () => (await import('/src/stores/anniversary.ts')).useAnniversary.getState().burst)
  // 定位不依赖界面语言：Logo 图片的 alt 在所有语言下相同
  const logo = event.locator('nav button:has(img[alt="Qomicex"])')
  const before = await bursts()
  const seen = []
  for (let i = 1; i <= 7; i++) {
    await logo.click()
    seen.push((await bursts()) - before)
  }
  check('周年活动：Logo 连点第 7 次才放烟花', JSON.stringify(seen) === JSON.stringify([0, 0, 0, 0, 0, 0, 1]), JSON.stringify(seen))

  // 设置里关闭周年效果：飘雪的 Canvas 与主题光晕都不再挂载。周年开关位于「外观」分类，
  // 设置页只渲染当前分类，需经 ?tab=appearance 进入
  const themeSwitch = () => event.locator('[role="switch"][aria-label]')
  await event.goto(`${VITE_URL}/settings?tab=appearance`)
  await themeSwitch().waitFor()
  await themeSwitch().click()
  await event.locator('canvas.z-40').waitFor({ state: 'detached' })
  await event.locator('.first-sky').waitFor({ state: 'detached' })
  check('周年活动：关闭效果后不再挂载飘雪与光晕', (await event.locator('.first-sky').count()) === 0)

  // 关闭状态下清除播放标记后重新加载：片头不应自动挂载
  await event.evaluate(() => localStorage.removeItem('qmx-1st-film'))
  await event.reload()
  await themeSwitch().waitFor()
  await event.waitForTimeout(800)
  check('周年活动：关闭效果后不自动播放片头', (await event.locator('.first-intro').count()) === 0)
  await event.evaluate(() => localStorage.setItem('qmx-1st-film', '1'))

  // 主页收起横幅：入口收成一行链接后仍可进入活动页
  await event.goto(`${VITE_URL}/`)
  await event.locator('.first-card > button').click()
  await event.locator('.first-card').waitFor({ state: 'detached' })
  await event.locator('a[href="/anniversary"]').first().click()
  await event.waitForURL('**/anniversary')
  // URL 变化早于页面渲染，需等元素出现后再判断可见
  await event.waitForSelector('main .anniversary-heading')
  check('周年活动：收起横幅后入口可用', await event.locator('main .anniversary-heading').isVisible())

  // 重新开启效果，再验证减少动态效果
  await event.goto(`${VITE_URL}/settings?tab=appearance`)
  await themeSwitch().click()
  await event.locator('.first-sky').waitFor()
  await event.goto(`${VITE_URL}/anniversary`)
  await event.waitForSelector('main .anniversary-heading')
  await event.emulateMedia({ reducedMotion: 'reduce' })
  await event.waitForSelector('canvas.z-40', { state: 'detached' })
  check('周年活动：减少动态效果时可读统计', (await event.locator('main').innerText()).includes('7,014'))
  for (const [day, phase] of [[1, 'today'], [2, 'after'], [8, null]]) {
    await event.clock.setSystemTime(new Date(2027, 0, day))
    await event.evaluate(() => window.dispatchEvent(new Event('focus')))
    await event.waitForFunction(async expected => (await import('/src/stores/anniversary.ts')).useAnniversary.getState().phase === expected, phase)
    await event.locator('.first-sky').waitFor({ state: phase ? 'visible' : 'detached' })
    check(`周年活动：1 月 ${day} 日`, await event.locator('.first-sky').count() === Number(!!phase))
  }
  await anniversary.close()
  await browser.close()
} finally {
  group.killAll()
}

console.log(failed === 0 ? 'verify-anim: all checks passed' : `verify-anim: ${failed} check(s) failed`)
process.exit(failed === 0 ? 0 : 1)
