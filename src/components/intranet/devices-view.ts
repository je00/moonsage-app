// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「设备」页签（设计 6.6，Z7 设计稿 Devices、DevicesList、DevicesDown）怎么说话：纯函数，测试在 tests/moonsage/。
// 状态、排序、探测计划、断在哪一段都由 moonsaged 判（和 moonsage devices 同一个 Go 函数，Z8f 方案第一节 8），
// 这里只把它给的码换成字，再定图上每边放哪几张卡（每边最多 8 张，多的收成「+N 台」）。

import { surfaceTheme } from '@/pages/_theme'
import type {
  DirectPeer_Serialize,
  DirectStatus_Serialize,
  OpenKind,
} from '@/services/bindings'

type T = (key: string, opts?: Record<string, unknown>) => string

type Direction = 'mutual' | 'outbound' | 'inbound'
/** bad 端口不通、ok 可用、off 离线、quiet（VLESS）没流量、unknown 看不出、unseen 暂时看不到（本机到 VPS 断了） */
type DeviceState = 'bad' | 'ok' | 'off' | 'quiet' | 'unknown' | 'unseen'
/** 看哪一边：我可访问（outbound）、可访问我（inbound） */
export type Side = 'outbound' | 'inbound'

export interface DeviceScope {
  /** all（全部协议；带端口段时 TCP、UDP 只放这几段，X11）、tcp、udp；认不出是 unknown */
  protocol: string
  /** 闭区间端口段 */
  ports: number[][]
  /** 面板的原话 */
  text: string
}

interface DeviceOnline {
  /** AWG：recent、idle、never、unknown；VLESS：traffic、quiet、unknown；VPS：hub */
  state: string
  /** Unix 秒，按 VPS 的钟 */
  last_handshake: number | null
}

interface DevicePlan {
  ports: number[]
  skipped: number
  ping: boolean
  /** 什么都不探时为什么（码）：inbound_only、online_unknown、offline、no_address、outside_network、ranges、udp_only、unknown_scope、no_ports */
  reason: string
  ranges: boolean
  udp: boolean
}

interface PortResult {
  port: number
  ok: boolean
  rtt_ms: number | null
  /** refused、timeout、unreachable、error */
  fail: string
}

interface PingResult {
  ok: boolean
  rtt_ms: number | null
  /** no_reply、no_permission */
  fail: string
}

interface Measured {
  ports: PortResult[]
  ping: PingResult | null
  /** 测的时刻（毫秒） */
  at: number | null
}

interface DeviceConn {
  port: number
  inbound: boolean
}

interface Conclusion {
  /** 断在第几段：1、2、3；0 是没断 */
  segment: number
  code: string
  /** 没通的端口；其中拒绝连接的（refused）、没有应答的（silent） */
  ports: number[]
  refused: number[]
  silent: number[]
}

export interface Device {
  name: string
  kind: string
  address: string
  direction: Direction
  state: DeviceState
  pinned: boolean
  online: DeviceOnline
  domains: string[]
  /** 我可访问它的范围 */
  outbound: DeviceScope[]
  /** 它可访问我的范围 */
  inbound: DeviceScope[]
  plan: DevicePlan | null
  measured: Measured | null
  connections: DeviceConn[]
  conclusion: Conclusion
}

interface DevicesLine {
  node: string
  down: boolean
  /** 断了为什么（码）：daemon（moonsaged 判断断了）、unreachable（设备接口连不上、探测口也不回）、link_down（手动断开） */
  reason: string
  path: string
  udp_entry: string
  rtt_ms: number | null
  rtt_fail: string
}

export interface DevicesView {
  node: string
  panel_url?: string | null
  /** VPS 的钟（Unix 秒）；本机线路断了、还没取到过时是 0 */
  vps_now: number
  online_available: boolean
  line: DevicesLine
  /** 设备列表是本机缓存里的旧的（本机到 VPS 断了） */
  stale: boolean
  connections_err: string
  /** 刚测过：这一轮没探（moonsaged 限频） */
  probe_limited: boolean
  /** 期限到了还没探完：这一轮测的都不算 */
  probe_cut: boolean
  /** 连接表里读不懂、跳过的行数 */
  connections_skipped: number
  devices: Device[]
}

