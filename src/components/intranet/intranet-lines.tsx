// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「内网」页的线路和最近日志两张卡（Z7 设计稿 Main 的「线路」「最近」）。
import { AltRouteRounded, HistoryRounded } from '@mui/icons-material'
import { Box, Chip, Divider, Stack, Typography } from '@mui/material'
import { useTranslation } from 'react-i18next'

import { BaseEmpty } from '@/components/base'
import { EnhancedCard } from '@/components/home/enhanced-card'
import { moonsageLogs } from '@/services/cmds'
import { useQuery } from '@/services/query-client'

import { lineStates, type IntranetSnapshot } from './intranet-view'

export function IntranetLines({ snapshot }: { snapshot: IntranetSnapshot }) {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const rows = lineStates(snapshot).map(
    (r) =>
      [`${r.name}:${r.entry ?? ''}`, r.name, r.entry, r.state, r.tone] as const,
  )
  return (
    <EnhancedCard
      title={t('moonsage.intranet.lines.title')}
      icon={<AltRouteRounded />}
      iconColor="info"
    >
      {rows.map(([key, name, entry, state, tone], i) => (
        <Stack key={key}>
          {i > 0 && <Divider />}
          <Stack
            direction="row"
            sx={{
              alignItems: 'center',
              justifyContent: 'space-between',
              py: 1,
            }}
          >
            <Typography variant="body2">
              {tt(`moonsage.intranet.lines.${name}`, { entry })}
            </Typography>
            <Chip
              size="small"
              color={tone}
              variant={tone === 'default' ? 'outlined' : 'filled'}
              label={tt(`moonsage.intranet.lines.${state}`)}
            />
          </Stack>
        </Stack>
      ))}
    </EnhancedCard>
  )
}

const pad = (n: number) => String(n).padStart(2, '0')
const hhmm = (ms: number | null) => {
  if (!ms) return '--:--'
  const d = new Date(ms)
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`
}

export function IntranetRecentLogs({ enabled }: { enabled: boolean }) {
  const { t } = useTranslation()
  const { data } = useQuery({
    queryKey: ['moonsageLogs'],
    queryFn: () => moonsageLogs(6),
    refetchInterval: 5000,
    // 窗口不在前台时也取（本机一问，很便宜）：回到前台不先看到旧的；虚拟机里的页面一直是 hidden，不加就不刷
    refetchIntervalInBackground: true,
    enabled,
  })
  const logs = [...(data ?? [])].reverse()
  return (
    <EnhancedCard
      title={t('moonsage.intranet.logs.title')}
      icon={<HistoryRounded />}
      iconColor="secondary"
    >
      {logs.length === 0 ? (
        <Box sx={{ py: 2, fontSize: 12 }}>
          <BaseEmpty text={t('moonsage.intranet.logs.empty')} />
        </Box>
      ) : (
        logs.map((l) => (
          <Stack key={l.seq} direction="row" spacing={2} sx={{ py: 0.5 }}>
            <Typography
              variant="body2"
              color="text.secondary"
              sx={{ fontVariantNumeric: 'tabular-nums', flexShrink: 0 }}
            >
              {hhmm(l.time)}
            </Typography>
            <Typography variant="body2">{l.text}</Typography>
          </Stack>
        ))
      )}
    </EnhancedCard>
  )
}
