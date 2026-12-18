// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。设置页最上面的「MoonSage」块（设计 6.5、设计稿 Settings，Z8d 方案第一节 8）：
// 自动配置开关（切换时弹确认）、在家直连、本机节点和档案、诊断；
// Z8g：MoonSage 服务的版本和升级、从 Clash Verge 导入、恢复 Clash Verge 的开机自启。
import { Button, Stack, Typography } from '@mui/material'
import { useLockFn } from 'ahooks'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'

import { BaseDialog, Switch } from '@/components/base'
import { INTRANET_PATH } from '@/components/intranet/intranet-view'
import { ClashVergeImport } from '@/components/moonsage/clash-verge-import'
import {
  ENROLL_PATH,
  needsEnroll,
} from '@/components/moonsage/enroll/enroll-view'
import {
  autoConfigNote,
  homeLabel,
  homeRow,
  switchConfirm,
} from '@/components/moonsage/moonsage-view'
import { IS_LINUX, IS_WINDOWS } from '@/components/moonsage/os'
import { ServiceUpdateNotice } from '@/components/moonsage/service-update-notice'
import { useClashVergeOffer } from '@/hooks/use-clash-verge-offer'
import { useIntranetStatus } from '@/hooks/use-intranet-status'
import { useMoonsageConfig } from '@/hooks/use-moonsage-config'
import {
  moonsageBundleView,
  moonsageClashVergeAutostartRestore,
  moonsageHomeAnswer,
  moonsageInstallBundle,
  moonsageSetAutoConfig,
} from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { useQuery } from '@/services/query-client'

import { SettingItem, SettingList } from './mods/setting-comp'

