// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。开机时服务还在恢复内核：窗口先出来，这里说明在等什么。
import { Alert, Snackbar } from '@mui/material'
import { useTranslation } from 'react-i18next'

import { useSystemState } from '@/hooks/use-system-state'

export const ServiceRestoreNotice = () => {
  const { t } = useTranslation()
  const { isServiceRestoring } = useSystemState()
  if (!isServiceRestoring) return null
  return (
    <Snackbar open>
      <Alert severity="info" role="status">
        {t('moonsage.serviceRestore.restoring')}
      </Alert>
    </Snackbar>
  )
}
