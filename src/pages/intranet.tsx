// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「内网」页：顶栏右上两个页签（设计「电脑界面」，12-06 对齐上游代理页的顶栏按钮组）。
// 「状态」：状态卡、线路、最近日志、诊断（Z7 设计稿 Main、NetworkTcpDark）；「设备」：连接图、列表、三段路径（Z8f，设计 6.6）。
import { Box, Button, ButtonGroup, Grid, Typography } from '@mui/material'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import { BasePage } from '@/components/base'
import { IntranetDevices } from '@/components/intranet/intranet-devices'
import { IntranetDoctor } from '@/components/intranet/intranet-doctor'
import {
  IntranetLines,
  IntranetRecentLogs,
} from '@/components/intranet/intranet-lines'
import { IntranetStatusCard } from '@/components/intranet/intranet-status-card'
import { EnrollBanner } from '@/components/moonsage/enroll/enroll-banner'
import { useEnrollAutoOpen } from '@/hooks/use-enroll'
import { useIntranetStatus } from '@/hooks/use-intranet-status'

type Tab = 'status' | 'devices'

// 同首页：窄窗口 6 列（一张占满一行），宽窗口 12 列（半张并排）
const FULL = { xs: 6, md: 12 }

const IntranetPage = () => {
  const { t } = useTranslation()
  const { snapshot, now, refetch } = useIntranetStatus()
  const [tab, setTab] = useState<Tab>('status')
  useEnrollAutoOpen()
  const snap = snapshot ?? {
    status: null,
    error: null,
    tray: 'down' as const,
    at: now,
  }
  const status = snap.status
  return (
    <BasePage
      title={t('moonsage.intranet.title')}
      contentStyle={{ padding: 2 }}
      header={
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.5 }}>
          {status?.node && (
            <Typography variant="body2" color="text.secondary" noWrap>
              {t('moonsage.devices.local')} {status.node}
              {status.address && ` · ${status.address}`}
            </Typography>
          )}
          <ButtonGroup size="small">
            {(['status', 'devices'] as const).map((k) => (
              <Button
                key={k}
                variant={tab === k ? 'contained' : 'outlined'}
                onClick={() => setTab(k)}
                data-testid={`intranet-tab-${k}`}
              >
                {t(`moonsage.devices.tab.${k}`)}
              </Button>
            ))}
          </ButtonGroup>
        </Box>
      }
    >
      {tab === 'devices' ? (
        <IntranetDevices
          snapshot={snapshot}
          now={now}
          onGoStatus={() => setTab('status')}
        />
      ) : (
        <Grid container spacing={1.5} columns={{ xs: 6, sm: 6, md: 12 }}>
          {/* 没装服务、待登记（Z8e）：进向导的入口 */}
          <Grid size={FULL} sx={{ '&:empty': { display: 'none' } }}>
            <EnrollBanner snapshot={snapshot} />
          </Grid>
          <Grid size={FULL}>
            <IntranetStatusCard
              snapshot={snap}
              now={now}
              onChanged={() => void refetch()}
            />
          </Grid>
          <Grid size={6}>
            <IntranetLines snapshot={snap} />
          </Grid>
          <Grid size={6}>
            <IntranetRecentLogs enabled={!!snap.status} />
          </Grid>
          <Grid size={FULL}>
            <IntranetDoctor />
          </Grid>
        </Grid>
      )}
    </BasePage>
  )
}

export default IntranetPage
