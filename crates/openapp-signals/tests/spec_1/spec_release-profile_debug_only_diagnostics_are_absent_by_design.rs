//! SPEC WITNESS (area: release profile — the DEBUG/RELEASE differential of the
//! crate's three debug-only diagnostics, pinned from BOTH sides).
//!
//! # Why this file exists
//!
//! `openapp-signals` ships three diagnostics that are `#[cfg(debug_assertions)]`
//! ON PURPOSE, so that a release binary pays nothing for them:
//!
//! 1. the **leak sentinel** — all recording state and every `record_*` hook is
//!    gated, and the public read surface compiles to inert stubs returning
//!    empty (`leak_sentinel.rs`, "Zero release cost — the `debug_assertions`
//!    gate");
//! 2. the **ARCH §4.3 cap report** — a `panic!` carrying the offender's
//!    registration site in debug, a bare `log::error!` + return in release;
//! 3. the **`MemoEq` reflexivity check** — one extra comparison at the moment
//!    an irreflexive memo would silently defeat itself, "DEBUG ONLY"
//!    (`derived.rs`).
//!
//! Until the open-ledger card-7 campaign the crate's release TEST PROFILE did
//! not compile at all, so nothing in the corpus had ever run there. When it was
//! repaired and run, thirty tests were red — every one of them a witness whose
//! observable is one of those three diagnostics, asserting a debug behaviour
//! against the build that deliberately does not carry it. Those witnesses are
//! now `#[cfg(debug_assertions)]`, each with the reason written at the site.
//!
//! Gating them, on its own, would have traded thirty misleading reds for thirty
//! silent holes: the release profile would then assert NOTHING about the three
//! divergences, and a change that made release behave differently — recording
//! sentinel rows again, abandoning the flush instead of quarantining, panicking
//! on a hostile memo — would pass every gate. **This file is the other half of
//! that trade.** It pins the divergence itself, from both sides, in one place:
//! each arm states what debug does AND what release does, and the two are
//! compared against the same construction in the same run.
//!
//! # What makes it band-aid-immune
//!
//! Every observable here is behavioural, not source-presence: a real
//! `site_table()` over real mints, a real `catch_unwind` around a real flush
//! over a real self-cycle, a real notification count over a real NaN. Nothing
//! reads a `#[cfg]` attribute or greps a file, so a fix that changes the cfg
//! without changing the behaviour cannot green it and a fix that changes the
//! behaviour without touching the cfg cannot hide from it.
//!
//! Classification: GREEN_COVERAGE (both profiles).
//!
//! Run: `cargo nextest run -p openapp-signals \
//!   --test spec_release-profile_debug_only_diagnostics_are_absent_by_design`
//! and the same command with `--release`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{derived, leak_sentinel, ReflexiveEq, Signal, SignalRuntime};

/// Names the profile in every failure message, so a red on a shared CI log is
/// never ambiguous about which half of the differential broke.
#[cfg(debug_assertions)]
const PROFILE: &str = "DEBUG (debug_assertions ON)";
/// See the debug twin.
#[cfg(not(debug_assertions))]
const PROFILE: &str = "RELEASE (debug_assertions OFF)";

/// Run `f` on the worker thread and return its result, re-raising its panic.
use openapp_test_worker::on_main;

/// Run `f` with the panic hook silenced; `Some(message)` when it panicked.
fn catch_msg<F: FnOnce()>(f: F) -> Option<String> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    match r {
        Ok(()) => None,
        Err(p) => Some(
            p.downcast_ref::<&'static str>()
                .map(|s| (*s).to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "<non-string panic payload>".into()),
        ),
    }
}

// =========================================================================
// m1 — the leak sentinel: rows in debug, NOTHING in release.
// =========================================================================

