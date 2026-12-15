//! Seam test — D2 × L7 — Monitor-swap failure-mode panic-name pin
//! (P3.3.2c sub-card of the P3.3.2 umbrella; **closure carrier** for the
//! D2×L7 cell verdict flip ◐ Partial → ✓ Covered).
//!
//! **Matrix cell:** D2 (runtime panic safety) × L7 (platform layer).
//!
//! **Pinned contract.** A monitor / display hot-swap during runtime
//! (cable yanked, display sleep/wake, macOS Spaces transition, multi-
//! monitor disconnect, GPU-driver flap) can leave the winit monitor-
//! list cache or the softbuffer surface in a stale state. The
//! follow-on surface re-resize fails with a platform error; the
//! `openapp-platform` runloop must surface that failure with the
//! canonical
//! `openapp_platform::app::MONITOR_SWAP_PANIC_SUBSTRING`
//! substring (verbatim `"MonitorSwap"`) so a `grep` over a user crash
//! report unambiguously identifies the failure mode + an actionable
//! remediation enumeration ("re-plug the display" / "force a window
//! re-create via Cmd+W / Cmd+N" / "restart the app") rides along with
//! the panic / log payload.
//!
//! **What this test pins.**
//!
//! 1. The named-substring CONTRACT PIN: invoking
//!    [`require_monitor_swap_succeeded`] with a synthetic `Err`
//!    (whose `Display` impl carries an upstream cause "softbuffer
//!    surface stale after monitor swap (synthetic)") panics with a
//!    payload that contains the `"MonitorSwap"` substring.
//!
//! 2. The remediation-enumeration substring `"re-plug"` is present in
//!    the panic payload, witnessing that the helper attaches
//!    actionable diagnostics (not just a named tag).
//!
//! 3. The production helper [`name_monitor_swap_failure`] — invoked
//!    from the `OpenAppHandler::resize` call site on
//!    `softbuffer::Surface::resize` failure — produces the same named
//!    substring inside the returned `PlatformError::WindowCreation`
//!    message. This is the AP#11 BINDING evidence: the production
//!    caller and the diagnostic helper share the substring, so a
//!    regression in one is caught by the test on the other.
//!
//! **Test-isolation discipline (Pitfall 5).** No shared static / no
//! thread-local flag. Each `#[test]` constructs its own synthetic
//! `Err` and invokes the helper directly. The `catch_unwind` boundary
//! per test prevents panic-payload bleed across tests. This mirrors
//! the P3.3.2b sibling's by-value `Result` argument pattern exactly.
//!
//! **Failure-mode triggering choice (card open-question #1, #3).**
//! This test uses the `cfg(test)` injection point (a synthetic `Err`
//! carrying a `Display` cause) rather than real-state monitor hot-swap
//! at the OS level. Rationale:
//!
//! - **Mechanical infeasibility.** Real monitor hot-swap requires
//!   physical cable manipulation (or USB-C hub disconnect at the kernel
//!   level); not reproducible in unattended CI. The macOS Spaces
//!   transition API is private; the Wayland output-removal API
//!   requires a compositor running in the test harness.
//!
//! - **Portability.** Synthetic-`Err` injection stays target-OS-
//!   agnostic (macOS / Linux / Windows compile + run identically).
//!   `#[cfg(target_os = "macos")]` gating would needlessly fragment
//!   the trio's pin coverage; the P3.3.2a sibling is macOS-only
//!   because `MainThreadMarker` is a macOS-specific API, but the
//!   monitor-swap pin is cross-platform by design.
//!
//! - **Pin scope.** The pin is the panic-payload SHAPE (the
//!   `"MonitorSwap"` substring + remediation hint), not the "winit /
//!   softbuffer really fails under a hot-swap" assertion. Their own
//!   test suites cover the latter; OpenApp's responsibility is the
//!   diagnostic-shape preservation across refactors.
//!
//! Real-state monitor-swap remains a forward-pin for a future Phase
//! 3.x card if it ever needs to be witnessed at the OS level (likely
//! via a `display-test`-style harness on macOS that drives the
//! `CGDisplay` API).
//!
//! See `docs/build/impl/p3-3-2c-d2-l7-monitor-swap-panic-catch.md`
//! for the full rationale + the sibling P3.3.2a / P3.3.2b context.

use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_platform::app::{
    name_monitor_swap_failure, require_monitor_swap_succeeded, MONITOR_SWAP_PANIC_SUBSTRING,
};

/// Synthetic upstream cause that stands in for a
/// `softbuffer::SoftBufferError` (or similar) emitted after a monitor
/// hot-swap. Carries a `Display` impl whose text the helper MUST
/// surface inside the panic payload.
struct SyntheticMonitorSwapCause;

impl core::fmt::Display for SyntheticMonitorSwapCause {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "softbuffer surface stale after monitor swap (synthetic D2 × L7 P3.3.2c cause)"
        )
    }
}

