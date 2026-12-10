// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「设备」页签（Z8f，Z8f 方案）：图上每边放哪几张卡、卡片和列表的字、三段路径、
// 结论、操作、「在面板里看全网」。读 moonsage 仓库 Go 出的样本（src-tauri/src/moonsage/testdata/devices-*.json）。
import fs from 'node:fs'
import path from 'node:path'

import i18next from 'i18next'
import { beforeAll, describe, expect, it } from 'vitest'

import {
  GRAPH_MAX,
  actions,
  canProbe,
  cardLine,
  conclusionText,
  connText,
  failureText,
  graphCards,
  lineText,
  matches,
  onlineText,
  panelLink,
  portText,
  routeText,
  segments,
  sideDevices,
  type Device,
  type DevicesView,
  type DirectStatus,
} from '@/components/intranet/devices-view'
import en from '@/locales/en/moonsage.json'
import zh from '@/locales/zh/moonsage.json'

// 样本里的「现在」：Go golden_test.go 的 goldenT0，2026-11-17T09:31:00Z
const T0 = Date.parse('2026-11-17T09:31:00Z')

// Rust 端（src-tauri/src/moonsage/devices.rs）把纳秒换成毫秒、时刻换成毫秒、null 的列表换成空的，这里照做一遍
function fromGo(v: unknown, key = ''): unknown {
  if (
    v === null &&
    [
      'domains',
      'outbound',
      'inbound',
      'connections',
      'ports',
      'devices',
    ].includes(key)
  )
    return []
  if (Array.isArray(v)) return v.map((x) => fromGo(x))
  if (v && typeof v === 'object') {
    const out: Record<string, unknown> = {}
    for (const [k, x] of Object.entries(v)) {
      if (k === 'rtt_ns')
        out.rtt_ms = typeof x === 'number' && x > 0 ? x / 1e6 : null
      else if (k === 'at') out.at = typeof x === 'string' ? Date.parse(x) : null
      else out[k] = fromGo(x, k)
    }
    // 一台设备：Go 省掉的列表（omitempty）补成空的，同 Rust 的 serde(default)
    if ('name' in out && 'kind' in out) {
      for (const k of ['domains', 'outbound', 'inbound', 'connections']) {
        if (!(k in out)) out[k] = []
      }
    }
    return out
  }
  return v
}

function sample(name: string): DevicesView {
  const raw = JSON.parse(
    fs.readFileSync(
      path.resolve(
        import.meta.dirname,
        '../../src-tauri/src/moonsage/testdata',
        name,
      ),
      'utf8',
    ),
  )
  const d = fromGo(raw.devices) as Record<string, unknown>
  // Go 省掉的（omitempty）照 Rust 的 serde(default) 补上
  for (const x of (d.devices ?? []) as Record<string, any>[]) {
    x.online = { last_handshake: null, ...x.online }
    x.plan = x.plan && {
      ports: [],
      skipped: 0,
      ping: false,
      reason: '',
      ranges: false,
      udp: false,
      ...x.plan,
    }
    x.measured = x.measured && { ports: [], ping: null, ...x.measured }
    x.conclusion = { segment: 0, code: '', ports: [], ...x.conclusion }
  }
  return {
    node: '',
    vps_now: 0,
    online_available: false,
    stale: false,
    connections_err: '',
    probe_limited: false,
    devices: [],
    ...d,
    line: { reason: '', rtt_fail: '', ...(d.line as object) },
  } as DevicesView
}

const byName = (v: DevicesView, name: string) =>
  v.devices.find((d) => d.name === name) as Device

const t = (key: string, opts?: Record<string, unknown>) =>
  i18next.t(key, opts) as string

beforeAll(async () => {
  await i18next.init({
    lng: 'zh',
    resources: {
      zh: { translation: { moonsage: zh } },
      en: { translation: { moonsage: en } },
    },
    interpolation: { escapeValue: false },
  })
})

