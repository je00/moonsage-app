// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11（Z8i）。上次退出没把系统代理、DNS 改回去，这次启动以当前用户又改不回（要管理员）：
// 请用户点「修复」才起管理员认证。启动时 App 自己不弹认证框（Z8i 方案，Z8i 审查中 3）。

import { Alert, Typography } from '@mui/material'
import { useLockFn } from 'ahooks'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import { BaseDialog } from '@/components/base'
import {
  moonsageLeftoverDismiss,
  moonsageLeftoverFix,
  moonsageLeftoverView,
} from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { useQuery } from '@/services/query-client'

const WHAT = {
  both: 'moonsage.leftover.what.both',
  proxy: 'moonsage.leftover.what.proxy',
  dns: 'moonsage.leftover.what.dns',
} as const

const whichHalf = (v: { proxy: boolean; dns: boolean }) =>
  v.proxy && v.dns ? 'both' : v.proxy ? 'proxy' : 'dns'

export const LeftoverDialog = () => {
  const { t } = useTranslation()
  const [busy, setBusy] = useState(false)
  const { data, refetch } = useQuery({
    queryKey: ['moonsageLeftoverView'],
    queryFn: moonsageLeftoverView,
    refetchInterval: 3000,
    // 虚拟机里的页面一直是 hidden，不加就不刷（Z8c 方案第七节 B）
    refetchIntervalInBackground: true,
  })

  const fix = useLockFn(async () => {
    setBusy(true)
    try {
      // 认证跑完以后 App 以当前用户重读了现状：改回了哪一半、还剩哪一半照实说（Z8j）
      const { outcome, fixed, left } = await moonsageLeftoverFix()
      const params = {
        fixed: t(WHAT[whichHalf(fixed)]),
        left: t(WHAT[whichHalf(left)]),
      }
      // 没有要改的了（代理已经不指着 MoonSage，或者口上有别的程序在用，root 照规矩没动）
      if (outcome === 'fixed' && !fixed.proxy && !fixed.dns)
        showNotice.info('moonsage.leftover.nothingLeft')
      else if (outcome === 'fixed')
        showNotice.success('moonsage.leftover.fixed', params)
      else if (outcome === 'partial')
        showNotice.warning('moonsage.leftover.partial', params)
      else if (outcome === 'notFixed')
        showNotice.error('moonsage.leftover.notFixed', params)
      else if (outcome === 'writeFailed')
        showNotice.error('moonsage.leftover.writeFailed', params)
      else if (outcome === 'manual')
        showNotice.error('moonsage.leftover.manual', params)
      else if (outcome === 'cancelled')
        showNotice.info('moonsage.leftover.cancelled')
      else if (outcome === 'notNeeded')
        showNotice.info('moonsage.leftover.notNeeded')
      else showNotice.warning('moonsage.leftover.skipped')
    } catch (err) {
      showNotice.error(err)
    } finally {
      setBusy(false)
      await refetch()
    }
  })
  const later = useLockFn(async () => {
    await moonsageLeftoverDismiss()
    await refetch()
  })

  if (!data) return null
  const what = whichHalf(data)
  return (
    <BaseDialog
      open
      title={t('moonsage.leftover.title')}
      okBtn={t('moonsage.leftover.fix')}
      cancelBtn={t('moonsage.leftover.later')}
      loading={busy}
      onOk={() => void fix()}
      onCancel={() => void later()}
    >
      <Alert severity="warning" data-testid="moonsage-leftover">
        <Typography variant="body2">
          {t('moonsage.leftover.message', { what: t(WHAT[what]) })}
        </Typography>
      </Alert>
    </BaseDialog>
  )
}
