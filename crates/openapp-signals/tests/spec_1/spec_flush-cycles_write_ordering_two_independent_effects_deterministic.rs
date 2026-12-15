//! SPEC — Flush, coalescing & cycles (exhaustive) — W-E1.
//!
//! **Gap probed (inter-EFFECT run-order determinism — UN-contracted).**
//! Two independent effects E1 (reads `a`) and E2 (reads `b`), registered
//! in a fixed order. Writing both `a` and `b` then flushing repeatedly —
//! is the relative run order of E1 vs E2 deterministic across flushes?
//!
//! **Why this is the genuinely-uncertain witness.** The effects-drain
//! order derives from `g.computations.iter()` (graph.rs:420-432) — i.e.
//! slotmap iteration order, which `slotmap` documents as UNSPECIFIED
//! (insertion-order-ish in practice but NOT contractual). ARCH §4.5
//! constrains DERIVED topological order but is SILENT on inter-effect
//! determinism. There is no documented contract to green this against.
//!
//! **Classification.** RED-needs-wiring / LEAVE-RED+FLAG. This witness
//! ENCODES the determinism the spec is silent on; it is marked
//! `#[ignore]` so it does NOT gate the suite. The reason it is authored
//! at all: to pin the gap and to give the Wire phase an executable target.
//! Run it explicitly with `--ignored` to observe today's behavior.
//!
//! **Precise src/ change that would green it (DEFERRED — do NOT wire this
//! phase).** Add an insertion-ordered effect run-list: push
//! `ComputationKey`s onto an ordered `Vec` at `derived`/`effect`
//! registration and drain THAT in the effects phase (graph.rs:420-432)
//! instead of `computations.iter()`. ~40-80 LOC touching the flush
//! scheduler PLUS effect-disposal bookkeeping (removal from the ordered
//! list in `dispose_computation`, graph.rs:623-637, and scope-drop,
//! scope.rs). This crosses the disposal paths the B3 fix + harden floor
//! pin, so it is explicitly DEFERRED per the gap map (the one item NOT
//! wired this phase).
//!
//! **Band-aid-immunity (AP#15).** A SHARED ordered
//! `Rc<RefCell<Vec<&'static str>>>` — E1 pushes `"e1"`, E2 pushes `"e2"`.
//! Across N flushes we collect the per-flush 2-tag window and assert it
//! is IDENTICAL every flush (a stable relative order). Real ordered tags.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// W-E1 — DEFERRED (leave-RED + flag). The relative run order of two
/// independent effects is asserted STABLE across many flushes. There is
/// no spec contract guaranteeing this; greening it requires an
/// insertion-ordered effect schedule (deferred, see module docs).
/// `#[ignore]`d so it does not gate the suite; run with `--ignored`.
#[test]
fn write_ordering_two_independent_effects_deterministic() {
    const FLUSHES: usize = 128;

    let windows = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);
            let b = Signal::new(0_i32);

            let order: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));

            let e1_spy = Rc::clone(&order);
            let _e1 = guarded_effect({
                let a = a.clone();
                move || {
                    let _ = a.get();
                    e1_spy.borrow_mut().push("e1");
                }
            });

            let e2_spy = Rc::clone(&order);
            let _e2 = guarded_effect({
                let b = b.clone();
                move || {
                    let _ = b.get();
                    e2_spy.borrow_mut().push("e2");
                }
            });

            order.borrow_mut().clear(); // drop registration runs

            let mut windows: Vec<Vec<&'static str>> = Vec::new();
            for k in 0..FLUSHES {
                order.borrow_mut().clear();
                a.set(k as i32 + 1);
                b.set(k as i32 + 1);
                SignalRuntime::flush();
                windows.push(order.borrow().clone());
            }
            windows
        })
    });

    // Every flush ran both effects exactly once.
    for (i, w) in windows.iter().enumerate() {
        assert_eq!(
            w.len(),
            2,
            "W-E1: flush #{i} must run both independent effects exactly \
             once; observed {w:?}."
        );
    }
    // LOAD-BEARING (the un-contracted property): the relative order is
    // identical every flush.
    let first = &windows[0];
    for (i, w) in windows.iter().enumerate() {
        assert_eq!(
            w, first,
            "W-E1 (LOAD-BEARING, DEFERRED): the relative run order of two \
             independent effects MUST be deterministic across flushes. \
             Flush #{i} observed {w:?} but flush #0 observed {first:?}. \
             There is no spec contract for this today — greening requires \
             an insertion-ordered effect schedule (deferred)."
        );
    }
}