describe('图：每边最多 8 张卡，多的收成「+N 台」（设计 6.6）', () => {
  it('很多设备：放前 7 张，第 8 张是 +N 台，带在线、离线数；VPS 在中间不算卡', () => {
    const v = sample('devices-many.json')
    const { cards, more } = graphCards(v, 'outbound')
    expect(cards).toHaveLength(GRAPH_MAX - 1)
    expect(cards.map((d) => d.name)).toEqual([
      'test-desktop',
      'win-srv',
      'test-nas',
      'office-pc',
      'build-server',
      'cam-01',
      'cam-02',
    ])
    const all = sideDevices(v, 'outbound').filter((d) => d.kind !== 'vps')
    expect(more).toEqual({
      count: all.length - 7,
      online: all.slice(7).filter((d) => d.online.state === 'recent').length,
      offline: all
        .slice(7)
        .filter((d) => ['idle', 'never'].includes(d.online.state)).length,
    })
    expect(more!.offline).toBe(3)
  })

  it('设备不多：全放，不收', () => {
    const v = sample('devices-few.json')
    const { cards, more } = graphCards(v, 'outbound')
    expect(more).toBeNull()
    expect(cards.map((d) => d.name)).toEqual([
      'test-desktop',
      'test-nas',
      'office-pc',
      'build-server',
    ])
  })

  it('可访问我那一边：双向的只出现一次，VLESS 也在', () => {
    const v = sample('devices-many.json')
    const names = sideDevices(v, 'inbound').map((d) => d.name)
    expect(names).toContain('test-desktop')
    expect(names).toContain('phone')
    expect(names.filter((n) => n === 'test-desktop')).toHaveLength(1)
    expect(sideDevices(v, 'outbound').map((d) => d.name)).not.toContain('phone')
  })
})

describe('卡片、列表的字', () => {
  const v = () => sample('devices-many.json')

  it('端口不通、正在连、可用、没探、离线、只 ping', () => {
    const m = v()
    expect(cardLine(m, byName(m, 'test-desktop'), t)).toEqual({
      tone: 'bad',
      text: '端口不通 · 3389',
    })
    expect(cardLine(m, byName(m, 'test-nas'), t)).toEqual({
      tone: 'ok',
      text: '正在连 · SSH',
    })
    expect(cardLine(m, byName(m, 'build-server'), t)).toEqual({
      tone: 'ok',
      text: '可用 · 63 ms',
    })
    expect(cardLine(m, byName(m, 'office-pc'), t)).toEqual({
      tone: 'ok',
      text: '在线 · 没探',
    })
    expect(cardLine(m, byName(m, 'mallory-macbook'), t)).toEqual({
      tone: 'off',
      text: '离线 · 2 小时前',
    })
    expect(cardLine(m, byName(m, 'old-laptop'), t)).toEqual({
      tone: 'off',
      text: '离线 · 从没连上过',
    })
    expect(cardLine(m, byName(m, 'dev-box'), t)).toEqual({
      tone: 'ok',
      text: '可用 · ping 通',
    })
    expect(cardLine(m, byName(m, 'phone'), t)).toEqual({
      tone: 'ok',
      text: 'VLESS · 有流量',
    })
    expect(cardLine(m, byName(m, 'tablet'), t)).toEqual({
      tone: 'off',
      text: 'VLESS · 没流量',
    })
  })

  it('在线一栏按 VPS 的钟算多久前', () => {
    const m = v()
    expect(onlineText(m, byName(m, 'test-desktop'), t)).toBe('在线 · 20 秒前')
    expect(onlineText(m, byName(m, 'test-vm'), t)).toBe('离线 · 3 天前')
    expect(onlineText(m, byName(m, 'VPS'), t)).toBe('中心')
  })

  it('端口一栏：通不通、没探的为什么、上次测的写多久前', () => {
    const m = v()
    expect(portText(byName(m, 'test-desktop'), T0, t)).toBe(
      '22 通 · 12 ms；3389 没应答',
    )
    expect(portText(byName(m, 'win-srv'), T0, t)).toBe('3389 拒绝')
    expect(portText(byName(m, 'build-server'), T0, t)).toBe(
      '22 通 · 63 ms（3 分钟前测的）',
    )
    expect(portText(byName(m, 'office-pc'), T0, t)).toBe('没探 · 点重测')
    expect(portText(byName(m, 'printer'), T0, t)).toBe('范围授权，不逐个探')
    expect(portText(byName(m, 'mallory-macbook'), T0, t)).toBe('离线，不探')
    expect(portText(byName(m, 'dev-box'), T0, t)).toBe(
      'ping 通 · 8 ms（全范围，只 ping）',
    )
    expect(portText(byName(m, 'media'), T0, t)).toContain('8004 通 · 22 ms')
  })

  it('正在连：本机连它、它连本机', () => {
    const m = v()
    expect(connText(byName(m, 'test-nas'), t)).toBe('本机连它 SSH')
    expect(connText(byName(m, 'laptop2'), t)).toBe('它连本机 SSH')
    expect(connText(byName(m, 'VPS'), t)).toBe('本机连它 :9081')
  })

  it('搜名称、地址、域名、端口', () => {
    const m = v()
    const hits = (q: string) =>
      m.devices.filter((d) => matches(d, q)).map((d) => d.name)
    expect(hits('desk')).toEqual(['test-desktop'])
    expect(hits('10.99.0.31')).toEqual(['win-srv'])
    expect(hits('desk.moonsage')).toEqual(['test-desktop'])
    expect(hits('3389').sort()).toEqual(['test-desktop', 'win-srv'])
    expect(hits('9150')).toEqual(['printer']) // 落在端口段里
    expect(hits('')).toHaveLength(m.devices.length)
  })
})

