//! Seam test — D2 × L7 — EventLoop init failure-mode panic-name pin
//! (P3.3.2b sub-card of the P3.3.2 umbrella).
//!
//! **Matrix cell:** D2 (runtime panic safety) × L7 (platform layer).
//!
//! **Pinned contract.** `winit::event_loop::EventLoop::builder().build()`
//! can fail when the process FD budget is exhausted (the canonical
//! Unix cause; `RLIMIT_NOFILE` reached) or the display server is
//! unreachable. The `openapp-platform` runloop must surface that
//! failure with the canonical
//! `openapp_platform::app::EVENT_LOOP_INIT_PANIC_SUBSTRING`
//! substring (verbatim `"EventLoopInit"`) so a `grep` over a user
//! crash report unambiguously identifies the failure mode + an
//! actionable remediation hint ("raise `ulimit -n`" / "close FD-
//! leaking child processes") rides along with the panic payload.
//!
//! **What this test pins.**
//!
//! 1. The named-substring CONTRACT PIN: invoking
//!    [`require_event_loop_construction_succeeded`] with a synthetic
//!    `Err` (whose `Display` impl carries the upstream cause "FD
//!    exhausted (synthetic)") panics with a payload that contains the
//!    `"EventLoopInit"` substring.
//!
//! 2. The remediation-hint substring `"ulimit -n"` is present in the
//!    panic payload, witnessing that the helper attaches actionable
//!    diagnostics (not just a named tag).
//!
//! 3. The production helper [`name_event_loop_init_failure`] —
//!    invoked from the `run_app` call site — produces the same named
//!    substring inside the returned `PlatformError::WindowCreation`
//!    message. This is the AP#11 BINDING evidence: the production
//!    caller and the diagnostic helper share the substring, so a
//!    regression in one is caught by the test on the other.
//!
//! **Test-isolation discipline (Pitfall 5).** No shared static / no
//! thread-local flag. Each `#[test]` constructs its own synthetic
//! `Err` and invokes the helper directly. The `catch_unwind` boundary
//! per test prevents panic-payload bleed across tests.
//!
//! **Failure-mode triggering choice (card open-question #1).** This
//! test uses the `cfg(test)` injection point (a synthetic `Err`
//! carrying a `Display` cause) rather than real-state FD exhaustion
//! via `setrlimit(RLIMIT_NOFILE)`. Rationale:
//!
//! - **Portability.** `setrlimit` is POSIX-only; the test stays
//!   target-OS-agnostic this way.
//!
//! - **Process safety.** Dropping the host process's FD budget below
//!   winit's needs would break the rest of the test binary (cargo-
//!   test runs many tests inside one process; lowering FDs would
//!   contaminate sibling tests). Forking a subprocess via `Command`
//!   would be the safe POSIX path but adds 100+ LOC for a test that
//!   only needs to witness the substring shape.
//!
//! - **Pin scope.** The pin is the panic-payload SHAPE (the
//!   `"EventLoopInit"` substring + remediation hint), not the
//!   "winit really fails under low FDs" assertion. winit's own test
//!   suite covers the latter; OpenApp's responsibility is the
//!   diagnostic-shape preservation.
//!
//! See `docs/build/impl/p3-3-2b-d2-l7-eventloop-init-fd-exhaustion-panic-name.md`
//! for the full rationale + the sibling P3.3.2a / P3.3.2c context.

use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_platform::app::{
    name_event_loop_init_failure, require_event_loop_construction_succeeded,
    EVENT_LOOP_INIT_PANIC_SUBSTRING,
};

/// Synthetic upstream cause that stands in for a `winit::EventLoopError`
/// from FD exhaustion. Carries a `Display` impl whose text the helper
/// MUST surface inside the panic payload.
struct SyntheticFdExhaustedCause;

impl core::fmt::Display for SyntheticFdExhaustedCause {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "FD exhausted (synthetic D2 × L7 P3.3.2b cause)")
    }
}

