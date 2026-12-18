// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。发布流水线的离线测试（oss-ci-release-signing，moonsage 仓库 docs/oss-ci-release-方案.md 第四、五、七节）：
// moonsage-bundle.json 的形状和钉值核对、标签和版本号、资产名、更新包验签、镜像地址，以及两份工作流的保护
// （只读权限、只有 publish 能写、只按标签触发、第三方 action 钉提交号、Secret 不进 job 级 env、更新私钥只给 publish）。
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

import { load } from 'js-yaml'
import { afterEach, describe, expect, it } from 'vitest'

import {
  CLIENT_PLATFORMS,
  clientFileName,
} from '../../scripts/moonsage-prebuild.mjs'
import {
  appAssets,
  bumpVersion,
  clientPin,
  mirrorBase,
  releaseVersion,
  verifyUpdaterSig,
} from '../../scripts/moonsage-release.mjs'

const root = path.resolve(import.meta.dirname, '../..')
const read = (f: string) => fs.readFileSync(path.join(root, f), 'utf8')
const json = (f: string) => JSON.parse(read(f))
const HEX = 'a'.repeat(64)

describe('moonsage-bundle.json 钉一个客户端发布、五个平台', () => {
  const bundle = json('src-tauri/moonsage-bundle.json')

  it('五个平台，每个四项', () => {
    expect(CLIENT_PLATFORMS.toSorted()).toEqual([
      'darwin-amd64',
      'darwin-arm64',
      'linux-amd64',
      'linux-arm64',
      'windows-amd64',
    ])
    expect(Object.keys(bundle).toSorted()).toEqual(
      ['client_tag', '说明', ...CLIENT_PLATFORMS].toSorted(),
    )
    for (const p of CLIENT_PLATFORMS)
      expect(Object.keys(bundle[p]).toSorted(), p).toEqual([
        'file_name',
        'sha256',
        'sums_sha256',
        'version',
      ])
  })

  it('钉了发布就五个都要对得上（发布流水线第一步就核）；没钉时发布流水线停', () => {
    if (bundle.client_tag) {
      for (const p of CLIENT_PLATFORMS)
        expect(() => clientPin(bundle, p), p).not.toThrow()
    } else {
      expect(() => clientPin(bundle, 'linux-amd64')).toThrow(/client_tag 为空/)
    }
  })

  it('包名照客户端发布流水线的规矩', () => {
    expect(CLIENT_PLATFORMS.map((p) => clientFileName(p, '0.7.0'))).toEqual(
      expect.arrayContaining([
        'moonsage-macos-arm64-0.7.0.tar.gz',
        'moonsage-macos-amd64-0.7.0.tar.gz',
        'moonsage-linux-amd64-0.7.0.tar.gz',
        'moonsage-linux-arm64-0.7.0.tar.gz',
        'moonsage-windows-amd64-0.7.0.zip',
      ]),
    )
  })

  it('clientPin：版本、文件名、两个 sha256 少一样都停', () => {
    const good = {
      client_tag: 'v0.7.0-rc.2',
      'linux-arm64': {
        version: '0.7.0-rc.2',
        file_name: 'moonsage-linux-arm64-0.7.0-rc.2.tar.gz',
        sha256: HEX,
        sums_sha256: HEX,
      },
    }
    expect(clientPin(good, 'linux-arm64').tag).toBe('v0.7.0-rc.2')
    const bad =
      (pin: object, tag = good.client_tag) =>
      () =>
        clientPin(
          {
            client_tag: tag,
            'linux-arm64': { ...good['linux-arm64'], ...pin },
          },
          'linux-arm64',
        )
    expect(bad({ version: '0.7.0' })).toThrow(/对不上/)
    expect(
      bad({ file_name: 'moonsage-linux-amd64-0.7.0-rc.2.tar.gz' }),
    ).toThrow(/对不上/)
    expect(bad({ sha256: '' })).toThrow(/对不上/)
    expect(bad({ sums_sha256: 'x' })).toThrow(/对不上/)
    expect(bad({}, '0.7.0-rc.2')).toThrow(/client_tag/)
  })
})

