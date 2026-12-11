//! GREEN acceptance witness (greenfield, compile-then-behave) —
//! Phase 5.0-platform-services card **p5ps-17** (SingleInstance service).
//!
//! **Authored at execution** (the `MockSingleInstanceService` symbol did not
//! exist before p5ps-17), shaped to GREEN against the freshly-landed real API
//! and to re-RED if the wiring is reverted (AP#18). This is the band-aid-immune
//! (AP#15) behavioral acceptance for the forwarded-args secondary-launch signal
//! path.
//!
//! # The genuine downstream observable (AP#15)
//!
//! The load-bearing observable is the ordered `Rc<RefCell<Vec<Vec<String>>>>` a
//! PRODUCTION `Event::subscribe()` subscribed to
//! `MockSingleInstanceService::secondary_launches()` APPENDS each observed
//! `Some(args)` into — never a return value, a getter on the source, a trace, or
//! a `NextWake` proxy. The production path under test:
//!
//!   `trigger_secondary_launch(["--open", "doc.txt"])`
//!     → `Event::fire(Some(["--open", "doc.txt"]))` on the INNER signal  (one set per call)
//!   `SignalRuntime::flush()`
//!     → the subscribed effect re-runs, reads `Some([...])`, pushes the Vec
//!   `trigger_secondary_launch(["--new-window"])` → set → flush → pushes that Vec
//!
//! The accumulator must equal EXACTLY `[["--open","doc.txt"], ["--new-window"]]`
//! in order — pinning the full payload contract: order (the sequence of
//! launches), each launch's argv length, AND each element's identity/order.
//!
//! # The mutations that flip this seam RED (AP#18 revert-replay)
//!
//! This GREEN seam is falsifiable against each wiring sub-step independently —
//! reverting any of these MUST re-RED the ordered-Vec assertion:
//!
//!   1. **Dropped `Event::fire`** — if `trigger_secondary_launch` merely stored
//!      the args in a plain field (no `Event::fire`), the effect never re-fires →
//!      the accumulator stays EMPTY → FAILS.
//!   2. **Decoupled signal** — if `secondary_launches()` returned a
//!      different / fresh signal than the one `trigger_secondary_launch` writes,
//!      the effect subscribes to a signal that never receives the writes → the
//!      accumulator stays EMPTY → FAILS.
//!   3. **Coalescing producer** — if both launches were `set` before a single
//!      flush, `Event::fire` coalesces to the latest value before flush
//!      (`crates/openapp-signals/src/signal.rs`), so the effect fires ONCE with
//!      the last argv → the accumulator is `[["--new-window"]]` ≠ the ordered
//!      pair → FAILS. This pins the **one-occurrence-per-fire** discrete-event contract.
//!   4. **Reorder / drop / mutate the argv** in `trigger_secondary_launch` — the
//!      exact ordered `assert_eq!` FAILS (the forwarded argv is the exact list
//!      the primary acts on).
//!
//! A `trigger_secondary_launch` that does the genuine per-call
//! `Event::fire(Some(args))` and a `secondary_launches()` that returns the
//! same signal it writes are the ONLY wiring that satisfies the ordered-Vec
//! assertion.
//!
//! # DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken the assertion
//!
//! Committed AP#15 acceptance witness on `main`. See
//! `docs/build/phase5.0-platform-services/INDEX.md` (card p5ps-17) +
//! `DECISIONS.md` §SingleInstance (D1/D2/D3). Sibling shape: the shipped url seam
//! `tests/seam_p5ps_url_deep_link_mock_to_signal.rs` and the locale seam
//! `tests/seam_p5i18n_locale_source_mock_to_signal.rs` (the only difference: a
//! `Vec<String>` argv payload accumulated into a `Vec<Vec<String>>` of launches,
//! since the discrete-event stream fires once per secondary launch).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform_services::{MockSingleInstanceService, SingleInstanceService};
use openapp_signals::{SignalRuntime, SignalScope};