/** 图上每边最多几张卡（设计 6.6）：多的收成一张「+N 台」，它也算一张。 */
export const GRAPH_MAX = 8

function onSide(d: Device, side: Side): boolean {
  return d.direction === 'mutual' || d.direction === side
}

/** 这一边的设备，照 moonsaged 排好的顺序。 */
export function sideDevices(view: DevicesView, side: Side): Device[] {
  return view.devices.filter((d) => onSide(d, side))
}

function isOnline(d: Device): boolean {
  return ['recent', 'hub', 'traffic'].includes(d.online.state)
}

function isOffline(d: Device): boolean {
  return ['idle', 'never', 'quiet'].includes(d.online.state)
}

export interface GraphMore {
  count: number
  online: number
  offline: number
}

/** 图上这一边放哪几张卡：VPS 在中间，不算卡；超过 GRAPH_MAX 时放前 GRAPH_MAX-1 张，剩下的收成一张。 */
export function graphCards(
  view: DevicesView,
  side: Side,
): { cards: Device[]; more: GraphMore | null } {
  const list = sideDevices(view, side).filter((d) => d.kind !== 'vps')
  if (list.length <= GRAPH_MAX) return { cards: list, more: null }
  const cards = list.slice(0, GRAPH_MAX - 1)
  const rest = list.slice(GRAPH_MAX - 1)
  return {
    cards,
    more: {
      count: rest.length,
      online: rest.filter(isOnline).length,
      offline: rest.filter(isOffline).length,
    },
  }
}

/** 搜设备：名称、地址、内网域名、授权里的端口（单个端口落在段里也算）。 */
export function matches(d: Device, query: string): boolean {
  const q = query.trim().toLowerCase()
  if (!q) return true
  if (d.name.toLowerCase().includes(q)) return true
  if (d.address.includes(q)) return true
  if (d.domains.some((x) => x.toLowerCase().includes(q))) return true
  const port = /^\d{1,5}$/.test(q) ? Number(q) : 0
  return (
    port > 0 &&
    [...d.outbound, ...d.inbound].some((s) => covers(s, port, false))
  )
}

/**
 * 这条授权放不放这个 TCP 端口。all 不带端口段的全放；带端口段的（X11：VPS 开着临时端口拦截时
 * 「全部协议 · 1-49151」）照段判。allowAll 为 false 时 all 一律不算（搜索、快捷入口只认写明的端口）。
 */
function covers(s: DeviceScope, port: number, allowAll = true): boolean {
  if (s.protocol === 'all')
    return allowAll && (s.ports.length === 0 || inRanges(s, port))
  if (s.protocol !== 'tcp') return false
  return inRanges(s, port)
}

function inRanges(s: DeviceScope, port: number): boolean {
  return s.ports.some(([lo, hi]) => lo <= port && port <= hi)
}

function allows(scopes: DeviceScope[], port: number): boolean {
  return scopes.some((s) => covers(s, port))
}

/** 一个端口叫什么（卡片上「正在连 · SSH」）。 */
function serviceName(port: number, t: T): string {
  const key = SERVICES[port]
  return key ? t(`moonsage.devices.service.${key}`) : `:${port}`
}

const SERVICES: Record<number, string> = {
  22: 'ssh',
  80: 'web',
  443: 'web',
  445: 'smb',
  3389: 'rdp',
  5900: 'vnc',
}

const ms = (v: number | null | undefined) =>
  v == null ? '' : v < 1 ? '<1 ms' : `${Math.round(v)} ms`