describe('标签和版本号', () => {
  const v = json('src-tauri/tauri.conf.json').version

  it('三处版本号一样，标签去掉 moonsage-v 要等于它', () => {
    expect(json('package.json').version).toBe(v)
    expect(releaseVersion(`moonsage-v${v}`)).toEqual({
      version: v,
      prerelease: /-rc\.\d+$/.test(v),
    })
    expect(() => releaseVersion('moonsage-v999.0.0')).toThrow(/bump 999\.0\.0/)
    expect(() => releaseVersion(`v${v}`)).toThrow(/moonsage-v/)
    expect(() => releaseVersion(`moonsage-v${v}-beta`)).toThrow(/moonsage-v/)
  })

  it('五个平台的安装包、更新包、latest.json 的键', () => {
    expect(
      CLIENT_PLATFORMS.map((p) => {
        const a = appAssets(p, '1.0.0')
        return [p, a.installer, a.updater, a.key]
      }),
    ).toEqual([
      [
        'darwin-arm64',
        'MoonSage_1.0.0_aarch64.dmg',
        'MoonSage_1.0.0_aarch64.app.tar.gz',
        'darwin-aarch64',
      ],
      [
        'darwin-amd64',
        'MoonSage_1.0.0_x64.dmg',
        'MoonSage_1.0.0_x64.app.tar.gz',
        'darwin-x86_64',
      ],
      [
        'linux-amd64',
        'MoonSage_1.0.0_amd64.deb',
        'MoonSage_1.0.0_amd64.deb',
        'linux-x86_64',
      ],
      [
        'linux-arm64',
        'MoonSage_1.0.0_arm64.deb',
        'MoonSage_1.0.0_arm64.deb',
        'linux-aarch64',
      ],
      [
        'windows-amd64',
        'MoonSage_1.0.0_x64-setup.exe',
        'MoonSage_1.0.0_x64-setup.exe',
        'windows-x86_64',
      ],
    ])
  })
})

const tmpDirs: string[] = []
afterEach(() => {
  for (const d of tmpDirs.splice(0))
    fs.rmSync(d, { recursive: true, force: true })
})
function tmpDir(prefix: string) {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), prefix))
  tmpDirs.push(d)
  return d
}

// 审查 2：只改三处版本号、不刷 Cargo.lock，tauri build -- --locked 会停在锁文件上
describe('升版本号连 Cargo.lock（bump）', () => {
  const FILES = [
    'package.json',
    'src-tauri/Cargo.toml',
    'src-tauri/tauri.conf.json',
    'Cargo.lock',
  ]
  function copy() {
    const d = tmpDir('moonsage-bump-')
    for (const f of FILES) {
      fs.mkdirSync(path.dirname(path.join(d, f)), { recursive: true })
      fs.copyFileSync(path.join(root, f), path.join(d, f))
    }
    return d
  }
  const v = json('src-tauri/tauri.conf.json').version
  const lockEntry = (lock: string) =>
    /^\[\[package\]\]\nname = "clash-verge"\nversion = "([^"]+)"$/m.exec(
      lock,
    )?.[1]

  it('改三处和 Cargo.lock 里 App 那一项，别的行不动', () => {
    const d = copy()
    bumpVersion('2.5.11-rc.1', d)
    const r = (f: string) => fs.readFileSync(path.join(d, f), 'utf8')
    expect(JSON.parse(r('package.json')).version).toBe('2.5.11-rc.1')
    expect(JSON.parse(r('src-tauri/tauri.conf.json')).version).toBe(
      '2.5.11-rc.1',
    )
    expect(r('src-tauri/Cargo.toml')).toMatch(
      /^\[package\]\nname = "clash-verge"\nversion = "2\.5\.11-rc\.1"$/m,
    )
    expect(lockEntry(r('Cargo.lock'))).toBe('2.5.11-rc.1')
    for (const f of FILES) {
      const before = read(f).split('\n')
      const after = r(f).split('\n')
      expect(after.length, f).toBe(before.length)
      expect(
        after.filter((l, i) => l !== before[i]),
        f,
      ).toHaveLength(1)
    }
    expect(releaseVersion('moonsage-v2.5.11-rc.1', d)).toEqual({
      version: '2.5.11-rc.1',
      prerelease: true,
    })
    expect(() => bumpVersion('2.5', d)).toThrow(/X\.Y\.Z/)
  })

  it('只改了三处、Cargo.lock 还是旧的：version 停，说跑 bump', () => {
    const d = copy()
    for (const f of FILES.slice(0, 3)) {
      const p = path.join(d, f)
      fs.writeFileSync(
        p,
        fs
          .readFileSync(p, 'utf8')
          .replace(/("version": "|^version = ")[^"]+/m, '$12.5.11'),
      )
    }
    expect(lockEntry(fs.readFileSync(path.join(d, 'Cargo.lock'), 'utf8'))).toBe(
      v,
    )
    expect(() => releaseVersion('moonsage-v2.5.11', d)).toThrow(
      /Cargo\.lock.*bump 2\.5\.11/s,
    )
  })

  // 复审：Windows 上开了 core.autocrlf 的检出，四个文件都是 CRLF
  it('CRLF 检出也认得出版本号那一行，换行照原样留着', () => {
    const d = copy()
    for (const f of FILES) {
      const p = path.join(d, f)
      fs.writeFileSync(p, fs.readFileSync(p, 'utf8').replace(/\n/g, '\r\n'))
    }
    expect(releaseVersion(`moonsage-v${v}`, d).version).toBe(v)
    bumpVersion('2.5.11', d)
    for (const f of FILES) {
      const after = fs.readFileSync(path.join(d, f), 'utf8')
      expect(after, f).toContain('2.5.11')
      expect(after.replace(/\r\n/g, ''), f).not.toContain('\n')
    }
    expect(releaseVersion('moonsage-v2.5.11', d).version).toBe('2.5.11')
  })

  it('prepare 用 --locked 核一遍锁文件', () => {
    const wf = load(read('.github/workflows/release.yml')) as Workflow
    const runs = (wf.jobs.prepare.steps ?? []).map((s) => s.run ?? '')
    expect(runs.join('\n')).toMatch(/cargo metadata --locked/)
  })
})

