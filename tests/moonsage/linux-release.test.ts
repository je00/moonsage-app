// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。92 出 Linux 包的结构测试（moonsage 仓库 docs/client/linux-desktop-方案.md E3、E4、E6、E7，B1、B2 的离线部分）：
// 和 Clash Verge 的 deb 并存不撞（不 conflicts/replaces、主程序和内核改名、scheme）、只出 deb（oss-ci-release-signing 起
// amd64、arm64 两种）、Depends 补全、polkit 的三个动作、prebuild 钉 linux-amd64 和 linux-arm64、检查脚本有 Linux 段。
import fs from 'node:fs'
import path from 'node:path'

import { describe, expect, it } from 'vitest'

import {
  MIHOMO,
  mihomoUrl,
  sidecarCoreName,
} from '../../scripts/moonsage-prebuild.mjs'

const root = path.resolve(import.meta.dirname, '../..')
const read = (f: string) => fs.readFileSync(path.join(root, f), 'utf8')
const json = (f: string) => JSON.parse(read(f))
const LINUX = 'src-tauri/tauri.linux.conf.json'
const POLICY = 'src-tauri/packages/linux/io.github.je00.moonsage.policy'

describe('deb 和 Clash Verge 的并存（E6）', () => {
  const conf = json(LINUX)
  const deb = conf.bundle.linux.deb

  it('不 provides、conflicts、replaces clash-verge：装 MoonSage 不卸 Clash Verge', () => {
    for (const k of ['provides', 'conflicts', 'replaces', 'breaks'])
      expect(deb[k], k).toBeUndefined()
    expect(JSON.stringify(conf)).not.toMatch(/clash-verge(?!-)/)
  })

  it('主程序叫 moonsage-app（不设就装成 /usr/bin/clash-verge，和 Verge 撞）', () => {
    expect(conf.mainBinaryName).toBe('moonsage-app')
  })

  it('内核在 Linux 上叫 moonsage-mihomo（两个包都往 /usr/bin/verge-mihomo 放，dpkg 报文件冲突）', () => {
    expect(conf.bundle.externalBin).toEqual([
      './sidecar/moonsage-service',
      './sidecar/moonsage-service-install',
      './sidecar/moonsage-service-uninstall',
      './sidecar/moonsage-mihomo',
    ])
    expect(sidecarCoreName('linux')).toBe('moonsage-mihomo')
    expect(sidecarCoreName('darwin')).toBe('verge-mihomo')
    expect(sidecarCoreName('win32')).toBe('verge-mihomo')
  })

  it('desktop 模板是自己的，scheme 是 moonsage', () => {
    const desktop = read(deb.desktopTemplate.replace('./', 'src-tauri/'))
    expect(desktop).toContain('MimeType=x-scheme-handler/moonsage;')
    expect(desktop).not.toMatch(/clash/i)
    const init = read('src-tauri/src/utils/init.rs')
    expect(init).toContain('const DEEP_LINK_SCHEMES: &[&str] = &["moonsage"];')
    expect(init).toContain('const DESKTOP_FILE: &str = "MoonSage.desktop";')
  })
})

