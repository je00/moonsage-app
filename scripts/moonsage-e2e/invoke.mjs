// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。对着 z8-mac 里跑着的测试包（特性 moonsage-e2e），在页面里直接调一个 Tauri 命令，打出回话或报错
// （Z8d 方案 验收题 B23：自动配置下绕过界面调命令也被拦；C 组切自动配置）。
// 和 shot.mjs 一样先把 WebDriver 口转到 mini，例：
//   ssh -F ~/.lima/z8-mac/ssh.config -f -N -L 127.0.0.1:14445:127.0.0.1:4445 lima-z8-mac
// 用法：node scripts/moonsage-e2e/invoke.mjs <本机端口> <命令> [JSON 参数]
//   例：node scripts/moonsage-e2e/invoke.mjs 14445 moonsage_set_auto_config '{"on":false}'
import { remote } from 'webdriverio'

const [port, cmd, args = '{}'] = process.argv.slice(2)
if (!port || !cmd) {
  console.error(
    '用法：node scripts/moonsage-e2e/invoke.mjs <本机端口> <命令> [JSON 参数]',
  )
  process.exit(2)
}

const browser = await remote({
  hostname: '127.0.0.1',
  port: Number(port),
  capabilities: {},
  logLevel: 'warn',
})
// webdriverio 9 没有 executeAsync：execute 会等页面里返回的 Promise
const out = await browser.execute(
  (c, a) =>
    window.__TAURI_INTERNALS__
      .invoke(c, JSON.parse(a))
      .then((v) => ({ ok: true, value: v ?? null }))
      // 命令的错是个对象，WebDriver 传不回来：在页面里先转成字符串
      .catch((e) => ({ ok: false, error: JSON.stringify(e) })),
  cmd,
  args,
)
console.log(JSON.stringify(out))
await browser.deleteSession()
process.exit(out.ok ? 0 : 1)
