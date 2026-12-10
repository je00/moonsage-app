// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。向导第二步「连上内网和订阅」：节点、内网地址，本节点的订阅自动加上了没有（Z8d 的自动配置），
// 开虚拟网卡要的系统服务装了没有，没装给一个装的按钮（上游现成的装服务；服务 ID 改名在 Z8g）。
import { CheckCircleRounded, HourglassEmptyRounded } from '@mui/icons-material'
import { Button, Stack, Typography } from '@mui/material'
import { useLockFn } from 'ahooks'
import { useTranslation } from 'react-i18next'

import type { IntranetSnapshot } from '@/components/intranet/intranet-view'
import { ClashVergeImport } from '@/components/moonsage/clash-verge-import'
import { useMoonsageConfig } from '@/hooks/use-moonsage-config'
import { useServiceInstaller } from '@/hooks/use-service-installer'

const Line = ({ ok, children }: { ok: boolean; children: React.ReactNode }) => (
  <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
    {ok ? (
      <CheckCircleRounded fontSize="small" color="success" />
    ) : (
      <HourglassEmptyRounded fontSize="small" color="disabled" />
    )}
    <Typography variant="body2">{children}</Typography>
  </Stack>
)

export const EnrollConnect = ({ snapshot }: { snapshot: IntranetSnapshot }) => {
  const { t } = useTranslation()
  const { view, refetch } = useMoonsageConfig()
  const { installServiceAndRestartCore } = useServiceInstaller()
  const install = useLockFn(async () => {
    await installServiceAndRestartCore()
    await refetch()
  })
  const s = snapshot.status
  const node = view?.node || s?.node || '—'
  return (
    <Stack spacing={1.5}>
      <Typography variant="h6">{t('moonsage.enroll.done.title')}</Typography>
      <Line ok={!!s && !s.enroll}>
        {t('moonsage.enroll.done.detail', { node, address: s?.address || '—' })}
      </Line>
      {view?.has_facts && (
        <Line ok={!view.has_subscription || !!view.subscription_uid}>
          {view.has_subscription
            ? view.subscription_uid
              ? t('moonsage.enroll.done.sub', { node })
              : t('moonsage.enroll.done.subPending')
            : t('moonsage.enroll.done.intranetOnly')}
        </Line>
      )}
      {view?.has_subscription && (
        <Stack direction="row" spacing={2} sx={{ alignItems: 'center' }}>
          <Line ok={!!view?.tun_capable}>
            {view?.tun_capable
              ? t('moonsage.enroll.done.tunReady')
              : t('moonsage.enroll.done.tunService')}
          </Line>
          {view && !view.tun_capable && (
            <Button
              size="small"
              variant="outlined"
              onClick={() => void install()}
            >
              {t('moonsage.enroll.done.tunInstall')}
            </Button>
          )}
        </Stack>
      )}
      {/* Z8g：本机有 Clash Verge 的订阅和设置，问要不要导进来 */}
      <ClashVergeImport />
    </Stack>
  )
}
