// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。向导里「已有面板下载的节点配置？导入文件」（Z8e 方案第一节 9）：就是 Z8a 的 moonsage import。
// 选 *-main.conf，贴订阅链接；链接交给 Rust 写进 0600 临时文件，不进命令行（主线 11-17 决定 2）。
import { Button, Stack, TextField, Typography } from '@mui/material'
import { open } from '@tauri-apps/plugin-dialog'
import { useLockFn } from 'ahooks'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import { BaseDialog } from '@/components/base'
import { IS_WINDOWS } from '@/components/moonsage/os'
import { moonsageImport, moonsageProfileImport } from '@/services/cmds'
import { showNotice } from '@/services/notice-service'

import type { Starting } from './enroll-view'

interface Props {
  open: boolean
  onClose: () => void
  onDone: () => unknown
  onStarting: Starting
}

export const ProfileFileImportButton = ({
  enrollment,
  onChanged,
}: {
  enrollment: boolean
  onChanged: () => unknown
}) => {
  const { t } = useTranslation()
  const choose = useLockFn(async () => {
    try {
      const selected = await open({
        multiple: false,
        directory: false,
        filters: [{ name: 'MoonSage', extensions: ['json'] }],
      })
      if (
        typeof selected === 'string' &&
        (await moonsageProfileImport(selected, enrollment))
      ) {
        showNotice.success(t('moonsage.enroll.profileImported'))
        await onChanged()
      }
    } catch (err) {
      showNotice.error(err)
    }
  })
  return (
    <Button size="small" variant="outlined" onClick={() => void choose()}>
      {t('moonsage.enroll.pickProfile')}
    </Button>
  )
}

export const EnrollImportDialog = ({
  open: shown,
  onClose,
  onDone,
  onStarting,
}: Props) => {
  const { t } = useTranslation()
  const [file, setFile] = useState('')
  const [link, setLink] = useState('')
  const [busy, setBusy] = useState(false)

  const choose = async () => {
    const picked = await open({
      multiple: false,
      directory: false,
      filters: [{ name: 'AWG', extensions: ['conf'] }],
    })
    if (typeof picked === 'string') setFile(picked)
  }

  const go = useLockFn(async () => {
    setBusy(true)
    try {
      const done = await onStarting(() => moonsageImport(file, link.trim()))
      if (done) {
        setLink('')
        onClose()
      }
    } catch (err) {
      showNotice.error(err)
    } finally {
      setBusy(false)
      await onDone()
    }
  })

  return (
    <BaseDialog
      open={shown}
      title={t('moonsage.enroll.import.title')}
      okBtn={
        busy ? t('moonsage.enroll.import.busy') : t('moonsage.enroll.import.go')
      }
      cancelBtn={t('shared.actions.cancel')}
      loading={busy}
      contentSx={{ width: { xs: 320, sm: 480 } }}
      disableOk={
        !file.endsWith('-main.conf') || !link.trim().startsWith('https://')
      }
      onOk={() => void go()}
      onCancel={onClose}
      onClose={onClose}
    >
      <Stack spacing={2}>
        <Typography variant="body2" color="text.secondary">
          {t(
            IS_WINDOWS
              ? 'moonsage.enroll.import.helpWin'
              : 'moonsage.enroll.import.help',
          )}
        </Typography>
        <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
          <Button variant="outlined" onClick={() => void choose()}>
            {t('moonsage.enroll.import.file')}
          </Button>
          <Typography variant="body2" sx={{ wordBreak: 'break-all' }}>
            {file
              ? t('moonsage.enroll.import.chosen', {
                  file: file.split('/').pop(),
                })
              : ''}
          </Typography>
        </Stack>
        <TextField
          size="small"
          type="password"
          autoComplete="off"
          label={t('moonsage.enroll.import.link')}
          helperText={t('moonsage.enroll.import.linkHelp')}
          value={link}
          onChange={(ev) => setLink(ev.target.value)}
        />
      </Stack>
    </BaseDialog>
  )
}
