// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。GPL 标注和结构测试：Z8c 方案 验收题 A10 和第四节。
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'

import { describe, expect, it } from 'vitest'

const root = path.resolve(import.meta.dirname, '../..')
const git = (...args: string[]) =>
  execFileSync('git', args, { cwd: root, encoding: 'utf8' })
// 比较基准：最近合进来的上游正式版标签（我们自己不打 v 开头的标签，主线 11-17）
const base = () =>
  git('describe', '--tags', '--match', 'v[0-9]*', '--abbrev=0').trim()

// 我们新加的文件：已提交的，加上还没提交的
function addedFiles(): string[] {
  const committed = git(
    'diff',
    '--name-only',
    '--diff-filter=A',
    `${base()}...HEAD`,
  )
  const untracked = git('ls-files', '--others', '--exclude-standard')
  return [...committed.split('\n'), ...untracked.split('\n')].filter(Boolean)
}

const CODE = /\.(rs|ts|tsx|mjs)$/
const SERVICE = 'crates/clash-verge-service-ipc'
const SPDX = 'SPDX-License-Identifier: GPL-3.0-only'

describe('GPL 标注（A10）', () => {
  it('新加的代码文件头三行里有 SPDX 那行', () => {
    const missing = addedFiles()
      .filter((f) => CODE.test(f) && !f.includes('/testdata/'))
      // 派生进来的特权服务是上游的文件，修改说明在它自己目录里（下面那题）
      .filter((f) => !f.startsWith(`${SERVICE}/`))
      .filter((f) => fs.existsSync(path.join(root, f))) // 提交过、后来挪走的不算
      .filter(
        (f) =>
          !fs
            .readFileSync(path.join(root, f), 'utf8')
            .split('\n')
            .slice(0, 3)
            .some((l) => l.includes(SPDX)),
      )
    expect(missing).toEqual([])
  })

  it('MOONSAGE-CHANGES.md 和脚本算出来的一致', () => {
    const want = execFileSync(
      process.execPath,
      ['scripts/moonsage-changes.mjs', '--print'],
      { cwd: root, encoding: 'utf8' },
    )
    expect(
      fs.readFileSync(path.join(root, 'MOONSAGE-CHANGES.md'), 'utf8'),
    ).toBe(want)
  })

  // Z8g A11：派生的特权服务照上游的许可证，改过哪些文件对着 subtree 导入的那份算
  it('特权服务：LICENSE 在，MOONSAGE-CHANGES.md 和脚本算出来的一致', () => {
    expect(
      fs.readFileSync(path.join(root, SERVICE, 'LICENSE'), 'utf8'),
    ).toMatch(/GNU GENERAL PUBLIC LICENSE\s+Version 3/)
    const want = execFileSync(
      process.execPath,
      ['scripts/moonsage-changes.mjs', '--print', '--service'],
      { cwd: root, encoding: 'utf8' },
    )
    expect(
      fs.readFileSync(path.join(root, SERVICE, 'MOONSAGE-CHANGES.md'), 'utf8'),
    ).toBe(want)
    expect(want).toContain('src/channel.rs')
  })

  it('LICENSE 没动', () => {
    expect(git('diff', '--name-only', base(), '--', 'LICENSE').trim()).toBe('')
  })
})

describe('和 moonsaged 说话只在 src-tauri/src/moonsage/（第四节结构测试）', () => {
  it('别处不出现控制口路径和 moonsage 命令', () => {
    const files = git('ls-files', 'src', 'src-tauri/src', 'scripts')
      .split('\n')
      .filter(Boolean)
      .filter((f) => !f.startsWith('src-tauri/src/moonsage/'))
      .filter((f) => /\.(rs|ts|tsx|mjs|js)$/.test(f))
    const hits = files.filter((f) => {
      const s = fs.readFileSync(path.join(root, f), 'utf8')
      return (
        s.includes('moonsaged.sock') || s.includes('/usr/local/bin/moonsage')
      )
    })
    expect(hits).toEqual([])
  })
})
