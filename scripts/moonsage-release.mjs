// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。发布流水线 .github/workflows/release.yml 调的几件，本机也能干跑（oss-ci-release-signing，
// moonsage 仓库 docs/oss-ci-release-方案.md 第四节、第五节）：
//
//   bump <X.Y.Z>[-rc.<N>]          升版本号：改 tauri.conf.json、package.json、src-tauri/Cargo.toml 三处，连 Cargo.lock 里
//                                   App 那一项（不刷的话 tauri build -- --locked 停在锁文件上）；别的行不动
//   version <标签>                 标签 moonsage-v<版本>[-rc.<N>] 去掉前缀要等于三处的版本、Cargo.lock 里 App 那一项也是它，
//                                   moonsage-bundle.json 五个平台都钉好了；回版本和是不是预发布
//   client-pkg <平台> <目录>        照 moonsage-bundle.json 下这个平台的客户端包（gh release download），核 sha256，回路径
//   mirror-config <基地址> <文件>   写给 tauri build --config 的一份：更新地址在 GitHub 后面加 <基地址>/latest.json
//   assets <标签> <输入目录> <输出目录> [--repo <owner/repo>] [--mirror <基地址>] [--notes <文件>]
//                                   输入目录里有五个安装包、两个 .app.tar.gz、五个更新包的 .sig、每个平台一个
//                                   codesigned-<平台>（内容 true 或 false）。每个 .sig 先用 tauri.conf.json 里的公钥验过、
//                                   可信注释里的版本要对；输出目录放要传的全部资产：安装包、更新包、
//                                   latest.json、（给了 --mirror 时）latest-mirror.json、app-packages.json、SHA256SUMS
//
// 结果在 GitHub Actions 里写进 $GITHUB_OUTPUT。
import { execFileSync } from 'node:child_process'
import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'

import {
  CLIENT_PLATFORMS,
  clientFileName,
  requireSha256,
  sha256,
} from './moonsage-prebuild.mjs'

const ROOT = path.resolve(import.meta.dirname, '..')
const read = (f) => fs.readFileSync(path.join(ROOT, f), 'utf8')
const TAG = /^moonsage-v(\d+\.\d+\.\d+(-rc\.\d+)?)$/
const CLIENT_REPO = process.env.MOONSAGE_CLIENT_REPO || 'je00/moonsage'

/** 五个平台的 App 资产：安装包、更新包（Linux、Windows 就是安装包本身）、latest.json 里的平台键。 */
export function appAssets(platform, version) {
  const v = `MoonSage_${version}`
  return {
    'darwin-arm64': {
      label: 'macOS Apple 芯片',
      installer: `${v}_aarch64.dmg`,
      updater: `${v}_aarch64.app.tar.gz`,
      key: 'darwin-aarch64',
    },
    'darwin-amd64': {
      label: 'macOS Intel',
      installer: `${v}_x64.dmg`,
      updater: `${v}_x64.app.tar.gz`,
      key: 'darwin-x86_64',
    },
    'linux-amd64': {
      label: 'Linux x86_64（deb）',
      installer: `${v}_amd64.deb`,
      updater: `${v}_amd64.deb`,
      key: 'linux-x86_64',
    },
    'linux-arm64': {
      label: 'Linux ARM64（deb）',
      installer: `${v}_arm64.deb`,
      updater: `${v}_arm64.deb`,
      key: 'linux-aarch64',
    },
    'windows-amd64': {
      label: 'Windows x64',
      installer: `${v}_x64-setup.exe`,
      updater: `${v}_x64-setup.exe`,
      key: 'windows-x86_64',
    },
  }[platform]
}

function output(pairs) {
  for (const [k, v] of Object.entries(pairs)) console.log(`${k}=${v}`)
  if (process.env.GITHUB_OUTPUT)
    fs.appendFileSync(
      process.env.GITHUB_OUTPUT,
      Object.entries(pairs)
        .map(([k, v]) => `${k}=${v}\n`)
        .join(''),
    )
}

const sha256File = (f) => sha256(fs.readFileSync(f))

