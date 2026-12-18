// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。启动提示不能自行提权，也不能盖过必须更新的对话框。
import { expect, it, vi } from 'vitest'

import { ServiceUpdateNotice } from './service-update-notice'

const state = vi.hoisted(() => ({
  update: null as string | null,
  usable: true,
  phase: 'ready' as string | { done: string },
  install: vi.fn(),
}))

vi.mock('@/services/states', () => ({
  useServiceUpdate: () => state.phase,
  useSetServiceUpdate: () => (phase: typeof state.phase) => {
    state.phase = phase
  },
}))
vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}))
vi.mock('react-router', () => ({ useLocation: () => ({ pathname: '/' }) }))
vi.mock('@mui/material', () => ({
  Alert: 'div',
  Button: 'button',
  Snackbar: 'aside',
}))
vi.mock('ahooks', () => ({ useLockFn: (fn: unknown) => fn }))
vi.mock('@/hooks/use-intranet-status', () => ({
  useIntranetStatus: () => ({
    snapshot: { service_update: state.update },
  }),
}))
vi.mock('@/hooks/use-service-installer', () => ({
  useServiceInstaller: () => ({ installServiceAndRestartCore: state.install }),
}))
vi.mock('@/store/app-store-context', () => ({
  useRunState: () => ({
    serviceUsable: state.usable,
    serviceNeedsAttention: !state.usable,
    mode: 'Service',
  }),
}))

it('offers updates only for usable services and waits for the user', async () => {
  expect(ServiceUpdateNotice({})).toBeNull()
  state.update = '3'
  state.usable = false
  expect(ServiceUpdateNotice({})).toBeNull()
  state.usable = true
  const notice = ServiceUpdateNotice({})
  expect(notice?.type).toBe('aside')
  expect(notice?.props.children.props.children).toBe(
    'moonsage.serviceUpdate.available',
  )
  notice?.props.children.props.action.props.children[0].props.onClick()
  expect(ServiceUpdateNotice({})).toBeNull()
  const row = ServiceUpdateNotice({ inline: true })
  expect(state.install).not.toHaveBeenCalled()
  row?.props.action.props.children[1].props.onClick()
  expect(state.install).toHaveBeenCalledOnce()
  expect(ServiceUpdateNotice({ inline: true })).toBeNull()
  await vi.waitFor(() => expect(state.phase).toEqual({ done: '3' }))
  expect(ServiceUpdateNotice({ inline: true })).toBeNull()
  expect(ServiceUpdateNotice({})).toBeNull()
})

it('shows a new mismatch even if the next poll missed the restart', () => {
  state.phase = { done: '3' }
  state.update = '7'
  expect(ServiceUpdateNotice({})).not.toBeNull()
  expect(ServiceUpdateNotice({ inline: true })).not.toBeNull()
})

it('keeps the settings action available if authorization fails', async () => {
  state.phase = 'ready'
  state.update = '3'
  state.install.mockRejectedValueOnce(new Error('cancelled'))
  const row = ServiceUpdateNotice({ inline: true })
  row?.props.action.props.children[1].props.onClick()
  await vi.waitFor(() => expect(state.phase).toBe('ready'))
  expect(ServiceUpdateNotice({ inline: true })).not.toBeNull()
})
