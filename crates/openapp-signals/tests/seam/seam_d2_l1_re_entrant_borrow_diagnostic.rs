//! **Class E #28 — CLOSED via P3.5.13.** Mechanism witnesses for the
//! `Signal::update` re-entrant `RefCell` borrow defect.
//!
//! # Pre-fix history (CLOSED)
//!
//! The user-reported panic surfaced at
//! `crates/openapp-signals/src/signal.rs:227:27`:
//!
//! ```text
//! thread 'main' panicked at signal.rs:227:27:
//! already mutably borrowed: BorrowError
//! ```
//!
//! Line 227 is inside `Signal::peek`, which takes `graph.borrow()`. The
//! re-entrancy site was `Signal::update` — the pre-fix shape held
//! `let mut g = graph.borrow_mut();` ACROSS the user closure invocation.
//! Any `Signal<U>` method call from inside the closure that took
//! `borrow()` or `borrow_mut()` on the same `RefCell<Graph>`
//! conflicted with the live mutable borrow and panicked.
//!
//! **Closure carrier:** P3.5.13 (`phase3.5/p3-5-13-class-e-28-signal-re-
//! entrant-borrow-closure`) applied Option A "defer-user-code":
//! `Signal::update` now clone-reads the value out of `graph.borrow()`,
//! runs the user closure on the LOCAL `T` outside any graph borrow,
//! then re-acquires `borrow_mut()` to write back + enqueue dirty. The
//! new `where T: Clone` bound is satisfied by every in-tree `Signal<T>`
//! (audit per `docs/build/impl/class-e-28-signal-re-entrant-borrow-
//! diagnosis.md` §5 Option A — zero violations).
//!
//! # Why Phase 3.3's 82/82 coverage missed this
//!
//! D2 × L1 tests (`tests/cycle_detection.rs`, `tests/diamond.rs`,
//! `tests/test_topo_order.rs`, etc.) exercise signal-graph correctness
//! under well-formed API usage. None simulated "user closure invoked
//! DURING `Signal::update` re-enters the API with `.peek()` / `.get()`
//! / `.set()` / `Signal::new` on the same OR a different signal." This
//! was a Class E shielded-defect — AP#17 mechanism-witness BINDING
//! predicted the gap but the audit-mechanism-witness gate covers only
//! tests with `SEAM-WITNESS-REVERT-ENV` companions, and re-entrancy has
//! no revert env (a code revert IS the env).
//!
//! # AP#15 BINDING — closure-sharing protocol applied (P3.5.13)
//!
//! Pre-fix: each Pattern A/B/C/D/E test carried
//! `#[should_panic(expected = "...")]` + `kind=diagnostic`. Post-fix
//! (this file at P3.5.13 land): each pattern is `#[test]` +
//! `kind=mechanism-witness` and asserts the actual post-fix observable
//! — a clean retain, a sum, a push, a sibling set, an effect-driven
//! accumulator. Reverting the clone-read-out pattern in
//! `Signal::update` flips all 5 patterns RED + the regression RED;
//! load-bearing per AP#18 mechanism-witness audit discipline.
//!
//! The boundary witnesses (Pattern boundary witnesses for `set` and
//! `derived`) passed pre-fix and continue passing post-fix — they pin
//! the API surfaces that were NEVER affected by the re-entrancy
//! defect. Per AP#19 the SEAM-TEST-TAXONOMY `kind=` field uses the
//! 4 canonical kinds only (`mechanism-witness` / `ship-gate` /
//! `diagnostic` / `flake-tolerated`); the boundary witnesses carry
//! `kind=mechanism-witness` because they pin the production mechanism
//! ("`Signal::set` cannot re-enter because it takes `T` not `F`";
//! "`derived` body runs outside the graph borrow per
//! `run_computation` design").

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, Signal, SignalRuntime, SignalScope};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread.
//
// `openapp-signals` pins the runtime to the first thread that touches it via
// a process-global `OnceLock<ThreadId>` (src/runtime.rs). libtest spawns a
// fresh worker thread per `#[test]`, so without this every test after the
// first would trip the affinity assert. Routing every test body through this
// singleton worker keeps all runtime access on one thread.
// =========================================================================

use openapp_test_worker::on_main;

// =========================================================================
// Pattern A — `update` callback calls `.peek()` on a DIFFERENT signal.
// =========================================================================