/// Tier-1 pin: the diagnostic helper panics with the canonical
/// `"MonitorSwap"` substring on `Err`.
// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=mechanism-witness; mechanism=require_monitor_swap_succeeded panics with canonical MONITOR_SWAP_PANIC_SUBSTRING substring on synthetic Err — Tier-1 named-substring pin
#[test]
fn seam_d2_l7_monitor_swap_failure_panics_with_named_substring() {
    let synthetic_err: Result<(), SyntheticMonitorSwapCause> = Err(SyntheticMonitorSwapCause);

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        // Direct invocation: the helper takes its argument by value, so
        // there is no shared state — Pitfall 5 (cross-test contamination)
        // is structurally impossible.
        let _: () = require_monitor_swap_succeeded(synthetic_err);
    }));

    let payload = outcome.expect_err(
        "require_monitor_swap_succeeded must panic on Err(_); \
         the diagnostic-shape pin is broken if it returns",
    );

    // Coerce the panic payload back to a string so we can substring-
    // match the canonical pin. The helper panics via `panic!("{err}")`
    // where `err: PlatformError`, so the payload is a `String` (not a
    // `&'static str`).
    let message: String = if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else {
        panic!(
            "panic payload was neither String nor &'static str; \
             diagnostic-shape pin requires a stringified payload to grep \
             for the `{}` substring",
            MONITOR_SWAP_PANIC_SUBSTRING
        );
    };

    assert!(
        message.contains(MONITOR_SWAP_PANIC_SUBSTRING),
        "panic payload missing canonical D2 × L7 substring `{}` — got: {}",
        MONITOR_SWAP_PANIC_SUBSTRING,
        message
    );
}

/// Tier-2 pin: the panic payload carries the remediation enumeration
/// `"re-plug"` so an end-user grep'ing a crash report sees the
/// actionable fix, not just a named tag. The upstream cause is also
/// surfaced verbatim so the user sees WHICH downstream operation
/// failed.
// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=mechanism-witness; mechanism=require_monitor_swap_succeeded panic payload carries re-plug remediation hint and verbatim synthetic upstream cause — Tier-2 remediation pin
#[test]
fn seam_d2_l7_monitor_swap_failure_panic_carries_remediation_hint() {
    let synthetic_err: Result<(), SyntheticMonitorSwapCause> = Err(SyntheticMonitorSwapCause);

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let _: () = require_monitor_swap_succeeded(synthetic_err);
    }));

    let payload = outcome.expect_err(
        "remediation-hint pin requires the helper to panic; if this \
         returned Ok the helper has a logic bug separate from the \
         substring pin",
    );

    let message: String = if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else {
        panic!("panic payload not stringifiable; remediation-hint pin cannot proceed");
    };

    assert!(
        message.contains("re-plug"),
        "panic payload missing remediation hint `re-plug` — got: {message}"
    );
    // The upstream cause must also be carried through verbatim so the
    // user sees WHICH downstream operation failed (not just "something
    // failed").
    assert!(
        message.contains(
            "softbuffer surface stale after monitor swap (synthetic D2 × L7 P3.3.2c cause)"
        ),
        "panic payload does not surface the upstream cause; \
         actionability pin broken — got: {message}"
    );
}

/// Tier-3 pin: the production path
/// (`name_monitor_swap_failure` — invoked from the
/// `OpenAppHandler::resize` call site via `softbuffer::Surface::resize`
/// `if let Err`) emits the same canonical substring. This is the
/// AP#11 BINDING witness: regressing either the production or the
/// diagnostic path is caught here.
// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=mechanism-witness; mechanism=production name_monitor_swap_failure emits same MONITOR_SWAP_PANIC_SUBSTRING inside PlatformError::WindowCreation from OpenAppHandler::resize softbuffer::Surface::resize failure — Tier-3 AP#11 BINDING caller pin
#[test]
fn seam_d2_l7_monitor_swap_production_error_carries_named_substring() {
    let err = name_monitor_swap_failure(&SyntheticMonitorSwapCause);
    let rendered = format!("{err}");

    assert!(
        rendered.contains(MONITOR_SWAP_PANIC_SUBSTRING),
        "production-path PlatformError missing canonical substring `{}` — got: {}",
        MONITOR_SWAP_PANIC_SUBSTRING,
        rendered
    );
    assert!(
        rendered.contains("re-plug"),
        "production-path PlatformError missing remediation hint — got: {rendered}"
    );
    assert!(
        rendered.contains(
            "softbuffer surface stale after monitor swap (synthetic D2 × L7 P3.3.2c cause)"
        ),
        "production-path PlatformError missing upstream cause — got: {rendered}"
    );
}

/// Tier-4 pin: the canonical substring literal is the verbatim
/// `"MonitorSwap"` value. A maker accidentally renaming the constant
/// to a different value (e.g., `"DisplayHotSwap"`) breaks this test
/// before they can land the change.
// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=ship-gate; mechanism=MONITOR_SWAP_PANIC_SUBSTRING const equals literal MonitorSwap verbatim — Tier-4 named-substring CONTRACT PIN catches refactor renames
#[test]
fn seam_d2_l7_monitor_swap_panic_substring_is_pinned_verbatim() {
    assert_eq!(
        MONITOR_SWAP_PANIC_SUBSTRING, "MonitorSwap",
        "D2 × L7 P3.3.2c CONTRACT PIN: the canonical substring is `MonitorSwap` \
         — changing this literal requires a TEST_MATRIX.md §5 D2×L7 amendment \
         in the same atomic commit per phase-3.3 doctrine"
    );
}
