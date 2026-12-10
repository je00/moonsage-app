// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「设备」页签的连接图（设计 6.6「图」，Z7 设计稿 Devices、DevicesDown）：
// 本机在左、VPS 居中、这一边的设备在右；本机到 VPS 是实线（本机线路的实测），VPS 到设备是虚线（面板授权的方向）。
// 位置固定，不用力导向图；每边最多 GRAPH_MAX 张卡，多的收成一张「+N 台」，点开跳到列表。
import {
  ChevronRightRounded,
  StarRounded,
  SyncAltRounded,
} from '@mui/icons-material'
import { Box, ButtonBase, Typography } from '@mui/material'
import { alpha, useTheme } from '@mui/material/styles'
import { useTranslation } from 'react-i18next'

import {
  cardLine,
  graphCards,
  kindColor,
  lineShort,
  type Device,
  type DevicesView,
  type Side,
  type Tone,
} from './devices-view'

// 几何（像素）：本机、VPS、卡片三列，卡片一张一行。整张图 410 宽：App 默认窗口里右边还要放 260 宽的路径栏
const LOCAL_W = 84
const HUB_W = 76
const CARD_W = 150
const CARD_H = 46
const GAP = 8
const COL_GAP = 50
const NODE_H = 56
const PAD_Y = 30 // 上面留出本机到 VPS 那段的字

function useToneColor() {
  const theme = useTheme()
  return (tone: Tone) =>
    ({
      ok: theme.palette.success.main,
      bad: theme.palette.error.main,
      off: theme.palette.text.disabled,
      muted: theme.palette.text.disabled,
    })[tone]
}

export function StateDot({ tone }: { tone: Tone }) {
  const color = useToneColor()(tone)
  if (tone === 'muted') return null
  return (
    <Box
      component="span"
      sx={{
        display: 'inline-block',
        width: 8,
        height: 8,
        borderRadius: '50%',
        flexShrink: 0,
        mr: 0.75,
        ...(tone === 'off'
          ? { border: `1.5px solid ${color}` }
          : { bgcolor: color }),
      }}
    />
  )
}

/** 置顶的星：同列表、详情 */
export const PinnedIcon = () => (
  <StarRounded
    color="warning"
    sx={{ fontSize: '1.1em', mr: 0.25, flexShrink: 0 }}
  />
)

/** 互通（两边都能访问） */
const MutualIcon = () => (
  <SyncAltRounded
    sx={{ fontSize: '1em', ml: 0.5, flexShrink: 0, color: 'text.secondary' }}
  />
)

