//! SPEC — Flush, coalescing & cycles (exhaustive) — W-E2.
//!
//! **Gap closed (the CONTRACTED half of write-ordering).** The
//! topological-recompute guarantee (ARCH §4.5 "topological order") says a
//! downstream derived recomputes only AFTER its upstream settles. The
//! floor pins glitch-freedom via the diamond (no torn intermediate
//! value) but never pins the recompute ORDER directly with an ordered
//! tag log. This witness does.
//!
//! **Property.** In a chain `a → b → c` (`b = derived(|| a.get()+1)`,
//! `c = derived(|| b.get()+1)`), a write to `a` recomputes `b` STRICTLY
//! before `c` within the flush. Mechanism: the derived-to-fixpoint inner
//! loop (graph.rs:371-417) re-collects the dirty-derived set each pass —
//! `b` is dirty first (its dep `a` changed), recomputes, writes `b` which
//! marks `c` dirty; the next pass picks up `c`. So `b` precedes `c`.
//!
//! **Band-aid-immunity (AP#15).** A SHARED ordered
//! `Rc<RefCell<Vec<&'static str>>>` — `b`'s closure pushes `"b"`, `c`'s
//! closure pushes `"c"` — across several flushes. We assert every `"b"`
//! precedes its paired `"c"` (per-flush pair ordering), a real ordered
//! Vec of tags, not a count.
//!
//! **Distinct from W-E1.** W-E1 probes the UN-contracted inter-EFFECT
//! order (no spec contract → left RED). This W-E2 is the documented
//! inter-DERIVED dependency order → GREEN.
//!
//! **Classification.** GREEN-coverage — pure tests-only addition; no src
//! change.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// W-E2 — across multiple flushes, the upstream derived `b` always
/// recomputes before the downstream derived `c`.
#[test]
fn derived_recompute_order_respects_dependency() {
    let order = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);

            // Shared ordered tag log. Each derived closure pushes its tag
            // on recompute.
            let order: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));

            let b_spy = Rc::clone(&order);
            let b = derived({
                let a = a.clone();
                move || {
                    b_spy.borrow_mut().push("b");
                    a.get() + 1
                }
            });

            let c_spy = Rc::clone(&order);
            let _c = derived(move || {
                c_spy.borrow_mut().push("c");
                b.get() + 1
            });

            // Drop the registration-run tags.
            order.borrow_mut().clear();

            // Several flushes, each forced to recompute both b and c by a
            // changed `a`.
            for k in 1..=4 {
                a.set(k * 10);
                SignalRuntime::flush();
            }

            order.borrow().clone()
        })
    });

    // Each flush appends exactly one "b" then one "c". Across 4 flushes:
    // [b,c,b,c,b,c,b,c]. The load-bearing property is per-flush ordering:
    // every "b" at even index, every "c" at odd index.
    assert_eq!(
        order,
        vec!["b", "c", "b", "c", "b", "c", "b", "c"],
        "W-E2 (LOAD-BEARING): the upstream derived `b` MUST recompute \
         before the downstream derived `c` in every flush (topological \
         order, ARCH §4.5). Observed recompute tag order: {order:?}."
    );
    // Defensive: pairwise b-before-c within each flush window.
    for chunk in order.chunks(2) {
        assert_eq!(
            chunk,
            ["b", "c"],
            "W-E2 (LOAD-BEARING): each per-flush recompute window MUST be \
             [b, c] (upstream-before-downstream). Observed window \
             {chunk:?} in {order:?}."
        );
    }
}
