// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「内网」页、首页卡、导航的验收题 A7–A9（Z8c 方案）。 放在 tests/ 下：要读 src-tauri 里 Go 出的样本，不进正式构建的类型检查。
import fs from 'node:fs'
import path from 'node:path'

import i18next from 'i18next'
import { beforeAll, describe, expect, it } from 'vitest'

import zh from '@/locales/zh/moonsage.json'

import {
  INTRANET_PATH,
  describeIntranet,
  homeLine,
  isConnected,
  isIntranetCardVisible,
  lineStates,
  selectedPin,
  takenLine,
  withIntranetAfterHome,
  type IntranetSnapshot,
} from '@/components/intranet/intranet-view'

// 样本里的「现在」：Go golden_test.go 的 t0，2026-11-17T09:31:00Z
const T0 = Date.parse('2026-11-17T09:31:00Z')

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
]

// Rust 端把 Go 的时刻换成毫秒、零值换成 null（src-tauri/src/moonsage/ctl.rs 的 go_time），这里照做一遍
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

function snap(name: string): IntranetSnapshot {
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
  const status = goTimes(raw.status) as IntranetSnapshot['status']
  return {
    status: { ...status!, address: status!.address ?? '' },
    error: null,
    tray: 'udp',
    at: T0,
  }
}

const t = (key: string, opts?: Record<string, unknown>) =>
  i18next.t(key, opts) as string

beforeAll(async () => {
  await i18next.init({
    lng: 'zh',
    resources: { zh: { translation: { moonsage: zh } } },
    interpolation: { escapeValue: false },
  })
})

describe('「内网」页的大字、小字（A7）', () => {
  it('走 UDP', () => {
    const v = describeIntranet(snap('status-udp.json'), T0, t)
    expect(v.title).toBe('已连接 · UDP 主入口')
    expect(v.tone).toBe('ok')
    expect(v.detail).toBe(
      '内网地址 10.99.0.2 · 握手 41 秒前 · 24 小时内切换 2 次',
    )
  })

  it('走 TCP，自动模式下几分钟后再试 UDP', () => {
    const v = describeIntranet(snap('status-tcp.json'), T0, t)
    expect(v.title).toBe('已连接 · TCP 备用线路（UDP 被丢，4 分钟后再试）')
    expect(v.tone).toBe('warn')
  })

  it('钉在 TCP', () => {
    const s = snap('status-pinned-tcp.json')
    s.status!.path = 'tcp'
    s.status!.phase = 'tcp'
    expect(describeIntranet(s, T0, t).title).toBe(
      '已连接 · TCP 备用线路（只用 TCP）',
    )
  })

  it('断了', () => {
    const v = describeIntranet(snap('status-down.json'), T0, t)
    expect(v.title).toBe('内网断开 · 1 分钟前')
    expect(v.tone).toBe('down')
  })

  it('刚断，正在换线路', () => {
    const v = describeIntranet(snap('status-switching.json'), T0, t)
    expect(v.title).toBe('UDP 不通，正在换线路 · 20 秒')
    expect(v.tone).toBe('warn')
  })

  it('第一次起来：没有握手、没切换过', () => {
    const v = describeIntranet(snap('status-first.json'), T0, t)
    expect(v.title).toBe('已连接 · UDP')
    expect(v.detail).toBe('还没握手 · 24 小时内切换 0 次')
  })

  it('旧版 moonsaged 没有地址：小字不写地址', () => {
    const s = snap('status-udp.json')
    s.status!.address = ''
    expect(describeIntranet(s, T0, t).detail).toBe(
      '握手 41 秒前 · 24 小时内切换 2 次',
    )
  })

  it('手动断开了（moonsage link down）', () => {
    const v = describeIntranet(snap('status-link-down.json'), T0, t)
    expect(v.title).toBe('内网已手动断开 · 5 分钟前')
    expect(v.tone).toBe('down')
    // 主线 11-17 看截图：断开时不再写握手、切换次数（和状态对不上）
    expect(v.detail).toBe('内网地址 10.99.0.2 · 不探测、不切换、不上报')
  })

  // 主线 11-17 看截图：开关表示 link 的选择，不表示通不通。只有手动断开才显示关，断线时保持开、状态写断开。
  it('连接开关只看手动断开', () => {
    expect(isConnected(snap('status-link-down.json'))).toBe(false)
    expect(isConnected(snap('status-udp.json'))).toBe(true)
    expect(isConnected(snap('status-down.json'))).toBe(true)
    expect(isConnected(snap('status-switching.json'))).toBe(true)
    expect(
      isConnected({ status: null, error: null, tray: 'down', at: T0 }),
    ).toBe(false)
  })

  it('在家那一行：手动断开时不写', () => {
    expect(homeLine(snap('status-udp.json'), t)).toBe('在外：全部走 AWG')
    expect(homeLine(snap('status-link-down.json'), t)).toBe('')
    expect(homeLine(snap('status-first.json'), t)).toBe('')
  })

  it('moonsaged 没在跑：大字照 Rust 给的那句', () => {
    const v = describeIntranet(
      {
        status: null,
        error: { kind: 'not_running', message: 'moonsaged 没装或没在跑' },
        tray: 'down',
        at: T0,
      },
      T0,
      t,
    )
    expect(v.title).toBe('moonsaged 没装或没在跑')
    expect(v.tone).toBe('down')
    expect(v.detail).toBe('')
  })
})

