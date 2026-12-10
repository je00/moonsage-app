// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。对着 z8-mac 里跑着的测试包（特性 moonsage-e2e）切页、截图，看实物（Z8c 方案第一节 7）。
// WebDriver 口只听虚拟机里的 127.0.0.1，先用 Lima 的 SSH 转到 mini，例：
//   ssh -F ~/.lima/z8-mac/ssh.config -f -N -L 127.0.0.1:14445:127.0.0.1:4445 lima-z8-mac
// 用法：node scripts/moonsage-e2e/shot.mjs <本机端口> <输出目录> [路由[@light|@dark] ...]
// 路由默认只截首页 /。截的是 App 自己的网页视图（WKWebView 快照），不用屏幕录制权限。
import fs from 'node:fs'
import path from 'node:path'

import { remote } from 'webdriverio'

const [port, outDir, ...routes] = process.argv.slice(2)
if (!port || !outDir) {
  console.error(
    '用法：node scripts/moonsage-e2e/shot.mjs <本机端口> <输出目录> [路由[@light|@dark] ...]',
  )
  process.exit(2)
}
fs.mkdirSync(outDir, { recursive: true })

const browser = await remote({
  hostname: '127.0.0.1',
  port: Number(port),
  capabilities: {},
  logLevel: 'warn',
})

// 切页：点侧栏那一项（和人点一样，侧栏高亮也跟着变）；侧栏里没有的路由退回改地址
const NAV = {
  '/': '首页',
  '/intranet': '内网',
  '/proxies': '代理',
  '/profile': '订阅',
  '/settings': '设置',
}
async function go(route) {
  const label = NAV[route]
  if (label) {
    for (const it of await browser.$$('.MuiListItemButton-root')) {
      if ((await it.getText()).replace(/\s/g, '') === label) {
        await it.click()
        return
      }
    }
  }
  await browser.execute((r) => {
    window.history.pushState({}, '', r)
    window.dispatchEvent(new PopStateEvent('popstate'))
  }, route)
}

// 虚拟机的显示没出画面时，页面是 hidden、一帧不画，CSS 过渡停在起点（11-17 在 z8-mac 里：侧栏高亮、开关、Chip
// 留着旧样子，文字照常变）。截图前把过渡、动画关掉，样式直接落到终态；只影响这次测试会话，不改 App。
async function noTransitions() {
  await browser.execute(() => {
    if (document.getElementById('moonsage-e2e-no-transitions')) return
    const st = document.createElement('style')
    st.id = 'moonsage-e2e-no-transitions'
    st.textContent =
      '*,*::before,*::after{transition:none!important;animation:none!important}'
    document.head.appendChild(st)
  })
}

async function theme(mode) {
  // 上游的设置项 theme_mode：light、dark、system
  await browser.execute(
    (m) =>
      window.__TAURI_INTERNALS__.invoke('patch_verge_config', {
        payload: { theme_mode: m },
      }),
    mode,
  )
}

try {
  // MOONSAGE_LANG=zh：先把界面语言设成中文（虚拟机的系统语言是英文）
  if (process.env.MOONSAGE_LANG) {
    await browser.execute(
      (lang) =>
        window.__TAURI_INTERNALS__.invoke('patch_verge_config', {
          payload: { language: lang },
        }),
      process.env.MOONSAGE_LANG,
    )
    await browser.pause(1500)
  }
  await noTransitions()
  for (const spec of routes.length ? routes : ['/']) {
    const [route, mode] = spec.split('@')
    if (mode) await theme(mode)
    await go(route)
    await browser.pause(1500)
    const tag = process.env.MOONSAGE_SHOT_TAG
      ? `-${process.env.MOONSAGE_SHOT_TAG}`
      : ''
    const name = `${route.replace(/\//g, '_') || '_'}${tag}${mode ? '-' + mode : ''}.png`
    await browser.saveScreenshot(path.join(outDir, name))
    console.log(path.join(outDir, name))
  }
} finally {
  await browser.deleteSession().catch(() => {})
}
