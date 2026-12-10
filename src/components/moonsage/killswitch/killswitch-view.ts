// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。断网保护（Z8h，Z8h 方案）怎么说话：从 moonsaged 现状里的 killswitch 那一块
// （Z8b 方案第六节）算出一句话、开关能不能点、现状几行、要提醒的事和例外表。纯函数，时刻、内核怎么跑由调用的人给。

import type { IntranetSnapshot } from '@/components/intranet/intranet-view'
import { ago } from '@/components/intranet/intranet-view'
import { countdown } from '@/components/moonsage/enroll/enroll-view'
import { IS_LINUX, IS_WINDOWS } from '@/components/moonsage/os'

/** Rust 的 killswitch::KsException（时刻是毫秒，没有是 null）。 */
interface KsException {
  source: string
  domain: string
  port: number
  proto: string
  addrs: string[]
  from: string
  resolved: number | null
}

/** Rust 的 killswitch::KillswitchStatus。 */
export interface KillswitchStatus {
  state: string
  gate?: string | null
  paused_until: number | null
  rules: string
  core: { pid: number; name: string; since: number | null } | null
  core_names: string[]
  pf_enabled: boolean
  tunnels: string[]
  egress: { interface: string; tunnel: boolean } | null
  physical: string
  awg_cidrs: string[]
  exceptions: KsException[]
  other_anchor: string
  checked: number | null
  error: string
}

/** App 自己的上网内核怎么跑（上游的 RunningMode；第一份运行状态还没到是 unknown）。 */
export type CoreRun = 'Service' | 'Sidecar' | 'NotRunning' | 'unknown'

/**
 * 断网保护这会儿是哪种（优先级自上而下）：
 * - unknown：连不上 moonsaged，不知道（开着的话规则照旧留在 pf 里，方案 N6），不能当成关；
 * - enroll：这台还没登记，moonsaged 在等批准，没带这一块；
 * - outdated：moonsaged 有现状、没有这一块：版本太旧；
 * - not_loaded：开着，规则没加上（加载失败，状态表 19），跟关着一样，不能亮绿；
 * - stuck：关了或在临时直连，pf 里它的规则却没撤掉（Z8b：state 不是 on、rules 是 core 或 blocked，错里带手工命令），
 *   外网可能还断着，不能说成「没开」；
 * - paused：临时直连中（14）；
 * - blocked：开着，内核不在或没认出来，外网断（2、23）；
 * - on：开着，内核在跑；
 * - off：关着（从没开过也是）。
 */
type KsKind =
  | 'unknown'
  | 'enroll'
  | 'outdated'
  | 'not_loaded'
  | 'stuck'
  | 'paused'
  | 'blocked'
  | 'on'
  | 'off'

export type KsTone = 'ok' | 'warn' | 'down' | 'off'

/** 颜色点、现状那几行的字色（MUI 主题色）。 */
export const KS_TONE_COLOR: Record<KsTone, string> = {
  ok: 'success.main',
  warn: 'warning.main',
  down: 'error.main',
  off: 'text.disabled',
}

export interface KsProblem {
  key: string
  severity: 'error' | 'warning' | 'info'
  /** 出了什么事 */
  text: string
  /** 该怎么办 */
  fix: string
  /** 能当场点的：installService 是装系统服务（同向导第二步那个按钮） */
  action?: 'installService'
}

interface KsRow {
  key: string
  label: string
  value: string
  tone?: 'ok' | 'warn' | 'down'
}

export interface KsView {
  kind: KsKind
  tone: KsTone
  /** 一句话：首页页签的说明、对话框和向导的大字 */
  title: string
  /** 开关的位置：开着、没加上、临时直连都算开（关要走 off） */
  checked: boolean
  /** 开关能不能点：不知道现状、旧版、没登记时不能 */
  canToggle: boolean
  /** 给不给「临时直连 5 分钟」：开着才给（关着时 moonsaged 也拒，方案 D7） */
  canPause: boolean
  /** 临时直连到点的时刻（只在 paused 时有），给「现在恢复」旁边的倒计时 */
  pausedUntil: number | null
  rows: KsRow[]
  problems: KsProblem[]
}

