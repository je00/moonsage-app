// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Z8g 打包的验收题（Z8g 方案第二节 A1、A2、A5）：特权服务的身份、Clash Verge 的字样只在一处、
// prebuild 不用滚动地址、mihomo 和包里 moonsaged 核过才用。
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

import { afterEach, describe, expect, it } from 'vitest'

import {
  bsdtar,
  MIHOMO,
  mihomoUrl,
  requireSha256,
  resolveMoonsageBundle,
} from '../../scripts/moonsage-prebuild.mjs'

const root = path.resolve(import.meta.dirname, '../..')
const read = (f: string) => fs.readFileSync(path.join(root, f), 'utf8')
const git = (...args: string[]) =>
  execFileSync('git', args, { cwd: root, encoding: 'utf8' })
const CRATE = 'crates/clash-verge-service-ipc'

/** 去掉 #[cfg(test)] 标着的项（模块、函数、常量）和整行的注释，留下会编进程序的代码。 */
function nonTest(src: string): string {
  const lines = src.split('\n')
  const out: string[] = []
  for (let i = 0; i < lines.length; i++) {
    if (/^\s*\/\//.test(lines[i])) continue
    if (!/^\s*#\[cfg\((all\()?test\b/.test(lines[i])) {
      out.push(lines[i])
      continue
    }
    // 跳过下一项：一行以 ; 结束的，或者到配对的 } 为止
    let depth = 0
    let opened = false
    for (i = i + 1; i < lines.length; i++) {
      for (const c of lines[i]) {
        if (c === '{') {
          depth++
          opened = true
        } else if (c === '}') depth--
      }
      if ((opened && depth <= 0) || (!opened && lines[i].trim().endsWith(';')))
        break
    }
  }
  return out.join('\n')
}

describe('特权服务的身份（A1）', () => {
  it('bundle id 和 App 的 identifier 一样', () => {
    const channel = read(`${CRATE}/src/channel.rs`)
    const ids = [...channel.matchAll(/macos_app_bundle_id: "([^"]+)"/g)].map(
      (m) => m[1],
    )
    const app = JSON.parse(read('src-tauri/tauri.macos.conf.json')).identifier
    expect(ids).toEqual([app, `${app}.dev`])
  })
})

describe('Clash Verge 的字样（A2 结构测试）', () => {
  it('派生的服务里非测试代码不认识 Clash Verge', () => {
    const files = git('ls-files', `${CRATE}/src`, `${CRATE}/resources`)
      .split('\n')
      .filter((f) => /\.(rs|tmpl|nsi)$/.test(f))
    const hits = files.flatMap((f) => {
      const body = f.endsWith('.rs') ? nonTest(read(f)) : read(f)
      return [
        'io.github.clash',
        '/clash-verge-service/',
        '"clash-verge-service"',
        'clash-verge-service.',
        'clash-verge-service<',
        'clash-verge-service-install',
        'clash-verge-service-uninstall',
        '"clash_verge_service"',
      ]
        .filter((w) => body.includes(w))
        .map((w) => `${f}: ${w}`)
    })
    expect(hits).toEqual([])
  })

  it('App 里我们的代码只有 migrate.rs 认识 Clash Verge', () => {
    const files = git('ls-files', 'src', 'src-tauri/src', 'scripts')
      .split('\n')
      .filter((f) => /\.(rs|ts|tsx|mjs)$/.test(f))
      .filter((f) =>
        read(f).split('\n').slice(0, 3).join('\n').includes('MoonSage 新加'),
      )
    const hits = files.filter(
      (f) =>
        f !== 'src-tauri/src/moonsage/migrate.rs' &&
        [
          'io.github.clash-verge-rev',
          'Clash Verge.app',
          '/clash-verge-service/',
        ].some((w) => read(f).includes(w)),
    )
    expect(hits).toEqual([])
  })
})

