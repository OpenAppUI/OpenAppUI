//! Witness: `MaybeSignal::computed` — the computed arm that gives reactive
//! values a home WITHOUT requiring `PartialEq`.
//!
//! Motivation: `openapp_signals::derived` is bounded `T: Clone + PartialEq`
//! (it memoizes by comparing old == new), so it cannot produce a reactive
//! `Paint` (which is deliberately non-`PartialEq`). `MaybeSignal::computed`
//! runs its closure on every read — no dedup, no `PartialEq` bound — so a
//! `container().background(MaybeSignal::computed(move || Paint::Solid(...)))`
//! reacts to a signal. This witness pins (a) the reactive semantics and
//! (b) that a `Clone`-but-NOT-`PartialEq` type is accepted.

#![forbid(unsafe_code)]

use openapp_signals::Signal;
use openapp_widget::MaybeSignal;

// Route signal ops through one worker thread (openapp-signals enforces a
// process-global main-thread sentinel). Mirrors the house `on_main` idiom.

use openapp_test_worker::on_main;

/// A `Clone`-but-NOT-`PartialEq` type — the thing `derived` cannot handle but
/// `MaybeSignal::computed` can (the stand-in for `Paint`).
#[derive(Clone)]
struct NoEq(i32);

#[test]
fn computed_maybe_signal_reflects_and_reacts() {
    on_main(|| {
        let n = Signal::new(1_i32);
        let ms: MaybeSignal<i32> = MaybeSignal::computed({
            let n = n.clone();
            move || n.get() * 10
        });
        assert_eq!(ms.get(), 10, "initial computed value");
        n.set(4);
        assert_eq!(ms.get(), 40, "computed value tracks the signal via get()");
        assert_eq!(ms.peek(), 40, "peek() also reflects the current value");
    });
}

#[test]
fn computed_accepts_a_non_partialeq_type() {
    on_main(|| {
        let n = Signal::new(7_i32);
        // Would NOT compile with `openapp_signals::derived` (needs PartialEq).
        let ms: MaybeSignal<NoEq> = MaybeSignal::computed({
            let n = n.clone();
            move || NoEq(n.get())
        });
        assert_eq!(ms.get().0, 7);
        n.set(99);
        assert_eq!(ms.get().0, 99, "non-PartialEq computed value still tracks");
    });
}