const VERSION = /^\d+\.\d+\.\d+(-rc\.\d+)?$/
// 版本号所在的那一行：[文件, 认那一行的正则（第 1 组是行首到引号、第 2 组是版本）]。都只认第一个，别的行不动。
// 换行写 \r?\n：Windows 上开了 core.autocrlf 的检出是 CRLF，替换时第 1 组带着原来的换行
const VERSION_SITES = [
  // 两份 JSON：第一个缩进两格的 "version" 就是顶层那个
  ['src-tauri/tauri.conf.json', /^(\{[^]*?\r?\n {2}"version": ")([^"]+)"/],
  ['package.json', /^(\{[^]*?\r?\n {2}"version": ")([^"]+)"/],
  [
    'src-tauri/Cargo.toml',
    /^(\[package\]\r?\nname = "[^"]+"\r?\nversion = ")([^"]+)"/m,
  ],
]
// Cargo.lock 里 App（src-tauri/Cargo.toml 的 [package] name）那一项
const lockSite = (name) =>
  new RegExp(
    `^(\\[\\[package\\]\\]\\r?\\nname = "${name}"\\r?\\nversion = ")([^"]+)"`,
    'm',
  )
const appName = (root) =>
  /^\[package\]\r?\nname = "([^"]+)"/m.exec(
    fs.readFileSync(path.join(root, 'src-tauri/Cargo.toml'), 'utf8'),
  )?.[1]

function versionSites(root) {
  const name = appName(root)
  if (!name) throw new Error('src-tauri/Cargo.toml 里找不到 [package] 的 name')
  return [...VERSION_SITES, ['Cargo.lock', lockSite(name)]].map(([f, re]) => {
    const text = fs.readFileSync(path.join(root, f), 'utf8')
    const m = re.exec(text)
    if (!m) throw new Error(`${f} 里找不到版本号那一行`)
    return { f, re, text, version: m[2] }
  })
}

/** 升版本号：三处连 Cargo.lock 里 App 那一项一起改，别的行不动（见文件头 bump）。 */
export function bumpVersion(version, root = ROOT) {
  if (!VERSION.test(version))
    throw new Error(`版本号要是 X.Y.Z 或 X.Y.Z-rc.N，这是 ${version}`)
  for (const { f, re, text } of versionSites(root))
    fs.writeFileSync(path.join(root, f), text.replace(re, `$1${version}"`))
}

/** 三处版本号（合上游时会冲突、留我们的）和 Cargo.lock 里 App 那一项要一样，标签去掉前缀要等于它。 */
export function releaseVersion(tag, root = ROOT) {
  const m = TAG.exec(tag)
  if (!m)
    throw new Error(
      `标签要是 moonsage-v<X.Y.Z> 或 moonsage-v<X.Y.Z>-rc.<N>，这是 ${tag}`,
    )
  const sites = versionSites(root)
  for (const { f, version } of sites)
    if (version !== m[1])
      throw new Error(
        `标签是 ${m[1]}，${f} 里的版本是 ${version}：先跑 node scripts/moonsage-release.mjs bump ${m[1]}（改三处版本号连 Cargo.lock），提交了再打标签`,
      )
  return { version: m[1], prerelease: Boolean(m[2]) }
}

/** moonsage-bundle.json 钉的这个平台的客户端包：要钉了公开发布（client_tag）和包的 sha256。 */
export function clientPin(bundle, platform) {
  const tag = bundle.client_tag ?? ''
  const pin = bundle[platform]
  const m = /^v(\d+\.\d+\.\d+(?:-rc\.\d+)?)$/.exec(tag)
  if (!m)
    throw new Error(
      'moonsage-bundle.json 还没钉客户端发布（client_tag 为空）：先跑 scripts/moonsage-bump-client.mjs <标签>',
    )
  if (
    pin?.version !== m[1] ||
    pin.file_name !== clientFileName(platform, m[1]) ||
    !/^[0-9a-f]{64}$/.test(pin.sha256 ?? '') ||
    !/^[0-9a-f]{64}$/.test(pin.sums_sha256 ?? '')
  )
    throw new Error(
      `moonsage-bundle.json 里 ${platform} 和 client_tag ${tag} 对不上：重跑 scripts/moonsage-bump-client.mjs ${tag}`,
    )
  return { tag, ...pin }
}

