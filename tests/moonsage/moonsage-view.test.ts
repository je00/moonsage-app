// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。自动配置界面的验收题 A9、A10、A12（Z8d 方案第二节）。
import i18next from 'i18next'
import { beforeAll, describe, expect, it } from 'vitest'

import {
  autoConfigNote,
  cardLock,
  cardMenuItemLocked,
  homeLabel,
  homeRow,
  lockedAreas,
  reminderText,
  subscriptionFailedNote,
  switchConfirm,
  toggleIntranetCard,
} from '@/components/moonsage/moonsage-view'
import { isIntranetCardVisible } from '@/components/intranet/intranet-view'
import zh from '@/locales/zh/moonsage.json'
import type { ConfigView } from '@/services/bindings'

const t = (key: string, opts?: Record<string, unknown>) =>
  i18next.t(key, opts) as string

beforeAll(async () => {
  await i18next.init({
    lng: 'zh',
    resources: { zh: { translation: { moonsage: zh } } },
    interpolation: { escapeValue: false }, // 同 src/services/i18n.ts
  })
})

const view = (locked: boolean): ConfigView => ({
  auto_config: true,
  locked,
  has_facts: locked,
  node: 'z8d-test',
  profile_refreshed: null,
  subscription_uid: 'R-ours',
  subscription_failed_at: null,
  tun_capable: true,
  awg_cidrs: ['10.99.0.0/24'],
  interface: 'utun1025',
  vps: [],
  front_domains: [],
})

describe('自动配置下哪几处上锁（A9）', () => {
  it('自动配置在起作用：订阅、覆写、虚拟网卡、DNS 都锁', () => {
    expect(lockedAreas(view(true))).toEqual({
      subscriptions: true,
      chain: true,
      tun: true,
      dns: true,
    })
  })

  it('手动配置、还没取到档案、没问到：都不锁', () => {
    const none = { subscriptions: false, chain: false, tun: false, dns: false }
    expect(lockedAreas(view(false))).toEqual(none)
    expect(lockedAreas({ ...view(false), auto_config: false })).toEqual(none)
    expect(lockedAreas(null)).toEqual(none)
  })

  it('订阅卡：本机订阅只能更新，别的订阅全灰、选不了', () => {
    expect(cardLock(view(true), 'R-ours')).toBe('ours')
    expect(cardLock(view(true), 'R-other')).toBe('other')
    expect(cardLock(view(false), 'R-other')).toBe('none')
    expect(cardMenuItemLocked('ours', true)).toBe(false)
    expect(cardMenuItemLocked('ours', false)).toBe(true)
    expect(cardMenuItemLocked('other', true)).toBe(true)
    expect(cardMenuItemLocked('none', false)).toBe(false)
  })
})

describe('切换确认框（A10）', () => {
  it('切到手动：说清解锁、以后不自动跟上', () => {
    const c = switchConfirm(false, t)
    expect(c.title).toBe('改成手动配置？')
    expect(c.body).toContain('解锁')
    expect(c.body).toContain('不再自动跟上')
  })

  it('切回自动：说清换回本节点的订阅、手动改的会被盖掉、自己加的订阅留着', () => {
    const c = switchConfirm(true, t)
    expect(c.title).toBe('改回自动配置？')
    expect(c.body).toContain('换回本节点的订阅')
    expect(c.body).toContain('会被盖掉')
    expect(c.body).toContain('自己加的订阅留着')
  })
})

describe('设置块「在家直连」那一行', () => {
  it('在家、在外、等你确认', () => {
    const home = { state: 'home', why: '', network: '家里', since: null }
    expect(homeRow(home, t)).toEqual({
      text: '在家：家里 的名字走家里内网',
      ask: false,
    })
    const ask = {
      state: 'ask',
      why: '网关 MAC 没登记',
      network: '家里',
      since: null,
    }
    expect(homeRow(ask, t)).toEqual({
      text: '等你确认 · 网关 MAC 没登记',
      ask: true,
    })
    expect(homeRow(null, t).ask).toBe(false)
  })
})

describe('首页设置里的「内网」开关（A12）', () => {
  it('没存过算显示，点一下藏，再点回来', () => {
    const once = toggleIntranetCard({ profile: true })
    expect(isIntranetCardVisible(once)).toBe(false)
    expect(once.profile).toBe(true)
    expect(isIntranetCardVisible(toggleIntranetCard(once))).toBe(true)
  })
})

describe('手动配置下存之前的提醒', () => {
  it('有条目才说', () => {
    expect(reminderText([], t)).toBe('')
    expect(reminderText(['排除里少了内网网段 10.99.0.0/24'], t)).toBe(
      '这几项内网要用，改了也会由内网保底照样加上：排除里少了内网网段 10.99.0.0/24',
    )
  })
})

describe('本机订阅下失败时卡片上那句（设计 6.5）', () => {
  it('只在本机订阅、下失败时说，时刻是上一份的', () => {
    const failed = { ...view(true), subscription_failed_at: 1 }
    const updated = new Date(2026, 10, 17, 9, 5).getTime() / 1000
    expect(subscriptionFailedNote(failed, 'R-ours', updated, t)).toBe(
      '上次更新失败，用的是 09:05 那份',
    )
    expect(subscriptionFailedNote(failed, 'R-other', updated, t)).toBe('')
    expect(subscriptionFailedNote(view(true), 'R-ours', updated, t)).toBe('')
  })
})

describe('设置块「自动配置」下面那句（第一节 3）', () => {
  it('特权服务不可用时说虚拟网卡为什么没开；还没取到档案时说等档案', () => {
    expect(autoConfigNote(view(true), t)).toBe(zh.config.autoDesc)
    // Z8g A13：命令行版 0.1.0 不认 app 命令，取不到事实：说版本太旧，不说「还没取到档案」
    expect(autoConfigNote({ ...view(true), has_facts: false }, t, true)).toBe(
      zh.config.outdated,
    )
    expect(autoConfigNote({ ...view(true), has_facts: false }, t)).toBe(
      zh.config.noFacts,
    )
    expect(autoConfigNote({ ...view(true), tun_capable: false }, t)).toContain(
      zh.config.tunUnavailable,
    )
    expect(autoConfigNote({ ...view(false), tun_capable: false }, t)).toBe(
      zh.config.noFacts,
    )
  })
})

describe('设置块「在家直连」右边那段字（主线 11-17）', () => {
  it('开着写网络名，关了、没登记各一句；没有现状不写', () => {
    const h = (state: string, network = '') => ({
      state,
      why: '',
      network,
      since: null,
    })
    expect(homeLabel(h('home', 'z8a 家里'), t)).toBe('开 · z8a 家里')
    expect(homeLabel(h('away'), t)).toBe('开')
    expect(homeLabel(h('off'), t)).toBe('关')
    expect(homeLabel(h('none'), t)).toBe('面板没登记')
    expect(homeLabel(null, t)).toBe('')
  })
})
