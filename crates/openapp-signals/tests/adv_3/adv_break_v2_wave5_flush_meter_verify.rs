//! VERIFIER probes for the wave-5 "flush meter and window discharge" audit.
//!
//! These are measurement probes, not witnesses. Each asserts the value it
//! actually observes so the run output is a record of the measurement; the
//! point is to independently confirm / refute the four reported findings.

#![forbid(unsafe_code)]
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). This file's
// witnesses that read a `#[cfg(debug_assertions)]` diagnostic are gated to the
// debug profile (each with its reason at the site), and they take their
// helpers, fixture types and imports with them. Those are dead in RELEASE and
// only in RELEASE — the allow is cfg'd so the debug build, where the tests
// actually run, still reports an unused helper as the mistake it would be.
#![cfg_attr(not(debug_assertions), allow(dead_code, unused_imports))]

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::{
    derived, guarded_effect, EffectHandle, Signal, SignalRuntime, WakeWindowScope,
};

use openapp_test_worker::on_main;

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
                .unwrap_or_else(|| "<non-string>".into()),
        ),
    }
}

const WIN_A: u64 = 0xA1;
const WIN_B: u64 = 0xB2;

// =========================================================================
// P1 — what quantity actually differs between w1's two arms?
// =========================================================================
//
// w1's CONTROL says "only the caller's nesting differs". Measure the number
// of SAME-FRAME re-runs of the metered computation in each arm.
#[test]
fn p1_nested_pumps_are_n_same_frame_reruns_top_level_pumps_are_one_each() {
    on_main(|| {
        // ---- ARM A: five pumps from inside an effect body. -------------
        let n_a = Rc::new(Cell::new(0_usize));
        let row = Signal::new(0_i32);
        let view = {
            let row = row.clone();
            let n = Rc::clone(&n_a);
            derived(move || {
                n.set(n.get() + 1);
                row.get() * 2
            })
        };
        let _ = view.get();
        let after_first = n_a.get();

        let trigger = Signal::new(0_i32);
        let _pump = {
            let (t, row) = (trigger.clone(), row.clone());
            guarded_effect(move || {
                if t.get() == 0 {
                    return;
                }
                for i in 1..=5_i32 {
                    row.set(i);
                    SignalRuntime::flush();
                }
            })
        };
        trigger.set(1);
        let nested_msg = catch_msg(SignalRuntime::flush);
        let nested_reruns = n_a.get() - after_first;

        // ---- ARM B: five pumps at TOP LEVEL, one flush each. -----------
        let n_b = Rc::new(Cell::new(0_usize));
        let row2 = Signal::new(0_i32);
        let view2 = {
            let row2 = row2.clone();
            let n = Rc::clone(&n_b);
            derived(move || {
                n.set(n.get() + 1);
                row2.get() * 2
            })
        };
        let _ = view2.get();
        let after_first2 = n_b.get();
        let mut per_flush: Vec<usize> = Vec::new();
        for i in 1..=5_i32 {
            let before = n_b.get();
            row2.set(i);
            SignalRuntime::flush();
            per_flush.push(n_b.get() - before);
        }
        let top_total = n_b.get() - after_first2;

        println!(
            "P1: nested arm -> {nested_reruns} re-runs of ONE computation inside \
             ONE outermost flush (panic: {nested_msg:?}); top-level arm -> \
             {top_total} re-runs spread over 5 separate outermost flushes, \
             per-flush = {per_flush:?}"
        );
        assert_eq!(nested_reruns, 5, "nested: five re-runs in one frame");
        assert_eq!(per_flush, vec![1, 1, 1, 1, 1], "top level: one per frame");
        assert!(nested_msg.is_none(), "five is under the cap");
        drop((row, view, trigger, _pump, row2, view2));
    });
}

