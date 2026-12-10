import { execFileSync, execSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import fs from 'node:fs'
import fsp from 'node:fs/promises'
import path from 'node:path'
import zlib from 'node:zlib'

import AdmZip from 'adm-zip'
import { glob } from 'glob'
import { HttpsProxyAgent } from 'https-proxy-agent'

import {
  bundlePin,
  ENABLE_LOOPBACK,
  SIMPLE_SC,
  forgetCheckCopy,
  mihomoPin,
  mihomoUrl,
  requireSha256,
  resolveMoonsageBundle,
  sha256,
  sidecarCoreName,
} from './moonsage-prebuild.mjs'
import { log_debug, log_error, log_info, log_success } from './utils.mjs'

/** Prepares platform resources, caching versions and unchanged files unless `--force` is used. */

const cwd = process.cwd()
const TEMP_DIR = path.join(cwd, 'node_modules/.verge')
const FORCE = process.argv.includes('--force') || process.argv.includes('-f')
const VERSION_CACHE_FILE = path.join(TEMP_DIR, '.version_cache.json')
const HASH_CACHE_FILE = path.join(TEMP_DIR, '.hash_cache.json')

const PLATFORM_MAP = {
  'x86_64-pc-windows-msvc': 'win32',
  'i686-pc-windows-msvc': 'win32',
  'aarch64-pc-windows-msvc': 'win32',
  'x86_64-apple-darwin': 'darwin',
  'aarch64-apple-darwin': 'darwin',
  'x86_64-unknown-linux-gnu': 'linux',
  'i686-unknown-linux-gnu': 'linux',
  'aarch64-unknown-linux-gnu': 'linux',
  'armv7-unknown-linux-gnueabihf': 'linux',
  'riscv64gc-unknown-linux-gnu': 'linux',
  'loongarch64-unknown-linux-gnu': 'linux',
}
const ARCH_MAP = {
  'x86_64-pc-windows-msvc': 'x64',
  'i686-pc-windows-msvc': 'ia32',
  'aarch64-pc-windows-msvc': 'arm64',
  'x86_64-apple-darwin': 'x64',
  'aarch64-apple-darwin': 'arm64',
  'x86_64-unknown-linux-gnu': 'x64',
  'i686-unknown-linux-gnu': 'ia32',
  'aarch64-unknown-linux-gnu': 'arm64',
  'armv7-unknown-linux-gnueabihf': 'arm',
  'riscv64gc-unknown-linux-gnu': 'riscv64',
  'loongarch64-unknown-linux-gnu': 'loong64',
}

const arg1 = process.argv.slice(2)[0]
const arg2 = process.argv.slice(2)[1]
const target = arg1 === '--force' || arg1 === '-f' ? arg2 : arg1
if (process.env.CI && !target) {
  throw new Error('prebuild requires an explicit target triple in CI')
}
const { platform, arch } = target
  ? { platform: PLATFORM_MAP[target], arch: ARCH_MAP[target] }
  : process

const SIDECAR_HOST = target
  ? target
  : execSync('rustc -vV')
      .toString()
      .match(/(?<=host: ).+(?=\s*)/g)[0]

const RESOURCES_DIR = path.join(cwd, 'src-tauri', 'resources')
const SIDECAR_DIR = path.join(cwd, 'src-tauri', 'sidecar')
// Linux service binaries are bundled as externalBin sidecars (see tauri.linux.conf.json)
const SERVICE_DIR = platform === 'linux' ? SIDECAR_DIR : RESOURCES_DIR

// Version cache
async function loadVersionCache() {
  try {
    if (fs.existsSync(VERSION_CACHE_FILE)) {
      const data = await fsp.readFile(VERSION_CACHE_FILE, 'utf-8')
      return JSON.parse(data)
    }
  } catch (err) {
    log_debug('Failed to load version cache:', err.message)
  }
  return {}
}
async function saveVersionCache(cache) {
  try {
    await fsp.mkdir(TEMP_DIR, { recursive: true })
    await fsp.writeFile(VERSION_CACHE_FILE, JSON.stringify(cache, null, 2))
    log_debug('Version cache saved')
  } catch (err) {
    log_debug('Failed to save version cache:', err.message)
  }
}
async function getCachedVersion(key) {
  const cache = await loadVersionCache()
  const cached = cache[key]
  if (cached && Date.now() - cached.timestamp < 3600000) {
    log_info(`Using cached version for ${key}: ${cached.version}`)
    return cached.version
  }
  return null
}
async function setCachedVersion(key, version) {
  const cache = await loadVersionCache()
  cache[key] = { version, timestamp: Date.now() }
  await saveVersionCache(cache)
}

// File hash cache
async function calculateFileHash(filePath) {
  try {
    const fileBuffer = await fsp.readFile(filePath)
    const hashSum = createHash('sha256')
    hashSum.update(fileBuffer)
    return hashSum.digest('hex')
  } catch (ignoreErr) {
    return null
  }
}
async function loadHashCache() {
  try {
    if (fs.existsSync(HASH_CACHE_FILE)) {
      const data = await fsp.readFile(HASH_CACHE_FILE, 'utf-8')
      return JSON.parse(data)
    }
  } catch (err) {
    log_debug('Failed to load hash cache:', err.message)
  }
  return {}
}
async function saveHashCache(cache) {
  try {
    await fsp.mkdir(TEMP_DIR, { recursive: true })
    await fsp.writeFile(HASH_CACHE_FILE, JSON.stringify(cache, null, 2))
    log_debug('Hash cache saved')
  } catch (err) {
    log_debug('Failed to save hash cache:', err.message)
  }
}
async function hasFileChanged(filePath, targetPath) {
  if (FORCE) return true
  if (!fs.existsSync(targetPath)) return true
  const hashCache = await loadHashCache()
  const sourceHash = await calculateFileHash(filePath)
  const targetHash = await calculateFileHash(targetPath)
  if (!sourceHash || !targetHash) return true
  const cacheKey = targetPath
  const cachedHash = hashCache[cacheKey]
  if (cachedHash === sourceHash && sourceHash === targetHash) {
    return false
  }
  return true
}
async function updateHashCache(targetPath) {
  const hashCache = await loadHashCache()
  const hash = await calculateFileHash(targetPath)
  if (hash) {
    hashCache[targetPath] = hash
    await saveHashCache(hashCache)
  }
}

// Mihomo：MoonSage 钉住的正式版（版本和 sha256 在 moonsage-prebuild.mjs），不问 latest，不带 alpha（Z8g 方案第一节 5）
// Linux 上叫 moonsage-mihomo（92 E6，sidecarCoreName）
const MIHOMO_SIDECAR = path.join(
  SIDECAR_DIR,
  `${sidecarCoreName(platform)}-${SIDECAR_HOST}${platform === 'win32' ? '.exe' : ''}`,
)

async function resolveMihomo() {
  const pin = mihomoPin(`${platform}-${arch}`)
  if (
    !FORCE &&
    fs.existsSync(MIHOMO_SIDECAR) &&
    sha256(await fsp.readFile(MIHOMO_SIDECAR)) === pin.binarySha256
  ) {
    log_success('"verge-mihomo" already exists and matches the pin')
    return
  }
  const url = mihomoUrl(`${platform}-${arch}`)
  const tempDir = path.join(TEMP_DIR, 'verge-mihomo')
  const archive = path.join(tempDir, path.basename(url))
  try {
    await downloadFile(url, archive)
    const packed = await fsp.readFile(archive)
    requireSha256(
      packed,
      pin.archiveSha256,
      `mihomo 压缩包 ${path.basename(url)}`,
    )
    // gz 是单个二进制压的；zip（Windows）里取钉住的那个文件（Z9c）
    const bin =
      pin.ext === 'zip'
        ? new AdmZip(packed).getEntry(pin.member)?.getData()
        : zlib.gunzipSync(packed)
    if (!bin) throw new Error(`mihomo 压缩包里没有 ${pin.member}`)
    requireSha256(bin, pin.binarySha256, 'mihomo 二进制')
    await fsp.mkdir(SIDECAR_DIR, { recursive: true })
    await fsp.writeFile(MIHOMO_SIDECAR, bin, { mode: 0o755 })
    log_success(`mihomo pinned: ${url}`)
  } catch (err) {
    await fsp.rm(MIHOMO_SIDECAR, { force: true })
    throw err
  } finally {
    await fsp.rm(tempDir, { recursive: true, force: true })
  }
}

async function downloadFile(url, outPath) {
  const options = {}
  const httpProxy =
    process.env.HTTP_PROXY ||
    process.env.http_proxy ||
    process.env.HTTPS_PROXY ||
    process.env.https_proxy
  if (httpProxy) options.agent = new HttpsProxyAgent(httpProxy)

  const response = await fetch(url, {
    ...options,
    method: 'GET',
    headers: { 'Content-Type': 'application/octet-stream' },
  })
  if (!response.ok) {
    const body = await response.text().catch(() => '')
    await fsp.mkdir(path.dirname(outPath), { recursive: true })
    await fsp.writeFile(outPath, body)
    throw new Error(`Failed to download ${url}: status ${response.status}`)
  }

  const buf = Buffer.from(await response.arrayBuffer())
  await fsp.mkdir(path.dirname(outPath), { recursive: true })

  if (url.endsWith('.gz') || url.endsWith('.tgz')) {
    if (!(buf[0] === 0x1f && buf[1] === 0x8b)) {
      await fsp.writeFile(outPath, buf)
      throw new Error(
        `Downloaded file for ${url} is not a valid gzip (magic mismatch).`,
      )
    }
  } else if (url.endsWith('.zip')) {
    if (!(buf[0] === 0x50 && buf[1] === 0x4b)) {
      await fsp.writeFile(outPath, buf)
      throw new Error(
        `Downloaded file for ${url} is not a valid zip (magic mismatch).`,
      )
    }
  }

  await fsp.writeFile(outPath, buf)
  log_success(`download finished: ${url}`)
}

async function resolveResource(binInfo) {
  const { file, downloadURL, localPath, dir } = binInfo
  const baseDir = dir ?? RESOURCES_DIR
  const targetPath = path.join(baseDir, file)

  if (!FORCE && fs.existsSync(targetPath) && !downloadURL && !localPath) {
    log_success(`"${file}" already exists, skipping`)
    return
  }

  if (downloadURL) {
    if (!FORCE && fs.existsSync(targetPath)) {
      log_success(`"${file}" already exists, skipping download`)
      return
    }
    await fsp.mkdir(baseDir, { recursive: true })
    await downloadFile(downloadURL, targetPath)
    await updateHashCache(targetPath)
  }

  if (localPath) {
    if (!(await hasFileChanged(localPath, targetPath))) {
      return
    }
    await fsp.mkdir(baseDir, { recursive: true })
    await fsp.copyFile(localPath, targetPath)
    await updateHashCache(targetPath)
    log_success(`Copied file: ${file}`)
  }

  log_success(`${file} finished`)
}

// Windows NSIS plugin
// MoonSage（Z9c 审查低 9）：zip 和 DLL 都钉 sha256（数在 moonsage-prebuild.mjs 的 SIMPLE_SC），不对就停；只认 SimpleSC.dll
const resolvePlugin = async () => {
  const url = SIMPLE_SC.url
  const tempDir = path.join(TEMP_DIR, 'SimpleSC')
  const tempZip = path.join(
    tempDir,
    'NSIS_Simple_Service_Plugin_Unicode_1.30.zip',
  )
  const tempDll = path.join(tempDir, 'SimpleSC.dll')
  const pluginDir = path.join(process.env.APPDATA || '', 'Local/NSIS')
  const pluginPath = path.join(pluginDir, 'SimpleSC.dll')
  await fsp.mkdir(pluginDir, { recursive: true })
  await fsp.mkdir(tempDir, { recursive: true })
  if (
    !FORCE &&
    fs.existsSync(pluginPath) &&
    sha256(await fsp.readFile(pluginPath)) === SIMPLE_SC.dllSha256
  ) {
    log_success('"SimpleSC.dll" already exists and matches the pin')
    return
  }
  try {
    await downloadFile(url, tempZip)
    requireSha256(
      await fsp.readFile(tempZip),
      SIMPLE_SC.zipSha256,
      'NSIS_Simple_Service_Plugin_Unicode_1.30.zip',
    )
    const zip = new AdmZip(tempZip)
    zip
      .getEntries()
      .forEach((entry) => void log_debug(`"SimpleSC" entry`, entry.entryName))
    zip.extractAllTo(tempDir, true)
    if (!fs.existsSync(tempDll)) {
      throw new Error('SimpleSC.dll not found in zip')
    }
    requireSha256(
      await fsp.readFile(tempDll),
      SIMPLE_SC.dllSha256,
      'SimpleSC.dll',
    )
    await fsp.cp(tempDll, pluginPath, { recursive: true, force: true })
    log_success(`unzip finished: "SimpleSC"`)
  } finally {
    await fsp.rm(tempDir, { recursive: true, force: true })
  }
}

// Service executable permissions
const resolveServicePermission = async () => {
  const serviceExecutables = ['moonsage-service*']
  const hashCache = await loadHashCache()
  let hasChanges = false

  for (const f of serviceExecutables) {
    const files = glob.sync(path.join(SERVICE_DIR, f))
    for (const filePath of files) {
      if (fs.existsSync(filePath)) {
        const currentHash = await calculateFileHash(filePath)
        const cacheKey = `${filePath}_chmod`
        if (!FORCE && hashCache[cacheKey] === currentHash) {
          continue
        }
        try {
          execSync(`chmod 755 ${filePath}`)
          log_success(`chmod finished: "${filePath}"`)
        } catch (e) {
          log_error(`chmod failed for ${filePath}:`, e.message)
        }
        hashCache[cacheKey] = currentHash
        hasChanges = true
      }
    }
  }

  if (hasChanges) {
    await saveHashCache(hashCache)
  }
}

// Other resources
// MoonSage：特权服务派生进本仓库（crates/clash-verge-service-ipc），改了名，只从源码编（Z8g 方案第一节 1、3）
const SERVICE_BINARIES = [
  'moonsage-service',
  'moonsage-service-install',
  'moonsage-service-uninstall',
]

function serviceFileInfo(name) {
  const ext = platform === 'win32' ? '.exe' : ''
  const suffix = platform === 'linux' ? `-${SIDECAR_HOST}` : ''
  return {
    sourceFile: `${name}${ext}`,
    targetFile: `${name}${suffix}${ext}`,
  }
}

async function resolveServiceBundle() {
  const files = SERVICE_BINARIES.map((name) => {
    const info = serviceFileInfo(name)
    return {
      ...info,
      targetPath: path.join(SERVICE_DIR, info.targetFile),
    }
  })

  const cargoManifest = await fsp.readFile(
    path.join(cwd, 'src-tauri', 'Cargo.toml'),
    'utf8',
  )
  const serviceDependency = cargoManifest
    .split(/\r?\n/)
    .find((line) => line.trimStart().startsWith('clash_verge_service_ipc ='))
  const sourcePath = serviceDependency?.match(/\bpath\s*=\s*"([^"]+)"/)?.[1]
  if (!sourcePath) {
    throw new Error(
      'clash_verge_service_ipc 要是 path 依赖（crates/clash-verge-service-ipc），特权服务只从源码编',
    )
  }
  const manifest = path.resolve(cwd, 'src-tauri', sourcePath, 'Cargo.toml')
  const targetDirectory = path.join(cwd, 'target', 'bundled-service')
  execFileSync(
    'cargo',
    [
      'build',
      '--manifest-path',
      manifest,
      '--target-dir',
      targetDirectory,
      '--target',
      SIDECAR_HOST,
      '--release',
      '--locked',
      '--features',
      'standalone,client',
      '--bins',
    ],
    { stdio: 'inherit' },
  )
  await fsp.mkdir(SERVICE_DIR, { recursive: true })
  for (const { sourceFile, targetPath } of files) {
    await fsp.copyFile(
      path.join(targetDirectory, SIDECAR_HOST, 'release', sourceFile),
      targetPath,
    )
    if (platform !== 'win32') await fsp.chmod(targetPath, 0o755)
    await updateHashCache(targetPath)
  }
}