type T = (key: string, opts?: Record<string, unknown>) => string

const K = 'moonsage.killswitch'

function clock(ms: number): string {
  return new Date(ms).toTimeString().slice(0, 5)
}

function problems(
  ks: KillswitchStatus,
  kind: KsKind,
  blackhole: string,
  core: CoreRun,
  t: T,
): KsProblem[] {
  const out: KsProblem[] = []
  if (ks.error) {
    out.push({
      key: 'error',
      severity: 'error',
      text: t(`${K}.problem.error`, { error: ks.error }),
      fix: t(`${K}.fix.error`),
    })
  } else if (kind === 'not_loaded' || kind === 'stuck') {
    const key = kind === 'stuck' ? 'stuck' : 'notLoaded'
    out.push({
      key,
      severity: 'error',
      text: t(
        `${K}.problem.${key === 'stuck' && IS_WINDOWS ? 'stuckWin' : key === 'stuck' && IS_LINUX ? 'stuckLinux' : key}`,
      ),
      fix: t(`${K}.fix.error`),
    })
  }
  if (ks.other_anchor) {
    out.push({
      key: 'otherAnchor',
      severity: 'warning',
      text: t(`${K}.problem.otherAnchor`, { anchor: ks.other_anchor }),
      fix: t(`${K}.fix.otherAnchor`),
    })
  }
  if (kind === 'blocked') {
    const names = ks.core_names.join(t('moonsage.punct.list'))
    const which =
      core === 'Service'
        ? 'notRecognized'
        : core === 'Sidecar'
          ? 'sidecar'
          : core === 'NotRunning'
            ? 'coreStopped'
            : 'coreGone'
    out.push({
      key: which,
      severity:
        which === 'coreStopped' || which === 'coreGone' ? 'info' : 'warning',
      text: t(`${K}.problem.${which}`, { names }),
      fix: t(`${K}.fix.${which}`),
      ...(which === 'sidecar' ? { action: 'installService' as const } : {}),
    })
  }
  if (kind === 'on' && ks.egress && !ks.egress.tunnel) {
    out.push({
      key: 'egress',
      severity: 'info',
      text: t(`${K}.problem.egress`, { iface: ks.egress.interface }),
      fix: t(`${K}.fix.egress`),
    })
  }
  if (blackhole) {
    // 方案 D12：开着时 N4 那条规则把这条缝堵上了（临时直连时规则全撤）
    const covered = kind === 'on' || kind === 'blocked'
    out.push({
      key: 'blackhole',
      severity: 'warning',
      text: t(`${K}.problem.blackhole`, { warning: blackhole }),
      fix:
        t(covered ? `${K}.fix.blackholeCovered` : `${K}.fix.blackholeOpen`) +
        t(`${K}.fix.blackhole`),
    })
  }
  return out
}