/// The ordered forwarded-args secondary-launch stream flows through the
/// PRODUCTION signal path: a spy `Event::subscribe()` on
/// `MockSingleInstanceService::secondary_launches()` APPENDS each observed
/// `Some(args)` into a real `Rc<RefCell<Vec<Vec<String>>>>`; after
/// `trigger_secondary_launch(A)` + flush then `trigger_secondary_launch(B)` +
/// flush, the accumulator equals EXACTLY `[A, B]` in order.
///
/// Mirrors the shipped url `MockUrlService` → effect → `Event<Url>`
/// shape, accumulating a discrete-event Vec (the stream fires once per secondary
/// launch) rather than overwriting a single-value cell.
#[test]
fn mock_single_instance_trigger_propagates_ordered_argv_to_subscribed_effect() {
    // The signals runtime is main-thread-pinned (`assert_main_thread`); a
    // `SignalScope` owns the signals/effects created inside `run`. The
    // default-scope thread is the test thread here (bare test, no cross-thread
    // worker), so the scope binds correctly. Mirrors the url / locale sibling
    // witness harness.
    let scope = SignalScope::new();
    scope.run(|| {
        // Two secondary launches, each with a distinct argv. Launch one opens a
        // document; launch two requests a new window. The ORDER + each argv's
        // exact contents are the negotiation-input the primary acts on.
        let launch_a: Vec<String> = vec!["--open".to_string(), "doc.txt".to_string()];
        let launch_b: Vec<String> = vec!["--new-window".to_string()];

        // Production single-instance mock, secondary-launch signal seeded to
        // `None` (no launch forwarded yet) per `MockSingleInstanceService::new()`.
        let service = MockSingleInstanceService::new();

        // --- Spy effect: append each Some(args) observed INSIDE a production
        // effect into a genuine ordered Vec-of-Vecs. Reading the signal
        // subscribes the effect to it (signals dep-tracking).
        let seen: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
        let seen_eff = Rc::clone(&seen);
        let secondary_launch = service.secondary_launches();
        let _eff = secondary_launch.subscribe(move |args| {
            seen_eff.borrow_mut().push(args.clone());
        });

        // The registration run already fired once on the absence of a fired occurrence — assert
        // the accumulator is still empty so the post-trigger appends are real
        // (and not a pre-existing seed leaking in).
        SignalRuntime::flush();
        assert!(
            seen.borrow().is_empty(),
            "before any secondary launch, the subscribed effect must observe the \
             absence of a fired occurrence and push nothing (MockSingleInstanceService::new seeds \
             the secondary-launch signal to None); the spy accumulator is {:?}",
            seen.borrow()
        );

        // === The production trigger under test — ONE set per flush ===
        // First secondary launch: trigger + flush so the effect re-fires once.
        service.trigger_secondary_launch(launch_a.clone());
        SignalRuntime::flush();
        // Second secondary launch: trigger + flush so the effect re-fires again.
        service.trigger_secondary_launch(launch_b.clone());
        SignalRuntime::flush();

        // The seam assertion — the EXACT ordered sequence of forwarded argvs
        // observed INSIDE the effect after each real `Event::fire` → `flush`
        // round-trip. A coalescing producer (batch both before one flush) drops
        // the first launch (accumulator == [B]); a decoupled signal / dropped
        // `Event::fire` leaves the accumulator empty; a reorder/mutate changes
        // an argv — each fails here (see the file rustdoc's revert-replay
        // section).
        assert_eq!(
            *seen.borrow(),
            vec![launch_a, launch_b],
            "after trigger_secondary_launch([--open, doc.txt])+flush then \
             trigger_secondary_launch([--new-window])+flush, the subscribed effect \
             must observe the EXACT ordered sequence \
             [[--open, doc.txt], [--new-window]] through the production signal path \
             (one Event::fire per trigger, flush re-runs the effect, \
             secondary_launches() is the same signal trigger_secondary_launch \
             writes). A coalescing producer drops all-but-last; a decoupled / unset \
             signal leaves it empty — either fails this assertion."
        );
    });
}
