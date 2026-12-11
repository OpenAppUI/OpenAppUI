//! Structural / API witness for the **G109 print seam** — the platform-services
//! [`PrintService`] surface that hands PDF bytes to the OS print pipeline and
//! reports the outcome reactively.
//!
//! Module under test: `crates/openapp-platform-services/src/print.rs` — the
//! [`PrintService`] trait (`print_pdf(&[u8], Option<WindowId>) ->
//! ReadSignal<PrintOutcome>` + `backend_kind`), the [`PrintOutcome`] /
//! [`PrintFailure`] value enums, the always-exported [`NoopPrintService`]
//! non-macOS fallback, and the __test-support `MockPrintService` spy.
//!
//! The macOS real impl (`crate::macos::print::MacosPrintService`) lives in a
//! `#[cfg(target_os = "macos")]` FFI file (`src/macos/print.rs`) and PRESENTS a
//! system dialog when run, so it is NOT exercised here — its non-presenting
//! construction path is covered by the main-thread `tests/print_macos_smoke.rs`
//! harness=false target. This file covers the pure-Rust Mock / Noop / Signal /
//! enum surface that is reachable headlessly.
//!
//! # What this pins (the G109 seam contract)
//!
//! 1. **The seam exists.** `PrintService::print_pdf` takes the PDF bytes the
//!    consumer already renders plus an `Option<WindowId>` (sheet-attach target),
//!    and returns a `ReadSignal<PrintOutcome>` — reactive completion, NO callback
//!    (the house's reactive-by-design rule; a print is a discrete, one-shot
//!    lifecycle event whose result travels as a Signal).
//! 2. **The outcome-signal semantics.** A fresh job's signal is seeded
//!    `PrintOutcome::Pending`; the terminal outcome (`Completed` / `Cancelled` /
//!    `Failed(reason)`) is delivered by a later `Signal::set`, so a subscribed
//!    production `effect()` re-fires on the next `SignalRuntime::flush()` and
//!    observes the transition. This is the async-completion contract the macOS
//!    sheet path fulfils for real.
//! 3. **The honest non-macOS floor.** `NoopPrintService` reports
//!    `Failed(PrintFailure::Unsupported)` — NOT a dishonest `Completed`: an app
//!    that believes it printed when nothing happened is exactly the silent
//!    failure the house rejects (DECISIONS.md D4/D5).
//!
//! # AP#15 band-aid immunity
//!
//! Every assertion lands on a PRODUCTION observable:
//!   - the completion path is driven through the REAL signal seam (a production
//!     `effect()` subscribed to the returned `ReadSignal<PrintOutcome>` records each
//!     observed value into an ordered `Rc<RefCell<Vec<_>>>`), so a coalescing /
//!     decoupled / never-set producer fails the ordered-Vec assertion;
//!   - the `print_pdf` spy asserts the EXACT bytes + `Option<WindowId>` the mock
//!     recorded, so a stub that returns a signal without recording the job fails;
//!   - the `NoopPrintService` floor asserts the EXACT
//!     `PrintOutcome::Failed(PrintFailure::Unsupported)`, so a `Completed`-
//!     returning stub fails;
//!   - the `backend_kind()` discriminants assert the typed
//!     `ServiceBackendKind` value, not a `bool` / trace proxy.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::WindowId;
use openapp_platform_services::{
    MockPrintService, NoopPrintService, PrintFailure, PrintOutcome, PrintService,
    ServiceBackendKind,
};
use openapp_signals::{guarded_effect, ReadSignal, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// Singleton signals-runtime worker thread (the main-thread-affinity serializer),
// mirroring `airtight_url.rs` / `airtight_filesystem.rs`. All `Signal` /
// `SignalRuntime` / `MockPrintService` work in this binary routes through
// `g109_on_main` so signal work happens on ONE thread.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main as g109_on_main;

/// Subscribe a production `effect()` to `signal`, recording each observed
/// [`PrintOutcome`] into an ordered `Vec`. Returns `(seen, guard)` — the guard
/// must be held for the effect to stay live.
fn spy_outcomes(
    signal: ReadSignal<PrintOutcome>,
) -> (
    Rc<RefCell<Vec<PrintOutcome>>>,
    openapp_signals::EffectHandle,
) {
    let seen: Rc<RefCell<Vec<PrintOutcome>>> = Rc::new(RefCell::new(Vec::new()));
    let seen_eff = Rc::clone(&seen);
    let guard = guarded_effect(move || {
        seen_eff.borrow_mut().push(signal.get());
    });
    (seen, guard)
}

// ─────────────────────────────────────────────────────────────────────
// NoopPrintService — the honest non-macOS floor
// ─────────────────────────────────────────────────────────────────────

#[test]
fn noop_print_service_reports_unsupported_not_a_dishonest_completed() {
    g109_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopPrintService::new();
            let outcome = service.print_pdf(b"%PDF-1.4 fake", None);
            // The floor is `Failed(Unsupported)` — asserted EXACTLY so a
            // `Completed`-returning stub fails (D4/D5: no silent success).
            assert_eq!(
                outcome.get(),
                PrintOutcome::Failed(PrintFailure::Unsupported),
                "NoopPrintService must report Failed(Unsupported), never a \
                 dishonest Completed"
            );
            assert_eq!(
                service.backend_kind(),
                ServiceBackendKind::Noop,
                "NoopPrintService::backend_kind must be Noop"
            );
        });
    });
}

