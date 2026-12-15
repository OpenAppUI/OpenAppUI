//! The platform services an app needs reach the one semver boundary, with a
//! door that hands out the INSTALLED service.
//!
//! Four services were public in the sub-crate yet unusable from an app that
//! depends on `openapp` alone:
//!
//! - **single instance** — `SingleInstanceService` / `InstanceLock` were on the
//!   umbrella, but no umbrella item produced one and `WidgetApp` never took the
//!   lock, so the forwarding listener never started;
//! - **OS notifications** — implemented on every host, absent from the umbrella;
//! - **power** — `PowerService` / `PowerState` were on the umbrella with no
//!   nameable implementer, and `state_signal` handed out a WRITABLE signal;
//! - **`MainThreadProxy`** — on the umbrella, but nothing public returned one.
//!
//! The observable is the rendered public-API baseline `api/openapp.txt`
//! (`cargo xtask api-baseline --write`), the one record of what `openapp::`
//! resolves. Each test names the exact lines a fix must produce; the
//! behavioural witnesses for the same doors are the `behav_*` siblings.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;

fn baseline() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The baseline lines that start with `prefix` (an item path followed by `: `).
fn lines_of<'a>(api: &'a str, item: &str) -> Vec<&'a str> {
    let prefix = format!("{item}: ");
    api.lines()
        .filter(|line| line.starts_with(&prefix))
        .collect()
}

/// Every finding, so one run names everything still missing.
fn require(findings: &mut Vec<String>, api: &str, item: &str, contains: &str) {
    let lines = lines_of(api, item);
    if !lines.iter().any(|line| line.contains(contains)) {
        findings.push(format!(
            "`{item}` has no baseline line containing `{contains}` (lines: {lines:?})"
        ));
    }
}

fn assert_clean(findings: Vec<String>) {
    assert!(
        findings.is_empty(),
        "umbrella reachability findings:\n  {}",
        findings.join("\n  ")
    );
}

/// Single instance: an opt-in door on `WidgetApp`, and the umbrella's own
/// source takes the lock (the forwarding listener starts inside `try_acquire`).
#[test]
fn single_instance_has_a_widget_app_door_that_takes_the_lock() {
    let api = baseline();
    let mut findings = Vec::new();
    require(
        &mut findings,
        &api,
        "openapp::WidgetApp::single_instance",
        "fn(self) -> Self",
    );
    let source = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/widget_app.rs"),
    )
    .expect("read widget_app.rs");
    if !source.contains(".try_acquire(") {
        findings.push(
            "crates/openapp/src/widget_app.rs never calls `try_acquire`: the lock is never taken"
                .into(),
        );
    }
    if !source.contains(".forward_args_to_primary(") {
        findings.push(
            "crates/openapp/src/widget_app.rs never calls `forward_args_to_primary`: a second launch cannot hand its argv over"
                .into(),
        );
    }
    assert_clean(findings);
}

/// OS notifications: the trait, the request/result vocabulary, the host type,
/// and a `WidgetApp` door that hands out the installed service.
#[test]
fn notifications_reach_the_umbrella_with_an_installed_service_door() {
    let api = baseline();
    let mut findings = Vec::new();
    require(&mut findings, &api, "openapp::NotificationService", "trait");
    for item in [
        "openapp::Notification",
        "openapp::NotificationAction",
        "openapp::NotificationActionEvent",
        "openapp::NotificationId",
        "openapp::PlatformNotificationService",
    ] {
        require(&mut findings, &api, item, "struct");
    }
    for item in [
        "openapp::PermissionState",
        "openapp::NotificationSound",
        "openapp::NotificationIcon",
    ] {
        require(&mut findings, &api, item, "enum");
    }
    require(
        &mut findings,
        &api,
        "openapp::WidgetApp::notifications",
        "fn(&self) -> option::Option<openapp::PlatformNotificationService>",
    );
    // The action stream is read-only: an app observes clicks, it never writes one.
    require(
        &mut findings,
        &api,
        "openapp::NotificationService::action_signal",
        "-> openapp::ReadSignal<",
    );
    assert_clean(findings);
}

/// Power: a nameable host type, a `WidgetApp` door to the installed one, and a
/// read-only state signal.
#[test]
fn power_has_a_nameable_installed_service_and_a_read_only_signal() {
    let api = baseline();
    let mut findings = Vec::new();
    require(
        &mut findings,
        &api,
        "openapp::PlatformPowerService",
        "struct",
    );
    require(
        &mut findings,
        &api,
        "openapp::WidgetApp::power",
        "fn(&self) -> option::Option<openapp::PlatformPowerService>",
    );
    require(
        &mut findings,
        &api,
        "openapp::PowerService::state_signal",
        "fn(&self) -> openapp::ReadSignal<openapp::PowerState>",
    );
    if api.lines().any(|line| {
        line.starts_with("openapp::PowerService: impl openapp::PowerService for openapp_platform_services::host_services::")
    }) {
        findings.push("the host power service is still named only by its sub-crate path".into());
    }
    assert_clean(findings);
}

/// `MainThreadProxy`: a public accessor returns the installed proxy, so a
/// background thread can carry it and post work home.
#[test]
fn main_thread_proxy_has_a_public_accessor() {
    let api = baseline();
    let mut findings = Vec::new();
    require(
        &mut findings,
        &api,
        "openapp::main_thread_proxy",
        "-> option::Option<openapp::MainThreadProxy>",
    );
    assert_clean(findings);
}
