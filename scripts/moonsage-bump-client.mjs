// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。换 App 带的 moonsaged：把 src-tauri/moonsage-bundle.json 钉到 moonsage 仓库的一个客户端发布
// （oss-ci-release-signing，moonsage 仓库 docs/oss-ci-release-方案.md 第四节「客户端包怎么对齐」）。
//
//   node scripts/moonsage-bump-client.mjs <标签，例 v0.7.0 或 v0.7.0-rc.1>
//
// 1. gh release download 这个发布的 client-packages.json 和五个包；
// 2. 每个包现算 sha256、解开核包内 SHA256SUMS 的 sha256 和每个文件、核 VERSION，再和清单比（清单本身没有来源证明，只拿来对照）；
// 3. 每个包跑 gh attestation verify，签名工作流要是那个仓库的 release-client.yml、来源是这个标签：钉的值要出自那条流水线，
//    不是出自「谁能往发布页传文件」；
// 4. 全过了才写 moonsage-bundle.json。之后单独提交这一个文件。
// 仓库默认 je00/moonsage，fork 用 MOONSAGE_CLIENT_REPO=<owner>/<repo> 换。要 gh（已登录）；解 zip 用系统 tar（macOS 的 bsdtar）。
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

import {
  CLIENT_PLATFORMS,
  clientFileName,
  resolveMoonsageBundle,
  sha256,
} from './moonsage-prebuild.mjs'

const ROOT = path.resolve(import.meta.dirname, '..')
const BUNDLE = path.join(ROOT, 'src-tauri', 'moonsage-bundle.json')
const REPO = process.env.MOONSAGE_CLIENT_REPO || 'je00/moonsage'
const TAG = /^v(\d+\.\d+\.\d+(?:-rc\.\d+)?)$/

const gh = (...args) =>
  execFileSync('gh', args, {
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'inherit'],
  })

function fail(msg) {
  throw new Error(msg)
}

/** 清单要正好是这个标签、这五个平台，文件名照发布流水线的规矩；回按平台排好的五条。 */
function checkManifest(m, tag, version) {
  if (m?.schema_version !== 2 || m.product !== 'client')
    fail('client-packages.json 不是 schema_version 2 的客户端清单')
  if (m.tag !== tag || m.version !== version)
    fail(`清单写的是 ${m.tag}（${m.version}），要的是 ${tag}`)
  const list = Array.isArray(m.packages) ? m.packages : []
  const ids = list.map((p) => p?.id).sort()
  if (JSON.stringify(ids) !== JSON.stringify([...CLIENT_PLATFORMS].sort()))
    fail(
      `清单里的平台是 ${ids.join('、')}，要的是 ${CLIENT_PLATFORMS.join('、')}`,
    )
  return CLIENT_PLATFORMS.map((id) => {
    const p = list.find((x) => x.id === id)
    const want = clientFileName(id, version)
    if (p.platform !== id || p.version !== version || p.file_name !== want)
      fail(
        `清单里 ${id} 那条不对：要 platform ${id}、version ${version}、file_name ${want}`,
      )
    for (const k of ['sha256', 'sums_sha256'])
      if (!/^[0-9a-f]{64}$/.test(p[k] ?? ''))
        fail(`清单里 ${id} 的 ${k} 不是 sha256`)
    return p
  })
}

async function main() {
  const tag = process.argv[2] ?? ''
  const m = TAG.exec(tag)
  if (process.argv.length !== 3 || !m) {
    console.error(
      '用法：node scripts/moonsage-bump-client.mjs <v0.7.0 这样的标签>',
    )
    process.exit(2)
  }
  const version = m[1]
  const work = fs.mkdtempSync(path.join(os.tmpdir(), 'moonsage-bump-'))
  try {
    gh(
      'release',
      'download',
      tag,
      '-R',
      REPO,
      '-p',
      'client-packages.json',
      '-D',
      work,
    )
    const manifest = JSON.parse(
      fs.readFileSync(path.join(work, 'client-packages.json'), 'utf8'),
    )
    const pkgs = checkManifest(manifest, tag, version)
    gh(
      'release',
      'download',
      tag,
      '-R',
      REPO,
      ...pkgs.flatMap((p) => ['-p', p.file_name]),
      '-D',
      work,
    )
    const pins = {}
    for (const p of pkgs) {
      const file = path.join(work, p.file_name)
      const buf = fs.readFileSync(file)
      const got = sha256(buf)
      if (got !== p.sha256 || buf.length !== p.size)
        fail(
          `${p.file_name}：下下来的 sha256 ${got}（${buf.length} 字节），清单写的 ${p.sha256}（${p.size} 字节）`,
        )
      const dest = path.join(work, 'unpacked', p.id)
      await resolveMoonsageBundle({
        pkg: file,
        pin: { sums_sha256: p.sums_sha256 },
        dest,
        platformArch: p.id,
      })
      const inner = fs.readFileSync(path.join(dest, 'VERSION'), 'utf8').trim()
      if (inner !== version)
        fail(`${p.file_name} 里的 VERSION 是 ${inner}，不是 ${version}`)
      gh(
        'attestation',
        'verify',
        file,
        '--repo',
        REPO,
        '--signer-workflow',
        `${REPO}/.github/workflows/release-client.yml`,
        '--source-ref',
        `refs/tags/${tag}`,
        '--deny-self-hosted-runners',
      )
      pins[p.id] = {
        version,
        file_name: p.file_name,
        sha256: got,
        sums_sha256: p.sums_sha256,
      }
      console.log(
        `${p.id}: ${p.file_name} 核过（sha256、SHA256SUMS、来源证明）`,
      )
    }
    const old = JSON.parse(fs.readFileSync(BUNDLE, 'utf8'))
    const next = { 说明: old['说明'], client_tag: tag, ...pins }
    fs.writeFileSync(BUNDLE, `${JSON.stringify(next, null, 2)}\n`)
    console.log(
      `已写 src-tauri/moonsage-bundle.json：${REPO} ${tag}。单独提交这一个文件。`,
    )
  } finally {
    fs.rmSync(work, { recursive: true, force: true })
  }
}

main().catch((e) => {
  console.error(`没写 moonsage-bundle.json：${e.message}`)
  process.exit(1)
})