/// Pattern A — `signal.update(|val| { val.retain(|item| !item.flag.peek()) })`.
///
/// This is the **Clear Completed** smoking gun from
/// `examples/todo/src/lib.rs:555`:
///
/// ```ignore
/// .on_click(move |_| todos_clone.update(
///     |list| list.retain(|it| !it.done.peek())))
/// ```
///
/// Pre-fix: the outer `update` mutably borrowed the graph; inside
/// `list.retain`, each `item.done.peek()` attempted an immutable
/// borrow against the still-live mut borrow → `BorrowError` at
/// `signal.rs:227`. Post-fix (Option A defer-user-code): `update`
/// clones the `Vec<Signal<bool>>` out of `graph.borrow()`, runs
/// `retain` on the local copy (each `.peek()` re-enters a clean graph
/// borrow), then writes the survivor list back atomically. Observable:
/// the cleared list contains exactly the items whose flag was `false`.
///
// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=signal-update-callback-peeks-different-signal-clone-read-out-pattern
#[test]
fn pattern_a_update_callback_peeks_other_signal_succeeds_post_fix() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Three "todo items," each with a Signal<bool> done flag.
            let flag_a = Signal::new(true); // "done" — should be cleared.
            let flag_b = Signal::new(false); // not done — keep.
            let flag_c = Signal::new(true); // "done" — should be cleared.

            // The Vec<Signal<bool>> mirror — what `state.todos` looks like
            // when each TodoItem owns a Signal<bool>.
            let list: Signal<Vec<Signal<bool>>> =
                Signal::new_shared_payload(vec![flag_a, flag_b, flag_c]);

            // The Clear Completed pattern, byte-for-byte.
            // Post-fix: each .peek() runs OUTSIDE the outer update borrow.
            list.update(|items| {
                items.retain(|flag| !flag.peek());
            });

            // Exactly one survivor — the !done one (flag_b).
            let survivors = list.peek();
            assert_eq!(survivors.len(), 1, "post-fix: only !done items remain");
            assert!(
                !survivors[0].peek(),
                "post-fix: the survivor's flag is false"
            );
        });
    });
}

// =========================================================================
// Pattern B — `update` callback calls `.get()` on a DIFFERENT signal.
// =========================================================================

/// Pattern B — same shape as Pattern A but the callback uses `.get()`
/// (which takes `borrow_mut` to record the dep edge) instead of
/// `.peek()` (which takes `borrow`).
///
/// Pre-fix: `BorrowMutError` (`"already borrowed"`) at `signal.rs:190`
/// — `get`'s mut borrow conflicted with `update`'s outer mut borrow.
/// Post-fix: the outer `update`'s mut borrow is no longer live during
/// `f(&mut local)`; `.get()` re-enters a clean graph state and records
/// its dep cleanly.
///
/// A user-code shape that hits this: read a sibling signal to decide
/// HOW to mutate the primary signal.
///
// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=signal-update-callback-gets-different-signal-clone-read-out-pattern
#[test]
fn pattern_b_update_callback_gets_other_signal_succeeds_post_fix() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let counter = Signal::new(0_i32);
            let multiplier = Signal::new(3_i32);

            // User reads `multiplier` inside the `counter.update` closure
            // to decide the increment. Post-fix: clean.
            counter.update(|c| {
                *c += multiplier.get();
            });

            assert_eq!(
                counter.peek(),
                3,
                "post-fix: 0 + multiplier.get() = 3 written back"
            );
        });
    });
}

// =========================================================================
// Pattern C — `update` callback calls `Signal::new(...)`.
// =========================================================================

/// Pattern C — `Signal::new` inside an `update` callback.
///
/// `examples/todo/src/lib.rs:1246-1254` carried a pre-fix comment that
/// explicitly documented this hazard as a user-discipline workaround.
/// Post-P3.5.13 the workaround is no longer required — `Signal::new`
/// inside the closure runs outside any outer graph borrow and can
/// freely allocate a fresh cell + insert it into the parent's
/// `Vec<Signal<_>>`. The framework writer comment at lines 1246-1254
/// of `examples/todo/src/lib.rs` becomes a historical curiosity (kept
/// for rustdoc lineage but no longer load-bearing).
///
// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=signal-update-callback-allocates-new-signal-clone-read-out-pattern
#[test]
fn pattern_c_update_callback_allocates_new_signal_succeeds_post_fix() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let list: Signal<Vec<Signal<i32>>> = Signal::new_shared_payload(Vec::new());

            // The natural "push a new signal" shape — allocate the new
            // signal *inside* the update callback. Post-fix: clean.
            list.update(|items| {
                items.push(Signal::new(42));
                items.push(Signal::new(99));
            });

            let snapshot = list.peek();
            assert_eq!(snapshot.len(), 2, "post-fix: two new signals pushed");
            assert_eq!(snapshot[0].peek(), 42);
            assert_eq!(snapshot[1].peek(), 99);
        });
    });
}

