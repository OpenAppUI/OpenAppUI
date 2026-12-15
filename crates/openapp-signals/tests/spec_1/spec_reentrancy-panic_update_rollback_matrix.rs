//! SPEC — Reentrancy & panic-safety — exhaustive — W-c.
//!
//! Property: `Signal::update`'s panic-rollback holds at DISTINCT panic
//! points and for NON-Copy payloads, all leaving the cell at its pre-update
//! value; and the `set` path (no user closure) commits atomically as a
//! contrast leg. This extends W1
//! (`harden_..._update_closure_panic_preserves_value`), which pins ONE
//! panic point on a `Copy` `i32`.
//!
//! Legs (driven sequentially within the single test body, all on the worker):
//!   (i)   `update` panics BEFORE any mutation — cell unchanged.
//!   (ii)  `update` panics AFTER mutating a `Vec<i32>` payload mid-push —
//!         the cell keeps its pre-update Vec (length + contents).
//!   (iii) `update` peeks a SIBLING signal inside the closure, mutates self,
//!         then panics — self's cell unchanged AND the sibling unchanged.
//!   (iv)  CONTRAST: `set` (no user closure, value moved by-value) commits
//!         fully — there is no partial-write window.
//!
//! # Mechanism witnessed
//!
//! `Signal::update` (signal.rs:861-955) clones the current value OUT of an
//! immutable borrow (step 1), runs the user closure on the LOCAL outside any
//! borrow (step 2, line 924 `f(&mut local)`), then re-acquires `borrow_mut`
//! and writes the local back + enqueues dirty ONLY on normal return
//! (step 3, lines 936-950). A panic in `f` unwinds past the write-back, so
//! the cell retains its pre-update value regardless of how far the closure
//! mutated the LOCAL — every leg here keeps its closure free of self-writes,
//! which is the precondition for that (a closure that self-`set`s commits
//! that write for real; `adv_break_v2.rs::r7_*` pins it). `set`
//! (signal.rs::set_write) takes the value by move and has no user closure,
//! so its only observable is a full atomic commit.
//!
//! # Why this is band-aid-immune (AP#15)
//!
//! Every leg asserts on the REAL cell read back via `peek()` (including the
//! `Vec` payload's length and contents, and the untouched sibling) after a
//! caught panic — never a return value, a bool, or a `has_pending` proxy. A
//! mutation of the cell on the unwind path would change the peeked value and
//! flip the leg RED.
//!
//! # Classification expectation
//!
//! GREEN-coverage — the rollback contract already exists; this exhaustively
//! pins it across panic points and a non-Copy payload. No src/ change.
//!
//! # Harness
//!
//! Singleton-worker `on_main` harness; `--test-threads=1`; own binary.

use openapp_signals::{Signal, SignalScope};

use openapp_test_worker::on_main;

/// `update` panic-rollback across distinct panic points + a non-Copy
/// payload; `set` commits atomically as a contrast.
#[test]
fn update_rollback_holds_across_panic_points_and_non_copy_payloads() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ---- Leg (i): panic BEFORE any mutation ----
            let a = Signal::new(7_i32);
            let r_i = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                a.update(|_v| {
                    panic!("leg (i): panic before mutating the local (W-c)");
                });
            }));
            assert!(r_i.is_err(), "leg (i): panic must propagate out of update");
            assert_eq!(
                a.peek(),
                7,
                "leg (i): cell unchanged — closure panicked before touching \
                 the local"
            );

            // ---- Leg (ii): panic AFTER mutating a Vec<i32> mid-push ----
            let v = Signal::new(vec![1_i32, 2, 3]);
            let r_ii = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                v.update(|vec| {
                    // Mutate the LOCAL clone partway, then panic. If the
                    // write-back fired on unwind, the cell would carry the
                    // partially-mutated [1,2,3,99].
                    vec.push(99);
                    assert_eq!(vec.len(), 4, "local clone mutated in-flight");
                    panic!("leg (ii): panic after mutating the Vec local (W-c)");
                });
            }));
            assert!(
                r_ii.is_err(),
                "leg (ii): panic must propagate out of update"
            );
            assert_eq!(
                v.peek(),
                vec![1, 2, 3],
                "leg (ii): the Vec cell keeps its pre-update contents — the \
                 partially-pushed local was never written back"
            );

            // ---- Leg (iii): peek a SIBLING, mutate self, then panic ----
            let self_sig = Signal::new(String::from("orig"));
            let sibling = Signal::new(100_i32);
            let r_iii = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self_sig.update(|s| {
                    // Re-enter the runtime to read a sibling (exercises the
                    // re-entrancy path inside a panicking update body).
                    let observed = sibling.peek();
                    assert_eq!(observed, 100, "sibling read OK from inside update");
                    // Mutate self's local, then panic.
                    s.push_str("-mutated");
                    panic!("leg (iii): panic after sibling peek + self mutate (W-c)");
                });
            }));
            assert!(
                r_iii.is_err(),
                "leg (iii): panic must propagate out of update"
            );
            assert_eq!(
                self_sig.peek(),
                "orig",
                "leg (iii): self cell unchanged — the appended local was never \
                 written back"
            );
            assert_eq!(
                sibling.peek(),
                100,
                "leg (iii): the peeked sibling is read-only and unchanged"
            );

            // ---- Leg (iv) CONTRAST: `set` commits atomically (no closure) ----
            // Liveness + contrast: after all the caught panics the runtime is
            // coherent, and `set` (which has no user-code window) writes the
            // full value. Demonstrates that the rollback is a property of the
            // CLOSURE path, not of writes in general.
            self_sig.set(String::from("committed"));
            assert_eq!(
                self_sig.peek(),
                "committed",
                "leg (iv) contrast: `set` commits the full value atomically — \
                 no partial-write window because there is no user closure"
            );
            // And a normal (non-panicking) update still commits, proving the
            // path is undamaged by the prior caught panics.
            v.update(|vec| vec.push(4));
            assert_eq!(
                v.peek(),
                vec![1, 2, 3, 4],
                "a normal update after the caught panics commits fully — the \
                 update path is undamaged"
            );
        });
    });
}
