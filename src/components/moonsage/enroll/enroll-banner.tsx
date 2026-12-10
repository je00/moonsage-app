// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「内网」页顶上的「这台还没登记」横幅（Z8e）：没装服务、待登记时出，点了进向导。
import { Alert, Button } from '@mui/material'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'

import type { IntranetSnapshot } from '@/components/intranet/intranet-view'

import { ENROLL_PATH, needsEnroll } from './enroll-view'

export const EnrollBanner = ({
  snapshot,
}: {
  snapshot: IntranetSnapshot | null
}) => {
  const { t } = useTranslation()
  const navigate = useNavigate()
  if (!needsEnroll(snapshot)) return null
  return (
    <Alert
      severity="info"
      action={
        <Button
          color="inherit"
          size="small"
          onClick={() => void navigate(ENROLL_PATH)}
        >
          {t('moonsage.enroll.enterWizard')}
        </Button>
      }
    >
      {t('moonsage.enroll.banner')}
    </Alert>
  )
}