// =========================================================================
// Pattern D — `update` callback calls `.set()` on a DIFFERENT signal.
// =========================================================================

/// Pattern D — `update` callback writes to a sibling signal via
/// `.set()`. The user-code shape: derive one signal's new value from
/// the in-flight mutation of another.
///
/// Pre-fix: `BorrowMutError` at `signal.rs:273` (the sibling `.set`'s
/// `borrow_mut` against the outer live `borrow_mut`). Post-fix: the
/// sibling `.set` runs against a clean graph + writes its cell + the
/// outer `update` writes BACK to its own cell on closure return. Both
/// signals carry the post-update values atomically.
///
// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=signal-update-callback-sets-different-signal-clone-read-out-pattern
#[test]
fn pattern_d_update_callback_sets_other_signal_succeeds_post_fix() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let primary = Signal::new(0_i32);
            let mirror = Signal::new(0_i32);

            primary.update(|p| {
                *p += 1;
                // Sibling-signal write inside the update — post-fix:
                // re-enters a clean borrow.
                mirror.set(*p);
            });

            assert_eq!(primary.peek(), 1, "post-fix: primary written back");
            assert_eq!(mirror.peek(), 1, "post-fix: mirror reflects in-flight");
        });
    });
}

// =========================================================================
// Witness: `Signal::set` is NOT re-entrant in this way (control case).
// =========================================================================

/// Control case — `Signal::set` does NOT hold the mut borrow across
/// any user-code invocation. Calling `.set` with a plain value cannot
/// re-enter from inside the set call itself because `set` takes `T`
/// directly (no `FnOnce`). This test exists so the witness file pins
/// the boundary: the bug was specifically about the closure-bearing
/// `update` path, not about `set`.
///
/// Passed pre-fix and continues passing post-fix.
///
// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=signal-set-has-no-user-closure-cannot-re-enter-boundary-pin
#[test]
fn boundary_witness_set_has_no_closure_so_no_reentry() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);
            s.set(7);
            assert_eq!(s.peek(), 7);
        });
    });
}

// =========================================================================
// Pattern E — `effect`/`derived` body reading a signal mid-update.
// =========================================================================

/// Pattern E — `effect` body executes an `update` whose closure peeks
/// another signal.
///
/// Pre-fix: same root cause as Pattern A but reached via the flush →
/// effect → update chain (rather than the user-event → update chain).
/// This fired during the per-frame flush rather than at click-event
/// time. Post-fix: the effect's body runs OUTSIDE the graph borrow
/// (per `run_computation` design); the inner `acc.update` clones the
/// `Vec<i32>` out + runs `v.push(target.peek())` on the local copy +
/// writes back. Clean end-to-end.
///
// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=effect-body-invokes-update-whose-closure-peeks-signal-clone-read-out-pattern
#[test]
fn pattern_e_effect_invoked_update_with_peek_callback_succeeds_post_fix() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let trigger = Signal::new(0_i32);
            let read_target = Signal::new(99_i32);
            let acc: Signal<Vec<i32>> = Signal::new(Vec::new());

            // The effect subscribes to `trigger`. When `trigger.set(...)`
            // fires, the effect's body runs an `acc.update` whose closure
            // peeks `read_target`. Post-fix: clean.
            // B5: Signal<T> is now unconditionally Copy (hand-written impl in
            // signal.rs), so Signal<Vec<i32>> is Copy even though Vec<i32> is
            // not; the .clone() of the handle to enter the effect closure is now
            // a trivial copy retained only for clarity.
            let acc_for_effect = acc.clone();
            let target_for_effect = read_target;
            let trigger_for_effect = trigger.clone();
            let _e = openapp_signals::guarded_effect(move || {
                // touching `trigger` records the dep.
                let _ = trigger_for_effect.get();
                acc_for_effect.update(|v| {
                    // Peek a sibling signal mid-update — post-fix safe.
                    // Intentional re-entrancy witness — the whole point of
                    // this test is that `.peek()` is callable from inside
                    // `update`'s user closure (which itself runs inside the
                    // effect body).
                    // PEEK-IN-SCOPE-OK: P3.5.13 mechanism-witness — pin that .peek() works inside effect → update closure
                    v.push(target_for_effect.peek());
                });
            });

            // Drive the effect by writing the trigger and flushing.
            // The effect runs once on installation (initial sync) and
            // once on each subsequent flush after `trigger.set`.
            trigger.set(1);
            SignalRuntime::flush();

            // The effect ran at least once and pushed 99 each time. Exact
            // run count depends on effect scheduling (one initial + one
            // post-set), but every push is `read_target.peek() == 99`.
            let snapshot = acc.peek();
            assert!(!snapshot.is_empty(), "post-fix: effect ran at least once");
            assert!(
                snapshot.iter().all(|&v| v == 99),
                "post-fix: every push reads read_target.peek() = 99"
            );
        });
    });
}

