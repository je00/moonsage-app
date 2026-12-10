// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。自动配置的界面怎么上锁、怎么说（Z8d 方案第一节 2、3、5、8、9），
// 都是纯函数：设置块、订阅页、虚拟网卡对话框、DNS 覆写那一行、首页设置共用，测试在 tests/moonsage/。
import type { ConfigView, HomeStatus } from '@/services/bindings'

type T = (key: string, opts?: Record<string, unknown>) => string

/** 自动配置在起作用（开着、取到过档案）时，哪几处锁住。 */
export function lockedAreas(view: ConfigView | null | undefined) {
  const on = !!view?.locked
  return { subscriptions: on, chain: on, tun: on, dns: on }
}

/** 设置块「自动配置」那一行下面的说明：还没取到档案时说等档案；特权服务不可用时多说一句虚拟网卡为什么没开（第一节 3）。 */
export function autoConfigNote(
  view: ConfigView | null | undefined,
  t: T,
  /** 装的 moonsaged 比 App 带的旧（命令行版 0.1.0 没有 app 命令，Z8g 第一节 9） */
  outdated = false,
): string {
  if (view && !view.has_facts)
    return t(outdated ? 'moonsage.config.outdated' : 'moonsage.config.noFacts')
  const desc = t('moonsage.config.autoDesc')
  if (view?.locked && !view.tun_capable) {
    return `${desc} ${t('moonsage.config.tunUnavailable')}`
  }
  return desc
}

/** 一张订阅卡：none 不锁；ours 是本机订阅（只能更新）；other 是别的订阅（变灰、选不了）。 */
export type CardLock = 'none' | 'ours' | 'other'

export function cardLock(
  view: ConfigView | null | undefined,
  uid: string,
): CardLock {
  if (!view?.locked) return 'none'
  return view.subscription_uid === uid ? 'ours' : 'other'
}

/** 订阅卡右键菜单的一项灰不灰：本机订阅只留「更新」（设计稿 Subscription），别的订阅全灰。 */
export function cardMenuItemLocked(lock: CardLock, isUpdate: boolean): boolean {
  if (lock === 'other') return true
  if (lock === 'ours') return !isUpdate
  return false
}

/** 本机订阅卡上那句「上次更新失败，用的是 hh:mm 那份」（设计 6.5）；别的卡、没失败时是空的。updated 是秒。 */
export function subscriptionFailedNote(
  view: ConfigView | null | undefined,
  uid: string,
  updated: number,
  t: T,
): string {
  if (!view?.subscription_failed_at || view.subscription_uid !== uid) return ''
  const d = new Date(updated * 1000)
  const p = (n: number) => String(n).padStart(2, '0')
  return t('moonsage.config.subFailed', {
    time: updated > 0 ? `${p(d.getHours())}:${p(d.getMinutes())}` : '--:--',
  })
}

/** 切换自动配置时确认框的字（设计 6.5「切换」）。 */
export function switchConfirm(toAuto: boolean, t: T) {
  const k = toAuto ? 'toAuto' : 'toManual'
  return {
    title: t(`moonsage.config.confirm.${k}.title`),
    body: t(`moonsage.config.confirm.${k}.body`),
    ok: t(`moonsage.config.confirm.${k}.ok`),
  }
}

/** 设置块「在家直连」那一行：状态和原因；等你确认时出「是」「否」。 */
export function homeRow(home: HomeStatus | null | undefined, t: T) {
  if (!home || !home.state) {
    return { text: t('moonsage.config.home.unknown'), ask: false }
  }
  const state = t(`moonsage.config.home.state.${home.state}`, {
    network: home.network,
  })
  const text = home.why ? `${state} · ${home.why}` : state
  return { text, ask: home.state === 'ask' }
}

/** 设置块「在家直连」右边那段纯文字（主线 11-17 看截图：开关这一步不能点，放个灰开关像坏了）。 */
export function homeLabel(home: HomeStatus | null | undefined, t: T): string {
  if (!home?.state) return ''
  if (home.state === 'off') return t('moonsage.config.home.label.off')
  if (home.state === 'none') return t('moonsage.config.home.label.none')
  return home.network
    ? t('moonsage.config.home.label.onNetwork', { network: home.network })
    : t('moonsage.config.home.label.on')
}

/** 首页设置里的「内网」开关：没存过算显示，点一下就是藏（不能照上游的 !prev[key]，没存过时那样还是显示）。 */
export function toggleIntranetCard<C extends object>(cards: C): C {
  const hidden = (cards as { intranet?: boolean }).intranet === false
  return { ...cards, intranet: hidden }
}

/** 手动配置下存之前的提醒（Rust 的 guard::reminders 给的条目）。没有是空字符串。 */
export function reminderText(items: string[], t: T): string {
  if (items.length === 0) return ''
  return t('moonsage.config.reminder', {
    items: items.join(t('moonsage.punct.clause')),
  })
}
