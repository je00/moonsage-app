// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Z8f 看实物：「内网」页「设备」页签的截图和列表各行的字（Z8f 方案第二节）。
// 数据由外面定（假控制口的模式文件，或 z8-mac 里的真 moonsaged 加 z8-vps 的假设备视图），这里只进页签、照选项点、等字、截图。
// 先把 WebDriver 口转到 mini（同 shot.mjs），再：
//   MOONSAGE_LANG=zh node scripts/moonsage-e2e/shot-z8f.mjs <本机端口> <输出目录> <标签> [选项 …] [light|dark …]
// 选项：list、graph（切图 / 列表）、inbound（看「可访问我」）、more（点图上的「+N 台」）、select=<名>（图上点卡片、列表里点行）、retest（点「重测」）、
//       retest-one（点「重测这台」）、settle（等这一轮重测回来：按钮不再是「正在测…」）、wait=<字>（截图前等页面上出现）、
//       rows（列表各行的字写进 <输出目录>/rows-<标签>.json）
import fs from 'node:fs'
import path from 'node:path'

import { remote } from 'webdriverio'

const [port, outDir, tag, ...rest] = process.argv.slice(2)
if (!port || !outDir || !tag) {
  console.error(
    '用法：node scripts/moonsage-e2e/shot-z8f.mjs <本机端口> <输出目录> <标签> [选项 …] [light|dark …]',
  )
  process.exit(2)
}
const modes = rest.filter((m) => m === 'light' || m === 'dark')
const opts = rest.filter((m) => m !== 'light' && m !== 'dark')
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

async function go(route) {
  await browser.execute((r) => {
    window.history.pushState({}, '', r)
    window.dispatchEvent(new PopStateEvent('popstate'))
  }, route)
  await browser.pause(1000)
}

// 虚拟机里页面 hidden、定时器被节流：等页面上出现要等的字（最多 30 秒）
async function waitFor(text) {
  for (let i = 0; i < 60; i++) {
    const has = await browser.execute(
      (t) => document.body.innerText.includes(t),
      text,
    )
    if (has) return
    await browser.pause(500)
  }
  throw new Error(`30 秒没等到页面上出现「${text}」`)
}

// 点了重测以后：等按钮从「正在测…」变回来（这一轮回话到了），最多 20 秒
async function settle() {
  await browser.pause(500)
  for (let i = 0; i < 40; i++) {
    const busy = await browser.execute(() => {
      const b = [
        document.querySelector('[data-testid=devices-retest]'),
        document.querySelector('[data-testid=device-retest]'),
      ].filter(Boolean)
      return b.some((x) => /正在测|Testing/.test(x.textContent))
    })
    if (!busy) return
    await browser.pause(500)
  }
  throw new Error('20 秒没等到这一轮重测回来')
}

async function click(sel) {
  const ok = await browser.execute((s) => {
    const el = document.querySelector(s)
    el?.click()
    return !!el
  }, sel)
  if (!ok) throw new Error(`页面上没有 ${sel}`)
  await browser.pause(600)
}

// 列表各行：设备、在线、端口、正在连、授权（和 sudo moonsage devices 那张表对照）
async function rows() {
  return browser.execute(() =>
    [...document.querySelectorAll('[data-testid^=device-row-]')].map((tr) => {
      const td = [...tr.querySelectorAll('td')].map((x) => x.innerText.trim())
      return {
        name: tr.getAttribute('data-testid').slice('device-row-'.length),
        cells: td,
      }
    }),
  )
}

async function shot(mode) {
  const file = path.join(outDir, `devices-${tag}-${mode}.png`)
  await browser.saveScreenshot(file)
  console.log(file)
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
    // 先到别的页再回来：页签的状态（选中、图 / 列表、筛选）从头来，取设备也从「打开页签」那一问开始
    await go('/')
    await go('/intranet')
    await click('[data-testid=intranet-tab-devices]')
    for (const o of opts) {
      if (o === 'list') await click('[data-testid=devices-mode-list]')
      else if (o === 'graph') await click('[data-testid=devices-mode-graph]')
      else if (o === 'inbound')
        await click('[data-testid=devices-side-inbound]')
      else if (o === 'retest') await click('[data-testid=devices-retest]')
      else if (o === 'retest-one') await click('[data-testid=device-retest]')
      else if (o === 'more') await click('[data-testid=devices-graph-more]')
      else if (o === 'settle') await settle()
      else if (o.startsWith('wait=')) await waitFor(o.slice(5))
      else if (o.startsWith('select=')) {
        const n = o.slice(7)
        await waitFor(n)
        const sel = await browser.execute(
          (x) =>
            document.querySelector(`[data-testid="device-card-${x}"]`)
              ? `[data-testid="device-card-${x}"]`
              : `[data-testid="device-row-${x}"]`,
          n,
        )
        await click(sel)
      } else if (o === 'rows') {
        fs.writeFileSync(
          path.join(outDir, `rows-${tag}.json`),
          `${JSON.stringify(await rows(), null, 2)}\n`,
        )
      } else throw new Error(`不认识的选项 ${o}`)
    }
    await browser.pause(800)
    await shot(mode)
  }
} finally {
  await browser.deleteSession().catch(() => {})
}