describe('线路卡一个入口一行（A7，Z8d 验收题 11）', () => {
  const rows = (name: string) =>
    lineStates(snap(name)).map(
      (r) => `${r.name}${r.entry ? `(${r.entry})` : ''}:${r.state}:${r.tone}`,
    )

  it('走 UDP 主入口：主入口在用，备用 1 待命，TCP 待命不占隧道', () => {
    expect(rows('status-udp.json')).toEqual([
      'udp(主入口):inUse:success',
      'udp(备用 1):standby:default',
      'tcp:standbyTcp:default',
    ])
  })

  it('走 TCP：UDP 两行都待命，TCP 在用', () => {
    expect(rows('status-tcp.json')).toEqual([
      'udp(主入口):standby:default',
      'udp(备用 1):standby:default',
      'tcp:inUse:success',
    ])
  })

  it('换到备用 1 上：备用 1 在用', () => {
    const s = snap('status-udp.json')
    s.status = { ...s.status!, udp_entry: '备用 1' }
    expect(lineStates(s).map((r) => `${r.entry ?? 'tcp'}:${r.state}`)).toEqual([
      '主入口:standby',
      '备用 1:inUse',
      'tcp:standbyTcp',
    ])
  })

  it('刚断、还在 UDP 上换端口：当前入口不通', () => {
    expect(rows('status-switching.json')).toEqual([
      'udp(主入口):down:warning',
      'udp(备用 1):standby:default',
      'tcp:standbyTcp:default',
    ])
  })

  it('断在 TCP 上：TCP 不通', () => {
    expect(rows('status-down.json')).toEqual([
      'udp(主入口):standby:default',
      'udp(备用 1):standby:default',
      'tcp:down:warning',
    ])
  })

  // 11-17 在 z8-mac 里看到：手动断开时还写着「UDP 主入口 在用」
  it('手动断开：每行都是断开', () => {
    expect(rows('status-link-down.json')).toEqual([
      'udp(主入口):off:default',
      'udp(备用 1):off:default',
      'tcp:off:default',
    ])
  })

  it('第一次起来、没有 TCP 线路：TCP 用不了；没有入口名字（udp_entries 是 null）', () => {
    expect(rows('status-first.json')).toEqual([
      'udpPlain:inUse:success',
      'tcp:unavailable:default',
    ])
  })

  it('没有现状：一行都不列', () => {
    expect(
      lineStates({ status: null, error: null, tray: 'down', at: T0 }),
    ).toEqual([])
  })
})

describe('三段选择（A8）', () => {
  it('选中的就是 pin', () => {
    expect(selectedPin(snap('status-udp.json'))).toBe('auto')
    expect(selectedPin(snap('status-pinned-tcp.json'))).toBe('tcp')
    expect(
      selectedPin({ status: null, error: null, tray: 'down', at: T0 }),
    ).toBeNull()
  })
})

describe('存过的顺序（A9）', () => {
  it('存过的导航里没有「内网」：补在「首页」后面', () => {
    expect(withIntranetAfterHome(['/', '/proxies', '/settings'])).toEqual([
      '/',
      INTRANET_PATH,
      '/proxies',
      '/settings',
    ])
    expect(withIntranetAfterHome(['/proxies', '/', '/settings'])).toEqual([
      '/proxies',
      '/',
      INTRANET_PATH,
      '/settings',
    ])
  })

  it('已经有了、或没存过，原样', () => {
    const has = ['/', '/proxies', INTRANET_PATH]
    expect(withIntranetAfterHome(has)).toEqual(has)
    expect(withIntranetAfterHome(null)).toBeNull()
    expect(withIntranetAfterHome(undefined)).toBeUndefined()
    // 存过的里连首页都没有（不该有，但别丢）：补在最前
    expect(withIntranetAfterHome(['/proxies'])).toEqual([
      INTRANET_PATH,
      '/proxies',
    ])
  })

  it('存过的首页卡里没有「内网」：显示', () => {
    expect(isIntranetCardVisible(undefined)).toBe(true)
    expect(isIntranetCardVisible({ profile: true })).toBe(true)
    expect(isIntranetCardVisible({ intranet: false })).toBe(false)
    expect(isIntranetCardVisible({ intranet: true })).toBe(true)
  })
})

describe('网卡没起来、内网被占（Z9e 方案 E6 第 3、4 条）', () => {
  it('网卡没起来：画断开，带出原因，不画切换中', () => {
    const s = snap('status-iface-busy.json')
    const v = describeIntranet(s, T0, t)
    expect(v.title).toBe('断开：网卡没起来')
    expect(v.detail).toBe('10.99.0.2 被网卡 awgA 占着：先在 AmneziaWG 里断开它')
    expect(v.tone).toBe('down')
    // 停在稳定那一步、刚断不到 60 秒，也不画「正在换线路」
    expect(s.status!.down_since).toBe(T0 - 40_000)
    expect(lineStates(s).find((l) => l.entry === '主入口')?.state).toBe('down')
  })

  it('手动断开时「手动断开」顶替（daemon 清掉 iface_busy；这里两样都在也照手动断开说）', () => {
    const s = snap('status-iface-busy.json')
    s.status!.link_down = true
    s.status!.link_since = T0 - 60_000
    expect(describeIntranet(s, T0, t).title).toBe('内网已手动断开 · 1 分钟前')
  })

  it('内网被占那一句：卡上也出；手动断开、网卡没起来时不出', () => {
    const s = snap('status-blackhole-taken.json')
    expect(takenLine(s)).toContain('被 utun7 上的路由占着')
    expect(takenLine(snap('status-udp.json'))).toBe('')
    const busy = snap('status-iface-busy.json')
    busy.status!.blackhole_warning = 'x'
    expect(takenLine(busy)).toBe('')
    s.status!.link_down = true
    expect(takenLine(s)).toBe('')
  })
})
