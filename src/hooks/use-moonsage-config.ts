// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。自动配置开没开、锁不锁、事实（Z8d 方案）：设置块、订阅页、
// 虚拟网卡对话框、DNS 覆写那一行共用这一份，Rust 那边是 moonsage_config_view（只取缓存，不去问 moonsaged）。
import { lockedAreas } from '@/components/moonsage/moonsage-view'
import { moonsageConfigView } from '@/services/cmds'
import { useQuery } from '@/services/query-client'

export function useMoonsageConfig() {
  const { data, refetch } = useQuery({
    queryKey: ['moonsageConfigView'],
    queryFn: moonsageConfigView,
    refetchInterval: 2000,
    // 虚拟机里的页面一直是 hidden，不加就不刷（Z8c 方案第七节 B）
    refetchIntervalInBackground: true,
  })
  return { view: data ?? null, locks: lockedAreas(data), refetch }
}