// =========================================================================
// P2 — where the trip boundary of w1's shape actually is.
// =========================================================================
//
// REWRITTEN 2026-07-28 (open-ledger card 6). The probe originally measured
// that 8 nested pumps were clean and 9 tripped, locating w1's boundary at
// `FLUSH_ITER_CAP` — the measurement that established w1's finding (the meter
// was counting across nested drains that had CONVERGED, so the boundary was a
// function of the caller's nesting rather than of the graph).
//
// W5-FM-1 moved the meter's boundary back to the one ARCH §4.3 states —
// QUIESCENCE — so the per-computation cap no longer sees this shape at all:
// each converged nested drain hands the budget back, at any depth. What DOES
// bound it is the guard that is supposed to, the per-flush ROUND budget
// (`FLUSH_ROUND_CAP`), because a body that pumps N times really does spend N
// write rounds inside one frame. So the boundary MOVED — from 9 (a false
// "cycle detected" naming an acyclic two-node graph) to `FLUSH_ROUND_CAP + 1`
// (an accurate "RUNAWAY FLUSH … consumed N write rounds") — and this probe
// measures the new one rather than asserting there is none, which would be
// indistinguishable from having deleted a guard.
//
// The complement is P3, immediately below: a shape whose rounds do NOT quiesce
// — an acyclic nine-round cascade in ONE flush — still trips the documented
// per-computation cap with the documented report.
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
fn p2_the_nested_pump_boundary_is_the_round_budget_not_the_cap() {
    fn pumps(n: i32) -> Option<String> {
        let row = Signal::new(0_i32);
        let view = {
            let row = row.clone();
            derived(move || row.get() * 2)
        };
        let trigger = Signal::new(0_i32);
        let pump = {
            let (t, row) = (trigger.clone(), row.clone());
            guarded_effect(move || {
                if t.get() == 0 {
                    return;
                }
                for i in 1..=n {
                    row.set(i);
                    SignalRuntime::flush();
                }
            })
        };
        trigger.set(1);
        let msg = catch_msg(SignalRuntime::flush);
        drop((row, view, trigger, pump));
        let _ = catch_msg(SignalRuntime::flush);
        msg
    }
    on_main(|| {
        let at8 = pumps(8);
        let at9 = pumps(9);
        // Each pump costs TWO write rounds (the source drain, then the
        // derived's own output write), so 24 pumps ≈ 49 rounds — three times
        // FLUSH_ITER_CAP in re-runs, comfortably inside FLUSH_ROUND_CAP.
        let at24 = pumps(24);
        let at100 = pumps(100);
        println!(
            "P2: 8 nested pumps -> {at8:?}; 9 -> {at9:?}; 24 -> {at24:?}; \
             100 -> {at100:?}"
        );
        assert!(at8.is_none(), "8 converged nested drains are clean");
        assert!(
            at9.is_none(),
            "…and so is the 9th, which used to be the boundary: each nested \
             drain CONVERGED, and quiescence — not nesting depth — is what \
             discharges the re-run budget (ARCH §4.3, W5-FM-1). Got: {at9:?}"
        );
        assert!(
            at24.is_none(),
            "…and the per-computation cap is genuinely out of the picture: 24 \
             converged pumps, three times FLUSH_ITER_CAP, are clean. \
             Got: {at24:?}"
        );
        let at100 = at100.expect(
            "a body that pumps 100 write rounds into ONE frame is a runaway by \
             the framework's own definition (a well-behaved frame costs one to \
             three), so SOME guard must still stop it — the point of W5-FM-1 is \
             that the right one does, not that none does",
        );
        assert!(
            at100.contains("RUNAWAY FLUSH") && at100.contains("write rounds"),
            "…and the guard that stops it must be the per-flush ROUND budget, \
             which is the one that can actually see whole-flush work, with the \
             report that names it. Got: {at100:?}"
        );
        assert!(
            !at100.contains("cycle detected"),
            "…and it must NOT be reported as a cycle: the graph is a two-node \
             acyclic pair, and sending the developer after a cycle that does \
             not exist is exactly wave-5 finding W5-FM-1. Got: {at100:?}"
        );
    });
}

// =========================================================================
// P3 — a FULLY ACYCLIC effect cascade nine rounds deep already produces the
//      same "cycle detected" report, with no nesting anywhere.
// =========================================================================
//
// Nine effects in a chain (e_i reads s_i, writes s_{i+1}); one derived reads
// all ten signals so every round re-dirties it. No cycle, no nested flush,
// one ordinary top-level flush. If this reports "cycle detected" too, then
// w1's report is the crate's documented runaway classification firing on the
// number of same-frame re-runs, not a nesting-specific misclassification.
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
fn p3_an_acyclic_nine_round_cascade_already_reports_cycle_detected() {
    on_main(|| {
        let sigs: Vec<Signal<i32>> = (0..10).map(|_| Signal::new(0_i32)).collect();
        let sum = {
            let sigs = sigs.clone();
            derived(move || sigs.iter().map(|s| s.get()).sum::<i32>())
        };
        let _ = sum.get();
        let mut chain: Vec<EffectHandle> = Vec::new();
        for i in 0..9usize {
            let (src, dst) = (sigs[i].clone(), sigs[i + 1].clone());
            chain.push(guarded_effect(move || {
                let v = src.get();
                if v != 0 {
                    dst.set(v + 1);
                }
            }));
        }
        SignalRuntime::flush();
        sigs[0].set(1);
        let msg = catch_msg(SignalRuntime::flush);
        println!("P3: acyclic 9-round cascade, no nesting -> {msg:?}");
        assert!(
            msg.as_deref().is_some_and(|m| m.contains("cycle detected")),
            "the documented runaway classification fires on an acyclic cascade"
        );
        drop((sigs, sum, chain));
        let _ = catch_msg(SignalRuntime::flush);
    });
}