#[test]
// `NoopPrintService` is a unit struct; calling `default()` on it trips
// `clippy::default_constructed_unit_structs`, but this test's whole point is to
// exercise the `Default` impl the service carries for API parity with the other
// services — so the call is deliberate here.
#[allow(clippy::default_constructed_unit_structs)]
fn noop_print_service_default_matches_new() {
    g109_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopPrintService::default();
            let outcome = service.print_pdf(&[], Some(WindowId::MAIN));
            assert_eq!(
                outcome.get(),
                PrintOutcome::Failed(PrintFailure::Unsupported)
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// MockPrintService — the spy + the reactive completion contract
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_print_records_the_exact_bytes_and_window() {
    g109_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockPrintService::new();
            assert!(
                service.jobs().is_empty(),
                "a fresh MockPrintService has no recorded jobs"
            );
            let pdf = b"%PDF-1.7\n1 0 obj<<>>endobj".to_vec();
            let _sig = service.print_pdf(&pdf, Some(WindowId::MAIN));
            let jobs = service.jobs();
            assert_eq!(jobs.len(), 1, "print_pdf must record exactly one job");
            assert_eq!(
                jobs[0].0, pdf,
                "the recorded job must carry the EXACT PDF bytes passed in"
            );
            assert_eq!(
                jobs[0].1,
                Some(WindowId::MAIN),
                "the recorded job must carry the EXACT sheet-attach window"
            );
            assert_eq!(service.backend_kind(), ServiceBackendKind::Noop);
        });
    });
}

#[test]
fn mock_print_seeds_pending_then_delivers_the_terminal_outcome_reactively() {
    g109_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockPrintService::new();
            let sig = service.print_pdf(b"%PDF-1.4", None);

            // A fresh job's signal is seeded Pending — the subscribed effect
            // observes Pending before completion.
            let (seen, _guard) = spy_outcomes(sig);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![PrintOutcome::Pending],
                "a fresh print job's outcome signal is seeded Pending"
            );

            // The async completion is delivered by a LATER Signal::set — the
            // effect re-fires and observes the transition. A producer that
            // coalesced / decoupled / never set the terminal value would leave
            // the ordered Vec at [Pending].
            service.complete_last(PrintOutcome::Completed);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![PrintOutcome::Pending, PrintOutcome::Completed],
                "the terminal outcome must reach the subscribed effect via the \
                 real signal seam (Pending -> Completed)"
            );
        });
    });
}

#[test]
fn mock_print_can_deliver_cancelled_and_failed_outcomes() {
    g109_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Cancelled.
            let service = MockPrintService::new();
            let sig = service.print_pdf(b"%PDF", None);
            let (seen, _guard) = spy_outcomes(sig);
            SignalRuntime::flush();
            service.complete_last(PrintOutcome::Cancelled);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![PrintOutcome::Pending, PrintOutcome::Cancelled]
            );

            // Failed(reason) — the reason string travels intact.
            let service2 = MockPrintService::new();
            let sig2 = service2.print_pdf(b"%PDF", None);
            let (seen2, _guard2) = spy_outcomes(sig2);
            SignalRuntime::flush();
            service2.complete_last(PrintOutcome::Failed(PrintFailure::Backend(
                "the printer said no".to_owned(),
            )));
            SignalRuntime::flush();
            assert_eq!(
                *seen2.borrow(),
                vec![
                    PrintOutcome::Pending,
                    PrintOutcome::Failed(PrintFailure::Backend("the printer said no".to_owned())),
                ]
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// The trait is object-safe (dyn PrintService) — an app can hold a boxed
// backend chosen at runtime, exactly as the umbrella holds Platform*Service.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn print_service_is_object_safe() {
    g109_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service: Box<dyn PrintService> = Box::new(NoopPrintService::new());
            let outcome = service.print_pdf(b"%PDF", None);
            assert_eq!(
                outcome.get(),
                PrintOutcome::Failed(PrintFailure::Unsupported)
            );
            assert_eq!(service.backend_kind(), ServiceBackendKind::Noop);
        });
    });
}
