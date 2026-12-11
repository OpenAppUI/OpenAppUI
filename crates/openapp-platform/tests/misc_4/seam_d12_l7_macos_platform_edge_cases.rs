//! Card P3.3.12b — D12 × L7 macOS-platform edge-case enumeration
//! (cell flip ◐ → ✓).
//!
//! **Cell:** D12 (platform-specific behavior) × L7 (platform layer).
//! v0.1 is macOS-only; this file enumerates the L7-layer
//! macOS-platform edge cases the framework must honor at the NSApp
//! activation-policy + CADisplayLink-suspend / fullscreen-Space /
//! Mission-Control / sleep-wake boundary.
//!
//! ## Two coverage tiers
//!
//! **Tier A — Injection-feasible (THIS card; flips ✓):** NSApp
//! activation-policy disposition. The
//! [`openapp_platform::app::use_accessory_activation_policy`] helper
//! reads `OPENAPP_DUMP_FRAME` and routes both production call sites
//! (`build_attributes::with_active(false)` AND `run_app`'s
//! `EventLoopBuilder::with_activation_policy(.Accessory)`) through
//! one decision point. Tests T1-T3 below drive both env-var arms +
//! the const name pin.
//!
//! **Tier B — Real-state-only (THIS card; `#[ignore]` + §10
//! Phase-4 deferral):** CADisplayLink suspend/resume; fullscreen
//! Space switch; Mission Control invocation; sleep/wake. These
//! require real macOS OS-level state changes that cannot be
//! injected from a unit-test harness. Tests T4-T7 below are
//! `#[ignore]`-marked + carry the documented Phase-4 follow-on
//! shape (`cargo test --workspace -- --ignored` exposes them for
//! manual macOS smoke).
//!
//! # SEAM-TEST-TAXONOMY: D12×L7 (macOS platform edge cases)
//!
//! Witnesses the closure of D12×L7 ◐→✓ per
//! `docs/build/phase3.3/TEST_MATRIX.md §4 + §5 D12`. The P3.3.polish-
//! fix1 commit `27233e5` established the `.Accessory` policy under
//! `OPENAPP_DUMP_FRAME` gate; THIS card formalizes the disposition
//! as an AP#11 BINDING helper + pins both arms.
//!
//! # Cell overlap with P3.3.2 / P3.3.3 / P3.3.10 (umbrella Pitfall 3)
//!
//! P3.3.2 (`seam_d2_l7_eventloop_init_panic_name.rs` +
//! `seam_d2_l7_monitor_swap_panic_catch.rs`) closes D2×L7 (panic-
//! safety failure modes at the platform-init seam — EventLoop +
//! monitor-swap). P3.3.3 closes D3×L7 (NSAppearance-KVO observed-
//! state coherence). P3.3.10 closes D10×L7 (cross-thread platform
//! event ordering). This card closes D12×L7 (the macOS edge-case
//! enumeration). NO duplicate enumeration — each card's L7 cell is
//! a distinct concern axis.
//!
//! # Why `target_os = "macos"`-gated
//!
//! The `.Accessory` / `.Regular` NSApp activation-policy mapping is
//! pure macOS (winit translates `with_activation_policy` to
//! `NSApplicationActivationPolicy` on macOS only). The helper
//! [`use_accessory_activation_policy`] itself is target-OS-
//! agnostic — it returns a `bool` keyed off env-var presence — so
//! T1-T3 compile cross-target. T4-T7 are `#[ignore]`'d shells so
//! they compile cross-target without surfacing real-state platform
//! dependencies.
//!
//! # Production callers (AP#11)
//!
//! - `openapp_platform::app::OpenAppHandler::build_attributes` calls
//!   `use_accessory_activation_policy()` per new window; result
//!   gates `WindowAttributes::with_active(false)`.
//! - `openapp_platform::app::run_app` calls
//!   `use_accessory_activation_policy()` once at program start;
//!   result gates `EventLoopBuilder::with_activation_policy(
//!   ActivationPolicy::Accessory)` under `cfg(target_os = "macos")`.

#![deny(unsafe_code)]

use openapp_platform::app::{use_accessory_activation_policy, ACCESSORY_ACTIVATION_POLICY_ENV_VAR};