// =========================================================================
// P4 — NEW work is metered, and the realistic bounded shape is untouched.
// =========================================================================
//
// REWRITTEN 2026-07-28 (open-ledger card 3). Arm 1 originally reproduced the
// DEFECT (`assert_eq!(hops, 200)` + `assert!(msg.is_none())` — "nothing
// metered the newly-minted work"), which is RC-3. RC-3 is now fixed at the
// root by a per-flush ROUND budget, so arm 1 is rewritten to pin the new
// contract on the identical fixture: the same self-replicating generation
// (each re-run mints a fresh source + effect), the same artificial 200-hop
// limit kept so the test terminates if the budget is ever removed, now
// asserting that the flush is stopped well short of it and reports it.
//
// Arm 2 is the load-bearing half and is UNCHANGED: the BOUNDED version of the
// same shape — 400 fresh nodes minted from one effect body inside one flush,
// which is what a real tree view / paginator does. It must stay clean, which
// is the whole reason the budget is a ROUND budget and not a
// computations-created budget: 400 mints in one body are one round, not 400.
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail, CORRECTED by
// its verifier). Exactly ONE assertion here is debug-only: arm 1's
// `msg.contains("RUNAWAY FLUSH")`, which reads the ARCH §4.3 cap/round-budget
// PANIC (a `panic!` in debug, a bare `log::error!` + return in release, so
// `catch_msg(flush)` is `None` there by construction). It is gated
// per-ASSERTION.
//
// The first commit of this classification gated the WHOLE test, which was
// self-contradicting: the very next assertion says the runaway is "reported to
// the release build too, through the public `last_flush_report()`" — and gating
// retired it from exactly that build. `FlushReport` and
// `SignalRuntime::last_flush_report()` carry no cfg. Everything except the
// panic-message arm now runs in both profiles.
#[test]
fn p4_new_work_is_metered_and_the_bounded_shape_is_fine() {
    struct Nursery {
        keep: RefCell<Vec<(Signal<i32>, EffectHandle)>>,
        hops: Cell<usize>,
        limit: usize,
    }
    fn spawn(nursery: &Rc<Nursery>) {
        let src = Signal::new(0_i32);
        let handle = {
            let src_read = src.clone();
            let nursery = Rc::clone(nursery);
            let first = Cell::new(true);
            guarded_effect(move || {
                let _ = src_read.get();
                if first.get() {
                    first.set(false);
                    return;
                }
                nursery.hops.set(nursery.hops.get() + 1);
                if nursery.hops.get() < nursery.limit {
                    spawn(&nursery);
                }
            })
        };
        nursery.keep.borrow_mut().push((src.clone(), handle));
        src.set(1);
    }
    on_main(|| {
        // ARM 1: self-replicating, artificially capped at 200 generations.
        let n = Rc::new(Nursery {
            keep: RefCell::new(Vec::new()),
            hops: Cell::new(0),
            limit: 200,
        });
        spawn(&n);
        let msg = catch_msg(SignalRuntime::flush);
        let hops = n.hops.get();
        let report = SignalRuntime::last_flush_report();
        let pending = SignalRuntime::has_pending();
        n.keep.borrow_mut().clear();
        SignalRuntime::drain_graveyard();
        println!("P4 arm1: {hops} same-frame hops through fresh nodes -> {msg:?}");
        assert!(
            hops < 200,
            "the self-replicating walker ran to its own artificial limit \
             ({hops} hops) — i.e. nothing in the crate metered the \
             newly-minted work, and only the test's budget stopped it. \
             `FLUSH_ITER_CAP` cannot: every newborn's re-run counter reaches \
             exactly 1."
        );
        // DEBUG-ONLY: reads the cap PANIC, absent in release by construction.
        #[cfg(debug_assertions)]
        assert!(
            msg.as_deref().is_some_and(|m| m.contains("RUNAWAY FLUSH")),
            "…and the runaway must be REPORTED with the house-style \
             round-budget diagnostic; got {msg:?}."
        );
        assert!(
            report.round_budget_exhausted && !pending,
            "…reported to the release build too, through the public \
             `last_flush_report()`, and leaving the graph quiescent. Got \
             {report:?}, has_pending() = {pending}."
        );

        // ARM 2: BOUNDED mint burst — 400 fresh derived nodes minted from one
        // effect body inside one flush. This is the realistic 'tree view
        // builds a derived per expanded row' shape.
        let gate = Signal::new(0_i32);
        let kept: Rc<RefCell<Vec<_>>> = Rc::new(RefCell::new(Vec::new()));
        let builder = {
            let gate = gate.clone();
            let kept = Rc::clone(&kept);
            guarded_effect(move || {
                if gate.get() == 0 {
                    return;
                }
                for i in 0..400_i32 {
                    let s = Signal::new(i);
                    let d = {
                        let s = s.clone();
                        derived(move || s.get() + 1)
                    };
                    kept.borrow_mut().push((s, d));
                }
            })
        };
        gate.set(1);
        let bounded = catch_msg(SignalRuntime::flush);
        let bounded_report = SignalRuntime::last_flush_report();
        println!("P4 arm2: 400 minted nodes in one flush -> {bounded:?}");
        assert!(bounded.is_none(), "a BOUNDED mint burst is not a runaway");
        // The panic channel is compiled out in release, so `bounded.is_none()`
        // alone would be vacuous there. `FlushReport` is profile-independent
        // and keeps arm 2 load-bearing in BOTH builds.
        assert!(
            !bounded_report.is_runaway() && !bounded_report.round_budget_exhausted,
            "a BOUNDED mint burst — 400 fresh nodes from ONE effect body inside \
             ONE flush — must not charge the ROUND budget: that is the whole \
             reason the guard counts rounds and not computations-created. \
             Report: {bounded_report:?}"
        );
        kept.borrow_mut().clear();
        drop((gate, builder));
        SignalRuntime::drain_graveyard();
    });
}

