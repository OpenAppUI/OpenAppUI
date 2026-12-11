//! HARDENING WITNESS — `MaybeSignal::map`: a projection that keeps BOTH
//! reads honest.
//!
//! # Why this arm exists
//!
//! Before `map`, projecting a `MaybeSignal<A>` to a `MaybeSignal<B>` had two
//! answers and both lost something:
//!
//! * `MaybeSignal::computed(move || f(src.get()))` — the `Computed` arm. `get`
//!   subscribes the ORIGINAL cell (good), but `peek` runs the same closure, so
//!   a non-subscribing read is impossible (that arm's own rustdoc says so). Any
//!   consumer that peeks — a layout pass reading a paint-only property, an
//!   accessibility walk — silently subscribes.
//! * `MaybeSignal::signal(derived(move || f(src.get())))` — a memo node. `peek`
//!   is a true peek (good), but the subscriber edge now lands on the
//!   PROJECTION's output cell, which is written at flush: a write to the source
//!   notifies one flush later, and a consumer that keys on "the edge is on the
//!   value I was handed" loses it entirely.
//!
//! Colour is the case that forced the issue: a style's ink is read on the
//! PAINT path (must subscribe, so a write repaints) and on the LAYOUT path
//! (must peek, because ink cannot change a measurement — a colour write that
//! re-measures is a bug). One value, both reads, no compromise available.
//!
//! `map` is the third answer: the `Mapped` arm holds two closures over the
//! SAME source — one that subscribes, one that does not — so `get` and `peek`
//! each behave exactly as they would on the source itself.
//!
//! # Band-aid immunity (AP#15)
//!
//! Every arm carries a CONTROL. The peek witness asserts a second, ordinary
//! signal still re-fires the same effect, so "zero fires" cannot pass by the
//! effect being dead. The get witness asserts the notify lands in the SAME
//! flush as the write, so a memo-node regression (correct value, one flush
//! late) is RED rather than green.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, MaybeSignal, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// `get()` through a mapped value subscribes the ORIGINAL signal, and the
/// notify lands in the SAME flush as the write — no projection node in
/// between.
#[test]
fn get_through_a_mapped_value_subscribes_the_original_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(2_i32);
            let mapped: MaybeSignal<String> =
                MaybeSignal::signal(source.read_only()).map(|n| format!("n={n}"));

            let seen: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let last: Rc<std::cell::RefCell<String>> =
                Rc::new(std::cell::RefCell::new(String::new()));
            let seen_eff = Rc::clone(&seen);
            let last_eff = Rc::clone(&last);
            let m = mapped.clone();
            let _eff = guarded_effect(move || {
                *last_eff.borrow_mut() = m.get();
                seen_eff.set(seen_eff.get() + 1);
            });

            SignalRuntime::flush();
            assert_eq!(*last.borrow(), "n=2", "the projection applies the closure");
            seen.set(0);

            source.set(7);
            SignalRuntime::flush();
            assert_eq!(
                seen.get(),
                1,
                "a write to the SOURCE must re-fire an effect that read the \
                 mapped value — observed {} fire(s). A projection that routes \
                 the edge through its own memo cell loses this.",
                seen.get()
            );
            assert_eq!(*last.borrow(), "n=7", "and the effect sees the new value");
        });
    });
}

/// `peek()` through a mapped value registers NO edge — the property the
/// `Computed` arm cannot offer.
#[test]
fn peek_through_a_mapped_value_registers_no_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(2_i32);
            let control = Signal::new(0_i32);
            let mapped: MaybeSignal<String> =
                MaybeSignal::signal(source.read_only()).map(|n| format!("n={n}"));

            let seen: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let seen_eff = Rc::clone(&seen);
            let m = mapped.clone();
            let c = control.clone();
            let _eff = guarded_effect(move || {
                // PEEK the projection, GET the control.
                // PEEK-IN-SCOPE-OK: the peek inside this effect IS the property under test — a mapped projection's `peek()` must NOT subscribe the running scope, and the `get()` on the control beside it proves the effect is tracking at all.
                let _ = m.peek();
                let _ = c.get();
                seen_eff.set(seen_eff.get() + 1);
            });

            SignalRuntime::flush();
            seen.set(0);

            // ── CONTROL: the effect is alive and this harness can see fires.
            control.set(1);
            SignalRuntime::flush();
            assert_eq!(
                seen.get(),
                1,
                "control: writing an ordinary tracked signal must re-fire the \
                 effect once — without this, the zero below proves nothing"
            );
            seen.set(0);

            // ── The witness: a peeked projection is NOT a dependency.
            source.set(7);
            SignalRuntime::flush();
            assert_eq!(
                seen.get(),
                0,
                "peeking a mapped value must register NO edge on its source, \
                 but a write to the source re-fired the effect {} time(s) — \
                 the projection is running a subscribing read behind `peek`",
                seen.get()
            );

            // And the peek still reports the CURRENT value: not subscribing is
            // not the same as being frozen.
            assert_eq!(mapped.peek(), "n=7");
        });
    });
}