// ─────────────────────────────────────────────────────────────────────
// Env-var serialization
// ─────────────────────────────────────────────────────────────────────
//
// Tests in this file mutate `OPENAPP_DUMP_FRAME` via
// `std::env::set_var` / `remove_var`. The process-wide env is shared
// across cargo-test's parallel `#[test]` threads, so we serialize via
// a `Mutex` so two tests cannot race on the env. The lock is held for
// the entire test body, including the `use_accessory_activation_
// policy` call, so the env state observed is the state the test set.
//
// Restoration discipline: each test snapshots the prior env value at
// entry, sets the test-specific state, asserts, then restores the
// snapshot on exit. A `Drop`-implementing RAII guard would be
// cleaner but a `scopeguard`-free pattern keeps the dep tree minimal
// (we'd otherwise pull `scopeguard` just for this).

use std::sync::Mutex;

fn env_lock() -> &'static Mutex<()> {
    use std::sync::OnceLock;
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Capture the current env-var value (so the test restores it on
/// exit; some test invocations may have the var set by the parent
/// `cargo test` harness — e.g., `scripts/example_smoke.py`
/// invocations set it for subprocess spawns).
#[allow(unsafe_code)]
fn snapshot_and_clear_env() -> Option<std::ffi::OsString> {
    let prior = std::env::var_os(ACCESSORY_ACTIVATION_POLICY_ENV_VAR);
    // SAFETY for env mutation: serialized by `env_lock()`; cargo-test
    // process-wide env mutation is documented-unsafe but consistently
    // used across the workspace (see `seam_d2_l7_*.rs` siblings for
    // the same pattern). Per-test serialization makes it
    // observationally safe.
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::remove_test_env(ACCESSORY_ACTIVATION_POLICY_ENV_VAR) };
    prior
}

#[allow(unsafe_code)]
fn restore_env(prior: Option<std::ffi::OsString>) {
    match prior {
        // SAFETY: nextest process-per-test; no concurrent env readers
        Some(v) => unsafe {
            openapp_trace::test_env::set_test_env(ACCESSORY_ACTIVATION_POLICY_ENV_VAR, v)
        },
        // SAFETY: nextest process-per-test; no concurrent env readers
        None => unsafe {
            openapp_trace::test_env::remove_test_env(ACCESSORY_ACTIVATION_POLICY_ENV_VAR)
        },
    }
}

// ---------------------------------------------------------------------
// Sub-deliverable B Tier-A test 1 — env-unset → .Regular (production direct)
// ---------------------------------------------------------------------

/// **D12×L7 test 1.** Production direct invocation (the user runs
/// `cargo run -p <example>` interactively; `OPENAPP_DUMP_FRAME` is
/// NOT set) MUST take the `.Regular` activation policy: Dock icon
/// appears, NSApp foregrounds, keyboard focus moves to the new
/// window. This pins the
/// `use_accessory_activation_policy() == false` arm.
///
/// Mutation-resistance witness — a maker who edits the helper to
/// return `true` unconditionally (e.g., accidentally flips the
/// `is_some()` to `is_none()`) breaks the production direct path:
/// the app silently launches without a Dock icon and the user
/// cannot Cmd-Tab to it. The assert below catches that.
// SEAM-TEST-TAXONOMY: cell=D12 × L7; kind=mechanism-witness; mechanism=use_accessory_activation_policy returns false when ACCESSORY_ACTIVATION_POLICY_ENV_VAR is unset — production direct cargo-run path takes .Regular policy with Dock icon
#[test]
fn seam_d12_l7_env_unset_takes_regular_activation_policy() {
    let _guard = env_lock().lock().expect("env mutex poisoned");
    let prior = snapshot_and_clear_env();

    assert!(
        !openapp_env::configured(ACCESSORY_ACTIVATION_POLICY_ENV_VAR),
        "D12×L7 test 1 PRE: env-var must be unset before the assert."
    );

    let use_accessory = use_accessory_activation_policy();
    assert!(
        !use_accessory,
        "D12×L7 test 1: env-unset (production direct cargo run) MUST \
         take .Regular activation policy (helper returns false). A \
         regression here breaks interactive launches — the app would \
         silently launch without a Dock icon, no Cmd-Tab affordance."
    );

    restore_env(prior);
}

// ---------------------------------------------------------------------
// Sub-deliverable B Tier-A test 2 — env-set → .Accessory (subprocess test)
// ---------------------------------------------------------------------