function clientPkg(platform, dir) {
  if (!CLIENT_PLATFORMS.includes(platform))
    throw new Error(`没有 ${platform} 这个平台`)
  const pin = clientPin(
    JSON.parse(read('src-tauri/moonsage-bundle.json')),
    platform,
  )
  fs.mkdirSync(dir, { recursive: true })
  execFileSync(
    'gh',
    [
      'release',
      'download',
      pin.tag,
      '-R',
      CLIENT_REPO,
      '-p',
      pin.file_name,
      '-D',
      dir,
      '--clobber',
    ],
    { stdio: ['ignore', 'inherit', 'inherit'] },
  )
  const file = path.resolve(dir, pin.file_name)
  requireSha256(fs.readFileSync(file), pin.sha256, pin.file_name)
  output({ path: file, client_tag: pin.tag })
}

/**
 * 只认 https 的基地址，去掉结尾的 /。原文里有 ? 或 #、带账号或口令的都不认：只有一个 ? 或 # 时 URL 解析出的 search、hash
 * 是空串，拼上 /latest.json 就成了参数或片段；只带口令时 username 是空串。
 */
export function mirrorBase(base) {
  const u = new URL(base)
  if (u.protocol !== 'https:' || /[?#]/.test(base) || u.username || u.password)
    throw new Error(`镜像地址要是不带参数、账号的 https 地址：${base}`)
  return u.href.replace(/\/+$/, '')
}

function mirrorConfig(base, out) {
  const endpoints = JSON.parse(read('src-tauri/tauri.conf.json')).plugins
    .updater.endpoints
  // tauri build --config 按 JSON Merge Patch 合并，数组整个换掉：GitHub 那个要带上、排前面
  const conf = {
    plugins: {
      updater: { endpoints: [...endpoints, `${mirrorBase(base)}/latest.json`] },
    },
  }
  fs.writeFileSync(out, `${JSON.stringify(conf, null, 2)}\n`)
  output({ config: path.resolve(out) })
}

/**
 * 验更新包的签名（tauri signer sign 出的 .sig，minisign 格式、算法 ED：Ed25519 签文件的 BLAKE2b-512），同 App 里的更新插件：
 * 密钥号要对、文件签名和全局签名（签名加可信注释）都要过；再核可信注释里写着 version:<版本>（requireSignedVersion 认的就是它）。
 * 签错钥匙、签成别的版本，在这里停，不等装了的 App 拒收。
 */
export function verifyUpdaterSig({ data, sig, pubkey, version }) {
  const lines = (b64) =>
    Buffer.from(b64.trim(), 'base64').toString('utf8').trim().split(/\r?\n/)
  const pk = Buffer.from(lines(pubkey)[1] ?? '', 'base64')
  const [, sigLine, trustedLine, globalLine] = lines(sig)
  const raw = Buffer.from(sigLine ?? '', 'base64')
  const global = Buffer.from(globalLine ?? '', 'base64')
  if (pk.length !== 42 || pk.subarray(0, 2).toString() !== 'Ed')
    throw new Error('公钥不是 minisign 的 Ed25519 公钥')
  if (raw.length !== 74 || raw.subarray(0, 2).toString() !== 'ED')
    throw new Error('签名不是 minisign 的 ED（BLAKE2b 预哈希）签名')
  if (!raw.subarray(2, 10).equals(pk.subarray(2, 10)))
    throw new Error(
      `签名的密钥号 ${raw.subarray(2, 10).toString('hex')} 不是公钥的 ${pk.subarray(2, 10).toString('hex')}`,
    )
  if (!trustedLine?.startsWith('trusted comment: ') || global.length !== 64)
    throw new Error('签名缺可信注释或全局签名')
  const trusted = trustedLine.slice('trusted comment: '.length)
  const key = crypto.createPublicKey({
    key: {
      kty: 'OKP',
      crv: 'Ed25519',
      x: pk.subarray(10).toString('base64url'),
    },
    format: 'jwk',
  })
  const digest = crypto.createHash('blake2b512').update(data).digest()
  if (!crypto.verify(null, digest, key, raw.subarray(10)))
    throw new Error('文件签名验不过')
  if (
    !crypto.verify(
      null,
      Buffer.concat([raw.subarray(10), Buffer.from(trusted, 'utf8')]),
      key,
      global,
    )
  )
    throw new Error('可信注释的签名验不过')
  if (!trusted.split('\t').includes(`version:${version}`))
    throw new Error(`可信注释里没有 version:${version}：${trusted}`)
}

function releaseNotes({ version, repo, packages, clientTag }) {
  const mac = packages.filter((p) => p.platform.startsWith('darwin'))
  const win = packages.find((p) => p.platform === 'windows-amd64')
  const lines = [
    `MoonSage 电脑版 ${version}。带的客户端（moonsaged）是 [${CLIENT_REPO} ${clientTag}](https://github.com/${CLIENT_REPO}/releases/tag/${clientTag})。`,
    '',
    '| 平台 | 安装包 | SHA-256 |',
    '| --- | --- | --- |',
    ...packages.map(
      (p) => `| ${p.label} | \`${p.file_name}\` | \`${p.sha256}\` |`,
    ),
  ]
  if (mac.some((p) => !p.codesigned))
    lines.push(
      '',
      '## macOS：未公证',
      '',
      '这一版的 macOS 安装包没有 Apple 开发者签名，也没有经过公证，第一次打开时系统会拦下。先照下面「核对下载的文件」核过 sha256，再放行：',
      '',
      '1. 打开 `.dmg`，把 MoonSage 拖进「应用程序」；',
      '2. 在「应用程序」里按住 Control 点 MoonSage（或右键）→「打开」，弹框里再点「打开」；',
      '3. 没有「打开」按钮时（macOS 15 起）：先双击一次，再到「系统设置」→「隐私与安全性」，往下找到说 MoonSage 被阻止的那一行，点「仍要打开」，输入密码；',
      '4. 也可以在终端里去掉下载标记：`xattr -dr com.apple.quarantine /Applications/MoonSage.app`。',
    )
  if (!win?.codesigned)
    lines.push(
      '',
      '## Windows：没有代码签名',
      '',
      '这一版的安装包没有代码签名，SmartScreen 会提示「Windows 已保护你的电脑」。核过 sha256 以后点「更多信息」→「仍要运行」。',
    )
  lines.push(
    '',
    '## 从 0.7.0 更新',
    '',
    '0.7.0 默认关着「自动检查更新」，这时在设置页点「检查更新」，弹出的框里点「更新」没有反应。先到「设置」→「杂项设置」打开「自动检查更新」，再点「检查更新」；或者直接在这里下载安装包来装。',
    '',
    '## 核对下载的文件',
    '',
    '`SHA256SUMS` 列着这个发布里每个文件的 sha256：',
    '',
    '- macOS：`shasum -a 256 -c SHA256SUMS --ignore-missing`',
    '- Linux：`sha256sum -c SHA256SUMS --ignore-missing`',
    `- Windows（PowerShell）：\`(Get-FileHash .\\${win.file_name} -Algorithm SHA256).Hash\`，和 \`SHA256SUMS\` 里那一行比（大小写不论）`,
    '',
    `每个文件都有 GitHub 的构建来源证明：\`gh attestation verify <文件> --repo ${repo}\`。`,
  )
  return `${lines.join('\n')}\n`
}

/** 出要传的全部资产（见文件头）；回 app-packages.json 的内容。 */
export function buildAssets({
  tag,
  inDir,
  outDir,
  repo,
  mirror,
  notes,
  now = new Date(),
}) {
  const { version, prerelease } = releaseVersion(tag)
  fs.mkdirSync(outDir, { recursive: true })
  const bundle = JSON.parse(read('src-tauri/moonsage-bundle.json'))
  const pubkey = JSON.parse(read('src-tauri/tauri.conf.json')).plugins.updater
    .pubkey
  const platforms = {}
  const packages = []
  for (const platform of CLIENT_PLATFORMS) {
    const a = appAssets(platform, version)
    for (const f of new Set([a.installer, a.updater])) {
      const src = path.join(inDir, f)
      if (!fs.statSync(src, { throwIfNoEntry: false })?.isFile())
        throw new Error(`缺 ${f}`)
      fs.copyFileSync(src, path.join(outDir, f))
    }
    const sig = fs
      .readFileSync(path.join(inDir, `${a.updater}.sig`), 'utf8')
      .trim()
    try {
      verifyUpdaterSig({
        data: fs.readFileSync(path.join(inDir, a.updater)),
        sig,
        pubkey,
        version,
      })
    } catch (e) {
      throw new Error(`${a.updater}.sig：${e.message}`, { cause: e })
    }
    const signed = fs
      .readFileSync(path.join(inDir, `codesigned-${platform}`), 'utf8')
      .trim()
    if (!['true', 'false'].includes(signed))
      throw new Error(`codesigned-${platform} 要是 true 或 false`)
    platforms[a.key] = { file: a.updater, signature: sig }
    const installer = path.join(outDir, a.installer)
    packages.push({
      id: platform,
      label: a.label,
      platform,
      version,
      file_name: a.installer,
      size: fs.statSync(installer).size,
      sha256: sha256File(installer),
      codesigned: signed === 'true',
    })
  }
  const page = `https://github.com/${repo}/releases/tag/${tag}`
  const latest = (base) => ({
    version,
    notes: `MoonSage ${version}：${page}`,
    pub_date: now.toISOString().replace(/\.\d{3}Z$/, 'Z'),
    platforms: Object.fromEntries(
      Object.entries(platforms).map(([k, { file, signature }]) => [
        k,
        { url: `${base}/${file}`, signature },
      ]),
    ),
  })
  const json = (f, v) =>
    fs.writeFileSync(path.join(outDir, f), `${JSON.stringify(v, null, 2)}\n`)
  json(
    'latest.json',
    latest(`https://github.com/${repo}/releases/download/${tag}`),
  )
  if (mirror) json('latest-mirror.json', latest(mirrorBase(mirror)))
  const manifest = { schema_version: 2, product: 'app', tag, version, packages }
  json('app-packages.json', manifest)
  const files = fs
    .readdirSync(outDir)
    .filter((f) => f !== 'SHA256SUMS')
    .sort()
  fs.writeFileSync(
    path.join(outDir, 'SHA256SUMS'),
    files.map((f) => `${sha256File(path.join(outDir, f))}  ${f}\n`).join(''),
  )
  if (notes)
    fs.writeFileSync(
      notes,
      releaseNotes({
        version,
        repo,
        packages,
        clientTag: bundle.client_tag,
      }),
    )
  output({ version, prerelease })
  return manifest
}

function main(argv) {
  const [cmd, ...args] = argv
  const flag = (name) => {
    const i = args.indexOf(name)
    if (i < 0) return undefined
    const [, v] = args.splice(i, 2)
    return v
  }
  if (cmd === 'bump' && args.length === 1) {
    bumpVersion(args[0])
    output({ version: args[0] })
  } else if (cmd === 'version' && args.length === 1) {
    const v = releaseVersion(args[0])
    // 没钉客户端发布就在第一步停，不等五个构建各自下包时才停
    const bundle = JSON.parse(read('src-tauri/moonsage-bundle.json'))
    for (const p of CLIENT_PLATFORMS) clientPin(bundle, p)
    output(v)
  } else if (cmd === 'client-pkg' && args.length === 2) {
    clientPkg(args[0], args[1])
  } else if (cmd === 'mirror-config' && args.length === 2) {
    mirrorConfig(args[0], args[1])
  } else if (cmd === 'assets') {
    const repo =
      flag('--repo') ?? process.env.GITHUB_REPOSITORY ?? 'je00/moonsage-app'
    const mirror = flag('--mirror') || undefined
    const notes = flag('--notes')
    if (args.length !== 3)
      throw new Error('assets 要 <标签> <输入目录> <输出目录>')
    buildAssets({
      tag: args[0],
      inDir: args[1],
      outDir: args[2],
      repo,
      mirror,
      notes,
    })
  } else {
    console.error('用法见 scripts/moonsage-release.mjs 文件头')
    process.exit(2)
  }
}

if (import.meta.filename === path.resolve(process.argv[1] ?? '')) {
  try {
    main(process.argv.slice(2))
  } catch (e) {
    console.error(e.message)
    process.exit(1)
  }
}
