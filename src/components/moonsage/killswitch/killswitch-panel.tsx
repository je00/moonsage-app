// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。断网保护（Z8h，Z8h 方案；设计 6.4、「电脑界面」，Z7 设计稿 Home、Settings、Wizard）：
// 开关那一行（首页「网络设置」卡的页签、设置页「系统设置」都用，⚙ 开对话框）、首页页签、向导第三步、几处共用的小块。
import { Box, Chip, Stack, Typography } from '@mui/material'
import { useRef } from 'react'
import { useTranslation } from 'react-i18next'

import type { DialogRef } from '@/components/base'
import { SwitchRow } from '@/components/shared/proxy-control-switches'
import { useKillswitch } from '@/hooks/use-killswitch'

import {
  KsPause,
  KsProblems,
  KsServiceConfirm,
  KsTitle,
} from './killswitch-parts'
import { KillswitchViewer } from './killswitch-viewer'

/** 开关那一行，⚙ 开断网保护对话框。设置页那一行带「MoonSage 加的」。 */
const KillswitchSwitch = ({
  ks,
  added,
}: {
  ks: ReturnType<typeof useKillswitch>
  added?: boolean
}) => {
  const { t } = useTranslation()
  const ref = useRef<DialogRef>(null)
  const { view, setOn } = ks
  return (
    <Box data-testid="ks-switch">
      <SwitchRow
        label={t('moonsage.killswitch.name')}
        active={view.checked}
        disabled={!view.canToggle || ks.busy}
        infoTitle={t('moonsage.killswitch.settings')}
        onInfoClick={() => ref.current?.open()}
        onToggle={async (v) =>
          v ? ks.turnOn() : ((await setOn(false)) ?? false)
        }
        highlight={view.tone === 'ok'}
        extraIcons={
          added && (
            <Chip
              size="small"
              variant="outlined"
              label={t('moonsage.killswitch.added')}
              sx={{ ml: 1 }}
            />
          )
        }
      />
      {added && (
        <KsProblems
          problems={view.problems.filter((p) => p.key === 'noProxy')}
          dense
        />
      )}
      <KsServiceConfirm ks={ks} />
      <KillswitchViewer ref={ref} />
    </Box>
  )
}

/** 设置页「系统设置」里的那一行：外框同 ProxyControlSwitches（宽占满、右边留 2），开关和上面两行对齐。 */
export const KillswitchSettingRow = () => {
  const ks = useKillswitch()
  return (
    <Box sx={{ width: '100%', pr: 2 }}>
      <KillswitchSwitch ks={ks} added />
    </Box>
  )
}

/** 首页「网络设置」卡第三个页签：开关、内核和规则一行、要提醒的事、临时直连。 */
export const KillswitchTab = () => {
  const { t } = useTranslation()
  const ks = useKillswitch()
  const { view } = ks
  const brief = view.rows
    .filter((r) => r.key === 'core' || r.key === 'rules')
    .map((r) => r.label + t('moonsage.punct.label') + r.value)
    .join(' · ')
  return (
    <Box sx={{ width: '100%', pr: 1 }} data-testid="ks-tab">
      <KillswitchSwitch ks={ks} />
      <Stack spacing={1} sx={{ px: 1, pb: 0.5 }}>
        {brief && (
          <Typography variant="caption" color="text.secondary">
            {brief}
          </Typography>
        )}
        <KsProblems problems={view.problems} dense />
        <KsPause ks={ks} />
      </Stack>
    </Box>
  )
}

/** 首次运行向导第三步：说清楚开了会怎样、怎么临时直连，给开关；默认不开（方案 D6）。 */
export const KillswitchStep = ({ title }: { title: string }) => {
  const { t } = useTranslation()
  const ks = useKillswitch()
  const { view } = ks
  return (
    <Stack spacing={1.5}>
      <Typography variant="h6">{title}</Typography>
      <Typography variant="body2">
        {t('moonsage.killswitch.wizard.lead')}
      </Typography>
      <Typography variant="body2">
        {t('moonsage.killswitch.wizard.pause')}
      </Typography>
      <Typography variant="body2">
        {t('moonsage.killswitch.wizard.auth')}
      </Typography>
      <Typography variant="body2">
        {t('moonsage.killswitch.needService')}
      </Typography>
      <Typography variant="body2" color="text.secondary">
        {t('moonsage.killswitch.wizard.later')}
      </Typography>
      <Box
        sx={{
          border: 1,
          borderColor: 'divider',
          borderRadius: 2,
          p: 1.5,
        }}
      >
        <Stack spacing={1}>
          <KsTitle view={view} />
          <KillswitchSwitch ks={ks} />
          <KsProblems problems={view.problems} dense />
          <KsPause ks={ks} help />
        </Stack>
      </Box>
    </Stack>
  )
}
