// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。自动配置（设计 6.5，Z8d 方案第一节 2、3、7）：
// - 锁：上游各入口只调 check()，自动配置下拒，手动配置下放行；
// - 对账：自动配置下把本机订阅、当前订阅、虚拟网卡参数和开关照档案改回来（兜底，不靠每个入口都拦到）；
// - 事实：poller 问到的 app 回话，保底层（guard.rs）用它；
// - 本机订阅：档案一刷就下一次，内容没变不重载（决定 2）。

use super::ctl::{self, AppFacts};
use super::guard::{self, Facts};
use super::settings;
use super::tray_text::Text;
use crate::cmd::ProfileSelection;
use crate::config::{
    Config, IVerge, PrfItem, PrfOption,
    profiles::{profiles_append_item_safe, profiles_patch_item_safe, profiles_save_file_safe},
};
use crate::core::{CoreManager, Timer, handle, notify::NoticeStatus, validate::ValidationOutcome};
use crate::process::AsyncHandler;
use crate::utils::help::mask_err;
use anyhow::{Context as _, Result};
use clash_verge_logging::{Type, logging};
use parking_lot::RwLock;
use serde_yaml_ng::{Mapping, Value};
use sha2::{Digest as _, Sha256};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// 被拦时回的那句话。
pub const LOCKED: Text = Text::plain("moonsage.autocfg.locked");
/// A zero interval keeps the managed subscription out of the upstream timer.
pub const UPDATE_INTERVAL: u64 = 0;
/// 事实变了以后，两次重载内核至少隔这么久（在家、出门要几秒内跟上，所以不长）。
const RELOAD_GAP: Duration = Duration::from_secs(3);
/// 对账失败后多久再试。
const RETRY_GAP: Duration = Duration::from_secs(60);