/// **D12×L7 test 2.** Subprocess test invocations (the
/// `scripts/example_smoke.py` gate leg sets
/// `OPENAPP_DUMP_FRAME=/path/to.png` per spawn) MUST take the
/// `.Accessory` activation policy: no Dock icon, no Spaces yank,
/// no aggressive activation — but windows still render so the
/// per-frame PNG dump path remains live. Pins the
/// `use_accessory_activation_policy() == true` arm.
///
/// Mutation-resistance witness — a maker who edits the helper to
/// require a SPECIFIC env-var VALUE (e.g., `== "1"`) instead of
/// just presence breaks the harness which sets the PATH as the
/// value. The assert below uses a path-shaped value to catch that.
// SEAM-TEST-TAXONOMY: cell=D12 × L7; kind=mechanism-witness; mechanism=use_accessory_activation_policy returns true when ACCESSORY_ACTIVATION_POLICY_ENV_VAR is set to path-valued AND empty-valued strings — presence-only gate per helper rustdoc
#[test]
#[allow(unsafe_code)]
fn seam_d12_l7_env_set_takes_accessory_activation_policy() {
    let _guard = env_lock().lock().expect("env mutex poisoned");
    let prior = snapshot_and_clear_env();

    // The harness sets the env-var to a per-spawn PNG path; mirror
    // that shape (NOT just "1") so a regression to "must equal '1'"
    // gating is caught.
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe {
        openapp_trace::test_env::set_test_env(
            ACCESSORY_ACTIVATION_POLICY_ENV_VAR,
            "/tmp/p3_3_12b_iso_dump_frame.png",
        )
    };

    let use_accessory = use_accessory_activation_policy();
    assert!(
        use_accessory,
        "D12×L7 test 2: env-set (subprocess harness path-valued) MUST \
         take .Accessory activation policy (helper returns true). A \
         regression here re-introduces the user-observable Spaces-yank \
         bug that `27233e5` polish + P3.3.polish-fix1 closed."
    );

    // Also pin the EMPTY-value arm: macOS sometimes sets env-vars to
    // empty strings via shell expansion; the helper documented to
    // gate on PRESENCE not value, so empty string ALSO flips to
    // `.Accessory`.
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::set_test_env(ACCESSORY_ACTIVATION_POLICY_ENV_VAR, "") };
    let use_accessory_empty = use_accessory_activation_policy();
    assert!(
        use_accessory_empty,
        "D12×L7 test 2 empty-arm: env-var set to empty string still \
         flips .Accessory (presence-only gate per helper rustdoc)."
    );

    restore_env(prior);
}

// ---------------------------------------------------------------------
// Sub-deliverable B Tier-A test 3 — env-var const literal pin
// ---------------------------------------------------------------------

/// **D12×L7 test 3.** Tier-4 literal pin. The
/// [`ACCESSORY_ACTIVATION_POLICY_ENV_VAR`] const MUST be exactly
/// `"OPENAPP_DUMP_FRAME"`. A future maker who renames the env-var
/// (e.g., `"OPENAPP_FRAME_DUMP"` per a refactor) fails this test
/// RED before shipping; the `scripts/example_smoke.py` gate leg
/// AND any documentation that references the original name would
/// otherwise silently break.
///
/// This is the same shape as the
/// `EVENT_LOOP_INIT_PANIC_SUBSTRING = "EventLoopInit"` /
/// `MONITOR_SWAP_PANIC_SUBSTRING = "MonitorSwap"` literal pins
/// landed by P3.3.2b / P3.3.2c — Tier-4 in the named-substring
/// CONTRACT PIN taxonomy.
// SEAM-TEST-TAXONOMY: cell=D12 × L7; kind=ship-gate; mechanism=ACCESSORY_ACTIVATION_POLICY_ENV_VAR const equals literal OPENAPP_DUMP_FRAME — Tier-4 named-substring CONTRACT PIN catches refactor renames before shipping breakage to the example-smoke leg + docs
#[test]
fn seam_d12_l7_activation_policy_env_var_literal_pin() {
    assert_eq!(
        ACCESSORY_ACTIVATION_POLICY_ENV_VAR, "OPENAPP_DUMP_FRAME",
        "D12×L7 test 3: ACCESSORY_ACTIVATION_POLICY_ENV_VAR literal \
         pin. A rename of the env-var breaks the \
         `scripts/example_smoke.py` gate leg (was `tests/common/run_app_dump.rs`) + every doc / impl-\
         doc / PR-description that cites it. If you must rename, do \
         it ATOMICALLY with the harness + docs + this pin update."
    );
}