describe('选中一台：三段路径和结论（码由 moonsaged 判）', () => {
  it('端口不通：断在第 3 段', () => {
    const m = sample('devices-many.json')
    const d = byName(m, 'test-desktop')
    const s = segments(m, d, T0, t)
    expect(s.map((x) => x.mark)).toEqual(['ok', 'ok', 'bad'])
    expect(s[0].text).toBe('UDP 主入口 · 38 ms')
    expect(s[1]).toMatchObject({
      title: 'VPS → test-desktop',
      text: '对方在线 · 20 秒前握过手',
    })
    // 拒绝连接和没有应答是两回事（主线 11-18 看截图），码由 moonsaged 给
    expect(conclusionText(m, d, t)).toBe(
      '断在第 3 段：3389 没有应答：多半是对方防火墙没放行。',
    )
    expect(conclusionText(m, byName(m, 'win-srv'), t)).toBe(
      '断在第 3 段：3389 拒绝连接：对方在，端口上没有服务在听。',
    )
    // 两种都有时一句里分开说
    const mixed = {
      ...d,
      conclusion: {
        segment: 3,
        code: 'ports_mixed',
        ports: [22, 3389],
        refused: [22],
        silent: [3389],
      },
    }
    expect(conclusionText(m, mixed, t)).toBe(
      '断在第 3 段：22 拒绝连接（对方在，端口上没有服务在听）；3389 没有应答（多半是对方防火墙没放行）。',
    )
  })

  it('离线：断在第 2 段，不算故障；没探的、只能它访问本机的、范围授权的', () => {
    const m = sample('devices-many.json')
    expect(conclusionText(m, byName(m, 'mallory-macbook'), t)).toBe(
      '断在第 2 段：对方离线（上次握手 2 小时前）。合盖、关机都会这样，不算故障。',
    )
    expect(segments(m, byName(m, 'mallory-macbook'), T0, t)[1].mark).toBe('off')
    expect(conclusionText(m, byName(m, 'office-pc'), t)).toBe(
      '前两段通；端口还没探，点「重测这台」。',
    )
    expect(conclusionText(m, byName(m, 'laptop2'), t)).toBe(
      '前两段通。它可以访问本机；本机没有访问它的授权，不探端口。',
    )
    expect(conclusionText(m, byName(m, 'printer'), t)).toBe(
      '前两段通；范围授权，不逐个探。',
    )
  })

  it('本机线路断了：都写暂时看不到，断在第 1 段', () => {
    const m = sample('devices-down.json')
    const d = byName(m, 'test-desktop')
    expect(m.line.down && m.stale).toBe(true)
    expect(cardLine(m, d, t)).toEqual({ tone: 'muted', text: '— 暂时看不到' })
    expect(segments(m, d, T0, t).map((x) => x.mark)).toEqual([
      'bad',
      'na',
      'na',
    ])
    expect(lineText(m, t)).toBe('断了 · 正在换线路')
    expect(conclusionText(m, d, t)).toBe(
      '断在第 1 段：本机到 VPS 断了，不是 test-desktop 的问题。等本机线路通了再看。',
    )
    expect(m.devices.every((x) => !canProbe(x))).toBe(true)
  })

  it('走 TCP 时第 1 段写 TCP 备用线路', () => {
    expect(lineText(sample('devices-tcp.json'), t)).toBe('TCP 备用线路 · 38 ms')
  })
})

