//! VERIFIER PROBES for the wave-4 "release-mode-and-diagnostics" audit
//! (findings W4-F1 … W4-F4 in `adv_break_v2_wave4_release_divergence.rs`).
//!
//! These are NOT witnesses. Every test here asserts the behaviour I actually
//! OBSERVED under my own, independently-written harness, so a PASS means "the
//! auditor's claim reproduced" and a FAIL means "it did not". Raw evidence is
//! printed to stderr for the review record.
//!
//! Each probe also pins the *bounds* of the claim — the part an adversarial
//! reviewer needs in order to grade CONFIRMED vs OVERSTATED:
//!
//!   * `v1` — the cycle break really does leave `has_pending()` true, and the
//!     burn is flat over 20 frames (not decaying). Also measures what happens
//!     when the cyclic subgraph is torn down.
//!   * `v2` — the cycle report really names no source location; BUT `derived()`
//!     already IS `#[track_caller]` in this tree (the finding's mechanism
//!     paragraph says it is not), proven by reading the location back out of
//!     the leak sentinel.
//!   * `v3` — non-LIFO guard drops really do mis-attribute; the stack is left
//!     BALANCED afterwards (no residue, no underflow), and the mis-attribution
//!     needs an explicit out-of-order `drop` — a `Vec<Guard>` torn down
//!     wholesale mis-attributes nothing because no read happens in between.
//!   * `v4` — the reclaim point really is skipped on unwind; and a single later
//!     `drain_graveyard()` recovers every stranded cell, so the growth is
//!     bounded by the duration of the fault rather than permanent.
//!
//! Scope: `openapp-signals` public API only. Debug profile only — no release
//! build was run (the shared target dir is disk-constrained), so every
//! release-arm claim in the audit is graded by source read, not execution.

#![forbid(unsafe_code)]
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). This file's
// witnesses that read a `#[cfg(debug_assertions)]` diagnostic are gated to the
// debug profile (each with its reason at the site), and they take their
// helpers, fixture types and imports with them. Those are dead in RELEASE and
// only in RELEASE — the allow is cfg'd so the debug build, where the tests
// actually run, still reports an unused helper as the mistake it would be.
#![cfg_attr(not(debug_assertions), allow(dead_code, unused_imports))]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_signals::{derived, guarded_effect, leak_sentinel, FieldTag, Signal, SignalRuntime};

use openapp_test_worker::on_main;

/// Run `f` with the panic hook muted; return the panic payload as a String.
fn catch_msg<F: FnOnce()>(f: F) -> Option<String> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    match r {
        Ok(()) => None,
        Err(p) => Some(
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_else(|| "<non-string panic>".to_string()),
        ),
    }
}

fn wid(raw: u64) -> WidgetId {
    // Fixture id: probe fixture ids, never handed to a live arena.
    WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero widget id"))
}

