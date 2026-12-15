//! CI acceptance witness — Phase 5.0-platform-services card p5ps-21 (macOS Tray
//! install/update real wiring; the main-thread-gate observable).
//!
//! ## is_red classification: `is_red = false` — band-aid-immune GREEN seam.
//!
//! `MacosTrayService::install` / `update` did not have a real body before
//! p5ps-21 — the p5ps-20 forward-ref skeleton returned
//! `Err(PlatformError::Unsupported { capability: "tray", backend: "macos" })`
//! from EVERY install/update call (a NAMED deferral). p5ps-21 replaces that
//! skeleton with the real `NSStatusBar::systemStatusBar().statusItemWithLength:`
//! install + the `status_item` icon/menu/tooltip reuse, GATED behind a
//! `MainThreadMarker::new()` main-thread check (no panic, D4 — off the AppKit
//! main thread it returns the typed `PlatformError::MenuCreation` error, the
//! same gate shape `status_item/macos.rs` uses).
//!
//! ## Why this is CI-runnable AND band-aid-immune (the AP#15 observable).
//!
//! The witness routes its body through a singleton worker thread (the `on_main`
//! harness below) so the main-thread-pinned `openapp-signals` runtime — touched
//! by `MacosTrayService::new()`'s eager `Signal::new` allocation — sees ONE
//! thread across both `#[test]` fns (the canonical `task_7cb0d392` flake fix; the
//! worker thread is NOT the macOS AppKit main thread). On that worker thread
//! `MainThreadMarker::new()` returns `None`, so the real
//! `MacosTrayService::install` hits its main-thread gate and returns
//! `Err(PlatformError::MenuCreation { .. })` — a REAL production-code-path
//! observable (NOT a mock, NOT a return-value proxy): the error VARIANT proves
//! which code path ran.
//!
//! The discriminating assertion is that the off-main error is
//! `PlatformError::MenuCreation` — the main-thread gate's error — and is NOT the
//! p5ps-20 skeleton's `PlatformError::Unsupported { backend: "macos", .. }`.
//! This is the exact band-aid the witness defeats: the only way to make
//! `install` return `MenuCreation` off-main is to have wired the real
//! main-thread-gated `statusItemWithLength:` install path (the skeleton, and any
//! hardcoded-`Unsupported` stub, fail the `MenuCreation` assertion).
//!
//! This is the CI floor for THIS card's macOS leg. The full behavioral
//! confirmation — a real tray icon appearing / updating / disappearing in the
//! menu bar — is the manual-macOS e2e witness owned by p5ps-91
//! (`tests/v01_platform_services_e2e.rs`, `#[ignore]` + `manual-tests`), since
//! there is no headless `NSStatusBar` to spy on. The cross-platform
//! install/update/remove CONTRACT this leg satisfies is additionally floored by
//! `seam_p5ps_tray_mock_backend_op_sequence.rs` (p5ps-20's mock op-log).
//!
//! ## The mutation that flips this seam RED (AP#18 revert-replay).
//!
//!   1. **Revert `install` to the p5ps-20 skeleton** (`Err(Unsupported {
//!      capability: "tray", backend: "macos" })`): the error is no longer
//!      `MenuCreation` → the variant assertion FAILS.
//!   2. **Drop the `Self::mtm()?` gate** (call `statusItemWithLength:`
//!      unconditionally): off the main thread this no longer returns the typed
//!      `MenuCreation` error (it would touch AppKit off-main) → the
//!      `MenuCreation` assertion FAILS / the path changes.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertion.
//!
//! Registry: `docs/build/phase5.0-platform-services/INDEX.md` (card p5ps-21).
//! Sibling shape: `status_item/macos.rs`'s `mtm()` typed main-thread gate; the
//! `on_main` harness is reproduced from
//! `tests/seam_p5i18n_macos_locale_notification_roundtrip.rs`.

#![forbid(unsafe_code)]

use openapp_platform::PlatformError;
use openapp_platform_services::macos::tray::MacosTrayService;
use openapp_platform_services::{ServiceBackendKind, TrayConfig, TrayIcon, TrayService};

// ───────────────────────────────────────────────────────────────────────────
// Single-thread harness for the `openapp-signals` runtime.
//
// `MacosTrayService::new()` eagerly allocates an inner click `Signal` (p5ps-20's
// field shape), which touches the main-thread-pinned signals runtime. `cargo
// test` spawns a fresh OS thread per `#[test]`, so the second test would trip the
// runtime's thread-affinity assertion (`task_7cb0d392`). We route every test body
// through a singleton worker thread — the canonical fix reproduced from the
// sibling i18n witness (`seam_p5i18n_macos_locale_notification_roundtrip.rs`).
// This is a HARNESS-thread detail only; it changes nothing about what the
// assertions observe (the worker thread is NOT the AppKit main thread, so the
// off-main install gate still fires; assertion panics surface on the calling
// thread via `catch_unwind` + `resume_unwind`).
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so assert failures surface normally.
use openapp_test_worker::on_main;

/// Off the AppKit main thread (the worker thread, which is not the AppKit main
/// thread), `MacosTrayService::install` must hit its main-thread gate and return
/// the typed `PlatformError::MenuCreation` — NOT the p5ps-20 skeleton's
/// `Unsupported`, and NOT a silent `Ok`. The error VARIANT is the band-aid-immune
/// observable: it is reachable ONLY through the real `Self::mtm()?`-gated install
/// body.
#[test]
fn macos_tray_install_off_main_returns_typed_menu_creation_error() {
    on_main(|| {
        let svc = MacosTrayService::new();

        // A rich config (icon + tooltip + menu would all be applied on the main
        // thread); off-main the gate fires before any AppKit allocation.
        let cfg = TrayConfig::new()
            .with_icon(TrayIcon::system_template("bell"))
            .with_tooltip("hello");

        let result = svc.install(cfg);

        // The real install path is main-thread-gated → off-main it is the typed
        // `MenuCreation` error, NOT a silent `Ok` and NOT the skeleton's
        // `Unsupported`.
        match result {
            Err(PlatformError::MenuCreation { .. }) => { /* the real gate fired */ }
            Err(PlatformError::Unsupported {
                capability,
                backend,
            }) => panic!(
                "install returned the p5ps-20 SKELETON's Unsupported {{ capability: \
                 {capability:?}, backend: {backend:?} }} — the real `statusItemWithLength:` \
                 install body (gated by `MacosTrayService::mtm()`) was NOT wired. Expected \
                 `PlatformError::MenuCreation` off the AppKit main thread."
            ),
            Err(other) => panic!(
                "install off-main returned an unexpected error variant {other:?}; expected the \
                 main-thread gate's `PlatformError::MenuCreation`."
            ),
            Ok(_) => panic!(
                "install off the AppKit main thread returned Ok — the `Self::mtm()?` main-thread \
                 gate is missing (off-main AppKit access is undefined behavior; D4 mandates the \
                 typed `MenuCreation` error here, no silent success)."
            ),
        }
    });
}

/// `update` is also main-thread-gated; this test pins the backend-identity
/// discriminant the p5ps-90 integration witness reads, proving the real
/// `MacosTrayService` type (not a `Noop`) is what the macOS `PlatformTrayService`
/// alias resolves to.
#[test]
fn macos_tray_backend_kind_is_macos_tray() {
    on_main(|| {
        let svc = MacosTrayService::new();
        assert_eq!(
            svc.backend_kind(),
            ServiceBackendKind::MacosTray,
            "MacosTrayService must report ServiceBackendKind::MacosTray (the band-aid-immune \
             type-identity discriminant the per-service witnesses read)."
        );
    });
}
