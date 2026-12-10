// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Z8h 看实物：断网保护在首页页签、设置那一行、⚙ 对话框、向导第三步的样子（Z8h 方案第三节）。
// 数据由外面定（z8-mac 里的真 moonsaged，或假控制口的模式文件；点开关、临时直连、加删例外时测试包经 sudo -n 跑 moonsage killswitch），
// 这里只进页面、照选项点、等字、截图。先把 WebDriver 口转到 mini（同 shot.mjs），再：
//   MOONSAGE_LANG=zh node scripts/moonsage-e2e/shot-z8h.mjs <本机端口> <输出目录> <标签> <home|settings|dialog|wizard> [选项 …] [light|dark …]
// 选项：wait=<字>（等页面上出现）、toggle（点断网保护开关）、force（没装系统服务时的确认框里点「仍然打开」）、
//       pause（点「临时直连 5 分钟」）、resume（点「现在恢复」）、
//       add=<域名>:<端口>（对话框里加一条 TCP 例外）、del=<域名>（对话框里删这条手写例外）、bottom（对话框滚到底）、
//       text（断网保护那一块的字写进 <输出目录>/text-<标签>.txt）
import fs from 'node:fs'
import path from 'node:path'

import { remote } from 'webdriverio'

const [port, outDir, tag, where, ...rest] = process.argv.slice(2)
const PLACES = ['home', 'settings', 'dialog', 'wizard']
if (!port || !outDir || !tag || !PLACES.includes(where)) {
  console.error(
    '用法：node scripts/moonsage-e2e/shot-z8h.mjs <本机端口> <输出目录> <标签> <home|settings|dialog|wizard> [选项 …] [light|dark …]',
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

async function click(sel) {
  const ok = await browser.execute((s) => {
    const el = document.querySelector(s)
    el?.scrollIntoView({ block: 'center' })
    el?.click()
    return !!el
  }, sel)
  if (!ok) throw new Error(`页面上没有 ${sel}`)
  await browser.pause(600)
}

// 首页「网络设置」卡的页签按钮没有标记：按字找（第三个页签）
async function clickTab(label) {
  const ok = await browser.execute((l) => {
    const el = [...document.querySelectorAll('.MuiPaper-root')].find(
      (p) => p.innerText.trim() === l,
    )
    el?.click()
    return !!el
  }, label)
  if (!ok) throw new Error(`首页没有「${label}」页签`)
  await browser.pause(600)
}

async function scrollTo(sel) {
  await browser.execute((s) => {
    document.querySelector(s)?.scrollIntoView({ block: 'center' })
  }, sel)
  await browser.pause(400)
}

// 断网保护那一块的字（对话框开着取对话框，不然取页签、设置那一行、向导）
async function text() {
  return browser.execute(() => {
    const el =
      document.querySelector('[data-testid=ks-dialog] .MuiDialog-paper') ??
      document.querySelector('[data-testid=ks-tab]') ??
      document.querySelector('[data-testid=ks-switch]')
    return el ? el.innerText : ''
  })
}

async function shot(mode) {
  const file = path.join(outDir, `ks-${tag}-${where}-${mode}.png`)
  await browser.saveScreenshot(file)
  console.log(file)
}

try {
  const zh = (process.env.MOONSAGE_LANG ?? 'zh') === 'zh'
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
    // 先到别的页再回来：现状从后台缓存重新取（虚拟机里切页后先显示旧值）
    await go('/intranet')
    if (where === 'home') {
      await go('/')
      await clickTab(zh ? '断网保护' : 'Kill switch')
      await scrollTo('[data-testid=ks-tab]')
    } else if (where === 'settings' || where === 'dialog') {
      await go('/settings')
      await scrollTo('[data-testid=ks-switch]')
      if (where === 'dialog') await click('[data-testid=ks-switch] button')
    } else {
      await go('/enroll')
      await waitFor(zh ? '下一步' : 'Next')
      await browser.execute(
        (l) => {
          ;[...document.querySelectorAll('button')]
            .find((b) => b.innerText.trim() === l)
            ?.click()
        },
        zh ? '下一步' : 'Next',
      )
      await browser.pause(800)
    }
    for (const o of opts) {
      if (o.startsWith('wait=')) await waitFor(o.slice(5))
      else if (o === 'toggle')
        await click('[data-testid=ks-switch] input[type=checkbox]')
      else if (o === 'force') await click('[data-testid=ks-confirm-force]')
      else if (o === 'pause') await click('[data-testid=ks-pause]')
      else if (o === 'resume') await click('[data-testid=ks-resume]')
      else if (o === 'bottom') {
        await browser.execute(() => {
          const c = document.querySelector(
            '[data-testid=ks-dialog] .MuiDialogContent-root',
          )
          if (c) c.scrollTop = c.scrollHeight
        })
        await browser.pause(400)
      } else if (o.startsWith('add=')) {
        const [d, p] = o.slice(4).split(':')
        await browser.$('[data-testid=ks-add-domain]').setValue(d)
        await browser.$('[data-testid=ks-add-port]').setValue(p)
        await click('[data-testid=ks-add-submit]')
      } else if (o.startsWith('del=')) {
        const d = o.slice(4)
        const ok = await browser.execute((x) => {
          // 自动例外和手写例外可以是同一个域名：找第一列对得上、带删除按钮（手写的）那一行
          const row = [
            ...document.querySelectorAll('[data-testid=ks-exceptions] tr'),
          ].find(
            (tr) =>
              tr.querySelector('td')?.innerText.trim() === x &&
              tr.querySelector('button'),
          )
          const b = row?.querySelector('button')
          b?.click()
          return !!b
        }, d)
        if (!ok) throw new Error(`例外表里没有能删的 ${d}`)
        await browser.pause(600)
      } else if (o === 'text') {
        fs.writeFileSync(
          path.join(outDir, `text-${tag}.txt`),
          `${await text()}\n`,
        )
      } else throw new Error(`不认识的选项 ${o}`)
    }
    await browser.pause(800)
    await shot(mode)
  }
} finally {
  await browser.deleteSession().catch(() => {})
}
