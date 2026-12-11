//! HARDEN — Flush, coalescing & dependency cycles — Witness W3.
//!
//! **GAP-B (H2 footgun): the epoch self-update shadow is unpinned.**
//! `Signal::update` (`signal.rs:370-425`) clone-reads the current value
//! OUT of the graph borrow (`signal.rs:387-400`), runs the user closure on
//! the LOCAL `T` outside any borrow (`signal.rs:405`), then writes the
//! local back (`signal.rs:418`). Consequently a `self.set(..)` issued from
//! INSIDE that same `update` closure is **shadowed**: `update`'s write-back
//! of its local copy clobbers the inner write — "last write wins on
//! `update` return". This is the documented coalescing shape
//! (`signal.rs:329-338`) and the reason the rustdoc steers model authors
//! to `set(peek()+1)` (W3b proves that escape hatch is NOT shadowed).
//!
//! **Property pinned.** Inside `a.update(|local| { *local = 100;
//! a.set(7); })`, the inner `a.set(7)` is lost: the post-`update` cell
//! value is 100, and 7 NEVER appears in the value sequence a witness
//! effect observes across the flush.
//!
//! **Band-aid-immunity (AP#15).** Observable is an ordered
//! `Rc<RefCell<Vec<i32>>>` a subscriber effect pushes `a.peek()` into,
//! PLUS the direct post-`update` `a.peek()`. Real observed cell-value
//! state — never a return value, bool, or `has_pending` proxy. The
//! load-bearing assertion is "7 is absent from the observed sequence and
//! 100 is present".
//!
//! **Harness.** Singleton-worker mirror (`runtime.rs:869-916`); run with
//! `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// W3 — a `self.set(..)` issued from inside `self.update(..)` is shadowed
/// by `update`'s write-back; the inner value is lost.
#[test]
fn self_set_inside_update_closure_is_shadowed_by_writeback() {
    on_main(|| {
        let scope = SignalScope::new();

        // Sequence of values a subscriber effect observes for `a` across
        // every flush-driven run. Collected outside scope.run for the
        // post-teardown assertion.
        let observed: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let observed_out = Rc::clone(&observed);
        // The direct post-`update` peek (the cell's settled value).
        let post_update_peek: Rc<RefCell<Option<i32>>> = Rc::new(RefCell::new(None));
        let post_update_out = Rc::clone(&post_update_peek);

        scope.run(|| {
            let a = Signal::new(0_i32);

            let spy = Rc::clone(&observed);
            let _witness = guarded_effect({
                let a = a.clone();
                move || {
                    // `get()` subscribes this effect to `a` (records the dep
                    // edge), so it re-runs on the settled write; the pushed
                    // value is the REAL observed cell state.
                    let v = a.get();
                    spy.borrow_mut().push(v);
                }
            });

            // Reset to count only post-registration observations.
            observed.borrow_mut().clear();

            // The footgun: write `100` to the local, AND call `a.set(7)`
            // mid-closure. The closure runs outside the graph borrow
            // (signal.rs:401-405); `a.set(7)` writes 7 to the cell +
            // enqueues. Then `update`'s write-back (signal.rs:418)
            // overwrites the cell with the local `100`.
            a.update(|local| {
                *local = 100;
                a.set(7); // shadowed by the write-back of `local`
            });

            // Settled cell value immediately after `update` returns,
            // BEFORE flush — this is the cell-state observable.
            *post_update_peek.borrow_mut() = Some(a.peek());

            SignalRuntime::flush();
        });

        // The cell settled on the closure's local result (100), NOT the
        // inner set (7).
        assert_eq!(
            *post_update_out.borrow(),
            Some(100),
            "W3 shadow (LOAD-BEARING): the post-`update` cell value MUST \
             be the closure's local result (100). The inner `a.set(7)` is \
             clobbered by update's write-back (signal.rs:418). If the \
             value were 7, the write-back ordering documented at \
             signal.rs:329-338 would have regressed."
        );

        let seq = observed_out.borrow();
        // 7 must NEVER appear in the observed value sequence — it was
        // shadowed before any subscriber could see it.
        assert!(
            !seq.contains(&7),
            "W3 shadow (LOAD-BEARING): the shadowed inner value 7 MUST \
             never surface to a subscriber. Observed value sequence: {:?}.",
            *seq
        );
        // 100 IS observed (the settled value drives the subscriber).
        assert!(
            seq.contains(&100),
            "W3: the subscriber MUST observe the settled value 100. \
             Observed: {:?}.",
            *seq
        );
    });
}
