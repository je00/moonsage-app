// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Z8e 看实物：首次运行向导各状态的截图（Z8e 方案 验收题 B22）。
// 状态由外面定（假控制口的模式文件、停掉假控制口、真 moonsaged），这里只进向导、等页面上出现 <要等的字>、截图。
// 先把 WebDriver 口转到 mini（同 shot.mjs），再：
//   MOONSAGE_LANG=zh node scripts/moonsage-e2e/shot-z8e.mjs <本机端口> <输出目录> <标签> <要等的字> [import] [light|dark ...]
// 例：… 14445 /tmp/z8e waiting 复制登记码 light dark；带 import 时再点开「导入文件」对话框截一张。
// 另外把二维码组件的内容（data-qr）写进 <输出目录>/qr-<标签>.txt，实测拿它核登记码（截图本身用 qrdecode.swift 解）。
import fs from 'node:fs'
import path from 'node:path'

import { remote } from 'webdriverio'

const [port, outDir, tag, waitText, ...rest] = process.argv.slice(2)
if (!port || !outDir || !tag || !waitText) {
  console.error(
    '用法：node scripts/moonsage-e2e/shot-z8e.mjs <本机端口> <输出目录> <标签> <要等的字> [import] [light|dark ...]',
  )
  process.exit(2)
}
const withImport = rest.includes('import')
const modes = rest.filter((m) => m === 'light' || m === 'dark')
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

// 向导不在侧栏：照 React Router 的做法改地址、发 popstate
async function openWizard() {
  await browser.execute(() => {
    window.history.pushState({}, '', '/enroll')
    window.dispatchEvent(new PopStateEvent('popstate'))
  })
  await browser.pause(1500)
}

// 虚拟机里页面 hidden、定时器被节流：等页面上出现要等的字（最多 20 秒）
async function waitFor(text) {
  for (let i = 0; i < 40; i++) {
    const has = await browser.execute(
      (t) => document.body.innerText.includes(t),
      text,
    )
    if (has) return
    await browser.pause(500)
  }
  throw new Error(`20 秒没等到页面上出现「${text}」`)
}

async function shot(name, mode) {
  const file = path.join(outDir, `${name}-${tag}-${mode}.png`)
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
    await openWizard()
    await waitFor(waitText)
    await shot('enroll', mode)
    const qr = await browser.execute(
      () =>
        document
          .querySelector('[data-testid=enroll-qr]')
          ?.getAttribute('data-qr') ?? '',
    )
    fs.writeFileSync(path.join(outDir, `qr-${tag}.txt`), `${qr}\n`)
    if (withImport) {
      await browser.execute(() => {
        const a = [...document.querySelectorAll('button')].find((b) =>
          b.textContent.includes('导入文件'),
        )
        a?.click()
      })
      await browser.pause(1200)
      await shot('import', mode)
      await browser.keys('Escape')
      await browser.pause(800)
    }
  }
} finally {
  await browser.deleteSession().catch(() => {})
}
