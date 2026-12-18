// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「内网」页、首页卡怎么说话：从 moonsaged 的现状算出大字、小字和颜色。纯函数，时刻由调用的人给。

import type { EnrollStatus } from '@/components/moonsage/enroll/enroll-view'
import type { KillswitchStatus } from '@/components/moonsage/killswitch/killswitch-view'
import type { DirectStatus_Serialize } from '@/services/bindings'

export const INTRANET_PATH = '/intranet'

type TrayState = 'udp' | 'tcp' | 'down' | 'switching'
export type Pin = 'auto' | 'udp' | 'tcp'

interface IntranetStatus {
  version: string
  node: string
  started: number | null
  path: string
  phase: string
  pin: string
  udp_entry: string
  /** 档案里各 UDP 入口的名字（Z8d）；旧版 moonsaged 没有 */
  udp_entries?: string[]
  tcp_available: boolean
  down: boolean
  down_since: number | null
  tcp_since: number | null
  next_try: number | null
  lock_until: number | null
  last_switch: number | null
  last_switch_why: string
  switches_24h: number
  interface: string
  awg_ok: boolean
  endpoint: string
  handshake: number | null
  address: string
  link_down: boolean
  link_since: number | null
  home: {
    state: string
    why: string
    network: string
    since: number | null
  } | null
  /** 待登记（Z8e）：还没有档案、moonsaged 在等批准；平常没有 */
  enroll?: EnrollStatus | null
  /** 断网保护（Z8h）：带断网保护的 moonsaged 才有 */
  killswitch?: KillswitchStatus | null
  /** 打洞直连（Z13d）：新版 moonsaged 才有 */
  direct?: DirectStatus_Serialize | null
  /** 内网那一段被别的路由占着时的说明（Z8b 方案 D12）；没有是空 */
  blackhole_warning?: string
  /** 网卡没起来、因为隧道地址被别的网卡占着（Z9e，Windows）；这时 down 是 true、停在稳定那一步。旧版 moonsaged 没有 */
  iface_busy?: string
  profile_pending?: boolean
}

export interface IntranetSnapshot {
  status: IntranetStatus | null
  service_update?: string | null
  error: { kind: string; message: string } | null
  tray: TrayState
  at: number
}

export interface IntranetView {
  title: string
  detail: string
  tone: 'ok' | 'warn' | 'down'
}

type T = (key: string, opts?: Record<string, unknown>) => string

// 和 src-tauri/src/moonsage/tray_state.rs 一样：断了 60 秒内还在换端口、进 TCP 算切换中
const TRANSITIONAL = [
  'port',
  'enter-tcp',
  'try',
  'tcp-restart',
  'pull',
  'restart',
]
const DOWN_GRACE_MS = 60_000

/** 多久以前：「41 秒前」「1 分钟前」「2 小时前」「3 天前」 */
export function ago(then: number, now: number, t: T): string {
  const s = Math.max(0, Math.floor((now - then) / 1000))
  if (s < 60) return t('moonsage.time.secondsAgo', { n: s })
  if (s < 3600) return t('moonsage.time.minutesAgo', { n: Math.floor(s / 60) })
  if (s < 86400) return t('moonsage.time.hoursAgo', { n: Math.floor(s / 3600) })
  return t('moonsage.time.daysAgo', { n: Math.floor(s / 86400) })
}

/** 多久以后，按分钟往上取整，至少 1 分钟 */
function minutesUntil(then: number, now: number): number {
  return Math.max(1, Math.ceil((then - now) / 60_000))
}

function tcpReason(s: IntranetStatus, now: number, t: T): string {
  if (s.pin === 'tcp') return t('moonsage.intranet.reason.pinnedTcp')
  if (s.lock_until && s.lock_until > now)
    return t('moonsage.intranet.reason.locked', {
      time: new Date(s.lock_until).toTimeString().slice(0, 5),
    })
  if (s.next_try && s.next_try > now)
    return t('moonsage.intranet.reason.retryIn', {
      n: minutesUntil(s.next_try, now),
    })
  return ''
}

function detailLine(s: IntranetStatus, now: number, t: T): string {
  const parts: string[] = []
  if (s.address)
    parts.push(t('moonsage.intranet.address', { address: s.address }))
  parts.push(
    s.handshake
      ? t('moonsage.intranet.handshake', { ago: ago(s.handshake, now, t) })
      : t('moonsage.intranet.noHandshake'),
  )
  parts.push(t('moonsage.intranet.switches', { n: s.switches_24h }))
  return parts.join(' · ')
}