describe('更新包验签（同 App 里的更新插件）', () => {
  // tauri signer generate 出的一把一次性钥匙签的（私钥用完就删了）：tauri signer sign --app-version 1.2.3
  const fixture = {
    data: Buffer.from('moonsage updater fixture\n'),
    pubkey:
      'dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDNDNEVFQTNGRkQ5Mzg3NTEKUldSUmg1UDlQK3BPUE5MS3NZNXJSanFBa0dTZC83WU1kQkNrb2FVL1ZGR05sa1d4VE9jMUhxWUYK',
    sig: 'dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSUmg1UDlQK3BPUFBjYnNOdlJyNmxpYmRmelRSV015aHV3d1R3aU1lVjdCTFhuclg5TlFVOXhpeHZHQXBra21VTk5XLzRMTHZuWnRMbFRqTERMQy8zSmhFc2ZxOUhTa2dFPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2ODE3MDA3CWZpbGU6TW9vblNhZ2VfMS4yLjNfYW1kNjQuZGViCXZlcnNpb246MS4yLjMKZExzakFKV2x1N3R6OWd5T0RLNTl3U1BKOFdIa0E4elZuaWEvSEp1cWFvRE0vQTU3UTZ2T2Q2RXA0azdjMUlkNjc2WW5GelkzelhqWnowL2N5dGo1Q3c9PQo=',
    version: '1.2.3',
  }

  it('签名对、版本对就过', () => {
    expect(() => verifyUpdaterSig(fixture)).not.toThrow()
  })

  it('文件改了、版本不对、换了钥匙、改了可信注释，都停', () => {
    expect(() =>
      verifyUpdaterSig({ ...fixture, data: Buffer.from('other\n') }),
    ).toThrow(/文件签名验不过/)
    expect(() => verifyUpdaterSig({ ...fixture, version: '1.2.4' })).toThrow(
      /version:1\.2\.4/,
    )
    expect(() =>
      verifyUpdaterSig({
        ...fixture,
        pubkey: json('src-tauri/tauri.conf.json').plugins.updater.pubkey,
      }),
    ).toThrow(/密钥号/)
    const forged = Buffer.from(fixture.sig, 'base64')
      .toString()
      .replace('version:1.2.3', 'version:9.9.9')
    expect(() =>
      verifyUpdaterSig({
        ...fixture,
        sig: Buffer.from(forged).toString('base64'),
        version: '9.9.9',
      }),
    ).toThrow(/可信注释的签名验不过/)
  })
})