function rows(ks: KillswitchStatus, kind: KsKind, now: number, t: T): KsRow[] {
  const out: KsRow[] = []
  if (kind !== 'off') {
    out.push({
      key: 'core',
      label: t(`${K}.row.core`),
      value: ks.core
        ? t(`${K}.value.coreRunning`, { name: ks.core.name, pid: ks.core.pid })
        : t(`${K}.value.coreMissing`, {
            names: ks.core_names.join(t('moonsage.punct.list')),
          }),
      tone: ks.core ? 'ok' : 'warn',
    })
  }
  const rules =
    kind === 'stuck'
      ? { value: t(`${K}.value.rulesStuck`), tone: 'down' as const }
      : ks.rules === 'core'
        ? { value: t(`${K}.value.rulesCore`), tone: 'ok' as const }
        : ks.rules === 'blocked'
          ? { value: t(`${K}.value.rulesBlocked`), tone: 'warn' as const }
          : kind === 'off'
            ? { value: t(`${K}.value.rulesOff`), tone: undefined }
            : kind === 'paused'
              ? { value: t(`${K}.value.rulesPaused`), tone: 'warn' as const }
              : { value: t(`${K}.value.rulesNone`), tone: 'down' as const }
  out.push({ key: 'rules', label: t(`${K}.row.rules`), ...rules })
  if (ks.egress) {
    out.push({
      key: 'egress',
      label: t(`${K}.row.egress`),
      value: t(
        ks.egress.tunnel
          ? `${K}.value.egressTunnel`
          : `${K}.value.egressPhysical`,
        { iface: ks.egress.interface },
      ),
      tone: ks.egress.tunnel ? 'ok' : undefined,
    })
  }
  const loaded = ks.rules === 'core' || ks.rules === 'blocked'
  out.push({
    key: 'dns',
    label: t(`${K}.row.dns`),
    value: t(loaded ? `${K}.value.dnsBlocked` : `${K}.value.dnsOpen`),
    tone: loaded ? 'ok' : undefined,
  })
  if (loaded && ks.awg_cidrs.length > 0) {
    out.push({
      key: 'awg',
      label: t(`${K}.row.awg`),
      value: t(`${K}.value.awgTunnelOnly`, {
        cidrs: ks.awg_cidrs.join(t('moonsage.punct.list')),
      }),
      tone: 'ok',
    })
  }
  if (ks.checked) {
    out.push({
      key: 'checked',
      label: t(`${K}.row.checked`),
      value: ago(ks.checked, now, t),
    })
  }
  return out
}

/** 断网保护的一句话、开关、现状几行、要提醒的事。 */
export function describeKillswitch(
  snap: IntranetSnapshot | null,
  core: CoreRun,
  now: number,
  t: T,
): KsView {
  const none = {
    checked: false,
    canToggle: false,
    canPause: false,
    pausedUntil: null,
    rows: [],
    problems: [],
  }
  const s = snap?.status
  if (!s) {
    return {
      ...none,
      kind: 'unknown',
      tone: 'warn',
      title: t(`${K}.title.unknown`, {
        message: snap?.error?.message ?? t('moonsage.intranet.notYet'),
      }),
    }
  }
  const ks = s.killswitch
  if (!ks) {
    const kind = s.enroll ? 'enroll' : 'outdated'
    return { ...none, kind, tone: 'off', title: t(`${K}.title.${kind}`) }
  }
  let kind: KsKind
  if (ks.state !== 'on' && (ks.rules === 'core' || ks.rules === 'blocked'))
    kind = 'stuck'
  else if (ks.state === 'paused') kind = 'paused'
  else if (ks.state === 'on') {
    kind =
      ks.rules === 'blocked'
        ? 'blocked'
        : ks.rules === 'core'
          ? 'on'
          : 'not_loaded'
  } else kind = 'off'

  const tone: KsTone =
    kind === 'on'
      ? 'ok'
      : kind === 'not_loaded' || kind === 'stuck'
        ? 'down'
        : kind === 'off'
          ? 'off'
          : 'warn'
  const until = kind === 'paused' ? ks.paused_until : null
  const noProxy = ks.gate === 'no_proxy'
  const reports = problems(ks, kind, s.blackhole_warning ?? '', core, t)
  if (noProxy) {
    const state = ks.state === 'off' ? 'off' : 'enabled'
    reports.unshift({
      key: 'noProxy',
      severity: state === 'off' ? 'info' : 'warning',
      text: t(`${K}.noProxy.${state}`),
      fix: t(`${K}.noProxy.${state}Fix`),
    })
  }
  let title: string
  if (kind === 'paused') {
    title = until
      ? t(`${K}.title.paused`, {
          time: clock(until),
          left: countdown(until, now),
        })
      : t(`${K}.title.pausedNoTime`)
  } else if (kind === 'blocked') {
    title = t(
      core === 'Service'
        ? `${K}.title.blockedUnrecognized`
        : core === 'Sidecar'
          ? `${K}.title.blockedSidecar`
          : `${K}.title.blocked`,
    )
  } else {
    title = t(`${K}.title.${kind}`)
  }
  return {
    kind,
    tone,
    title,
    // 没撤掉的：开关照记下的状态放，再点一次「关」moonsaged 会再撤一遍
    checked: kind === 'stuck' ? ks.state !== 'off' : kind !== 'off',
    canToggle: !noProxy || ks.state !== 'off',
    canPause: kind === 'on' || kind === 'blocked' || kind === 'not_loaded',
    pausedUntil: until,
    rows: rows(ks, kind, now, t),
    problems: reports,
  }
}