// =========================================================================
// v1 — W4-F1: the cycle break must leave the graph QUIESCENT.
// =========================================================================
//
// REWRITTEN 2026-07-28 (open-ledger card 3). This probe originally
// characterised the DEFECT: it asserted `has_pending()` was true after every
// one of 20 consecutive flushes and that the per-flush burn was FLAT — the
// measurement half of `adv_break_v2_wave4_release_divergence::w1`. That
// finding is now fixed at the root (the cap trip QUARANTINES its offender —
// clears its dirty bit, skips it for the rest of the flush — instead of
// `return`ing from the middle of the derived loop before the clear), so the
// old expectations pinned a state the crate no longer produces. Per the
// campaign rule, the probe is rewritten to pin the NEW contract at full
// strength rather than deleted or relaxed: the same 20-flush series, the same
// independent construction, the same real observables (a body-run counter and
// the public `has_pending()`), asserting the property the fix owes:
//
//   * the graph is quiescent after EVERY flush, including the tripping one;
//   * the burn DECAYS to zero instead of repeating forever — the tripping
//     flush runs the cycle body a bounded number of times and every later
//     flush runs it ZERO times, which is what "a break that leaves no work
//     queued" means in observable terms; and
//   * teardown still returns the runtime to quiescence (the original bound,
//     unchanged).
//
// A regression that restores the early `return` turns arm 1 AND arm 2 red.
#[test]
fn v1_cycle_break_leaves_the_graph_quiescent_with_no_per_frame_burn() {
    let (burns, pendings, pending_after_teardown) = on_main(|| {
        let a = Signal::new(0_i32);
        let b = {
            let a = a.clone();
            derived(move || a.get() + 1)
        };
        let runs = Rc::new(Cell::new(0_u32));
        let eff = {
            let a = a.clone();
            let b = b.clone();
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                runs.set(runs.get() + 1);
                let next = b.get();
                a.set(next);
            })
        };
        runs.set(0);
        a.set(1);

        let mut burns = Vec::new();
        let mut pendings = Vec::new();
        for _ in 0..20 {
            let before = runs.get();
            let _ = catch_msg(SignalRuntime::flush);
            burns.push(runs.get() - before);
            pendings.push(SignalRuntime::has_pending());
        }

        // Tear the cycle down completely and drain.
        drop(eff);
        drop(b);
        drop(a);
        SignalRuntime::drain_graveyard();
        let pending_after_teardown = SignalRuntime::has_pending();
        (burns, pendings, pending_after_teardown)
    });

    eprintln!("v1 burns per flush      = {burns:?}");
    eprintln!("v1 has_pending() series = {pendings:?}");
    eprintln!("v1 has_pending() after cycle teardown = {pending_after_teardown}");

    assert!(
        pendings.iter().all(|p| !*p),
        "v1: breaking a cycle must leave the graph QUIESCENT. `has_pending()` \
         was true after at least one of 20 consecutive flushes of a cycling \
         graph. Series: {pendings:?}. `has_pending()` is the host's NextWake \
         gate; while it is true the event loop schedules `Soon` and never \
         parks, so a stuck `true` is a pinned core and a flat battery with no \
         progress to show for it."
    );
    assert!(
        burns[0] > 0 && burns[1..].iter().all(|b| *b == 0),
        "v1: the per-flush burn must DECAY, not repeat. The tripping flush \
         must run the cycle body a bounded number of times and every LATER \
         flush must run it zero times — the offending computation is \
         quarantined and force-quiesced, so nothing re-arms it. Observed \
         {burns:?}; a flat non-zero series is the pre-fix behaviour, where \
         each frame reset `iter_count`, replayed the identical trip, and made \
         no progress."
    );
    assert!(
        !pending_after_teardown,
        "v1 BOUND: dropping every handle of the cyclic subgraph and draining \
         DOES return the runtime to quiescence — the stuck pending state is \
         owned by the cycle's own cells and is not permanent runtime \
         corruption. Observed pending_after_teardown = \
         {pending_after_teardown}."
    );
}

