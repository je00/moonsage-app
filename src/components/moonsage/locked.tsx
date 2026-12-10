// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。自动配置锁住的地方都带锁和「自动配置」字样，点它跳到设置页的开关（设计 6.5）。
// 订阅页、虚拟网卡对话框、首页网络设置卡、设置页 DNS 覆写那一行共用。
import { LockRounded } from '@mui/icons-material'
import { Alert, Button, Chip, Tooltip } from '@mui/material'
import type { ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'

/** 小锁：一行开关旁边用。 */
export function LockedChip() {
  const { t } = useTranslation()
  const navigate = useNavigate()
  return (
    <Tooltip title={t('moonsage.config.lockedTip')}>
      <Chip
        size="small"
        variant="outlined"
        icon={<LockRounded fontSize="inherit" />}
        label={t('moonsage.config.locked')}
        onClick={(e) => {
          e.stopPropagation()
          navigate('/settings')
        }}
        sx={{ ml: 1, height: 20, fontSize: 11 }}
      />
    </Tooltip>
  )
}

/** 一段说明加「改成手动配置 / 改回自动配置」：订阅页顶上、虚拟网卡对话框里用。 */
export function LockedNote({
  text,
  action,
  locked = true,
}: {
  text: ReactNode
  action?: string
  locked?: boolean
}) {
  const navigate = useNavigate()
  return (
    <Alert
      severity={locked ? 'info' : 'success'}
      icon={locked ? <LockRounded fontSize="inherit" /> : undefined}
      sx={{ py: 0, alignItems: 'center' }}
      action={
        action ? (
          <Button
            color="inherit"
            size="small"
            onClick={() => navigate('/settings')}
          >
            {action}
          </Button>
        ) : undefined
      }
    >
      {text}
    </Alert>
  )
}