#[test]
fn m1_leak_sentinel_records_in_debug_and_is_an_inert_stub_in_release() {
    let (rows, warnings) = on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        leak_sentinel::set_threshold_for_test(2);
        leak_sentinel::begin_capture_for_test();

        // Five retained default-scope mints from one site: enough to cross the
        // lowered threshold, so debug records rows AND warns. Spelled as an
        // explicit call rather than `.map(Signal::new)`: `Signal::new` is
        // `#[track_caller]`, and passing it as a function VALUE attributes the
        // mint to `core`'s `map` instead of to this file.
        let mut held: Vec<Signal<i32>> = Vec::new();
        for i in 0..5 {
            held.push(Signal::new(i));
        }
        let rows = leak_sentinel::site_table()
            .into_iter()
            .filter(|r| {
                r.file
                    .ends_with("debug_only_diagnostics_are_absent_by_design.rs")
            })
            .count();
        let warnings = leak_sentinel::take_captured_warnings_for_test().len();

        drop(held);
        SignalRuntime::drain_graveyard();
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        (rows, warnings)
    });

    #[cfg(debug_assertions)]
    {
        assert!(
            rows >= 1 && warnings >= 1,
            "THE LEAK SENTINEL IS NOT RECORDING IN THE PROFILE THAT CARRIES \
             IT. Five retained default-scope `Signal::new` mints from one site, \
             threshold lowered to 2, produced {rows} row(s) and {warnings} \
             warning(s) — expected at least one of each. Every witness in the \
             corpus that reads `site_table()` is gated to this profile on the \
             strength of this arm; if the sentinel stops recording here, those \
             gates are covering nothing. [{PROFILE}]"
        );
    }
    #[cfg(not(debug_assertions))]
    {
        assert_eq!(
            (rows, warnings),
            (0, 0),
            "THE RELEASE BUILD IS PAYING FOR THE LEAK SENTINEL. \
             `leak_sentinel.rs` documents the release surface as inert stubs — \
             the `record_*` hooks do not exist and `site_table()` returns an \
             empty `Vec` — so five retained default-scope mints must produce \
             ZERO rows and ZERO warnings here. Got {rows} row(s), {warnings} \
             warning(s). Either the gate has been lost (a release binary now \
             carries diagnostic state and a `log::warn!` on a hot path), or \
             the documented \"Zero release cost\" sentence is false. \
             [{PROFILE}]"
        );
    }
}

// =========================================================================
// m2 — the cap report: PANIC in debug, terminate-and-log in release. In BOTH
//      profiles the graph is left QUIESCENT.
// =========================================================================

#[test]
fn m2_cycle_cap_panics_in_debug_and_terminates_quiescent_in_release() {
    let (report, quiescent, later_flush_is_clean) = on_main(|| {
        // A derived-only self-cycle: its body writes the signal it reads.
        let spin = Signal::new(0_i32);
        let cyc = {
            let spin = spin.clone();
            derived(move || {
                let v = spin.get();
                spin.set(v + 1);
                v
            })
        };
        let report = catch_msg(SignalRuntime::flush);
        let quiescent = !SignalRuntime::has_pending();
        let later_flush_is_clean = catch_msg(SignalRuntime::flush).is_none();

        drop((spin, cyc));
        for _ in 0..4 {
            let _ = catch_msg(SignalRuntime::flush);
        }
        SignalRuntime::drain_graveyard();
        (report, quiescent, later_flush_is_clean)
    });

    // BOTH profiles: the trip quarantines its offender and leaves the graph
    // quiescent, so the host is not asked to burn a cap's worth of every
    // subsequent frame with no progress.
    assert!(
        quiescent,
        "A CAP TRIP LEFT THE GRAPH NON-QUIESCENT. The trip must quarantine the \
         offending computation — clear its dirty bit, skip it for the rest of \
         the flush, keep going (`graph.rs`, \"Termination and quiescence \
         (BINDING)\"). A trip that pins `has_pending()` true forever makes the \
         host re-flush every frame for nothing. [{PROFILE}]"
    );

    #[cfg(debug_assertions)]
    {
        let msg = report.clone().unwrap_or_default();
        assert!(
            report.is_some() && msg.contains("cycle detected"),
            "THE DEBUG CAP REPORT IS GONE. A derived-only self-cycle must \
             panic with the pinned ARCH §4.3 text so the developer is told \
             which registration site cycled. Got: {report:?} [{PROFILE}]"
        );
        // The second flush is on the already-quarantined graph and must be
        // silent — the quarantine is what makes the report once, not per
        // frame.
        assert!(
            later_flush_is_clean,
            "…and the cap must not re-report every frame: the offender is \
             quarantined and force-quiesced, so a later flush over the same \
             graph has nothing to do. [{PROFILE}]"
        );
    }
    #[cfg(not(debug_assertions))]
    {
        assert!(
            report.is_none() && later_flush_is_clean,
            "THE RELEASE BUILD PANICKED ON A CAP TRIP. In release the trip is \
             a `log::error!` and a return — a shipped app must not abort \
             because one computation cycled, which is the whole reason the \
             report is profile-split. Got: {report:?} [{PROFILE}]"
        );
    }
}