export function DevicesGraph({
  view,
  side,
  localAddress,
  selected,
  onSelect,
  onMore,
}: {
  view: DevicesView
  side: Side
  localAddress: string
  selected: string | null
  onSelect: (id: string) => void
  onMore: () => void
}) {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const theme = useTheme()
  const { cards, more } = graphCards(view, side)
  const rows = cards.length + (more ? 1 : 0)
  const listH = Math.max(rows, 1) * CARD_H + Math.max(rows - 1, 0) * GAP
  const height = Math.max(listH, NODE_H) + PAD_Y * 2
  const cy = height / 2
  const hubX = LOCAL_W + COL_GAP
  const cardX = hubX + HUB_W + COL_GAP
  const width = cardX + CARD_W
  const busX = hubX + HUB_W + COL_GAP / 2
  const rowY = (i: number) =>
    PAD_Y + (height - PAD_Y * 2 - listH) / 2 + i * (CARD_H + GAP) + CARD_H / 2
  const down = view.line.down
  const lineColor = down ? theme.palette.error.main : theme.palette.success.main
  const grantColor = theme.palette.text.disabled
  const vps = view.devices.find((d) => d.kind === 'vps')
  const vpsId = vps ? `${vps.kind}:${vps.name}` : null
  const marker = `arrow-${side}`

  return (
    // 图底是画布色的一块凹槽（同面板连接图），上面的卡用卡片色，和外层卡片分得开
    <Box
      sx={{
        overflowX: 'auto',
        borderRadius: 1.5,
        bgcolor: 'var(--background-color)',
      }}
    >
      <Box
        sx={{ position: 'relative', width, height, mx: 'auto' }}
        data-testid="devices-graph"
      >
        <svg
          width={width}
          height={height}
          style={{ position: 'absolute', inset: 0 }}
          aria-hidden="true"
        >
          <defs>
            <marker
              id={marker}
              viewBox="0 0 8 8"
              refX="7"
              refY="4"
              markerWidth="7"
              markerHeight="7"
              orient="auto-start-reverse"
            >
              <path d="M0,0 L8,4 L0,8 z" fill={grantColor} />
            </marker>
          </defs>
          {/* 本机 → VPS：实线，颜色是本机线路的实测；断了画成红虚线 */}
          <line
            x1={LOCAL_W}
            y1={cy}
            x2={hubX}
            y2={cy}
            stroke={lineColor}
            strokeWidth={2}
            strokeDasharray={down ? '5 4' : undefined}
          />
          {/* VPS → 设备：虚线，面板授权的方向 */}
          {rows > 0 && (
            <>
              <line
                x1={hubX + HUB_W}
                y1={cy}
                x2={busX}
                y2={cy}
                stroke={grantColor}
                strokeDasharray="4 4"
                markerStart={side === 'inbound' ? `url(#${marker})` : undefined}
              />
              <line
                x1={busX}
                y1={Math.min(rowY(0), cy)}
                x2={busX}
                y2={Math.max(rowY(rows - 1), cy)}
                stroke={grantColor}
                strokeDasharray="4 4"
              />
            </>
          )}
          {Array.from({ length: rows }, (_, i) => (
            <line
              key={i}
              x1={busX}
              y1={rowY(i)}
              x2={cardX - 2}
              y2={rowY(i)}
              stroke={grantColor}
              strokeDasharray="4 4"
              markerEnd={side === 'outbound' ? `url(#${marker})` : undefined}
            />
          ))}
        </svg>

        {/* 本机到 VPS 那段的字：放在两个节点上方，居中在连线上 */}
        <Typography
          variant="caption"
          noWrap
          data-testid="devices-graph-line"
          sx={{
            position: 'absolute',
            left: LOCAL_W / 2,
            width: LOCAL_W / 2 + COL_GAP + HUB_W / 2,
            top: cy - NODE_H / 2 - 20,
            textAlign: 'center',
            color: down ? 'error.main' : 'text.secondary',
            fontWeight: down ? 600 : undefined,
          }}
        >
          {lineShort(view, tt)}
        </Typography>

        <Node
          x={0}
          y={cy - NODE_H / 2}
          w={LOCAL_W}
          title={t('moonsage.devices.local')}
          sub={tt('moonsage.devices.localSub', { address: localAddress })}
          color={theme.palette.primary.main}
        />
        <Node
          x={hubX}
          y={cy - NODE_H / 2}
          w={HUB_W}
          title={t('moonsage.devices.hub')}
          sub={t('moonsage.devices.hubSub')}
          color={kindColor('vps', theme.palette.mode)}
          round
          selected={!!vpsId && selected === vpsId}
          onClick={vpsId ? () => onSelect(vpsId) : undefined}
        />

        {cards.map((d, i) => (
          <DeviceCard
            key={`${d.kind}:${d.name}`}
            view={view}
            d={d}
            x={cardX}
            y={rowY(i) - CARD_H / 2}
            selected={selected === `${d.kind}:${d.name}`}
            onClick={() => onSelect(`${d.kind}:${d.name}`)}
          />
        ))}
        {more && (
          <ButtonBase
            onClick={onMore}
            data-testid="devices-graph-more"
            sx={{
              position: 'absolute',
              left: cardX,
              top: rowY(cards.length) - CARD_H / 2,
              width: CARD_W,
              height: CARD_H,
              px: 1.25,
              borderRadius: 1.5,
              border: '1px dashed var(--window-border-color)',
              bgcolor: 'var(--surface-card)',
              justifyContent: 'flex-start',
              textAlign: 'left',
            }}
          >
            <Box sx={{ minWidth: 0 }}>
              <Typography
                variant="body2"
                sx={{ fontWeight: 600, display: 'flex', alignItems: 'center' }}
              >
                {tt('moonsage.devices.more', { n: more.count })}
                <ChevronRightRounded fontSize="small" />
              </Typography>
              <Typography variant="caption" color="text.secondary" noWrap>
                {view.line.down || view.stale
                  ? t('moonsage.devices.moreUnseen')
                  : tt('moonsage.devices.moreSub', {
                      online: more.online,
                      offline: more.offline,
                    })}
              </Typography>
            </Box>
          </ButtonBase>
        )}
      </Box>
    </Box>
  )
}

