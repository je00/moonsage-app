// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加

use super::autocfg;
use crate::{
    AsyncHandler,
    core::{
        CoreManager, handle::Handle, manager::RunningMode, runstate::OwnerSample, service, validate::ValidationOutcome,
    },
};
use anyhow::{Result, anyhow};
use clash_verge_logging::{Type, logging};
use clash_verge_service_ipc::ServiceLifecycleState;
use parking_lot::Mutex;
use std::{fmt, sync::LazyLock, time::Duration};
use tokio::time::{Instant, timeout, timeout_at};

#[derive(Debug)]
struct ReloadKeptCore(String);

impl fmt::Display for ReloadKeptCore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ReloadKeptCore {}

pub(crate) fn after_reattach(result: Result<()>) -> Result<()> {
    match result {
        Err(error) if error.is::<ReloadKeptCore>() => Ok(()),
        other => other,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Decision {
    Keep,
    Replace,
    Unknown,
}

async fn confirm<S: Future<Output = OwnerSample>, V: Future<Output = bool>>(
    mut status: impl FnMut() -> S,
    mut version: impl FnMut() -> V,
    exiting: impl Fn() -> bool,
) -> Decision {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if exiting() {
            return Decision::Unknown;
        }
        let until = deadline.min(Instant::now() + Duration::from_secs(5));
        let (sample, live) = tokio::join!(timeout_at(until, status()), timeout_at(until, version()));
        if exiting() {
            return Decision::Unknown;
        }
        let answered = live.unwrap_or(false);
        let decision = match sample.unwrap_or(OwnerSample::Unreadable) {
            OwnerSample::NotActive | OwnerSample::Status { is_active: false, .. } => return Decision::Unknown,
            OwnerSample::Status { core_pid: None, .. }
            | OwnerSample::Status {
                service_state: ServiceLifecycleState::RecoveringCore | ServiceLifecycleState::Fatal,
                ..
            } => return Decision::Replace,
            OwnerSample::Status { .. } if answered => return Decision::Keep,
            OwnerSample::Status { .. } => Decision::Replace,
            OwnerSample::Unreadable if answered => return Decision::Keep,
            OwnerSample::Unreadable => Decision::Unknown,
        };
        tokio::time::sleep_until(deadline.min(Instant::now() + Duration::from_secs(1))).await;
        if Instant::now() >= deadline {
            return if exiting() { Decision::Unknown } else { decision };
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Applied,
    Refused,
    Lost,
}

#[derive(Default)]
struct Reloads {
    session: u64,
    sequence: u64,
    outstanding: usize,
    digest: String,
    applied: bool,
    pending: bool,
    refused: u8,
    retrying: bool,
}

impl Reloads {
    fn reset(&mut self) {
        *self = Self {
            session: self.session.wrapping_add(1),
            ..Self::default()
        };
    }

    fn reattached(&mut self, staged: Option<&str>) {
        // Spawning a core clears the service's staged digest even if its start reply was lost.
        if staged != Some(self.digest.as_str()) {
            self.reset();
        }
    }

    const fn staging_unanswered(&mut self) {
        // No digest was returned. The previous configuration's refusal limit cannot apply.
        self.refused = 0;
    }

    fn begin(&mut self, digest: &str) -> (u64, u64) {
        self.sequence = self.sequence.wrapping_add(1);
        self.outstanding += 1;
        self.applied = false;
        if self.digest != digest || self.refused >= 3 {
            digest.clone_into(&mut self.digest);
            self.refused = 0;
        }
        (self.session, self.sequence)
    }

    fn complete(&mut self, (session, seq): (u64, u64), reply: Reply) {
        if session != self.session {
            return;
        }
        self.outstanding -= 1;
        if seq != self.sequence {
            return;
        }
        self.pending = true;
        self.applied = reply == Reply::Applied;
        self.refused = if reply == Reply::Refused {
            self.refused.saturating_add(1)
        } else {
            0
        };
    }

    const fn waiting(&self) -> bool {
        self.outstanding != 0
    }
    const fn needs_retry(&self) -> bool {
        self.pending && self.refused < 3
    }
    fn can_confirm(&self, digest: &str) -> bool {
        !self.waiting() && self.applied && self.digest == digest
    }
    const fn validated(&mut self, outcome: &ValidationOutcome) {
        match outcome {
            ValidationOutcome::Valid => {
                self.pending = false;
                self.applied = false;
                self.refused = 0;
            }
            ValidationOutcome::Invalid { .. } => self.refused = self.refused.saturating_add(1),
            _ => {}
        }
    }
}

static RELOADS: LazyLock<Mutex<Reloads>> = LazyLock::new(Mutex::default);

pub(crate) fn reset() {
    RELOADS.lock().reset();
}

pub(crate) fn reattached(staged: Option<&str>) {
    RELOADS.lock().reattached(staged);
}

pub(crate) fn waiting() -> bool {
    RELOADS.lock().waiting()
}

pub(crate) fn exhausted(error: &anyhow::Error) -> bool {
    error.is::<ReloadKeptCore>() && RELOADS.lock().refused >= 3
}

pub(crate) fn defer_reattached_reload() -> bool {
    if !waiting() {
        return false;
    }
    retry();
    true
}

pub(crate) async fn staging_unanswered(detail: String) -> Result<()> {
    RELOADS.lock().staging_unanswered();
    check_before_replacement(detail).await
}

fn retry() {
    let session = {
        let mut ledger = RELOADS.lock();
        ledger.pending = true;
        if ledger.retrying {
            return;
        }
        ledger.retrying = true;
        ledger.session
    };
    AsyncHandler::spawn(move || async move {
        let mut failures = 1u32;
        loop {
            let delay = {
                let mut ledger = RELOADS.lock();
                if session != ledger.session {
                    return;
                }
                if !ledger.needs_retry()
                    || Handle::global().is_exiting()
                    || *CoreManager::global().get_running_mode() != RunningMode::Service
                {
                    ledger.retrying = false;
                    return;
                }
                if ledger.waiting() || autocfg::reload_queued() {
                    None
                } else if ledger.applied && failures == 1 {
                    Some(Duration::ZERO)
                } else {
                    Some(autocfg::retry_delay(failures))
                }
            };
            tokio::time::sleep(delay.unwrap_or(Duration::from_secs(1))).await;
            if delay.is_none() || waiting() || autocfg::reload_queued() {
                continue;
            }
            {
                let ledger = RELOADS.lock();
                if session != ledger.session {
                    return;
                }
                if !ledger.needs_retry() {
                    continue;
                }
            }
            if *CoreManager::global().get_running_mode() != RunningMode::Service || Handle::global().is_exiting() {
                continue;
            }
            let result = Box::pin(CoreManager::global().update_config_forced()).await;
            if let Ok(outcome) = result {
                if matches!(outcome, ValidationOutcome::Invalid { .. }) {
                    let mut ledger = RELOADS.lock();
                    if session != ledger.session {
                        return;
                    }
                    ledger.validated(&outcome);
                }
                if matches!(outcome, ValidationOutcome::Busy | ValidationOutcome::Skipped { .. }) {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            }
            failures = failures.saturating_add(1);
        }
    });
}

// A successful return authorizes replacement. Silence alone never does.
async fn check_before_replacement(detail: String) -> Result<()> {
    let decision = confirm(
        || async { service::read_owner_sample().await.0 },
        || async { Handle::mihomo().get_version().await.is_ok() },
        || Handle::global().is_exiting(),
    )
    .await;
    match decision {
        Decision::Keep => Err(keep(detail)),
        Decision::Unknown => Err(anyhow!(detail)),
        Decision::Replace => Ok(()),
    }
}

fn keep(detail: String) -> anyhow::Error {
    logging!(
        warn,
        Type::Core,
        "Keeping the running core after a failed reload: {detail}"
    );
    retry();
    ReloadKeptCore(detail).into()
}

async fn send(path: String) -> Result<Reply> {
    let response = Handle::mihomo()
        .load_ctx()
        .build_request(reqwest::Method::PUT, "/configs")?
        .timeout(Duration::from_secs(600))
        .query(&[("force", true)])
        .json(&serde_json::json!({"path":path}))
        .send()
        .await?;
    Ok(if response.status().is_success() {
        Reply::Applied
    } else {
        Reply::Refused
    })
}

async fn wait_for_reload(
    request: impl Future<Output = Result<Reply>> + Send + 'static,
    complete: impl FnOnce(Reply) + Send + 'static,
) -> Result<Reply> {
    // Dropping the receiver at the foreground deadline must not cancel the PUT.
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let result = request.await;
        complete(result.as_ref().copied().unwrap_or(Reply::Lost));
        let _ = tx.send(result);
    });
    match timeout(Duration::from_secs(60), rx).await {
        Ok(Ok(result)) => result,
        _ => Ok(Reply::Lost),
    }
}

pub(crate) async fn reload(path: &str) -> Result<bool> {
    let digest = service::staged_config_digest()?;
    let id = {
        let mut ledger = RELOADS.lock();
        if ledger.can_confirm(&digest) {
            return Ok(true);
        }
        ledger.begin(&digest)
    };
    let result = wait_for_reload(send(path.to_owned()), move |reply| RELOADS.lock().complete(id, reply)).await;
    let detail = match result {
        Ok(Reply::Applied) => return Ok(true),
        Ok(Reply::Refused) => return Err(keep("The core refused the staged configuration".to_owned())),
        Ok(Reply::Lost) => "No response to the staged configuration reload".to_owned(),
        Err(error) => error.to_string(),
    };
    check_before_replacement(detail).await?;
    Ok(false)
}

pub(crate) fn confirmed() {
    RELOADS.lock().validated(&ValidationOutcome::Valid);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::validate::ValidationSkipReason;
    use std::cell::Cell;
    use std::future::{pending, ready};

    fn sample(service_state: ServiceLifecycleState, core_pid: Option<u32>) -> OwnerSample {
        OwnerSample::Status {
            is_active: true,
            desired_core_should_be_running: true,
            service_state,
            core_pid,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn only_replace_a_confirmed_dead_core_in_our_session() {
        use Decision::{Keep, Replace, Unknown};
        use ServiceLifecycleState::{Fatal, RecoveringCore, RecoveringIpc, Running};
        for (status, version, expected) in [
            (sample(Running, Some(1)), true, Keep),
            (sample(RecoveringIpc, Some(1)), true, Keep),
            (sample(Running, Some(1)), false, Replace),
            (sample(Running, None), true, Replace),
            (sample(RecoveringCore, Some(1)), true, Replace),
            (sample(Fatal, Some(1)), true, Replace),
            (OwnerSample::NotActive, true, Unknown),
            (OwnerSample::Unreadable, true, Keep),
            (OwnerSample::Unreadable, false, Unknown),
        ] {
            let start = Instant::now();
            let result = confirm(|| ready(status), || ready(version), || false).await;
            assert_eq!(result, expected);
            if status == sample(Running, Some(1)) && !version {
                assert_eq!(start.elapsed(), Duration::from_secs(20));
            }
        }
        let start = Instant::now();
        let polls = Cell::new(0);
        assert_eq!(
            confirm(
                || ready(sample(Running, Some(1))),
                || {
                    polls.set(polls.get() + 1);
                    ready(polls.get() == 3)
                },
                || false
            )
            .await,
            Keep
        );
        assert_eq!(start.elapsed(), Duration::from_secs(2));
        assert_eq!(confirm(pending, pending, || true).await, Unknown);
        assert_eq!(start.elapsed(), Duration::from_secs(2));
        assert_eq!(confirm(pending, pending, || false).await, Unknown);
        assert_eq!(start.elapsed(), Duration::from_secs(22));
    }

    #[tokio::test(start_paused = true)]
    async fn foreground_timeout_does_not_cancel_a_late_acknowledgement() {
        use std::sync::Arc;
        let ledger = Arc::new(Mutex::new(Reloads::default()));
        let id = ledger.lock().begin("slow");
        let background = Arc::clone(&ledger);
        let start = Instant::now();
        let result = wait_for_reload(
            async {
                tokio::time::sleep(Duration::from_secs(65)).await;
                Ok(Reply::Applied)
            },
            move |reply| background.lock().complete(id, reply),
        )
        .await;
        assert!(matches!(result, Ok(Reply::Lost)));
        assert_eq!(start.elapsed(), Duration::from_secs(60));
        assert!(ledger.lock().waiting());
        tokio::time::sleep(Duration::from_secs(6)).await;
        assert!(ledger.lock().can_confirm("slow"));
    }

    #[test]
    fn only_the_latest_background_reply_can_confirm_the_staged_digest() {
        let mut ledger = Reloads::default();
        let first = ledger.begin("first");
        assert!(ledger.waiting());
        let second = ledger.begin("second");
        ledger.complete(second, Reply::Applied);
        assert!(ledger.waiting());
        ledger.complete(first, Reply::Applied);
        assert!(!ledger.waiting());
        assert!(!ledger.can_confirm("first"));
        assert!(ledger.can_confirm("second"));
        assert!(!ledger.can_confirm("changed"));
        let stale = ledger.begin("old");
        ledger.reset();
        ledger.complete(stale, Reply::Applied);
        assert!(!ledger.can_confirm("old"));
        assert!(!ledger.waiting());
        let lost = ledger.begin("retry");
        ledger.complete(lost, Reply::Lost);
        assert!(!ledger.can_confirm("retry"));
        assert!(ledger.needs_retry());
    }

    #[test]
    fn reattach_only_trusts_replies_for_the_still_staged_runtime() {
        let mut ledger = Reloads::default();
        let id = ledger.begin("slow");
        ledger.reattached(Some("slow"));
        assert!(ledger.waiting());
        ledger.complete(id, Reply::Applied);
        assert!(ledger.can_confirm("slow"));
        ledger.reattached(None);
        assert!(!ledger.can_confirm("slow"));
        let stale = ledger.begin("old");
        ledger.reattached(Some("other"));
        ledger.complete(stale, Reply::Applied);
        assert!(!ledger.can_confirm("old"));
    }

    #[test]
    fn only_valid_application_clears_the_pending_reload() {
        let mut ledger = Reloads::default();
        for n in 1..=3 {
            let id = ledger.begin("bad");
            ledger.complete(id, Reply::Refused);
            assert_eq!(ledger.needs_retry(), n < 3);
        }
        let retry = ledger.begin("bad");
        assert!(ledger.needs_retry());
        ledger.complete(retry, Reply::Refused);
        ledger.staging_unanswered();
        assert!(ledger.needs_retry());
        let id = ledger.begin("new");
        ledger.complete(id, Reply::Lost);
        for outcome in [
            ValidationOutcome::Busy,
            ValidationOutcome::Skipped {
                reason: ValidationSkipReason::Debounced,
            },
            ValidationOutcome::invalid_from_message("invalid"),
        ] {
            ledger.validated(&outcome);
            assert!(ledger.needs_retry());
        }
        ledger.validated(&ValidationOutcome::Valid);
        assert!(!ledger.needs_retry());
    }

    #[test]
    fn reattach_accepts_only_a_confirmed_live_core_after_reload_failure() {
        assert!(after_reattach(Err(ReloadKeptCore("busy".into()).into())).is_ok());
        assert!(after_reattach(Err(anyhow::anyhow!("owner changed"))).is_err());
    }
}