/// Tier-1 pin: the diagnostic helper panics with the canonical
/// `"EventLoopInit"` substring on `Err`.
// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=mechanism-witness; mechanism=require_event_loop_construction_succeeded panics with canonical EVENT_LOOP_INIT_PANIC_SUBSTRING substring on synthetic Err — Tier-1 named-substring pin
#[test]
fn seam_d2_l7_event_loop_init_failure_panics_with_named_substring() {
    let synthetic_err: Result<(), SyntheticFdExhaustedCause> = Err(SyntheticFdExhaustedCause);

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        // Direct invocation: the helper takes its argument by value, so
        // there is no shared state — Pitfall 5 (cross-test contamination)
        // is structurally impossible.
        let _: () = require_event_loop_construction_succeeded(synthetic_err);
    }));

    let payload = outcome.expect_err(
        "require_event_loop_construction_succeeded must panic on Err(_); \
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
            EVENT_LOOP_INIT_PANIC_SUBSTRING
        );
    };

    assert!(
        message.contains(EVENT_LOOP_INIT_PANIC_SUBSTRING),
        "panic payload missing canonical D2 × L7 substring `{}` — got: {}",
        EVENT_LOOP_INIT_PANIC_SUBSTRING,
        message
    );
}

/// Tier-2 pin: the panic payload carries the remediation hint
/// `"ulimit -n"` so an end-user grep'ing a crash report sees the
/// actionable fix, not just a named tag.
// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=mechanism-witness; mechanism=require_event_loop_construction_succeeded panic payload carries ulimit -n remediation hint and verbatim synthetic upstream cause — Tier-2 remediation pin
#[test]
fn seam_d2_l7_event_loop_init_failure_panic_carries_remediation_hint() {
    let synthetic_err: Result<(), SyntheticFdExhaustedCause> = Err(SyntheticFdExhaustedCause);

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let _: () = require_event_loop_construction_succeeded(synthetic_err);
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
        message.contains("ulimit -n"),
        "panic payload missing remediation hint `ulimit -n` — got: {message}"
    );
    // The upstream cause must also be carried through verbatim so the
    // user sees WHICH FD allocation failed (not just "something failed").
    assert!(
        message.contains("FD exhausted (synthetic D2 × L7 P3.3.2b cause)"),
        "panic payload does not surface the upstream cause; \
         actionability pin broken — got: {message}"
    );
}

/// Tier-3 pin: the production path
/// (`name_event_loop_init_failure` — invoked from the `run_app` call
/// site via `map_err`) emits the same canonical substring. This is
/// the AP#11 BINDING witness: regressing either the production or the
/// diagnostic path is caught here.
// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=mechanism-witness; mechanism=production name_event_loop_init_failure emits same EVENT_LOOP_INIT_PANIC_SUBSTRING inside PlatformError::WindowCreation — Tier-3 AP#11 BINDING caller pin
#[test]
fn seam_d2_l7_event_loop_init_production_error_carries_named_substring() {
    let err = name_event_loop_init_failure(&SyntheticFdExhaustedCause);
    let rendered = format!("{err}");

    assert!(
        rendered.contains(EVENT_LOOP_INIT_PANIC_SUBSTRING),
        "production-path PlatformError missing canonical substring `{}` — got: {}",
        EVENT_LOOP_INIT_PANIC_SUBSTRING,
        rendered
    );
    assert!(
        rendered.contains("ulimit -n"),
        "production-path PlatformError missing remediation hint — got: {rendered}"
    );
    assert!(
        rendered.contains("FD exhausted (synthetic D2 × L7 P3.3.2b cause)"),
        "production-path PlatformError missing upstream cause — got: {rendered}"
    );
}

/// Tier-4 pin: the canonical substring literal is the verbatim
/// `"EventLoopInit"` value. A maker accidentally renaming the
/// constant to a different value (e.g., `"EventLoopFailure"`) breaks
/// this test before they can land the change.
// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=ship-gate; mechanism=EVENT_LOOP_INIT_PANIC_SUBSTRING const equals literal EventLoopInit verbatim — Tier-4 named-substring CONTRACT PIN catches refactor renames
#[test]
fn seam_d2_l7_event_loop_init_panic_substring_is_pinned_verbatim() {
    assert_eq!(
        EVENT_LOOP_INIT_PANIC_SUBSTRING, "EventLoopInit",
        "D2 × L7 P3.3.2b CONTRACT PIN: the canonical substring is `EventLoopInit` \
         — changing this literal requires a TEST_MATRIX.md §5 D2×L7 amendment \
         in the same atomic commit per phase-3.3 doctrine"
    );
}