/**
 * 打开断网保护之前要不要先拦（主线 11-18）：内核不经系统服务、以普通用户跑时，moonsaged 永远认不出它（方案 D1），
 * 一开外网就全断。App 的内核以 sidecar 跑，或者没在跑、系统服务也用不了时拦；运行状态还没到时不拦。
 */
export function needsServiceFirst(
  run: { mode: string; serviceUsable: boolean } | null,
): boolean {
  if (!run) return false
  if (run.mode === 'Sidecar') return true
  return run.mode === 'NotRunning' && !run.serviceUsable
}

export interface KsExceptionRow {
  key: string
  domain: string
  port: number
  proto: 'tcp' | 'udp'
  manual: boolean
  /** 地址，几个用顿号隔开；没有是空 */
  addrs: string
  /** 地址从哪来：DoH 几分钟前、上次的结果、初始值、本身是 IP；没有地址时说暂时不通 */
  note: string
  /** 没有地址：这条暂时不通 */
  pending: boolean
}

/** 例外表：自动的（来自档案，只读）在前，手写的（能删）在后，各自照 moonsaged 给的顺序。 */
export function exceptionRows(
  ks: KillswitchStatus | null | undefined,
  now: number,
  t: T,
): KsExceptionRow[] {
  if (!ks) return []
  const all = ks.exceptions.map((e, i) => {
    const pending = e.addrs.length === 0
    const note = pending
      ? t(`${K}.from.none`)
      : e.from === 'doh' && e.resolved
        ? t(`${K}.from.dohAgo`, { ago: ago(e.resolved, now, t) })
        : e.from === 'cache' && e.resolved
          ? t(`${K}.from.cacheAgo`, { ago: ago(e.resolved, now, t) })
          : ['doh', 'cache', 'seed', 'ip'].includes(e.from)
            ? t(`${K}.from.${e.from}`)
            : e.from
    return {
      key: `${e.source}-${e.domain}-${e.port}-${e.proto}-${i}`,
      domain: e.domain,
      port: e.port,
      proto: (e.proto === 'udp' ? 'udp' : 'tcp') as 'tcp' | 'udp',
      manual: e.source === 'manual',
      addrs: e.addrs.join(t('moonsage.punct.list')),
      note,
      pending,
    }
  })
  return [...all.filter((r) => !r.manual), ...all.filter((r) => r.manual)]
}

/** 添加例外的输入：去掉两头空白、转小写。 */
export function normalizeDomain(s: string): string {
  return s.trim().toLowerCase()
}

// 和 src-tauri/src/moonsage/privileged.rs 的 host_ok 同一个白名单（那边还会再核一遍）
const LABEL = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/

/**
 * 添加一条例外之前核一遍，回出错的那句文案的键（moonsage.killswitch.add.*），没错回 null。
 * domain 要先过 normalizeDomain。是不是公网地址由 moonsaged 核。
 */
export function checkAllow(
  ks: KillswitchStatus | null | undefined,
  domain: string,
  port: number,
  proto: 'tcp' | 'udp',
): string | null {
  if (
    !domain ||
    domain.length > 253 ||
    !domain.split('.').every((l) => LABEL.test(l))
  )
    return 'badDomain'
  if (!Number.isInteger(port) || port < 1 || port > 65535) return 'badPort'
  const same = ks?.exceptions.find(
    (e) => e.domain === domain && e.port === port && e.proto === proto,
  )
  if (same) return same.source === 'manual' ? 'dupManual' : 'dupAuto'
  return null
}