// ---------------------------------------------------------------------
// Sub-deliverable B Tier-B test 4 — Fullscreen Space switch (real-state)
// ---------------------------------------------------------------------

/// **D12×L7 test 4 (REAL-STATE; `#[ignore]`'d).** When the user is
/// in a macOS fullscreen Space and launches an app with `.Regular`
/// activation policy, NSApp foreground-activation pops the user
/// OUT of their Space. The `.Accessory` arm suppresses this (the
/// P3.3.polish-fix1 BINDING fix). Mechanical CI cannot witness
/// the user-observable Space switch — it requires a logged-in
/// macOS GUI session in a fullscreen Space + manual launch.
///
/// **Disposition (per §10):** Phase-4 follow-on. The `#[ignore]`
/// marker keeps the test in the file (so `cargo test -- --ignored`
/// on a macOS workstation runs it manually); a Phase-4 maker may
/// invest in AppleScript-driven Space management to mechanize it.
///
/// **Manual-smoke procedure (BINDING per card-spec pitfall):**
///
/// 1. Open Mission Control; create a fullscreen Space (drag any
///    app to the right edge of the Spaces bar).
/// 2. Enter the fullscreen Space.
/// 3. From a Terminal: `OPENAPP_DUMP_FRAME=/tmp/x.png cargo run -p
///    counter`. Expect: NO Space switch; the Terminal stays in the
///    fullscreen Space; the counter window renders elsewhere (the
///    `.Accessory` policy means it does not foreground over the
///    Terminal).
/// 4. From the same Terminal: `cargo run -p counter` (no env-var).
///    Expect: Space switches out of the fullscreen Space to the
///    default Space; the counter window foregrounds. This is the
///    `.Regular` policy — appropriate for interactive use.
// SEAM-TEST-TAXONOMY: cell=D12 × L7; kind=diagnostic; mechanism=manual-smoke shell for fullscreen Space switch under .Accessory policy — Tier-B real-state ignored test documenting Phase-4 maker procedure
#[test]
#[ignore = "macOS real-state only; runs manually with --ignored. Requires fullscreen Space."]
fn seam_d12_l7_fullscreen_space_switch_under_accessory() {
    // Body intentionally elided — the test is `#[ignore]`'d. The
    // documentation block above is the actionable witness; a
    // Phase-4 maker may invest in AppleScript-driven Space
    // management to mechanize. Until then, the manual-smoke
    // procedure in the rustdoc IS the witness.
    //
    // We do exercise the helper itself to ensure the file isn't
    // wholly dead code (compilation-only test would still run when
    // `--ignored` is passed):
    let _ = use_accessory_activation_policy();
}

// ---------------------------------------------------------------------
// Sub-deliverable B Tier-B test 5 — Mission Control invocation (real-state)
// ---------------------------------------------------------------------

/// **D12×L7 test 5 (REAL-STATE; `#[ignore]`'d).** Mission Control
/// (F3 / Ctrl-Up / four-finger swipe) suspends per-window
/// rendering until dismissed; the framework's `request_redraw` +
/// CADisplayLink-driven animation loops must pause cleanly + resume
/// on dismiss without dropped frames. Mechanical CI cannot invoke
/// Mission Control.
///
/// **Disposition (per §10):** Phase-4 follow-on. The `cargo xtask`
/// stack does not currently include a Mission-Control-invocation
/// adapter; a future card may add an AppleScript bridge.
///
/// **Manual-smoke procedure:**
///
/// 1. Launch any example app (e.g., `cargo run -p counter`).
/// 2. Press F3 (or Ctrl-Up). Mission Control opens; observe the
///    app's window thumbnail.
/// 3. Click the thumbnail (or press Escape). The window resumes;
///    interactivity must work immediately (no dropped first click).
/// 4. Repeat 2-3 with `OPENAPP_DUMP_FRAME` set; the per-frame PNG
///    dump path must still complete after Mission Control dismiss.
// SEAM-TEST-TAXONOMY: cell=D12 × L7; kind=diagnostic; mechanism=manual-smoke shell for Mission Control invocation under .Accessory policy — Tier-B real-state ignored test documenting Phase-4 maker procedure
#[test]
#[ignore = "macOS real-state only; runs manually with --ignored. Requires Mission Control."]
fn seam_d12_l7_mission_control_invocation_pauses_cleanly() {
    let _ = use_accessory_activation_policy();
}

