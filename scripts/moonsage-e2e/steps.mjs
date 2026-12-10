// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Z8g 打 MacBook 测试包那一段：对着 z8-mac 里跑着的 e2e 构建（特性 moonsage-e2e）按步走一条路，
// 像人那样按字点按钮、填框、等字、截图（安装、登记、导入、断网保护、升级、卸载服务都走它）。
// 先把 WebDriver 口转到 mini（同 shot.mjs），再：
//   node scripts/moonsage-e2e/steps.mjs <本机端口> <输出目录> <步> [<步> …]
// 步（按顺序做，哪一步做不成就停、退出码 1）：
//   go:<路由>               切页（先切到别的页再回来，现状重新取）
//   wait:<字>               等页面上出现这几个字（最多 60 秒；虚拟机里页面 hidden、定时器被节流）
//   gone:<字>               等页面上这几个字没了（最多 60 秒）
//   click:<字>              点字样正好是它的按钮（button、role=button、页签、菜单项、单选、勾选框的 label），找不到就停
//   sel:<CSS>               点这个元素
//   row:<字>                点第一行字是它的那一整行（设置页的行）
//   fill:<CSS>=<值>         往输入框里填（按最后一个 = 切，CSS 里可以带 =）
//   field:<标签>=<值>       往标签字是它的输入框里填（先清空）
//   check:<CSS>             打印这个勾选框勾没勾（不改）
//   theme:<light|dark>      换外观
//   lang:<zh|en>            换界面语言
//   shot:<名>               截图 <输出目录>/<名>.png（App 自己的网页视图，不要屏幕录制权限）
//   text:<名>               页面上的字写进 <输出目录>/<名>.txt
//   qr:<名>                 登记二维码的内容（data-qr）写进 <输出目录>/<名>.txt
//   pause:<毫秒>
//   invoke:<命令>[:<JSON>]  在页面里调一个 Tauri 命令，打出回话
import fs from 'node:fs'
import path from 'node:path'

import { remote } from 'webdriverio'

