// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。14 种语言的 moonsage.json 键要和 en 一样全：缺的键 i18next 回退中文或露出键名，
// 新加文案只写中英两份时就会混排（pnpm i18n:check 只报不拦，补键用 pnpm i18n:format）。
import fs from 'node:fs'
import path from 'node:path'

import { expect, it } from 'vitest'

const dir = path.resolve(import.meta.dirname, '../../src/locales')

const keys = (v: unknown, prefix = ''): string[] =>
  typeof v === 'object' && v !== null
    ? Object.entries(v).flatMap(([k, x]) =>
        keys(x, prefix ? `${prefix}.${k}` : k),
      )
    : [prefix]

const load = (lang: string) =>
  keys(
    JSON.parse(fs.readFileSync(path.join(dir, lang, 'moonsage.json'), 'utf8')),
  ).sort()

it('每种语言的 moonsage.json 都有 en 的全部键', () => {
  const en = load('en')
  for (const lang of fs.readdirSync(dir)) {
    expect(load(lang), lang).toEqual(en)
  }
})