/// 会被锁的动作（第一节 7 那张表）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action<'a> {
    /// 导入订阅链接（含深链）
    ImportProfile,
    /// 新建订阅、本地配置、Merge、Script
    CreateProfile,
    DeleteProfile(&'a str),
    /// 改一项订阅；settings 是改了地址、名字、选项这类（只记选中的节点不算）
    PatchProfile {
        uid: &'a str,
        settings: bool,
    },
    /// 换当前订阅
    SwitchProfile(&'a str),
    /// 存订阅、Merge、Script 的文件
    SaveProfileFile,
    /// 改虚拟网卡参数
    PatchTun,
    /// 关虚拟网卡
    TurnOffTun,
    /// 开 DNS 覆写
    EnableDnsOverride,
}

/// 纯判断：auto 是自动配置在起作用，ours 是本机订阅的 uid。
pub fn decide(auto: bool, ours: Option<&str>, a: Action<'_>) -> Result<(), Text> {
    if !auto {
        return Ok(());
    }
    let ours_is = |uid: &str| ours == Some(uid);
    let locked = match a {
        Action::ImportProfile
        | Action::CreateProfile
        | Action::SaveProfileFile
        | Action::PatchTun
        | Action::TurnOffTun
        | Action::EnableDnsOverride => true,
        Action::DeleteProfile(uid) => ours_is(uid),
        Action::PatchProfile { uid, settings } => settings && ours_is(uid),
        Action::SwitchProfile(uid) => !ours_is(uid),
    };
    if locked { Err(LOCKED) } else { Ok(()) }
}

fn auto_active(s: &settings::Settings) -> bool {
    s.auto_config && s.facts.as_ref().is_some_and(|facts| facts.has_subscription)
}

/// 自动配置在起作用时，设备档案提供了订阅。
pub fn auto_on() -> bool {
    auto_active(&settings::get())
}

/// 上游入口调：自动配置下锁住的回 Err(那句话)。
pub fn check(a: Action<'_>) -> Result<(), String> {
    let s = settings::get();
    decide(auto_active(&s), s.subscription_uid.as_deref(), a).map_err(|t| t.render())
}

/// 托盘、快捷键、深链这类没有界面接错误的入口：拦住时弹出那句话。
pub fn check_and_notice(a: Action<'_>) -> bool {
    match check(a) {
        Ok(()) => true,
        Err(msg) => {
            handle::Handle::notice(NoticeStatus::Info, msg);
            false
        }
    }
}

/// 合成时 Merge、Script、扩展规则这些不参与（设计稿「自动配置下不用」）。
pub fn skip_overrides() -> bool {
    auto_on()
}

/// 合成时 DNS 覆写当关（第一节 3）：用户自己那份设置不动，切回手动配置就回来。
pub fn dns_override_allowed() -> bool {
    !auto_on()
}

// ---- 事实 ----

static LIVE: RwLock<Option<AppFacts>> = RwLock::new(None);
/// 最近一次问到 app 回话的时刻。超过 LIVE_TTL 没问到，那份里的在家名字作废（审查中 1）。
static LIVE_AT: RwLock<Option<Instant>> = RwLock::new(None);
const LIVE_TTL: Duration = Duration::from_secs(30);

/// app 回话 → 保底层的事实。
pub fn facts_from(a: &AppFacts) -> Facts {
    Facts {
        has_subscription: !a.subscription.is_empty(),
        awg_cidrs: a.awg_cidrs.clone(),
        iface: a.interface.clone(),
        vps: a.vps.clone(),
        front_domains: a.front_domains.clone(),
        hosts: a.hosts.clone().unwrap_or_default(),
        home_names: a.home_names.clone(),
    }
}

/// 存盘的那份：不带在家名字（moonsaged 退出时撤掉 hosts 里的在家一层，App 也不该拿上次在家的名字合）。
fn cached(a: &AppFacts) -> Facts {
    let mut f = facts_from(a);
    f.home_names.clear();
    f
}

/// 纯判断：问到的那份（多久以前问到的）、存下的那份 → 现在用的事实。
/// 问到的那份超过时效，在家名字就不信了：moonsaged 停了、卡住时人可能已经出门，家里地址在外面那张网上是别人的（审查中 1）。
pub fn effective_facts(live: Option<&AppFacts>, age: Option<Duration>, cached: Option<Facts>) -> Option<Facts> {
    let Some(a) = live else {
        return cached.map(|mut f| {
            if cfg!(target_os = "macos") {
                f.iface.clear();
            }
            f
        });
    };
    let mut f = facts_from(a);
    if age.is_none_or(|d| d > LIVE_TTL) {
        f.home_names.clear();
        if cfg!(target_os = "macos") {
            f.iface.clear();
        }
    }
    Some(f)
}

/// 现在的事实：问到的，问不到用存下的（存下的本来就不带在家名字）。
pub fn facts() -> Option<Facts> {
    let live = LIVE.read().clone();
    let age = LIVE_AT.read().map(|t| t.elapsed());
    let cached = if live.is_none() { settings::get().facts } else { None };
    effective_facts(live.as_ref(), age, cached)
}

/// poller 问不到 app 时调：在家名字一律当没有，按在外重合成（审查中 1）。
pub fn on_app_unreachable() {
    let dropped = LIVE.write().as_mut().is_some_and(|a| {
        let mut changed = !a.home_names.is_empty();
        a.home_names.clear();
        if cfg!(target_os = "macos") {
            changed |= !a.interface.is_empty();
            a.interface.clear();
        }
        changed
    });
    if dropped {
        logging!(
            info,
            Type::Config,
            "moonsaged unreachable: refreshing the intranet floor"
        );
        reload_soon();
    }
}

/// 现在的 app 回话（带订阅地址；只给对账、订阅用）。
pub fn live() -> Option<AppFacts> {
    LIVE.read().clone()
}

/// enhance 最后一步调（enhance/mod.rs）。
pub fn apply_floor(config: Mapping) -> Mapping {
    let f = facts();
    if let Some(f) = &f {
        // 见过的在家名字：整份内核不收、要在正在用的那份上换保底层时，靠它去掉旧的 hosts（审查中 1）
        HOME_SEEN.write().extend(f.home_names.keys().cloned());
    }
    match &f {
        None => logging!(
            info,
            Type::Config,
            "No facts from moonsaged yet; building without the intranet floor this time"
        ),
        Some(_) if guard::has_outbound(&config) => logging!(
            warn,
            Type::Config,
            "The subscription has an outbound named \"{}\"; replacing it with the intranet floor one",
            guard::OUTBOUND
        ),
        Some(_) => {}
    }
    let config = guard::apply(config, f.as_ref());
    // Linux（92，moonsage 仓库 linux-desktop-方案.md E6）：和 Clash Verge 的内核错开 TUN 网卡名、路由表、规则号、fake-ip 段、
    // DNS 覆写的口；有没有事实都做，订阅、Merge、Script 改不掉
    #[cfg(target_os = "linux")]
    let config = {
        let mut c = config;
        super::linux_apart::apart(&mut c);
        c
    };
    config
}

/// 系统代理的绕过列表要并进的（决定 3）。
pub fn bypass_extra() -> Vec<String> {
    facts().map(|f| guard::bypass_extra(&f)).unwrap_or_default()
}

/// 内网要的绕过放在最前面，后面接原来那串（审查低 4：整串太长被截时，截掉的是用户自己加的，不是内网那几项）。
pub fn join_bypass(extra: &[String], base: &str, sep: &str) -> String {
    let mut out = extra.join(sep);
    if !base.is_empty() {
        if !out.is_empty() {
            out.push_str(sep);
        }
        out.push_str(base);
    }
    out
}

/// 系统代理两条路（本地、服务）算绕过列表时调。
pub fn bypass_with_extra(base: &str, sep: &str) -> String {
    join_bypass(&bypass_extra(), base, sep)
}

/// 启动时、第一次合成之前调：先问一次 moonsaged（3 秒），问不到才用存下的（第一节 4）。
pub async fn prime() {
    let got = AsyncHandler::spawn_blocking(|| {
        ctl::call_with(Path::new(ctl::SOCKET), &ctl::Request::app(), Duration::from_secs(3))
    })
    .await;
    match got {
        Ok(Ok(resp)) => {
            if let Some(a) = resp.app {
                PROXY_REMOVED_AT_START.store(remember(&a), Ordering::Relaxed);
                *LIVE.write() = Some(a);
                *LIVE_AT.write() = Some(Instant::now());
            }
        }
        Ok(Err(e)) => logging!(
            info,
            Type::Setup,
            "moonsaged unreachable at startup ({}); the intranet floor uses the saved facts for now",
            e.message()
        ),
        Err(e) => logging!(warn, Type::Setup, "Asking moonsaged at startup failed: {e}"),
    }
}

/// 内核起来以后调：对一次账。
pub fn after_startup() {
    AsyncHandler::spawn(|| async {
        if PROXY_REMOVED_AT_START.swap(false, Ordering::Relaxed) {
            notice_proxy_removed().await;
        }
        reconcile_logged().await;
    });
}

static PROXY_REMOVED_AT_START: AtomicBool = AtomicBool::new(false);

fn remember(a: &AppFacts) -> bool {
    let c = cached(a);
    let removed = !c.has_subscription && settings::get().facts.is_some_and(|f| f.has_subscription);
    if let Err(e) = settings::update(|s| s.facts = Some(c)) {
        logging!(warn, Type::Config, "Saving the moonsaged facts failed: {e:#}");
    }
    removed
}

async fn notice_proxy_removed() {
    let Some(uid) = settings::get().subscription_uid else {
        return;
    };
    let profiles = Config::profiles().await.latest_arc();
    if let Ok(item) = profiles.get_item(&uid) {
        let name = item.name.as_deref().unwrap_or("MoonSage");
        handle::Handle::notice(
            NoticeStatus::Info,
            Text::with("moonsage.autocfg.subscriptionWithdrawn", "name", name).render(),
        );
    }
}

/// poller 每次问到 app 回话调。
pub async fn on_app(a: AppFacts) {
    *LIVE_AT.write() = Some(Instant::now());
    let prev = LIVE.read().clone();
    if prev.as_ref() == Some(&a) {
        retry_if_due().await;
        // 之前因为特权服务不可用没开虚拟网卡，现在可用了（例如向导装好了服务）：对一次账把它开起来
        if TUN_UNAVAILABLE_LOGGED.load(Ordering::Relaxed) && tun_capable() {
            reconcile_logged().await;
            return;
        }
        // 92b（Lima z92 上撞到）、109：上游「继续使用 Sidecar」自己把虚拟网卡关了（disable_tun_and_persist），不经上面那条；
        // 特权服务回来以后没人开回来。只开回那条路关的（记了标记），60 秒最多试一次；三个平台一样
        let tun_on = Config::verge().await.latest_arc().enable_tun_mode == Some(true);
        if tun_on {
            SIDECAR_TUN_OFF.store(false, Ordering::Relaxed);
        }
        let now = Instant::now();
        if tun_comeback_due(
            SIDECAR_TUN_OFF.load(Ordering::Relaxed),
            auto_on() && a.tun.is_some(),
            tun_on,
            tun_capable(),
            *TUN_COMEBACK_AT.read(),
            now,
        ) {
            *TUN_COMEBACK_AT.write() = Some(now);
            logging!(
                info,
                Type::Config,
                "Auto config: the virtual adapter turned off by \"Continue with Sidecar\" can be turned on now; reconciling to turn it back on"
            );
            reconcile_logged().await;
        }
        return;
    }
    *LIVE.write() = Some(a.clone());
    if remember(&a) {
        notice_proxy_removed().await;
    }

    let floor_changed = prev.as_ref().map(facts_from) != Some(facts_from(&a));
    let auto_changed =
        prev.as_ref().map(|p| (&p.subscription, &p.tun, &p.node)) != Some((&a.subscription, &a.tun, &a.node));
    let refreshed =
        verified_refresh(&a).is_some_and(|new| prev.as_ref().and_then(verified_refresh).is_none_or(|old| new > old));
    if auto_changed || refreshed {
        reconcile_logged().await;
    }
    if floor_changed {
        reload_soon();
    }
}

// ---- 重载 ----

static RELOAD_QUEUED: AtomicBool = AtomicBool::new(false);
static LAST_RELOAD: RwLock<Option<Instant>> = RwLock::new(None);
/// 连着几次重载没成（内核没收、出错）：越往后隔得越久再试，最多 1 分钟一次（审查中 1：不能留着旧的在家规则不管）。
static RELOAD_FAILS: AtomicU32 = AtomicU32::new(0);
/// 这次运行里合进过保底层的在家名字（guard::strip 用）。
static HOME_SEEN: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

/// 第 fails 次失败以后隔多久再试：5、10、20、40、60、60……秒；没失败过不额外等。
pub fn retry_delay(fails: u32) -> Duration {
    if fails == 0 {
        return Duration::ZERO;
    }
    let secs = 5u64.saturating_mul(1u64 << (fails - 1).min(6));
    Duration::from_secs(secs.min(60))
}

/// 事实变了：几秒内重载一次内核，清 mihomo 的 DNS 缓存，系统代理开着就重设绕过列表。
pub(super) fn reload_queued() -> bool {
    RELOAD_QUEUED.load(Ordering::SeqCst)
}

fn reload_soon() {
    if RELOAD_QUEUED.swap(true, Ordering::SeqCst) {
        return;
    }
    AsyncHandler::spawn(|| async {
        let gap = LAST_RELOAD
            .read()
            .map_or(Duration::ZERO, |t| RELOAD_GAP.saturating_sub(t.elapsed()));
        let wait = gap.max(retry_delay(RELOAD_FAILS.load(Ordering::Relaxed)));
        tokio::time::sleep(wait).await;
        while super::core_liveness::waiting() && !handle::Handle::global().is_exiting() {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        RELOAD_QUEUED.store(false, Ordering::SeqCst);
        *LAST_RELOAD.write() = Some(Instant::now());
        reload_now().await;
    });
}

async fn reload_now() {
    match CoreManager::global().update_config_forced().await {
        Ok(outcome) if outcome.is_valid() => {
            RELOAD_FAILS.store(0, Ordering::Relaxed);
            logging!(info, Type::Config, "Intranet floor facts changed; reloaded the core");
        }
        // 上游正在换配置（订阅更新、切订阅撞在一起，z8-mac 里碰到过）：过一会儿再来，不丢
        Ok(ValidationOutcome::Busy) => {
            logging!(
                info,
                Type::Config,
                "The core is switching config; reloading again in a few seconds"
            );
            reload_soon();
            return;
        }
        // App 正在退出（上游有意不换）：不算没收，也不去换保底层
        Ok(ValidationOutcome::Skipped { .. }) => return,
        // 整份合出来内核不收（多半是订阅本身坏了：上游下订阅校验不过也把文件留在盘上）：内核里还是上一份，
        // 带着旧的在家名字。在那份上换成现在的保底层，订阅的事等它自己好（审查中 1）
        Ok(outcome) => {
            let outcome = mask_err(&outcome.to_string());
            match refloor_running().await {
                Ok(o) if o.is_valid() => {
                    RELOAD_FAILS.store(0, Ordering::Relaxed);
                    logging!(
                        warn,
                        Type::Config,
                        "Intranet floor facts changed; the core rejected the full config ({outcome}), so the floor was replaced in the running config"
                    );
                }
                other => {
                    let n = RELOAD_FAILS.fetch_add(1, Ordering::Relaxed) + 1;
                    let why = match other {
                        Ok(o) => mask_err(&o.to_string()),
                        Err(e) => mask_err(&format!("{e:#}")),
                    };
                    logging!(
                        warn,
                        Type::Config,
                        "Intranet floor facts changed; the core rejected the full config ({outcome}) and replacing the floor also failed ({why}); retrying in {} s",
                        retry_delay(n).as_secs()
                    );
                    reload_soon();
                    return;
                }
            }
        }
        Err(e) if super::core_liveness::exhausted(&e) => return,
        Err(e) => {
            let n = RELOAD_FAILS.fetch_add(1, Ordering::Relaxed) + 1;
            logging!(
                warn,
                Type::Config,
                "Intranet floor facts changed; reloading the core failed, retrying in {} s: {}",
                retry_delay(n).as_secs(),
                mask_err(&format!("{e:#}"))
            );
            reload_soon();
            return;
        }
    }
    drop_cached_answers(handle::Handle::mihomo()).await;
    let sysproxy_on = Config::verge().await.latest_arc().enable_system_proxy.unwrap_or(false);
    if sysproxy_on && let Err(e) = crate::core::proxy_control::apply().await {
        logging!(
            warn,
            Type::Config,
            "Resetting the system proxy bypass list failed: {e:#}"
        );
    }
}

/// 不清 fake-ip 池：清了内核从头再分，别的程序手里的旧虚拟 IP 会连到别的网站。
async fn drop_cached_answers(mihomo: &tauri_plugin_mihomo::Mihomo) {
    if let Err(e) = mihomo.flush_dns().await {
        logging!(info, Type::Config, "Flushing the mihomo DNS cache failed: {e}");
    }
}

/// 在内核正在用的那份（上次收下的）上换成现在的保底层，经上游的 update_runtime_config 校验了再推（审查中 1）。
async fn refloor_running() -> Result<ValidationOutcome> {
    let f = facts().context("no facts from moonsaged yet")?;
    // 整份合成可能在走到 apply_floor 之前就失败（订阅文件读不成 YAML），这次要写进去的在家名字也记上，
    // 不然以后出门 strip 不掉它们
    let seen = {
        let mut seen = HOME_SEEN.write();
        seen.extend(f.home_names.keys().cloned());
        seen.clone()
    };
    CoreManager::global()
        .update_runtime_config(move |rt| {
            if let Some(c) = rt.config.take() {
                rt.config = Some(guard::refloor(c, &f, &seen));
            }
        })
        .await
}

// ---- 对账 ----

static RECONCILE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static LAST_SUB_REFRESH: RwLock<Option<f64>> = RwLock::new(None);
static LAST_FAIL: RwLock<Option<Instant>> = RwLock::new(None);

async fn retry_if_due() {
    let due = LAST_FAIL.read().is_some_and(|t| t.elapsed() >= RETRY_GAP);
    if due && !super::core_liveness::waiting() {
        reconcile_logged().await;
    }
}

async fn reconcile_logged() {
    if super::core_liveness::waiting() {
        *LAST_FAIL.write() = Some(Instant::now());
        return;
    }
    match reconcile().await {
        Ok(()) => *LAST_FAIL.write() = None,
        Err(e) => {
            *LAST_FAIL.write() = Some(Instant::now());
            // 下订阅的错带着订阅地址（有令牌）：掩掉再记（决定 1）
            let e = mask_err(&format!("{e:#}"));
            logging!(
                warn,
                Type::Config,
                "Auto config reconcile failed, retrying in 1 minute: {e}"
            );
        }
    }
}

/// 订阅项的名字。
pub fn subscription_name(node: &str) -> String {
    format!("MoonSage · {node}")
}

/// 档案 tun 段 → Verge 自己 config.yaml 里的 tun（去掉 enable：开关在 verge.yaml）。
pub fn tun_for_verge(tun: &serde_json::Value) -> Option<Mapping> {
    let mut m: Mapping = serde_json::from_value(tun.clone()).ok()?;
    m.remove("enable");
    Some(m)
}

/// 对账要做的几步（纯判断，表驱动测试；第一节 7「对账」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// 当前订阅换回本机订阅
    SwitchCurrent,
    /// 虚拟网卡参数照档案写
    WriteTun,
    /// 开虚拟网卡
    EnableTun,
    /// 要开虚拟网卡，可特权服务没装（开了上游也会马上关回去）：不开，设置块写原因
    TunUnavailable,
}

/// current_is_ours：当前订阅是不是本机订阅；tun_same：档案有 tun 段时，Verge 自己存的和它一样不一样（没有 tun 段是 None）；
/// tun_on：虚拟网卡开关开没开；tun_capable：上游说现在开得了（特权服务可用或以管理员跑）。
pub fn reconcile_steps(current_is_ours: bool, tun_same: Option<bool>, tun_on: bool, tun_capable: bool) -> Vec<Step> {
    let mut out = Vec::new();
    if !current_is_ours {
        out.push(Step::SwitchCurrent);
    }
    if let Some(same) = tun_same {
        if !same {
            out.push(Step::WriteTun);
        }
        if !tun_on {
            out.push(if tun_capable {
                Step::EnableTun
            } else {
                Step::TunUnavailable
            });
        }
    }
    out
}

/// 现在开得了虚拟网卡（上游托盘也看这个）。
pub fn tun_capable() -> bool {
    crate::core::runstate::RUN_STATE.state().tun_capable()
}

static TUN_UNAVAILABLE_LOGGED: AtomicBool = AtomicBool::new(false);

/// 上一次为「Sidecar 关掉的虚拟网卡现在开得了」对账的时候（92b）。
static TUN_COMEBACK_AT: RwLock<Option<Instant>> = RwLock::new(None);

/// 虚拟网卡是上游「继续使用 Sidecar」那条路关的（109）：只开回这样关的，用户自己关的不开。开回来（看到开关开着）就清。
static SIDECAR_TUN_OFF: AtomicBool = AtomicBool::new(false);

/// 上游 continue_with_sidecar 关掉虚拟网卡以后调（109）。
pub fn note_sidecar_tun_off() {
    SIDECAR_TUN_OFF.store(true, Ordering::Relaxed);
    logging!(
        info,
        Type::Config,
        "Auto config: noted the virtual adapter was turned off by \"Continue with Sidecar\"; turning it on when the service is back"
    );
}

/// 虚拟网卡是「继续使用 Sidecar」关的（marked）、自动配置要它（档案里有 tun）、现在开得了、开关却是关的：
/// 要对一次账把它开回来。同一件事 60 秒最多试一次（别的 mihomo 的虚拟网卡开着时开会被拒，别每 2 秒报一次）。
pub fn tun_comeback_due(
    marked: bool,
    wants_tun: bool,
    tun_on: bool,
    capable: bool,
    last_try: Option<Instant>,
    now: Instant,
) -> bool {
    marked
        && wants_tun
        && !tun_on
        && capable
        && last_try.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(60))
}

