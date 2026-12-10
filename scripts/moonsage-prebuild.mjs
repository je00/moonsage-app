// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。prebuild 里 MoonSage 的几件（Z8g，Z8g 方案第一节 5、6）：
// - mihomo 钉版本：地址按版本拼，压缩包解压前核、二进制解完核；
// - App 包里带的 moonsaged：照 src-tauri/moonsage-bundle.json 钉的数核过才放进 resources/moonsage/。
// 版本和 sha256 只写在这里（mihomo）和 moonsage-bundle.json（moonsaged）。升 mihomo 单独一个提交，说明写从哪版到哪版。
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

/**
 * 钉住的 mihomo 正式版：Z8c–Z8f 在 z8-mac 里一直用的那个。
 * 数是 11-18 从下面的地址重下核的：解出的二进制和 11-17 prebuild 下的那份一字不差。发布页没有 checksums 文件。
 * darwin-arm64 是 11-17 定的；Windows 只出 x64（11-19 定，Z9 方案 D13）：windows-amd64 的数是 11-19 从官方发布页下的，
 * zip 和解出的 exe 各一个（Z9c 又核了一遍）。
 * Linux（92，moonsage 仓库 linux-desktop-方案.md E7）：linux-amd64 照上游 v2.5.10 用 amd64-v2 那份（GOAMD64=v2），
 * 数是 11-20 在 moonsage-build 里按版本拼的地址下两次核的（两次压缩包一样，解出的二进制一个数）。
 * 开源发布起出五个目标（oss-ci-release-signing，moonsage 仓库 docs/oss-ci-release-方案.md 第二节、第四节）：
 * darwin-amd64 照上游正式版的映射用 amd64-v2-go122，linux-arm64 用 linux-arm64；数是 12-08 探路时下的，12-09 重下核过一样。
 * ext 是压缩包的格式（gz 是单个二进制压的；zip 里取 member 那个文件）。
 */
export const MIHOMO = {
  version: 'v1.19.34',
  'darwin-arm64': {
    asset: 'mihomo-darwin-arm64-go122',
    archiveSha256:
      '69c288f78e85d905297cdac7111c08f46e42429dedef8ca7e00e29faa2aff74a',
    binarySha256:
      'c0e3346b65f0d4162610f50c0d5ef8a0aaaac72ebab2fcd5069d1e80b573cef5',
  },
  'darwin-amd64': {
    asset: 'mihomo-darwin-amd64-v2-go122',
    archiveSha256:
      '8ef3741829a444aadb0e5c79f8f53f9ccc52f233df21a95512cef5bd2afd2b2b',
    binarySha256:
      '7c5d6ffe488046d61932198ab52744e204cc64cdc70e679adfb85ae3a5136c86',
  },
  'linux-amd64': {
    asset: 'mihomo-linux-amd64-v2',
    archiveSha256:
      '599b36d20d4fc0ef11a9423dc3694f9f8d4e24b9c52fa2b1924de9062c717d10',
    binarySha256:
      'bce47aeb7ff714dcadb0182af9159fa61779b36e94ce31b74a96a7eff183b545',
  },
  'linux-arm64': {
    asset: 'mihomo-linux-arm64',
    archiveSha256:
      'daaf78a6240a282cdfd75bcbf98fe321f6bd52765cc29e79f344191198f0b50f',
    binarySha256:
      '022da41e03ce70641a2f50c485b4f69ade8f1c7aeeece2cf1ec45c614a029441',
  },
  'windows-amd64': {
    asset: 'mihomo-windows-amd64',
    ext: 'zip',
    member: 'mihomo-windows-amd64.exe',
    archiveSha256:
      'f6b855de8722781caea62686f0301f89625fc558d48c1103ffdd98dad7f7f488',
    binarySha256:
      '3252ed9449c0e904fd07452b18366b90da77e14a5696e567de11d7839d6cf4b6',
  },
}

/**
 * 上游设置页「UWP 回环豁免」用的 enableLoopback.exe（只 Windows）。发布页只有一个叫 latest 的标签（2023-11-22），
 * 地址照旧，下完核这个 sha256（Z9c：D8 要钉版本）。
 */
export const ENABLE_LOOPBACK = {
  url: 'https://github.com/Kuingsmile/uwp-tool/releases/download/latest/enableLoopback.exe',
  sha256: 'f0c328376bd5ae0ef3b0eb19ac1f343c24a9abfe7bc1008d3b2f6ef3573d04d1',
}

/**
 * NSIS 的 SimpleSC 插件（卸载里 ExistsService 用，编进安装包和卸载程序，在提权的卸载里加载）：钉 zip 和解出来的 DLL 两个
 * sha256（Z9c 第一轮审查低 9，照 ENABLE_LOOPBACK）。数是 11-19 下的那份，和虚拟机里构建用过的 DLL 一样。
 */
