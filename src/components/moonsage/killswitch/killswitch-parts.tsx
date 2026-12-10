// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。断网保护（Z8h，Z8h 方案）几处共用的小块：一句话、要提醒的事、临时直连按钮。
import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Stack,
  Typography,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import { useTranslation } from 'react-i18next'

import {
  KS_TONE_COLOR,
  type KsProblem,
  type KsView,
} from '@/components/moonsage/killswitch/killswitch-view'
import type { useKillswitch } from '@/hooks/use-killswitch'
import { useServiceInstaller } from '@/hooks/use-service-installer'

/** 一句话，前面一个颜色点。 */
export const KsTitle = ({
  view,
  variant = 'body1',
}: {
  view: KsView
  variant?: 'body1' | 'h6'
}) => (
  <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
    <Box
      sx={{
        width: 10,
        height: 10,
        borderRadius: '50%',
        bgcolor: KS_TONE_COLOR[view.tone],
        flexShrink: 0,
      }}
    />
    <Typography variant={variant} sx={{ fontWeight: 600 }}>
      {view.title}
    </Typography>
  </Stack>
)

/** 要提醒的事：出了什么事一行，该怎么办一行；能当场点的带一个按钮（窄的地方放在字下面，宽的放右边）。 */
export const KsProblems = ({
  problems,
  dense,
}: {
  problems: KsProblem[]
  dense?: boolean
}) => {
  const { t } = useTranslation()
  const { installServiceAndRestartCore } = useServiceInstaller()
  const install = useLockFn(installServiceAndRestartCore)
  if (problems.length === 0) return null
  const button = (p: KsProblem) =>
    p.action === 'installService' ? (
      <Button
        color="inherit"
        size="small"
        variant={dense ? 'outlined' : 'text'}
        sx={{ whiteSpace: 'nowrap', ...(dense ? { mt: 0.5 } : {}) }}
        onClick={() => void install()}
      >
        {t('moonsage.killswitch.installService')}
      </Button>
    ) : undefined
  return (
    <Stack spacing={dense ? 0.5 : 1}>
      {problems.map((p) => (
        <Alert
          key={p.key}
          severity={p.severity}
          sx={dense ? { py: 0, '& .MuiAlert-message': { py: 0.5 } } : undefined}
          action={dense ? undefined : button(p)}
        >
          <Typography variant="body2" sx={{ fontWeight: 500 }}>
            {p.text}
          </Typography>
          <Typography variant="body2" color="text.secondary">
            {p.fix}
          </Typography>
          {dense && button(p)}
        </Alert>
      ))}
    </Stack>
  )
}

/** 「临时直连 5 分钟」；临时直连中换成倒计时和「现在恢复」。开着才有（关着时 moonsaged 也拒，方案 D7）。 */
export const KsPause = ({
  ks,
  help,
}: {
  ks: ReturnType<typeof useKillswitch>
  help?: boolean
}) => {
  const { t } = useTranslation()
  const { view, busy, pause, setOn } = ks
  if (view.kind === 'paused') {
    return (
      <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
        <Button
          size="small"
          variant="contained"
          disabled={busy}
          data-testid="ks-resume"
          onClick={() => void setOn(true)}
        >
          {t('moonsage.killswitch.resume')}
        </Button>
      </Stack>
    )
  }
  if (!view.canPause) return null
  return (
    <Stack spacing={0.5} sx={{ alignItems: 'flex-start' }}>
      <Button
        size="small"
        variant="outlined"
        disabled={busy}
        data-testid="ks-pause"
        onClick={() => void pause()}
      >
        {t('moonsage.killswitch.pause')}
      </Button>
      {help && (
        <Typography variant="caption" color="text.secondary">
          {t('moonsage.killswitch.pauseHelp')}
        </Typography>
      )}
    </Stack>
  )
}

/**
 * 没装系统服务时打开断网保护之前的确认框（主线 11-18）：先说一开外网就全断，「装系统服务」放最前面；
 * 「仍然打开」才跑 on，「取消」什么都不做。
 */
export const KsServiceConfirm = ({
  ks,
}: {
  ks: ReturnType<typeof useKillswitch>
}) => {
  const { t } = useTranslation()
  const { installServiceAndRestartCore } = useServiceInstaller()
  const install = useLockFn(async () => {
    ks.cancelConfirm()
    await installServiceAndRestartCore()
  })
  return (
    <Dialog
      open={ks.confirming}
      onClose={ks.cancelConfirm}
      data-testid="ks-service-confirm"
    >
      <DialogTitle>{t('moonsage.killswitch.confirm.title')}</DialogTitle>
      <DialogContent>
        <Typography variant="body2">
          {t('moonsage.killswitch.confirm.body')}
        </Typography>
      </DialogContent>
      <DialogActions>
        <Button
          variant="contained"
          data-testid="ks-confirm-install"
          onClick={() => void install()}
        >
          {t('moonsage.killswitch.installService')}
        </Button>
        <Button
          variant="outlined"
          color="warning"
          data-testid="ks-confirm-force"
          onClick={() => void ks.confirmOn()}
        >
          {t('moonsage.killswitch.confirm.force')}
        </Button>
        <Button variant="outlined" onClick={ks.cancelConfirm}>
          {t('shared.actions.cancel')}
        </Button>
      </DialogActions>
    </Dialog>
  )
}
