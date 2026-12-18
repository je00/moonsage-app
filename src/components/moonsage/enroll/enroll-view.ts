// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。首次运行向导（Z8e，Z8e 方案）显示哪一步、倒计时、二维码什么时候出、什么时候自动进向导。
// 纯函数，时刻由调用的人给。

import type { IntranetSnapshot } from '@/components/intranet/intranet-view'
import { IS_LINUX } from '@/components/moonsage/os'
import type { BundleView } from '@/services/bindings'

export const ENROLL_PATH = '/enroll'

/** 登记到哪了（Rust 的 ctl::EnrollStatus；时刻是毫秒，没有是 null）。不带秘密。 */
export interface EnrollStatus {
  phase: string
  name: string
  fingerprint: string
  front: string
  panel: string
  created: number | null
  code_expires: number | null
  give_up: number | null
  polled: number | null
  poll_err: string
  why: string
}

/** 二维码内容（登记码、批准页地址）：只拿来画二维码、给复制，不打日志。 */
interface EnrollCode {
  code: string
  url: string
}

/** Rust 的 enroll::EnrollView：向导开着时每 2 秒问一次 moonsaged。 */
export interface EnrollViewData {
  installed: boolean
  /** moonsaged 装成服务了没有（launchd 配置在不在） */
  service_installed?: boolean
  enroll: EnrollStatus | null
  code: EnrollCode | null
  error: { kind: string; message: string } | null
  /** App 带的 moonsaged（Z8g）；旧的样本、测试里可以没有 */
  bundle?: BundleView | null
}

/**
 * 向导这一步该显示什么：
 * - install：没装、App 带着 moonsaged、App 在「应用程序」里：给「安装 MoonSage 服务」按钮（Z8g）；
 * - move_app：没装、App 带着、但 App 不在「应用程序」里：先叫挪进去，不给装（Z8g 第一节 7）；
 * - not_installed：没装、App 没带（开发构建）：照 Z8e 给装的那行命令；
 * - form：装了程序、服务没装：填设备名、前门，点「生成登记码」；
 * - starting：点了生成登记码、离线导入、导入配置，正在注册、起服务（或刚起、控制口还没答话）：不算没在跑；
 * - stopped：服务装好了（登记过或导入过）只是 moonsaged 没在跑：说怎么拉起来，不给表单；
 * - waiting：等批准，出二维码；
 * - code_gone：5 分钟到了，二维码收起来，还在接晚批准的；
 * - void：作废、撤销、失败：给「重新生成」；
 * - done：登记成了（或本来就装好了），第二步；
 * - error：看不到 moonsaged（不在 admin 组、没回话……），照原文说。
 */
export type EnrollStage =
  | 'install'
  | 'move_app'
  | 'not_installed'
  | 'form'
  | 'starting'
  | 'stopped'
  | 'waiting'
  | 'code_gone'
  | 'void'
  | 'done'
  | 'error'

/** 起服务的那件事成了以后，控制口还没答话也先等着的时长：Windows 11 上从起服务到出二维码约 17 秒。 */
export const STARTING_GRACE_MS = 60_000

/** 跑一件会注册、起服务的事（生成登记码、离线导入、导入配置）：跑着时和成了以后一会儿向导显示「正在起」。 */
export type Starting = (run: () => Promise<boolean>) => Promise<boolean>

/** startingUntil：这之前 moonsaged 没答话算正在起（跑着时是 Infinity，没在起是 0）。 */
export function enrollStage(
  snap: IntranetSnapshot,
  data: EnrollViewData | null,
  now: number,
  linux = IS_LINUX,
  startingUntil = 0,
): EnrollStage {
  const e = snap.status?.enroll ?? data?.enroll ?? null
  if (snap.status && !snap.status.enroll) return 'done'
  if (e) {
    if (e.phase !== 'waiting') return 'void'
    return qrValue(data, now) ? 'waiting' : 'code_gone'
  }
  if (now < startingUntil && snap.error?.kind === 'not_running')
    return 'starting'
  if (data && !data.installed) {
    const b = data.bundle
    // Linux（92）：没有单独的「安装」那一步，登记那页一次 pkexec 跑 desktop-setup，装好依赖、程序、特权服务再登记
    if (b?.bundled) return b.location ? 'move_app' : linux ? 'form' : 'install'
    return 'not_installed'
  }
  if (snap.error?.kind === 'not_running')
    return data?.service_installed ? 'stopped' : 'form'
  return 'error'
}

/** 二维码的内容：只在等批准、二维码没作废时有。 */
export function qrValue(
  data: EnrollViewData | null,
  now: number,
): string | null {
  const e = data?.enroll
  const until = e?.code_expires
  if (
    !e ||
    e.phase !== 'waiting' ||
    !data?.code?.code ||
    until == null ||
    now >= until
  )
    return null
  return data.code.url || data.code.code
}

/** 倒计时「分:秒」，到 0 停。 */
export function countdown(until: number, now: number): string {
  const s = Math.max(0, Math.floor((until - now) / 1000))
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
}

/** App 起来时自动进向导：没装服务、或在待登记；点过「以后再说」不再自动进。看不到 moonsaged 的别的情况不进（「内网」页横幅说）。 */
export function shouldOpenWizard(
  snap: IntranetSnapshot,
  dismissed: boolean,
  serviceInstalled = false,
): boolean {
  if (dismissed) return false
  if (snap.status) return !!snap.status.enroll
  return snap.error?.kind === 'not_running' && !serviceInstalled
}

/** 「内网」页、设置块要不要出「登记这台电脑」的入口。 */
export function needsEnroll(snap: IntranetSnapshot | null): boolean {
  if (!snap) return false
  if (snap.status) return !!snap.status.enroll
  return snap.error?.kind === 'not_running'
}
