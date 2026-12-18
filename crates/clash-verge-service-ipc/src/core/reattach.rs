// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::{
    OwnerLifecycleGate, authenticate_request, bad_request, enter_owner_lifecycle, ok_empty, ok_json, service_error,
};
use crate::core::auth::{AuthenticatedOwner, ServiceError, hash_session_token};
use crate::core::desired::{commit_active_owner_session, load_active_owner};
use crate::core::manager::CORE_MANAGER;
use crate::core::process::process_identity;
use crate::core::runtime::read_core_runtime_record;
use crate::core::runtime_generation::validate_core_path;
use crate::core::state::core_lifecycle_state;
use crate::{
    AuthenticatedRequest, AuthenticatedSessionRequest, OwnerSessionHandle, ReattachRequest, ReattachResult,
    ServiceLifecycleState, mihomo_ipc_path,
};
use anyhow::{Context as _, Result, ensure};
use kode_bridge::{RequestContext, ipc_http_server::HttpResponse};
use std::ops::ControlFlow;
use std::path::Path;

pub(super) async fn handle(ctx: RequestContext) -> kode_bridge::Result<HttpResponse> {
    let (request, owner) = match authenticate_request::<AuthenticatedRequest<ReattachRequest>>(&ctx) {
        ControlFlow::Continue(pair) => pair,
        ControlFlow::Break(response) => return response,
    };
    let request = request.payload;
    let Ok(hash) = hash_session_token(&request.proposed_session_token) else {
        return bad_request("Invalid proposed owner session token");
    };
    let _guard = match enter_owner_lifecycle(&owner, OwnerLifecycleGate::ActiveOwner).await {
        ControlFlow::Continue(guard) => guard,
        ControlFlow::Break(response) => return response,
    };
    match reattach(&owner, request, &hash).await {
        Ok(result) => ok_json(result),
        Err(_) => service_error(ServiceError::owner_switch_failed("Cannot reattach to this core")),
    }
}

async fn reattach(owner: &AuthenticatedOwner, request: ReattachRequest, hash: &str) -> Result<ReattachResult> {
    let active = load_active_owner().await?.context("inactive owner")?;
    ensure!(active.identity == owner.identity && Path::new(&active.app_data_root) == owner.app_data_root);
    ensure!(active.session_token_hash != hash);
    let manager = CORE_MANAGER.lock().await;
    let (pid, running) = manager.running_core_config().await.context("core stopped")?;
    let config = running.core_config;
    let record = read_core_runtime_record().await?.context("no running core record")?;
    ensure!(pid == request.core_pid && record.pid == pid);
    ensure!(record.core_sha256.as_ref() == Some(&request.core_sha256));
    ensure!(config.core_ipc_path == mihomo_ipc_path(&owner.identity) && config.core_ipc_path == record.ipc_path);

    tokio::task::spawn_blocking(move || -> Result<()> {
        let core = validate_core_path(&config.core_path)?;
        ensure!(core.executable() == Path::new(&config.core_path));
        ensure!(crate::management::sha256_file(core.executable())? == request.core_sha256);
        Ok(())
    })
    .await??;
    // The watchdog can replace a child independently of the owner lifecycle lock.
    let digests = manager.config_digests.lock().await;
    let config_sha256 = digests
        .applied
        .clone()
        .context("missing applied configuration digest")?;
    ensure!(core_lifecycle_state() == ServiceLifecycleState::Running);
    ensure!(process_identity(pid)?.as_ref() == Some(&record.identity));
    let next = commit_active_owner_session(owner, &request.proposed_session_token).await?;
    Ok(ReattachResult {
        session: OwnerSessionHandle {
            generation: next.generation,
        },
        core_pid: pid,
        core_ipc_path: config.core_ipc_path,
        config_sha256,
        unconfirmed_config_sha256: digests.staged.as_ref().map(|(_, hash)| hash.clone()),
    })
}

pub(super) async fn confirm_reload(ctx: RequestContext) -> kode_bridge::Result<HttpResponse> {
    let (request, owner) = match authenticate_request::<AuthenticatedSessionRequest<String>>(&ctx) {
        ControlFlow::Continue(pair) => pair,
        ControlFlow::Break(response) => return response,
    };
    let _guard = match enter_owner_lifecycle(&owner, OwnerLifecycleGate::ActiveSession(&request.session)).await {
        ControlFlow::Continue(guard) => guard,
        ControlFlow::Break(response) => return response,
    };
    let manager = CORE_MANAGER.lock().await;
    let mut digests = manager.config_digests.lock().await;
    let confirmation = (request.session.generation, request.payload);
    if digests.staged.as_ref() != Some(&confirmation) || manager.running_core_config().await.is_none() {
        return bad_request("No matching staged runtime");
    }
    digests.applied = Some(confirmation.1);
    digests.staged = None;
    ok_empty("Runtime reload confirmed")
}
