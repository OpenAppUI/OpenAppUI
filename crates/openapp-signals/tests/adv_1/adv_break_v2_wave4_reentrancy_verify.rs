//! VERIFIER probes for the wave-4 "reentrancy-matrix" audit.
//!
//! These are INDEPENDENT reproductions of the four claims in
//! `adv_break_v2_wave4_reentrancy.rs`, deliberately built with different
//! shapes / different observables than the auditor used, so that a defect
//! in the auditor's harness cannot survive here.
//!
//! Every test asserts the CORRECT behavior, house-idiom style.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, EffectHandle, ReadSignal, Signal, SignalRuntime};

use openapp_test_worker::on_main;

// -------------------------------------------------------------------------
// v1 family — W4-1 (nested flush replays the stale dirty-effect snapshot).
// -------------------------------------------------------------------------

// v1a: the pumping effect is registered LAST. Its nested flush finds no
// still-dirty later sibling, so nothing is replayed. If this PASSES while
// v1b fails, the defect is genuinely the stale snapshot + registration
// order, not "a nested flush always double-runs everything".
#[test]
fn v1a_pump_registered_last_must_not_duplicate_any_sibling() {
    on_main(|| {
        let a = Signal::new(0_i32);
        let counts = Rc::new(RefCell::new(vec![0_u32; 3]));
        let mut hs: Vec<EffectHandle> = Vec::new();
        for i in 0..2_usize {
            let a = a.clone();
            let counts = Rc::clone(&counts);
            hs.push(guarded_effect(move || {
                let _ = a.get();
                counts.borrow_mut()[i] += 1;
            }));
        }
        {
            let a = a.clone();
            let counts = Rc::clone(&counts);
            hs.push(guarded_effect(move || {
                let _ = a.get();
                counts.borrow_mut()[2] += 1;
                SignalRuntime::flush();
            }));
        }
        SignalRuntime::flush();
        counts.borrow_mut().iter_mut().for_each(|n| *n = 0);
        a.set(1);
        SignalRuntime::flush();
        let observed = counts.borrow().clone();
        drop(hs);
        assert_eq!(
            observed,
            vec![1, 1, 1],
            "v1a: pump-last must leave every effect at exactly one run"
        );
    });
}

// v1b: pump registered FIRST, counted (not logged) observable, three
// siblings. Independent reproduction of W4-1.
#[test]
fn v1b_pump_registered_first_must_not_duplicate_its_siblings() {
    on_main(|| {
        let a = Signal::new(0_i32);
        let counts = Rc::new(RefCell::new(vec![0_u32; 3]));
        let mut hs: Vec<EffectHandle> = Vec::new();
        {
            let a = a.clone();
            let counts = Rc::clone(&counts);
            hs.push(guarded_effect(move || {
                let _ = a.get();
                counts.borrow_mut()[0] += 1;
                SignalRuntime::flush();
            }));
        }
        for i in 1..3_usize {
            let a = a.clone();
            let counts = Rc::clone(&counts);
            hs.push(guarded_effect(move || {
                let _ = a.get();
                counts.borrow_mut()[i] += 1;
            }));
        }
        SignalRuntime::flush();
        counts.borrow_mut().iter_mut().for_each(|n| *n = 0);
        a.set(1);
        SignalRuntime::flush();
        let observed = counts.borrow().clone();
        drop(hs);
        assert_eq!(
            observed,
            vec![1, 1, 1],
            "v1b: one write must run each effect once; observed {observed:?}"
        );
    });
}

// -------------------------------------------------------------------------
// v2 family — W4-2 (nested flush from a derived body).
// -------------------------------------------------------------------------

