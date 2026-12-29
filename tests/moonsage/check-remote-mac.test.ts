// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。推 main 前的检查把编 Rust 的几项放到另一台 Mac 上跑（MOONSAGE_MAC_HOST）：
// 用假的 ssh 在本机起「那台 Mac」，cargo、pnpm 都是替身，不真编译。
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

import { afterEach, describe, expect, it } from 'vitest'

const root = path.resolve(import.meta.dirname, '../..')
const dirs: string[] = []
afterEach(() => {
  for (const d of dirs.splice(0)) fs.rmSync(d, { recursive: true, force: true })
})

function bin(dir: string, name: string, body: string) {
  fs.mkdirSync(dir, { recursive: true })
  fs.writeFileSync(path.join(dir, name), `#!/bin/bash\n${body}\n`, {
    mode: 0o755,
  })
}

/** 一份只有检查脚本要的文件的仓库，本机和「那台 Mac」各一套替身工具，各记各的命令。 */
function setup() {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), 'moonsage-mac-check-'))
  dirs.push(d)
  const repo = path.join(d, 'repo')
  for (const f of [
    'scripts/moonsage-check.sh',
    'scripts/prebuild.mjs',
    'scripts/moonsage-prebuild.mjs',
    'scripts/set_dns.sh',
    'scripts/unset_dns.sh',
    'Cargo.lock',
    'rust-toolchain.toml',
    'crates/clash-verge-service-ipc/Cargo.toml',
    'src-tauri/Cargo.toml',
  ]) {
    fs.mkdirSync(path.dirname(path.join(repo, f)), { recursive: true })
    fs.copyFileSync(path.join(root, f), path.join(repo, f))
  }
  fs.writeFileSync(
    path.join(repo, '.gitignore'),
    'node_modules\ndist\ntarget\nsrc-tauri/sidecar\nsrc-tauri/resources\n',
  )
  const git = (...a: string[]) =>
    spawnSync('git', ['-C', repo, ...a], { encoding: 'utf8' }).stdout.trim()
  const commit = () =>
    git(
      ...['-c', 'user.name=t', '-c', 'user.email=t@example.invalid'],
      ...['-c', 'commit.gpgsign=false', 'commit', '-qm', 'fixture'],
      ...['--no-verify', '--allow-empty'],
    )
  git('init', '-q')
  git('add', '-A')
  commit()
  // 送过去的只有这一个提交、没有它的父提交，所以要有两个提交才试得到
  commit()

  const remote = path.join(d, 'remote-home')
  const tools = path.join(remote, 'moonsage-build/check')
  const log = { local: path.join(d, 'local.log'), mac: path.join(d, 'mac.log') }
  for (const [dir, file] of [
    [path.join(d, 'bin'), log.local],
    [path.join(tools, 'bin'), log.mac],
  ]) {
    bin(
      dir,
      'pnpm',
      `echo "pnpm $*" >>"${file}"
[ "$1" = install ] && mkdir -p node_modules
[ "$1" = prebuild ] && mkdir -p src-tauri/sidecar src-tauri/resources
exit 0`,
    )
    bin(
      dir,
      'cargo',
      `echo "cargo $* @$(git rev-parse --show-prefix)" >>"${file}"
case "$*" in "\${FAKE_RED:-none}"*) echo "boom"; exit 101 ;; esac`,
    )
    bin(dir, 'rustc', 'echo "host: aarch64-apple-darwin"')
  }
  bin(
    path.join(tools, 'bin'),
    'pmset',
    `echo "Now drawing from '\${POWER:-AC Power}'"`,
  )
  fs.writeFileSync(
    path.join(tools, 'env.sh'),
    'PATH="$HOME/moonsage-build/check/bin:$PATH"\n',
  )
  // 默认的 ssh 真把命令跑一遍，家目录换成「那台 Mac」的，本机的环境变量一个不带
  const ssh = (body: string) => bin(path.join(d, 'bin'), 'ssh', body)
  const nodeDir = path.dirname(process.execPath)
  const real = (env = '') =>
    `exec env -i HOME="${remote}" PATH="/usr/bin:/bin:/usr/sbin:/sbin:${nodeDir}" ${env} /bin/zsh -c "\${@: -1}"`
  ssh(real())
  const run = (host?: string) =>
    spawnSync('bash', [path.join(repo, 'scripts/moonsage-check.sh'), '--all'], {
      cwd: repo,
      encoding: 'utf8',
      env: {
        PATH: `${path.join(d, 'bin')}:${process.env.PATH}`,
        HOME: d,
        TMPDIR: d,
        // bash 3.2 在 UTF-8 下会把紧跟变量名的中文当成名字的一部分
        LANG: 'en_US.UTF-8',
        ...(host ? { MOONSAGE_MAC_HOST: host } : {}),
      },
    })
  const cargo = (file: string) =>
    fs.existsSync(file)
      ? fs
          .readFileSync(file, 'utf8')
          .split('\n')
          .filter(
            (l) => l.startsWith('cargo ') || /gen:contract|prebuild/.test(l),
          )
      : []
  return { git, log, tools, ssh, real, run, cargo }
}

