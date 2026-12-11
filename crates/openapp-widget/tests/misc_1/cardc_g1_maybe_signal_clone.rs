//! Card C · G1 — witness: `MaybeSignal<T>` is `Clone`, and the clone is a
//! CHEAP, SHARED handle (not a snapshot) for the reactive arms.
//!
//! ─────────────────────────────────────────────────────────────────────────
//! INTENTIONAL RED at pre-fix HEAD: `MaybeSignal<T>` had NO `Clone` impl (the
//! `Signal` variant carries a `ReadSignal<T>`, the `Computed` variant an
//! `Rc<dyn Fn>` — every variant is cheaply cloneable, yet the enum itself was
//! not `Clone`, so a builder that wants to keep a `MaybeSignal` AND hand a copy
//! to a child could not). This file:
//!   1. `assert_clone::<MaybeSignal<i32>>()` — a `where T: Clone` bound that
//!      FAILS TO COMPILE until the hand `Clone` impl lands (compile-is-the-
//!      assertion, AP#15). At HEAD the whole test binary won't build → RED.
//!   2. Runtime, band-aid-immune: cloning each variant reads the SAME value as
//!      the original, and — the load-bearing part — for the `Signal` (and
//!      `Computed`) arms a WRITE to the underlying signal AFTER the clone is
//!      observed by BOTH the clone and the original. That proves the clone
//!      shares the reactive cell (V2 `ReadSignal::clone` bumps the token `Rc`),
//!      not a frozen copy of the value.
//!
//! AP#18 revert-replay: delete the `impl<T: Clone + 'static> Clone for
//! MaybeSignal<T>` block in `crates/openapp-widget/src/maybe_signal.rs` and the
//! `assert_clone::<..>()` calls stop compiling (`MaybeSignal<T>: Clone`
//! unsatisfied) → this binary re-REDs.
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_signals::Signal;
use openapp_widget::MaybeSignal;

// ─── singleton main-thread worker (signals runtime is single-threaded) ─────
//
// `openapp-signals` pins a process-global main-thread sentinel on the first
// signal-touching thread; `cargo test`'s parallel workers would trip the
// debug-assert. Route every signal-touching body through one worker. Mirrors
// the house `on_main` idiom used by the sibling `maybe_signal*.rs` tests.

use openapp_test_worker::on_main;

/// Compile-is-the-assertion (AP#15): this instantiates only if
/// `MaybeSignal<T>: Clone`. RED at pre-fix HEAD (no `Clone` impl).
fn assert_clone<T: Clone>() {}

/// A `Clone`-but-NOT-`PartialEq` type — exercises the `Computed` arm the same
/// way `Paint` uses it (the arm `derived` cannot serve).
#[derive(Clone)]
struct NoEq(i32);

/// The `Static` arm: cloning copies the held value; both read equal.
#[test]
fn static_arm_clone_reads_equal() {
    // Compile-time proof the type is `Clone`.
    assert_clone::<MaybeSignal<i32>>();
    assert_clone::<MaybeSignal<String>>();

    let original: MaybeSignal<String> = MaybeSignal::value("hi".to_string());
    let cloned = original.clone();
    assert_eq!(original.get(), "hi".to_string());
    assert_eq!(cloned.get(), "hi".to_string());
}

/// The `Signal` arm: the clone SHARES the reactive cell. A write to the
/// underlying signal made AFTER the clone is observed by BOTH the clone and the
/// original — proving a shared handle, not a snapshot.
#[test]
fn signal_arm_clone_is_shared_handle_not_snapshot() {
    on_main(|| {
        let s: Signal<i32> = Signal::new(11);

        // Build a `MaybeSignal::signal` and clone it BEFORE any write.
        let original: MaybeSignal<i32> = MaybeSignal::signal(s.read_only());
        let cloned = original.clone();

        assert_eq!(original.get(), 11, "original reads the initial value");
        assert_eq!(cloned.get(), 11, "clone reads the initial value");

        // Mutate the underlying signal AFTER cloning.
        s.set(42);

        // The load-bearing assertion: BOTH views see the new value. A snapshot
        // clone (frozen `i32`) would leave `cloned.get() == 11` here.
        assert_eq!(original.get(), 42, "original observes the post-clone write");
        assert_eq!(
            cloned.get(),
            42,
            "clone observes the post-clone write — shared cell, not a snapshot"
        );
    });
}

/// The `Computed` arm: cloning shares the one `Rc<dyn Fn>` closure allocation,
/// so the clone stays reactive to the signal the closure captured.
#[test]
fn computed_arm_clone_shares_closure_and_stays_reactive() {
    on_main(|| {
        let n: Signal<i32> = Signal::new(1);
        let original: MaybeSignal<i32> = MaybeSignal::computed({
            let n = n.clone();
            move || n.get() * 10
        });
        let cloned = original.clone();

        assert_eq!(original.get(), 10);
        assert_eq!(cloned.get(), 10);

        // Mutate the captured signal AFTER cloning — both re-run the shared
        // closure and see the new derived value.
        n.set(4);
        assert_eq!(original.get(), 40);
        assert_eq!(cloned.get(), 40, "cloned computed arm stays reactive");

        // A non-`PartialEq` payload also flows through the cloned computed arm
        // (the `Paint`-shaped case `derived` cannot serve).
        let ne: MaybeSignal<NoEq> = MaybeSignal::computed({
            let n = n.clone();
            move || NoEq(n.get())
        });
        let ne_clone = ne.clone();
        assert_eq!(ne.get().0, 4);
        assert_eq!(ne_clone.get().0, 4);
    });
}

/// Guard that the computed clone shares (not deep-copies) the closure: the
/// closure is ONE allocation that holds one reference to `f`, and a clone of
/// the `MaybeSignal` shares that allocation, so it adds no reference to `f`.
#[test]
fn computed_clone_shares_rc_allocation() {
    let f: Rc<dyn Fn() -> i32> = Rc::new(|| 7);
    let before = Rc::strong_count(&f);
    let original: MaybeSignal<i32> = MaybeSignal::computed({
        let f = Rc::clone(&f);
        move || f()
    });
    assert!(original.is_computed());
    let cloned = original.clone();
    // `f` + the one closure allocation (shared by original and cloned).
    assert_eq!(
        Rc::strong_count(&f),
        before + 1,
        "clone shares the closure Rc, it does not allocate a new one"
    );
    assert_eq!(original.get(), 7);
    assert_eq!(cloned.get(), 7);
}