/** 多久以前，按 VPS 的钟（握手是 VPS 记的，不用本机的钟）。 */
function vpsAgo(view: DevicesView, sec: number | null, t: T): string {
  if (sec == null || !view.vps_now) return ''
  const s = Math.max(0, view.vps_now - sec)
  if (s < 60) return t('moonsage.time.secondsAgo', { n: s })
  if (s < 3600) return t('moonsage.time.minutesAgo', { n: Math.floor(s / 60) })
  if (s < 86400) return t('moonsage.time.hoursAgo', { n: Math.floor(s / 3600) })
  return t('moonsage.time.daysAgo', { n: Math.floor(s / 86400) })
}

function failedPorts(d: Device): number[] {
  return (d.measured?.ports ?? []).filter((p) => !p.ok).map((p) => p.port)
}

export type Tone = 'ok' | 'bad' | 'off' | 'muted'

/** 设备类型的颜色：主题的设备语义色（_theme.tsx 的 surfaceTheme），认不得的类型当 AWG。 */
export function kindColor(kind: string, mode: 'light' | 'dark'): string {
  const tokens = surfaceTheme[mode]
  return kind === 'vless' || kind === 'vps' ? tokens[kind] : tokens.awg
}

/** 卡片上那一行：圆点颜色加一句（设计稿 Devices）。 */
export function cardLine(
  view: DevicesView,
  d: Device,
  t: T,
): { tone: Tone; text: string } {
  const k = 'moonsage.devices.card'
  switch (d.state) {
    case 'unseen':
      return { tone: 'muted', text: t(`${k}.unseen`) }
    case 'bad':
      return {
        tone: 'bad',
        text: t(`${k}.bad`, {
          ports: failedPorts(d).join(t('moonsage.punct.list')),
        }),
      }
    case 'off':
      return {
        tone: 'off',
        text:
          d.online.state === 'never'
            ? t(`${k}.never`)
            : t(`${k}.off`, { ago: vpsAgo(view, d.online.last_handshake, t) }),
      }
    case 'quiet':
      return { tone: 'off', text: t(`${k}.quiet`) }
    case 'unknown':
      return { tone: 'muted', text: t(`${k}.unknown`) }
  }
  if (d.kind === 'vless') return { tone: 'ok', text: t(`${k}.traffic`) }
  if (d.connections.length > 0) {
    return {
      tone: 'ok',
      text: t(`${k}.connected`, {
        service: serviceName(d.connections[0].port, t),
      }),
    }
  }
  const m = d.measured
  if (m && m.ports.length > 0) {
    const best = Math.min(...m.ports.map((p) => p.rtt_ms ?? Infinity))
    return {
      tone: 'ok',
      text: t(`${k}.ok`, { rtt: Number.isFinite(best) ? ms(best) : '' }),
    }
  }
  if (m?.ping) {
    return {
      tone: 'ok',
      text: m.ping.ok ? t(`${k}.pingOk`) : t(`${k}.pingNoReply`),
    }
  }
  if (d.plan && (d.plan.ports.length > 0 || d.plan.ping)) {
    return { tone: 'ok', text: t(`${k}.notProbed`) }
  }
  return { tone: 'ok', text: t(`${k}.online`) }
}

/** 列表「在线」一栏（第 2 段，VPS 看握手）。 */
export function onlineText(view: DevicesView, d: Device, t: T): string {
  const k = 'moonsage.devices.online'
  if (d.state === 'unseen') return t(`${k}.unseen`)
  const ago = vpsAgo(view, d.online.last_handshake, t)
  switch (d.online.state) {
    case 'hub':
      return t(`${k}.hub`)
    case 'recent':
      return t(`${k}.recent`, { ago })
    case 'idle':
      return t(`${k}.idle`, { ago })
    case 'never':
      return t(`${k}.never`)
    case 'traffic':
      return t(`${k}.traffic`)
    case 'quiet':
      return t(`${k}.quiet`)
  }
  return t(`${k}.unknown`)
}