/// 自动配置下把四样照档案改回来；有改动才重载（改动各自走上游的路，路上会重载）。
pub async fn reconcile() -> Result<()> {
    let _one = RECONCILE.lock().await;
    if !auto_on() {
        return Ok(());
    }
    let Some(a) = live() else {
        return Ok(()); // 没问到 moonsaged：只拿存下的事实保底，不改订阅
    };
    if a.subscription.is_empty() {
        return Ok(());
    }
    let previous = *LAST_SUB_REFRESH.read();
    let uid = if let Some(stamp) = verified_refresh(&a).filter(|stamp| previous.is_none_or(|last| *stamp >= last)) {
        let (uid, created) = ensure_subscription(&a).await?;
        if previous.is_none_or(|last| stamp > last) || created {
            *LAST_SUB_REFRESH.write() = Some(stamp);
            if !created {
                let _ = refresh_subscription(&uid, &a.subscription, false).await;
            }
        }
        uid
    } else {
        // A failed profile refresh must not interrupt use of the saved subscription.
        let Some(uid) = settings::get().subscription_uid else {
            return Ok(());
        };
        if Config::profiles().await.latest_arc().get_item(&uid).is_err() {
            return Ok(());
        }
        uid
    };

    let current = Config::profiles().await.latest_arc().current.clone();
    let want = a.tun.as_ref().and_then(tun_for_verge);
    let have = Config::clash().await.latest_arc().0.get("tun").cloned();
    let tun_same = want.as_ref().map(|w| have.as_ref() == Some(&Value::Mapping(w.clone())));
    let tun_on = Config::verge().await.latest_arc().enable_tun_mode == Some(true);
    for step in reconcile_steps(
        current.as_deref() == Some(uid.as_str()),
        tun_same,
        tun_on,
        tun_capable(),
    ) {
        match step {
            Step::SwitchCurrent => {
                logging!(
                    info,
                    Type::Config,
                    "Auto config: switching the current profile back to this device's subscription"
                );
                crate::cmd::patch_profiles_config(ProfileSelection {
                    current: Some(uid.as_str().into()),
                })
                .await
                .map_err(|e| {
                    anyhow::anyhow!(Text::with("moonsage.autocfg.err.switchBack", "error", e.to_string()).render())
                })?;
            }
            Step::WriteTun => {
                logging!(
                    info,
                    Type::Config,
                    "Auto config: writing the virtual adapter settings from the profile"
                );
                let mut patch = Mapping::new();
                patch.insert("tun".into(), Value::Mapping(want.clone().unwrap_or_default()));
                crate::feat::patch_clash(&patch)
                    .await
                    .with_context(|| Text::plain("moonsage.autocfg.err.writeTun").render())?;
            }
            Step::EnableTun => {
                TUN_UNAVAILABLE_LOGGED.store(false, Ordering::Relaxed);
                logging!(info, Type::Config, "Auto config: turning on the virtual adapter");
                let patch = IVerge {
                    enable_tun_mode: Some(true),
                    ..IVerge::default()
                };
                crate::feat::patch_verge(&patch, false)
                    .await
                    .with_context(|| Text::plain("moonsage.autocfg.err.enableTun").render())?;
            }
            Step::TunUnavailable => {
                if !TUN_UNAVAILABLE_LOGGED.swap(true, Ordering::Relaxed) {
                    logging!(
                        info,
                        Type::Config,
                        "Auto config: the privileged service is unavailable; not turning on the virtual adapter until it is installed"
                    );
                }
            }
        }
    }
    Ok(())
}