/** 「内网」页和首页卡的大字、小字、颜色。 */
export function describeIntranet(
  snap: IntranetSnapshot,
  now: number,
  t: T,
): IntranetView {
  const s = snap.status
  if (!s) {
    return {
      title: snap.error?.message ?? t('moonsage.intranet.notYet'),
      detail: '',
      tone: 'down',
    }
  }
  if (s.enroll) {
    // 待登记（Z8e）：还没有档案，后面的线路、握手都没有
    return {
      title: t('moonsage.enroll.notEnrolled'),
      detail: t('moonsage.enroll.notEnrolledDetail', { name: s.enroll.name }),
      tone: 'down',
    }
  }
  if (s.link_down) {
    // 断开时不写握手、切换次数：那是断开前的，和状态对不上（主线 11-17 看截图）
    const parts = s.address
      ? [t('moonsage.intranet.address', { address: s.address })]
      : []
    parts.push(t('moonsage.intranet.pausedDetail'))
    return {
      title: t('moonsage.intranet.linkDown', {
        ago: ago(s.link_since ?? now, now, t),
      }),
      detail: parts.join(' · '),
      tone: 'down',
    }
  }
  if (s.iface_busy) {
    // 网卡没起来（Z9e 方案 E6 第 4 条）：不在抢救，画断开，带出原因和办法
    return {
      title: t('moonsage.intranet.ifaceBusy'),
      detail: t('moonsage.intranet.ifaceBusyDetail', { why: s.iface_busy }),
      tone: 'down',
    }
  }
  const detail = detailLine(s, now, t)
  if (s.down) {
    const since = s.down_since ?? now
    if (TRANSITIONAL.includes(s.phase) && now - since <= DOWN_GRACE_MS) {
      return {
        title: t('moonsage.intranet.switching', {
          secs: Math.floor((now - since) / 1000),
        }),
        detail,
        tone: 'warn',
      }
    }
    return {
      title: t('moonsage.intranet.down', { ago: ago(since, now, t) }),
      detail,
      tone: 'down',
    }
  }
  if (s.path === 'tcp') {
    const reason = tcpReason(s, now, t)
    return {
      title:
        t('moonsage.intranet.connectedTcp') +
        (reason ? t('moonsage.intranet.paren', { reason }) : ''),
      detail,
      tone: 'warn',
    }
  }
  return {
    title: s.udp_entry
      ? t('moonsage.intranet.connectedUdpEntry', { entry: s.udp_entry })
      : t('moonsage.intranet.connectedUdp'),
    detail,
    tone: 'ok',
  }
}

export interface LineState {
  name: 'udp' | 'udpPlain' | 'tcp'
  /** UDP 入口的名字（主入口、备用 1……）；TCP 那行、没有名字时没有 */
  entry?: string
  state: 'inUse' | 'standby' | 'standbyTcp' | 'unavailable' | 'down' | 'off'
  tone: 'success' | 'default' | 'warning'
}

/**
 * 线路卡：每个 UDP 入口一行（照档案的顺序，Status 的 udp_entries，Z8d），再加 TCP 备用线路一行。
 * 在用的入口是 udp_entry；走 TCP 时 UDP 那几行都待命。没有现状时一行都不列。
 */
export function lineStates(snap: IntranetSnapshot): LineState[] {
  const s = snap.status
  if (!s) return []
  const entries = s.udp_entries?.length
    ? s.udp_entries
    : [s.udp_entry].filter(Boolean)
  const udp = (
    entry: string | undefined,
    state: LineState['state'],
    tone: LineState['tone'],
  ): LineState =>
    entry
      ? { name: 'udp', entry, state, tone }
      : { name: 'udpPlain', state, tone }
  const rows = entries.length ? entries : [undefined]
  if (s.link_down) {
    // 手动断开了：都不在用
    return [
      ...rows.map((e) => udp(e, 'off', 'default')),
      { name: 'tcp', state: 'off', tone: 'default' },
    ]
  }
  const onTcp = s.path === 'tcp'
  const udps = rows.map((e) => {
    const current = rows.length === 1 || e === s.udp_entry
    if (onTcp || !current) return udp(e, 'standby', 'default')
    return s.down ? udp(e, 'down', 'warning') : udp(e, 'inUse', 'success')
  })
  const tcp: LineState = !s.tcp_available
    ? { name: 'tcp', state: 'unavailable', tone: 'default' }
    : !onTcp
      ? { name: 'tcp', state: 'standbyTcp', tone: 'default' }
      : s.down
        ? { name: 'tcp', state: 'down', tone: 'warning' }
        : { name: 'tcp', state: 'inUse', tone: 'success' }
  return [...udps, tcp]
}

/**
 * 连接开关是不是开着。开关表示 link 的选择（moonsage link up|down），不表示通不通：
 * 只有手动断开才是关，断线时保持开、状态写断开（主线 11-17 看截图）。
 */
export function isConnected(snap: IntranetSnapshot): boolean {
  const s = snap.status
  return !!s && !s.link_down
}

/**
 * 内网被别人占着那一句（moonsaged 给的原文：macOS 是黑洞没加上，Windows 是别的网卡占着网段，Z9e 方案 E6 第 3 条），
 * 首页卡和「内网」页都出。手动断开、网卡没起来时不出（那两种各有自己的说法）。
 */
export function takenLine(snap: IntranetSnapshot): string {
  const s = snap.status
  if (!s || s.link_down || s.iface_busy) return ''
  return s.blackhole_warning ?? ''
}

/** 在家直连那一行；手动断开、没有这一项（旧版 moonsaged、没登记家里网络）时不写。 */
export function homeLine(snap: IntranetSnapshot, t: T): string {
  const s = snap.status
  const h = s?.home
  if (!s || !h || s.link_down) return ''
  if (h.state === 'home')
    return t('moonsage.intranet.home.in', { network: h.network })
  if (h.state === 'away') return t('moonsage.intranet.home.away')
  return t('moonsage.intranet.home.other', { why: h.why })
}

/** 三段选择选中的那一段；没有现状时谁都不选。 */
export function selectedPin(snap: IntranetSnapshot): Pin | null {
  const p = snap.status?.pin
  return p === 'auto' || p === 'udp' || p === 'tcp' ? p : null
}

/**
 * 存过的导航顺序里没有「内网」：补在「首页」后面（上游会把新页排到最后）。
 * 没存过（null、undefined）原样返回，上游按默认顺序排。
 */
export function withIntranetAfterHome<O extends string[] | null | undefined>(
  order: O,
): O {
  if (!Array.isArray(order) || order.includes(INTRANET_PATH)) return order
  const home = order.indexOf('/')
  const next = [...order]
  next.splice(home + 1, 0, INTRANET_PATH)
  return next as O
}

/** 存过的首页卡设置里没有「内网」这一项时，当显示。 */
export function isIntranetCardVisible(
  cards: Record<string, boolean> | undefined,
): boolean {
  return cards?.intranet !== false
}