// =========================================================================
// Pattern F — `derived` body using `.peek()` is OK (control witness).
// =========================================================================

/// Pattern F — `derived` body that uses `.peek()` to read another
/// signal is NOT re-entrant: `run_computation` (graph.rs:435-489)
/// drops the graph borrow before invoking the user closure (line 480).
/// So a derived body that calls `.peek()` lands cleanly outside any
/// live mut borrow.
///
/// Passed pre-fix and continues passing post-fix.
///
// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=derived-body-runs-outside-graph-borrow-so-peek-is-safe-boundary-pin
#[test]
fn boundary_witness_derived_body_peeks_safely() {
    on_main(|| {
        // Use an Rc<RefCell<i32>> as a side channel to confirm the
        // closure actually ran (vs. silently swallowing the panic).
        let observed: Rc<RefCell<i32>> = Rc::new(RefCell::new(0));
        let observed_clone = Rc::clone(&observed);
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(5_i32);
            let b = Signal::new(7_i32);
            // The derived body peeks `b` while subscribing to `a`. Per
            // `run_computation`'s design the user closure runs OUTSIDE the
            // graph borrow, so the peek is safe.
            let d = derived(move || {
                // Boundary witness — pin that a `derived` body can peek a
                // sibling signal without subscribing to it (per
                // `run_computation` design at graph.rs:480, the user
                // closure runs OUTSIDE the graph borrow so `.peek()` is
                // safe; this test pins that boundary).
                // PEEK-IN-SCOPE-OK: derived-body-peek-boundary-witness for re-entrancy diagnostic
                let v = a.get() + b.peek();
                *observed_clone.borrow_mut() = v;
                v
            });
            SignalRuntime::flush();
            assert_eq!(d.peek(), 12);
            assert_eq!(*observed.borrow(), 12);
        });
    });
}

// =========================================================================
// Regression catch — `examples/todo/src/lib.rs:555` byte-for-byte.
// =========================================================================

/// Regression — the user's exact production trigger.
///
/// `examples/todo/src/lib.rs:555` Clear Completed handler:
///
/// ```ignore
/// .on_click(move |_| todos_clone.update(
///     |list| list.retain(|it| !it.done.peek())))
/// ```
///
/// Pre-P3.5.13 this panicked on the FIRST item processed by `retain`.
/// Post-fix this test pins the byte-identical pattern + asserts the
/// retain semantics (2 of 3 items survive — the !done ones). If a
/// future maker revert breaks the clone-read-out pattern, this test
/// flips RED with the original `BorrowError`.
///
// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=production-clear-completed-byte-identical-regression
#[test]
fn regression_clear_completed_pattern_does_not_panic() {
    on_main(|| {
        // Minimal mirror of `examples/todo::TodoItem`'s shape — what
        // matters is the `done: Signal<bool>` field.
        #[derive(Clone)]
        struct Item {
            title: String,
            done: Signal<bool>,
        }

        let scope = SignalScope::new();
        scope.run(|| {
            // 3 items — 1 done, 2 not done — matching the dispatch spec.
            let item_a = Item {
                title: "buy milk".to_string(),
                done: Signal::new(false),
            };
            let item_b = Item {
                title: "write tests".to_string(),
                done: Signal::new(true), // done — should be cleared
            };
            let item_c = Item {
                title: "ship phase 3.5".to_string(),
                done: Signal::new(false),
            };

            let todos: Signal<Vec<Item>> = Signal::new_shared_payload(vec![item_a, item_b, item_c]);

            // The exact `examples/todo/src/lib.rs:555` shape — including
            // the `let todos_clone = todos.clone();` move-into-closure
            // pattern. B5: Signal<T> is now unconditionally Copy, so this
            // `.clone()` is a trivial copy retained only to mirror the example's
            // shape (Vec<Item>: !Copy no longer blocks copying the handle).
            let todos_clone = todos.clone();
            let cleared_count_before = todos_clone.peek().len();
            assert_eq!(cleared_count_before, 3, "pre-clear: 3 items");

            todos_clone.update(|list: &mut Vec<Item>| list.retain(|it| !it.done.peek()));

            let after = todos.peek();
            assert_eq!(
                after.len(),
                2,
                "post-clear: 2 items remain (the !done ones)"
            );
            assert_eq!(after[0].title, "buy milk");
            assert_eq!(after[1].title, "ship phase 3.5");
            // And both surviving items have done=false:
            assert!(!after[0].done.peek());
            assert!(!after[1].done.peek());
        });
    });
}
