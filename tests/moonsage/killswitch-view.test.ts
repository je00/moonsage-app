// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。断网保护界面的验收题 H3–H5（Z8h 方案）：每份 Z8b 金样本（客户端线 bcb5ec4）
// 一行，核一句话、开关、现状几行、提醒和例外表。放在 tests/ 下：要读 src-tauri 里 Go 出的样本。
import fs from 'node:fs'
import path from 'node:path'

import i18next from 'i18next'
import { beforeAll, describe, expect, it } from 'vitest'

import type { IntranetSnapshot } from '@/components/intranet/intranet-view'
import {
  checkAllow,
  describeKillswitch,
  exceptionRows,
  needsServiceFirst,
  normalizeDomain,
  type CoreRun,
  type KillswitchStatus,
} from '@/components/moonsage/killswitch/killswitch-view'
import zh from '@/locales/zh/moonsage.json'

// 样本里的「现在」：Go golden_test.go 的 t0，2026-11-17T09:31:00Z
const T0 = Date.parse('2026-11-17T09:31:00Z')

// Rust 端把 Go 的时刻换成毫秒、零值换成 null（ctl.rs 的 go_time），这里照做一遍
const TIME_FIELDS = [
  'started',
  'down_since',
  'tcp_since',
  'next_try',
  'lock_until',
  'last_switch',
  'handshake',
  'since',
  'link_since',
  'checked',
  'reported',
  'profile_refreshed',
  'profile_failed',
  'last_rx',
  'paused_until',
  'resolved',
]

function goTimes(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(goTimes)
  if (v && typeof v === 'object') {
    const out: Record<string, unknown> = {}
    for (const [k, x] of Object.entries(v)) {
      out[k] =
        TIME_FIELDS.includes(k) && typeof x === 'string'
          ? x.startsWith('0001-01-01')
            ? null
            : Date.parse(x)
          : goTimes(x)
    }
    return out
  }
  return v
}

function read(name: string): Record<string, unknown> {
  return goTimes(
    JSON.parse(
      fs.readFileSync(
        path.resolve(
          import.meta.dirname,
          '../../src-tauri/src/moonsage/testdata',
          name,
        ),
        'utf8',
      ),
    ),
  ) as Record<string, unknown>
}

function statusSnap(name: string): IntranetSnapshot {
  return {
    status: read(name).status as IntranetSnapshot['status'],
    error: null,
    tray: 'udp',
    at: T0,
  }
}

/** killswitch 命令回话里的那一块：同一块在 status 里也有（假控制口就这么拼）。 */
function ks(name: string): KillswitchStatus {
  return read(name).killswitch as KillswitchStatus
}

/** Z8b 撤不掉时的现状：记下的是关或临时直连，pf 里还挡着（Go 没有这份样本，照 keeper.go 的说法拼）。 */
const STUCK_ERROR =
  '撤断网保护的规则失败，外网可能还断着（5 秒后再撤；急用：sudo pfctl -a moonsage -F rules）：pfctl: Device busy'
function stuck(state: 'off' | 'paused'): KillswitchStatus {
  return {
    ...ks('killswitch-on-nocore.json'),
    state,
    rules: 'blocked',
    error: STUCK_ERROR,
  }
}

function withKs(k: KillswitchStatus | null): IntranetSnapshot {
  const s = statusSnap('status-udp.json')
  s.status!.killswitch = k
  return s
}

const t = (key: string, opts?: Record<string, unknown>) =>
  i18next.t(key, opts) as string

const clock = (ms: number) => new Date(ms).toTimeString().slice(0, 5)

beforeAll(async () => {
  await i18next.init({
    lng: 'zh',
    resources: { zh: { translation: { moonsage: zh } } },
    interpolation: { escapeValue: false },
  })
})

