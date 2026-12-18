// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。默认窗口高度下侧栏全部页签免滚动放得下：三端、有无自绘标题栏、三种图标模式、折叠侧栏。
import fs from 'node:fs'
import path from 'node:path'

import * as sass from 'sass'
import { describe, expect, it } from 'vitest'

import { navigationItems } from '@/pages/_navigation-meta'

const root = path.resolve(__dirname, '../..')

const DEFAULT_HEIGHT = Number(
  /const DEFAULT_HEIGHT: f64 = ([\d.]+);/.exec(
    fs.readFileSync(
      path.join(root, 'src-tauri/src/utils/resolve/window.rs'),
      'utf8',
    ),
  )?.[1],
)

// 不在 layout.scss 里的高度：MUI 列表文字盒（上下 margin 4px + 行高 24px）、单色 SvgIcon（1.5rem），
// 底部流量区（曲线 60px + 间距 6px + 三行 84px，见 layout-traffic.tsx）。
const TEXT_BOX = 32
const MONO_ICON = 24
const TRAFFIC = 150

const css = sass
  .compile(path.join(root, 'src/assets/styles/layout.scss'))
  .css.replace(/\/\*[\s\S]*?\*\//g, '')

const rules = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map(
  ([, selector, body]) => ({
    selectors: selector.split(',').map((s) => s.trim().replace(/\s+/g, ' ')),
    body,
  }),
)

const COLLAPSED_ROOT = '.layout.layout--nav-collapsed'

// 选择器上某属性最后一次声明的值，var() 从折叠态根上取
const decl = (selector: string, prop: string): string => {
  let value: string | undefined
  for (const rule of rules) {
    if (!rule.selectors.includes(selector)) continue
    for (const m of rule.body.matchAll(/([\w-]+)\s*:\s*([^;]+)/g)) {
      if (m[1] === prop) value = m[2].replace('!important', '').trim()
    }
  }
  if (value === undefined) throw new Error(`${selector} 没有 ${prop}`)
  return value.replace(/var\((--[\w-]+)\)/g, (_, name) =>
    decl(COLLAPSED_ROOT, name),
  )
}

const px = (value: string) => {
  if (!/^-?[\d.]+px$/.test(value)) throw new Error(`不是 px：${value}`)
  return parseFloat(value)
}

// 简写里的上下两边：`8px 0 4px`、`4px auto`、`0 0 8px`
const topBottom = (value: string) => {
  const parts = value.split(/\s+/)
  const num = (s: string) => (s === '0' ? 0 : px(s))
  return [num(parts[0]), num(parts[2] ?? parts[0])] as const
}

const LEFT = '.layout .layout-content__left'
const MENU = `${LEFT} .the-menu`
const COLLAPSED_LEFT = `${COLLAPSED_ROOT} .layout-content__left`
const COLORFUL_SVG =
  '.layout:not(.layout--nav-collapsed) .layout-content__left .the-menu .MuiListItemIcon-root > svg:not(.MuiSvgIcon-root)'

const tabs = Object.keys(navigationItems).length
const menuPadding =
  px(decl(MENU, 'padding-top')) + px(decl(MENU, 'padding-bottom'))

const platforms = ['macos', 'windows', 'linux'] as const
type Platform = (typeof platforms)[number]

// 侧栏里除 .the-menu 以外的固定高度（不含 Logo 和流量区）
const leftChrome = (platform: Platform, customTitlebar: boolean) => {
  const titlebar = customTitlebar
    ? px(decl(`.${platform}.layout .the_titlebar`, 'height'))
    : 0
  const paddingTop =
    platform === 'macos'
      ? px(decl('.macos.layout .layout-content__left', 'padding-top'))
      : 0
  return titlebar + paddingTop + topBottom(decl(LEFT, 'padding'))[1]
}

const expandedLogo = (platform: Platform) => {
  if (platform === 'macos')
    return px(decl(`${LEFT} .the-logo`, 'flex').split(' ')[2])
  const logo = `.${platform}.layout .layout-content__left .the-logo`
  return px(decl(logo, 'flex').split(' ')[2]) + px(decl(logo, 'margin-top'))
}

const collapsedLogo = () => {
  const logo = `${COLLAPSED_LEFT} .the-logo`
  const [top, bottom] = topBottom(decl(logo, 'margin'))
  return px(decl(logo, 'height')) + top + bottom
}

const expandedItem = (content: number) => {
  const item = `${MENU} .MuiListItem-root`
  const button = `${MENU} .MuiListItemButton-root`
  return (
    px(decl(item, 'padding-top')) +
    px(decl(item, 'padding-bottom')) +
    px(decl(button, 'padding-top')) +
    px(decl(button, 'padding-bottom')) +
    content
  )
}

const collapsedItem = () => {
  const button = `${COLLAPSED_LEFT} .the-menu .MuiListItemButton-root`
  const [top, bottom] = topBottom(decl(button, 'margin'))
  return px(decl(button, 'height')) + top + bottom
}

const iconModes = {
  monochrome: Math.max(TEXT_BOX, MONO_ICON),
  colorful: Math.max(TEXT_BOX, px(decl(COLORFUL_SVG, 'height'))),
  disable: TEXT_BOX,
}

const cases = platforms.flatMap((platform) =>
  [false, true].map((customTitlebar) => ({ platform, customTitlebar })),
)

describe('侧栏高度预算', () => {
  it('读到了页签数和默认窗口高度', () => {
    expect(tabs).toBeGreaterThanOrEqual(9)
    expect(DEFAULT_HEIGHT).toBeGreaterThan(0)
  })

  it.each(cases)(
    '展开态 $platform 自绘标题栏=$customTitlebar：三种图标模式都放得下',
    ({ platform, customTitlebar }) => {
      const available =
        DEFAULT_HEIGHT -
        leftChrome(platform, customTitlebar) -
        expandedLogo(platform) -
        TRAFFIC
      for (const [mode, content] of Object.entries(iconModes)) {
        expect(
          tabs * expandedItem(content) + menuPadding,
          `${mode} 图标`,
        ).toBeLessThanOrEqual(available)
      }
    },
  )

  it.each(cases)(
    '折叠态 $platform 自绘标题栏=$customTitlebar：放得下',
    ({ platform, customTitlebar }) => {
      const available =
        DEFAULT_HEIGHT - leftChrome(platform, customTitlebar) - collapsedLogo()
      expect(tabs * collapsedItem() + menuPadding).toBeLessThanOrEqual(
        available,
      )
    },
  )

  it('彩色图标在 36px 图标槽里水平居中', () => {
    const width = px(decl(COLORFUL_SVG, 'width'))
    expect(px(decl(COLORFUL_SVG, 'margin-left')) * 2 + width).toBe(36)
  })

  it('.the-menu 留着 overflow-y: auto，窗口拉矮时还能滚', () => {
    expect(decl(MENU, 'overflow-y')).toBe('auto')
  })
})