const pad = (n: number) => String(n).padStart(2, '0')
const hhmm = (ms: number) => {
  const d = new Date(ms)
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`
}

const SettingMoonsage = () => {
  const { t } = useTranslation()
  const tt = t as (k: string, o?: Record<string, unknown>) => string
  const navigate = useNavigate()
  const { view, refetch } = useMoonsageConfig()
  const { snapshot, refetch: refetchStatus } = useIntranetStatus()
  const [pending, setPending] = useState<boolean | null>(null)
  const [importing, setImporting] = useState(false)
  const { data: bundle, refetch: refetchBundle } = useQuery({
    queryKey: ['moonsageBundleView'],
    queryFn: moonsageBundleView,
    refetchInterval: 5000,
    refetchIntervalInBackground: true,
  })
  const { offer: cv, refetch: refetchCv } = useClashVergeOffer()
  const installBundle = useLockFn(async () => {
    try {
      if (await moonsageInstallBundle())
        showNotice.success('moonsage.config.bundle.installed')
    } catch (err) {
      showNotice.error(err)
    }
    await refetchBundle()
    await refetchStatus()
  })
  const restoreAutostart = useLockFn(async () => {
    try {
      if (await moonsageClashVergeAutostartRestore())
        showNotice.success('moonsage.migrate.restoreDone')
    } catch (err) {
      showNotice.error(err)
    }
    await refetchCv()
  })

  const confirm = pending === null ? null : switchConfirm(pending, tt)
  const onConfirm = useLockFn(async () => {
    const on = pending
    setPending(null)
    if (on === null) return
    try {
      await moonsageSetAutoConfig(on)
    } catch (err) {
      showNotice.error(err)
    }
    await refetch()
  })

  const home = homeRow(snapshot?.status?.home, tt)
  const answer = useLockFn(async (yes: boolean) => {
    try {
      await moonsageHomeAnswer(yes)
    } catch (err) {
      showNotice.error(err)
    }
    await refetchStatus()
  })

  return (
    <SettingList title={t('moonsage.config.title')}>
      <ServiceUpdateNotice inline />
      {needsEnroll(snapshot) && (
        // 没装服务、待登记（Z8e）：进首次运行向导
        <SettingItem
          label={t('moonsage.enroll.enterWizard')}
          secondary={t('moonsage.enroll.banner')}
          onClick={() => navigate(ENROLL_PATH)}
        />
      )}
      <SettingItem
        label={t('moonsage.config.auto')}
        secondary={autoConfigNote(view, tt, bundle?.offer === 'upgrade')}
      >
        <Switch
          edge="end"
          checked={view?.auto_config ?? true}
          disabled={!view}
          onChange={(_, checked) => setPending(checked)}
        />
      </SettingItem>

      <SettingItem
        label={t('moonsage.config.home.title')}
        secondary={
          <>
            {home.text}
            {home.ask && (
              <>
                {/* secondary 外面已是 <p>：里面用 span，免得段落套段落 */}
                <Typography
                  component="span"
                  variant="body2"
                  color="text.primary"
                  sx={{ display: 'block', mt: 0.5 }}
                >
                  {t('moonsage.config.home.ask')}
                </Typography>
                <Typography variant="caption" sx={{ display: 'block' }}>
                  {t(
                    IS_WINDOWS
                      ? 'moonsage.config.home.hintWin'
                      : 'moonsage.config.home.hint',
                  )}
                </Typography>
              </>
            )}
          </>
        }
      >
        {home.ask ? (
          <Stack
            direction="row"
            spacing={1}
            sx={{ alignItems: 'center', flexShrink: 0, ml: 2 }}
          >
            <Button
              size="small"
              variant="contained"
              onClick={() => answer(true)}
            >
              {t('moonsage.config.home.yes')}
            </Button>
            <Button
              size="small"
              variant="outlined"
              onClick={() => answer(false)}
            >
              {t('moonsage.config.home.no')}
            </Button>
          </Stack>
        ) : (
          // 状态短（「开 · z8a 家里」），整句显示不截；左边的说明自己折行
          <Typography
            variant="body2"
            color="text.secondary"
            sx={{ flexShrink: 0, ml: 2, whiteSpace: 'nowrap' }}
          >
            {homeLabel(snapshot?.status?.home, tt)}
          </Typography>
        )}
      </SettingItem>

      <SettingItem label={t('moonsage.config.node')}>
        <Typography variant="body2" color="text.secondary">
          {view?.node || '—'}
        </Typography>
      </SettingItem>

      <SettingItem label={t('moonsage.config.profile')}>
        <Typography variant="body2" color="text.secondary">
          {view?.profile_refreshed
            ? t('moonsage.config.profileAt', {
                time: hhmm(view.profile_refreshed),
              })
            : t('moonsage.config.profileNever')}
        </Typography>
      </SettingItem>

      <SettingItem
        label={t('moonsage.config.bundle.title')}
        secondary={
          bundle?.bundled
            ? t('moonsage.config.bundle.versions', {
                installed:
                  bundle.installed ?? t('moonsage.config.bundle.notInstalled'),
                bundled: bundle.bundled,
              }) +
              // Linux（92）：desktop-setup --check 说不了现状时照实写出来（macOS 那句只放按钮的提示里）；
              // 它要告诉用户的几行（读不到 desktop.json 这类，107）也写出来，不拦按钮
              (IS_LINUX && bundle.location
                ? t('moonsage.punct.clause') + bundle.location
                : '') +
              (bundle.notes?.length
                ? t('moonsage.punct.clause') +
                  bundle.notes.join(t('moonsage.punct.clause'))
                : '')
            : t('moonsage.config.bundle.noBundle')
        }
      >
        {bundle?.bundled &&
          (bundle.offer === 'upgrade' ||
            bundle.offer === 'replace' ||
            bundle.offer === 'setup') && (
            <Button
              size="small"
              variant={bundle.offer === 'replace' ? 'outlined' : 'contained'}
              disabled={!!bundle.location}
              title={bundle.location ?? undefined}
              sx={{ flexShrink: 0, ml: 2 }}
              onClick={() => void installBundle()}
            >
              {t(
                bundle.offer === 'upgrade'
                  ? 'moonsage.config.bundle.upgrade'
                  : bundle.offer === 'setup'
                    ? 'moonsage.config.bundle.setup'
                    : 'moonsage.config.bundle.replace',
              )}
            </Button>
          )}
      </SettingItem>

      {cv?.found && (
        <SettingItem
          label={t('moonsage.migrate.title')}
          onClick={() => setImporting(true)}
        />
      )}
      {cv?.autostart_kept && (
        <SettingItem
          label={t('moonsage.migrate.restore')}
          secondary={t('moonsage.migrate.restoreHelp')}
          onClick={() => void restoreAutostart()}
        />
      )}

      <SettingItem
        label={t('moonsage.config.doctor')}
        secondary={t('moonsage.config.doctorOpen')}
        onClick={() => navigate(INTRANET_PATH)}
      />

      <BaseDialog
        open={confirm !== null}
        title={confirm?.title}
        okBtn={confirm?.ok}
        cancelBtn={t('shared.actions.cancel')}
        onOk={onConfirm}
        onCancel={() => setPending(null)}
        onClose={() => setPending(null)}
      >
        <Typography variant="body2">{confirm?.body}</Typography>
      </BaseDialog>
      <BaseDialog
        open={importing}
        title={t('moonsage.migrate.title')}
        disableOk
        cancelBtn={t('moonsage.enroll.finish')}
        onCancel={() => setImporting(false)}
        onClose={() => setImporting(false)}
      >
        <ClashVergeImport onDone={refetchCv} />
      </BaseDialog>
    </SettingList>
  )
}

export default SettingMoonsage
