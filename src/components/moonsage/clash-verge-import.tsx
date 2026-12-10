// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。从 Clash Verge 导入（Z8g，Z8g 方案第一节 10、决定 6）：向导第二步、设置块都用这一张卡。
// 只读 Clash Verge 的目录；关它的开机自启是卡上一个默认勾着的选项，明说会关、设置里能恢复。
import {
  Alert,
  Button,
  Checkbox,
  FormControlLabel,
  Stack,
  Typography,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import { IS_LINUX } from '@/components/moonsage/os'
import { useClashVergeOffer } from '@/hooks/use-clash-verge-offer'
import { moonsageClashVergeImport } from '@/services/cmds'
import { showNotice } from '@/services/notice-service'

/** 导入卡。没找到 Clash Verge 时什么都不画。 */
export const ClashVergeImport = ({ onDone }: { onDone?: () => unknown }) => {
  const { t } = useTranslation()
  const { offer, refetch } = useClashVergeOffer()
  const [autostartOff, setAutostartOff] = useState(true)
  const [lines, setLines] = useState<string[] | null>(null)
  const run = useLockFn(async () => {
    try {
      const r = await moonsageClashVergeImport(
        autostartOff && !!offer?.autostart_on,
      )
      setLines(r.lines)
    } catch (err) {
      showNotice.error(err)
    }
    await refetch()
    await onDone?.()
  })
  if (!offer?.found) return null
  return (
    <Stack spacing={1} sx={{ alignItems: 'flex-start' }}>
      <Typography variant="subtitle1">{t('moonsage.migrate.title')}</Typography>
      <Typography variant="body2" color="text.secondary">
        {t(IS_LINUX ? 'moonsage.migrate.helpLinux' : 'moonsage.migrate.help')}
      </Typography>
      {offer.running && (
        <Alert severity="warning">{t('moonsage.migrate.running')}</Alert>
      )}
      {offer.autostart_on && (
        <FormControlLabel
          control={
            <Checkbox
              size="small"
              checked={autostartOff}
              onChange={(_, v) => setAutostartOff(v)}
            />
          }
          label={
            <Typography variant="body2">
              {t('moonsage.migrate.autostart')}
            </Typography>
          }
        />
      )}
      {/* 它开着时导不进设置（写设置要重载内核，内核正等它退出）：先退出它 */}
      <Button
        size="small"
        variant="outlined"
        disabled={offer.running}
        onClick={() => void run()}
      >
        {offer.imported_before
          ? t('moonsage.migrate.again')
          : t('moonsage.migrate.import')}
      </Button>
      {lines && (
        <Alert severity="success" sx={{ whiteSpace: 'pre-line' }}>
          {[t('moonsage.migrate.done'), ...lines].join('\n')}
        </Alert>
      )}
    </Stack>
  )
}