describe('断网保护这会儿是哪种（H3）', () => {
  it('服务端没发代理时不让从关到开，已经启用的仍能关或暂停', () => {
    const withGate = (name: string) =>
      withKs({ ...ks(name), ...{ gate: 'no_proxy' } })
    const off = describeKillswitch(
      withGate('killswitch-never.json'),
      'Service',
      T0,
      t,
    )
    expect(off.canToggle).toBe(false)
    expect(off.problems.map((p) => p.text).join(' ')).toContain('代理')
    const on = describeKillswitch(
      withGate('killswitch-on-core.json'),
      'Service',
      T0,
      t,
    )
    expect(on).toMatchObject({ checked: true, canToggle: true, canPause: true })
    expect(on.problems.map((p) => p.fix).join(' ')).toContain('关')
  })

  const cases: {
    name: string
    snap: () => IntranetSnapshot | null
    core: CoreRun
    kind: string
    tone: string
    checked: boolean
    canToggle: boolean
    canPause: boolean
    title: string
    problems: string[]
  }[] = [
    {
      name: '连不上 moonsaged：不知道，不当成关',
      snap: () => ({
        status: null,
        error: { kind: 'not_running', message: 'moonsaged 没装或没在跑' },
        tray: 'down',
        at: T0,
      }),
      core: 'Service',
      kind: 'unknown',
      tone: 'warn',
      checked: false,
      canToggle: false,
      canPause: false,
      title: '看不到断网保护的现状：moonsaged 没装或没在跑',
      problems: [],
    },
    {
      name: '还没问过',
      snap: () => null,
      core: 'unknown',
      kind: 'unknown',
      tone: 'warn',
      checked: false,
      canToggle: false,
      canPause: false,
      title: '看不到断网保护的现状：还没连上 moonsaged',
      problems: [],
    },
    {
      name: '旧版 moonsaged：status 没有这一块',
      snap: () => statusSnap('status-udp.json'),
      core: 'Service',
      kind: 'outdated',
      tone: 'off',
      checked: false,
      canToggle: false,
      canPause: false,
      title: '这版 MoonSage 服务还没有断网保护：到设置 → MoonSage 升级',
      problems: [],
    },
    {
      name: '待登记',
      snap: () => statusSnap('status-enroll-waiting.json'),
      core: 'Service',
      kind: 'enroll',
      tone: 'off',
      checked: false,
      canToggle: false,
      canPause: false,
      title: '这台还没登记：登记以后才能开断网保护',
      problems: [],
    },
    {
      name: '从没开过（状态表 12）',
      snap: () => withKs(ks('killswitch-never.json')),
      core: 'Service',
      kind: 'off',
      tone: 'off',
      checked: false,
      canToggle: true,
      canPause: false,
      title: '断网保护没开：上网内核不在时，程序会直连上网',
      problems: [],
    },
    {
      name: '开着、内核在跑',
      snap: () => withKs(ks('killswitch-on-core.json')),
      core: 'Service',
      kind: 'on',
      tone: 'ok',
      checked: true,
      canToggle: true,
      canPause: true,
      title: '断网保护开着：上网内核在跑，外网照常',
      problems: [],
    },
    {
      name: 'status 带这一块（status-killswitch.json）',
      snap: () => statusSnap('status-killswitch.json'),
      core: 'Service',
      kind: 'on',
      tone: 'ok',
      checked: true,
      canToggle: true,
      canPause: true,
      title: '断网保护开着：上网内核在跑，外网照常',
      problems: [],
    },
    {
      name: '开着、内核不在，App 的内核也没在跑（状态表 2）',
      snap: () => withKs(ks('killswitch-on-nocore.json')),
      core: 'NotRunning',
      kind: 'blocked',
      tone: 'warn',
      checked: true,
      canToggle: true,
      canPause: true,
      title: '断网保护开着：上网内核不在，外网已断（内网照通）',
      problems: ['coreStopped'],
    },
    {
      name: '开着、内核经服务在跑却没认出（状态表 23）',
      snap: () => withKs(ks('killswitch-on-nocore.json')),
      core: 'Service',
      kind: 'blocked',
      tone: 'warn',
      checked: true,
      canToggle: true,
      canPause: true,
      title: '断网保护开着：没认出上网内核，外网被拦着',
      problems: ['notRecognized'],
    },
    {
      name: '开着、内核是 App 以普通用户跑的（没装服务，D1 认不出）',
      snap: () => withKs(ks('killswitch-on-nocore.json')),
      core: 'Sidecar',
      kind: 'blocked',
      tone: 'warn',
      checked: true,
      canToggle: true,
      canPause: true,
      title: '断网保护开着：认不出 App 自己跑的内核，外网被拦着',
      problems: ['sidecar'],
    },
    {
      name: '开着、内核不在，App 的运行状态还没到',
      snap: () => withKs(ks('killswitch-on-nocore.json')),
      core: 'unknown',
      kind: 'blocked',
      tone: 'warn',
      checked: true,
      canToggle: true,
      canPause: true,
      title: '断网保护开着：上网内核不在，外网已断（内网照通）',
      problems: ['coreGone'],
    },
    {
      name: '临时直连（状态表 14）',
      snap: () => withKs(ks('killswitch-paused.json')),
      core: 'Service',
      kind: 'paused',
      tone: 'warn',
      checked: true,
      canToggle: true,
      canPause: false,
      title: `临时直连中：${clock(T0 + 270_000)} 自动恢复（还剩 4:30）`,
      problems: [],
    },
    {
      name: '加载失败（状态表 19）：开着但没加上，不亮绿',
      snap: () => withKs(ks('killswitch-load-error.json')),
      core: 'Service',
      kind: 'not_loaded',
      tone: 'down',
      checked: true,
      canToggle: true,
      canPause: true,
      title: '断网保护开着，但规则没加上：现在跟关着一样',
      problems: ['error'],
    },
    {
      name: '关了，规则却没撤掉（Z8b：state off 配 rules blocked，错里带手工命令）：不说成「没开」',
      snap: () => withKs(stuck('off')),
      core: 'Service',
      kind: 'stuck',
      tone: 'down',
      checked: false,
      canToggle: true,
      canPause: false,
      title: '断网保护的规则没撤掉：外网可能还断着',
      problems: ['error'],
    },
    {
      name: '临时直连，规则却没撤掉：开关照旧开着',
      snap: () => withKs(stuck('paused')),
      core: 'Service',
      kind: 'stuck',
      tone: 'down',
      checked: true,
      canToggle: true,
      canPause: false,
      title: '断网保护的规则没撤掉：外网可能还断着',
      problems: ['error'],
    },
    {
      name: '另一套还加载着（状态表 26）',
      snap: () => withKs(ks('killswitch-other-anchor.json')),
      core: 'Service',
      kind: 'on',
      tone: 'ok',
      checked: true,
      canToggle: true,
      canPause: true,
      title: '断网保护开着：上网内核在跑，外网照常',
      problems: ['otherAnchor'],
    },
    {
      name: '内网那一段被别的路由占着、断网保护关着（状态表 30）',
      snap: () => statusSnap('status-blackhole-taken.json'),
      core: 'Service',
      kind: 'off',
      tone: 'off',
      checked: false,
      canToggle: true,
      canPause: false,
      title: '断网保护没开：上网内核不在时，程序会直连上网',
      problems: ['blackhole'],
    },
  ]
  for (const c of cases) {
    it(c.name, () => {
      const v = describeKillswitch(c.snap(), c.core, T0, t)
      expect(v.kind).toBe(c.kind)
      expect(v.tone).toBe(c.tone)
      expect(v.checked).toBe(c.checked)
      expect(v.canToggle).toBe(c.canToggle)
      expect(v.canPause).toBe(c.canPause)
      expect(v.title).toBe(c.title)
      expect(v.problems.map((p) => p.key)).toEqual(c.problems)
      // 每条提醒都写了该怎么办
      for (const p of v.problems) {
        expect(p.text).not.toBe('')
        expect(p.fix).not.toBe('')
        expect(p.text + p.fix).not.toContain('moonsage.killswitch')
      }
    })
  }

  it('从来不把不知道、没加上、临时直连说成绿的', () => {
    for (const c of cases) {
      const v = describeKillswitch(c.snap(), c.core, T0, t)
      if (v.tone === 'ok') expect(v.kind).toBe('on')
    }
  })
})