/** 列表「端口」一栏、第 3 段：每个端口通不通，没探的说为什么。 */
export function portText(d: Device, now: number, t: T): string {
  const k = 'moonsage.devices.port'
  if (d.state === 'unseen') return '—'
  const plan = d.plan
  const m = d.measured
  if (!m) {
    if (plan && (plan.ports.length > 0 || plan.ping)) return t(`${k}.notProbed`)
    return plan?.reason ? t(`${k}.reason.${plan.reason}`) : '—'
  }
  const parts = m.ports.map((p) =>
    p.ok
      ? t(`${k}.ok`, { port: p.port, rtt: ms(p.rtt_ms) })
      : t(`${k}.fail.${p.fail || 'error'}`, { port: p.port }),
  )
  if (m.ping) {
    // 全部协议带端口段的（X11）也 ping，但不是「全范围，只 ping」
    const ranged = !!plan && (plan.ranges || plan.ports.length > 0)
    const fail = m.ping.fail || 'no_reply'
    parts.push(
      m.ping.ok
        ? t(ranged ? `${k}.pingOkRanged` : `${k}.pingOk`, {
            rtt: ms(m.ping.rtt_ms),
          })
        : t(
            ranged && fail === 'no_reply'
              ? `${k}.pingNoReplyRanged`
              : `${k}.ping.${fail}`,
          ),
    )
  }
  if (plan?.skipped) parts.push(t(`${k}.skipped`, { n: plan.skipped }))
  if (plan?.ranges) parts.push(t(`${k}.ranges`))
  if (plan?.udp) parts.push(t(`${k}.udp`))
  const text = parts.join(t('moonsage.devices.sepParts'))
  // 不是这一轮测的：写明是多久以前（moonsaged 记着上次的，10 分钟作废）
  if (m.at && now - m.at >= 60_000) {
    return `${text}${t(`${k}.measuredAgo`, { n: Math.floor((now - m.at) / 60_000) })}`
  }
  return text
}

/** 列表「正在连」一栏：本机连它、它连本机，按端口说。 */
export function connText(d: Device, t: T): string {
  const k = 'moonsage.devices.conn'
  const seen = new Set<string>()
  const parts: string[] = []
  for (const c of d.connections) {
    const s = c.inbound
      ? t(`${k}.in`, { service: serviceName(c.port, t) })
      : t(`${k}.out`, { service: serviceName(c.port, t) })
    if (!seen.has(s)) {
      seen.add(s)
      parts.push(s)
    }
  }
  return parts.join(t('moonsage.devices.sep'))
}

/** 这一边的授权范围，照面板的原话。 */
export function scopeText(scopes: DeviceScope[], t: T): string {
  return scopes.map((s) => s.text).join(t('moonsage.devices.sep'))
}

export type Mark = 'ok' | 'bad' | 'off' | 'na'

export interface Segment {
  mark: Mark
  title: string
  text: string
}

/** 本机 → VPS 那一段的字（也用在图上本机到 VPS 那条线）。 */
export function lineText(view: DevicesView, t: T): string {
  const k = 'moonsage.devices.line'
  const l = view.line
  if (l.down) return t(`${k}.down.${l.reason || 'daemon'}`)
  const path =
    l.path === 'tcp'
      ? t(`${k}.tcp`)
      : t(`${k}.udp`, {
          entry: t(`moonsage.devices.entry.${l.udp_entry}`, {
            defaultValue: l.udp_entry,
          }),
        })
  if (l.rtt_ms != null) return `${path} · ${ms(l.rtt_ms)}`
  return path
}

/** 图上本机到 VPS 那条线上的字：只说 UDP / TCP 和延迟，断了说断了（设计稿 Devices、DevicesDown）。 */
export function lineShort(view: DevicesView, t: T): string {
  const l = view.line
  if (l.down)
    return t(
      `moonsage.devices.lineShort.${l.reason === 'link_down' ? 'link_down' : 'down'}`,
    )
  const path = l.path === 'tcp' ? 'TCP' : 'UDP'
  return l.rtt_ms != null ? `${path} · ${ms(l.rtt_ms)}` : path
}

