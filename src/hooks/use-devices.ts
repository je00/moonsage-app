// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「设备」页签取设备（设计 6.6「探测守规矩」，Z8f 方案第一节 2）：
// 打开页签时探正在连的、置顶的、选中的（open）；开着时每 15 秒刷一次授权和在线（none，不探）；
// 「重测」探全部（all），「重测这台」只探那台（one）。不在后台扫：页签关了就停。取不到时留着上一份。
import { useCallback, useEffect, useRef, useState } from 'react'

import {
  failureText,
  type DevicesView,
} from '@/components/intranet/devices-view'
import { moonsageDevices, moonsageDevicesStar } from '@/services/cmds'

export type Probe = 'none' | 'open' | 'all' | 'one'

/** 页签开着时多久刷一次（不探）。VPS 那只桶是连着 6 次、之后每 10 秒 1 次（设计 7.5）。 */
const REFRESH_MS = 15_000

export function useDevices(enabled: boolean, selected: string | null) {
  const [view, setView] = useState<DevicesView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState<Probe | null>(null)
  // 这一份是哪种问法问来的：「刚测过」只在用户点了重测（all、one）又被限频时说
  const [asked, setAsked] = useState<Probe | null>(null)
  const inFlightRef = useRef(false)
  const selectedRef = useRef(selected)
  selectedRef.current = selected

  // 一个接一个问：页签刚打开的 open 和紧跟着点的「重测」不同时发（moonsaged 那头也只跑一轮，排队的时间不白等，
  // Z8f 独立审查中 2）；定时刷新（none）碰上正在问的就跳过。
  const chainRef = useRef<Promise<void>>(Promise.resolve())
  // byUser：用户点的重测（all、one）；页签自己补探的那一问不算，限频了也不提示「刚测过」
  const fetchOnce = useCallback(
    (probe: Probe, name = '', byUser = true): Promise<void> => {
      if (inFlightRef.current && probe === 'none') return chainRef.current
      const run = async () => {
        inFlightRef.current = true
        if (probe !== 'none') setBusy(probe)
        try {
          const v = (await moonsageDevices(probe, name)) as DevicesView
          setView(v)
          setAsked(byUser ? probe : 'open')
          setError(null)
        } catch (e) {
          setError(failureText(e))
        } finally {
          inFlightRef.current = false
          if (probe !== 'none') setBusy(null)
        }
      }
      chainRef.current = chainRef.current.then(run)
      return chainRef.current
    },
    [],
  )

  useEffect(() => {
    if (!enabled) return
    void fetchOnce('open', selectedRef.current ?? '')
    const id = window.setInterval(() => void fetchOnce('none'), REFRESH_MS)
    return () => window.clearInterval(id)
  }, [enabled, fetchOnce])

  const retestAll = useCallback(() => fetchOnce('all'), [fetchOnce])
  const retestOne = useCallback(
    (name: string, byUser = true) => fetchOnce('one', name, byUser),
    [fetchOnce],
  )
  const star = useCallback(
    async (name: string, on: boolean) => {
      try {
        await moonsageDevicesStar(name, on)
        await fetchOnce('none')
      } catch (e) {
        setError(failureText(e))
      }
    },
    [fetchOnce],
  )

  // 用户点了重测、这一轮却没探成：被限频了（limited），或期限到了没探完（cut）
  const byUser = asked === 'all' || asked === 'one'
  const notice: 'limited' | 'cut' | null = !byUser
    ? null
    : view?.probe_cut
      ? 'cut'
      : view?.probe_limited
        ? 'limited'
        : null
  return { view, error, busy, notice, retestAll, retestOne, star }
}