// =========================================================================
// m3 — the `MemoEq` reflexivity check: REFUSES in debug, absorbs in release.
// =========================================================================

/// A single-float newtype with `PartialEq` derived and `Eq` HAND-WRITTEN —
/// one warning-free line the compiler cannot reject, which is the whole of
/// finding W5-MEMO-2. `NaN != NaN`, so its `MemoEq` comparison is irreflexive.
#[derive(Clone, Debug, PartialEq)]
struct Irreflexive(f64);
impl Eq for Irreflexive {}
impl ReflexiveEq for Irreflexive {}

#[test]
fn m3_irreflexive_memo_is_refused_in_debug_and_absorbed_in_release() {
    let (refusal, notifications) = on_main(|| {
        let src = Signal::new(0_i32);
        let notifications = Rc::new(Cell::new(0_u32));

        // The derived's value is NaN, so it compares unequal to itself.
        let built = {
            let src = src.clone();
            catch_msg(move || {
                let d = derived(move || Irreflexive(f64::from(src.get()) * f64::NAN));
                // Keep the handle alive across the writes below.
                std::mem::forget(d);
            })
        };

        let notifications_out = if built.is_none() {
            // The comparison was ACCEPTED (release): measure the damage —
            // no-op upstream writes that must not re-notify, and do.
            let d = {
                let src = src.clone();
                derived(move || Irreflexive(f64::from(src.get()) * f64::NAN))
            };
            let sink = {
                let (d, n) = (d.clone(), Rc::clone(&notifications));
                openapp_signals::guarded_effect(move || {
                    let _ = d.get();
                    n.set(n.get() + 1);
                })
            };
            SignalRuntime::flush();
            notifications.set(0);
            for _ in 0..6 {
                src.set(0); // a NO-OP write: same value every time
                SignalRuntime::flush();
            }
            let n = notifications.get();
            drop((sink, d));
            n
        } else {
            0
        };

        drop(src);
        SignalRuntime::flush();
        SignalRuntime::drain_graveyard();
        (built, notifications_out)
    });

    #[cfg(debug_assertions)]
    {
        let msg = refusal.clone().unwrap_or_default();
        assert!(
            refusal.is_some() && msg.contains("NOT REFLEXIVE"),
            "THE DEBUG REFLEXIVITY CHECK IS GONE. A `derived` whose `MemoEq` \
             comparison reports a value unequal to ITSELF must be refused at \
             the moment the memo would silently switch off (finding P1, \
             re-opened through the hand-written-`Eq` route by W5-MEMO-2). \
             Got: {refusal:?} [{PROFILE}]"
        );
        assert_eq!(
            notifications, 0,
            "self-check: the debug arm refuses before any measurement is \
             taken, so there is nothing to count. [{PROFILE}]"
        );
    }
    #[cfg(not(debug_assertions))]
    {
        assert!(
            refusal.is_none(),
            "THE RELEASE BUILD PANICKED ON A HOSTILE MEMO COMPARISON. The \
             reflexivity check is DEBUG ONLY by design (`derived.rs`): a \
             shipped app must not abort because a value type's hand-written \
             `Eq` is a lie. Got: {refusal:?} [{PROFILE}]"
        );
        assert_eq!(
            notifications, 6,
            "…AND THE DOCUMENTED COST OF THAT GATE HAS CHANGED. In release \
             the irreflexive comparison is ABSORBED: memoization for this \
             `derived` is permanently OFF, so all 6 NO-OP upstream writes \
             re-notify. That is the price of the zero-release-cost gate and it \
             is pinned here so it stays a KNOWN price rather than a discovery \
             — the debug build refuses precisely so this shape never reaches a \
             release binary. Observed {notifications} notification(s) for 6 \
             no-op writes. [{PROFILE}]"
        );
    }
}