/// `map` is TOTAL over the arms, and the arm it produces is the one that
/// preserves as much as the input allowed.
#[test]
fn map_is_total_over_the_arms_and_composes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Static maps EAGERLY — no closure, no node, still peekable.
            let s: MaybeSignal<i32> = MaybeSignal::value(3);
            let ms = s.map(|n| n * 2);
            assert!(matches!(ms.as_static(), Some(6)), "Static maps eagerly");

            // Signal becomes Mapped.
            let source = Signal::new(3_i32);
            let sig: MaybeSignal<i32> = MaybeSignal::signal(source.read_only());
            let msig = sig.map(|n| n * 2);
            assert_eq!(msig.get(), 6);
            assert_eq!(msig.peek(), 6);

            // Mapped composes into Mapped, and the composed value is STILL
            // peek-true: the second projection must not undo the first.
            let composed = msig.map(|n| n + 1);
            assert_eq!(composed.peek(), 7);

            let seen: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let seen_eff = Rc::clone(&seen);
            let c = composed.clone();
            let _eff = guarded_effect(move || {
                // PEEK-IN-SCOPE-OK: the peek inside this effect IS the property under test — a `map` over a `map` must stay non-subscribing, so this effect must NOT re-run when the source changes.
                let _ = c.peek();
                seen_eff.set(seen_eff.get() + 1);
            });
            SignalRuntime::flush();
            seen.set(0);
            source.set(10);
            SignalRuntime::flush();
            assert_eq!(
                seen.get(),
                0,
                "a COMPOSED projection must still peek without subscribing"
            );
            assert_eq!(composed.peek(), 21, "and still tracks the source's value");

            // A Computed input stays Computed — it never had a true peek to
            // preserve, and wrapping it cannot invent one.
            let src2 = Signal::new(1_i32);
            let computed: MaybeSignal<i32> = MaybeSignal::computed(move || src2.get() * 100);
            let mc = computed.map(|n| n + 1);
            assert!(
                mc.is_computed(),
                "mapping a Computed yields a Computed — the documented \
                 inheritance, not a silent upgrade"
            );
            assert_eq!(mc.peek(), 101);
        });
    });
}

/// A mapped value holds its source the way the `Signal` arm does: when the
/// owning scope is gone, a read fails the SAME legible way, rather than
/// serving a stale value from inside the closure.
#[test]
fn a_mapped_value_does_not_outlive_its_source_silently() {
    on_main(|| {
        let outer = SignalScope::new();
        let (bare, mapped) = outer.run(|| {
            let inner = SignalScope::new();
            let (bare, mapped) = inner.run(|| {
                let source = Signal::new(5_i32);
                let bare: MaybeSignal<i32> = MaybeSignal::signal(source.read_only());
                let mapped = bare.clone().map(|n| n * 2);
                (bare, mapped)
            });
            drop(inner);
            (bare, mapped)
        });

        let bare_read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| bare.peek()));
        let mapped_read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mapped.peek()));
        assert_eq!(
            bare_read.is_err(),
            mapped_read.is_err(),
            "a mapped value must behave EXACTLY as the `Signal` arm it wraps \
             when the owning scope is gone (bare read err={}, mapped read \
             err={}) — a projection that swallows the dropped-scope \
             diagnostic would hide the bug the diagnostic exists to name",
            bare_read.is_err(),
            mapped_read.is_err()
        );
        if let (Ok(b), Ok(m)) = (&bare_read, &mapped_read) {
            assert_eq!(
                *m,
                *b * 2,
                "and if reads survive, the value is the mapped one"
            );
        }
    });
}
