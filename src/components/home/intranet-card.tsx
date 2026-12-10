// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。首页的「内网」卡：一行状态、一行小字，点「打开」进「内网」页（Z7 设计稿 Home）。
// Z8g：Clash Verge 开着时 MoonSage 不起内核，卡上一直说一句（起来时那条通知窗口还没出来就发了，看不到；z8-mac 实测）。
import { ChevronRight, NightlightRounded } from '@mui/icons-material'
import { Alert, Button, Typography } from '@mui/material'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'

import {
  INTRANET_PATH,
  describeIntranet,
  takenLine,
} from '@/components/intranet/intranet-view'
import { useClashVergeOffer } from '@/hooks/use-clash-verge-offer'
import { useEnrollAutoOpen } from '@/hooks/use-enroll'
import { useIntranetStatus } from '@/hooks/use-intranet-status'

import { EnhancedCard } from './enhanced-card'

const ICON_COLOR = { ok: 'success', warn: 'warning', down: 'error' } as const

export const IntranetHomeCard = () => {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const navigate = useNavigate()
  const { snapshot, now } = useIntranetStatus()
  const { offer: cv } = useClashVergeOffer()
  // App 起来停在首页：第一份现状到了判一次要不要进首次运行向导（Z8e）
  useEnrollAutoOpen()
  const snap = snapshot ?? { status: null, error: null, tray: 'down', at: now }
  const view = describeIntranet(snap, now, tt)
  const taken = takenLine(snap) // 内网被别人占着（Z9e）：首页卡也出
  return (
    <EnhancedCard
      title={t('moonsage.intranet.title')}
      icon={<NightlightRounded />}
      iconColor={ICON_COLOR[view.tone]}
      action={
        <Button
          variant="outlined"
          size="small"
          onClick={() => void navigate(INTRANET_PATH)}
          sx={{ borderRadius: 1.5 }}
          endIcon={<ChevronRight fontSize="small" />}
        >
          {t('moonsage.intranet.open')}
        </Button>
      }
    >
      <Typography variant="h6" sx={{ fontWeight: 600 }}>
        {view.title}
      </Typography>
      {view.detail && (
        <Typography variant="body2" color="text.secondary" sx={{ mt: 0.5 }}>
          {view.detail}
        </Typography>
      )}
      {taken && (
        <Alert severity="warning" sx={{ mt: 1 }}>
          {taken}
        </Alert>
      )}
      {cv?.running && (
        <Alert severity="warning" sx={{ mt: 1 }}>
          {t('moonsage.migrate.running')}
        </Alert>
      )}
    </EnhancedCard>
  )
}