// =========================================================================
// v2 — W4-F2: is the cycle report source-blind, and is `derived()` really
//      missing `#[track_caller]` as the finding's mechanism claims?
// =========================================================================
//
// RE-POLARISED (open-ledger card 7) on half (a). This probe's second half
// established that `derived` ALREADY forwards the user's call site (so the
// finding's "add `#[track_caller]` to `derived()`" was stale), which is exactly
// what made the fix cheap: the `&'static Location` now rides on
// `ComputationCell` and both cycle reports print it. Half (a) — which asserted
// the report contains no `file.rs:line` at all — is therefore now the defect.
//
// Half (a) is re-pointed and made STRONGER than "contains a `.rs:`": the line
// it prints must be the DEVELOPER'S registration line, not some line inside
// `openapp-signals` (a report that named `graph.rs:2201` would satisfy a naive
// substring check while being exactly as unactionable as the slot key). Half
// (b) is unchanged and is now the load-bearing precondition for half (a).
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). DEBUG-ONLY BY
// DESIGN: the observable below is the ARCH §4.3 cap/round-budget REPORT, which
// is a `panic!` in debug and a bare `log::error!` + return in release. A
// `catch_msg(flush)` therefore yields `Some(report)` in debug and `None` in
// release by construction, and this arm reads that `Some`. The RELEASE side of
// the same contract — the flush TERMINATES, quarantines, and makes no further
// progress — is pinned by
// `harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs` and by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[cfg(debug_assertions)]
#[test]
fn v2_the_cycle_report_names_the_developers_registration_line() {
    let (report, sentinel_rows, derived_line) = on_main(|| {
        let report = {
            let a = Signal::new(0_i32);
            // The line of the cycling `derived(..)` registration — computed,
            // never hard-coded, so an edit above it cannot silently re-point
            // the assertion (the location-keyed-assertion anti-pattern).
            let cycling_line = line!() + 3;
            let b = {
                let a = a.clone();
                derived(move || a.get() + 1)
            };
            let eff = {
                let a = a.clone();
                let b = b.clone();
                guarded_effect(move || {
                    let next = b.get();
                    a.set(next);
                })
            };
            a.set(1);
            let msg = catch_msg(SignalRuntime::flush);
            drop(eff);
            drop(b);
            drop(a);
            SignalRuntime::drain_graveyard();
            (msg, cycling_line)
        };

        // (b) leak-sentinel location probe, on a clean table.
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
        let src = Signal::new(1_i32);
        let line_of_next_stmt = line!() + 1;
        let out = derived(move || src.get() * 3);
        let rows: Vec<(String, u32)> = leak_sentinel::site_table()
            .iter()
            .map(|r| (r.file.to_string(), r.line))
            .collect();
        drop(out);
        SignalRuntime::drain_graveyard();
        (report, rows, line_of_next_stmt)
    });

    let (report, cycling_line) = report;
    let msg = report.expect("debug build: the cycle cap panics");
    eprintln!("v2 cycle report = {msg}");
    eprintln!("v2 sentinel rows = {sentinel_rows:?} (derived call line = {derived_line})");

    assert!(
        msg.contains("cycle detected"),
        "v2: the report still names the operation. Got: {msg}"
    );
    // FIXED CONTRACT (W4-RD-2 / W4-S-5): the report names THIS FILE and the
    // line of the cycling registration — not merely "some `.rs:`", which a
    // report echoing an `openapp-signals` internal line would also satisfy
    // while being exactly as unactionable as the raw slot key was.
    let expected = format!("adv_break_v2_wave4_release_divergence_verify.rs:{cycling_line}:");
    assert!(
        msg.contains(&expected),
        "v2: the cycle report must name the DEVELOPER's registration site. \
         Expected it to contain {expected:?}; got: {msg}\n\
         \n\
         Pre-fix the whole identity in the message was a `ComputationKey` — a \
         `pub(crate)` slotmap slot index that never appears in any public API \
         and shifts with allocation order, so it was unmappable to source by \
         construction. Half (b) below is why the fix was cheap: the `Location` \
         was already being captured for the leak sentinel."
    );
    assert!(
        msg.contains("peek()"),
        "…and it must state the FIX, not only the fault — the crate's other \
         diagnostics (`dropped_signal_panic`, `assert_main_thread`) all do. \
         Got: {msg}"
    );
    assert!(
        sentinel_rows
            .iter()
            .any(|(f, l)| f.ends_with(file!()) && *l == derived_line),
        "v2 CORRECTION: `derived()` IS `#[track_caller]` in this tree — the \
         leak sentinel attributes the derived output cell to the USER's \
         `derived(..)` line ({derived_line}). W4-F2's mechanism/fix paragraph \
         (\"`derived()` (derived.rs:43) is not even `#[track_caller]`\" / \
         \"add `#[track_caller]` to `derived()` (it has none today)\") is \
         false against the working tree; it matches only the COMMITTED tip \
         (`git show HEAD:…/derived.rs` line 43 has no attribute), which the \
         uncommitted registration-panic-safety fix already changed. \
         Observed rows: {sentinel_rows:?}."
    );
}

