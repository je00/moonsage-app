// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。向导第一步「登记这台电脑」（设计稿 Wizard，Z8e 方案）：没装服务时给装的命令；
// 填设备名、前门生成登记码；等批准时二维码、公钥指纹、登记码、倒计时；作废时重新生成。要 root 的都走管理员认证。
import { ContentCopyRounded } from '@mui/icons-material'
import {
  Alert,
  Box,
  Button,
  CircularProgress,
  Collapse,
  Link,
  Stack,
  TextField,
  Typography,
} from '@mui/material'
import { writeText } from '@tauri-apps/plugin-clipboard-manager'
import { useLockFn } from 'ahooks'
import { QRCodeSVG } from 'qrcode.react'
import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { IS_LINUX, IS_WINDOWS } from '@/components/moonsage/os'
import {
  moonsageEnrollCancel,
  moonsageEnrollDefaults,
  moonsageEnrollRenew,
  moonsageEnrollStart,
  moonsageInstallBundle,
} from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { MONACO_FONT_FAMILY } from '@/utils/font-family'

import { ProfileFileImportButton } from './enroll-import'
import {
  countdown,
  qrValue,
  type EnrollStage,
  type EnrollViewData,
  type Starting,
} from './enroll-view'

const INSTALL_COMMAND = 'sudo sh moonsage-install.sh --no-setup'

const VOID_KEYS = {
  expired: 'moonsage.enroll.void.expired',
  cancelled: 'moonsage.enroll.void.cancelled',
  failed: 'moonsage.enroll.void.failed',
  bad_reply: 'moonsage.enroll.void.bad_reply',
} as const
const voidKey = (phase?: string) =>
  VOID_KEYS[(phase ?? 'expired') as keyof typeof VOID_KEYS] ?? VOID_KEYS.expired