describe('只出 deb、Depends 补全（E7）', () => {
  const conf = json(LINUX)
  const deb = conf.bundle.linux.deb

  it('只出 deb，不出 rpm', () => {
    expect(conf.bundle.targets).toEqual(['deb'])
    expect(conf.bundle.linux.rpm).toBeUndefined()
  })

  it('Depends：webkit、gtk、托盘、pkexec（Ubuntu 24.04 上是单独的包）、nftables（断网保护）', () => {
    for (const d of [
      'libwebkit2gtk-4.1-0',
      'libgtk-3-0',
      'libayatana-appindicator3-1',
      'pkexec',
      'nftables',
    ])
      expect(deb.depends, d).toContain(d)
  })

  it('维护脚本是自己的三份：prerm 按 $1 分、postinst 只 daemon-reload、postrm 只在 purge 时清状态目录', () => {
    expect(deb.preRemoveScript).toBe('./packages/linux/moonsage-prerm.sh')
    expect(deb.postInstallScript).toBe('./packages/linux/moonsage-postinst.sh')
    // 92 审查低 8
    expect(deb.postRemoveScript).toBe('./packages/linux/moonsage-postrm.sh')
    for (const f of ['moonsage-prerm.sh', 'moonsage-postrm.sh']) {
      const sh = read(`src-tauri/packages/linux/${f}`)
      expect(sh, f).toMatch(/^#!\/bin\/sh\n/)
      expect(sh, f).toContain('case "${1:-}" in')
    }
    const postrm = read('src-tauri/packages/linux/moonsage-postrm.sh')
    expect(postrm).toContain('STATE=/var/lib/moonsage-service\n')
    expect(postrm).toContain('"$RM" -rf --one-file-system "$STATE"')
  })

  it('polkit 动作文件装到 /usr/share/polkit-1/actions/', () => {
    expect(deb.files).toEqual({
      '/usr/share/polkit-1/actions/io.github.je00.moonsage.policy':
        './packages/linux/io.github.je00.moonsage.policy',
    })
  })
})

describe('deb 的包名（E11 的 apt remove moonsage）', () => {
  it('打包脚本把 Tauri 推的 moon-sage 改成 moonsage，只改 control', () => {
    const sh = read('scripts/moonsage-linux-deb.sh')
    expect(sh).toContain("sed -i 's/^Package: .*/Package: moonsage/'")
    expect(sh).toContain('pnpm tauri build --target "$T" --bundles deb')
    expect(sh).toContain('MOONSAGE_PKG="$pkg" pnpm prebuild "$T"')
    // oss-ci-release-signing：目标和包的架构按这台机器取，发布流水线在 ubuntu-24.04、ubuntu-24.04-arm 上各跑一次
    expect(sh).toContain('arch=$(dpkg --print-architecture)')
    expect(sh).toContain('amd64) T=x86_64-unknown-linux-gnu ;;')
    expect(sh).toContain('arm64) T=aarch64-unknown-linux-gnu ;;')
    expect(sh).toContain('/release/bundle/deb/"*_"$arch".deb)')
    // 产品名不能改：/usr/lib/MoonSage/resources/ 是 desktop-setup 写死的
    expect(json('src-tauri/tauri.conf.json').productName).toBe('MoonSage')
  })
})

describe('polkit 的三个动作（E3）', () => {
  const policy = read(POLICY)
  const actions = [
    ...policy.matchAll(/<action id="([^"]+)">([\s\S]*?)<\/action>/g),
  ]

  it('更新和设置各认一个固定子命令，run 认装好的命令行', () => {
    expect(actions.map((a) => a[1])).toEqual([
      'io.github.je00.moonsage.update',
      'io.github.je00.moonsage.setup',
      'io.github.je00.moonsage.run',
    ])
    for (const [i, cmd] of ['desktop-update', 'desktop-setup'].entries()) {
      expect(actions[i][2]).toContain(
        '<annotate key="org.freedesktop.policykit.exec.path">/usr/lib/MoonSage/resources/moonsage/moonsage</annotate>',
      )
      expect(actions[i][2]).toContain(
        `<annotate key="org.freedesktop.policykit.exec.argv1">${cmd}</annotate>`,
      )
    }
    expect(actions[2][2]).toContain(
      '<annotate key="org.freedesktop.policykit.exec.path">/usr/local/bin/moonsage</annotate>',
    )
  })

  it('三档都是 auth_admin（每次都要密码，不用 _keep），文案带这次要跑的整条命令', () => {
    for (const [, id, body] of actions) {
      for (const k of ['allow_any', 'allow_inactive', 'allow_active'])
        expect(body, `${id} ${k}`).toContain(`<${k}>auth_admin</${k}>`)
      expect(body, id).not.toContain('auth_admin_keep')
      expect(body, id).toMatch(
        /<message xml:lang="zh_CN">[^<]*\$\(command_line\)<\/message>/,
      )
      expect(body, id).toMatch(/<message>[^<]*\$\(command_line\)<\/message>/)
    }
  })

  it('不带放行任何人的 .rules', () => {
    expect(
      fs.readdirSync(path.join(root, 'src-tauri/packages/linux')),
    ).not.toContainEqual(expect.stringMatching(/\.rules$/))
  })
})

describe('prebuild 钉 linux-amd64、linux-arm64（E7、oss-ci-release-signing）', () => {
  it('mihomo 的 linux-amd64 钉了版本和两个 sha256（照上游用 amd64-v2 那份），地址按版本拼', () => {
    const pin = MIHOMO['linux-amd64']
    expect(pin.asset).toBe('mihomo-linux-amd64-v2')
    expect(pin.archiveSha256).toMatch(/^[0-9a-f]{64}$/)
    expect(pin.binarySha256).toMatch(/^[0-9a-f]{64}$/)
    expect(mihomoUrl('linux-x64')).toBe(
      `https://github.com/MetaCubeX/mihomo/releases/download/${MIHOMO.version}/mihomo-linux-amd64-v2-${MIHOMO.version}.gz`,
    )
  })

  it('mihomo 的 linux-arm64 钉了版本和两个 sha256', () => {
    const pin = MIHOMO['linux-arm64']
    expect(pin.asset).toBe('mihomo-linux-arm64')
    expect(pin.archiveSha256).toMatch(/^[0-9a-f]{64}$/)
    expect(pin.binarySha256).toMatch(/^[0-9a-f]{64}$/)
  })

  it('build.rs 认 linux-amd64、linux-arm64 两个键', () => {
    const rs = read('src-tauri/build.rs')
    expect(rs).toContain('(Ok("linux"), Ok("x86_64")) => Some("linux-amd64")')
    expect(rs).toContain('(Ok("linux"), Ok("aarch64")) => Some("linux-arm64")')
  })

  it('检查脚本有 Linux 段：送 moonsage-build 跑 check、clippy、cargo test --lib', () => {
    const sh = read('scripts/moonsage-check.sh')
    expect(sh).toContain('moonsage-build')
    expect(sh).toContain('scripts/moonsage-check-linux.sh')
    const lx = read('scripts/moonsage-check-linux.sh')
    expect(lx).toContain('T=x86_64-unknown-linux-gnu')
    for (const w of ['cargo clippy --all-targets', 'cargo test --lib'])
      expect(lx).toContain(w)
  })
})