/// 本机订阅这一项要怎么办（纯判断，表驱动测试）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubPlan {
    /// 没有：下订阅、建一项
    Create,
    /// 地址、名字、间隔都对
    Keep,
    /// 有，要改：哪几样不对
    Patch { url: bool, name: bool, interval: bool },
}

pub fn subscription_plan(item: Option<&PrfItem>, url: &str, name: &str) -> SubPlan {
    let Some(item) = item else {
        return SubPlan::Create;
    };
    let opt = item.option.as_ref();
    let interval = opt.and_then(|o| o.update_interval) != Some(UPDATE_INTERVAL)
        || opt.and_then(|o| o.allow_auto_update) == Some(false);
    let url = item.url.as_deref() != Some(url);
    let name = item.name.as_deref() != Some(name);
    if url || name || interval {
        SubPlan::Patch { url, name, interval }
    } else {
        SubPlan::Keep
    }
}

/// 本机订阅：不在就建，在就把地址、名字、间隔改对。返回 uid。
async fn ensure_subscription(a: &AppFacts) -> Result<(String, bool)> {
    let name: smartstring::alias::String = subscription_name(&a.node).into();
    let ours = settings::get().subscription_uid;
    let item = {
        let profiles = Config::profiles().await.latest_arc();
        ours.as_deref().and_then(|uid| profiles.get_item(uid).ok().cloned())
    };
    let opt = |old: Option<&PrfOption>| PrfOption {
        update_interval: Some(UPDATE_INTERVAL),
        allow_auto_update: Some(true),
        ..old.cloned().unwrap_or_default()
    };
    match (subscription_plan(item.as_ref(), &a.subscription, &name), ours, item) {
        (SubPlan::Keep, Some(uid), _) => Ok((uid, false)),
        (SubPlan::Patch { url, name: n, interval }, Some(uid), Some(item)) => {
            logging!(
                info,
                Type::Config,
                "Auto config: updating this device's subscription from the profile (url {url}, name {n}, interval {interval})"
            );
            let patch = PrfItem {
                url: Some(a.subscription.as_str().into()),
                name: Some(name),
                option: Some(opt(item.option.as_ref())),
                ..PrfItem::default()
            };
            profiles_patch_item_safe(&uid, &patch).await?;
            profiles_save_file_safe().await?;
            Timer::global().refresh().await?;
            Ok((uid, false))
        }
        _ => {
            logging!(
                info,
                Type::Config,
                "Auto config: creating this device's subscription ({name})"
            );
            let mut item = PrfItem::from_url(&a.subscription, Some(&name), None, Some(&opt(None)))
                .await
                .with_context(|| Text::plain("moonsage.autocfg.err.download").render())?;
            profiles_append_item_safe(&mut item).await?;
            profiles_save_file_safe().await?;
            Timer::global().refresh().await?;
            let uid = item
                .uid
                .clone()
                .with_context(|| Text::plain("moonsage.autocfg.err.noUid").render())?;
            settings::update(|s| s.subscription_uid = Some(uid.to_string()))?;
            handle::Handle::notify_profile_changed(&uid);
            Ok((uid.to_string(), true))
        }
    }
}