// =========================================================================
// v3 — W4-F3: non-LIFO guard drops, and the bounds of the damage.
// =========================================================================
//
// RE-POLARISED (open-ledger card 7) on the mis-attribution arm. This probe
// reproduced the defect — outer-first release re-pointed the whole stack, so a
// read made inside the INNER widget's body was attributed to the OUTER one
// (`misordered == (1, 0)` against the LIFO control's `(0, 1)`).
// `WidgetTrackingGuard` now carries the SERIAL of the entry it pushed and its
// `Drop` removes THAT entry rather than blind-popping the top, so release order
// is irrelevant and the two orders must agree.
//
// The bounding arms are KEPT and still measure what they measured: (a) the
// stack is left exactly balanced, which a serial-keyed remove could in
// principle get wrong in a new way (removing the wrong entry, or none); (b) the
// wholesale `Vec<Guard>` teardown, which drops FRONT-to-BACK and is therefore
// the other non-LIFO shape.
#[test]
fn v3_a_non_lifo_guard_drop_attributes_the_read_to_the_widget_that_made_it() {
    let (lifo, misordered, top_after, vec_teardown) = on_main(|| {
        let outer = wid(6001);
        let inner = wid(6002);
        let s = Signal::new(0_i32);

        let lifo = {
            let go = SignalRuntime::push_widget_tracking(outer, FieldTag::PaintOnly);
            let gi = SignalRuntime::push_widget_tracking(inner, FieldTag::PaintOnly);
            let _ = s.get();
            drop(gi);
            drop(go);
            (
                SignalRuntime::widget_subscription_count(outer),
                SignalRuntime::widget_subscription_count(inner),
            )
        };
        SignalRuntime::unregister_widget_subscriptions(None, outer);
        SignalRuntime::unregister_widget_subscriptions(None, inner);

        let misordered = {
            let go = SignalRuntime::push_widget_tracking(outer, FieldTag::PaintOnly);
            let gi = SignalRuntime::push_widget_tracking(inner, FieldTag::PaintOnly);
            drop(go);
            let _ = s.get();
            drop(gi);
            (
                SignalRuntime::widget_subscription_count(outer),
                SignalRuntime::widget_subscription_count(inner),
            )
        };
        SignalRuntime::unregister_widget_subscriptions(None, outer);
        SignalRuntime::unregister_widget_subscriptions(None, inner);
        let top_after = SignalRuntime::current_widget_tracking();

        // Wholesale `Vec<Guard>` teardown: guards drop FRONT-to-BACK (outer
        // first) — non-LIFO — but no read is interleaved, so attribution is
        // untouched. The read happens at maximum depth, before any drop.
        let vec_teardown = {
            let guards = vec![
                SignalRuntime::push_widget_tracking(outer, FieldTag::PaintOnly),
                SignalRuntime::push_widget_tracking(inner, FieldTag::PaintOnly),
            ];
            let _ = s.get();
            drop(guards);
            (
                SignalRuntime::widget_subscription_count(outer),
                SignalRuntime::widget_subscription_count(inner),
                SignalRuntime::current_widget_tracking(),
            )
        };
        (lifo, misordered, top_after, vec_teardown)
    });

    eprintln!("v3 lifo={lifo:?} misordered={misordered:?} top_after={top_after:?}");
    eprintln!("v3 vec_teardown={vec_teardown:?}");

    assert_eq!(
        lifo,
        (0, 1),
        "v3 control: LIFO drops attribute the read to the INNER widget."
    );
    assert_eq!(
        misordered,
        (0, 1),
        "FIXED CONTRACT (W4-RD-3): an explicit out-of-order `drop(outer)` must \
         leave the still-live INNER guard in effect, so a read made after it \
         still belongs to the inner widget — the SAME answer as the LIFO \
         control above, which is the whole property. Pre-fix the guard carried \
         no data at all and its `Drop` blind-popped the top, so dropping the \
         outer guard first removed the INNER entry and silently re-pointed the \
         stack; `current_widget_tracking()` reported the OUTER widget while the \
         inner guard was still alive. The `debug_assert!` it carried guarded \
         UNDERFLOW — structurally unreachable, since guards are 1:1 with pushes \
         and are not `Clone` — while this, the reachable violation, was \
         unguarded, and would in any case have vanished from the release build."
    );
    assert_eq!(
        top_after, None,
        "v3 BOUND, KEPT: the tracking stack is left exactly balanced after the \
         non-LIFO sequence — no residue, no underflow. A serial-keyed remove \
         could get this wrong in a NEW way (removing the wrong entry, or none \
         at all), so this arm is load-bearing against the fix, not just against \
         the bug."
    );
    assert_eq!(
        vec_teardown,
        (0, 1, None),
        "v3 BOUND, KEPT: a `Vec<WidgetTrackingGuard>` dropped wholesale drops \
         FRONT-to-BACK — the other non-LIFO shape — and must also attribute the \
         read (taken at maximum depth) to the inner widget and leave the stack \
         empty."
    );
}

