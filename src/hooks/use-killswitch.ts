// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。断网保护（Z8h，Z8h 方案）：首页页签、设置那一行、对话框、向导共用。
// 现状取 Rust 后台每 2 秒问的那一份（status 里的 killswitch）；改的都弹管理员认证跑 sudo moonsage killswitch …。
// 跑完等现状跟上再放手（最多约 3 秒），开关不会先弹回去再跳过来。
import { useLockFn } from 'ahooks'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import {
  describeKillswitch,
  needsServiceFirst,
  type CoreRun,
  type KillswitchStatus,
} from '@/components/moonsage/killswitch/killswitch-view'
import { useIntranetStatus } from '@/hooks/use-intranet-status'
import { useSystemState } from '@/hooks/use-system-state'
import {
  moonsageKillswitchAllow,
  moonsageKillswitchPause,
  moonsageKillswitchSet,
} from '@/services/cmds'
import { showNotice } from '@/services/notice-service'

type Want = (k: KillswitchStatus | null | undefined) => boolean

const sleep = (ms: number) => new Promise((r) => window.setTimeout(r, ms))

export function useKillswitch() {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const { snapshot, now, refetch } = useIntranetStatus()
  const { runState, isLoading } = useSystemState()
  const core: CoreRun = isLoading ? 'unknown' : runState.mode
  const view = describeKillswitch(snapshot, core, now, tt)
  const ks = snapshot?.status?.killswitch ?? null
  const [busy, setBusy] = useState(false)
  // 没装系统服务时打开之前先拦（主线 11-18）：确认框开着
  const [confirming, setConfirming] = useState(false)
  const serviceFirst = !isLoading && needsServiceFirst(runState)

  // 跑完以后等后台那一份变成想要的样子（privileged_run 已经催过它，一般半秒内）
  // 3 秒还没跟上回 false：只提示「过几秒再看」，不再说做成了
  const settle = async (want: Want) => {
    for (let i = 0; i < 12; i++) {
      const r = await refetch()
      const st = (r.data as { status?: { killswitch?: KillswitchStatus } })
        ?.status
      if (want(st?.killswitch)) return true
      await sleep(250)
    }
    showNotice.info(tt('moonsage.killswitch.notice.slow'))
    return false
  }

  /** 弹认证跑一条；true 是做了，false 是用户点了取消或出错（出错已经提示过）。 */
  const run = async (
    call: () => Promise<boolean>,
    want: Want,
    done: string,
  ): Promise<boolean> => {
    setBusy(true)
    try {
      if (!(await call())) return false
      if (await settle(want)) showNotice.success(done)
      return true
    } catch (err) {
      showNotice.error(err)
      return false
    } finally {
      setBusy(false)
    }
  }

  const setOn = useLockFn((on: boolean) =>
    run(
      () => moonsageKillswitchSet(on),
      (k) => k?.state === (on ? 'on' : 'off'),
      tt(
        on
          ? ks?.state === 'paused'
            ? 'moonsage.killswitch.notice.resumed'
            : 'moonsage.killswitch.notice.on'
          : 'moonsage.killswitch.notice.off',
      ),
    ),
  )

  const pause = useLockFn(() =>
    run(
      () => moonsageKillswitchPause(),
      (k) => k?.state === 'paused',
      tt('moonsage.killswitch.notice.paused'),
    ),
  )

  const allow = useLockFn(
    (add: boolean, domain: string, port: number, proto: 'tcp' | 'udp') => {
      const has: Want = (k) =>
        !!k?.exceptions.some(
          (e) =>
            e.source === 'manual' &&
            e.domain === domain &&
            e.port === port &&
            e.proto === proto,
        )
      const rule = `${domain} ${proto.toUpperCase()} ${port}`
      return run(
        () => moonsageKillswitchAllow(add, { domain, port, proto }),
        add ? has : (k) => !has(k),
        tt(
          add
            ? 'moonsage.killswitch.notice.added'
            : 'moonsage.killswitch.notice.deleted',
          { rule },
        ),
      )
    },
  )

  /** 开关、向导打开时调它：要先拦就开确认框、回 false（开关回到关），不拦就直接开。 */
  const turnOn = async (): Promise<boolean> => {
    if (serviceFirst) {
      setConfirming(true)
      return false
    }
    return (await setOn(true)) ?? false
  }
  /** 确认框里点「仍然打开」。 */
  const confirmOn = async () => {
    setConfirming(false)
    await setOn(true)
  }
  const cancelConfirm = () => setConfirming(false)
  /** 托盘要先拦（Rust 那边已照 needsServiceFirst 判过，Z8k）：直接开确认框，不在这里再判一次（运行状态可能还没到）。 */
  const askConfirm = () => setConfirming(true)

  return {
    view,
    ks,
    now,
    busy,
    setOn,
    pause,
    allow,
    turnOn,
    confirming,
    confirmOn,
    cancelConfirm,
    askConfirm,
  }
}

/** 首页「网络设置」卡第三个页签的说明那一句（卡上方的框里）、页签上的点。 */
export function useKillswitchTabText() {
  const { t } = useTranslation()
  const { view } = useKillswitch()
  return {
    text: view.title,
    tooltip: t('moonsage.killswitch.tooltip'),
    indicator: view.kind === 'on' || view.kind === 'blocked',
  }
}