describe('提醒写出该怎么办（H4）', () => {
  const problem = (s: IntranetSnapshot, core: CoreRun, key: string) => {
    const p = describeKillswitch(s, core, T0, t).problems.find(
      (x) => x.key === key,
    )
    expect(p, key).toBeDefined()
    return p!
  }

  it('另一套还在：这份别关，卸掉另一套（方案 D6、D11）', () => {
    const p = problem(
      withKs(ks('killswitch-other-anchor.json')),
      'Service',
      'otherAnchor',
    )
    expect(p.text).toContain('com.apple/100.clash-killswitch')
    expect(p.fix).toBe('这份先开着别关；把另一套卸掉，卸了以后这份才管事。')
  })

  it('没认出内核：说出名单、先临时直连', () => {
    const p = problem(
      withKs(ks('killswitch-on-nocore.json')),
      'Service',
      'notRecognized',
    )
    expect(p.text).toContain('verge-mihomo、verge-mihomo-alpha')
    expect(p.fix).toContain('临时直连 5 分钟')
    expect(p.severity).toBe('warning')
  })

  it('内核是 App 以普通用户跑的：带「装系统服务」按钮；别的提醒不带', () => {
    const k = ks('killswitch-on-nocore.json')
    const p = problem(withKs(k), 'Sidecar', 'sidecar')
    expect(p.action).toBe('installService')
    expect(p.fix).toContain('装系统服务')
    expect(
      problem(withKs(k), 'Service', 'notRecognized').action,
    ).toBeUndefined()
  })

  it('加载出错：照原文说，再说怎么办', () => {
    const p = problem(
      withKs(ks('killswitch-load-error.json')),
      'Service',
      'error',
    )
    expect(p.text).toBe(
      '出错了：加载 pf 规则失败（5 秒后再试）：pfctl: DIOCADDRULE: Device busy',
    )
    expect(p.severity).toBe('error')
  })

  it('关了规则没撤掉：照原文带上手工命令；没说原因时也说出来', () => {
    const p = problem(withKs(stuck('off')), 'Service', 'error')
    expect(p.text).toBe(`出错了：${STUCK_ERROR}`)
    expect(p.text).toContain('sudo pfctl -a moonsage -F rules')
    const quiet = stuck('off')
    quiet.error = ''
    expect(problem(withKs(quiet), 'Service', 'stuck').fix).toContain('诊断')
  })

  it('开着没加上、也没说原因', () => {
    const k = ks('killswitch-load-error.json')
    k.error = ''
    const p = problem(withKs(k), 'Service', 'notLoaded')
    expect(p.fix).toContain('诊断')
  })

  it('内网那一段被占着：照原文，关着说开了能堵上，开着说已经堵上', () => {
    const off = problem(
      statusSnap('status-blackhole-taken.json'),
      'Service',
      'blackhole',
    )
    expect(off.text).toBe(
      '内网 10.99.0.0/24 被 utun7 上的路由占着：moonsaged 停了时发往内网的包走它，不是黑洞',
    )
    expect(off.fix.startsWith('开着断网保护能堵上这条缝。')).toBe(true)
    expect(off.fix).toContain('AmneziaWG')
    const s = statusSnap('status-blackhole-taken.json')
    s.status!.killswitch = ks('killswitch-on-core.json')
    const on = problem(s, 'Service', 'blackhole')
    expect(on.fix.startsWith('断网保护开着，这条缝已经堵上')).toBe(true)
    // 临时直连时规则全撤了，不能说堵上了
    s.status!.killswitch = ks('killswitch-paused.json')
    expect(
      problem(s, 'Service', 'blackhole').fix.startsWith('开着断网保护能堵上'),
    ).toBe(true)
  })

  it('外网出口不是隧道：说只有走系统代理的程序上得了网', () => {
    const k = ks('killswitch-on-core.json')
    k.egress = { interface: 'en0', tunnel: false }
    const p = problem(withKs(k), 'Service', 'egress')
    expect(p.text).toBe('外网出口走 en0（物理网卡），不经虚拟网卡')
    expect(p.fix).toContain('虚拟网卡模式')
  })
})

