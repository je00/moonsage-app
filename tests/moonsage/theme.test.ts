// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。主题表面色、设备语义色两套都齐，侧边栏图标和字标的结构。
import fs from 'node:fs'
import path from 'node:path'

import { describe, expect, it } from 'vitest'

import {
  defaultDarkTheme,
  defaultTheme,
  surfaceTheme,
  surfaceVars,
} from '@/pages/_theme'

const HEX = /^#[0-9A-F]{6}$/

describe('主题令牌', () => {
  it('浅色、深色各有全部表面色和设备色，都是六位十六进制', () => {
    for (const mode of ['light', 'dark'] as const) {
      const tokens = surfaceTheme[mode]
      expect(Object.keys(tokens).sort()).toEqual(
        Object.keys(surfaceVars).sort(),
      )
      for (const value of Object.values(tokens)) expect(value).toMatch(HEX)
    }
  })

  it('CSS 变量名不重复，都以 -- 开头', () => {
    const names = Object.values(surfaceVars)
    expect(new Set(names).size).toBe(names.length)
    for (const name of names) expect(name).toMatch(/^--[a-z-]+$/)
  })

  it('深色卡片比画布亮，条目在两者之间', () => {
    const lum = (hex: string) => parseInt(hex.slice(1), 16)
    const { canvas, item, card } = surfaceTheme.dark
    expect(lum(canvas)).toBeLessThan(lum(item))
    expect(lum(item)).toBeLessThan(lum(card))
  })

  it('默认辅色是柔和紫，和 VLESS 设备色一致', () => {
    expect(defaultTheme.secondary_color).toBe(surfaceTheme.light.vless)
    expect(defaultDarkTheme.secondary_color).toBe(surfaceTheme.dark.vless)
    expect(defaultTheme.secondary_color).not.toBe(defaultTheme.primary_color)
  })
})

const image = (name: string) =>
  fs.readFileSync(
    path.resolve(import.meta.dirname, '../../src/assets/image', name),
    'utf8',
  )

describe('侧边栏图标和字标', () => {
  it('字标是纯矢量，不靠系统字体', () => {
    const logo = image('logo.svg')
    expect(logo).not.toMatch(/<text|font-family/)
    expect(logo).toMatch(/<path d="M/)
    // 颜色由 layout-sidebar 给根节点的 fill 定
    expect(logo).not.toMatch(/fill="#/)
  })

  it('浅色、深色图标透明底、单色、颜色不同', () => {
    const light = image('icon_light.svg')
    const dark = image('icon_dark.svg')
    expect(light).not.toBe(dark)
    for (const svg of [light, dark]) {
      expect(svg).not.toMatch(/<rect|<text/)
      const colors = new Set(svg.match(/#[0-9a-fA-F]{6}/g))
      expect(colors.size).toBe(1)
    }
    expect(light).toMatch(/fill="#000000"/)
    expect(dark).toMatch(/fill="#ffffff"/)
  })
})