// =========================================================================
// v4 — W4-F4: the skipped reclaim point, and whether it is recoverable.
// =========================================================================
//
// REWRITTEN (open-ledger card 7). Authored as a REPRODUCTION, it asserted the
// defect: `after_panicking_frames == 5` — one cell stranded per unwinding
// frame, "because `flush()`'s trailing `crate::signal::drain_graveyard()` is
// not RAII". It now IS RAII (`ReclaimOnExit` in `flush_serving`), so that
// expectation is the defect and not the record.
//
// Re-pointed at the FIXED contract, in the SAME construction (a churn cell
// minted-and-dropped per frame beside an effect that panics every frame), and
// stronger than the original: the original's two BOUND arms proved the residue
// was recoverable, which mattered only because the residue existed. What must
// hold now is that NO frame accumulates anything at all — so the series itself
// is the observable, flat across all five faulting frames, and the recovery
// arms become redundant-but-kept confirmations that the guard did not merely
// move the reclaim somewhere later.
#[test]
fn v4_the_flush_reclaim_point_survives_an_unwinding_effect_body() {
    let (series, after_panicking_frames, after_explicit_drain, after_clean_flush) = on_main(|| {
        let trip = Rc::new(Cell::new(false));
        let src = Signal::new(0_i32);
        let _eff = {
            let src = src.clone();
            let trip = Rc::clone(&trip);
            guarded_effect(move || {
                let v = src.get();
                assert!(!trip.get(), "probe: app bug in effect body (v={v})");
            })
        };
        SignalRuntime::flush();
        SignalRuntime::drain_graveyard();
        let base = SignalRuntime::signal_count();

        trip.set(true);
        let mut series = vec![base];
        for i in 0..5 {
            {
                let _churn = Signal::new(i);
            }
            src.set(i + 1);
            let _ = catch_msg(SignalRuntime::flush);
            series.push(SignalRuntime::signal_count());
        }
        let after_panicking_frames = SignalRuntime::signal_count();

        // Does an explicit drain recover the stranded cells?
        SignalRuntime::drain_graveyard();
        let after_explicit_drain = SignalRuntime::signal_count();

        // And does a clean (non-panicking) flush recover them too?
        trip.set(false);
        src.set(99);
        SignalRuntime::flush();
        let after_clean_flush = SignalRuntime::signal_count();

        (
            series,
            after_panicking_frames as i64 - base as i64,
            after_explicit_drain as i64 - base as i64,
            after_clean_flush as i64 - base as i64,
        )
    });

    eprintln!("v4 signal_count series = {series:?}");
    eprintln!(
        "v4 delta after 5 panicking frames = {after_panicking_frames}, \
         after explicit drain = {after_explicit_drain}, \
         after a clean flush = {after_clean_flush}"
    );

    assert_eq!(
        after_panicking_frames, 0,
        "FIXED CONTRACT (W4-RD-4): five frames whose flush unwinds out of a \
         panicking effect body must strand NOTHING. Observed delta \
         {after_panicking_frames}, series {series:?} — a strictly monotonic \
         series here is the pre-fix signature, one leaked cell per faulting \
         frame, because the reclaim was a bare trailing statement the unwind \
         jumped straight past. It is now `ReclaimOnExit`, an RAII guard, so \
         every exit path reaches the crate's single reclaim point."
    );
    assert!(
        series.iter().all(|c| *c == series[0]),
        "…and FLAT, not merely equal at the ends: the count must not grow and \
         then be swept. Series {series:?}."
    );
    assert_eq!(
        after_explicit_drain, 0,
        "…and the guard did not just DEFER the work — an explicit drain \
         afterwards finds nothing left to do. Observed delta \
         {after_explicit_drain}."
    );
    assert_eq!(
        after_clean_flush, 0,
        "v4 BOUND: a single clean flush is also sufficient. Observed \
         {after_clean_flush}."
    );
}