/** 选中一台：三段路径（设计 6.6「选中一台：右侧看路径」）。 */
export function segments(
  view: DevicesView,
  d: Device,
  now: number,
  t: T,
): Segment[] {
  const k = 'moonsage.devices.seg'
  const unseen = d.state === 'unseen'
  const s1: Segment = {
    mark: view.line.down ? 'bad' : 'ok',
    title: t(`${k}.one`),
    text: lineText(view, t),
  }
  let s2: Segment
  const title2 = t(`${k}.two`, { name: d.name })
  if (unseen) s2 = { mark: 'na', title: title2, text: t(`${k}.unseen2`) }
  else if (d.kind === 'vps')
    s2 = { mark: 'na', title: title2, text: t(`${k}.isVps`) }
  else if (d.kind === 'vless')
    s2 = {
      mark: d.online.state === 'traffic' ? 'ok' : 'na',
      title: title2,
      text: onlineText(view, d, t),
    }
  else {
    const ago = vpsAgo(view, d.online.last_handshake, t)
    const map: Record<string, Segment> = {
      recent: { mark: 'ok', title: title2, text: t(`${k}.recent`, { ago }) },
      idle: { mark: 'off', title: title2, text: t(`${k}.idle`, { ago }) },
      never: { mark: 'off', title: title2, text: t(`${k}.never`) },
    }
    s2 = map[d.online.state] ?? {
      mark: 'na',
      title: title2,
      text: t(`${k}.unknown`),
    }
  }
  const title3 = t(`${k}.three`, { name: d.name })
  let s3: Segment
  if (unseen) s3 = { mark: 'na', title: title3, text: t(`${k}.unseen3`) }
  else if (d.measured) {
    const bad = failedPorts(d).length > 0
    s3 = { mark: bad ? 'bad' : 'ok', title: title3, text: portText(d, now, t) }
  } else s3 = { mark: 'na', title: title3, text: portText(d, now, t) }
  return [s1, s2, s3]
}

export type DirectStatus = DirectStatus_Serialize
type DirectPeer = DirectPeer_Serialize

/**
 * 设备命令失败时给人看的那句（Z8j）：Tauri 命令回的是结构化的错（CommandFailure，字在 detail 里），
 * 不是 Error，直接 String() 会成「[object Object]」。
 */
export function failureText(e: unknown): string {
  if (e instanceof Error) return e.message
  if (
    e &&
    typeof e === 'object' &&
    'detail' in e &&
    typeof (e as { detail: unknown }).detail === 'string'
  )
    return (e as { detail: string }).detail
  return String(e)
}

/** 和这台之间的包走哪条路（Z13d 打洞直连，Z8j）：direct 是包走直连，text 是给人看的一句（说法同 moonsage status）。 */
export interface Route {
  direct: boolean
  text: string
}

/** 直连名单里的这一台（按内网地址对）。 */
function directPeer(
  direct: DirectStatus | null | undefined,
  d: Device,
): DirectPeer | null {
  return direct?.peers.find((p) => p.address === d.address) ?? null
}

/**
 * 和这台之间的包走哪条路。没有直连那一块（旧版 moonsaged）、对方是 VPS、不是 AWG 设备的回 null（都经 VPS，不用说）；
 * 不在直连名单里的说「经 VPS」和怎么才进名单。说法照 moonsage status 的直连那几行（Go 的 directLine）。
 */
