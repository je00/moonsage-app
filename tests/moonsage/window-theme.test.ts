// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
import fs from 'node:fs'
import path from 'node:path'

import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, expect, it, vi } from 'vitest'

import { useCustomTheme } from '@/pages/_layout/hooks/use-custom-theme'
import { defaultDarkTheme, defaultTheme, surfaceTheme } from '@/pages/_theme'
import { ThemeModeProvider } from '@/services/states'

const rust = (file: string) =>
  fs.readFileSync(
    path.join(import.meta.dirname, '../../src-tauri/src', file),
    'utf8',
  )

it('keeps the native palette in sync with the adjacent surfaces', () => {
  const source = rust('moonsage/window_theme.rs')
  for (const mode of ['light', 'dark'] as const) {
    const { card, border } = surfaceTheme[mode]
    const { primary_text } = mode === 'light' ? defaultTheme : defaultDarkTheme
    for (const [key, value] of Object.entries({
      card,
      border,
      text: primary_text,
    })) {
      expect(source).toContain(
        `${mode.toUpperCase()}_${key.toUpperCase()}: u32 = 0x${value.slice(1)}`,
      )
    }
  }
})

it('keeps upstream startup colors out of the window and initial script', () => {
  for (const file of ['window.rs', 'window_script.rs']) {
    expect(rust(`utils/resolve/${file}`)).not.toMatch(
      /#(?:2e303d|f5f5f5)|Color\(\s*(?:46,\s*48,\s*61|245,\s*245,\s*245)/i,
    )
  }
})

it('only handles native ThemeChanged events on Windows', () => {
  expect(rust('lib.rs')).toMatch(
    /#\[cfg\(target_os = "windows"\)\]\s*tauri::WindowEvent::ThemeChanged/,
  )
})

const appWindow = {
  setTheme: vi.fn().mockResolvedValue(undefined),
  theme: vi.fn().mockResolvedValue('light'),
  onThemeChanged: vi.fn().mockResolvedValue(vi.fn()),
}
let themeMode: string | undefined
vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => appWindow,
}))
vi.mock('@/hooks/use-verge', () => ({
  useVerge: () => ({ verge: { theme_mode: themeMode } }),
}))

afterEach(() => {
  vi.unstubAllGlobals()
  vi.clearAllMocks()
})

function mount(userAgent: string) {
  const media = Object.assign(new EventTarget(), { matches: false })
  const remove = vi.spyOn(media, 'removeEventListener')
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.stubGlobal('navigator', { userAgent })
  vi.stubGlobal('window', {
    HTMLIFrameElement: class {},
    matchMedia: (q: string) => {
      expect(q).toBe('(prefers-color-scheme: dark)')
      return media
    },
  })
  vi.stubGlobal(
    'document',
    Object.assign(new EventTarget(), {
      createElement: () => ({
        nodeType: 1,
        tagName: 'DIV',
        ownerDocument: document,
        addEventListener: vi.fn(),
      }),
      querySelector: () => null,
      head: { appendChild: vi.fn() },
    }),
  )
  const root = createRoot(document.createElement('div'))
  let mode: string
  function View() {
    mode = useCustomTheme().theme.palette.mode
    return null
  }
  const render = async (next?: string) => {
    themeMode = next
    await act(() =>
      root.render(
        createElement(
          ThemeModeProvider,
          { initialState: 'dark' },
          createElement(View),
        ),
      ),
    )
  }
  return {
    media,
    remove,
    mode: () => mode,
    render,
    unmount: () => act(() => root.unmount()),
  }
}

it('sends one native theme per choice and follows WebKit on macOS', async () => {
  const view = mount('Macintosh')
  await view.render()
  for (const mode of ['light', 'dark', 'system']) await view.render(mode)
  expect(view.mode()).toBe('light')
  expect(appWindow.onThemeChanged).not.toHaveBeenCalled()
  view.media.matches = true
  await act(() => {
    view.media.dispatchEvent(new Event('change'))
  })
  expect(view.mode()).toBe('dark')
  expect(appWindow.setTheme.mock.calls).toEqual([['light'], ['dark'], [null]])
  await view.unmount()
  expect(view.remove).toHaveBeenCalledWith('change', expect.any(Function))
})

it('keeps the Tauri system listener on other platforms', async () => {
  const view = mount('Windows')
  await view.render('system')
  expect(appWindow.onThemeChanged).toHaveBeenCalledOnce()
  await view.unmount()
})