/// 本机订阅上一次下失败的时刻（毫秒）；下成了清掉。订阅卡上写「上次更新失败，用的是 hh:mm 那份」（设计 6.5）。
static SUB_FAILED_AT: RwLock<Option<f64>> = RwLock::new(None);

pub fn subscription_failed_at() -> Option<f64> {
    *SUB_FAILED_AT.read()
}

fn verified_refresh(a: &AppFacts) -> Option<f64> {
    a.profile_refreshed
        .filter(|_| a.profile_verified && !a.subscription.is_empty())
}

/// A manual update must confirm a fresh profile before accessing the managed subscription.
pub async fn refresh_managed(uid: &str) -> Result<()> {
    let _one = RECONCILE.lock().await;
    let a = super::refresh::verified_facts().await?;
    let stamp = verified_refresh(&a).context(Text::plain("moonsage.autocfg.err.profileNotVerified").render())?;
    {
        let profiles = Config::profiles().await.latest_arc();
        profiles.get_item(uid)?;
    }
    let (current, _) = ensure_subscription(&a).await?;
    if current != uid {
        anyhow::bail!(Text::plain("moonsage.autocfg.err.noUid").render());
    }
    *LAST_SUB_REFRESH.write() = Some(stamp);
    refresh_subscription(uid, &a.subscription, true).await
}

async fn refresh_subscription(uid: &str, url: &str, manual: bool) -> Result<()> {
    let uid: smartstring::alias::String = uid.into();
    let before = profile_digest(&uid).await;
    let result = crate::feat::update_profile(&uid, None, manual, Some(url)).await;
    // 上游不是手动点的更新会被重载的防抖跳过（刚因为事实变了重载过时，z8-mac 里碰到过）：内容变了就自己再重载一次
    if before.is_some() && profile_digest(&uid).await != before {
        logging!(
            info,
            Type::Config,
            "This device's subscription content changed; reloading the core"
        );
        reload_soon();
    }
    *SUB_FAILED_AT.write() = result.is_err().then(|| chrono::Utc::now().timestamp_millis() as f64);
    if let Err(e) = &result {
        let e = mask_err(&format!("{e:#}"));
        logging!(
            info,
            Type::Config,
            "Updating this device's subscription after the profile refresh failed; keeping the previous one: {e}"
        );
    }
    result
}

