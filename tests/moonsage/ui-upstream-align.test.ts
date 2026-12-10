// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。新增界面守住上游的用法：颜色读主题、开关和分段按钮用上游的、卡片不带外框、字重用标准档。
import fs from 'node:fs'
import path from 'node:path'

import { describe, expect, it } from 'vitest'

const root = path.resolve(import.meta.dirname, '../..')

const SCOPE = [
  'src/pages/intranet.tsx',
  'src/pages/enroll.tsx',
  'src/components/home/intranet-card.tsx',
  'src/components/intranet',
  'src/components/moonsage',
  'src/components/setting/setting-moonsage.tsx',
]

// 二维码得是白底才扫得出，深浅色都一样
const HEX_ALLOWED: Record<string, string[]> = {
  'src/components/moonsage/enroll/enroll-register.tsx': ['#fff'],
}

function files(): string[] {
  const out: string[] = []
  const walk = (rel: string) => {
    const abs = path.join(root, rel)
    if (fs.statSync(abs).isDirectory()) {
      for (const name of fs.readdirSync(abs)) walk(path.join(rel, name))
    } else if (/\.tsx?$/.test(rel)) {
      out.push(rel)
    }
  }
  SCOPE.forEach(walk)
  return out
}

const code = (rel: string) =>
  fs
    .readFileSync(path.join(root, rel), 'utf8')
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/(^|[^:])\/\/.*$/gm, '$1')

describe('新增界面对齐上游', () => {
  const all = files()

  it('扫得到文件', () => {
    expect(all.length).toBeGreaterThan(10)
  })

  it('不写死十六进制色值', () => {
    const bad = all.flatMap((f) =>
      (code(f).match(/#[0-9a-fA-F]{3,8}\b/g) ?? [])
        .filter((hex) => !HEX_ALLOWED[f]?.includes(hex))
        .map((hex) => `${f}: ${hex}`),
    )
    expect(bad).toEqual([])
  })

  it('开关、分段按钮不从 @mui/material 直接拿', () => {
    const banned = ['Switch', 'ToggleButton', 'ToggleButtonGroup']
    const bad = all.flatMap((f) => {
      const src = code(f)
      const named = [
        ...src.matchAll(/import\s*\{([^}]*)\}\s*from\s*'@mui\/material'/g),
      ].flatMap((m) =>
        m[1].split(',').map((s) => s.replace(/^\s*type\s+/, '').trim()),
      )
      const deep = [...src.matchAll(/from\s*'@mui\/material\/(\w+)'/g)].map(
        (m) => m[1],
      )
      return [...named, ...deep]
        .map((name) => name.split(/\s+as\s+/)[0])
        .filter((name) => banned.includes(name))
        .map((name) => `${f}: ${name}`)
    })
    expect(bad).toEqual([])
  })

  it('卡片不用带外框的 Card、Paper', () => {
    const bad = all.filter((f) =>
      /<(Card|Paper)\b[^>]*variant="outlined"/.test(code(f)),
    )
    expect(bad).toEqual([])
  })

  it('字重不用 650 这类非标准档', () => {
    const bad = all.filter((f) => /fontWeight[:=]\s*\{?\s*650\b/.test(code(f)))
    expect(bad).toEqual([])
  })
})