// v2a: count how many times the WATCHER effect runs per write when a
// sibling derived pumps. The auditor's claim implies 2 (a torn run inside
// the nested flush, then a corrected run in the outer round).
#[test]
fn v2a_a_pumping_derived_must_not_make_the_watcher_run_twice_per_write() {
    on_main(|| {
        let a = Signal::new(1_i32);
        let z = {
            let a = a.clone();
            derived(move || {
                let v = a.get();
                SignalRuntime::flush();
                v
            })
        };
        let p = {
            let a = a.clone();
            derived(move || a.get() * 2)
        };
        let runs = Rc::new(Cell::new(0_u32));
        let watch = {
            let (z, p) = (z.clone(), p.clone());
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                let _ = (z.get(), p.get());
                runs.set(runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        runs.set(0);
        a.set(2);
        SignalRuntime::flush();
        let n = runs.get();
        drop((watch, z, p));
        assert_eq!(
            n, 1,
            "v2a: one write must fire the watcher once; fired {n} times"
        );
    });
}

// v2b: does the pumping derived's SIBLING derived get recomputed twice
// (the (2c) twin of W4-1 the auditor asserts in prose but does not pin)?
#[test]
fn v2b_a_pumping_derived_must_not_double_recompute_its_sibling_derived() {
    on_main(|| {
        let a = Signal::new(1_i32);
        let z = {
            let a = a.clone();
            derived(move || {
                let v = a.get();
                SignalRuntime::flush();
                v
            })
        };
        let recomputes = Rc::new(Cell::new(0_u32));
        let p = {
            let a = a.clone();
            let recomputes = Rc::clone(&recomputes);
            derived(move || {
                recomputes.set(recomputes.get() + 1);
                a.get() * 2
            })
        };
        // Keep both alive + subscribed.
        let watch = {
            let (z, p) = (z.clone(), p.clone());
            guarded_effect(move || {
                let _ = (z.get(), p.get());
            })
        };
        SignalRuntime::flush();
        recomputes.set(0);
        a.set(2);
        SignalRuntime::flush();
        let n = recomputes.get();
        drop((watch, z, p));
        assert_eq!(
            n, 1,
            "v2b: one write must recompute the sibling derived once; got {n}"
        );
    });
}

// -------------------------------------------------------------------------
// v3 family — W4-3 (paint attribution stripped by the trailing clears).
// -------------------------------------------------------------------------

// v3a: the SYMMETRIC baseline the auditor claims distinguishes this from
// wave-2's known N5 — a mark made outside the flush leaves
// pending_paint == false after the flush, so no forbidden state.
#[test]
fn v3a_a_mark_made_before_a_flush_leaves_a_symmetric_state() {
    on_main(|| {
        const W: u64 = 0xABCD;
        SignalRuntime::mark_pending_paint_for(W);
        SignalRuntime::flush();
        let global = SignalRuntime::has_pending_paint();
        let attributed = SignalRuntime::owner_has_pending_paint(W);
        assert_eq!(
            (global, attributed),
            (false, false),
            "v3a: the pre-flush mark must be cleared SYMMETRICALLY"
        );
    });
}

// v3b: the bare `mark_pending_paint()` arm (broadcast fallback), not the
// `_for` arm the auditor used — confirms the defect is in the ordering of
// the trailing clears, not in one specific mark entry point.
#[test]
fn v3b_a_bare_mark_from_inside_a_flush_must_not_leave_an_asymmetric_state() {
    on_main(|| {
        let a = Signal::new(0_i32);
        let marker = {
            let a = a.clone();
            guarded_effect(move || {
                let _ = a.get();
                SignalRuntime::mark_pending_paint();
            })
        };
        SignalRuntime::flush();
        a.set(1);
        SignalRuntime::flush();
        let global = SignalRuntime::has_pending_paint();
        let any_window = SignalRuntime::owner_has_pending_paint(1);
        let pending = SignalRuntime::has_pending();
        drop(marker);
        assert!(
            !global || any_window,
            "v3b: pending_paint={global} with owner_has_pending_paint=\
             {any_window} (has_pending={pending}) — the forbidden coexistence"
        );
    });
}

// -------------------------------------------------------------------------
// v4 family — W4-4 (derived() leaks its sources to the enclosing comp).
// -------------------------------------------------------------------------

// v4a: build the inner derived EXACTLY ONCE (guarded), so no per-run
// rebuild churn can explain the parent's re-run. After the build run the
// parent never touches `src` again; a single extra parent run therefore
// proves the leaked edge, and nothing else can.
#[test]
fn v4a_a_derived_built_once_inside_an_effect_must_not_subscribe_the_parent() {
    on_main(|| {
        thread_local! {
            static KEEP: RefCell<Option<ReadSignal<i32>>> = const { RefCell::new(None) };
        }
        let src = Signal::new(0_i32);
        let gate = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_u32));
        let parent = {
            let src = src.clone();
            let gate = gate.clone();
            let runs = Rc::clone(&runs);
            let built = Cell::new(false);
            guarded_effect(move || {
                let _ = gate.get();
                runs.set(runs.get() + 1);
                if !built.get() {
                    built.set(true);
                    let src = src.clone();
                    let d = derived(move || src.get() / 1000);
                    KEEP.with(|k| *k.borrow_mut() = Some(d));
                }
            })
        };
        SignalRuntime::flush();
        let base = runs.get();
        src.set(7); // value/1000 is still 0 — the derived cannot have changed
        SignalRuntime::flush();
        let extra = runs.get() - base;
        KEEP.with(|k| *k.borrow_mut() = None);
        drop(parent);
        assert_eq!(
            extra, 0,
            "v4a: the parent effect never reads `src` itself, and the inner \
             derived's value never changed, yet the parent re-ran {extra} \
             time(s) — the untracked initial `f()` filed `src` against the \
             PARENT"
        );
    });
}

