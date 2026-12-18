#![cfg(all(feature = "standalone", feature = "client", feature = "test"))]

mod common;

use anyhow::{Context as _, Result};
use clash_verge_service_ipc::{
    IpcCommand, OwnerCredentials, OwnerSessionProof, RuntimeBundle, ServiceErrorCode, StartClashRequest,
    StartClashResult, connect, get_status, start_clash, stop_clash,
};
use common::{start_server, stop_server};
use serde::Deserialize;
use serial_test::serial;

#[derive(Deserialize)]
struct WireResponse {
    code: u16,
}

fn runtime_bundle() -> RuntimeBundle {
    RuntimeBundle {
        yaml: "mode: rule\n".to_owned(),
        assets: Vec::new(),
        remote_providers: Vec::new(),
        core_path: common::test_bin_path("mock_binary").to_string_lossy().into_owned(),
    }
}

async fn start(credentials: &OwnerCredentials, token: &str) -> Result<(StartClashResult, OwnerSessionProof)> {
    let response = start_clash(
        credentials,
        &StartClashRequest {
            runtime: runtime_bundle(),
            proposed_session_token: token.to_owned(),
            macos_proxy: None,
        },
    )
    .await?;
    anyhow::ensure!(response.code == 0, "{}", response.message);
    let result = response.data.context("start omitted its result")?;
    let session = OwnerSessionProof {
        generation: result.session.generation,
        token: token.to_owned(),
    };
    Ok((result, session))
}

#[tokio::test]
#[serial]
async fn protocol_mismatch_is_rejected_before_payload_deserialization() -> Result<()> {
    let server = start_server().await?;
    let response = connect()
        .await?
        .post(IpcCommand::StartClash.as_ref())
        .json_body(&serde_json::Value::String("invalid request".to_owned()))
        .send()
        .await?
        .json::<WireResponse>()?;

    assert_eq!(response.code, ServiceErrorCode::ProtocolMismatch as u16);
    stop_server(server).await
}

#[tokio::test]
#[serial]
async fn restarting_an_owner_invalidates_the_previous_session() -> Result<()> {
    let server = start_server().await?;
    let credentials = common::owner_credentials();

    let (first, first_session) = start(&credentials, &"11".repeat(32)).await?;
    let (second, second_session) = start(&credentials, &"22".repeat(32)).await?;

    assert!(second.session.generation > first.session.generation);
    assert_eq!(
        stop_clash(&credentials, &first_session).await?.code,
        ServiceErrorCode::StaleOwnerSession as u16
    );
    let status = get_status(&credentials).await?.data.context("status omitted data")?;
    assert!(status.is_active);
    assert!(status.core_pid.is_some());
    assert_eq!(stop_clash(&credentials, &second_session).await?.code, 0);

    stop_server(server).await
}

#[cfg(unix)]
#[tokio::test]
#[serial]
async fn a_new_owner_takes_over_and_the_previous_owner_becomes_inactive() -> Result<()> {
    let server = start_server().await?;
    let root = std::env::temp_dir();
    let owner_a = clash_verge_service_ipc::test_owner_credentials_for_uid(
        &root.join(format!("service-ipc-owner-a-{}", std::process::id())),
        91_001,
    )?;
    let owner_b = clash_verge_service_ipc::test_owner_credentials_for_uid(
        &root.join(format!("service-ipc-owner-b-{}", std::process::id())),
        91_002,
    )?;

    let (_, session_a) = start(&owner_a, &"33".repeat(32)).await?;
    let (_, session_b) = start(&owner_b, &"44".repeat(32)).await?;

    assert!(!get_status(&owner_a).await?.data.context("no status")?.is_active);
    assert!(clash_verge_service_ipc::inspect_installation(&[]).await?.core_busy);
    assert!(clash_verge_service_ipc::execution::reserve_sidecar().await.is_err());
    assert!(get_status(&owner_b).await?.data.context("no status")?.is_active);
    assert_eq!(
        stop_clash(&owner_a, &session_a).await?.code,
        ServiceErrorCode::StaleOwnerSession as u16
    );
    assert_eq!(stop_clash(&owner_b, &session_b).await?.code, 0);

    stop_server(server).await
}

#[tokio::test]
#[serial]
async fn installation_query_reports_global_occupancy_and_guards_handoff() -> Result<()> {
    use clash_verge_service_ipc::execution::reserve_sidecar;
    use clash_verge_service_ipc::{CORE_STEMS, CoreAvailability, CoreRequirement, inspect_installation};
    let server = start_server().await?;
    let name = format!("{}{}", CORE_STEMS[1], std::env::consts::EXE_SUFFIX);
    let directory = clash_verge_service_ipc::service_paths()?.core_dir();
    std::fs::create_dir_all(&directory)?;
    let core = directory.join(&name);
    let previous = std::fs::read(&core).ok();
    if core.exists() {
        std::fs::remove_file(&core)?;
    }
    let mut requirement = CoreRequirement { name, sha256: None };
    assert_eq!(
        inspect_installation(&[requirement.clone()]).await?.cores[0].availability,
        CoreAvailability::Missing
    );
    std::fs::write(&core, b"abc")?;
    requirement.sha256 = Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into());
    let status = inspect_installation(&[requirement.clone()]).await?;
    assert!(status.satisfies(&[requirement.clone()]));
    assert!(status.service_sha256.is_empty());
    requirement.sha256 = Some("00".repeat(32));
    let status = inspect_installation(&[requirement.clone()]).await?;
    assert_eq!(status.cores[0].availability, CoreAvailability::DigestMismatch);
    assert!(!status.satisfies(&[requirement]));
    if let Some(previous) = previous {
        std::fs::write(&core, previous)?;
    } else {
        std::fs::remove_file(&core)?;
    }

    let credentials = common::owner_credentials();
    let (_, session) = start(&credentials, &"aa".repeat(32)).await?;
    assert!(inspect_installation(&[]).await?.core_busy);
    assert!(reserve_sidecar().await.is_err());
    assert_eq!(stop_clash(&credentials, &session).await?.code, 0);
    let sidecar = reserve_sidecar().await?;
    assert!(inspect_installation(&[]).await?.core_busy);
    assert!(start(&credentials, &"bb".repeat(32)).await.is_err());
    drop(sidecar);
    let (_, session) = start(&credentials, &"cc".repeat(32)).await?;
    assert_eq!(stop_clash(&credentials, &session).await?.code, 0);
    stop_server(server).await
}