/// The NSIS installer publishes the bundled cores into the service's approved directory and must
/// attest exactly the bytes it unpacked. The digests are computed here, where the sidecars land,
/// and reach installer.nsi through the installerHooks include (see tauri.windows.conf.json).
const CORE_HASHES_NSH = path.join(
  cwd,
  'src-tauri',
  'packages',
  'windows',
  'core-hashes.nsh',
)
async function resolveCoreHashes() {
  const lines = []
  // MoonSage：只带正式版，不带 alpha（D8）
  for (const [define, name] of [['MIHOMO_SHA256', 'verge-mihomo']]) {
    const sidecar = path.join(SIDECAR_DIR, `${name}-${SIDECAR_HOST}.exe`)
    const digest = createHash('sha256')
      .update(await fsp.readFile(sidecar))
      .digest('hex')
    lines.push(`!define ${define} "${digest}"`)
  }
  await fsp.writeFile(CORE_HASHES_NSH, `${lines.join('\n')}\n`)
  log_success(`Generated ${CORE_HASHES_NSH}`)
}

const resolveMmdb = () =>
  resolveResource({
    file: 'Country.mmdb',
    downloadURL: `https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb`,
  })
const resolveASNMmdb = () =>
  resolveResource({
    file: 'ASN.mmdb',
    downloadURL: `https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/GeoLite2-ASN.mmdb`,
  })