const pad = (n: number) => String(n).padStart(2, '0')
const hhmmss = (ms: number) => {
  const d = new Date(ms)
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`
}

const Mono = ({ children }: { children: React.ReactNode }) => (
  <Box
    component="span"
    sx={{
      fontFamily: MONACO_FONT_FAMILY,
      fontSize: 13,
      wordBreak: 'break-all',
      whiteSpace: 'inherit',
    }}
  >
    {children}
  </Box>
)

/** 跑一件要 root 的事：false 是用户在认证框上点了取消（不算错）。 */
async function privileged(run: () => Promise<boolean>, after: () => unknown) {
  try {
    await run()
  } catch (err) {
    showNotice.error(err)
  }
  await after()
}

interface Props {
  stage: EnrollStage
  data: EnrollViewData | null
  errorMessage: string
  now: number
  onChanged: () => unknown
  onImport: () => void
  onStarting: Starting
}

export const EnrollRegister = ({
  stage,
  data,
  errorMessage,
  now,
  onChanged,
  onImport,
  onStarting,
}: Props) => {
  const { t } = useTranslation()
  const e = data?.enroll ?? null
  const renew = useLockFn(() => privileged(moonsageEnrollRenew, onChanged))
  const cancel = useLockFn(() => privileged(moonsageEnrollCancel, onChanged))
  const install = useLockFn(() => privileged(moonsageInstallBundle, onChanged))

  // Z8g：App 带着 moonsaged，一键装（弹一次管理员认证）
  if (stage === 'install') {
    return (
      <Stack spacing={1.5} sx={{ alignItems: 'flex-start' }}>
        <Typography variant="h6">
          {t('moonsage.enroll.install.title')}
        </Typography>
        <Typography variant="body2" color="text.secondary">
          {t('moonsage.enroll.install.help', {
            version: data?.bundle?.bundled ?? '',
          })}
        </Typography>
        <Button variant="contained" onClick={() => void install()}>
          {t('moonsage.enroll.install.button')}
        </Button>
        <Typography variant="body2" color="text.secondary">
          {t('moonsage.enroll.install.after')}
        </Typography>
      </Stack>
    )
  }
  if (stage === 'move_app') {
    return (
      <Stack spacing={1.5}>
        <Typography variant="h6">
          {t(
            IS_WINDOWS
              ? 'moonsage.enroll.moveApp.titleWin'
              : IS_LINUX
                ? 'moonsage.enroll.moveApp.titleLinux'
                : 'moonsage.enroll.moveApp.title',
          )}
        </Typography>
        <Alert severity="warning">{data?.bundle?.location}</Alert>
      </Stack>
    )
  }

  if (stage === 'not_installed') {
    return (
      <Stack spacing={1.5}>
        <Typography variant="h6">
          {t('moonsage.enroll.notInstalled.title')}
        </Typography>
        <Typography variant="body2" color="text.secondary">
          {t(
            IS_WINDOWS
              ? 'moonsage.enroll.notInstalled.helpWin'
              : 'moonsage.enroll.notInstalled.help',
          )}
        </Typography>
        {/* Windows 上服务跟着安装程序装（Z9c C1），没有命令行那一行 */}
        {!IS_WINDOWS && <CopyBox text={INSTALL_COMMAND} />}
        <Typography variant="body2" color="text.secondary">
          {t('moonsage.enroll.notInstalled.after')}
        </Typography>
      </Stack>
    )
  }
  if (stage === 'starting') {
    return (
      <Stack direction="row" spacing={1.5} sx={{ alignItems: 'center' }}>
        <CircularProgress size={20} />
        <Typography variant="body2" color="text.secondary">
          {t('moonsage.enroll.starting')}
        </Typography>
      </Stack>
    )
  }
  if (stage === 'stopped') {
    return (
      <Alert severity="warning">
        {t(
          IS_WINDOWS
            ? 'moonsage.enroll.stoppedWin'
            : IS_LINUX
              ? 'moonsage.enroll.stoppedLinux'
              : 'moonsage.enroll.stopped',
        )}
      </Alert>
    )
  }
  if (stage === 'form')
    return (
      <EnrollForm
        onChanged={onChanged}
        onImport={onImport}
        onStarting={onStarting}
      />
    )
  if (stage === 'error') {
    return (
      <Alert severity="warning">
        {t('moonsage.enroll.error', { message: errorMessage })}
      </Alert>
    )
  }

  const qr = qrValue(data, now)
  return (
    <Stack
      direction="row"
      sx={{ alignItems: 'flex-start', flexWrap: 'wrap', gap: 4 }}
    >
      <Stack
        spacing={1}
        sx={{ alignItems: 'center', flexShrink: 0, width: 280 }}
      >
        <Box
          data-testid="enroll-qr"
          data-qr={qr ?? ''}
          sx={{
            p: 1.5,
            // 二维码要白底才扫得出（深色模式也是）；没码时的说明用主题的条目底色，深色下才看得清
            bgcolor: qr ? '#fff' : 'var(--surface-item)',
            borderRadius: 2,
            border: '1px solid',
            borderColor: 'divider',
            width: 280,
            height: 280,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          {qr ? (
            <QRCodeSVG value={qr} size={256} level="L" marginSize={4} />
          ) : (
            <Typography
              variant="body2"
              color="text.secondary"
              sx={{ textAlign: 'center', px: 2 }}
            >
              {t(stage === 'void' ? voidKey(e?.phase) : VOID_KEYS.expired)}
            </Typography>
          )}
        </Box>
        {qr && (
          <Typography variant="caption" color="text.secondary">
            {t(
              data?.code?.url
                ? 'moonsage.enroll.scan'
                : 'moonsage.enroll.codeOnly',
            )}
          </Typography>
        )}
      </Stack>

      <Stack spacing={1.5} sx={{ flex: '1 1 320px', minWidth: 0 }}>
        <Typography variant="h6">
          {t('moonsage.enroll.approveTitle')}
        </Typography>
        <Typography variant="body2" color="text.secondary">
          {t('moonsage.enroll.approveHelp')}
        </Typography>
        <Alert severity="info">{t('moonsage.enroll.secretCode')}</Alert>
        <Stack direction="row" sx={{ flexWrap: 'wrap', gap: 3 }}>
          <Box>
            <Typography variant="caption" color="text.secondary">
              {t('moonsage.enroll.name')}
            </Typography>
            <Typography variant="body1">{e?.name ?? '—'}</Typography>
          </Box>
          <Box>
            <Typography variant="caption" color="text.secondary">
              {t('moonsage.enroll.fingerprint')}
            </Typography>
            <Typography variant="body1">
              <Mono>{e?.fingerprint ?? '—'}</Mono>
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {t('moonsage.enroll.fingerprintHelp')}
            </Typography>
          </Box>
        </Stack>

        {stage === 'waiting' && data?.code && (
          <>
            <CopyBox
              text={data.code.code}
              label={t('moonsage.enroll.copyCode')}
            />
            <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
              <CircularProgress size={16} />
              <Typography variant="body2">
                {t(
                  e?.front
                    ? 'moonsage.enroll.waiting'
                    : 'moonsage.enroll.offlineWaiting',
                )}
              </Typography>
            </Stack>
            {e?.code_expires != null && (
              <Typography variant="caption" color="text.secondary">
                {t('moonsage.enroll.expiresIn', {
                  left: countdown(e.code_expires, now),
                })}
              </Typography>
            )}
          </>
        )}
        {stage === 'code_gone' && e?.give_up != null && (
          <Alert severity="info">
            {t('moonsage.enroll.codeGone', { until: hhmmss(e.give_up) })}
          </Alert>
        )}
        {stage === 'void' && (
          <Alert severity="warning">
            {t(voidKey(e?.phase))}
            {e?.why ? t('moonsage.punct.label') + e.why : ''}
          </Alert>
        )}
        {e?.poll_err && stage !== 'void' && (
          <Typography variant="caption" color="warning.main">
            {t('moonsage.enroll.pollErr', { err: e.poll_err })}
          </Typography>
        )}

        <Stack direction="row" spacing={1} sx={{ pt: 1, flexWrap: 'wrap' }}>
          {stage === 'waiting' && e?.front === '' && (
            <ProfileFileImportButton enrollment onChanged={onChanged} />
          )}
          <Button
            variant={stage === 'waiting' ? 'outlined' : 'contained'}
            onClick={() => void renew()}
            sx={{ whiteSpace: 'nowrap', flexShrink: 0 }}
          >
            {t('moonsage.enroll.renew')}
          </Button>
          {stage !== 'void' && (
            <Button
              variant="text"
              color="inherit"
              onClick={() => void cancel()}
              sx={{ whiteSpace: 'nowrap', flexShrink: 0 }}
            >
              {t('moonsage.enroll.cancel')}
            </Button>
          )}
        </Stack>
        {/* Linux 的 App 不收订阅链接（92 E3），导入面板配置在终端里 sudo moonsage import：不给这个链接 */}
        {!IS_LINUX && (
          <Link
            component="button"
            variant="body2"
            onClick={onImport}
            sx={{ alignSelf: 'flex-start' }}
          >
            {t('moonsage.enroll.importLink')}
          </Link>
        )}
      </Stack>
    </Stack>
  )
}

const CopyBox = ({ text, label }: { text: string; label?: string }) => {
  const { t } = useTranslation()
  const copy = async () => {
    try {
      await writeText(text)
      showNotice.success('moonsage.enroll.copied')
    } catch (err) {
      showNotice.error(err)
    }
  }
  return (
    <Stack
      direction="row"
      spacing={1}
      sx={{
        alignItems: 'center',
        p: 1,
        borderRadius: 1,
        border: '1px solid',
        borderColor: 'divider',
        bgcolor: 'action.hover',
      }}
    >
      <Box
        sx={{
          flex: 1,
          minWidth: 0,
          overflow: 'hidden',
          textOverflow: 'ellipsis',
          whiteSpace: 'nowrap',
        }}
      >
        <Mono>{text}</Mono>
      </Box>
      <Button
        size="small"
        startIcon={<ContentCopyRounded />}
        onClick={() => void copy()}
        sx={{ flexShrink: 0 }}
      >
        {label ?? t('moonsage.enroll.copy')}
      </Button>
    </Stack>
  )
}

/** 还没生成登记码：设备名（默认电脑名）、前门（从现有订阅预填）、面板地址（放在「更多」里）。 */
const EnrollForm = ({
  onChanged,
  onImport,
  onStarting,
}: {
  onChanged: () => unknown
  onImport: () => void
  onStarting: Starting
}) => {
  const { t } = useTranslation()
  const [name, setName] = useState('')
  const [front, setFront] = useState('')
  const [panel, setPanel] = useState('')
  const [more, setMore] = useState(false)
  useEffect(() => {
    void moonsageEnrollDefaults().then((d) => {
      setName((v) => v || d.name)
      setFront((v) => v || (d.front ?? ''))
    })
  }, [])
  const start = useLockFn((offline: boolean) =>
    privileged(
      () =>
        onStarting(() =>
          moonsageEnrollStart(
            name.trim(),
            offline ? null : front.trim(),
            panel.trim(),
          ),
        ),
      onChanged,
    ),
  )
  return (
    <Stack spacing={2} sx={{ maxWidth: 520 }}>
      <Typography variant="h6">
        {t('moonsage.enroll.steps.register')}
      </Typography>
      <Typography variant="body2" color="text.secondary">
        {t(
          IS_WINDOWS
            ? 'moonsage.enroll.form.helpWin'
            : IS_LINUX
              ? 'moonsage.enroll.form.helpLinux'
              : 'moonsage.enroll.form.help',
        )}
      </Typography>
      <TextField
        size="small"
        label={t('moonsage.enroll.name')}
        helperText={t('moonsage.enroll.form.nameHelp')}
        value={name}
        onChange={(ev) => setName(ev.target.value)}
      />
      <TextField
        size="small"
        label={t('moonsage.enroll.form.front')}
        helperText={t('moonsage.enroll.form.frontHelp')}
        value={front}
        onChange={(ev) => setFront(ev.target.value)}
      />
      <Link
        component="button"
        variant="body2"
        onClick={() => setMore((v) => !v)}
        sx={{ alignSelf: 'flex-start' }}
      >
        {t('moonsage.enroll.form.more')}
      </Link>
      <Collapse in={more}>
        <TextField
          size="small"
          fullWidth
          label={t('moonsage.enroll.form.panel')}
          helperText={t('moonsage.enroll.form.panelHelp')}
          value={panel}
          onChange={(ev) => setPanel(ev.target.value)}
        />
      </Collapse>
      <Stack
        direction="row"
        spacing={2}
        sx={{ alignItems: 'center', flexWrap: 'wrap' }}
      >
        <Button
          variant="contained"
          disabled={!name.trim() || !front.trim()}
          onClick={() => void start(false)}
        >
          {t('moonsage.enroll.form.start')}
        </Button>
        <Button
          variant="outlined"
          disabled={!name.trim()}
          onClick={() => void start(true)}
        >
          {t('moonsage.enroll.startOffline')}
        </Button>
        {!IS_LINUX && (
          <Link component="button" variant="body2" onClick={onImport}>
            {t('moonsage.enroll.importLink')}
          </Link>
        )}
      </Stack>
    </Stack>
  )
}
