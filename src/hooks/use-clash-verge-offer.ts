// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。从 Clash Verge 导入（Z8g）：找没找到、导过没有、它的开机自启、开着没有；向导第二步、设置块共用。
import { moonsageClashVergeOffer } from '@/services/cmds'
import { useQuery } from '@/services/query-client'

export function useClashVergeOffer() {
  const { data, refetch } = useQuery({
    queryKey: ['moonsageClashVergeOffer'],
    queryFn: moonsageClashVergeOffer,
    refetchInterval: 3000,
    // 虚拟机里的页面一直是 hidden，不加就不刷（Z8c 方案第七节 B）
    refetchIntervalInBackground: true,
  })
  return { offer: data ?? null, refetch }
}