describe('prebuild 不用滚动的地址（A5）', () => {
  it('mihomo 按版本拼，不问 latest，不带 alpha；特权服务不下载', () => {
    const pre =
      read('scripts/prebuild.mjs') + read('scripts/moonsage-prebuild.mjs')
    for (const w of [
      'releases/latest',
      'Prerelease-Alpha',
      'service-release',
    ]) {
      expect(pre).not.toContain(w)
    }
    expect(fs.existsSync(path.join(root, 'scripts/service-release.mjs'))).toBe(
      false,
    )
    expect(
      JSON.parse(read('src-tauri/tauri.conf.json')).bundle.externalBin,
    ).toEqual(['sidecar/verge-mihomo'])
    expect(read('src-tauri/Cargo.toml')).toMatch(
      /clash_verge_service_ipc = \{ path = "\.\.\/crates\/clash-verge-service-ipc"/,
    )
    expect(mihomoUrl('darwin-arm64')).toBe(
      'https://github.com/MetaCubeX/mihomo/releases/download/v1.19.34/mihomo-darwin-arm64-go122-v1.19.34.gz',
    )
    expect(MIHOMO).toMatchObject({
      version: 'v1.19.34',
      'darwin-arm64': {
        archiveSha256:
          '69c288f78e85d905297cdac7111c08f46e42429dedef8ca7e00e29faa2aff74a',
        binarySha256:
          'c0e3346b65f0d4162610f50c0d5ef8a0aaaac72ebab2fcd5069d1e80b573cef5',
      },
    })
  })

  it('sha256 不对就停', () => {
    const buf = Buffer.from('mihomo')
    const good = createHash('sha256').update(buf).digest('hex')
    expect(() => requireSha256(buf, good, 'mihomo 压缩包')).not.toThrow()
    expect(() => requireSha256(buf, '0'.repeat(64), 'mihomo 压缩包')).toThrow(
      /mihomo 压缩包/,
    )
    expect(() => requireSha256(buf, '', 'mihomo 压缩包')).toThrow()
  })
})

describe('包里带的 moonsaged（A5）', () => {
  const dirs: string[] = []
  afterEach(() => {
    for (const d of dirs.splice(0))
      fs.rmSync(d, { recursive: true, force: true })
  })

  /** 照 package.sh 的样子打一个测试包，回包的路径和 SHA256SUMS 的 sha256。 */
  function pkg(tamper?: (dir: string) => void) {
    const work = fs.mkdtempSync(path.join(os.tmpdir(), 'moonsage-pkg-'))
    dirs.push(work)
    const name = 'moonsage-macos-arm64-0.2.0-test'
    const dir = path.join(work, name)
    fs.mkdirSync(path.join(dir, 'LICENSES'), { recursive: true })
    const files: Record<string, string> = {
      'moonsage-install.sh': '#!/bin/sh\necho test\n',
      moonsaged: 'bin moonsaged\n',
      moonsage: 'bin moonsage\n',
      wstunnel: 'bin wstunnel\n',
      ARCH: 'darwin-arm64\n',
      VERSION: '0.2.0-test\n',
    }
    for (const [f, body] of Object.entries(files))
      fs.writeFileSync(path.join(dir, f), body)
    fs.writeFileSync(path.join(dir, 'LICENSES/wstunnel.txt'), 'BSD-3\n')
    // 同 package.sh 从 Go 模块缓存拷来的：只读
    fs.writeFileSync(path.join(dir, 'LICENSES/go.LICENSE'), 'BSD-3\n', {
      mode: 0o444,
    })
    const sums = Object.entries(files)
      .map(
        ([f, body]) =>
          `${createHash('sha256').update(body).digest('hex')}  ${f}`,
      )
      .join('\n')
    fs.writeFileSync(path.join(dir, 'SHA256SUMS'), `${sums}\n`)
    const sumsSha = createHash('sha256')
      .update(fs.readFileSync(path.join(dir, 'SHA256SUMS')))
      .digest('hex')
    tamper?.(dir)
    const tar = path.join(work, `${name}.tar.gz`)
    execFileSync('tar', ['-C', work, '-czf', tar, name])
    const dest = path.join(work, 'dest')
    return { tar, sumsSha, dest }
  }

  // 首发 rc 的 Windows 构建红在这：Git Bash 里的 tar 是 GNU tar，把 D:\… 当远程主机
  it('Windows 上解包用 System32 的 bsdtar，不用 PATH 里排前面的', () => {
    expect(bsdtar('win32', { SystemRoot: 'C:\\WINDOWS' })).toBe(
      'C:\\WINDOWS\\System32\\tar.exe',
    )
    expect(bsdtar('win32', {})).toBe('C:\\Windows\\System32\\tar.exe')
    expect(bsdtar('darwin', {})).toBe('tar')
    expect(bsdtar('linux', {})).toBe('tar')
  })

  it('对得上才放进 resources/moonsage/', async () => {
    const p = pkg()
    expect(
      await resolveMoonsageBundle({
        pkg: p.tar,
        pin: { sums_sha256: p.sumsSha },
        dest: p.dest,
      }),
    ).toBe('ok')
    // tauri 签名前要清整个 App 的扩展属性：放进来的文件属主都要能写
    expect(
      fs.statSync(path.join(p.dest, 'LICENSES/go.LICENSE')).mode & 0o200,
    ).toBe(0o200)
    expect(fs.readdirSync(p.dest).sort()).toEqual(
      [
        'ARCH',
        'LICENSES',
        'SHA256SUMS',
        'VERSION',
        'moonsage',
        'moonsage-install.sh',
        'moonsaged',
        'wstunnel',
      ].sort(),
    )
  })

  it('SHA256SUMS 和钉的不一样、文件被改、少文件：停，不留半份', async () => {
    for (const p of [
      { ...pkg(), sumsSha: '0'.repeat(64) },
      pkg((d) => fs.writeFileSync(path.join(d, 'moonsaged'), 'evil\n')),
      pkg((d) => fs.rmSync(path.join(d, 'wstunnel'))),
    ]) {
      await expect(
        resolveMoonsageBundle({
          pkg: p.tar,
          pin: { sums_sha256: p.sumsSha },
          dest: p.dest,
        }),
      ).rejects.toThrow()
      expect(fs.existsSync(p.dest)).toBe(false)
    }
  })

  // 审查 6：包里没列进 SHA256SUMS 的文件（许可文本）只有整包的 sha256 管得住；钉了就要核，直接 prebuild 也一样
  it('钉了整包 sha256：对不上就停（哪怕 SHA256SUMS 都对）；没钉照 SHA256SUMS', async () => {
    const p = pkg()
    const outer = createHash('sha256')
      .update(fs.readFileSync(p.tar))
      .digest('hex')
    const tampered = pkg((d) =>
      fs.writeFileSync(path.join(d, 'LICENSES/wstunnel.txt'), 'evil\n'),
    )
    await expect(
      resolveMoonsageBundle({
        pkg: tampered.tar,
        pin: { sums_sha256: tampered.sumsSha, sha256: outer },
        dest: tampered.dest,
      }),
    ).rejects.toThrow(/sha256 不对/)
    expect(fs.existsSync(tampered.dest)).toBe(false)
    expect(
      await resolveMoonsageBundle({
        pkg: p.tar,
        pin: { sums_sha256: p.sumsSha, sha256: outer },
        dest: p.dest,
      }),
    ).toBe('ok')
    expect(
      await resolveMoonsageBundle({
        pkg: tampered.tar,
        pin: { sums_sha256: tampered.sumsSha, sha256: '' },
        dest: tampered.dest,
      }),
    ).toBe('ok')
  })

  it('没给包：跳过', async () => {
    expect(
      await resolveMoonsageBundle({
        pkg: '',
        pin: { sums_sha256: 'x' },
        dest: '/nonexistent',
      }),
    ).toBe('skipped')
  })
})
