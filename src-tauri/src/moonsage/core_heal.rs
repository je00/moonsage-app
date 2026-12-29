// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加

use super::{autocfg::retry_delay, reattach};
use crate::{
    AsyncHandler,
    config::Config,
    core::{
        CoreManager,
        handle::Handle,
        manager::{CoreFailure, RunningMode},
        notify::NoticeStatus,
        runstate::{RUN_STATE, RunState, RunStateEnv, RunStateStore, ServiceHealth},
        service::ServiceStartRefusal,
    },
};
use clash_verge_service_ipc::ServiceErrorCode;
use parking_lot::Mutex;
use std::{sync::LazyLock, time::Duration};

#[derive(Debug, Default)]
pub(crate) struct StartFailures {
    pub(crate) refusal: Option<u16>,
    transient: u8,
}

fn transient(code: u16, message: &str) -> bool {
    code == ServiceErrorCode::CoreStartFailed as u16
        || (code == ServiceErrorCode::OwnerSwitchFailed as u16
            && message.starts_with("Failed to start owner core:")
            && !message.contains("failed to confirm termination"))
}

impl StartFailures {
    pub(crate) fn record(&mut self, code: u16, message: &str) -> bool {
        let start_failed = transient(code, message);
        self.transient = if start_failed {
            self.transient.saturating_add(1)
        } else {
            0
        };
        let permanent = !start_failed && code != ServiceErrorCode::ProxyClearFailed as u16 && code != 408;
        self.refusal = permanent.then_some(code);
        permanent
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    #[cfg(any(windows, test))]
    pub(crate) fn allow_fallback(&self, code: Option<u16>, needs_service: bool) -> bool {
        code.is_none()
            || code == Some(ServiceErrorCode::InvalidInstallLocation as u16)
            || (!needs_service && self.transient >= 3 && matches!(code, Some(1006 | 1013)))
    }
}

fn can_reprobe(state: &RunState, exiting: bool, refused: bool) -> bool {
    matches!(state.health, ServiceHealth::Unavailable(_)) && action(state, exiting, refused) == Action::Try
}

async fn bounded_probe(probe: impl Future<Output = ServiceHealth>) -> Option<ServiceHealth> {
    tokio::time::timeout(Duration::from_secs(5), probe).await.ok()
}

pub(crate) async fn reprobe<E: RunStateEnv>(store: &RunStateStore<E>, exiting: bool) {
    if can_reprobe(&store.state(), exiting, store.start_failures.lock().refusal.is_some()) {
        bounded_probe(store.observe_current_health()).await;
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Stop,
    Skip,
    Try,
}

fn action(state: &RunState, blocked: bool, refused: bool) -> Action {
    if blocked || state.mode != RunningMode::NotRunning || state.sidecar_allowed {
        Action::Stop
    } else if state.pending.is_some() || state.op_in_flight {
        Action::Skip
    } else if refused
        || matches!(
            state.health,
            ServiceHealth::NotInstalled | ServiceHealth::VersionMismatch
        )
    {
        Action::Stop
    } else {
        Action::Try
    }
}

#[derive(Default)]
struct Worker {
    generation: u64,
    failure: Option<u16>,
}

impl Worker {
    fn request(&mut self, code: u16) -> (Option<u64>, bool) {
        let previous = self.failure.replace(code);
        (previous.is_none().then_some(self.generation), previous != Some(code))
    }
    const fn current(&self, ticket: u64) -> bool {
        self.generation == ticket && self.failure.is_some()
    }
    const fn cancel(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.failure = None;
    }
}

static WORKER: LazyLock<Mutex<Worker>> = LazyLock::new(Mutex::default);

pub(crate) fn cancel() {
    WORKER.lock().cancel();
}

pub(crate) fn start_failed(error: &anyhow::Error) {
    let refusal = error.downcast_ref::<ServiceStartRefusal>();
    if refusal.is_none() || refusal.is_some_and(|e| e.code == 408) {
        reattach::retry();
    }
    schedule(refusal.map_or(0, |e| e.code), Some(format!("{error:#}")));
}

pub(crate) fn unavailable() {
    if let ServiceHealth::Unavailable(reason) = RUN_STATE.state().health {
        schedule(0, Some(reason));
    }
}

pub(crate) fn stopped() {
    schedule(0, None);
}

const fn should_notify(changed: bool, has_notice: bool) -> bool {
    changed || !has_notice
}

fn schedule(code: u16, detail: Option<String>) {
    if Handle::global().is_exiting() {
        cancel();
        return;
    }
    let refused = RUN_STATE.start_failures.lock().refusal.is_some();
    if refused && WORKER.lock().failure.is_none() {
        return;
    }
    let (ticket, notify) = WORKER.lock().request(code);
    // A provisional reattach clears the old notice before applying its changed configuration.
    if should_notify(notify, CoreManager::global().get_startup_error().is_some())
        && let Some(message) = detail
    {
        CoreManager::global().record_startup_error(CoreFailure::StartFailed(message));
        Handle::notice(NoticeStatus::CoreStartError, "");
    }
    if refused {
        cancel();
    } else if let Some(ticket) = ticket {
        AsyncHandler::spawn(move || async move {
            retry_loop(|| attempt(ticket)).await;
        });
    }
}

async fn retry_loop<F: Future<Output = Action>>(mut run: impl FnMut() -> F) {
    let mut failures = 1u32;
    loop {
        tokio::time::sleep(retry_delay(failures)).await;
        match run().await {
            Action::Stop => return,
            Action::Skip => {}
            Action::Try => failures = failures.saturating_add(1),
        }
    }
}

fn next(ticket: u64) -> Action {
    if !WORKER.lock().current(ticket) {
        return Action::Stop;
    }
    let state = RUN_STATE.state();
    let blocked = Handle::global().is_exiting()
        || Config::startup_core_block_reason().is_some()
        || super::migrate::hold_core_for_clash_verge();
    let decision = action(&state, blocked, RUN_STATE.start_failures.lock().refusal.is_some());
    let mut worker = WORKER.lock();
    if !worker.current(ticket) {
        return Action::Stop;
    }
    if decision == Action::Stop {
        worker.cancel();
    }
    decision
}

async fn attempt(ticket: u64) -> Action {
    match next(ticket) {
        Action::Try => {}
        other => return other,
    }
    if bounded_probe(RUN_STATE.observe_current_health()).await != Some(ServiceHealth::Ready) {
        return next(ticket);
    }
    let manager = CoreManager::global();
    #[cfg(windows)]
    let _write = Config::lock_config_write().await;
    if !manager.try_start_config_update() {
        return Action::Skip;
    }
    scopeguard::defer! {manager.finish_config_update();}
    let _ = Box::pin(
        manager.start_core_if(|| next(ticket) == Action::Try && RUN_STATE.state().health == ServiceHealth::Ready),
    )
    .await;
    next(ticket)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::runstate::{FakeEnv, PendingAction};
    use std::cell::Cell;

    #[tokio::test(start_paused = true)]
    async fn reprobe_unlocks_startup_only_for_unexplained_unavailability() {
        let store = RunStateStore::new(FakeEnv::new().service_ready());
        store.observe(ServiceHealth::Unavailable("busy".into()));
        let mut state = store.state();
        assert!(can_reprobe(&state, false, false));
        assert!(!can_reprobe(&state, true, false));
        assert!(!can_reprobe(&state, false, true));
        for change in [
            (|s: &mut RunState| s.pending = Some(PendingAction::Install)) as fn(&mut RunState),
            |s| s.op_in_flight = true,
            |s| s.sidecar_allowed = true,
            |s| s.mode = RunningMode::Service,
            |s| s.health = ServiceHealth::Ready,
        ] {
            let mut blocked = state.clone();
            change(&mut blocked);
            assert!(!can_reprobe(&blocked, false, false));
        }
        assert!(bounded_probe(std::future::pending()).await.is_none());
        assert_eq!(state, store.state());
        reprobe(&store, false).await;
        state = store.state();
        assert!(state.service_usable());
    }

    #[test]
    fn windows_only_falls_back_after_three_transient_failures_unless_tun_needs_service() {
        let mut failures = StartFailures::default();
        for n in 1..=4 {
            failures.record(1013, "timeout");
            assert_eq!(failures.allow_fallback(Some(1013), false), n >= 3);
            assert!(!failures.allow_fallback(Some(1013), true));
        }
        failures.record(1010, "clear");
        assert!(!failures.allow_fallback(Some(1010), false));
        failures.record(1006, "Failed to start owner core: timeout");
        assert!(!failures.allow_fallback(Some(1006), false));
        assert!(failures.allow_fallback(Some(1003), true));
        assert!(failures.allow_fallback(None, true));
        assert!(!failures.allow_fallback(Some(408), true));
        failures.record(1003, "location");
        failures.record(1013, "timeout");
        assert_eq!(failures.refusal, None);
        failures.reset();
        assert_eq!(failures.refusal, None);
        assert_eq!(failures.transient, 0);
    }

    #[test]
    fn healing_stops_on_intent_or_permanent_damage_but_waits_out_repair() {
        let store = RunStateStore::new(FakeEnv::new());
        let mut state = store.state();
        state.health = ServiceHealth::Ready;
        assert_eq!(action(&state, false, false), Action::Try);
        assert_eq!(action(&state, true, false), Action::Stop);
        assert_eq!(action(&state, false, true), Action::Stop);
        for change in [
            (|s: &mut RunState| s.sidecar_allowed = true) as fn(&mut RunState),
            |s| s.mode = RunningMode::Sidecar,
            |s| s.mode = RunningMode::Service,
            |s| s.health = ServiceHealth::NotInstalled,
            |s| s.health = ServiceHealth::VersionMismatch,
        ] {
            let mut stopped = state.clone();
            change(&mut stopped);
            assert_eq!(action(&stopped, false, false), Action::Stop);
        }
        state.pending = Some(PendingAction::Reinstall);
        assert_eq!(action(&state, false, false), Action::Skip);
        state.pending = None;
        state.op_in_flight = true;
        assert_eq!(action(&state, false, false), Action::Skip);
        state.op_in_flight = false;
        assert_eq!(action(&state, false, false), Action::Try);
    }

    #[tokio::test(start_paused = true)]
    async fn recovery_has_one_worker_deduplicates_failures_and_cancels_stale_starts() -> anyhow::Result<()> {
        let mut worker = Worker::default();
        let (ticket, notify) = worker.request(1013);
        assert!(notify);
        let Some(ticket) = ticket else {
            return Err(anyhow::anyhow!("no recovery worker"));
        };
        assert_eq!(worker.request(1013), (None, false));
        let (again, changed) = worker.request(1013);
        assert!(again.is_none());
        assert!(should_notify(changed, false));
        assert!(!should_notify(changed, true));
        assert_eq!(worker.request(1010), (None, true));
        assert!(worker.current(ticket));
        let start = tokio::time::Instant::now();
        let index = Cell::new(0);
        retry_loop(|| async {
            let i = index.get();
            index.set(i + 1);
            assert_eq!(start.elapsed().as_secs(), [5, 10, 20, 40, 80, 140, 200][i]);
            match i {
                0 => Action::Skip,
                6 => Action::Stop,
                _ => Action::Try,
            }
        })
        .await;
        worker.cancel();
        assert!(!worker.current(ticket));
        assert!(worker.request(1013).0.is_some());
        Ok(())
    }
}
