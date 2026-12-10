// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「内网」页的状态卡：大字状态、小字（地址、握手、切换次数）、在家没在家、连接开关、三段选择。
// 设计「电脑界面」那张卡，Z7 设计稿 Main、NetworkTcpDark。改线路、连接/断开走管理员认证（Rust 端 osascript）。
import { NightlightRounded } from '@mui/icons-material'
import { Alert, Button, ButtonGroup, Stack, Typography } from '@mui/material'
import { useLockFn } from 'ahooks'
import { useTranslation } from 'react-i18next'

import { Switch } from '@/components/base'
import { EnhancedCard } from '@/components/home/enhanced-card'
import { ProfileFileImportButton } from '@/components/moonsage/enroll/enroll-import'
import { IS_LINUX, IS_WINDOWS } from '@/components/moonsage/os'
import {
  moonsageSetLink,
  moonsageSetPin,
  moonsageTunConflict,
} from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { useQuery } from '@/services/query-client'

import {
  describeIntranet,
  homeLine,
  isConnected,
  selectedPin,
  takenLine,
  type IntranetSnapshot,
  type Pin,
} from './intranet-view'

// 同首页「内网」卡
const ICON_COLOR = { ok: 'success', warn: 'warning', down: 'error' } as const

export function IntranetStatusCard({
  snapshot,
  now,
  onChanged,
}: {
  snapshot: IntranetSnapshot
  now: number
  onChanged: () => void
}) {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const view = describeIntranet(snapshot, now, tt)
  // 92 E6：Linux 上 Clash Verge（别的 mihomo）的虚拟网卡也开着时一直报出来（Rust 后台每 2 秒看一次）
  const { data: tunConflict } = useQuery({
    queryKey: ['moonsageTunConflict'],
    queryFn: moonsageTunConflict,
    refetchInterval: 2000,
    refetchIntervalInBackground: true,
    enabled: IS_LINUX,
  })
  const pin = selectedPin(snapshot)
  const status = snapshot.status
  const connected = isConnected(snapshot)
  const home = homeLine(snapshot, tt)
  const taken = takenLine(snapshot)
  const hintKey = snapshot.error
    ? `moonsage.intranet.hint.${snapshot.error.kind}${(IS_WINDOWS || IS_LINUX) && (snapshot.error.kind === 'no_permission' || snapshot.error.kind === 'no_reply') ? (IS_WINDOWS ? 'Win' : 'Linux') : ''}`
    : ''
  const hint = hintKey ? tt(hintKey) : ''

  const setPin = useLockFn(async (p: Pin) => {
    try {
      if (await moonsageSetPin(p)) onChanged()
    } catch (e) {
      showNotice.error(e)
    }
  })

  const setLink = useLockFn(async (up: boolean) => {
    try {
      if (await moonsageSetLink(up)) onChanged()
    } catch (e) {
      showNotice.error(e)
    }
  })

  return (
    <EnhancedCard
      title={t('moonsage.devices.tab.status')}
      icon={<NightlightRounded />}
      iconColor={ICON_COLOR[view.tone]}
      action={
        <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
          <Typography variant="body2" color="text.secondary">
            {t('moonsage.intranet.connect')}
          </Typography>
          <Switch
            checked={connected}
            disabled={!status}
            onChange={(_, v) => void setLink(v)}
          />
        </Stack>
      }
    >
      {snapshot.error && (
        <Alert severity="warning" sx={{ mb: 2 }}>
          {snapshot.error.message}
          {hint && ` ${hint}`}
        </Alert>
      )}
      {status?.profile_pending && (
        <Alert
          severity="info"
          action={
            <ProfileFileImportButton enrollment={false} onChanged={onChanged} />
          }
          sx={{ mb: 2 }}
        >
          {t('moonsage.intranet.profilePending')}
        </Alert>
      )}
      {!!tunConflict?.length && (
        <Alert severity="warning" sx={{ mb: 2 }}>
          {t('moonsage.migrate.tunConflict', {
            names: tunConflict.join(t('moonsage.punct.list')),
          })}
        </Alert>
      )}
      <Typography variant="h5" sx={{ fontWeight: 600 }}>
        {view.title}
      </Typography>
      {view.detail && (
        <Typography variant="body2" color="text.secondary" sx={{ mt: 1 }}>
          {view.detail}
        </Typography>
      )}
      {taken && (
        <Alert severity="warning" sx={{ mt: 1.5 }}>
          {taken}
        </Alert>
      )}
      {home && (
        <Typography variant="body2" color="text.secondary" sx={{ mt: 0.5 }}>
          {home}
        </Typography>
      )}
      <Stack
        direction="row"
        spacing={2}
        sx={{ alignItems: 'center', mt: 2.5, flexWrap: 'wrap' }}
      >
        <Typography variant="body2" color="text.secondary">
          {t('moonsage.intranet.pinLabel')}
        </Typography>
        <ButtonGroup size="small" disabled={!status}>
          {(['auto', 'udp', 'tcp'] as const).map((p) => (
            <Button
              key={p}
              variant={pin === p ? 'contained' : 'outlined'}
              onClick={() => {
                if (p !== pin) void setPin(p)
              }}
            >
              {t(`moonsage.intranet.pin.${p}`)}
            </Button>
          ))}
        </ButtonGroup>
      </Stack>
      <Typography
        variant="caption"
        color="text.disabled"
        sx={{ display: 'block', mt: 1 }}
      >
        {t(
          IS_WINDOWS
            ? 'moonsage.intranet.pinHintWin'
            : 'moonsage.intranet.pinHint',
        )}
      </Typography>
    </EnhancedCard>
  )
}
