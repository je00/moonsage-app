// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「诊断」：弹管理员认证跑 sudo moonsage doctor，结果用勾和叉列出来，能复制报告（设计「电脑界面」）。
// 主线 11-17 定 doctor 不进控制口，走管理员认证。
import {
  CancelRounded,
  CheckCircleRounded,
  InfoOutlined,
  PlayArrowRounded,
  TroubleshootRounded,
  WarningAmberRounded,
} from '@mui/icons-material'
import { Box, Button, Stack, Typography } from '@mui/material'
import { useLockFn } from 'ahooks'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import { EnhancedCard } from '@/components/home/enhanced-card'
import { IS_WINDOWS } from '@/components/moonsage/os'
import type { Report } from '@/services/bindings'
import { moonsageDoctor } from '@/services/cmds'
import { showNotice } from '@/services/notice-service'

const MARK_ICON = {
  ok: <CheckCircleRounded fontSize="small" color="success" />,
  bad: <CancelRounded fontSize="small" color="error" />,
  warn: <WarningAmberRounded fontSize="small" color="warning" />,
  info: <InfoOutlined fontSize="small" color="disabled" />,
  plain: <Box sx={{ width: 20 }} />,
} as const

export function IntranetDoctor() {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const [report, setReport] = useState<Report | null>(null)
  const [running, setRunning] = useState(false)

  const run = useLockFn(async () => {
    setRunning(true)
    try {
      const r = await moonsageDoctor()
      if (r) setReport(r)
    } catch (e) {
      showNotice.error(e)
    } finally {
      setRunning(false)
    }
  })

  const copy = useLockFn(async () => {
    if (!report) return
    await navigator.clipboard.writeText(report.raw)
    showNotice.success('moonsage.intranet.doctor.copied')
  })

  const items = report?.sections.flatMap((s) => s.items) ?? []
  const checked = items.filter((i) => i.mark !== 'info' && i.mark !== 'plain')
  const summary = report
    ? report.bad === 0 && report.warn === 0
      ? tt('moonsage.intranet.doctor.allOk', { n: checked.length })
      : tt('moonsage.intranet.doctor.summary', {
          bad: report.bad,
          warn: report.warn,
        })
    : tt(
        IS_WINDOWS
          ? 'moonsage.intranet.doctor.hintWin'
          : 'moonsage.intranet.doctor.hint',
      )

  return (
    <EnhancedCard
      title={t('moonsage.intranet.doctor.title')}
      icon={<TroubleshootRounded />}
      iconColor={
        report && (report.bad > 0 || report.warn > 0) ? 'warning' : 'primary'
      }
      action={
        <Stack direction="row" spacing={1}>
          {report && (
            <Button size="small" onClick={() => void copy()}>
              {t('moonsage.intranet.doctor.copy')}
            </Button>
          )}
          <Button
            size="small"
            variant="contained"
            loading={running}
            loadingPosition="start"
            startIcon={<PlayArrowRounded fontSize="small" />}
            onClick={() => void run()}
          >
            {running
              ? t('moonsage.intranet.doctor.running')
              : t('moonsage.intranet.doctor.run')}
          </Button>
        </Stack>
      }
    >
      <Typography variant="body2" color="text.secondary">
        {summary}
      </Typography>
      {report?.sections.map((s) => (
        <Box key={s.title} sx={{ mt: 1.5 }}>
          <Typography variant="body2" sx={{ fontWeight: 600 }}>
            {s.title}
          </Typography>
          {s.items.map((i) => (
            <Stack
              key={`${i.mark}:${i.text}`}
              direction="row"
              spacing={1}
              sx={{ alignItems: 'flex-start', py: 0.25 }}
            >
              {MARK_ICON[i.mark]}
              <Typography variant="body2" sx={{ wordBreak: 'break-all' }}>
                {i.text}
              </Typography>
            </Stack>
          ))}
        </Box>
      ))}
    </EnhancedCard>
  )
}
