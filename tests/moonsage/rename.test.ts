// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。改名的结构测试：Z8c 方案 验收题 A6。
import fs from 'node:fs'
import path from 'node:path'

import { describe, expect, it } from 'vitest'

const root = path.resolve(import.meta.dirname, '../..')
const read = (p: string) => fs.readFileSync(path.join(root, p), 'utf8')
const json = (p: string) => JSON.parse(read(p))

// 文案里允许出现上游名字的地方：关于页那段致谢（GPL 要写清从哪派生）。
// 关于页致谢；从 Clash Verge 迁过来那几句（Z8g）得写出它的名字，用户才知道说的是哪个 App
const CREDIT_KEYS = /^moonsage\.(about|migrate)\./

function strings(
  value: unknown,
  prefix: string,
  out: [string, string][],
): [string, string][] {
  if (typeof value === 'string') out.push([prefix, value])
  else if (value && typeof value === 'object')
    for (const [k, v] of Object.entries(value))
      strings(v, prefix ? `${prefix}.${k}` : k, out)
  return out
}

describe('改名（A6）', () => {
  it('tauri.conf.json：产品名、identifier、自动更新只走自己的发布页、深链只有 moonsage', () => {
    const c = json('src-tauri/tauri.conf.json')
    expect(c.productName).toBe('MoonSage')
    expect(c.identifier).toBe('io.github.je00.moonsage')
    expect(c.bundle.createUpdaterArtifacts).toBe(false)
    // oss-ci-release-signing：更新清单只从 je00/moonsage-app 的发布页取（镜像构建时叠、运行时设置里加），清单里的版本要签进更新包
    expect(c.plugins.updater.endpoints).toEqual([
      'https://github.com/je00/moonsage-app/releases/latest/download/latest.json',
    ])
    expect(c.plugins.updater.requireSignedVersion).toBe(true)
    expect(c.plugins['deep-link'].desktop.schemes).toEqual(['moonsage'])
  })

  // 独立审查 11-17：更新的公钥不能还是上游的，换成一把私钥已经销毁的作废钥匙，谁也签不出能装上的更新
  // Windows 固定 WebView2 的三份配置也带公钥，合上游时会跟着回来
  it('更新签名的公钥不是上游那把', () => {
    for (const f of [
      'src-tauri/tauri.conf.json',
      'src-tauri/webview2.x64.json',
      'src-tauri/webview2.arm64.json',
      'src-tauri/webview2.x86.json',
    ]) {
      const c = json(f)
      const key = Buffer.from(c.plugins.updater.pubkey, 'base64').toString()
      expect(key, f).toMatch(
        /^untrusted comment: minisign public key: [0-9A-F]{16}\n/,
      )
      expect(key, f).not.toContain('D28C2F0BBEF9BDDF')
      // 11-17 那把作废钥匙换成发布用的这把（oss-ci-release-signing，私钥在环境 update-signing）
      expect(key, f).toContain('minisign public key: 1551549E6EB0E5F2\n')
    }
  })

  it('tauri.macos.conf.json 和主配置一致', () => {
    const c = json('src-tauri/tauri.macos.conf.json')
    expect(c.productName).toBe('MoonSage')
    expect(c.identifier).toBe('io.github.je00.moonsage')
  })

  it('数据目录和 Clash Verge 分开，开发版另一个', () => {
    const s = read('src-tauri/src/utils/dirs.rs')
    expect(s).toContain('pub static APP_ID: &str = "io.github.je00.moonsage";')
    expect(s).toContain(
      'pub static APP_ID: &str = "io.github.je00.moonsage.dev";',
    )
    expect(s).toContain('pub static BACKUP_DIR: &str = "moonsage-backup";')
    // 上游测试里的示例路径（dirs.rs 末尾）不算：只核 APP_ID 那两行
    expect(s).not.toMatch(/APP_ID: &str = "io\.github\.clash/)
    expect(read('scripts/dev.mjs')).not.toContain(
      'io.github.clash-verge-rev.clash-verge-rev.dev',
    )
  })

  it('自动检查更新默认关', () => {
    expect(read('src-tauri/src/config/verge.rs')).toMatch(
      /auto_check_update: Some\(false\)/,
    )
  })

  it('窗口标题、托盘提示是 MoonSage', () => {
    expect(read('src/index.html')).toContain('<title>MoonSage</title>')
    expect(read('src-tauri/src/utils/resolve/window.rs')).toContain(
      '.title("MoonSage")',
    )
    expect(read('src-tauri/src/lib.rs')).toContain('set_title("MoonSage")')
    expect(read('src-tauri/src/core/tray/mod.rs')).not.toContain(
      '"Clash Verge {}',
    )
  })

  it('zh、zhtw、en 里除了关于页致谢、迁移那几句，没有 Clash Verge', () => {
    const hits: string[] = []
    for (const lang of ['zh', 'zhtw', 'en']) {
      const dir = path.join(root, 'src/locales', lang)
      for (const f of fs.readdirSync(dir).filter((f) => f.endsWith('.json'))) {
        const ns = f.replace(/\.json$/, '')
        for (const [k, v] of strings(json(`src/locales/${lang}/${f}`), '', []))
          if (v.includes('Clash Verge') && !CREDIT_KEYS.test(`${ns}.${k}`))
            hits.push(`${lang}/${f} ${k}`)
      }
    }
    expect(hits).toEqual([])
  })
})