describe('操作和「在面板里看全网」', () => {
  it('照我可访问它的授权给：SSH、网页、远程桌面、屏幕共享、复制地址', () => {
    const m = sample('devices-many.json')
    expect(actions(byName(m, 'test-desktop')).map((a) => a.kind)).toEqual([
      'ssh',
      'rdp',
      'copy',
    ])
    expect(actions(byName(m, 'test-nas')).map((a) => [a.kind, a.open])).toEqual(
      [
        ['ssh', undefined],
        ['web', 'https'],
        ['copy', undefined],
      ],
    )
    expect(actions(byName(m, 'office-pc')).map((a) => a.kind)).toEqual([
      'ssh',
      'vnc',
      'copy',
    ])
    // 全范围：SSH 放行，但不猜它有没有网页、远程桌面
    expect(actions(byName(m, 'dev-box')).map((a) => a.kind)).toEqual([
      'ssh',
      'copy',
    ])
    // 只能它访问本机、VLESS（没地址）：没有操作
    expect(actions(byName(m, 'laptop2'))).toEqual([])
    expect(actions(byName(m, 'phone'))).toEqual([])
    expect(actions(byName(m, 'test-desktop'))[0].value).toBe('ssh 10.99.0.21')
  })

  it('全部协议带端口段（X11 临时端口拦截）：段里的算放，快捷入口只给 SSH，按端口搜不到', () => {
    const v = sample('devices-ephemeral.json')
    const dev = byName(v, 'dev-box')
    expect(dev.outbound[0]).toEqual({
      protocol: 'all',
      ports: [[1, 49151]],
      text: '全部协议 · 1-49151',
    })
    // 22 在段里：给 SSH；网页、远程桌面、屏幕共享不猜（同全范围）
    expect(actions(dev).map((a) => a.kind)).toEqual(['ssh', 'copy'])
    // 搜索只认写明的端口：全部协议带段的也不算
    expect(matches(dev, '22')).toBe(false)
    expect(matches(dev, '50000')).toBe(false)
    // ping 了，端口段不逐个探
    expect(canProbe(dev)).toBe(true)
    // 不说「全范围，只 ping」
    expect(portText(dev, T0, t)).toBe('ping 通 · 8 ms；端口段不逐个探')
    // 段外的端口不算放行：VPS 的面板链接照段判
    const vps = byName(v, 'VPS')
    vps.outbound = [
      { protocol: 'all', ports: [[1, 9079]], text: '全部协议 · 1-9079' },
    ]
    const panel = Object.assign(v, { panel_url: 'http://10.99.0.1:19080' })
    expect(panelLink(panel)).toBeNull()
    vps.outbound = [
      { protocol: 'all', ports: [[1, 49151]], text: '全部协议 · 1-49151' },
    ]
    expect(panelLink(panel)).toBe('http://10.99.0.1:19080/network/topology/')
  })

  it('重测这台：有计划要探才给', () => {
    const m = sample('devices-many.json')
    expect(canProbe(byName(m, 'office-pc'))).toBe(true)
    expect(canProbe(byName(m, 'mallory-macbook'))).toBe(false)
    expect(canProbe(byName(m, 'printer'))).toBe(false)
  })

  it('档案提供了地址且本机获准访问该 TCP 端口时才给面板链接', () => {
    const m = sample('devices-many.json')
    expect(panelLink(m)).toBeNull()
    const panel = Object.assign(m, { panel_url: 'http://10.99.0.1:19080' })
    const vps = byName(m, 'VPS')
    vps.outbound = [
      { protocol: 'udp', ports: [[19080, 19080]], text: 'UDP · 19080' },
    ]
    expect(panelLink(panel)).toBeNull()
    vps.outbound = [
      { protocol: 'tcp', ports: [[19000, 19100]], text: 'TCP · 19000-19100' },
    ]
    expect(panelLink(panel)).toBe('http://10.99.0.1:19080/network/topology/')
    expect(panelLink(sample('devices-link-down.json'))).toBeNull()
  })
})