const resolveGeosite = () =>
  resolveResource({
    file: 'geosite.dat',
    downloadURL: `https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat`,
  })
const resolveGeoIP = () =>
  resolveResource({
    file: 'geoip.dat',
    downloadURL: `https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geoip.dat`,
  })
// MoonSage（Z9c，D8）：钉 sha256（地址和数在 moonsage-prebuild.mjs 的 ENABLE_LOOPBACK），不对就删掉、停
const resolveEnableLoopback = async () => {
  const target = path.join(RESOURCES_DIR, 'enableLoopback.exe')
  if (
    fs.existsSync(target) &&
    sha256(await fsp.readFile(target)) === ENABLE_LOOPBACK.sha256
  ) {
    log_success('"enableLoopback.exe" already exists and matches the pin')
    return
  }
  try {
    await downloadFile(ENABLE_LOOPBACK.url, target)
    requireSha256(
      await fsp.readFile(target),
      ENABLE_LOOPBACK.sha256,
      'enableLoopback.exe',
    )
  } catch (err) {
    await fsp.rm(target, { force: true })
    throw err
  }
}

// MoonSage：App 带的 moonsaged（Z8g 方案第一节 6）。包由 moonsage 仓库 client/macos/package.sh（macOS）、
// client/windows/package.sh（Windows，Z9c）打，路径给 MOONSAGE_PKG；照 src-tauri/moonsage-bundle.json 里这个平台钉的数
// 核过才放进 resources/moonsage/。
// 没给就跳过：开发构建可以不带，正式构建在 build.rs 拦。
const resolveMoonsage = async () => {
  const pins = JSON.parse(
    await fsp.readFile(
      path.join(cwd, 'src-tauri', 'moonsage-bundle.json'),
      'utf8',
    ),
  )
  const platformArch = `${platform}-${arch}`
  const pin = bundlePin(pins, platformArch)
  const got = await resolveMoonsageBundle({
    pkg: process.env.MOONSAGE_PKG ?? '',
    pin,
    dest: path.join(RESOURCES_DIR, 'moonsage'),
    platformArch,
  })
  if (got === 'skipped')
    log_info(
      'MOONSAGE_PKG 没给：App 不带 moonsaged（开发构建可以，正式构建会在 build.rs 停下）',
    )
  else log_success(`moonsaged ${pin.version} bundled`)
}