export const SIMPLE_SC = {
  url: 'https://nsis.sourceforge.io/mediawiki/images/e/ef/NSIS_Simple_Service_Plugin_Unicode_1.30.zip',
  zipSha256: '58a58f257fc5906e3a0215f67ae7a72f468a8d7d7d3019065423eb704fbfaf66',
  dllSha256: '1620cdf739f459d1d83411f93648f29dcf947a910cc761e85ac79a69639d127d',
}

/** node 的平台名（darwin、win32）、架构名（arm64、x64）换成发布页的写法（darwin-arm64、windows-amd64）。 */
function releasePlatform(platformArch) {
  const [p, a] = platformArch.split('-')
  const os = p === 'win32' ? 'windows' : p
  const arch = a === 'x64' ? 'amd64' : a
  return `${os}-${arch}`
}

const MIHOMO_RELEASES = 'https://github.com/MetaCubeX/mihomo/releases/download'

/** 这个平台（例 darwin-arm64）的 mihomo 钉的那一项；没钉就抛错。 */
export function mihomoPin(platformArch) {
  const key = releasePlatform(platformArch)
  const pin = MIHOMO[key]
  if (!pin || key === 'version')
    throw new Error(
      `MoonSage 没钉 ${key} 的 mihomo（只钉了 ${Object.keys(MIHOMO)
        .filter((k) => k !== 'version')
        .join('、')}）`,
    )
  return pin
}

/**
 * 内核 sidecar 叫什么（不带平台后缀）：Linux 上叫 moonsage-mihomo（92 E6：和 Clash Verge 的 deb 并存，两个包都往
 * /usr/bin/verge-mihomo 放 dpkg 会报文件冲突）；macOS、Windows 照旧 verge-mihomo。platform 是 node 的平台名。
 */
export function sidecarCoreName(platform) {
  return platform === 'linux' ? 'moonsage-mihomo' : 'verge-mihomo'
}

/** 这个平台的 mihomo 下载地址（按版本拼，不问 latest）。 */
export function mihomoUrl(platformArch) {
  const { asset, ext = 'gz' } = mihomoPin(platformArch)
  return `${MIHOMO_RELEASES}/${MIHOMO.version}/${asset}-${MIHOMO.version}.${ext}`
}

export function sha256(buf) {
  return createHash('sha256').update(buf).digest('hex')
}

/** buf 的 sha256 要等于 want，不等就抛错（what 是给人看的名字）。 */
export function requireSha256(buf, want, what) {
  const got = sha256(buf)
  if (!/^[0-9a-f]{64}$/.test(want ?? '') || got !== want) {
    throw new Error(
      `${what} 的 sha256 不对：要 ${want || '（没钉）'}，拿到的是 ${got}`,
    )
  }
}

/** 包里一定要有的（安装要的那几个，加 SHA256SUMS 自己），按平台。 */
const UNIX_PKG_FILES = [
  'moonsage-install.sh',
  'SHA256SUMS',
  'moonsaged',
  'moonsage',
  'wstunnel',
  'ARCH',
  'VERSION',
]
const PKG_FILES = {
  // moonsage 仓库 client/macos/package.sh 的包，arm64、amd64 同一组文件
  'darwin-arm64': UNIX_PKG_FILES,
  'darwin-amd64': UNIX_PKG_FILES,
  // moonsage 仓库 client/linux/package.sh 的包（92）：deb 放 /usr/lib/MoonSage/resources/moonsage/，desktop-setup 照它装
  'linux-amd64': UNIX_PKG_FILES,
  'linux-arm64': UNIX_PKG_FILES,
  // moonsage 仓库 client/windows/package.sh 的包（Z9c）：NSIS 里跑 moonsage.exe install --pkg-dir 这个目录
  'windows-amd64': [
    'moonsage-install.ps1',
    'SHA256SUMS',
    'moonsaged.exe',
    'moonsage.exe',
    'wstunnel.exe',
    'wintun.dll',
    'vcruntime140.dll',
    'ARCH',
    'VERSION',
  ],
}

/** moonsage 仓库每个客户端发布的五个平台：client-packages.json 的 id、moonsage-bundle.json 的键。 */
export const CLIENT_PLATFORMS = Object.keys(PKG_FILES)

/** moonsage 仓库发布流水线给这个平台（例 linux-arm64）、这个版本打的包叫什么。 */
export function clientFileName(platform, version) {
  const [os, arch] = platform.split('-')
  const label = os === 'darwin' ? 'macos' : os
  return `moonsage-${label}-${arch}-${version}.${os === 'windows' ? 'zip' : 'tar.gz'}`
}

/** moonsage-bundle.json 里这个平台钉的那份（Z9c 起按平台钉）；没钉回 undefined。 */
export function bundlePin(pins, platformArch) {
  return pins?.[releasePlatform(platformArch)]
}