describe.skipIf(process.platform !== 'darwin')(
  '编 Rust 的几项放到另一台 Mac 上跑（MOONSAGE_MAC_HOST）',
  () => {
    it('和本机跑的是同一套命令，本机一项 Rust 都不编，汇总写明在哪台跑的', () => {
      const t = setup()
      const mac = t.run('fake-mac')
      expect(mac.status, `${mac.stdout}\n${mac.stderr}`).toBe(0)
      expect(t.cargo(t.log.local)).toEqual([])
      const there = t.cargo(t.log.mac)
      expect(mac.stdout).toMatch(/过 \d+s clippy 正式特性〔fake-mac〕/)
      expect(mac.stdout).toMatch(/过 \d+s vitest〔本机〕/)

      const local = t.run()
      expect(local.status, `${local.stdout}\n${local.stderr}`).toBe(0)
      expect(local.stdout).not.toContain('〔')
      expect(there.length).toBeGreaterThan(9)
      expect(there).toEqual(t.cargo(t.log.local))
    }, 60_000)

    it.each<[string, (t: ReturnType<typeof setup>) => void, RegExp]>([
      ['连不上', (t) => t.ssh('exit 255'), /退出码 255/],
      [
        '远端某一项失败',
        (t) => t.ssh(t.real('FAKE_RED="clippy"')),
        /红 \d+s clippy 正式特性（退出码 101）〔fake-mac〕/,
      ],
      ['没接电源', (t) => t.ssh(t.real('POWER="Battery Power"')), /没接电源/],
      ['缺工具', (t) => fs.rmSync(path.join(t.tools, 'bin/rustc')), /缺 rustc/],
      [
        '代码只送到一半',
        (t) => t.ssh(`head -c 2000 | ${t.real().replace('exec ', '')}`),
        /同步失败/,
      ],
      [
        '中途掉线',
        (t) =>
          t.ssh(
            `${t.real().replace('exec ', '')} | sed '/clippy/,$d'; exit 255`,
          ),
        /退出码 255/,
      ],
      [
        '提交号不一致',
        (t) =>
          t.ssh(
            `${t.real().replace('exec ', '')} | sed 's/^COMMIT .*/COMMIT ${'0'.repeat(40)}/'`,
          ),
        /提交号不对/,
      ],
      [
        '没跑完却退 0',
        (t) =>
          t.ssh(
            `${t.real().replace('exec ', '')} | sed '/^RESULT .*gen:contract/d'`,
          ),
        /没跑完/,
      ],
    ])(
      '%s：整趟不通过，不退回本机编',
      (_name, arrange, why) => {
        const t = setup()
        arrange(t)
        const r = t.run('fake-mac')
        expect(r.status, `${r.stdout}\n${r.stderr}`).toBe(1)
        expect(r.stdout).toMatch(why)
        expect(t.cargo(t.log.local)).toEqual([])
      },
      60_000,
    )
  },
)
