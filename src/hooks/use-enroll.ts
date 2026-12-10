// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。首次运行向导（Z8e）：向导开着时每 2 秒问一次登记到哪了（登记码不进后台缓存）；
// App 起来以后第一次看到「没装服务 / 待登记」就进向导，点过「以后再说」不再自动进（Z8e 方案第一节 10）。
import { useEffect } from 'react'
import { useLocation, useNavigate } from 'react-router'

import {
  ENROLL_PATH,
  shouldOpenWizard,
  type EnrollViewData,
} from '@/components/moonsage/enroll/enroll-view'
import { useIntranetStatus } from '@/hooks/use-intranet-status'
import {
  moonsageEnrollView,
  moonsageUpgradePrompt,
  moonsageWizardDismissed,
} from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { useQuery } from '@/services/query-client'

export function useEnrollView(enabled = true) {
  const { data, refetch } = useQuery({
    queryKey: ['moonsageEnrollView'],
    queryFn: moonsageEnrollView,
    refetchInterval: 2000,
    // 虚拟机里的页面一直是 hidden，不加就不刷（Z8c 方案第七节 B）
    refetchIntervalInBackground: true,
    enabled,
  })
  return { data: (data ?? null) as EnrollViewData | null, refetch }
}

// 这次 App 起来以后判过没有：只判一次（用户从向导走开以后不再拉回去）
let decided = false

/** 首页「内网」卡、「内网」页挂它：App 起来后第一份现状到了就判一次要不要进向导。 */
export function useEnrollAutoOpen() {
  const navigate = useNavigate()
  const { pathname } = useLocation()
  const { snapshot } = useIntranetStatus()
  useEffect(() => {
    if (decided || !snapshot || (!snapshot.status && !snapshot.error)) return
    decided = true
    // Z8g：装的 MoonSage 服务比 App 带的旧，每个版本只提示一次（第一节 8）
    void moonsageUpgradePrompt().then((version) => {
      if (version) showNotice.info('moonsage.config.bundle.prompt', { version })
    })
    void Promise.all([moonsageWizardDismissed(), moonsageEnrollView()]).then(
      ([dismissed, view]) => {
        if (
          shouldOpenWizard(snapshot, dismissed, view.service_installed) &&
          pathname !== ENROLL_PATH
        ) {
          void navigate(ENROLL_PATH)
        }
      },
    )
  }, [snapshot, navigate, pathname])
}
