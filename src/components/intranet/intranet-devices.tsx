// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「内网」页的「设备」页签（设计 6.6，Z7 设计稿 Devices、DevicesList、DevicesDown）：
// 图 / 列表、我可访问 / 可访问我、搜索、重测；选中一台看三段路径；本机线路断了顶上只说一次。
// 数据经 moonsaged 控制口的 devices 命令取（和 moonsage devices 同一套判断，Z8f 方案）。
import { ClearRounded } from '@mui/icons-material'
import {
  Alert,
  Box,
  Button,
  ButtonGroup,
  Chip,
  IconButton,
  Link,
  Stack,
  Typography,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import { useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { BaseEmpty, BaseLoading, BaseStyledTextField } from '@/components/base'
import { SurfaceCard } from '@/components/moonsage/surface-card'
import { useDevices } from '@/hooks/use-devices'
import { moonsageSetLink } from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { openExternalUrl } from '@/utils/open-external-url'

import { DeviceDetail } from './device-detail'
import { DevicesGraph } from './devices-graph'
import { DevicesList } from './devices-list'
import {
  canProbe,
  graphCards,
  matches,
  panelLink,
  sideDevices,
  type Side,
} from './devices-view'
import type { IntranetSnapshot } from './intranet-view'

type Mode = 'graph' | 'list'
const MODE_KEY = 'moonsage.devices.mode'

// 记住上次选的「图 / 列表」（设计 6.6）；存不了、读不了就用图
function loadMode(): Mode {
  try {
    return localStorage.getItem(MODE_KEY) === 'list' ? 'list' : 'graph'
  } catch {
    return 'graph'
  }
}
function saveMode(m: Mode) {
  try {
    localStorage.setItem(MODE_KEY, m)
  } catch {
    // 只是少记一次
  }
}

export function IntranetDevices({
  snapshot,
  now,
  onGoStatus,
}: {
  snapshot: IntranetSnapshot | null
  now: number
  onGoStatus: () => void
}) {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const status = snapshot?.status ?? null
  const ready = !!status && !status.enroll && !status.link_down
  const [side, setSide] = useState<Side>('outbound')
  const [mode, setMode] = useState<Mode>(loadMode)
  const [query, setQuery] = useState('')
  const [folded, setFolded] = useState(false)
  const [selected, setSelected] = useState<string | null>(null)
  const selectedName = selected
    ? selected.slice(selected.indexOf(':') + 1)
    : null
  const { view, error, busy, notice, retestAll, retestOne, star } = useDevices(
    ready,
    selectedName,
  )

  const list = useMemo(() => {
    if (!view) return []
    let l = sideDevices(view, side).filter((d) => matches(d, query))
    if (folded) {
      const shown = new Set(
        graphCards(view, side).cards.map((d) => `${d.kind}:${d.name}`),
      )
      l = l.filter((d) => d.kind !== 'vps' && !shown.has(`${d.kind}:${d.name}`))
    }
    return l
  }, [view, side, query, folded])

  // 图上默认选中排在最前的那台：打开页签那一问还不知道是它，第一份视图回来后它要是还没测过，补探一次（只这一次）
  const autoProbedRef = useRef(false)
  useEffect(() => {
    if (!view || autoProbedRef.current || selected || mode !== 'graph') return
    autoProbedRef.current = true
    const first = sideDevices(view, side).find((d) => d.kind !== 'vps')
    if (first && canProbe(first) && !first.measured)
      void retestOne(first.name, false)
  }, [view, selected, mode, side, retestOne])

  const connect = useLockFn(async () => {
    try {
      await moonsageSetLink(true)
    } catch (e) {
      showNotice.error(e)
    }
  })

  if (!status || status.enroll) {
    return <Alert severity="info">{t('moonsage.devices.notReady')}</Alert>
  }
  if (status.link_down) {
    // 手动断开不是线路断了：不取设备，给一个连上的按钮（同「状态」页签的开关，要管理员密码）
    return (
      <Alert
        severity="info"
        data-testid="devices-link-down"
        action={
          <Button color="inherit" size="small" onClick={() => void connect()}>
            {t('moonsage.intranet.connect')}
          </Button>
        }
      >
        {t('moonsage.devices.linkDown')}
      </Alert>
    )
  }

  const counts = view
    ? {
        outbound: sideDevices(view, 'outbound').length,
        inbound: sideDevices(view, 'inbound').length,
      }
    : { outbound: 0, inbound: 0 }
  // 图上没选的时候默认看排在最前的那台（多半就是有问题的那台）
  const graphList = view
    ? sideDevices(view, side).filter((d) => matches(d, query))
    : []
  const current =
    graphList.find((d) => `${d.kind}:${d.name}` === selected) ??
    (mode === 'graph' ? graphList.find((d) => d.kind !== 'vps') : undefined)
  const panel = view ? panelLink(view) : null
  const switchMode = (m: Mode) => {
    setMode(m)
    saveMode(m)
  }

  return (
    <Stack spacing={1.5} data-testid="intranet-devices">
      {error && (
        <Alert severity="warning">
          {tt('moonsage.devices.error', { message: error })}
          {view && ` ${t('moonsage.devices.keepOld')}`}
        </Alert>
      )}
      {view?.line.down && (
        <Alert
          severity="error"
          data-testid="devices-down-banner"
          action={
            <Button color="inherit" size="small" onClick={onGoStatus}>
              {t('moonsage.devices.banner.toStatus')}
            </Button>
          }
        >
          <strong>{t('moonsage.devices.banner.title')}</strong>
          {t('moonsage.punct.gap')}
          {view.devices.length === 0
            ? t('moonsage.devices.banner.noView')
            : tt(
                `moonsage.devices.banner.${view.line.reason === 'unreachable' ? 'unreachable' : 'daemon'}`,
              )}
        </Alert>
      )}
      {view && !view.line.down && !view.online_available && (
        <Alert severity="info">{t('moonsage.devices.onlineUnavailable')}</Alert>
      )}
      {notice && (
        <Alert severity="info">
          {t(
            notice === 'cut'
              ? 'moonsage.devices.probeCut'
              : 'moonsage.devices.probeLimited',
          )}
        </Alert>
      )}

      <Stack
        direction="row"
        sx={{ alignItems: 'center', flexWrap: 'wrap', gap: 1 }}
      >
        <ButtonGroup size="small">
          {(['outbound', 'inbound'] as const).map((s) => (
            <Button
              key={s}
              variant={side === s ? 'contained' : 'outlined'}
              onClick={() => {
                setSide(s)
                setFolded(false)
              }}
              data-testid={`devices-side-${s}`}
            >
              {tt(`moonsage.devices.side.${s}`, { n: counts[s] })}
            </Button>
          ))}
        </ButtonGroup>
        <Box sx={{ width: 200 }}>
          <BaseStyledTextField
            placeholder={t('moonsage.devices.search')}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            slotProps={{
              htmlInput: { 'aria-label': t('moonsage.devices.search') },
              input: {
                endAdornment: query && (
                  <IconButton
                    size="small"
                    aria-label={t('shared.placeholders.resetInput')}
                    onClick={() => setQuery('')}
                  >
                    <ClearRounded fontSize="inherit" />
                  </IconButton>
                ),
              },
            }}
          />
        </Box>
        <Box sx={{ flex: 1 }} />
        <ButtonGroup size="small">
          {(['graph', 'list'] as const).map((m) => (
            <Button
              key={m}
              variant={mode === m ? 'contained' : 'outlined'}
              onClick={() => switchMode(m)}
              data-testid={`devices-mode-${m}`}
            >
              {t(`moonsage.devices.view.${m}`)}
            </Button>
          ))}
        </ButtonGroup>
        <Button
          variant="contained"
          size="small"
          disabled={!view || !!busy || view.line.down}
          onClick={() => void retestAll()}
          data-testid="devices-retest"
        >
          {busy === 'all'
            ? t('moonsage.devices.retesting')
            : t('moonsage.devices.retest')}
        </Button>
      </Stack>

      {!view && !error && (
        <Stack
          direction="row"
          spacing={1}
          sx={{ alignItems: 'center', color: 'text.secondary' }}
        >
          <BaseLoading />
          <Typography variant="body2">
            {t('moonsage.devices.loading')}
          </Typography>
        </Stack>
      )}
      {view && view.devices.length === 0 && !view.line.down && (
        <SurfaceCard>
          <SmallEmpty text={t('moonsage.devices.empty')} />
        </SurfaceCard>
      )}

      {view && view.devices.length > 0 && mode === 'graph' && (
        <Stack direction="row" sx={{ gap: 1.5, alignItems: 'flex-start' }}>
          <SurfaceCard sx={{ flex: '1 1 auto', minWidth: 0, p: 1.5 }}>
            {graphList.length === 0 ? (
              <SmallEmpty
                text={t(
                  query
                    ? 'moonsage.devices.noMatch'
                    : 'moonsage.devices.emptySide',
                )}
              />
            ) : (
              <DevicesGraph
                view={{ ...view, devices: graphList }}
                side={side}
                localAddress={status.address}
                selected={current ? `${current.kind}:${current.name}` : null}
                onSelect={setSelected}
                onMore={() => {
                  setFolded(true)
                  switchMode('list')
                }}
              />
            )}
          </SurfaceCard>
          <SurfaceCard sx={{ flex: '0 0 260px', minWidth: 0, p: 2 }}>
            {current ? (
              <DeviceDetail
                view={view}
                d={current}
                now={now}
                busy={!!busy}
                onRetest={() => void retestOne(current.name)}
                onStar={(on) => void star(current.name, on)}
                direct={status.direct ?? null}
              />
            ) : (
              <Typography variant="body2" color="text.secondary">
                {t('moonsage.devices.selectHint')}
              </Typography>
            )}
          </SurfaceCard>
        </Stack>
      )}

      {view && view.devices.length > 0 && mode === 'list' && (
        <SurfaceCard sx={{ overflow: 'hidden' }}>
          {folded && (
            <Box sx={{ px: 1.5, pt: 1.5 }}>
              <Chip
                size="small"
                label={tt('moonsage.devices.moreFilter', { n: list.length })}
                onDelete={() => setFolded(false)}
                data-testid="devices-folded-filter"
              />
            </Box>
          )}
          {list.length === 0 ? (
            <SmallEmpty
              text={t(
                query
                  ? 'moonsage.devices.noMatch'
                  : 'moonsage.devices.emptySide',
              )}
            />
          ) : (
            <DevicesList
              view={view}
              list={list}
              side={side}
              now={now}
              selected={selected}
              onSelect={setSelected}
              busy={!!busy}
              onRetest={(n) => void retestOne(n)}
              onStar={(n, on) => void star(n, on)}
              direct={status.direct ?? null}
            />
          )}
          <Typography
            variant="caption"
            color="text.secondary"
            sx={{ display: 'block', px: 1.5, py: 1 }}
          >
            {t('moonsage.devices.sortNote')}
          </Typography>
        </SurfaceCard>
      )}

      <Stack
        direction="row"
        sx={{ alignItems: 'center', gap: 2, flexWrap: 'wrap' }}
      >
        <Typography variant="caption" color="text.secondary" sx={{ flex: 1 }}>
          {t('moonsage.devices.legend')}
        </Typography>
        {panel && (
          <Link
            component="button"
            variant="caption"
            onClick={() => void openExternalUrl(panel)}
            data-testid="devices-panel-link"
          >
            {t('moonsage.devices.panel')}
          </Link>
        )}
      </Stack>
    </Stack>
  )
}

const SmallEmpty = ({ text }: { text: string }) => (
  <Box sx={{ py: 3, fontSize: 12 }}>
    <BaseEmpty text={text} />
  </Box>
)
