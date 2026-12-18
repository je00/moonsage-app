// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。首次运行向导的验收题 18（Z8e 方案）：各状态显示哪一步、倒计时、二维码什么时候出、
// 什么时候自动进向导。读 Go 出的样本（src-tauri 里的 testdata）。
import fs from 'node:fs'
import path from 'node:path'

import { describe, expect, it } from 'vitest'

import type { IntranetSnapshot } from '@/components/intranet/intranet-view'
import {
  countdown,
  enrollStage,
  qrValue,
  shouldOpenWizard,
  type EnrollViewData,
} from '@/components/moonsage/enroll/enroll-view'

// 样本里的「现在」：Go golden_test.go 的 t0
const T0 = Date.parse('2026-11-17T09:31:00Z')
const TIMES = [
  'created',
  'code_expires',
  'give_up',
  'polled',
  'started',
  'down_since',
  'handshake',
]

function goTimes(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(goTimes)
  if (v && typeof v === 'object') {
    const out: Record<string, unknown> = {}
    for (const [k, x] of Object.entries(v)) {
      out[k] =
        TIMES.includes(k) && typeof x === 'string'
          ? x.startsWith('0001-01-01')
            ? null
            : Date.parse(x)
          : goTimes(x)
    }
    return out
  }
  return v
}

function sample(name: string): Record<string, unknown> {
  return goTimes(
    JSON.parse(
      fs.readFileSync(
        path.resolve(
          import.meta.dirname,
          '../../src-tauri/src/moonsage/testdata',
          name,
        ),
        'utf8',
      ),
    ),
  ) as Record<string, unknown>
}

function snapOf(
  name: string | null,
  error: string | null = null,
): IntranetSnapshot {
  const status = name
    ? (sample(name).status as IntranetSnapshot['status'])
    : null
  return {
    status,
    error: error ? { kind: error, message: error } : null,
    tray: 'down',
    at: T0,
  }
}

function data(name: string | null, installed = true): EnrollViewData {
  const r = name ? sample(name) : {}
  return {
    installed,
    enroll: (r.enroll as EnrollViewData['enroll']) ?? null,
    code: (r.code as EnrollViewData['code']) ?? null,
    error: null,
  }
}

describe('向导显示哪一步', () => {
  it('没装命令行包：给装的命令', () => {
    expect(
      enrollStage(snapOf(null, 'not_running'), data(null, false), T0),
    ).toBe('not_installed')
  })
  it('装了程序、服务没起来：填设备名和前门', () => {
    expect(enrollStage(snapOf(null, 'not_running'), data(null), T0)).toBe(
      'form',
    )
  })
  it('等批准、二维码没作废：出二维码', () => {
    const d = data('enroll-waiting.json')
    expect(enrollStage(snapOf('status-enroll-waiting.json'), d, T0)).toBe(
      'waiting',
    )
    expect(qrValue(d, T0)).toBe(d.code!.url)
  })
  it('5 分钟到了：收起二维码，还在等晚批准的', () => {
    const d = data('enroll-waiting.json')
    const after = T0 + 211_000 // code_expires 是 T0+210 秒
    expect(enrollStage(snapOf('status-enroll-waiting.json'), d, after)).toBe(
      'code_gone',
    )
    expect(qrValue(d, after)).toBeNull()
  })
  it('作废了：给重新生成', () => {
    expect(
      enrollStage(
        snapOf('status-enroll-expired.json'),
        data('enroll-expired.json'),
        T0,
      ),
    ).toBe('void')
    expect(qrValue(data('enroll-expired.json'), T0)).toBeNull()
  })
  it('离线登记没有批准页地址时，二维码内容是登记码', () => {
    const d = data('enroll-offline.json')
    expect(enrollStage(snapOf('status-enroll-offline.json'), d, T0)).toBe(
      'waiting',
    )
    expect(qrValue(d, T0)).toBe(d.code?.code)
  })
  // 独立审查 11-17：档案落了盘（令牌用掉了）moonsaged 就不回码，这时还是 waiting、也没到 code_expires
  it('等批准但控制口没给码（档案取到了、正在写配置）：不画空二维码', () => {
    const d = { ...data('enroll-waiting.json'), code: null }
    expect(enrollStage(snapOf('status-enroll-waiting.json'), d, T0)).toBe(
      'code_gone',
    )
    expect(qrValue(d, T0)).toBeNull()
  })
  it('批准了拼不成（failed）、前门回的不是档案（bad_reply）：都是作废那一步', () => {
    for (const phase of ['failed', 'bad_reply']) {
      const snap = snapOf('status-enroll-expired.json')
      const enroll = { ...snap.status!.enroll!, phase }
      const d = { ...data('enroll-expired.json'), enroll }
      expect(
        enrollStage({ ...snap, status: { ...snap.status!, enroll } }, d, T0),
      ).toBe('void')
      expect(qrValue(d, T0)).toBeNull()
    }
  })
  it('登记成了：第二步', () => {
    expect(enrollStage(snapOf('status-udp.json'), data(null), T0)).toBe('done')
  })
  it('装好了（launchd 配置在）、moonsaged 没在跑：不给表单，说怎么拉起来', () => {
    expect(
      enrollStage(
        snapOf(null, 'not_running'),
        { ...data(null), service_installed: true },
        T0,
      ),
    ).toBe('stopped')
  })
  // Windows 11 上点「离线导入」以后约 17 秒里服务注册了、控制口还没答话，不该叫用户去起服务
  it('起服务那件事跑着、刚成：正在起，过了时限才算没在跑', () => {
    const d = { ...data(null), service_installed: true }
    const snap = snapOf(null, 'not_running')
    expect(enrollStage(snap, d, T0, false, Infinity)).toBe('starting')
    expect(enrollStage(snap, d, T0, false, T0 + 1)).toBe('starting')
    expect(enrollStage(snap, d, T0, false, T0)).toBe('stopped')
    expect(
      enrollStage(snapOf(null, 'no_permission'), d, T0, false, Infinity),
    ).toBe('error')
  })
  it('看不到 moonsaged（不在 admin 组）：照原文说', () => {
    expect(enrollStage(snapOf(null, 'no_permission'), data(null), T0)).toBe(
      'error',
    )
  })
})