describe('现状几行（H3）', () => {
  const rows = (k: KillswitchStatus) =>
    Object.fromEntries(
      describeKillswitch(withKs(k), 'Service', T0, t).rows.map((r) => [
        r.key,
        r.value,
      ]),
    )

  it('开着、内核在跑', () => {
    expect(rows(ks('killswitch-on-core.json'))).toEqual({
      core: '在跑 · verge-mihomo（PID 4321）',
      rules: '已加上：内核在跑，放行内核直连',
      egress: 'utun1024 · 隧道网卡，已放行',
      dns: '已拦',
      awg: '10.99.0.0/24 只走隧道',
      checked: '3 秒前',
    })
  })

  it('开着、内核不在', () => {
    expect(rows(ks('killswitch-on-nocore.json'))).toMatchObject({
      core: '没认出（认的名字：verge-mihomo、verge-mihomo-alpha）',
      rules: '已加上：只放局域网、DHCP 和直连例外',
      egress: 'en0 · 物理网卡',
      dns: '已拦',
    })
  })

  it('关着：不列内核，规则没加、DNS 没拦', () => {
    const r = rows(ks('killswitch-never.json'))
    expect(r.core).toBeUndefined()
    expect(r.rules).toBe('没加（关着）')
    expect(r.dns).toBe('没拦')
    expect(r.awg).toBeUndefined()
  })

  it('临时直连、加载失败', () => {
    expect(rows(ks('killswitch-paused.json')).rules).toBe('撤了（临时直连）')
    expect(rows(ks('killswitch-load-error.json')).rules).toBe('没加上')
  })

  it('关了规则没撤掉：规则那行说没撤掉，DNS 照实说还拦着', () => {
    const r = rows(stuck('off'))
    expect(r.rules).toBe('没撤掉：外网可能还断着')
    expect(r.dns).toBe(rows(ks('killswitch-on-nocore.json')).dns)
  })
})

