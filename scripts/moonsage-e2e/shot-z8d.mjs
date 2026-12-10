// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Z8d 看实物要的那几张（Z8d 方案 验收题 B18–B22、B24）：除了切页，还要点开
// 切换确认框、虚拟网卡对话框、首页设置弹窗、滚到 DNS 覆写那一行。shot.mjs 只会切页，这几步写在这里。
// 先把 WebDriver 口转到 mini（同 shot.mjs），再：
//   MOONSAGE_LANG=zh node scripts/moonsage-e2e/shot-z8d.mjs <本机端口> <输出目录> <标签> [light|dark ...]
// 标签进文件名，例 auto、manual、ask。截的是 App 自己的网页视图（WKWebView 快照）。
import fs from 'node:fs'
import path from 'node:path'

import { remote } from 'webdriverio'

const [port, outDir, tag, ...modes] = process.argv.slice(2)
if (!port || !outDir || !tag) {
  console.error(
    '用法：node scripts/moonsage-e2e/shot-z8d.mjs <本机端口> <输出目录> <标签> [light|dark ...]',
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

const invoke = (cmd, args) =>
  browser.execute(
    (c, a) => window.__TAURI_INTERNALS__.invoke(c, a),
    cmd,
    args ?? {},
  )

// 同 shot.mjs：虚拟机的页面是 hidden、一帧不画，过渡停在起点；截图前关掉过渡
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

const NAV = {
  '/': '首页',
  '/intranet': '内网',
  '/profile': '订阅',
  '/settings': '设置',
}
async function go(route) {
  for (const it of await browser.$$('.MuiListItemButton-root')) {
    if ((await it.getText()).replace(/\s/g, '') === NAV[route]) {
      await it.click()
      await browser.pause(1500)
      return
    }
  }
  throw new Error(`侧栏里找不到 ${route}`)
}

// 设置块的数据靠 2 秒一次的刷新，虚拟机里页面 hidden、定时器被节流，切页后先显示缓存里的旧值：
// 等页面上「自动配置」开关和后端一致再截（最多 10 秒），不然换了模式截出来还是上一种
async function waitFresh() {
  const want = (await invoke('moonsage_config_view')).auto_config
  for (let i = 0; i < 20; i++) {
    const got = await browser.execute(
      () => document.querySelector('input[type=checkbox]')?.checked ?? null,
    )
    if (got === want) return
    await browser.pause(500)
  }
  throw new Error(`页面上自动配置开关 10 秒还没跟上后端（${want}）`)
}

// 在页面里点一个元素：找含这段字的最小元素，往上找它所在的一行，再在这一行里点 selector 选中的那个
async function clickNear(text, selector) {
  const ok = await browser.execute(
    (t, sel) => {
      const all = [...document.querySelectorAll('body *')].filter(
        (e) => e.children.length === 0 && e.textContent.trim() === t,
      )
      for (const el of all) {
        let row = el
        for (let i = 0; i < 6 && row; i++, row = row.parentElement) {
          const hit = row.querySelector(sel)
          if (hit) {
            hit.scrollIntoView({ block: 'center' })
            hit.click()
            return true
          }
        }
      }
      return false
    },
    text,
    selector,
  )
  if (!ok) throw new Error(`点不到「${text}」旁边的 ${selector}`)
  await browser.pause(1200)
}

async function scrollTo(text) {
  await browser.execute((t) => {
    const el = [...document.querySelectorAll('body *')].find(
      (e) => e.children.length === 0 && e.textContent.trim() === t,
    )
    el?.scrollIntoView({ block: 'center' })
  }, text)
  await browser.pause(800)
}

async function shot(name, mode) {
  const file = path.join(outDir, `${name}-${tag}-${mode}.png`)
  await browser.saveScreenshot(file)
  console.log(file)
}

async function closeDialog() {
  await browser.keys('Escape')
  await browser.pause(800)
}

try {
  if (process.env.MOONSAGE_LANG) {
    await invoke('patch_verge_config', {
      payload: { language: process.env.MOONSAGE_LANG },
    })
    await browser.pause(1500)
  }
  await noTransitions()
  for (const mode of modes.length ? modes : ['light']) {
    await invoke('patch_verge_config', { payload: { theme_mode: mode } })
    await browser.pause(800)
    // B18：设置页最上面的 MoonSage 块
    await go('/settings')
    await waitFresh()
    await browser.execute(() => window.scrollTo(0, 0))
    await shot('settings-moonsage', mode)
    // B20：切换确认框（点开、截、取消，不真切）
    await clickNear('自动配置', 'input[type=checkbox]')
    await shot('confirm', mode)
    await closeDialog()
    // B19：虚拟网卡对话框（设置页「系统设置」里那一行的齿轮）
    // 那一行里第一个 button 就是齿轮（图标上没有 data-testid，正式构建里去掉了）
    await clickNear('虚拟网卡模式', 'button')
    await shot('tun-dialog', mode)
    await closeDialog()
    // B19：DNS 覆写那一行
    await scrollTo('DNS 覆写')
    await shot('settings-dns', mode)
    // B19：订阅页（横幅、灰的入口、卡片、保底卡）
    await go('/profile')
    await shot('profile', mode)
    await browser.execute(() =>
      document
        .querySelectorAll('*')
        .forEach((e) => e.scrollHeight > e.clientHeight && (e.scrollTop = 1e6)),
    )
    await browser.pause(600)
    await shot('profile-bottom', mode)
    // B19：首页网络设置卡，点到「虚拟网卡模式」页签，看开关上的锁
    await go('/')
    await browser.execute(() => {
      const el = [...document.querySelectorAll('button')].find((b) =>
        b.textContent.includes('虚拟网卡模式'),
      )
      el?.click()
    })
    await browser.pause(1000)
    await shot('home', mode)
    // B21：首页设置弹窗里的「内网」开关
    // 标题栏右边最后一个按钮是首页设置
    await browser.execute(() =>
      [...document.querySelectorAll('header button')].at(-1)?.click(),
    )
    await browser.pause(1200)
    await shot('home-settings', mode)
    await closeDialog()
    // B22：线路卡
    await go('/intranet')
    await shot('intranet', mode)
  }
} finally {
  await browser.deleteSession().catch(() => {})
}
