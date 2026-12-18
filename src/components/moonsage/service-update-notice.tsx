// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。关闭启动提示后，设置页仍可更新。
import { Alert, Button, Snackbar } from '@mui/material'
import { useLockFn } from 'ahooks'
import { useTranslation } from 'react-i18next'
import { useLocation } from 'react-router'

import { useIntranetStatus } from '@/hooks/use-intranet-status'
import { useServiceInstaller } from '@/hooks/use-service-installer'
import { useServiceUpdate, useSetServiceUpdate } from '@/services/states'
import { useRunState } from '@/store/app-store-context'

export const ServiceUpdateNotice = ({
  inline = false,
}: {
  inline?: boolean
}) => {
  const { t } = useTranslation()
  const { pathname } = useLocation()
  const { snapshot } = useIntranetStatus()
  const updateId = snapshot?.service_update
  const run = useRunState()
  const phase = useServiceUpdate()
  const setPhase = useSetServiceUpdate()
  const { installServiceAndRestartCore } = useServiceInstaller()
  const update = useLockFn(async () => {
    if (!updateId) return
    setPhase('updating')
    try {
      // Reinstall stops the active core before the authorization prompt.
      await installServiceAndRestartCore()
      // Both entry points can still see the pre-install snapshot until the next poll.
      setPhase({ done: updateId })
    } catch {
      setPhase(phase)
    }
  })

  if (
    !updateId ||
    !run?.serviceUsable ||
    run.serviceNeedsAttention ||
    run.mode !== 'Service' ||
    (typeof phase === 'object' && phase.done === updateId) ||
    phase === 'updating' ||
    (!inline && (phase === 'later' || pathname === '/settings'))
  )
    return null

  const notice = (
    <Alert
      severity="info"
      role="status"
      action={
        <>
          {!inline && (
            <Button
              color="inherit"
              size="small"
              onClick={() => setPhase('later')}
            >
              {t('moonsage.serviceUpdate.later')}
            </Button>
          )}
          <Button color="inherit" size="small" onClick={() => void update()}>
            {t('moonsage.serviceUpdate.apply')}
          </Button>
        </>
      }
    >
      {t('moonsage.serviceUpdate.available')}
    </Alert>
  )
  return inline ? (
    notice
  ) : (
    <Snackbar
      open
      onClose={(_, reason) => {
        if (reason === 'escapeKeyDown') setPhase('later')
      }}
    >
      {notice}
    </Snackbar>
  )
}
