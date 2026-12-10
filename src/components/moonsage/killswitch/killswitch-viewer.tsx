// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。断网保护 ⚙ 对话框（Z8h，Z8h 方案；Z7 设计稿 KillSwitch，以 Z8b 方案为准）：
// 开关、一句话、要提醒的事、现状几行、临时直连、直连例外（自动的只读，手写的能增删）、已知的缝。
import { DeleteOutlineRounded } from '@mui/icons-material'
import {
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  IconButton,
  MenuItem,
  Select,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material'
import { type Ref, useImperativeHandle, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { type DialogRef, Switch } from '@/components/base'
import {
  KS_TONE_COLOR,
  checkAllow,
  exceptionRows,
  normalizeDomain,
} from '@/components/moonsage/killswitch/killswitch-view'
import { IS_LINUX, IS_WINDOWS } from '@/components/moonsage/os'
import { useKillswitch } from '@/hooks/use-killswitch'
import { MONACO_FONT_FAMILY } from '@/utils/font-family'

import {
  KsPause,
  KsProblems,
  KsServiceConfirm,
  KsTitle,
} from './killswitch-parts'

const K = 'moonsage.killswitch'

/** 加一条手写例外：域名或 IPv4、端口、协议。先在这里核一遍（Rust 那边再核）。 */
const AddException = ({ ks }: { ks: ReturnType<typeof useKillswitch> }) => {
  const { t } = useTranslation()
  const [domain, setDomain] = useState('')
  const [port, setPort] = useState('')
  const [proto, setProto] = useState<'tcp' | 'udp'>('tcp')
  const [err, setErr] = useState<string | null>(null)
  const disabled = !ks.view.canToggle || ks.busy
  const submit = async () => {
    const d = normalizeDomain(domain)
    const p = port.trim() === '' ? Number.NaN : Number(port)
    const bad = checkAllow(ks.ks, d, p, proto)
    setErr(bad)
    if (bad) return
    if (await ks.allow(true, d, p, proto)) {
      setDomain('')
      setPort('')
    }
  }
  return (
    <Stack spacing={0.5}>
      <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
        <TextField
          size="small"
          placeholder={t(`${K}.add.domain`)}
          value={domain}
          disabled={disabled}
          onChange={(e) => setDomain(e.target.value)}
          sx={{ flex: 1 }}
          slotProps={{
            htmlInput: {
              spellCheck: false,
              autoCapitalize: 'off',
              'data-testid': 'ks-add-domain',
            },
          }}
        />
        <TextField
          size="small"
          placeholder={t(`${K}.add.port`)}
          value={port}
          disabled={disabled}
          onChange={(e) => setPort(e.target.value.replace(/[^0-9]/g, ''))}
          sx={{ width: 96 }}
          slotProps={{
            htmlInput: { inputMode: 'numeric', 'data-testid': 'ks-add-port' },
          }}
        />
        <Select
          size="small"
          value={proto}
          disabled={disabled}
          onChange={(e) => setProto(e.target.value as 'tcp' | 'udp')}
          sx={{ width: 88 }}
          inputProps={{ 'aria-label': t(`${K}.add.proto`) }}
        >
          <MenuItem value="tcp">TCP</MenuItem>
          <MenuItem value="udp">UDP</MenuItem>
        </Select>
        <Button
          variant="outlined"
          disabled={disabled}
          data-testid="ks-add-submit"
          onClick={() => void submit()}
        >
          {t(`${K}.add.submit`)}
        </Button>
      </Stack>
      {err && (
        <Typography variant="caption" color="error">
          {(t as (k: string) => string)(`${K}.add.${err}`)}
        </Typography>
      )}
    </Stack>
  )
}

/** 例外表。 */
const Exceptions = ({ ks }: { ks: ReturnType<typeof useKillswitch> }) => {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const rows = exceptionRows(ks.ks, ks.now, tt)
  const disabled = !ks.view.canToggle || ks.busy
  return (
    <Stack spacing={1}>
      <Stack direction="row" spacing={1} sx={{ alignItems: 'baseline' }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 600 }}>
          {t(`${K}.exceptions`)}
        </Typography>
        <Typography variant="caption" color="text.secondary">
          {t(`${K}.exceptionsHelp`)}
        </Typography>
      </Stack>
      <Table size="small" data-testid="ks-exceptions">
        <TableHead>
          <TableRow>
            <TableCell>{t(`${K}.col.domain`)}</TableCell>
            <TableCell>{t(`${K}.col.port`)}</TableCell>
            <TableCell>{t(`${K}.col.addrs`)}</TableCell>
            <TableCell>{t(`${K}.col.source`)}</TableCell>
            <TableCell padding="checkbox" />
          </TableRow>
        </TableHead>
        <TableBody>
          {rows.map((r) => (
            <TableRow key={r.key}>
              <TableCell
                sx={{ fontFamily: MONACO_FONT_FAMILY, wordBreak: 'break-all' }}
              >
                {r.domain}
              </TableCell>
              <TableCell sx={{ whiteSpace: 'nowrap' }}>
                {`${r.proto.toUpperCase()} ${r.port}`}
              </TableCell>
              <TableCell>
                {r.addrs && (
                  <Typography
                    variant="body2"
                    sx={{ fontFamily: MONACO_FONT_FAMILY }}
                  >
                    {r.addrs}
                  </Typography>
                )}
                <Typography
                  variant="caption"
                  color={r.pending ? 'warning.main' : 'text.secondary'}
                >
                  {r.note}
                </Typography>
              </TableCell>
              <TableCell sx={{ whiteSpace: 'nowrap' }}>
                {t(r.manual ? `${K}.source.manual` : `${K}.source.auto`)}
              </TableCell>
              <TableCell padding="checkbox">
                {r.manual && (
                  <Tooltip title={t(`${K}.delete`)}>
                    <span>
                      <IconButton
                        size="small"
                        disabled={disabled}
                        aria-label={t(`${K}.delete`)}
                        onClick={() =>
                          void ks.allow(false, r.domain, r.port, r.proto)
                        }
                      >
                        <DeleteOutlineRounded fontSize="small" />
                      </IconButton>
                    </span>
                  </Tooltip>
                )}
              </TableCell>
            </TableRow>
          ))}
          {!rows.some((r) => r.manual) && (
            <TableRow>
              <TableCell colSpan={5}>
                <Typography variant="body2" color="text.secondary">
                  {t(`${K}.noManual`)}
                </Typography>
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
      <Typography variant="caption" color="text.secondary">
        {t(`${K}.add.title`)}
      </Typography>
      <AddException ks={ks} />
    </Stack>
  )
}

export function KillswitchViewer({ ref }: { ref?: Ref<DialogRef> }) {
  const { t } = useTranslation()
  const [open, setOpen] = useState(false)
  const ks = useKillswitch()
  const { view } = ks
  useImperativeHandle(ref, () => ({
    open: () => setOpen(true),
    close: () => setOpen(false),
  }))
  const hasStatus = view.rows.length > 0
  return (
    <Dialog
      open={open}
      onClose={() => setOpen(false)}
      maxWidth="md"
      fullWidth
      data-testid="ks-dialog"
    >
      <DialogTitle>{t(`${K}.name`)}</DialogTitle>
      <DialogContent>
        <Stack spacing={2}>
          <Typography variant="body2" color="text.secondary">
            {t(`${K}.intro`)}
          </Typography>
          {/* 主线 11-18：内核不走系统服务时永远认不出（设计 6.4），说明里先说 */}
          <Typography variant="body2" color="text.secondary">
            {t(`${K}.needService`)}
          </Typography>
          {/* 对话框里的开关不带 ⚙（已经在设置里了）；照现状画，认证跑完、现状跟上才变 */}
          <Stack
            direction="row"
            sx={{
              alignItems: 'center',
              justifyContent: 'space-between',
              border: 1,
              borderColor: 'divider',
              borderRadius: 2,
              px: 2,
              py: 1,
            }}
          >
            <Typography variant="subtitle1" sx={{ fontWeight: 500 }}>
              {t(`${K}.name`)}
            </Typography>
            <Switch
              edge="end"
              checked={view.checked}
              disabled={!view.canToggle || ks.busy}
              onChange={(_, v) => void (v ? ks.turnOn() : ks.setOn(false))}
              slotProps={{ input: { 'aria-label': t(`${K}.name`) } }}
            />
          </Stack>
          <KsTitle view={view} variant="h6" />
          <KsProblems problems={view.problems} />
          {hasStatus && (
            <Box
              sx={{
                display: 'grid',
                gridTemplateColumns: 'max-content 1fr',
                columnGap: 2,
                rowGap: 0.5,
              }}
            >
              {view.rows.map((r) => (
                <Box key={r.key} sx={{ display: 'contents' }}>
                  <Typography variant="body2" color="text.secondary">
                    {r.label}
                  </Typography>
                  <Typography
                    variant="body2"
                    sx={{
                      color: r.tone ? KS_TONE_COLOR[r.tone] : 'text.primary',
                    }}
                  >
                    {r.value}
                  </Typography>
                </Box>
              ))}
            </Box>
          )}
          <KsPause ks={ks} help />
          {ks.ks && <Exceptions ks={ks} />}
          <Typography variant="caption" color="text.secondary">
            {t(
              IS_WINDOWS
                ? `${K}.gapsWin`
                : IS_LINUX
                  ? `${K}.gapsLinux`
                  : `${K}.gaps`,
            )}
          </Typography>
        </Stack>
      </DialogContent>
      <KsServiceConfirm ks={ks} />
      <DialogActions>
        <Button variant="outlined" onClick={() => setOpen(false)}>
          {t('shared.actions.close')}
        </Button>
      </DialogActions>
    </Dialog>
  )
}
