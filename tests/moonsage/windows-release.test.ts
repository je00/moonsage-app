// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Z9c 出 Windows 包的结构测试（moonsage 仓库 docs/client/z9c-app-windows-方案.md 第三节 WU2、WU6）：
// 改名和撞名（D8、C9）、安装包不碰 Clash Verge（W6）、每一步看退出码（C4）、安装目录钉死（C3）、Windows 的 mihomo 钉版本（C10）。
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'

import { describe, expect, it } from 'vitest'

import {
  ENABLE_LOOPBACK,
  MIHOMO,
  mihomoUrl,
  SIMPLE_SC,
} from '../../scripts/moonsage-prebuild.mjs'

const root = path.resolve(import.meta.dirname, '../..')
const read = (f: string) => fs.readFileSync(path.join(root, f), 'utf8')
const json = (f: string) => JSON.parse(read(f))
const git = (...args: string[]) =>
  execFileSync('git', args, { cwd: root, encoding: 'utf8' })
const CRATE = 'crates/clash-verge-service-ipc'
const NSI = 'src-tauri/packages/windows/installer.nsi'

/** 去掉整行注释（NSIS 用 ; 和 #，Rust 用 //）。 */
const code = (src: string) =>
  src
    .split('\n')
    .filter((l) => !/^\s*(;|#|\/\/)/.test(l))
    .join('\n')

describe('identifier、主程序名（D8、C2）', () => {
  const id = json('src-tauri/tauri.conf.json').identifier

  it('各平台的配置都是 MoonSage 的 identifier', () => {
    expect(id).toBe('io.github.je00.moonsage')
    for (const f of [
      'src-tauri/tauri.windows.conf.json',
      'src-tauri/webview2.x64.json',
      'src-tauri/webview2.arm64.json',
      'src-tauri/webview2.x86.json',
      'src-tauri/tauri.linux.conf.json',
      'src-tauri/tauri.macos.conf.json',
    ]) {
      expect(json(f).identifier ?? id, f).toBe(id)
    }
  })

  it('Windows 的主程序叫 moonsage-app（不和 Clash Verge、命令 moonsage.exe 撞名）', () => {
    for (const f of [
      'src-tauri/tauri.windows.conf.json',
      'src-tauri/webview2.x64.json',
      'src-tauri/webview2.arm64.json',
      'src-tauri/webview2.x86.json',
    ]) {
      expect(json(f).mainBinaryName, f).toBe('moonsage-app')
    }
  })
})

describe('moonsage 模块里 Unix 专用的引入都带条件编译（WA1 结构测试）', () => {
  it('use std::os::unix 紧跟在 Unix、macOS 的 cfg 下面，或在只给 Unix 编的测试模块里', () => {
    const dir = 'src-tauri/src/moonsage'
    const macOnly = [
      'exit_fallback.rs',
      'exit_fallback_tests.rs',
      'tray_probe.rs',
    ]
    const bad: string[] = []
    for (const f of fs.readdirSync(path.join(root, dir))) {
      if (!f.endsWith('.rs') || macOnly.includes(f)) continue
      const lines = read(`${dir}/${f}`).split('\n')
      const testStart = lines.findIndex((l) =>
        /^#\[cfg\(all\(test, (unix|target_os = "macos")\)\)\]/.test(l),
      )
      lines.forEach((l, i) => {
        if (!/^\s*use std::os::unix/.test(l)) return
        if (testStart >= 0 && i > testStart) return
        const prev = lines
          .slice(0, i)
          .reverse()
          .find((x) => x.trim() !== '')
        if (!/#\[cfg\((unix|target_os = "macos"|all\(unix)/.test(prev ?? ''))
          bad.push(`${f}:${i + 1}`)
      })
    }
    expect(bad).toEqual([])
  })
})

describe('安装包不碰 Clash Verge（W6、D8）', () => {
  const nsi = code(read(NSI))

  it('没有 Clash Verge 的进程、服务、数据、开机自启、快捷方式、注册表', () => {
    const hits = [
      'clash_verge_service',
      'clash-verge-service',
      'verge-mihomo-alpha',
      'clash-meta',
      'Clash Verge',
      'clash-verge',
      'io.github.clash',
    ].filter((w) => nsi.includes(w))
    expect(hits).toEqual([])
  })

  it('不按名字杀进程（同机的 Clash Verge 内核也叫 verge-mihomo.exe）', () => {
    expect(nsi).not.toMatch(/KillProcess/)
  })

  it('不改系统的网络设置', () => {
    expect(nsi).not.toMatch(/netsh\s+int/)
  })
})

describe('安装包每一步看退出码（C4、WU2）', () => {
  // NSIS 把行尾反斜杠和下一行拼成一条指令，Pop 紧跟这条指令。
  const nsi = code(read(NSI)).replace(/\\\r?\n\s*/g, '')
  const lines = nsi.split('\n')
  const install = String.raw`!insertmacro RunMoonSage "$INSTDIR\resources\moonsage" "install --pkg-dir $$env:MOONSAGE_NSIS_DIR"`
  const uninstall = String.raw`!insertmacro RunMoonSage "$PROGRAMFILES64\MoonSage\service" "uninstall --yes"`

  it('装卸详情按 UTF-8 读命令的正常和错误输出，给 nsExec 发 Unicode，保留退出码', () => {
    expect(nsi).toContain(install)
    expect(nsi).toContain(uninstall)
    const macro = nsi.match(/!macro RunMoonSage\b[\s\S]*?!macroend/)?.[0] ?? ''
    expect(macro).toContain('nsExec::ExecToLog')
    expect(macro).toContain('[Console]::OutputEncoding = [Text.Encoding]::UTF8')
    expect(macro).toContain(
      '[Console]::OpenStandardOutput(), [Text.Encoding]::Unicode',
    )
    expect(macro).toContain('$$env:MOONSAGE_NSIS_DIR')
    expect(macro).toContain('\\moonsage.exe')
    expect(macro).toContain('2>&1')
    expect(macro).toContain('exit $$LASTEXITCODE')
  })

  it('ExecWait 都把退出码收进寄存器', () => {
    const bad = lines.filter(
      (l) => /^\s*ExecWait\b/.test(l) && !/\$\w+\s*$/.test(l.trim()),
    )
    expect(bad).toEqual([])
  })

  it('nsExec 的调用后面紧跟 Pop 收退出码', () => {
    const bad: string[] = []
    lines.forEach((l, i) => {
      if (/\bnsExec::Exec/.test(l) && !/^\s*Pop\s+\$\w+/.test(lines[i + 1]))
        bad.push(l.trim())
    })
    expect(bad).toEqual([])
  })

  it('装 moonsaged 和特权服务那两步失败就停', () => {
    const nsiAll = read(NSI)
    for (const step of [
      install,
      'moonsage-service-install.exe" --install-service',
    ]) {
      const at = nsiAll.indexOf(step)
      expect(at, step).toBeGreaterThan(0)
      const after = nsiAll.slice(at, at + 600)
      expect(after, step).toMatch(/Abort/)
    }
  })

  it('卸载删特权服务的数据目录（卸载程序自己不删：WA-5 要一字不差）', () => {
    const nsiAll = read(NSI)
    const at = nsiAll.indexOf('moonsage-service-uninstall.exe"')
    expect(at).toBeGreaterThan(0)
    expect(nsiAll.slice(at, at + 900)).toMatch(
      /SetShellVarContext all\s+RMDir \/r "\$APPDATA\\moonsage-service"/,
    )
  })

  it('装 moonsaged、特权服务那两步在写完卸载程序以后（中途停下也卸得掉）', () => {
    const nsiAll = read(NSI)
    const writer = nsiAll.indexOf('WriteUninstaller')
    expect(writer).toBeGreaterThan(0)
    expect(nsiAll.indexOf(install)).toBeGreaterThan(writer)
    expect(nsiAll.indexOf('--install-service')).toBeGreaterThan(writer)
  })

  it('卸载先跑 moonsage.exe uninstall --yes，失败就停', () => {
    const nsiAll = read(NSI)
    const at = nsiAll.indexOf(uninstall)
    expect(at).toBeGreaterThan(0)
    expect(nsiAll.slice(at, at + 600)).toMatch(/Abort/)
  })
})

describe('提权跑的程序不放用户写得了的地方（Z9c 审查低 2）', () => {
  const lines = code(read(NSI)).split('\n')

  it('nsExec 调的程序都写全路径：程序目录、Program Files、系统目录', () => {
    const bad = lines.filter(
      (l) =>
        /\bnsExec::Exec/.test(l) &&
        !/nsExec::\w+\s+'"\$(INSTDIR|PROGRAMFILES64|SYSDIR)\\/.test(l),
    )
    expect(bad).toEqual([])
  })

  it('ExecWait 跑的程序路径带引号（安装目录带空格：不带会按 C:\\Program.exe 那样找，第二轮审查低 3）', () => {
    const bad = lines.filter(
      (l) =>
        /^\s*ExecWait\b/.test(l) &&
        // 注册表里的 UninstallString 自己带引号（安装时写的 "$INSTDIR\uninstall.exe"）
        !/^\s*ExecWait\s+(['`])("|\$R1\1)/.test(l),
    )
    expect(bad).toEqual([])
  })

  it('.setup 用完删：跑完删程序、删目录；卸载在删安装目录前整个清掉（第二轮审查低 3、低 4）', () => {
    const nsi = code(read(NSI))
    const section = (name: string) => {
      const s = nsi.slice(nsi.indexOf(`Section ${name}`))
      return s.slice(0, s.indexOf('SectionEnd'))
    }
    const vc = section('CheckAndInstallVSRuntime')
    expect(vc).toContain('Delete "$INSTDIR\\.setup\\$VC_REDIST_EXE"')
    expect(vc).toContain('RMDir "$INSTDIR\\.setup"')
    const wv = section('WebView2')
    const after = wv.slice(wv.indexOf('ExecWait \'"$6"'))
    expect(after).toMatch(
      /^[^\n]*\n\s*Delete "\$6"\n\s*RMDir "\$INSTDIR\\\.setup"/,
    )
    const un = section('Uninstall')
    const clean = un.indexOf('RMDir /r "$INSTDIR\\.setup"')
    expect(clean).toBeGreaterThan(0)
    expect(clean).toBeLessThan(un.indexOf('RMDir "$INSTDIR"\n'))
  })

  it('下载、解出来再跑的安装程序不放 %TEMP%', () => {
    const bad = lines.filter(
      (l) =>
        /\$TEMP\\/.test(l) &&
        /ExecWait|nsExec|File\s+"\/oname|download|StrCpy \$6/i.test(l),
    )
    expect(bad).toEqual([])
  })
})

describe('卸载撤干净注册表，升级时留着（Z9c 审查低 1、低 8）', () => {
  const lines = code(read(NSI)).split('\n')
  const sec = lines.slice(lines.findIndex((l) => /^Section Uninstall/.test(l)))
  /** 包住第 i 行的最近一个 ${If} 和它下一行。 */
  const guard = (i: number) => {
    let depth = 0
    for (let j = i - 1; j >= 0; j--) {
      if (/^\s*\$\{EndIf\}/.test(sec[j])) depth++
      if (/^\s*\$\{If\}/.test(sec[j])) {
        if (depth === 0) return [sec[j].trim(), sec[j + 1].trim()]
        depth--
      }
    }
    return ['', '']
  }

  it('卸载项只在不是升级时删', () => {
    const at = sec.findIndex((l) =>
      /DeleteRegKey HKLM "\$\{UNINSTKEY\}"/.test(l),
    )
    expect(at).toBeGreaterThan(0)
    expect(guard(at)[0]).toBe('${If} $UpdateMode <> 1')
  })

  it('安装位置、安装语言的键不分勾没勾「删数据」都撤（升级时留着）', () => {
    const at = sec.findIndex((l) =>
      /DeleteRegKey SHCTX "\$\{MANUPRODUCTKEY\}"/.test(l),
    )
    expect(at).toBeGreaterThan(0)
    const [ifLine, next] = guard(at)
    expect(ifLine).toBe('${If} $UpdateMode <> 1')
    expect(next).not.toMatch(/AndIf|DeleteAppDataCheckboxState/)
  })

  it('升级时先卸载那条的目录用钉死的位置，不从注册表取', () => {
    const nsi = code(read(NSI))
    const fn = nsi.slice(nsi.indexOf('Function PageLeaveReinstall'))
    const body = fn.slice(0, fn.indexOf('FunctionEnd'))
    expect(body).not.toMatch(/ReadRegStr \$4 SHCTX "\$\{MANUPRODUCTKEY\}"/)
    expect(body).toMatch(/StrCpy \$4 "\$PROGRAMFILES64\\\$\{PRODUCTNAME\}"/)
  })
})

describe('安装目录钉死（C3）', () => {
  const nsi = code(read(NSI))

  it('没有选目录页', () => {
    expect(nsi).not.toMatch(/MUI_PAGE_DIRECTORY/)
  })

  it('.onInit 最后把 $INSTDIR 设回 Program Files\\MoonSage（挡 /D= 和注册表记的旧位置）', () => {
    const init = nsi.slice(nsi.indexOf('Function .onInit'))
    const body = init.slice(0, init.indexOf('FunctionEnd'))
    const last = body
      .split('\n')
      .filter((l) => /\$INSTDIR/.test(l))
      .pop()
    expect(last).toMatch(
      /StrCpy \$INSTDIR "\$PROGRAMFILES64\\\$\{PRODUCTNAME\}"/,
    )
  })
})

describe('特权服务、App 里没有 Clash Verge 的名字（C9）', () => {
  it('派生的服务：防火墙规则名、服务描述、暂存目录、默认提示', () => {
    const files = git('ls-files', `${CRATE}/src`)
      .split('\n')
      .filter((f) => f.endsWith('.rs'))
    const hits = files.flatMap((f) => {
      const body = code(read(f))
      return [
        'Clash Verge Service',
        'Clash Core',
        'clash-verge-install',
        'Install Clash Verge',
        'pipe\\\\verge-mihomo',
        'verge-mihomo-{',
      ]
        .filter((w) => body.includes(w))
        .map((w) => `${f}: ${w}`)
    })
    expect(hits).toEqual([])
  })

  it('App：内核管道名、开机自启的计划任务不用 Clash Verge 的名字，也不删它的快捷方式', () => {
    const files = [
      'src-tauri/src/utils/dirs.rs',
      'src-tauri/src/utils/schtasks.rs',
      'src-tauri/src/core/autostart.rs',
    ]
    const hits = files.flatMap((f) => {
      const body = code(read(f))
      return [
        'verge-mihomo-sidecar',
        '"Clash Verge',
        'Clash-Verge.lnk',
        'Clash Verge.lnk',
        'clash-verge-task',
      ]
        .filter((w) => body.includes(w))
        .map((w) => `${f}: ${w}`)
    })
    expect(hits).toEqual([])
  })
})

describe('Windows 的 mihomo、enableLoopback 钉版本（C10、D8）', () => {
  it('windows-amd64 钉 v1.19.34，zip 和 exe 两个 sha256', () => {
    expect(MIHOMO.version).toBe('v1.19.34')
    expect(MIHOMO['windows-amd64']).toMatchObject({
      asset: 'mihomo-windows-amd64',
      ext: 'zip',
      member: 'mihomo-windows-amd64.exe',
      archiveSha256:
        'f6b855de8722781caea62686f0301f89625fc558d48c1103ffdd98dad7f7f488',
      binarySha256:
        '3252ed9449c0e904fd07452b18366b90da77e14a5696e567de11d7839d6cf4b6',
    })
    expect(mihomoUrl('win32-x64')).toBe(
      'https://github.com/MetaCubeX/mihomo/releases/download/v1.19.34/mihomo-windows-amd64-v1.19.34.zip',
    )
  })

  it('Linux 的 externalBin 和 Linux 检查的占位文件、prerm 是同一组名字（审查低 5；92 起内核叫 moonsage-mihomo、只出 deb）', () => {
    const bins = (
      json('src-tauri/tauri.linux.conf.json').bundle.externalBin as string[]
    ).map((b) => b.replace('./sidecar/', ''))
    expect(bins).toEqual([
      'moonsage-service',
      'moonsage-service-install',
      'moonsage-service-uninstall',
      'moonsage-mihomo',
    ])
    expect(read('scripts/moonsage-check-linux.sh')).toContain(
      `for b in ${bins.join(' ')}; do`,
    )
    expect(read('src-tauri/packages/linux/moonsage-prerm.sh')).toContain(
      'SERVICE_UNINSTALL=/usr/bin/moonsage-service-uninstall',
    )
  })

  it('windows-arm64 不钉：照实报', () => {
    expect(() => mihomoUrl('win32-arm64')).toThrow(/没钉/)
  })

  it('SimpleSC 插件钉 zip 和 DLL 的 sha256，只认 SimpleSC.dll（审查低 9）', () => {
    expect(SIMPLE_SC.zipSha256).toMatch(/^[0-9a-f]{64}$/)
    expect(SIMPLE_SC.dllSha256).toMatch(/^[0-9a-f]{64}$/)
    const pre = read('scripts/prebuild.mjs')
    const fn = pre.slice(pre.indexOf('const resolvePlugin'))
    const body = fn.slice(0, fn.indexOf('\n}\n'))
    expect(body).toContain('SIMPLE_SC.zipSha256')
    expect(body).toContain('SIMPLE_SC.dllSha256')
    expect(body).not.toMatch(/endsWith\('\.dll'\)/)
    // 第二轮审查低 3：zip、DLL 各核一次（数调用，不数字面：早退判断里也出现 dllSha256）
    expect(body.split('requireSha256(').length - 1).toBe(2)
  })

  it('enableLoopback 钉 sha256，core-hashes 不再算 alpha', () => {
    expect(ENABLE_LOOPBACK.sha256).toBe(
      'f0c328376bd5ae0ef3b0eb19ac1f343c24a9abfe7bc1008d3b2f6ef3573d04d1',
    )
    expect(read('scripts/prebuild.mjs')).not.toMatch(/MIHOMO_ALPHA_SHA256/)
  })

  it('moonsaged 包按平台钉：darwin-arm64、windows-amd64 各一份', () => {
    const pin = json('src-tauri/moonsage-bundle.json')
    for (const k of ['darwin-arm64', 'windows-amd64']) {
      expect(pin[k]?.sums_sha256, k).toMatch(/^[0-9a-f]{64}$/)
    }
  })
})