describe('英文界面也有字', () => {
  it('同一份样本在英文下不漏键', async () => {
    await i18next.changeLanguage('en')
    try {
      for (const m of [
        sample('devices-many.json'),
        sample('devices-ephemeral.json'),
      ])
        for (const d of m.devices) {
          for (const s of [
            cardLine(m, d, t).text,
            onlineText(m, d, t),
            portText(d, T0, t),
            conclusionText(m, d, t),
            // 第 1 段带着 moonsaged 给的入口名（「主入口」），同「状态」页签，不翻
            ...segments(m, d, T0, t)
              .slice(1)
              .map((x) => x.text),
          ]) {
            expect(s).not.toMatch(/moonsage\.devices|[一-鿿]/)
          }
        }
    } finally {
      await i18next.changeLanguage('zh')
    }
  })
})

// Z13d 打洞直连（Z8j）：和这台之间的包走哪条路。Go 的 status-direct.json 里的地址和 devices-few.json 对得上。
// Rust 端把 Go 的时刻换成毫秒、null 的列表换成空的，这里照做
function directSample(): DirectStatus {
  const raw = JSON.parse(
    fs.readFileSync(
      path.resolve(
        import.meta.dirname,
        '../../src-tauri/src/moonsage/testdata/status-direct.json',
      ),
      'utf8',
    ),
  ).status.direct
  const ms = (x: unknown) => (typeof x === 'string' ? Date.parse(x) : null)
  return {
    interface_error: '',
    ...raw,
    fetched: ms(raw.fetched),
    lease_end: ms(raw.lease_end),
    peers: raw.peers.map((p: Record<string, unknown>) => ({
      rtt_ms: 0,
      path: '',
      via: '',
      direct_rtt_ms: 0,
      fails: 0,
      ...p,
      heard: ms(p.heard),
      retry: ms(p.retry),
    })),
  } as DirectStatus
}

describe('走哪条路（打洞直连）', () => {
  it('名单里各步说法同 moonsage status；直连的标出来', () => {
    const v = sample('devices-few.json')
    const direct = directSample()
    const r = (name: string) => routeText(direct, byName(v, name), T0, t)
    expect(r('test-nas')).toEqual({
      direct: true,
      text: '直连（IPv6），往返 9 毫秒',
    })
    expect(r('test-desktop')).toEqual({
      direct: false,
      text: '路通了（局域网），在握手；包还经 VPS',
    })
    expect(r('office-pc')?.text).toBe('在打洞；包经 VPS')
    expect(r('build-server')?.text).toBe(
      '对方在；包经 VPS；连着 5 轮没打通，5 分钟后再打',
    )
  })
  it('不在名单里的说怎么进；VPS、旧版 moonsaged（没有直连那一块）不说', () => {
    const v = sample('devices-few.json')
    const direct = directSample()
    const others = { ...direct, peers: [] }
    expect(routeText(others, byName(v, 'test-nas'), T0, t)?.text).toMatch(
      /^经 VPS（不在直连名单里/,
    )
    expect(routeText(direct, byName(v, 'VPS'), T0, t)).toBeNull()
    expect(routeText(null, byName(v, 'test-nas'), T0, t)).toBeNull()
    expect(routeText(undefined, byName(v, 'test-nas'), T0, t)).toBeNull()
  })
  it('退避到点了只说没打通几轮；英文界面没有中文、没有漏翻的键', async () => {
    const v = sample('devices-few.json')
    const direct = directSample()
    const later = T0 + 10 * 60_000
    expect(routeText(direct, byName(v, 'build-server'), later, t)?.text).toBe(
      '对方在；包经 VPS；连着 5 轮没打通',
    )
    await i18next.changeLanguage('en')
    try {
      for (const name of [
        'test-nas',
        'test-desktop',
        'office-pc',
        'build-server',
      ]) {
        const s = routeText(direct, byName(v, name), T0, t)?.text ?? ''
        expect(s).not.toMatch(/moonsage\.devices|[一-鿿]/)
      }
    } finally {
      await i18next.changeLanguage('zh')
    }
  })
})

// 设备命令失败时那句话（Z8j：z8-mac 里取不到设备时页面上是「读不到设备：[object Object]」）
describe('读不到设备时的字', () => {
  it('结构化的错取 detail，Error 取 message，别的照原样', () => {
    expect(
      failureText({ code: null, detail: '问不到 VPS', operation: null }),
    ).toBe('问不到 VPS')
    expect(failureText(new Error('超时'))).toBe('超时')
    expect(failureText('原文')).toBe('原文')
    expect(failureText({ x: 1 })).toBe('[object Object]')
  })
})