/// 订阅文件内容的摘要（feat::update_profile 比更新前后用：内容没变不重载）。
pub async fn profile_digest(uid: &str) -> Option<[u8; 32]> {
    let file = Config::profiles().await.latest_arc().get_item(uid).ok()?.file.clone()?;
    let path = crate::utils::dirs::app_profiles_dir().ok()?.join(file.as_str());
    let b = tokio::fs::read(path).await.ok()?;
    Some(Sha256::digest(&b).into())
}

/// 设置页的开关（第一节 8）。切换不重启内核，用上游的热加载。
pub async fn set_auto(on: bool) -> Result<()> {
    settings::update(|s| s.auto_config = on)?;
    logging!(
        info,
        Type::Config,
        "Auto config: {}",
        if on { "on" } else { "off (manual config)" }
    );
    if on {
        reconcile().await?;
    }
    // Merge、Script、DNS 覆写参不参与合成跟着变：重合成一次
    CoreManager::global().update_config_forced().await?;
    Ok(())
}

/// 恢复备份以后：整份 profiles、verge、config 换了，马上对账。
pub fn after_restore() {
    AsyncHandler::spawn(|| async { reconcile_logged().await });
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    // 92b、109：「继续使用 Sidecar」关掉的虚拟网卡，服务回来以后开回来；用户自己关的不开；60 秒最多试一次
    #[test]
    fn tun_comes_back_after_sidecar() {
        let now = Instant::now();
        assert!(tun_comeback_due(true, true, false, true, None, now), "Sidecar 关的：开");
        assert!(
            !tun_comeback_due(false, true, false, true, None, now),
            "用户自己关的（没记标记）：不开"
        );
        assert!(
            !tun_comeback_due(true, false, false, true, None, now),
            "档案里没有虚拟网卡：不开"
        );
        assert!(!tun_comeback_due(true, true, true, true, None, now), "开着：不动");
        assert!(
            !tun_comeback_due(true, true, false, false, None, now),
            "还开不了（没有服务）：等"
        );
        let then = now.checked_sub(Duration::from_secs(10)).unwrap();
        assert!(
            !tun_comeback_due(true, true, false, true, Some(then), now),
            "10 秒前刚试过：不再试"
        );
        let long = now.checked_sub(Duration::from_secs(61)).unwrap();
        assert!(tun_comeback_due(true, true, false, true, Some(long), now));
    }

    // 清了虚拟 IP 池，内核从头再分：别的程序手里的旧虚拟 IP 会连到别的网站（证书主机名不匹配）
    #[tokio::test]
    async fn a_reload_keeps_the_fake_ips_programs_already_hold() {
        use std::io::{Read as _, Write as _};
        use tauri_plugin_mihomo::{Mihomo, MihomoContext, models::Protocol};

        let core = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = core.local_addr().unwrap().port();
        let (asked, requests) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for mut conn in core.incoming().flatten() {
                let mut buf = [0; 1024];
                let n = conn.read(&mut buf).unwrap_or(0);
                let line = String::from_utf8_lossy(&buf[..n])
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                let _ = asked.send(line);
                let _ = conn.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
            }
        });
        let client = MihomoContext::build_client(&Protocol::Http, None).unwrap();
        let host = Some("127.0.0.1".into());
        let mihomo = Mihomo::new(MihomoContext::new(
            Protocol::Http,
            host,
            Some(port),
            None,
            None,
            Duration::from_secs(5),
            client,
        ));

        drop_cached_answers(&mihomo).await;

        let requests: Vec<_> = requests.try_iter().collect();
        assert_eq!(requests, ["POST /cache/dns/flush HTTP/1.1"]);
    }

    // 第一节 7 那张表，验收题 A3：自动配置下每个拦的入口回「锁住」，手动配置下放行
    #[test]
    fn decide_table() {
        let ours = Some("R-ours");
        let cases: [(Action<'_>, bool); 14] = [
            (Action::ImportProfile, true),
            (Action::CreateProfile, true),
            (Action::SaveProfileFile, true),
            (Action::PatchTun, true),
            (Action::TurnOffTun, true),
            (Action::EnableDnsOverride, true),
            (Action::DeleteProfile("R-ours"), true),
            (Action::DeleteProfile("R-other"), false),
            (
                Action::PatchProfile {
                    uid: "R-ours",
                    settings: true,
                },
                true,
            ),
            (
                Action::PatchProfile {
                    uid: "R-ours",
                    settings: false,
                },
                false,
            ), // 只记选中的节点
            (
                Action::PatchProfile {
                    uid: "R-other",
                    settings: true,
                },
                false,
            ),
            (Action::SwitchProfile("R-ours"), false),
            (Action::SwitchProfile("R-other"), true),
            (Action::SwitchProfile(""), true),
        ];
        for (a, locked) in cases {
            assert_eq!(decide(true, ours, a).is_err(), locked, "自动配置下 {a:?}");
            assert_eq!(decide(false, ours, a), Ok(()), "手动配置下 {a:?}");
        }
        assert_eq!(decide(true, ours, Action::PatchTun), Err(LOCKED));
        // 还没建本机订阅：换哪份都锁（对账会建、换过去）
        assert!(decide(true, None, Action::SwitchProfile("R-any")).is_err());
    }

    /// 当前是不是本机订阅、tun 一样不一样、开没开、开得了开不了
    type Facts4 = (bool, Option<bool>, bool, bool);

    // 审查中 1：问到的那份超过时效、问不到时，在家名字作废
    #[test]
    fn stale_or_missing_live_drops_home_names() {
        let a = AppFacts {
            interface: "utun4".into(),
            home_names: [("git.moonsage.test".to_string(), "192.168.104.1".to_string())].into(),
            hosts: Some([("git.moonsage.test".to_string(), "10.99.0.3".to_string())].into()),
            ..AppFacts::default()
        };
        let fresh = effective_facts(Some(&a), Some(Duration::from_secs(2)), None).unwrap();
        assert_eq!(fresh.home_names.len(), 1);
        for age in [Some(Duration::from_secs(31)), None] {
            let f = effective_facts(Some(&a), age, None).unwrap();
            assert!(f.home_names.is_empty(), "{age:?}");
            assert_eq!(f.hosts.len(), 1, "别的事实照用");
        }
        let mut cached = Facts {
            iface: "utun4".into(),
            ..Facts::default()
        };
        let got = effective_facts(None, None, Some(cached.clone()));
        if cfg!(target_os = "macos") {
            cached.iface.clear();
        }
        assert_eq!(got, Some(cached));
        assert_eq!(effective_facts(None, None, None), None);
    }

    // 审查中 1：重载没成要退避重试
    #[test]
    fn retry_delay_backs_off_to_a_minute() {
        let secs: Vec<u64> = (0..8).map(|n| retry_delay(n).as_secs()).collect();
        assert_eq!(secs, [0, 5, 10, 20, 40, 60, 60, 60]);
        assert_eq!(retry_delay(u32::MAX).as_secs(), 60);
    }

    // 审查低 4：内网那几项在最前，截长时截掉的是后面的
    #[test]
    fn bypass_extras_go_first() {
        let extra = ["git.moonsage.test".to_string(), "10.99.0.0/24".to_string()];
        assert_eq!(
            join_bypass(&extra, "127.0.0.1,a.test", ","),
            "git.moonsage.test,10.99.0.0/24,127.0.0.1,a.test"
        );
        assert_eq!(join_bypass(&extra, "", ","), "git.moonsage.test,10.99.0.0/24");
        assert_eq!(join_bypass(&[], "127.0.0.1", ","), "127.0.0.1");
    }

    // 验收题 A4：对账的几步
    #[test]
    fn reconcile_steps_table() {
        use Step::{EnableTun, SwitchCurrent, TunUnavailable, WriteTun};
        let cases: [(Facts4, &[Step]); 7] = [
            ((true, Some(true), true, true), &[]), // 都对：什么都不做，不触发重载
            ((false, Some(true), true, true), &[SwitchCurrent]),
            ((true, Some(false), true, true), &[WriteTun]),
            ((true, Some(true), false, true), &[EnableTun]),
            ((false, Some(false), false, true), &[SwitchCurrent, WriteTun, EnableTun]),
            ((true, Some(true), false, false), &[TunUnavailable]), // 服务没装：不开，免得和上游来回打架
            ((false, None, false, true), &[SwitchCurrent]),        // 档案里没有 tun 段：虚拟网卡不管
        ];
        for ((cur, same, on, capable), want) in cases {
            assert_eq!(
                reconcile_steps(cur, same, on, capable),
                want,
                "{cur} {same:?} {on} {capable}"
            );
        }
    }

    // 验收题 A5：本机订阅这一项
    #[test]
    fn subscription_plan_table() {
        let item = |url: &str, name: &str, interval: Option<u64>, auto: Option<bool>| PrfItem {
            url: Some(url.into()),
            name: Some(name.into()),
            option: Some(PrfOption {
                update_interval: interval,
                allow_auto_update: auto,
                ..PrfOption::default()
            }),
            ..PrfItem::default()
        };
        let (u, n) = ("http://10.99.0.1:8080/t/clash-x.yaml", "MoonSage · x");
        assert_eq!(subscription_plan(None, u, n), SubPlan::Create);
        assert_eq!(
            subscription_plan(Some(&item(u, n, Some(0), Some(true))), u, n),
            SubPlan::Keep
        );
        assert_eq!(subscription_plan(Some(&item(u, n, Some(0), None)), u, n), SubPlan::Keep);
        // 换了令牌：改同一项的地址
        assert_eq!(
            subscription_plan(
                Some(&item("http://10.99.0.1:8080/old/clash-x.yaml", n, Some(0), None)),
                u,
                n
            ),
            SubPlan::Patch {
                url: true,
                name: false,
                interval: false
            }
        );
        // 上游的一次性迁移把间隔抬到 1440：改回 0
        assert_eq!(
            subscription_plan(Some(&item(u, n, Some(1440), None)), u, n),
            SubPlan::Patch {
                url: false,
                name: false,
                interval: true
            }
        );
        // 被关了自动更新、节点改名
        assert_eq!(
            subscription_plan(Some(&item(u, "MoonSage · old", Some(0), Some(false))), u, n),
            SubPlan::Patch {
                url: false,
                name: true,
                interval: true
            }
        );
    }

    #[test]
    fn first_tier_keeps_facts_and_releases_subscription_controls() {
        let a = AppFacts {
            awg_cidrs: vec!["10.99.0.0/24".into()],
            hosts: Some([("hub.example.com".into(), "10.99.0.1".into())].into()),
            ..AppFacts::default()
        };
        let s = settings::Settings {
            facts: Some(cached(&a)),
            ..settings::Settings::default()
        };
        assert!(!auto_active(&s));
        assert!(decide(auto_active(&s), Some("old"), Action::ImportProfile).is_ok());
        assert!(decide(auto_active(&s), Some("old"), Action::PatchTun).is_ok());
        let config = guard::apply(Mapping::new(), s.facts.as_ref());
        assert!(guard::has_outbound(&config));
    }

    #[test]
    fn only_authenticated_refreshes_authorize_a_subscription_download() {
        let mut a = AppFacts {
            subscription: "https://example.com/sub".into(),
            profile_refreshed: Some(100.0),
            ..AppFacts::default()
        };
        assert_eq!(verified_refresh(&a), None);
        a.profile_verified = true;
        assert_eq!(verified_refresh(&a), Some(100.0));
        a.subscription.clear();
        assert_eq!(verified_refresh(&a), None);
    }

    #[test]
    fn tun_for_verge_drops_enable_only() {
        let t = serde_json::json!({"enable": true, "stack": "mixed", "route-exclude-address": ["10.99.0.0/24"]});
        let m = tun_for_verge(&t).unwrap();
        assert!(m.get("enable").is_none());
        assert_eq!(m.get("stack"), Some(&Value::from("mixed")));
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn cached_facts_drop_home_names() {
        let a = AppFacts {
            interface: "utun4".into(),
            home_names: [("git.moonsage.test".to_string(), "192.168.104.1".to_string())].into(),
            hosts: Some([("git.moonsage.test".to_string(), "10.99.0.3".to_string())].into()),
            ..AppFacts::default()
        };
        assert!(cached(&a).home_names.is_empty());
        assert_eq!(cached(&a).hosts.len(), 1);
        assert_eq!(facts_from(&a).home_names.len(), 1);
    }

    // 决定 1：下订阅的错带着订阅地址（有令牌），记日志前掩掉（z8-mac 里看到过整串地址进了日志）
    #[test]
    fn subscription_url_is_masked_in_logged_errors() {
        let tok = "ab".repeat(32);
        let e = format!(
            "下本机订阅: error sending request for url (http://10.99.0.1:8080/{tok}/clash-x.yaml): No route to host"
        );
        assert!(!mask_err(&e).contains(&tok), "{}", mask_err(&e));
    }

    #[test]
    fn subscription_item_name() {
        assert_eq!(subscription_name("z8d-test"), "MoonSage · z8d-test");
    }

    // ---- 结构测试（验收题 A3、A14）：合上游时新加的写入口、挪了位置的保底层会红 ----

    fn src(rel: &str) -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel))
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
    }

    /// 文件里的 Tauri 命令名。
    fn commands(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut armed = false;
        for line in text.lines() {
            if line.trim() == "#[tauri::command]" {
                armed = true;
            } else if armed && let Some(rest) = line.trim().strip_prefix("pub ") {
                let rest = rest.trim_start_matches("async ");
                if let Some(name) = rest.strip_prefix("fn ").and_then(|r| r.split('(').next()) {
                    out.push(name.to_string());
                    armed = false;
                }
            }
        }
        out
    }

    /// 一个函数的正文（到下一行单独的「}」）。
    fn body<'a>(text: &'a str, name: &str) -> &'a str {
        let start = text
            .find(&format!("fn {name}("))
            .unwrap_or_else(|| panic!("找不到 fn {name}"));
        let rest = &text[start..];
        &rest[..rest.find("\n}\n").map_or(rest.len(), |i| i + 3)]
    }

    #[test]
    fn every_writer_command_is_in_the_lock_table() {
        // 文件 → (拦的, 不拦的)；第一节 7 那张表
        let table: [(&str, &[&str], &[&str]); 6] = [
            (
                "cmd/profile.rs",
                &[
                    "import_profile",
                    "create_profile",
                    "delete_profile",
                    "patch_profiles_config",
                    "patch_profile",
                ],
                &[
                    "get_profiles",
                    "enhance_profiles",
                    "reorder_profile",
                    "update_profile",
                    "view_profile",
                    "read_profile_file",
                    "get_next_update_time",
                ],
            ),
            (
                "cmd/clash.rs",
                &["patch_clash_config", "set_dns_override", "apply_dns_config"],
                &[
                    "copy_clash_env",
                    "get_clash_info",
                    "patch_clash_mode",
                    "get_clash_mode",
                    "change_clash_core",
                    "restart_core",
                    "upgrade_clash_core",
                    "test_delay",
                    "save_dns_config",
                    "take_dns_override_notice",
                    "get_dns_config_content",
                    "validate_dns_config",
                    "get_clash_logs",
                ],
            ),
            ("cmd/verge.rs", &["patch_verge_config"], &["get_verge_config"]),
            ("cmd/save_profile.rs", &["save_profile_file"], &[]),
            (
                "cmd/backup.rs",
                &[],
                &[
                    "create_local_backup",
                    "list_local_backup",
                    "delete_local_backup",
                    "restore_local_backup",
                    "import_local_backup",
                    "export_local_backup",
                ],
            ),
            (
                "cmd/webdav.rs",
                &[],
                &[
                    "save_webdav_config",
                    "create_webdav_backup",
                    "list_webdav_backup",
                    "delete_webdav_backup",
                    "restore_webdav_backup",
                ],
            ),
        ];
        for (file, locked, open) in table {
            let text = src(file);
            let mut got = commands(&text);
            got.sort();
            let mut want: Vec<String> = locked.iter().chain(open.iter()).map(|s| (*s).to_string()).collect();
            want.sort();
            assert_eq!(
                got, want,
                "{file} 的命令变了：新加的定拦不拦，写进这张表和 Z8d 方案第一节 7"
            );
            for name in locked {
                assert!(
                    body(&text, name).contains("moonsage_locked("),
                    "{file} 的 {name} 要调 moonsage_locked"
                );
            }
        }
        // 没有界面的入口，和恢复备份后对账
        for (file, name, call) in [
            ("feat/proxy.rs", "toggle_tun_mode", "check_and_notice("),
            ("feat/profile.rs", "toggle_proxy_profile", "check_and_notice("),
            ("utils/resolve/scheme.rs", "import_subscription", "check_and_notice("),
            ("cmd/backup.rs", "restore_local_backup", "after_restore()"),
            ("cmd/webdav.rs", "restore_webdav_backup", "after_restore()"),
        ] {
            assert!(body(&src(file), name).contains(call), "{file} 的 {name} 要调 {call}");
        }
    }

    #[test]
    fn floor_runs_after_enforce_and_before_cleanup() {
        let text = src("enhance/mod.rs");
        let f = body(&text, "enhance");
        let pos = |s: &str| f.find(s).unwrap_or_else(|| panic!("enhance 里没有 {s}"));
        assert!(pos("authoritative.enforce(config)") < pos("autocfg::apply_floor(config)"));
        assert!(pos("autocfg::apply_floor(config)") < pos("cleanup_proxy_groups(config)"));
    }

    // 审查中 2：启动校验不过、退到上游默认最小配置那条路也带保底层
    #[test]
    fn default_config_path_also_gets_the_floor() {
        let text = src("core/manager/config.rs");
        assert!(body(&text, "use_default_config").contains("autocfg::apply_floor("));
    }

    // 审查中 1：整份合出来内核不收时，在内核正在用的那份上换保底层，不留着旧的在家规则
    #[test]
    fn rejected_reload_refloors_the_running_config() {
        let text = src("moonsage/autocfg.rs");
        let r = body(&text, "refloor_running");
        assert!(r.contains("update_runtime_config("), "{r}");
        assert!(r.contains("guard::refloor("), "{r}");
        assert!(r.contains("HOME_SEEN.write()"), "{r}");
        let n = body(&text, "reload_now");
        assert!(n.contains("refloor_running()"));
        assert!(n.contains("ValidationOutcome::Skipped"), "退出时不换保底层");
        assert!(body(&text, "apply_floor").contains("HOME_SEEN"));
    }

    #[test]
    fn outbound_name_only_in_moonsage_module() {
        fn walk(dir: &Path, hits: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    if !p.ends_with("moonsage") {
                        walk(&p, hits);
                    }
                } else if p.extension().is_some_and(|x| x == "rs")
                    && std::fs::read_to_string(&p)
                        .unwrap_or_default()
                        .contains(guard::OUTBOUND)
                {
                    hits.push(p.display().to_string());
                }
            }
        }
        let mut hits = Vec::new();
        walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut hits);
        assert!(hits.is_empty(), "「{}」只许在 moonsage/ 里：{hits:?}", guard::OUTBOUND);
    }
}