// =========================================================================
// P5 — the ghost owner entry: reproduce, then probe every heal path.
// =========================================================================
#[test]
fn p5_ghost_owner_pins_the_flag_and_only_two_things_clear_it() {
    on_main(|| {
        SignalRuntime::flush();
        assert!(!SignalRuntime::has_pending());

        // A mark for a token no window will ever flush.
        {
            let _s = WakeWindowScope::enter(0x6057);
            SignalRuntime::mark_pending_paint();
        }
        let mut gate = Vec::new();
        for _ in 0..8 {
            SignalRuntime::flush_for(WIN_A);
            gate.push(SignalRuntime::has_pending());
        }
        println!("P5: gate after 8 flush_for(A) with a ghost entry: {gate:?}");
        assert!(gate.iter().all(|g| *g), "the ghost pins the global flag");
        assert!(
            !SignalRuntime::owner_has_pending_paint(WIN_A),
            "no LIVE owner owes a paint, so nothing draws to drain it"
        );

        // Heal path 1: the ghost's OWN flush_for.
        SignalRuntime::flush_for(0x6057);
        assert!(!SignalRuntime::has_pending(), "the owner's own flush heals");

        // Heal path 2: the teardown scrub.
        SignalRuntime::mark_pending_paint_for(0x6057);
        SignalRuntime::forget_owner(0x6057);
        SignalRuntime::flush_for(WIN_A);
        assert!(!SignalRuntime::has_pending(), "the scrub heals");

        // Heal path 3: the window-agnostic flush.
        SignalRuntime::mark_pending_paint_for(0x6057);
        SignalRuntime::flush();
        assert!(!SignalRuntime::has_pending(), "the wholesale flush heals");
        println!("P5: heal paths = own flush_for, forget_owner, flush()");
    });
}