// Z8g：App 带了 moonsaged（Z8g 方案第一节 6–8）
describe('向导第一页：App 带的 moonsaged', () => {
  const bundle = (offer: string, location: string | null = null) => ({
    bundled: '0.2.0-1a2b3c4',
    installed: null,
    offer,
    location,
  })
  it('没装、App 在「应用程序」里：一键装', () => {
    expect(
      enrollStage(
        snapOf(null, 'not_running'),
        { ...data(null, false), bundle: bundle('install') },
        T0,
        false,
      ),
    ).toBe('install')
  })
  // 92：Linux 没有单独的「安装」那一步，登记那页一次 pkexec 跑 desktop-setup（要前门）
  it('Linux：没装就直接进登记那页', () => {
    expect(
      enrollStage(
        snapOf(null, 'not_running'),
        { ...data(null, false), bundle: bundle('install') },
        T0,
        true,
      ),
    ).toBe('form')
    // desktop-setup --check 说不了（包坏了）：照实报，不给表单
    expect(
      enrollStage(
        snapOf(null, 'not_running'),
        {
          ...data(null, false),
          bundle: bundle('nothing', 'App 带的 moonsage 不认 desktop-setup'),
        },
        T0,
        true,
      ),
    ).toBe('move_app')
  })
  it('没装、App 不在「应用程序」里：先叫挪进去，不给装', () => {
    expect(
      enrollStage(
        snapOf(null, 'not_running'),
        {
          ...data(null, false),
          bundle: bundle('install', '先把 MoonSage 拖进「应用程序」再打开'),
        },
        T0,
      ),
    ).toBe('move_app')
  })
  it('App 没带 moonsaged（开发构建）：照 Z8e 给命令行那一行', () => {
    expect(
      enrollStage(
        snapOf(null, 'not_running'),
        { ...data(null, false), bundle: null },
        T0,
      ),
    ).toBe('not_installed')
  })
  it('旧版 moonsaged 在跑（命令行版 0.1.0）：不进向导', () => {
    const snap = snapOf('status-0.1.0.json')
    expect(enrollStage(snap, data(null), T0)).toBe('done')
    expect(shouldOpenWizard(snap, false)).toBe(false)
  })
})

describe('倒计时', () => {
  it('分:秒，到 0 停', () => {
    expect(countdown(T0 + 210_000, T0)).toBe('3:30')
    expect(countdown(T0 + 5_000, T0)).toBe('0:05')
    expect(countdown(T0 - 1, T0)).toBe('0:00')
  })
})

describe('什么时候自动进向导', () => {
  it('没装、待登记时进；点过「以后再说」不再自动进；登记成了不进', () => {
    expect(shouldOpenWizard(snapOf(null, 'not_running'), false)).toBe(true)
    expect(shouldOpenWizard(snapOf('status-enroll-waiting.json'), false)).toBe(
      true,
    )
    expect(shouldOpenWizard(snapOf('status-enroll-waiting.json'), true)).toBe(
      false,
    )
    expect(shouldOpenWizard(snapOf('status-udp.json'), false)).toBe(false)
    expect(shouldOpenWizard(snapOf(null, 'no_reply'), false)).toBe(false)
    // 装好了只是 moonsaged 停了：不进向导（「内网」页横幅说怎么拉起来）
    expect(shouldOpenWizard(snapOf(null, 'not_running'), false, true)).toBe(
      false,
    )
  })
})
