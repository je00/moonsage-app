// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。出 MOONSAGE-CHANGES.md：GPL-3.0 第 5 条 a 要的修改说明（Z8c 方案第一节 5）。
// 列的是改过的上游文件（对比最近合进来的上游标签，含还没提交的改动）；我们新加的文件各自开头有 SPDX 行，不列。
// 用法：node scripts/moonsage-changes.mjs        重写 MOONSAGE-CHANGES.md（和特权服务目录里那份）
//       node scripts/moonsage-changes.mjs --print 只打出来（测试拿它和文件比）；加 --service 打特权服务那份
// 特权服务（crates/clash-verge-service-ipc，Z8g）是另一个上游仓库，对比的是 subtree 导入的那份（Z8g 方案第一节 1）。
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'

const ROOT = path.resolve(import.meta.dirname, '..')
const OUT = path.join(ROOT, 'MOONSAGE-CHANGES.md')
const git = (...args) =>
  execFileSync('git', args, { cwd: ROOT, encoding: 'utf8' }).trim()

// 我们自己不打 v 开头的标签（主线 11-17），所以最近的 v 标签就是合进来的上游正式版
const base = git('describe', '--tags', '--match', 'v[0-9]*', '--abbrev=0')
const baseDate = git('log', '-1', '--format=%cs', `${base}^{commit}`)
const first =
  git('log', '--reverse', '--format=%cs', `${base}..HEAD`).split('\n')[0] ||
  '（还没有提交）'

const changed = git('diff', '--name-status', '-M', base)
  .split('\n')
  .filter(Boolean)
  .map((l) => l.split('\t'))
  .filter(([st]) => !st.startsWith('A'))
  .map(([st, a, b]) => {
    if (st.startsWith('R')) return `- ${a} → ${b}（挪了位置）`
    if (st === 'D') return `- ${a}（删了）`
    return `- ${a}`
  })
  .filter((l) => !l.includes('MOONSAGE-CHANGES.md'))
  .sort()

const text = `# MoonSage 的修改说明

本程序是 MoonSage 客户端电脑版，从 Clash Verge Rev（https://github.com/clash-verge-rev/clash-verge-rev ，GPL-3.0）的 ${base}（${baseDate} 发布）派生，由 MoonSage 项目修改，修改从 ${first} 开始。许可证照旧是 GPL-3.0，见 LICENSE。

改了什么：改名成 MoonSage、换皮；加「内网」页、首页「内网」卡、托盘的内网状态，经本机控制口和 moonsaged（另一个程序）说话；上游的自动更新和发布流程换成 MoonSage 自己的（只从 je00/moonsage-app 的发布页和设置里的镜像取更新、换了更新签名的公钥、更新包要签进版本号），去掉赞助和指向上游的链接，去掉上游的 husky（装依赖时会改 git 的钩子路径）；后端文案取不到的语言回英文（上游回中文）。

Linux 桌面更新只验证一次管理员密码，验签装包和后台设置一并执行。后台组件按层切换，健康检查失败时自动换回。

退出时和上游不一样的地方（Z8i，Z8i 方案）：
- Windows 覆盖安装先请求正在运行的 App 保留联网并退出，等五秒仍未退出才交给重启管理器。普通退出和卸载照旧清理。三端升级按运行中的程序和启动配置核对摘要，未变的组件不重启。
- 被系统要求退出（Dock、Cmd+Q、注销关机）时停内核失败，上游整个放弃；这里照样以当前用户关系统代理、改回 DNS，停内核只是超时（服务还在、内核可能还在跑）时也改回 DNS，fake-ip 会被绕开一小段，可以接受。
- 托盘「退出」停内核失败、服务的口还在时，上游清退出标志、弹通知，随后照样退出；紧接着的尽力清理现在也会关代理、改 DNS，服务没了时还可能起一次管理员认证。轻量模式下清了退出标志以后上游会拦下这次退出，那时什么都不清，照上游。

## 改过的上游文件

每个文件改了哪几行、哪天改的，见 git 历史（\`git log ${base}..HEAD -- <文件>\`）。我们新加的文件开头写着 \`SPDX-License-Identifier: GPL-3.0-only\` 和「MoonSage 新加」，不列在这里。

${changed.join('\n')}
`

// 特权服务：对比 subtree 导入的那份（合并提交的第二个父亲是导入的 squash 提交）
const SERVICE = 'crates/clash-verge-service-ipc'
const SERVICE_OUT = path.join(ROOT, SERVICE, 'MOONSAGE-CHANGES.md')
function serviceText() {
  const squash = git(
    'log',
    '-1',
    `--grep=^git-subtree-dir: ${SERVICE}/*$`,
    '--format=%H',
  )
  const split = git('log', '-1', '--format=%B', squash)
    .split('\n')
    .find((l) => l.startsWith('git-subtree-split: '))
    ?.slice('git-subtree-split: '.length)
  const merge = git('rev-list', '--merges', '--parents', 'HEAD')
    .split('\n')
    .find((l) => l.split(' ').slice(2).includes(squash))
    ?.split(' ')[0]
  const version = git('show', `${squash}:Cargo.toml`).match(
    /^version = "([^"]+)"/m,
  )?.[1]
  const since = git('log', '-1', '--format=%cs', merge)
  const files = git(
    'diff',
    '--name-status',
    '-M',
    `--relative=${SERVICE}/`,
    merge,
    '--',
    SERVICE,
  )
    .split('\n')
    .filter(Boolean)
    .map((l) => l.split('\t'))
    .map(([st, a, b]) => {
      if (st.startsWith('R')) return `- ${a} → ${b}（挪了位置）`
      if (st === 'D') return `- ${a}（删了）`
      if (st === 'A') return `- ${a}（MoonSage 新加）`
      return `- ${a}`
    })
    .filter((l) => !l.includes('MOONSAGE-CHANGES.md'))
    .sort()
  return `# MoonSage 的修改说明（特权服务）

本目录是 clash-verge-service-ipc（https://github.com/clash-verge-rev/clash-verge-service-ipc ，GPL-3.0）v${version}（提交 ${split?.slice(0, 7)}）的派生，由 MoonSage 项目修改，修改从 ${since} 开始。许可证照旧是 GPL-3.0，见本目录的 LICENSE。

改了什么：服务身份改成 MoonSage 自己的（launchd 标签、helper 包、套接字、状态目录、程序名、令牌文件、只许一个内核的锁），和 Clash Verge 的服务一样都不共用；残留检查只认我们自己的 helper；不再卸 Clash Verge 老版的 helper，也不再挪它老版服务留下的状态文件；拷进临时目录、要以 root 跑的安装程序、服务、内核，拷完去掉 macOS 的隔离标记；提权跑安装程序时不带调用方的环境变量（起 osascript 时清掉，root 那边再 env -i）。

## 改过的文件（对比 v${version}）

每个文件改了哪几行，见 git 历史（\`git log -- ${SERVICE}/<文件>\`）。

${files.join('\n')}
`
}

if (process.argv.includes('--service')) {
  if (process.argv.includes('--print')) process.stdout.write(serviceText())
  else fs.writeFileSync(SERVICE_OUT, serviceText())
} else if (process.argv.includes('--print')) process.stdout.write(text)
else {
  fs.writeFileSync(OUT, text)
  fs.writeFileSync(SERVICE_OUT, serviceText())
}