// =========================================================================
// P6 — the nested-flush_for skew is UNREACHABLE, and the gate is idempotent.
// =========================================================================
//
// w4 claims a nested `flush_for(B)` inside `flush_for(A)` produces the state
// `flush_serving`'s own comment forbids — `pending_paint == true` over an
// EMPTY owner set with the broadcast bit clear — and this probe reproduced it,
// then measured that the very next flush repaired it (so the severity was
// "one-frame skew unless the host never flushes again").
//
// **REWRITTEN by the W4-3 fix (RC-1).** The skew was an ORDERING artefact: the
// owner-set discharge ran AFTER `flush_graph` returned, while `flush_graph`
// cleared the global flag at its TOP, so a nested flush running between the
// two halves could re-raise a flag the enclosing flush had already lowered and
// would never lower again. `flush_serving` now discharges the owner set BEFORE
// `flush_graph` and hands the leftover down as `paint_residual`, which
// `flush_graph` step (1) publishes into `Graph::pending_paint`: both halves of
// the fact are written with no user code between them, at EVERY nesting depth.
// The forbidden state is therefore not merely self-healing, it is
// unproduceable through this route.
//
// The probe keeps both arms — the first now pins the CLOSED state, the second
// keeps the idempotence measurement it always made (a second `flush_for(A)`
// must not resurrect anything). `adv_break_v2_wave5_flush_meter.rs::w4`, the
// witness this probe was verifying, flipped RED → GREEN with it.
#[test]
fn p6_a_nested_flush_for_leaves_no_skew_and_the_gate_is_idempotent() {
    on_main(|| {
        SignalRuntime::flush();
        let gate = Signal::new(0_i32);
        let driver = {
            let gate = gate.clone();
            guarded_effect(move || {
                if gate.get() == 0 {
                    return;
                }
                SignalRuntime::flush_for(WIN_B);
            })
        };
        SignalRuntime::mark_pending_paint_for(WIN_A);
        gate.set(1);
        SignalRuntime::flush_for(WIN_A);

        let global = SignalRuntime::has_pending_paint();
        let a = SignalRuntime::owner_has_pending_paint(WIN_A);
        let b = SignalRuntime::owner_has_pending_paint(WIN_B);
        println!("P6: after nested flush_for -> global={global}, A={a}, B={b}");
        assert!(
            !global && !a && !b,
            "PIN: `flush_for(A)` with a nested `flush_for(B)` in an effect body \
             must end CONSISTENT — the global flag down over an empty owner \
             set, not the forbidden `pending_paint == true` over an empty set. \
             Got global={global}, A={a}, B={b}. The discharge now runs BEFORE \
             `flush_graph` and is published as `paint_residual` by step (1), so \
             the two halves cannot be interleaved by a nested flush at any \
             depth. (Pre-fix this arm measured global=true, A=false, B=false.)"
        );

        // A LATER flush_for by the same live window must be a no-op, not a
        // resurrection: the gate is idempotent over an already-clean state.
        SignalRuntime::flush_for(WIN_A);
        let after = SignalRuntime::has_pending_paint();
        println!("P6: one more flush_for(A) -> global={after}");
        assert!(
            !after,
            "PIN: a second `flush_for(A)` over an already-discharged gate must \
             leave it down"
        );

        drop((gate, driver));
        SignalRuntime::flush();
    });
}

// =========================================================================
// P7 — is the reported panic in w1 attributable to the nested flush alone?
// =========================================================================
//
// The same nine writes inside one effect body with NO nested flush coalesce
// into a single round and never trip. So the nesting is load-bearing for the
// SHAPE — but what it buys is nine same-frame rounds, which P1/P2/P3 show is
// the metered quantity.
#[test]
fn p7_nine_coalesced_writes_without_a_nested_flush_do_not_trip() {
    on_main(|| {
        let n = Rc::new(Cell::new(0_usize));
        let row = Signal::new(0_i32);
        let view = {
            let row = row.clone();
            let n = Rc::clone(&n);
            derived(move || {
                n.set(n.get() + 1);
                row.get() * 2
            })
        };
        let _ = view.get();
        let before = n.get();
        let trigger = Signal::new(0_i32);
        let _pump = {
            let (t, row) = (trigger.clone(), row.clone());
            guarded_effect(move || {
                if t.get() == 0 {
                    return;
                }
                for i in 1..=9_i32 {
                    row.set(i);
                }
            })
        };
        trigger.set(1);
        let msg = catch_msg(SignalRuntime::flush);
        let reruns = n.get() - before;
        println!("P7: nine coalesced writes -> {reruns} re-run(s), {msg:?}");
        assert!(msg.is_none());
        assert_eq!(reruns, 1, "coalesced into ONE same-frame re-run");
        drop((row, view, trigger, _pump));
    });
}
