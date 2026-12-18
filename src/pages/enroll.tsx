// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。首次运行向导（Z8e，设计 7.4、设计稿 Wizard，Z8e 方案）：
// 1 登记这台电脑（或导入面板下载的配置）→ 2 连上内网和订阅 → 3 断网保护（Z8h，默认不开）。不进侧栏。
import { Box, Button, Stack, Step, StepLabel, Stepper } from '@mui/material'
import { useLockFn } from 'ahooks'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'

import { BasePage } from '@/components/base'
import { EnrollConnect } from '@/components/moonsage/enroll/enroll-connect'
import { EnrollImportDialog } from '@/components/moonsage/enroll/enroll-import'
import { EnrollRegister } from '@/components/moonsage/enroll/enroll-register'
import {
  enrollStage,
  STARTING_GRACE_MS,
} from '@/components/moonsage/enroll/enroll-view'
import { KillswitchStep } from '@/components/moonsage/killswitch/killswitch-panel'
import { IS_LINUX } from '@/components/moonsage/os'
import { SurfaceCard } from '@/components/moonsage/surface-card'
import { useEnrollView } from '@/hooks/use-enroll'
import { useIntranetStatus } from '@/hooks/use-intranet-status'
import { moonsageWizardDismiss } from '@/services/cmds'

const EnrollPage = () => {
  const { t } = useTranslation()
  const navigate = useNavigate()
  const { snapshot, now, refetch: refetchStatus } = useIntranetStatus()
  const snap = snapshot ?? {
    status: null,
    error: null,
    tray: 'down' as const,
    at: now,
  }
  const { data, refetch } = useEnrollView()
  // 注册服务以后、moonsaged 控制口答话以前不算「没在跑」（Windows 11 上约 17 秒）
  const [startingUntil, setStartingUntil] = useState(0)
  const stage = enrollStage(snap, data, now, IS_LINUX, startingUntil)
  // 用户还没点过「下一步」「上一步」时（-1）跟着现状走：登记成了（或导入成了）自动到第二步
  const [picked, setPicked] = useState(-1)
  const [importing, setImporting] = useState(false)
  const done = stage === 'done'
  const step = picked >= 0 ? picked : done ? 1 : 0
  const setStep = setPicked

  const changed = async () => {
    await refetch()
    await refetchStatus()
  }
  const starting = async (run: () => Promise<boolean>) => {
    setStartingUntil(Infinity)
    let ok = false
    try {
      ok = await run()
    } finally {
      setStartingUntil(ok ? Date.now() + STARTING_GRACE_MS : 0)
    }
    return ok
  }
  const later = useLockFn(async () => {
    await moonsageWizardDismiss()
    void navigate('/')
  })

  const steps = [
    t('moonsage.enroll.steps.register'),
    t('moonsage.enroll.steps.connect'),
    t('moonsage.enroll.steps.killswitch'),
  ]
  return (
    <BasePage
      title={t('moonsage.enroll.welcome')}
      contentStyle={{ padding: 2 }}
    >
      <SurfaceCard sx={{ p: 3, maxWidth: 960, mx: 'auto' }}>
        <Stepper activeStep={step} sx={{ mb: 3 }}>
          {steps.map((label) => (
            <Step key={label}>
              <StepLabel>{label}</StepLabel>
            </Step>
          ))}
        </Stepper>

        <Box sx={{ minHeight: 300 }}>
          {step === 0 && (
            <EnrollRegister
              stage={stage}
              data={data}
              errorMessage={snap.error?.message ?? data?.error?.message ?? ''}
              now={now}
              onChanged={changed}
              onImport={() => setImporting(true)}
              onStarting={starting}
            />
          )}
          {step === 1 && <EnrollConnect snapshot={snap} />}
          {step === 2 && <KillswitchStep title={steps[2]} />}
        </Box>

        <Stack
          direction="row"
          spacing={1}
          sx={{ mt: 3, justifyContent: 'flex-end' }}
        >
          {step === 0 ? (
            <Button variant="outlined" onClick={() => void later()}>
              {t('moonsage.enroll.later')}
            </Button>
          ) : (
            <Button variant="outlined" onClick={() => setStep(step - 1)}>
              {t('moonsage.enroll.back')}
            </Button>
          )}
          {step < 2 ? (
            <Button
              variant="contained"
              disabled={step === 0 && !done}
              onClick={() => setStep(step + 1)}
            >
              {t('moonsage.enroll.next')}
            </Button>
          ) : (
            <Button variant="contained" onClick={() => void navigate('/')}>
              {t('moonsage.enroll.finish')}
            </Button>
          )}
        </Stack>
      </SurfaceCard>
      <EnrollImportDialog
        open={importing}
        onClose={() => setImporting(false)}
        onDone={changed}
        onStarting={starting}
      />
    </BasePage>
  )
}

export default EnrollPage