describe('更新镜像地址', () => {
  it('只认不带参数和账号的 https，去掉结尾的 /', () => {
    expect(mirrorBase('https://m.example/app/')).toBe('https://m.example/app')
    // 审查 8：只有一个 ? 或 # 的、只带口令的，URL 解析出来 search、hash、username 都是空串，要看原文
    for (const bad of [
      'http://m.example',
      'https://m.example/?a=1',
      'https://u@m.example',
      'https://m.example/#x',
      'https://m.example/app?',
      'https://m.example/app#',
      'https://:pw@m.example/app',
      'https://u:pw@m.example',
    ])
      expect(() => mirrorBase(bad), bad).toThrow(/https/)
  })
})

type Step = {
  name?: string
  uses?: string
  run?: string
  env?: Record<string, string>
}
type Job = {
  permissions?: Record<string, string>
  env?: Record<string, string>
  environment?: string
  steps?: Step[]
}
type Workflow = {
  on: Record<string, unknown>
  permissions: Record<string, string>
  env?: Record<string, string>
  jobs: Record<string, Job>
}

describe('工作流的保护（第七节）', () => {
  const files = ['release.yml', 'ci.yml', 'dependency-audit.yml'].map((f) => {
    const text = read(`.github/workflows/${f}`)
    return { f, text, wf: load(text) as Workflow }
  })
  const release = files[0].wf

  it('顶上只读；release 只有 publish 能写，ci 一个写权限都没有', () => {
    for (const { f, wf } of files) {
      expect(wf.permissions, f).toEqual({ contents: 'read' })
      for (const [name, job] of Object.entries(wf.jobs)) {
        const writes = Object.entries(job.permissions ?? {}).filter(
          ([, v]) => v === 'write',
        )
        if (f === 'release.yml' && name === 'publish')
          expect(writes.map(([k]) => k)).toContain('contents')
        else expect(writes, `${f} ${name}`).toEqual([])
      }
    }
  })

  it('发布只按推标签 moonsage-v* 触发，不用 pull_request_target', () => {
    expect(release.on).toEqual({ push: { tags: ['moonsage-v*'] } })
    for (const { f, text } of files)
      expect(text, f).not.toContain('pull_request_target')
  })

  it('第三方 action 钉完整提交号', () => {
    for (const { f, wf } of files)
      for (const job of Object.values(wf.jobs))
        for (const s of job.steps ?? [])
          if (s.uses)
            expect(s.uses, f).toMatch(/^[\w.-]+\/[\w./-]+@[0-9a-f]{40}$/)
  })

  it('Secret 不进 job 级、工作流级 env；ci 不用 Secret', () => {
    for (const { f, wf } of files) {
      expect(JSON.stringify(wf.env ?? {}), f).not.toContain('secrets.')
      for (const [name, job] of Object.entries(wf.jobs))
        expect(JSON.stringify(job.env ?? {}), `${f} ${name}`).not.toContain(
          'secrets.',
        )
    }
    expect(files[1].text).not.toContain('secrets.')
  })

  it('更新私钥只给环境 update-signing 里的 publish；构建用环境 release', () => {
    expect(release.jobs.publish.environment).toBe('update-signing')
    expect(release.jobs.build.environment).toBe('release')
    for (const [name, job] of Object.entries(release.jobs)) {
      const uses = JSON.stringify(job).includes('secrets.TAURI_')
      expect(uses, name).toBe(name === 'publish')
    }
  })
})

/** 在 dir 下写可执行的替身脚本。 */
function fakeBin(dir: string, name: string, body: string) {
  fs.mkdirSync(dir, { recursive: true })
  fs.writeFileSync(path.join(dir, name), `#!/bin/bash\n${body}\n`, {
    mode: 0o755,
  })
}