describe('例外表（H5）', () => {
  it('自动的在前、手写的在后；地址从哪来', () => {
    const k = ks('killswitch-on-core.json')
    // 打乱：手写的放最前，表里照样排在后面
    k.exceptions = [k.exceptions[2], k.exceptions[0], k.exceptions[1]]
    const r = exceptionRows(k, T0, t)
    expect(
      r.map((x) => [x.domain, x.port, x.proto, x.manual, x.addrs, x.note]),
    ).toEqual([
      [
        'www.moonsage.test',
        443,
        'udp',
        false,
        '203.0.113.10',
        'DoH 解析 · 30 秒前',
      ],
      ['203.0.113.11', 443, 'tcp', false, '203.0.113.11', '本身是 IP'],
      ['www.moonsage.test', 2222, 'tcp', true, '203.0.113.10', '初始值'],
    ])
    expect(new Set(r.map((x) => x.key)).size).toBe(3)
  })

  it('上次解析的、还没有地址', () => {
    const k = ks('killswitch-on-nocore.json')
    k.exceptions[2].addrs = []
    const r = exceptionRows(k, T0, t)
    expect(r[0].note).toBe('上次解析的 · 30 秒前')
    expect(r[2].pending).toBe(true)
    expect(r[2].note).toBe('还没有地址，暂时不通')
    expect(exceptionRows(null, T0, t)).toEqual([])
    expect(exceptionRows(ks('killswitch-never.json'), T0, t)).toEqual([])
  })
})

describe('添加例外前核一遍（H5，同 privileged.rs 的白名单）', () => {
  const k = ks('killswitch-on-core.json')
  it('转小写、去空白', () => {
    expect(normalizeDomain('  WWW.Example.COM ')).toBe('www.example.com')
  })
  it('合格的', () => {
    expect(checkAllow(k, 'ssh.example.com', 2222, 'tcp')).toBeNull()
    expect(checkAllow(k, '203.0.113.20', 22, 'tcp')).toBeNull()
    expect(checkAllow(k, 'www.moonsage.test', 2222, 'udp')).toBeNull()
    expect(checkAllow(null, 'a.test', 1, 'udp')).toBeNull()
    expect(checkAllow(k, 'a.test', 65535, 'udp')).toBeNull()
  })
  it('地址不合格', () => {
    for (const bad of [
      '',
      'WWW.MOONSAGE.TEST',
      'https://a.test',
      'a.test:443',
      'a.test/x',
      '-a.test',
      'a-.test',
      'a..test',
      '中文.test',
      "a'b.test",
      'a b.test',
      'a;b.test',
      'a'.repeat(254),
    ]) {
      expect(checkAllow(k, bad, 443, 'tcp'), bad).toBe('badDomain')
    }
  })
  it('端口不合格', () => {
    for (const bad of [0, -1, 65536, 1.5, Number.NaN]) {
      expect(checkAllow(k, 'a.test', bad, 'tcp'), String(bad)).toBe('badPort')
    }
  })
  it('已经有了', () => {
    expect(checkAllow(k, 'www.moonsage.test', 2222, 'tcp')).toBe('dupManual')
    expect(checkAllow(k, 'www.moonsage.test', 443, 'udp')).toBe('dupAuto')
  })
})

describe('没装系统服务时打开之前先拦（H8，主线 11-18）', () => {
  it('内核以普通用户跑（sidecar）：拦', () => {
    expect(needsServiceFirst({ mode: 'Sidecar', serviceUsable: false })).toBe(
      true,
    )
    // 服务装了但内核这会儿还是 sidecar 跑的：照样认不出，照样拦
    expect(needsServiceFirst({ mode: 'Sidecar', serviceUsable: true })).toBe(
      true,
    )
  })
  it('内核没在跑、系统服务也用不了：拦；服务能用：不拦', () => {
    expect(
      needsServiceFirst({ mode: 'NotRunning', serviceUsable: false }),
    ).toBe(true)
    expect(needsServiceFirst({ mode: 'NotRunning', serviceUsable: true })).toBe(
      false,
    )
  })
  it('内核经系统服务跑：不拦；运行状态还没到：不拦', () => {
    expect(needsServiceFirst({ mode: 'Service', serviceUsable: true })).toBe(
      false,
    )
    expect(needsServiceFirst(null)).toBe(false)
  })
  it('确认框照主线的话说，「装系统服务」那个键有字', () => {
    expect(zh.killswitch.confirm.body).toContain(
      '这台电脑没装系统服务，内核以普通用户跑，打开以后外网会全断',
    )
    expect(zh.killswitch.confirm.force).toBe('仍然打开')
    expect(zh.killswitch.installService).toBe('装系统服务')
  })
})