#[tokio::test]
#[serial]
async fn reattach_rotates_only_the_authenticated_running_owners_proof() -> Result<()> {
    use clash_verge_service_ipc::{
        ReattachRequest, StageRuntimeOutcome, confirm_reload, mihomo_ipc_path, reattach, stage_runtime,
    };

    let server = start_server().await?;
    let credentials = common::owner_credentials();
    let (_, old) = start(&credentials, &"11".repeat(32)).await?;
    let before = get_status(&credentials).await?.data.context("no status")?;
    let mut request = ReattachRequest {
        proposed_session_token: "22".repeat(32),
        core_pid: before.core_pid.context("missing live PID")?,
        core_sha256: clash_verge_service_ipc::management::sha256_file(&common::test_bin_path("mock_binary"))?,
    };
    assert_eq!(before.core_sha256.as_ref(), Some(&request.core_sha256));
    #[cfg(unix)]
    {
        let mut other = clash_verge_service_ipc::test_owner_credentials_for_uid(
            &std::env::temp_dir().join(format!("reattach-other-{}", std::process::id())),
            91_003,
        )?;
        assert_eq!(
            reattach(&other, &request).await?.code,
            ServiceErrorCode::NotActive as u16
        );
        other.token = None;
        assert_eq!(
            reattach(&other, &request).await?.code,
            ServiceErrorCode::UnauthorizedOwner as u16
        );
    }
    let mut invalid = request.clone();
    invalid.core_sha256 = "00".repeat(32);
    assert_ne!(reattach(&credentials, &invalid).await?.code, 0);
    invalid = request.clone();
    invalid.proposed_session_token.clear();
    assert_ne!(reattach(&credentials, &invalid).await?.code, 0);
    assert_eq!(
        get_status(&credentials)
            .await?
            .data
            .context("no status")?
            .active_generation,
        Some(old.generation)
    );

    // The app can exit after staging replaces config.yaml but before the core loads it.
    let mut runtime = runtime_bundle();
    runtime.yaml = "mode: global\n".to_owned();
    let digest = runtime.config_sha256();
    assert!(matches!(
        stage_runtime(&credentials, &old, &runtime).await?.data,
        Some(StageRuntimeOutcome::Staged { .. })
    ));
    let reply = reattach(&credentials, &request).await?;
    anyhow::ensure!(reply.code == 0, "{}", reply.message);
    let attached = reply.data.context("missing reattach result")?;
    assert_eq!(attached.session.generation, old.generation + 1);
    assert_eq!(attached.core_pid, request.core_pid);
    assert_eq!(attached.core_ipc_path, mihomo_ipc_path(&credentials.identity));
    assert_eq!(attached.unconfirmed_config_sha256.as_ref(), Some(&digest));
    assert_eq!(
        attached.config_sha256,
        "82e9ee202366d68830de7efc4e366443a3f1b99d833584090f591620b2dfd72e"
    );
    assert_eq!(
        confirm_reload(&credentials, &old, &digest).await?.code,
        ServiceErrorCode::StaleOwnerSession as u16
    );
    assert_eq!(
        stop_clash(&credentials, &old).await?.code,
        ServiceErrorCode::StaleOwnerSession as u16
    );
    let mut proof = OwnerSessionProof {
        generation: attached.session.generation,
        token: old.token,
    };
    assert_eq!(
        stop_clash(&credentials, &proof).await?.code,
        ServiceErrorCode::StaleOwnerSession as u16
    );
    assert_eq!(
        get_status(&credentials).await?.data.context("no status")?.core_pid,
        before.core_pid
    );
    proof.token = request.proposed_session_token.clone();
    assert_eq!(stage_runtime(&credentials, &proof, &runtime).await?.code, 0);
    assert_ne!(
        confirm_reload(&credentials, &proof, &attached.config_sha256)
            .await?
            .code,
        0
    );
    assert_eq!(confirm_reload(&credentials, &proof, &digest).await?.code, 0);

    request.proposed_session_token = "33".repeat(32);
    let applied = reattach(&credentials, &request)
        .await?
        .data
        .context("missing reattach result")?;
    assert!(applied.unconfirmed_config_sha256.is_none());
    assert_eq!(applied.config_sha256, digest);
    proof.generation = applied.session.generation;
    proof.token = request.proposed_session_token.clone();
    assert_eq!(stop_clash(&credentials, &proof).await?.code, 0);
    assert_ne!(reattach(&credentials, &request).await?.code, 0);
    stop_server(server).await
}