function Node({
  x,
  y,
  w,
  title,
  sub,
  color,
  round,
  selected,
  onClick,
}: {
  x: number
  y: number
  w: number
  title: string
  sub: string
  color: string
  round?: boolean
  selected?: boolean
  onClick?: () => void
}) {
  const theme = useTheme()
  return (
    <ButtonBase
      disabled={!onClick}
      onClick={onClick}
      sx={{
        position: 'absolute',
        left: x,
        top: y,
        width: w,
        height: NODE_H,
        borderRadius: round ? `${NODE_H / 2}px` : 1.5,
        border: `${selected ? 2 : 1.5}px solid ${selected ? theme.palette.primary.main : color}`,
        bgcolor: alpha(color, 0.08),
        flexDirection: 'column',
        '&.Mui-disabled': { color: 'inherit' },
      }}
    >
      <Typography variant="body2" sx={{ fontWeight: 600, color }}>
        {title}
      </Typography>
      <Typography variant="caption" color="text.secondary" noWrap>
        {sub}
      </Typography>
    </ButtonBase>
  )
}

function DeviceCard({
  view,
  d,
  x,
  y,
  selected,
  onClick,
}: {
  view: DevicesView
  d: Device
  x: number
  y: number
  selected: boolean
  onClick: () => void
}) {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const theme = useTheme()
  const line = cardLine(view, d, tt)
  const bad = line.tone === 'bad'
  const kc = kindColor(d.kind, theme.palette.mode)
  return (
    <ButtonBase
      onClick={onClick}
      data-testid={`device-card-${d.name}`}
      sx={{
        position: 'absolute',
        left: x,
        top: y,
        width: CARD_W,
        height: CARD_H,
        px: 1.25,
        borderRadius: 1.5,
        justifyContent: 'flex-start',
        textAlign: 'left',
        border: `${selected ? 2 : 1}px solid ${
          selected
            ? theme.palette.primary.main
            : bad
              ? theme.palette.error.main
              : 'var(--window-border-color)'
        }`,
        borderLeft: `3px solid ${kc}`,
        bgcolor: bad
          ? alpha(theme.palette.error.main, 0.08)
          : 'var(--surface-card)',
      }}
    >
      <Box sx={{ minWidth: 0, width: '100%' }}>
        <Typography
          variant="body2"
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
          {d.direction === 'mutual' && <MutualIcon />}
        </Typography>
        <Typography
          variant="caption"
          noWrap
          sx={{
            display: 'flex',
            alignItems: 'center',
            color: bad ? 'error.main' : 'text.secondary',
          }}
        >
          <StateDot tone={line.tone} />
          <Box
            component="span"
            sx={{ overflow: 'hidden', textOverflow: 'ellipsis' }}
          >
            {line.text}
          </Box>
        </Typography>
      </Box>
    </ButtonBase>
  )
}
