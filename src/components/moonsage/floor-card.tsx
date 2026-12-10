// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。订阅页最下面的「内网保底规则」卡（设计稿 Subscription、SubscriptionClash）：
// 自带、一直开着、最后加，覆写改不掉。两种配置都显示，不能关。
import { ShieldRounded } from '@mui/icons-material'
import { Box, Chip, Stack, Typography } from '@mui/material'
import { useTranslation } from 'react-i18next'

import { ProfileBox } from '@/components/profile/profile-box'
import { useMoonsageConfig } from '@/hooks/use-moonsage-config'

export function FloorCard() {
  const { t } = useTranslation()
  const { view } = useMoonsageConfig()
  const facts = [
    ...(view?.awg_cidrs ?? []),
    view?.interface ? `→ ${view.interface}` : '',
  ].filter(Boolean)
  return (
    <ProfileBox sx={{ cursor: 'default' }}>
      <Stack direction="row" spacing={1} sx={{ alignItems: 'center', mb: 0.5 }}>
        <ShieldRounded fontSize="small" color="primary" />
        <Typography variant="h6" sx={{ fontSize: 16, fontWeight: 600 }}>
          {t('moonsage.config.floor.title')}
        </Typography>
        <Chip size="small" label={t('moonsage.config.floor.tag')} />
        <Chip
          size="small"
          color="success"
          variant="outlined"
          label={t('moonsage.config.floor.on')}
        />
      </Stack>
      <Typography variant="body2" color="text.secondary">
        {t('moonsage.config.floor.desc')}
      </Typography>
      {facts.length > 0 && (
        <Box sx={{ mt: 0.5 }}>
          <Typography variant="caption" color="text.secondary">
            {facts.join('  ')}
          </Typography>
        </Box>
      )}
    </ProfileBox>
  )
}
