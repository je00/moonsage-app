// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「内网」页和首页卡共用的现状：取 Rust 后台缓存的那一份（它每 2 秒问一次 moonsaged），
// 再每秒走一下钟，让「41 秒前」这类字跟着变。
import { useEffect, useState } from 'react'

import type { IntranetSnapshot } from '@/components/intranet/intranet-view'
import { moonsageSnapshot } from '@/services/cmds'
import { useQuery } from '@/services/query-client'

export function useIntranetStatus() {
  const { data, refetch } = useQuery({
    queryKey: ['moonsageSnapshot'],
    queryFn: moonsageSnapshot,
    refetchInterval: 2000,
    refetchIntervalInBackground: true,
  })
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(id)
  }, [])
  return {
    snapshot: (data ?? null) as IntranetSnapshot | null,
    now,
    refetch,
  }
}