// v4b: the same leak with a DERIVED as the parent (the auditor only shows
// an effect parent). NOTE the guard subtlety: a `built` flag does NOT work
// here, because a derived parent's OWN untracked initial run fires first
// (with an empty tracking stack) and would consume the flag — the tracked
// registration run would then never build, and the leak would not occur.
// So the inner derived is minted on EVERY parent run.
#[test]
fn v4b_a_derived_built_inside_a_derived_must_not_subscribe_the_parent() {
    on_main(|| {
        thread_local! {
            static KEEP: RefCell<Option<ReadSignal<i32>>> = const { RefCell::new(None) };
        }
        let src = Signal::new(0_i32);
        let gate = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_u32));
        let parent = {
            let src = src.clone();
            let gate = gate.clone();
            let runs = Rc::clone(&runs);
            derived(move || {
                let g = gate.get();
                runs.set(runs.get() + 1);
                let src = src.clone();
                let d = derived(move || src.get() / 1000);
                KEEP.with(|k| *k.borrow_mut() = Some(d));
                g
            })
        };
        let sub = {
            let parent = parent.clone();
            guarded_effect(move || {
                let _ = parent.get();
            })
        };
        SignalRuntime::flush();
        let base = runs.get();
        src.set(7);
        SignalRuntime::flush();
        let extra = runs.get() - base;
        KEEP.with(|k| *k.borrow_mut() = None);
        drop((sub, parent));
        assert_eq!(
            extra, 0,
            "v4b: a derived parent re-ran {extra} time(s) on a write it never \
             reads — same leak, derived-on-derived"
        );
    });
}

// v4c: the top-level control — a `derived()` built with NO enclosing
// computation records nothing anywhere it should not.
#[test]
fn v4c_a_toplevel_derived_leaks_nothing() {
    on_main(|| {
        let src = Signal::new(0_i32);
        let d = {
            let src = src.clone();
            derived(move || src.get() / 1000)
        };
        let runs = Rc::new(Cell::new(0_u32));
        let watch = {
            let d = d.clone();
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                let _ = d.get();
                runs.set(runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        let base = runs.get();
        for v in 1..5_i32 {
            src.set(v);
            SignalRuntime::flush();
        }
        let extra = runs.get() - base;
        drop((watch, d));
        assert_eq!(extra, 0, "v4c: the memo must absorb all four writes");
    });
}
