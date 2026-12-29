// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。「正在恢复」只在服务还没答话时出现，不盖住真正的不可用。
import { expect, it, vi } from 'vitest'

import type { RunState } from '@/services/cmds'

import { isServiceRestoring } from './use-system-state'

vi.mock('@/services/cmds', () => ({ getAppUptime: vi.fn() }))
vi.mock('@/services/query-client', () => ({ useQuery: vi.fn() }))
vi.mock('@/store/app-store-context', () => ({
  useAppReads: vi.fn(),
  useRunState: vi.fn(),
}))

const waiting = {
  service: 'unknown',
  mode: 'NotRunning',
  sidecarAllowed: false,
  opInFlight: false,
} as RunState

it('reports restoring only until the service answers', () => {
  expect(isServiceRestoring(waiting)).toBe(true)
  expect(isServiceRestoring(null)).toBe(false)
  for (const answered of [
    { service: 'ready' },
    { service: 'unavailable' },
    { sidecarAllowed: true },
  ] satisfies Partial<RunState>[])
    expect(isServiceRestoring({ ...waiting, ...answered })).toBe(false)
})