export function routeText(
  direct: DirectStatus | null | undefined,
  d: Device,
  now: number,
  t: T,
): Route | null {
  if (!direct || d.kind !== 'awg') return null
  const k = 'moonsage.devices.route'
  const p = directPeer(direct, d)
  if (!p) return { direct: false, text: t(`${k}.notListed`) }
  const via = p.via ? t(`${k}.via.${p.via}`, { defaultValue: p.via }) : ''
  if (p.path === 'direct') {
    const text = p.direct_rtt_ms
      ? t(`${k}.directRtt`, { via, rtt: p.direct_rtt_ms })
      : t(`${k}.direct`, { via })
    return { direct: true, text }
  }
  let text: string
  if (p.path === 'handshake')
    text = via ? t(`${k}.handshake`, { via }) : t(`${k}.handshakeNoVia`)
  else if (p.path === 'trying') text = t(`${k}.trying`)
  else text = t(`${k}.${p.state}`, { defaultValue: t(`${k}.relay`) })
  if (p.fails > 0) {
    const wait = p.retry != null ? Math.ceil((p.retry - now) / 60_000) : 0
    text +=
      wait > 0
        ? t(`${k}.retryIn`, { n: p.fails, min: wait })
        : t(`${k}.fails`, { n: p.fails })
  }
  return { direct: false, text }
}

/** 一句话说断在哪（码由 moonsaged 判，Go 的 devices.Conclude）。 */
export function conclusionText(view: DevicesView, d: Device, t: T): string {
  const c = d.conclusion
  const reason = d.plan?.reason
  const sep = t('moonsage.devices.sep')
  return t(`moonsage.devices.conclusion.${c.code}`, {
    name: d.name,
    ports: c.ports.join(sep),
    refused: (c.refused ?? []).join(sep),
    silent: (c.silent ?? []).join(sep),
    ago: vpsAgo(view, d.online.last_handshake, t),
    why: reason ? t(`moonsage.devices.port.reason.${reason}`) : '',
    defaultValue: '',
  })
}

type ActionKind = 'ssh' | 'web' | 'rdp' | 'vnc' | 'copy'

export interface DeviceAction {
  kind: ActionKind
  /** 复制的字；打开的那几样是给人看的地址，真正打开时 Rust 照 open 和内网地址重拼（moonsage_open_device） */
  value: string
  open?: OpenKind
}

/** 选中设备的操作（设计 6.6）：照我可访问它的授权给，地址用内网地址。 */
export function actions(d: Device): DeviceAction[] {
  if (!d.address || d.direction === 'inbound') return []
  const out = d.outbound
  const list: DeviceAction[] = []
  const named = (port: number) => out.some((s) => covers(s, port, false))
  if (allows(out, 22)) list.push({ kind: 'ssh', value: `ssh ${d.address}` })
  if (named(443))
    list.push({ kind: 'web', value: `https://${d.address}/`, open: 'https' })
  else if (named(80))
    list.push({ kind: 'web', value: `http://${d.address}/`, open: 'http' })
  if (named(3389))
    list.push({
      kind: 'rdp',
      value: `rdp://full%20address=s:${d.address}:3389`,
      open: 'rdp',
    })
  if (named(5900))
    list.push({ kind: 'vnc', value: `vnc://${d.address}`, open: 'vnc' })
  list.push({ kind: 'copy', value: d.address })
  return list
}

/** 能不能「重测这台」：moonsaged 给的计划里有要探的。 */
export function canProbe(d: Device): boolean {
  return (
    d.state !== 'unseen' && !!d.plan && (d.plan.ports.length > 0 || d.plan.ping)
  )
}

/** 「在面板里看全网」：本机对 VPS 的授权放面板端口（Z8f 方案第一节 7）。不放是 null。 */
export function panelLink(view: DevicesView): string | null {
  const vps = view.devices.find(
    (d) => d.kind === 'vps' && onSide(d, 'outbound'),
  )
  if (!vps || !view.panel_url) return null
  try {
    const panel = new URL(view.panel_url)
    if (!['http:', 'https:'].includes(panel.protocol)) return null
    const port = Number(panel.port || (panel.protocol === 'https:' ? 443 : 80))
    return allows(vps.outbound, port)
      ? new URL('/network/topology/', panel).href
      : null
  } catch {
    return null
  }
}
