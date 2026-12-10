// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。选中一台：三段路径加一句结论，下面是面板配置的授权和操作（设计 6.6「选中一台：右侧看路径」，
// Z7 设计稿 Devices 右栏）。断在哪一段由 moonsaged 判（conclusion 的码），这里只换成字。
import {
  CheckRounded,
  CloseRounded,
  RadioButtonUncheckedRounded,
  RemoveRounded,
} from '@mui/icons-material'
import { Box, Button, Divider, Stack, Typography } from '@mui/material'
import { alpha, useTheme } from '@mui/material/styles'
import { useLockFn } from 'ahooks'
import { useTranslation } from 'react-i18next'

import { moonsageOpenDevice } from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { MONACO_FONT_FAMILY } from '@/utils/font-family'

import { PinnedIcon } from './devices-graph'
import {
  actions,
  canProbe,
  conclusionText,
  connText,
  scopeText,
  routeText,
  segments,
  type Device,
  type DeviceAction,
  type DevicesView,
  type DirectStatus,
  type Mark,
} from './devices-view'

const MARK = {
  ok: CheckRounded,
  bad: CloseRounded,
  off: RadioButtonUncheckedRounded,
  na: RemoveRounded,
} as const

export function DeviceDetail({
  view,
  d,
  now,
  busy,
  onRetest,
  onStar,
  compact,
  direct,
}: {
  view: DevicesView
  d: Device
  /** moonsaged 的打洞直连那一块（Z13d）；旧版没有 */
  direct?: DirectStatus | null
  now: number
  busy: boolean
  onRetest: () => void
  onStar: (on: boolean) => void
  /** 列表里展开的一行：不重复名字那一栏 */
  compact?: boolean
}) {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const theme = useTheme()
  const segs = segments(view, d, now, tt)
  const conclusion = conclusionText(view, d, tt)
  const route = routeText(direct, d, now, tt)
  const broken = d.conclusion.segment > 0 && d.state !== 'off'
  const markColor = (m: Mark) =>
    ({
      ok: theme.palette.success.main,
      bad: theme.palette.error.main,
      off: theme.palette.text.disabled,
      na: theme.palette.text.disabled,
    })[m]

  const run = useLockFn(async (a: DeviceAction) => {
    try {
      if (a.open) {
        await moonsageOpenDevice(a.open, d.address)
      } else {
        await navigator.clipboard.writeText(a.value)
        showNotice.success(t('moonsage.devices.act.copied'))
      }
    } catch (e) {
      showNotice.error(e)
    }
  })

  const sub = [
    tt(`moonsage.devices.kind.${d.kind}`),
    d.address,
    ...d.domains.slice(0, 2),
    tt(`moonsage.devices.direction.${d.direction}`),
  ]
    .filter(Boolean)
    .join(' · ')

  return (
    <Box data-testid="device-detail">
      {!compact && (
        <>
          <Typography
            variant="h6"
            sx={{ fontWeight: 600, display: 'flex', alignItems: 'center' }}
            noWrap
          >
            {d.pinned && <PinnedIcon />}
            <Box
              component="span"
              sx={{ overflow: 'hidden', textOverflow: 'ellipsis' }}
            >
              {d.name}
            </Box>
          </Typography>
          <Typography variant="caption" color="text.secondary">
            {sub}
          </Typography>
        </>
      )}

      <Typography variant="subtitle2" sx={{ mt: compact ? 0 : 2, mb: 1 }}>
        {t('moonsage.devices.path')}
      </Typography>
      <Stack spacing={1}>
        {segs.map((s) => {
          const Mark = MARK[s.mark]
          return (
            <Stack key={s.title} direction="row" spacing={1}>
              <Box
                sx={{
                  width: 18,
                  height: 18,
                  borderRadius: '50%',
                  flexShrink: 0,
                  display: 'grid',
                  placeItems: 'center',
                  color: markColor(s.mark),
                  bgcolor: alpha(markColor(s.mark), 0.14),
                }}
              >
                <Mark sx={{ fontSize: 13 }} />
              </Box>
              <Box sx={{ minWidth: 0 }}>
                <Typography variant="body2" sx={{ fontWeight: 600 }}>
                  {s.title}
                </Typography>
                <Typography
                  variant="caption"
                  sx={{
                    color: s.mark === 'bad' ? 'error.main' : 'text.secondary',
                  }}
                >
                  {s.text}
                </Typography>
              </Box>
            </Stack>
          )
        })}
      </Stack>

      {route && (
        <Typography
          variant="body2"
          sx={{
            fontSize: 13,
            mt: 1.5,
            color: route.direct ? 'success.main' : 'text.secondary',
          }}
          data-testid="device-route"
        >
          {t('moonsage.devices.route.title')}
          {t('moonsage.punct.label')}
          {route.text}
        </Typography>
      )}

      {conclusion && (
        <Box
          data-testid="device-conclusion"
          sx={{
            mt: 1.5,
            p: 1.25,
            borderRadius: 1,
            fontSize: 13,
            lineHeight: 1.5,
            color: broken ? 'error.main' : 'text.primary',
            bgcolor: broken
              ? alpha(theme.palette.error.main, 0.08)
              : alpha(theme.palette.text.primary, 0.04),
          }}
        >
          {conclusion}
        </Box>
      )}

      <Typography variant="subtitle2" sx={{ mt: 2, mb: 0.5 }}>
        {t('moonsage.devices.grants.title')}
      </Typography>
      <Typography variant="body2" sx={{ fontSize: 13 }}>
        {t('moonsage.devices.grants.out')}
        {t('moonsage.punct.label')}
        <Box component="span" sx={{ fontFamily: MONACO_FONT_FAMILY }}>
          {d.outbound.length
            ? scopeText(d.outbound, tt)
            : t('moonsage.devices.grants.none')}
        </Box>
      </Typography>
      <Typography variant="body2" sx={{ fontSize: 13 }}>
        {t('moonsage.devices.grants.in')}
        {t('moonsage.punct.label')}
        <Box component="span" sx={{ fontFamily: MONACO_FONT_FAMILY }}>
          {d.inbound.length
            ? scopeText(d.inbound, tt)
            : t('moonsage.devices.grants.none')}
        </Box>
      </Typography>
      {/* 正在连：本机连接表里和它之间的（同 moonsage devices <名称> 最后一行） */}
      <Typography
        variant="body2"
        sx={{ fontSize: 13, mt: 0.5 }}
        data-testid="device-conn"
      >
        {t('moonsage.devices.conn.title')}
        {t('moonsage.punct.label')}
        {view.connections_err ||
          connText(d, tt) ||
          t('moonsage.devices.conn.none')}
      </Typography>

      <Divider sx={{ my: 1.5 }} />
      <Stack direction="row" sx={{ flexWrap: 'wrap', gap: 1 }}>
        {actions(d).map((a) => (
          <Button
            key={a.kind}
            size="small"
            variant="outlined"
            onClick={() => void run(a)}
          >
            {t(`moonsage.devices.act.${a.kind}`)}
          </Button>
        ))}
        {d.kind !== 'vps' && (
          <Button
            size="small"
            variant="outlined"
            onClick={() => onStar(!d.pinned)}
          >
            {d.pinned
              ? t('moonsage.devices.act.unpin')
              : t('moonsage.devices.act.pin')}
          </Button>
        )}
        {canProbe(d) && (
          <Button
            size="small"
            variant="contained"
            disabled={busy}
            onClick={onRetest}
            data-testid="device-retest"
          >
            {busy
              ? t('moonsage.devices.retesting')
              : t('moonsage.devices.retestOne')}
          </Button>
        )}
      </Stack>
    </Box>
  )
}