// 审查 7：证书和口令写进 $GITHUB_ENV 的话，同一 job 后面每一步（含 upload-artifact）都读得到
describe('Apple 证书和口令只给构建 .app 那一步', () => {
  const SIGN = path.join(root, 'scripts/moonsage-macos-sign.sh')
  const CERT = Buffer.from('fake p12').toString('base64')
  const IN = {
    IN_APPLE_CERTIFICATE: CERT,
    IN_APPLE_CERTIFICATE_PASSWORD: 'p12-pw',
    IN_APPLE_SIGNING_IDENTITY: 'Developer ID Application: Test (TEAM123)',
    IN_APPLE_TEAM_ID: 'TEAM123',
    IN_APPLE_API_ISSUER: 'issuer',
    IN_APPLE_API_KEY: 'KEY123',
    IN_APPLE_API_PRIVATE_KEY: 'p8 body',
  }

  function run(args: string[], env: Record<string, string>) {
    const d = tmpDir('moonsage-sign-')
    const bin = path.join(d, 'bin')
    // Newly written executables can take seconds to start on a busy Mac.
    const withFakeSecurity = `security() {
  case "$1" in
    list-keychains) [ "$3" = -s ] || echo '    "/tmp/login.keychain-db"' ;;
    find-identity) echo '  1) ABCDEF "Developer ID Application: Test (TEAM123)"' ;;
  esac
}
source "$0"`
    // Let Bash read "tauri" as its script and report the child environment.
    fs.mkdirSync(bin)
    fs.symlinkSync('/bin/bash', path.join(bin, 'pnpm'))
    fs.writeFileSync(
      path.join(d, 'tauri'),
      'echo "args=$0 $*"; echo "cert=${APPLE_CERTIFICATE-没设}"; echo "pw=${APPLE_CERTIFICATE_PASSWORD-没设}"; echo "in=${IN_APPLE_CERTIFICATE-没设}"',
    )
    const files = {
      RUNNER_TEMP: d,
      GITHUB_ENV: path.join(d, 'env'),
      GITHUB_OUTPUT: path.join(d, 'out'),
    }
    fs.writeFileSync(files.GITHUB_ENV, '')
    fs.writeFileSync(files.GITHUB_OUTPUT, '')
    const r = spawnSync('bash', ['-c', withFakeSecurity, SIGN, ...args], {
      cwd: d,
      encoding: 'utf8',
      env: {
        PATH: `${bin}:${process.env.PATH}`,
        HOME: d,
        ...files,
        ...env,
      },
    })
    return {
      ...r,
      githubEnv: fs.readFileSync(files.GITHUB_ENV, 'utf8'),
      githubOutput: fs.readFileSync(files.GITHUB_OUTPUT, 'utf8'),
    }
  }

  it('import 不把证书和口令写进 $GITHUB_ENV（别的几项照写）', () => {
    const r = run(['import'], IN)
    expect(r.status, r.stderr).toBe(0)
    expect(r.githubOutput).toContain('signed=true')
    expect(r.githubEnv).toMatch(/^APPLE_SIGNING_IDENTITY<</m)
    expect(r.githubEnv).toMatch(/^APPLE_API_KEY_PATH<</m)
    expect(r.githubEnv).not.toMatch(/^APPLE_CERTIFICATE/m)
    expect(r.githubEnv).not.toContain(CERT)
    expect(r.githubEnv).not.toContain('p12-pw')
  })

  it('tauri-build：签名时把两项给 tauri build；没签名时一项都不给', () => {
    const certIn = {
      IN_APPLE_CERTIFICATE: CERT,
      IN_APPLE_CERTIFICATE_PASSWORD: 'p12-pw',
    }
    const signed = run(['tauri-build', '--target', 'x', '--', '--locked'], {
      ...certIn,
      SIGNED: 'true',
    })
    expect(signed.status, signed.stderr).toBe(0)
    expect(signed.stdout).toContain('args=tauri build --target x -- --locked')
    expect(signed.stdout).toContain(`cert=${CERT}`)
    expect(signed.stdout).toContain('pw=p12-pw')
    expect(signed.stdout).toContain('in=没设')

    // 没配证书时 Secret 展开成空串：Tauri 把空串也当成设了，所以要真的没设
    for (const env of [
      { SIGNED: 'false', IN_APPLE_CERTIFICATE: '', APPLE_CERTIFICATE: '' },
      { SIGNED: '', ...certIn },
    ]) {
      const r = run(['tauri-build'], env)
      expect(r.status, r.stderr).toBe(0)
      expect(r.stdout).toContain('cert=没设')
      expect(r.stdout).toContain('pw=没设')
    }
    expect(
      run(['tauri-build'], { SIGNED: 'true', IN_APPLE_CERTIFICATE: CERT })
        .status,
    ).not.toBe(0)
  })

  it('工作流：证书和口令只进 import 和构建 .app 两步，删 .p8 排在传产物前', () => {
    const wf = load(read('.github/workflows/release.yml')) as Workflow
    const steps = wf.jobs.build.steps ?? []
    const withCert = steps
      .filter((s) => /secrets\.APPLE_CERTIFICATE/.test(JSON.stringify(s)))
      .map((s) => s.name)
    expect(withCert).toEqual(['Apple 证书和公证钥匙', '构建 .app、.dmg'])
    const build = steps.find((s) => s.name === '构建 .app、.dmg')
    expect(build?.run).toContain('moonsage-macos-sign.sh tauri-build')
    const idx = (pred: (s: Step) => boolean) => steps.findIndex(pred)
    const cleanup = idx((s) => s.name === '删 .p8 和临时钥匙串')
    expect(cleanup).toBeGreaterThan(-1)
    expect(cleanup).toBeLessThan(
      idx((s) => (s.uses ?? '').startsWith('actions/upload-artifact')),
    )
  })
})

