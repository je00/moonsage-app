// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。手动查到的更新要进更新框；「自动检查更新」关着时不自己去查。
import { act, createElement } from 'react'
import { beforeEach, expect, it, vi } from 'vitest'

import { removeCacheData } from '@/services/query-client'
import { checkUpdateSafe, type Update } from '@/services/update'

import { useUpdate } from './use-update'

const verge = vi.hoisted(() => ({ auto_check_update: false }))
// 组件只返回 null，不建真的 DOM 节点，react-dom 和 swr 要的只有这几样
const { container } = vi.hoisted(() => {
  const events = { addEventListener() {}, removeEventListener() {} }
  const document = { ...events, nodeType: 9, defaultView: {} }
  const window = { ...events, document, HTMLIFrameElement: class {} }
  document.defaultView = window
  const localStorage = { getItem: () => null, setItem() {} }
  Object.assign(globalThis, {
    window,
    document,
    localStorage,
    IS_REACT_ACT_ENVIRONMENT: true,
  })
  return {
    container: () =>
      ({
        ...events,
        nodeType: 1,
        nodeName: 'DIV',
        tagName: 'DIV',
        ownerDocument: document,
      }) as unknown as Element,
  }
})

vi.mock('./use-verge', () => ({ useVerge: () => ({ verge }) }))
vi.mock('@/services/update', () => ({ checkUpdateSafe: vi.fn() }))

const found = { version: '9.9.9', body: 'notes', available: true } as Update

type Hook = ReturnType<typeof useUpdate>

/** 照界面挂两处：更新框（读结果）和设置页（点了才查）。 */
const mount = async () => {
  const { createRoot } = await import('react-dom/client')
  const shown = vi.fn<(info: Hook['updateInfo']) => void>()
  const settings = vi.fn<(check: Hook['checkUpdate']) => void>()
  const Dialog = () => {
    shown(useUpdate().updateInfo)
    return null
  }
  const Settings = () => {
    settings(useUpdate(false).checkUpdate)
    return null
  }
  const root = createRoot(container())
  await act(async () =>
    root.render([
      createElement(Dialog, { key: 'dialog' }),
      createElement(Settings, { key: 'settings' }),
    ]),
  )
  return {
    shown: () => shown.mock.lastCall?.[0],
    check: () => act(async () => void (await settings.mock.lastCall?.[0]())),
    unmount: () => act(async () => root.unmount()),
  }
}

beforeEach(async () => {
  await removeCacheData(['checkUpdate'])
  vi.mocked(checkUpdateSafe).mockReset().mockResolvedValue(found)
})

it('关着自动检查：不自己去查，手动查到的进更新框', async () => {
  verge.auto_check_update = false
  const page = await mount()
  expect(checkUpdateSafe).not.toHaveBeenCalled()
  expect(page.shown()).toBeUndefined()

  await page.check()
  expect(checkUpdateSafe).toHaveBeenCalledTimes(1)
  expect(page.shown()).toEqual(found)
  await page.unmount()

  // 再打开设置页：上次查到的还在，也不重查
  const again = await mount()
  expect(checkUpdateSafe).toHaveBeenCalledTimes(1)
  expect(again.shown()).toEqual(found)
  await again.unmount()
})

it('开着自动检查：打开就查一次', async () => {
  verge.auto_check_update = true
  const page = await mount()
  expect(checkUpdateSafe).toHaveBeenCalledTimes(1)
  expect(page.shown()).toEqual(found)
  await page.unmount()
})
