//! SPEC — Reentrancy & panic-safety — exhaustive — W-b.
//!
//! Property: in a derived chain `root → mid → leaf`, a panic in `mid`'s
//! recompute (when `root` hits a sentinel) leaves the cascade in a coherent
//! state:
//!   (a) `root`'s committed new value survives (the upstream already wrote
//!       through `write_derived_memoized` before `mid` ran);
//!   (b) `leaf` keeps its prior value (it never recomputed — its recompute
//!       sits downstream of the panicked `mid`);
//!   (c) the tracking stack is clean across the unwind (the shared
//!       `run_computation` `PopOnDrop` guard), so a later bare `get()` +
//!       unrelated `set()` + flush is a clean no-op (does NOT re-run the
//!       orphaned `mid`); and
//!   (d) a corrective `root.set(safe)` + flush recomputes the WHOLE chain
//!       correctly.
//!
//! This extends W3 (`harden_..._panic_in_derived_isolated_value_unchanged`),
//! which panics a single LEAF derived. Here the panicking node sits MID
//! cascade — upstream already recomputed, downstream not yet — a stronger
//! B1/PopOnDrop regression guard.
//!
//! # Mechanism witnessed
//!
//! In `flush_graph`'s derived loop (graph.rs:388-402), each dirty derived's
//! dirty bit is cleared + `iter_count` bumped INSIDE the borrow, THEN
//! `run_computation` runs OUTSIDE the borrow. The chain recomputes in
//! dependency order: `root` first (writes its new value via
//! `write_derived_memoized`, signal.rs:469+, which re-marks `mid` dirty),
//! then `mid` (panics — the panic unwinds BEFORE its
//! `write_derived_memoized` is reached, so `mid`'s output never half-commits
//! and `leaf` is never re-marked/run). The panic propagates straight out of
//! `flush()`. `root`'s write is already committed; `leaf`'s value is
//! untouched. The `PopOnDrop` guard in `run_computation` pops the
//! tracking-stack entry for the panicked `mid` on the unwind path.
//!
//! # Why this is band-aid-immune (AP#15)
//!
//! Observables are all REAL signal/graph state: `root.peek()` / `mid.peek()`
//! / `leaf.peek()` cell reads; an ordered `Rc<RefCell<Vec<&str>>>` recompute
//! spy; and a `catch_unwind` Ok/Err around the recovery flush (which would
//! re-panic if the orphaned `mid` mis-subscribed a later bare read). No
//! return value, no bool, no `has_pending` proxy.
//!
//! # Classification expectation
//!
//! GREEN-coverage — the spec surface already exists; this exhaustively pins
//! mid-cascade panic behavior. No src/ change required.
//!
//! # Harness
//!
//! Singleton-worker `on_main` harness; `--test-threads=1`; own binary.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// A panic in a MID-cascade derived leaves the upstream's committed value
/// intact, the downstream untouched, and the runtime recoverable.
#[test]
fn panic_in_mid_cascade_derived_keeps_upstream_committed_and_recovers() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let src = Signal::new(0_i32);

            // Ordered recompute spy — each derived pushes its name when it
            // (re)computes. Lets us prove `leaf` never recomputed in the
            // panicking flush.
            let spy: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));

            // root = src + 10. Always succeeds.
            let src_r = src.clone();
            let spy_r = Rc::clone(&spy);
            let root = derived(move || {
                spy_r.borrow_mut().push("root");
                src_r.get() + 10
            });

            // mid = root * 2, but PANICS when root hits the sentinel 15
            // (i.e. when src == 5). The panic fires AFTER root committed its
            // new value but BEFORE mid writes anything.
            let root_m = root.clone();
            let spy_m = Rc::clone(&spy);
            let mid = derived(move || {
                spy_m.borrow_mut().push("mid");
                let r = root_m.get();
                if r == 15 {
                    panic!("intentional panic in MID-cascade derived (W-b) at root==15");
                }
                r * 2
            });

            // leaf = mid + 1. Recomputes only after mid succeeds.
            let mid_l = mid.clone();
            let spy_l = Rc::clone(&spy);
            let leaf = derived(move || {
                spy_l.borrow_mut().push("leaf");
                mid_l.get() + 1
            });

            // Seed at src==0: root=10, mid=20, leaf=21.
            SignalRuntime::flush();
            assert_eq!(root.peek(), 10, "baseline root");
            assert_eq!(mid.peek(), 20, "baseline mid");
            assert_eq!(leaf.peek(), 21, "baseline leaf");
            spy.borrow_mut().clear();

            // Drive src to 5 → root recomputes to 15 → mid panics.
            src.set(5);
            let flush1 = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            assert!(
                flush1.is_err(),
                "the panic in the MID derived must propagate out of flush()"
            );

            // (a) LOAD-BEARING: root's NEW value (15) is committed — the
            // upstream recomputed and wrote through write_derived_memoized
            // before mid ran and panicked.
            assert_eq!(
                root.peek(),
                15,
                "upstream `root` must keep its committed recomputed value (15) \
                 even though the downstream `mid` panicked"
            );

            // (b) LOAD-BEARING: leaf is UNTOUCHED — it sits downstream of the
            // panicked mid and was never recomputed; its prior value stands.
            assert_eq!(
                leaf.peek(),
                21,
                "downstream `leaf` must keep its prior value (21) — it never \
                 recomputed because the panic aborted the flush before leaf"
            );

            // mid's output cell is unchanged (write never reached).
            assert_eq!(
                mid.peek(),
                20,
                "the panicked `mid` output cell is never half-committed \
                 (write_derived_memoized was never reached)"
            );

            // LOAD-BEARING ordering: in the panicking flush, `root`
            // recomputed and `mid` recomputed (and panicked); `leaf` did
            // NOT recompute (it is strictly after the aborted mid).
            assert_eq!(
                *spy.borrow(),
                vec!["root", "mid"],
                "recompute order in the panicking flush: root then mid; leaf \
                 must NOT appear (flush aborted at mid)"
            );

            // (c) Tracking-stack cleanliness probe: a brand-new unrelated
            // signal, read once with a bare get() outside every computation,
            // then written + flushed. If the panicked `mid` were orphaned on
            // the tracking stack, the bare get() would mis-subscribe `other`
            // and this flush would re-run mid → re-panic.
            let other = Signal::new(0_i32);
            let _ = other.get();
            other.set(99);
            let flush2 = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            assert!(
                flush2.is_ok(),
                "REGRESSION GUARD: flush after an unrelated bare get()+set() \
                 must NOT re-run the panicked mid — the PopOnDrop guard in \
                 run_computation must have popped mid's tracking-stack entry \
                 on the unwind"
            );

            // (d) Corrective recompute: move src to a safe value; the WHOLE
            // chain recomputes correctly.
            spy.borrow_mut().clear();
            src.set(2);
            let flush3 = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            assert!(flush3.is_ok(), "corrective flush must succeed (root!=15)");
            assert_eq!(root.peek(), 12, "corrective: root = 2 + 10");
            assert_eq!(mid.peek(), 24, "corrective: mid = 12 * 2");
            assert_eq!(
                leaf.peek(),
                25,
                "corrective: leaf = 24 + 1 — chain fully recovered"
            );
            assert_eq!(
                *spy.borrow(),
                vec!["root", "mid", "leaf"],
                "corrective flush recomputes the full chain in dependency order"
            );
        });
    });
}
