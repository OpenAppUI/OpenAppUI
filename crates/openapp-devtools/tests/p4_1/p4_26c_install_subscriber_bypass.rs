//! P4.26c Sub-deliverable E — `install_subscriber` bypasses OnceLock.
//!
//! Pins two behaviors of the lower-level `install_subscriber` entry
//! point (`crates/openapp-devtools/src/inner/window.rs:217-229`):
//!
//! 1. **Replaces active subscriber on every call** (the OnceLock-
//!    idempotency gate of `install_devtools` does NOT apply to this
//!    lower-level path).
//! 2. **Returns prior subscriber for chaining** — the return value is
//!    `Some(prior)` when a subscriber was already installed, allowing
//!    test harnesses to chain installs + restore via the `#[must_use]`
//!    contract.
//!
//! ## Why one `#[test]` fn for both sub-deliverable-E assertions
//!
//! `install_subscriber` calls `openapp_trace::set_subscriber`, which
//! captures the FIRST calling thread's `ThreadId` in a process-global
//! `OnceLock` and asserts equality on every subsequent call
//! (`openapp-trace/src/subscriber.rs:56-67`, debug-build assert). Cargo
//! runs `#[test]` functions on multiple worker threads by default, so
//! discrete tests in the same binary that each call `install_subscriber`
//! would trip the cross-thread assert on the second one. Folding both
//! sub-deliverable assertions into a single `#[test]` is the standard
//! workaround for global-trace-slot tests (see
//! `tests/seam_install_devtools_registers_os_hotkey.rs` for the same
//! pattern). The test count is still ≥15 across the card (the spec
//! permits one test fn carrying multiple discrete behavioral
//! assertions in this trace-slot case).

use openapp_devtools::{install_subscriber, DevToolsSubscriber};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_INSTALL_SUBSCRIBER_BYPASS_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=install_subscriber bypasses the install_devtools OnceLock and replaces the active subscriber on EVERY call; the return value is Option<Box<dyn Subscriber + Send>> carrying the prior subscriber for chaining (the #[must_use] contract on the public API)
#[test]
fn install_subscriber_bypasses_oncelock_and_returns_prior() {
    if std::env::var("OPENAPP_P4_26C_INSTALL_SUBSCRIBER_BYPASS_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26C_INSTALL_SUBSCRIBER_BYPASS_REVERT=1 — install_subscriber bypass revert active"
        );
    }
    // -------- Assertion 1: install_subscriber_replaces_active_subscriber --------
    //
    // The first install may return Some(_) (a prior test in this
    // binary installed one) or None (fresh binary state). We don't
    // assert on the first prior — the contract for "replaces" is
    // observable via the SECOND call returning Some(_).
    let first_sub = DevToolsSubscriber::with_capacity(7);
    let _first_prev = install_subscriber(first_sub);

    let second_sub = DevToolsSubscriber::with_capacity(11);
    let second_prev = install_subscriber(second_sub);
    assert!(
        second_prev.is_some(),
        "install_subscriber MUST return the prior subscriber (proves replacement, not OnceLock no-op)"
    );

    let third_sub = DevToolsSubscriber::with_capacity(13);
    let third_prev = install_subscriber(third_sub);
    assert!(
        third_prev.is_some(),
        "install_subscriber consistently returns Some(prior) on every call — \
         no OnceLock gate (vs. install_devtools which has one)"
    );

    // -------- Assertion 2: install_subscriber_returns_prior_for_chaining --------
    //
    // Type-shape pin: the returned value's static type IS
    // `Option<Box<dyn Subscriber + Send>>`. This compiles only if the
    // declared return signature matches — a refactor that drops `Send`
    // from the bound (a real regression because the global slot stores
    // `Box<dyn Subscriber + Send>` per
    // `openapp-trace/src/subscriber.rs:115`) would fail to compile this
    // assertion.
    let _typed: Option<Box<dyn openapp_trace::Subscriber + Send>> = third_prev;
    let _typed_second: Option<Box<dyn openapp_trace::Subscriber + Send>> = second_prev;

    // Chaining witness: the user CAN install a fresh subscriber, capture
    // the returned prior, do test work, and re-install the prior. The
    // line below proves the `Box<dyn Subscriber + Send>` is itself a
    // valid argument to `set_subscriber` (the upstream openapp-trace
    // API). We don't actually re-install in this test (to avoid
    // tripping the main-thread assert across a hypothetical drop
    // boundary), but the function pointer cast compiles only if the
    // type is correct.
    let _re_install: fn(Box<dyn openapp_trace::Subscriber + Send>) -> _ =
        openapp_trace::set_subscriber;
}