const [port, outDir, ...steps] = process.argv.slice(2)
if (!port || !outDir || steps.length === 0) {
  console.error(
    '用法：node scripts/moonsage-e2e/steps.mjs <本机端口> <输出目录> <步> [<步> …]',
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
  for (const r of [route === '/intranet' ? '/' : '/intranet', route]) {
    await browser.execute((x) => {
      window.history.pushState({}, '', x)
      window.dispatchEvent(new PopStateEvent('popstate'))
    }, r)
    await browser.pause(1000)
  }
}

async function waitText(t, present) {
  for (let i = 0; i < 120; i++) {
    // 按钮字样有 CSS 转大写：比的时候不分大小写
    const has = await browser.execute(
      (x) => document.body.innerText.toUpperCase().includes(x.toUpperCase()),
      t,
    )
    if (has === present) return
    await browser.pause(500)
  }
  throw new Error(`60 秒没等到页面上${present ? '出现' : '没了'}「${t}」`)
}

// 按字找能点的：先找按钮这类，再找页签（首页卡的页签是 Paper）、label
async function clickText(t) {
  const ok = await browser.execute((x) => {
    const visible = (el) => el.getClientRects().length > 0
    const pick = (sel) =>
      [...document.querySelectorAll(sel)].find(
        (el) =>
          visible(el) &&
          (el.textContent.trim() === x ||
            el.innerText.trim().toUpperCase() === x.toUpperCase()),
      )
    const el =
      pick('[role=dialog] button, [role=dialog] [role=button]') ??
      pick('button, [role=button], [role=tab], [role=menuitem], a') ??
      pick('label') ??
      pick('.MuiPaper-root')
    el?.scrollIntoView({ block: 'center' })
    el?.click()
    return !!el
  }, t)
  if (!ok) throw new Error(`页面上没有能点的「${t}」`)
  await browser.pause(800)
}

async function clickSel(sel) {
  const ok = await browser.execute((s) => {
    const el = document.querySelector(s)
    el?.scrollIntoView({ block: 'center' })
    el?.click()
    return !!el
  }, sel)
  if (!ok) throw new Error(`页面上没有 ${sel}`)
  await browser.pause(800)
}

try {
  await noTransitions()
  for (const step of steps) {
    const i = step.indexOf(':')
    const op = i < 0 ? step : step.slice(0, i)
    const arg = i < 0 ? '' : step.slice(i + 1)
    console.log(`> ${step}`)
    if (op === 'go') await go(arg)
    else if (op === 'wait') await waitText(arg, true)
    else if (op === 'gone') await waitText(arg, false)
    else if (op === 'click') await clickText(arg)
    else if (op === 'sel') await clickSel(arg)
    else if (op === 'row') {
      // 设置页那种一整行（第一行是标题、下面一行说明）：按第一行字点那一行；外层 li 不接点击，取最里面那个
      const ok = await browser.execute((x) => {
        const el = [
          ...document.querySelectorAll('[role=button], li, .MuiListItem-root'),
        ]
          .filter(
            (e) =>
              e.getClientRects().length > 0 &&
              e.innerText.trim().split('\n')[0].trim() === x,
          )
          .at(-1)
        el?.scrollIntoView({ block: 'center' })
        el?.click()
        return !!el
      }, arg)
      if (!ok) throw new Error(`页面上没有第一行是「${arg}」的一行`)
      await browser.pause(800)
    } else if (op === 'fill') {
      const j = arg.lastIndexOf('=')
      await browser.$(arg.slice(0, j)).setValue(arg.slice(j + 1))
      await browser.pause(300)
    } else if (op === 'field') {
      // 按输入框的标签字找（MUI 的 label 带 for 指着 input 的 id）
      const j = arg.indexOf('=')
      const id = await browser.execute(
        (l) => {
          const lab = [...document.querySelectorAll('label')].find(
            (x) => x.innerText.replace(/\s*\*$/, '').trim() === l,
          )
          return lab?.htmlFor || null
        },
        arg.slice(0, j),
      )
      if (!id) throw new Error(`页面上没有标签是「${arg.slice(0, j)}」的输入框`)
      const el = await browser.$(`[id="${id}"]`)
      await el.clearValue()
      await el.setValue(arg.slice(j + 1))
      await browser.pause(300)
    } else if (op === 'check') {
      const v = await browser.execute(
        (s) => document.querySelector(s)?.checked,
        arg,
      )
      console.log(`  ${arg} 勾着：${v}`)
    } else if (op === 'theme') {
      await invoke('patch_verge_config', { payload: { theme_mode: arg } })
      await browser.pause(800)
    } else if (op === 'lang') {
      await invoke('patch_verge_config', { payload: { language: arg } })
      await browser.pause(1500)
    } else if (op === 'shot') {
      await browser.pause(600)
      const f = path.join(outDir, `${arg}.png`)
      await browser.saveScreenshot(f)
      console.log(`  ${f}`)
    } else if (op === 'text') {
      const f = path.join(outDir, `${arg}.txt`)
      fs.writeFileSync(
        f,
        `${await browser.execute(() => document.body.innerText)}\n`,
      )
      console.log(`  ${f}`)
    } else if (op === 'qr') {
      const v = await browser.execute(
        () =>
          document
            .querySelector('[data-testid=enroll-qr]')
            ?.getAttribute('data-qr') ?? '',
      )
      if (!v) throw new Error('页面上没有二维码')
      fs.writeFileSync(path.join(outDir, `${arg}.txt`), `${v}\n`)
      console.log(`  二维码内容 ${v.length} 字`)
    } else if (op === 'pause') await browser.pause(Number(arg))
    else if (op === 'invoke') {
      const j = arg.indexOf(':')
      const cmd = j < 0 ? arg : arg.slice(0, j)
      const a = j < 0 ? {} : JSON.parse(arg.slice(j + 1))
      try {
        console.log(`  ${JSON.stringify(await invoke(cmd, a))}`)
      } catch (e) {
        console.log(`  错：${e?.message ?? e}`)
      }
    } else throw new Error(`不认识的步 ${step}`)
  }
} catch (e) {
  console.error(`停：${e.message}`)
  await browser.saveScreenshot(path.join(outDir, 'stopped.png')).catch(() => {})
  await browser.deleteSession()
  process.exit(1)
}
await browser.deleteSession()