// 审查 1：GitHub Actions 设 CI=true，prebuild 在 CI 里要显式的目标三元组
describe('检查脚本在 CI 里空缓存也备得齐预构建文件', () => {
  it.skipIf(!fs.existsSync('/usr/bin/shlock'))(
    'CI=true、缓存为空：pnpm prebuild 带本机的目标三元组',
    () => {
      const d = tmpDir('moonsage-check-')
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
        'node_modules\ndist\nsrc-tauri/sidecar\nsrc-tauri/resources\n',
      )
      fs.mkdirSync(path.join(repo, 'node_modules'))
      const git = (...a: string[]) =>
        spawnSync('git', ['-C', repo, ...a], { encoding: 'utf8' })
      git('init', '-q')
      git('add', '-A')
      git(
        '-c',
        'user.name=t',
        '-c',
        'user.email=t@example.invalid',
        '-c',
        'commit.gpgsign=false',
        'commit',
        '-qm',
        'fixture',
        '--no-verify',
      )
      const bin = path.join(d, 'bin')
      const log = path.join(d, 'pnpm.log')
      // 替身 pnpm 照真的 prebuild：CI 里不给三元组就停
      fakeBin(
        bin,
        'pnpm',
        `echo "$*" >>"${log}"
if [ "$1" = prebuild ]; then
  [ -n "\${CI:-}" ] && [ -z "\${2:-}" ] && { echo "prebuild requires an explicit target triple in CI" >&2; exit 1; }
  mkdir -p src-tauri/sidecar src-tauri/resources && touch "src-tauri/sidecar/verge-mihomo-$2"
fi
exit 0`,
      )
      fakeBin(bin, 'cargo', 'exit 0')
      fakeBin(
        bin,
        'rustc',
        '[ "$1" = -vV ] && printf "rustc 1.0.0\\nhost: aarch64-apple-darwin\\n"',
      )
      fakeBin(bin, 'ssh', 'exit 255')
      const r = spawnSync(
        'bash',
        [path.join(repo, 'scripts/moonsage-check.sh'), '--all'],
        {
          cwd: repo,
          encoding: 'utf8',
          env: {
            PATH: `${bin}:${process.env.PATH}`,
            HOME: d,
            CI: 'true',
            MOONSAGE_PREBUILT: path.join(d, 'cache'),
            CARGO_TARGET_DIR: path.join(d, 'target'),
          },
        },
      )
      expect(r.status, `${r.stdout}\n${r.stderr}`).toBe(0)
      expect(fs.readFileSync(log, 'utf8')).toMatch(
        /^prebuild aarch64-apple-darwin$/m,
      )
    },
    // 真跑一遍检查脚本（git、node 都是真的）：单跑约 2 秒，和别的测试一起跑时超过过默认的 5 秒
    30_000,
  )
})
