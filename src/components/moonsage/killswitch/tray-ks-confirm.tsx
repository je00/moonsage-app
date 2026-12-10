// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11（Z8k，Z8k 方案）。托盘点「断网保护」时没装系统服务（needsServiceFirst），
// 托盘上没地方弹确认框：Rust 记一条待办、把主窗口叫出来，这里取到就跳到设置页、弹设置页同一个确认框（KsServiceConfirm）。
// 每秒问一次（窗口可能是刚建的，发事件会丢；同 LeftoverDialog 取后端的待办），取一次就清。
import { useEffect, useRef } from 'react'
import { useNavigate } from 'react-router'

import { useKillswitch } from '@/hooks/use-killswitch'
import { moonsageKillswitchTrayConfirm } from '@/services/cmds'

import { KsServiceConfirm } from './killswitch-parts'

export const TrayKsConfirm = () => {
  const navigate = useNavigate()
  const ks = useKillswitch()
  // 定时器里拿最新的 askConfirm、navigate
  const latestRef = useRef({ ask: ks.askConfirm, navigate })
  latestRef.current = { ask: ks.askConfirm, navigate }
  useEffect(() => {
    let alive = true
    const take = async () => {
      try {
        if (alive && (await moonsageKillswitchTrayConfirm())) {
          latestRef.current.navigate('/settings')
          latestRef.current.ask()
        }
      } catch {
        // 取不到就等下一秒
      }
    }
    void take()
    const id = window.setInterval(() => void take(), 1000)
    return () => {
      alive = false
      window.clearInterval(id)
    }
  }, [])
  return <KsServiceConfirm ks={ks} />
}
