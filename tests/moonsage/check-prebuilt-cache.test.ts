// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。推 main 前的检查存好一份新的预构建缓存以后，只留最近用过的几份：
// pnpm、cargo 都是替身，缓存根是临时目录。
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

import { afterEach, describe, expect, it } from 'vitest'

const root = path.resolve(import.meta.dirname, '../..')
const dirs: string[] = []
afterEach(() => {
  for (const d of dirs.splice(0)) {
    spawnSync('chmod', ['-R', 'u+w', d])
    fs.rmSync(d, { recursive: true, force: true })
  }
})

function setup() {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), 'moonsage-prebuilt-'))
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
  ]) {
    fs.mkdirSync(path.dirname(path.join(repo, f)), { recursive: true })
    fs.copyFileSync(path.join(root, f), path.join(repo, f))
  }
  fs.writeFileSync(
    path.join(repo, '.gitignore'),
    'node_modules\ndist\ntarget\nsrc-tauri\n',
  )
  const git = (...a: string[]) => spawnSync('git', ['-C', repo, ...a])
  const commit = () => {
    git('add', '-A')
    git(
      ...['-c', 'user.name=t', '-c', 'user.email=t@example.invalid'],
      ...['-c', 'commit.gpgsign=false', 'commit', '-qm', 'x', '--no-verify'],
    )
  }
  git('init', '-q')
  commit()

  const tools = path.join(d, 'bin')
  fs.mkdirSync(tools)
  for (const [name, body] of [
    [
      'pnpm',
      `[ "$1" = install ] && mkdir -p node_modules
[ "$1" = prebuild ] && mkdir -p src-tauri/sidecar src-tauri/resources
exit 0`,
    ],
    ['cargo', 'exit 0'],
    ['rustc', 'echo "host: aarch64-apple-darwin"'],
  ]) {
    fs.writeFileSync(path.join(tools, name), `#!/bin/bash\n${body}\n`, {
      mode: 0o755,
    })
  }

  const cache = path.join(d, 'cache')
  fs.mkdirSync(cache)
  /** 放一份 days 天前用过的缓存 */
  const old = (name: string, days: number) => {
    const p = path.join(cache, name)
    fs.mkdirSync(path.join(p, 'sidecar'), { recursive: true })
    fs.mkdirSync(path.join(p, 'resources'), { recursive: true })
    const t = Date.now() / 1000 - days * 86400
    fs.utimesSync(p, t, t)
    return p
  }
  const run = () => {
    const r = spawnSync(
      'bash',
      [path.join(repo, 'scripts/moonsage-check.sh'), '--rust-part', '0', '0'],
      {
        cwd: repo,
        encoding: 'utf8',
        env: {
          PATH: `${tools}:${process.env.PATH}`,
          HOME: d,
          TMPDIR: d,
          LANG: 'en_US.UTF-8',
          MOONSAGE_PREBUILT: cache,
        },
      },
    )
    expect(r.status, `${r.stdout}\n${r.stderr}`).toBe(0)
    return r.stdout
  }
  /** 换一份预构建输入：下一趟要另存一份缓存 */
  const newInputs = (n: number) => {
    fs.appendFileSync(path.join(repo, 'Cargo.lock'), `# ${n}\n`)
    commit()
  }
  const key = () =>
    fs
      .readFileSync(
        path.join(repo, 'node_modules/.moonsage-prebuilt-key'),
        'utf8',
      )
      .trim()
  return { repo, cache, old, run, newInputs, key }
}

const hex = (c: string) => c.repeat(16)

describe.skipIf(process.platform !== 'darwin')('预构建缓存只留最近的', () => {
  it('存好新的以后留最近用过的 3 份；用过旧的一份就算最近用过', () => {
    const t = setup()
    t.run()
    const first = t.key()
    t.old(first, 30)
    for (const [i, c] of ['a', 'b', 'c', 'd'].entries()) t.old(hex(c), i + 1)
    // 没建新的：只更新使用时间，一份不删
    t.run()
    expect(fs.readdirSync(t.cache)).toHaveLength(5)

    t.newInputs(1)
    t.run()
    expect(t.key()).not.toBe(first)
    expect(fs.readdirSync(t.cache).sort()).toEqual(
      [t.key(), first, hex('a')].sort(),
    )

    // 换个副本从缓存拷，也算用过
    t.old(first, 30)
    spawnSync('git', ['-C', t.repo, 'reset', '-q', '--hard', 'HEAD~1'])
    expect(t.run()).toContain(`从缓存 ${first} 拷`)
    expect(
      Date.now() - fs.statSync(path.join(t.cache, first)).mtimeMs,
    ).toBeLessThan(60_000)
  }, 60_000)

  it('正在用的、名字不对的、链接、删不掉的都留着，检查照样过', () => {
    const t = setup()
    for (const [i, c] of ['a', 'b', 'c'].entries()) t.old(hex(c), i + 1)
    // 本测试进程活着，锁就有效；另一份的锁是死进程留下的，照删
    t.old(hex('d'), 10)
    fs.writeFileSync(path.join(t.cache, `${hex('d')}.lock`), `${process.pid}\n`)
    t.old(hex('e'), 11)
    fs.writeFileSync(path.join(t.cache, `${hex('e')}.lock`), '999999\n')
    const stuck = t.old(hex('f'), 12)
    fs.chmodSync(stuck, 0o555)
    const odd = ['notes', 'BEEF'.repeat(4), 'a'.repeat(15), 'a'.repeat(17)]
    for (const n of odd) t.old(n, 20)
    fs.writeFileSync(path.join(t.cache, hex('1')), '')
    fs.symlinkSync(path.join(t.cache, 'notes'), path.join(t.cache, hex('2')))

    const out = t.run()
    expect(out).toContain(`删不掉旧的预构建文件缓存 ${stuck}`)
    expect(out).toContain(`${hex('d')} 正被别的检查用着`)
    expect(fs.readdirSync(t.cache).sort()).toEqual(
      [
        ...[t.key(), hex('a'), hex('b'), hex('d'), `${hex('d')}.lock`],
        ...[hex('f'), hex('1'), hex('2'), ...odd],
      ].sort(),
    )
    expect(fs.existsSync(path.join(t.cache, 'notes/sidecar'))).toBe(true)
  }, 60_000)
})