// ---------------------------------------------------------------------
// Sub-deliverable B Tier-B test 6 — Sleep/wake (real-state)
// ---------------------------------------------------------------------

/// **D12×L7 test 6 (REAL-STATE; `#[ignore]`'d).** Display sleep /
/// system sleep / wake cycles must preserve per-window state (the
/// signal scope, the widget arena, the paint cache) without
/// re-initializing the runtime. CADisplayLink suspends + resumes
/// across sleep; the framework's wake-policy state machine (ARCH
/// §12.2) must absorb the discontinuity. Mechanical CI cannot
/// invoke real sleep/wake.
///
/// **Disposition (per §10):** Phase-4 follow-on. `pmset` /
/// `caffeinate` are macOS CLI bridges to system power; a future
/// maker may invest in scripting them, but the surface (display
/// sleep vs system sleep vs deep sleep) varies and the manual-
/// smoke procedure remains the BINDING acceptance witness.
///
/// **Manual-smoke procedure:**
///
/// 1. Launch any example app (e.g., `cargo run -p widget-showcase`).
/// 2. Interact with the app (type / scroll / click).
/// 3. `pmset displaysleepnow` (or wait for the display sleep
///    timeout). Display sleeps; app paint loop pauses.
/// 4. Wake the display (move the mouse / press a key).
/// 5. Resume interaction. The widget arena state, signal values,
///    and paint cache MUST be preserved across the sleep cycle
///    (no widget re-initialization; no signal re-creation).
/// 6. Repeat for system sleep (`pmset sleepnow`) + wake.
// SEAM-TEST-TAXONOMY: cell=D12 × L7; kind=diagnostic; mechanism=manual-smoke shell for display+system sleep/wake CADisplayLink discontinuity per ARCH 12.2 wake-policy — Tier-B real-state ignored documenting pmset/caffeinate procedure
#[test]
#[ignore = "macOS real-state only; runs manually with --ignored. Requires sleep/wake."]
fn seam_d12_l7_sleep_wake_preserves_runtime_state() {
    let _ = use_accessory_activation_policy();
}

// ---------------------------------------------------------------------
// Sub-deliverable B Tier-B test 7 — CADisplayLink suspend/resume (real-state)
// ---------------------------------------------------------------------

/// **D12×L7 test 7 (REAL-STATE; `#[ignore]`'d).** CADisplayLink
/// (macOS's vsync callback infrastructure backing winit's
/// `request_redraw`) suspends when the application is hidden (Cmd-H
/// / Cmd-M / Hide Others) and resumes on un-hide. The framework's
/// animation loops must pause without dropping queued frames.
/// Mechanical CI can simulate Cmd-H via AppleScript but the
/// CADisplayLink suspend timing is unobservable from Rust — a
/// proper test requires probing the vsync callback rate, which
/// winit does not expose.
///
/// **Disposition (per §10):** Phase-4 follow-on. The
/// `request_redraw` rate observation lives in the winit shim layer;
/// a future card may add an observable-rate accessor.
///
/// **Manual-smoke procedure:**
///
/// 1. Launch `cargo run -p widget-showcase` (which has visible
///    animation — sidebar expand collapse + button hover ripple).
/// 2. Interact: hover Button → ripple animates (animation start).
/// 3. Cmd-H (Hide). App is hidden; CADisplayLink suspends.
/// 4. Cmd-Tab back to the app. The previously-running ripple
///    animation must resume cleanly (no jump-to-final-state, no
///    dropped intermediate frame).
// SEAM-TEST-TAXONOMY: cell=D12 × L7; kind=diagnostic; mechanism=manual-smoke shell for CADisplayLink suspend/resume on Cmd-H hide cycle — Tier-B real-state ignored documenting winit request_redraw vsync absence
#[test]
#[ignore = "macOS real-state only; runs manually with --ignored. Requires Cmd-H suspend cycle."]
fn seam_d12_l7_cadisplaylink_suspend_resume_on_hide() {
    let _ = use_accessory_activation_policy();
}
