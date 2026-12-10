// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「设备」页签的列表（设计 6.6「列表」，Z7 设计稿 DevicesList）：一行一台，
// 设备和方向、在线（VPS 看握手）、端口（本机实测）、正在连、授权（面板）；排序同图（moonsaged 排好的）。
// 设备多时这里是看全量的地方。点一行在下面展开它的三段路径。
import {
  Box,
  Chip,
  Collapse,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  Typography,
} from '@mui/material'
import { alpha, useTheme } from '@mui/material/styles'
import { Fragment } from 'react'
import { useTranslation } from 'react-i18next'

import { MONACO_FONT_FAMILY } from '@/utils/font-family'

import { DeviceDetail } from './device-detail'
import { PinnedIcon, StateDot } from './devices-graph'
import {
  cardLine,
  routeText,
  connText,
  kindColor,
  onlineText,
  portText,
  scopeText,
  type Device,
  type DevicesView,
  type DirectStatus,
  type Side,
} from './devices-view'

export function DevicesList({
  view,
  list,
  side,
  now,
  selected,
  onSelect,
  busy,
  onRetest,
  onStar,
  direct,
}: {
  view: DevicesView
  list: Device[]
  side: Side
  now: number
  selected: string | null
  onSelect: (id: string | null) => void
  busy: boolean
  onRetest: (name: string) => void
  onStar: (name: string, on: boolean) => void
  /** moonsaged 的打洞直连那一块（Z13d）；旧版没有 */
  direct?: DirectStatus | null
}) {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const theme = useTheme()
  const cell = { py: 0.75, px: 1, fontSize: 13 }

  return (
    <Table
      size="small"
      data-testid="devices-list"
      sx={{ tableLayout: 'fixed' }}
    >
      <TableHead>
        <TableRow>
          <TableCell sx={{ ...cell, width: '24%' }}>
            {t('moonsage.devices.cols.device')}
          </TableCell>
          <TableCell sx={{ ...cell, width: '19%' }}>
            {t('moonsage.devices.cols.online')}
          </TableCell>
          <TableCell sx={{ ...cell, width: '25%' }}>
            {t('moonsage.devices.cols.port')}
          </TableCell>
          <TableCell sx={{ ...cell, width: '13%' }}>
            {t('moonsage.devices.cols.conn')}
          </TableCell>
          <TableCell sx={{ ...cell, width: '19%' }}>
            {t('moonsage.devices.cols.grant')}
          </TableCell>
        </TableRow>
      </TableHead>
      <TableBody>
        {list.map((d) => {
          const id = `${d.kind}:${d.name}`
          const open = selected === id
          const line = cardLine(view, d, tt)
          const bad = d.state === 'bad'
          const scopes = side === 'outbound' ? d.outbound : d.inbound
          const route = routeText(direct, d, now, tt)
          return (
            <Fragment key={id}>
              <TableRow
                hover
                selected={open}
                onClick={() => onSelect(open ? null : id)}
                data-testid={`device-row-${d.name}`}
                sx={{
                  cursor: 'pointer',
                  bgcolor: bad
                    ? alpha(theme.palette.error.main, 0.06)
                    : undefined,
                  '& > td': { borderBottom: open ? 'none' : undefined },
                }}
              >
                <TableCell sx={cell}>
                  <Box
                    sx={{
                      display: 'flex',
                      alignItems: 'center',
                      gap: 0.75,
                      minWidth: 0,
                    }}
                  >
                    <Box
                      sx={{
                        width: 6,
                        height: 6,
                        borderRadius: d.kind === 'vless' ? '1px' : '50%',
                        bgcolor: kindColor(d.kind, theme.palette.mode),
                        flexShrink: 0,
                      }}
                    />
                    <Typography
                      variant="body2"
                      sx={{
                        fontWeight: 600,
                        fontSize: 13,
                        display: 'flex',
                        alignItems: 'center',
                        minWidth: 0,
                      }}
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
                    <Chip
                      size="small"
                      variant="outlined"
                      label={t(`moonsage.devices.dirShort.${d.direction}`)}
                      sx={{
                        height: 18,
                        fontSize: 11,
                        '& .MuiChip-label': { px: 0.75 },
                      }}
                    />
                    {route?.direct && (
                      <Chip
                        size="small"
                        color="success"
                        variant="outlined"
                        label={t('moonsage.devices.route.badge')}
                        title={route.text}
                        data-testid={`device-direct-${d.name}`}
                        sx={{
                          height: 18,
                          fontSize: 11,
                          '& .MuiChip-label': { px: 0.75 },
                        }}
                      />
                    )}
                  </Box>
                </TableCell>
                <TableCell sx={cell}>
                  <Box sx={{ display: 'flex', alignItems: 'center' }}>
                    {/* 在线那一栏的点只说在线没有：看不出、暂时看不到的不画 */}
                    {d.kind !== 'vps' &&
                      !['unseen', 'unknown'].includes(d.state) && (
                        <StateDot
                          tone={
                            d.state === 'off' || d.state === 'quiet'
                              ? 'off'
                              : 'ok'
                          }
                        />
                      )}
                    <Box
                      component="span"
                      sx={{
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                      }}
                    >
                      {onlineText(view, d, tt)}
                    </Box>
                  </Box>
                </TableCell>
                <TableCell
                  sx={{ ...cell, color: bad ? 'error.main' : undefined }}
                  title={portText(d, now, tt)}
                >
                  <Box sx={{ display: 'flex', alignItems: 'center' }}>
                    {line.tone === 'bad' && <StateDot tone="bad" />}
                    <Box
                      component="span"
                      sx={{
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                      }}
                    >
                      {portText(d, now, tt)}
                    </Box>
                  </Box>
                </TableCell>
                <TableCell sx={cell}>{connText(d, tt) || '—'}</TableCell>
                <TableCell
                  sx={{
                    ...cell,
                    fontFamily: MONACO_FONT_FAMILY,
                    fontSize: 12,
                  }}
                  title={scopeText(scopes, tt)}
                >
                  <Box
                    sx={{
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {scopeText(scopes, tt) || '—'}
                  </Box>
                </TableCell>
              </TableRow>
              <TableRow>
                <TableCell
                  colSpan={5}
                  sx={{ p: 0, borderBottom: open ? undefined : 'none' }}
                >
                  <Collapse in={open} unmountOnExit>
                    <Box sx={{ px: 2, py: 1.5 }}>
                      <DeviceDetail
                        view={view}
                        d={d}
                        now={now}
                        busy={busy}
                        onRetest={() => onRetest(d.name)}
                        onStar={(on) => onStar(d.name, on)}
                        compact
                        direct={direct}
                      />
                    </Box>
                  </Collapse>
                </TableCell>
              </TableRow>
            </Fragment>
          )
        })}
      </TableBody>
    </Table>
  )
}