const resolveSetDnsScript = () =>
  resolveResource({
    file: 'set_dns.sh',
    localPath: path.join(cwd, 'scripts/set_dns.sh'),
  })
const resolveUnSetDnsScript = () =>
  resolveResource({
    file: 'unset_dns.sh',
    localPath: path.join(cwd, 'scripts/unset_dns.sh'),
  })

const tasks = [
  { name: 'verge-mihomo', func: resolveMihomo, retry: 5 },
  // After both sidecar tasks: it hashes what they downloaded.
  { name: 'core_hashes', func: resolveCoreHashes, retry: 1, winOnly: true },
  { name: 'plugin', func: resolvePlugin, retry: 5, winOnly: true },
  { name: 'service', func: resolveServiceBundle, retry: 5 },
  { name: 'mmdb', func: resolveMmdb, retry: 5 },
  { name: 'asn_mmdb', func: resolveASNMmdb, retry: 5 },
  { name: 'geosite', func: resolveGeosite, retry: 5 },
  { name: 'geoip', func: resolveGeoIP, retry: 5 },
  {
    name: 'enableLoopback',
    func: resolveEnableLoopback,
    retry: 5,
    winOnly: true,
  },
  {
    name: 'service_chmod',
    func: resolveServicePermission,
    retry: 5,
    unixOnly: platform === 'linux' || platform === 'darwin',
  },
  // macOS、Windows（Z9c）、Linux（92）都带 moonsaged
  {
    name: 'moonsage',
    func: resolveMoonsage,
    retry: 1,
  },
  {
    name: 'set_dns_script',
    func: resolveSetDnsScript,
    retry: 5,
    macosOnly: true,
  },
  {
    name: 'unset_dns_script',
    func: resolveUnSetDnsScript,
    retry: 5,
    macosOnly: true,
  },
]

async function runTask() {
  const task = tasks.shift()
  if (!task) return
  if (task.unixOnly && platform === 'win32') return runTask()
  if (task.desktopOnly && platform === 'linux') return runTask()
  if (task.winOnly && platform !== 'win32') return runTask()
  if (task.macosOnly && platform !== 'darwin') return runTask()
  if (task.linuxOnly && platform !== 'linux') return runTask()

  for (let i = 0; i < task.retry; i++) {
    try {
      await task.func()
      break
    } catch (err) {
      log_error(`task::${task.name} try ${i} ==`, err.message)
      if (i === task.retry - 1) throw err
    }
  }
  return runTask()
}

// MoonSage（Z8j）：自己跑了 prebuild，检查脚本就别再照它的缓存换这个副本的预构建文件
forgetCheckCopy(cwd)
runTask()
