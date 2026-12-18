// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
#![allow(clippy::unwrap_used, reason = "missing upstream dispatch must fail the test")]
use crate::core::runstate::{ServiceVersionCheck, ServiceVersionReply, classify_service_version_reply};
use clash_verge_service_ipc::{CoreAvailability, MIN_SERVICE_REVISION_FOR_REATTACH, ProtocolInfo};

// Upstream merges can drop a dispatch even when the dispatched code still passes its tests.
fn body<'a>(source: &'a str, entry: &str) -> &'a str {
    source.split_once(entry).unwrap().1.split_once("\n}").unwrap().0
}

#[test]
fn existing_service_tries_reattach_before_replacing_the_core() {
    let start = body(include_str!("../core/service.rs"), "fn start_with_existing_service(");
    assert!(start.find("reattach::try_reattach").unwrap() < start.find("::start_clash(").unwrap());
}

#[tokio::test]
async fn windows_handoff_retries_a_busy_pipe_but_requires_a_live_matching_port() {
    use super::reattach::probe_windows_port;
    use std::future::ready;

    let mut attempts = 0;
    let port = probe_windows_port(7897, || {
        attempts += 1;
        ready(if attempts == 1 {
            Err(anyhow::anyhow!("pipe busy"))
        } else {
            Ok(7897)
        })
    })
    .await
    .unwrap();
    assert_eq!((port, attempts), (7897, 2));
    for invalid in [0, 7898] {
        assert!(probe_windows_port(7897, || ready(Ok(invalid))).await.is_err());
    }
    assert!(
        probe_windows_port(7897, || ready(Err(anyhow::anyhow!("pipe unavailable"))))
            .await
            .is_err()
    );
}

#[test]
fn ordinary_quit_still_cleans_up_before_exit() {
    let quit = body(include_str!("../feat/window.rs"), "fn quit()");
    assert!(quit.find("clean_async().await").unwrap() < quit.find("app_handle.exit(").unwrap());
    assert!(!quit.contains("handoff"));
}

#[test]
fn app_restart_offers_handoff_before_cleanup() {
    let restart = body(include_str!("../feat/clash.rs"), "fn restart_app()");
    assert!(restart.find("reattach::handoff").unwrap() < restart.find("clean_async().await").unwrap());
}

#[test]
fn compatible_older_builds_still_start_without_reattach() {
    assert_eq!(MIN_SERVICE_REVISION_FOR_REATTACH, 7);
    let mut info = ProtocolInfo::current();
    info.build_version = "different".into();
    for revision in [6, 7] {
        info.protocol.revision = revision;
        assert_eq!(info.supports_reattach(), revision == 7);
        let reply = ServiceVersionReply {
            code: 0,
            message: String::new(),
            protocol: Some(info.clone()),
            core: Some(CoreAvailability::Ready),
        };
        assert_eq!(classify_service_version_reply(&reply), ServiceVersionCheck::Ready);
    }
}

#[test]
fn windows_upgrade_requests_handoff_before_restart_manager() {
    let script = include_str!("../../packages/windows/installer.nsi");
    let request = script
        .split_once("!macro MoonSageUpgradeExit")
        .unwrap()
        .1
        .split_once("!macroend")
        .unwrap()
        .0;
    assert!(request.find("$$event.Set()").unwrap() < request.find("WaitForExit(5000)").unwrap());
    assert!(request.find("WaitForExit(5000)").unwrap() < request.find("CheckIfAppIsRunning").unwrap());
    assert_eq!(script.matches("!insertmacro MoonSageUpgradeExit").count(), 4);
    let uninstall = script.split_once("Section Uninstall").unwrap().1;
    assert!(uninstall.contains(
        "${If} $UpdateMode = 1\n    !insertmacro MoonSageUpgradeExit\n  ${Else}\n    !insertmacro CheckIfAppIsRunning"
    ));
}

#[test]
fn remote_upgrade_acknowledges_the_activated_session_and_never_replaces_a_live_core() {
    let source = include_str!("reattach.rs");
    let attach = body(source, "fn try_reattach(");
    assert!(attach.find("activate_service_session(").unwrap() < attach.find("remote_upgrade::ready(").unwrap());
    let after_ack = attach.split_once("remote_upgrade::ready(").unwrap().1;
    assert!(
        after_ack.find("return Some(ServiceStart::Reattached)").unwrap()
            < after_ack.find("ServiceStart::ConfigChanged").unwrap()
    );
    let failure = attach.split_once("Err(error) =>").unwrap().1;
    assert!(failure.find("remote_upgrade::require_reattach()").unwrap() < failure.find("process::exit(").unwrap());
    assert!(failure.find("process::exit(").unwrap() < failure.find("None").unwrap());
}

#[test]
fn remote_upgrade_keeps_the_socket_open_for_macos_peer_identification() {
    let notify = body(include_str!("reattach.rs"), "async fn ready(");
    assert!(notify.find("socket.write_u32(pid)").unwrap() < notify.find("socket.read(").unwrap());
    assert!(notify.contains("tokio::time::timeout("));
}