/** 检查脚本（scripts/moonsage-check.sh）从缓存拷预构建文件时留的记号。 */
const CHECK_COPY_MARKER = 'node_modules/.moonsage-prebuilt-key'

/**
 * 解包用系统自带的 bsdtar（认 tar.gz 和 zip）。Windows 上要写死 System32 那份：发布流程的 Git Bash 把 Git 带的
 * GNU tar 排在前面，它把 D:\… 当成远程主机（tar: Cannot connect to D: resolve failed）。
 */
export function bsdtar(platform = process.platform, env = process.env) {
  if (platform !== 'win32') return 'tar'
  return path.win32.join(env.SystemRoot ?? 'C:\\Windows', 'System32', 'tar.exe')
}

/**
 * prebuild 一开头调（Z8j，复审低 b）：这个副本的预构建文件从此是自己 prebuild 的，删掉检查脚本的记号，
 * 它就不再照缓存换掉（换的话连 resources/moonsage 里的 moonsaged 包一起没了）。
 */
export function forgetCheckCopy(cwd) {
  fs.rmSync(path.join(cwd, CHECK_COPY_MARKER), { force: true })
}

function makeOwnerWritable(dir) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name)
    if (e.isDirectory()) makeOwnerWritable(p)
    else if (e.isFile()) fs.chmodSync(p, fs.statSync(p).mode | 0o200)
  }
}

/**
 * 把 moonsage 仓库 client/macos/package.sh（macOS，tar.gz）或 client/windows/package.sh（Windows，zip）打的包放进
 * dest（src-tauri/resources/moonsage/）：
 * pin.sha256 不为空时整包的 sha256 要等于它；
 * 包里 SHA256SUMS 的 sha256 要等于 pin.sums_sha256，每个文件要对得上 SHA256SUMS；对不上就停，dest 不留（连上一次的也删掉，
 * 免得正式构建带上没核过的那份）。pkg 为空（没给 MOONSAGE_PKG）回 'skipped'，dest 原样不动。
 */
export async function resolveMoonsageBundle({
  pkg,
  pin,
  dest,
  platformArch = 'darwin-arm64',
}) {
  if (!pkg) return 'skipped'
  const required = PKG_FILES[releasePlatform(platformArch)]
  if (!required) throw new Error(`没有 ${platformArch} 的 moonsaged 包`)
  fs.rmSync(dest, { recursive: true, force: true })
  // 钉了整包的 sha256（moonsage-bundle.json 钉了公开发布）就先核整包：包里没列进 SHA256SUMS 的（LICENSES/ 下的许可文本）
  // 只有它管得住。没钉（client_tag 为空，本地用自己打的包）只照 sums_sha256
  if (pin?.sha256)
    requireSha256(fs.readFileSync(pkg), pin.sha256, path.basename(pkg))
  const work = fs.mkdtempSync(path.join(os.tmpdir(), 'moonsage-bundle-'))
  try {
    execFileSync(bsdtar(), ['-xf', pkg, '-C', work])
    const top = fs.readdirSync(work)
    if (top.length !== 1) throw new Error('包里应该只有一个顶层目录')
    const dir = path.join(work, top[0])
    const sums = fs.readFileSync(path.join(dir, 'SHA256SUMS'))
    requireSha256(sums, pin?.sums_sha256, '包里的 SHA256SUMS')
    const listed = new Set()
    for (const line of sums.toString('utf8').split('\n').filter(Boolean)) {
      const m = line.match(/^([0-9a-f]{64}) {2}([A-Za-z0-9._-]+)$/)
      if (!m) throw new Error(`SHA256SUMS 里认不出的一行：${line}`)
      const file = path.join(dir, m[2])
      if (!fs.existsSync(file) || !fs.lstatSync(file).isFile())
        throw new Error(`包里没有 ${m[2]}，或不是普通文件`)
      requireSha256(fs.readFileSync(file), m[1], `包里的 ${m[2]}`)
      listed.add(m[2])
    }
    for (const f of required) {
      if (f !== 'SHA256SUMS' && !listed.has(f))
        throw new Error(`SHA256SUMS 里没有 ${f}`)
    }
    fs.mkdirSync(path.dirname(dest), { recursive: true })
    fs.cpSync(dir, dest, { recursive: true, verbatimSymlinks: true })
    // 包里 LICENSES/ 下有从 Go 模块缓存拷来的只读文件（0444）：tauri 打包签名前要 xattr -cr 整个 App，只读的清不了、打包失败
    makeOwnerWritable(dest)
    return 'ok'
  } catch (e) {
    fs.rmSync(dest, { recursive: true, force: true })
    throw e
  } finally {
    fs.rmSync(work, { recursive: true, force: true })
  }
}
