//! HARDENING WITNESS — Reactivity core / G6: a panicking `Signal::update`
//! closure leaves the cell at its pre-update value (write-back skipped on
//! unwind), and the runtime stays coherent afterward.
//!
//! # Property
//!
//! `Signal::update` (`src/signal.rs:861-955`) clones the current value
//! OUT of the graph borrow (step 1, `:900-922`), runs the user closure
//! on the LOCAL copy OUTSIDE any borrow (step 2, `:924`), then
//! re-acquires `borrow_mut` and writes the local back + enqueues dirty
//! (step 3, `:936-950`). If the closure panics, step 3 never runs, so
//! the cell retains its pre-update value — this test's closure commits no
//! write of its own, which is exactly when that holds. (Documented
//! contract: `src/signal.rs:798-830`, "Panic safety — the write-back is
//! the transaction"; the self-writing case is pinned by
//! `adv_break_v2.rs::r7_*`.)
//!
//! # Band-aid immunity (AP#15)
//!
//! Observable is the REAL `peek()` graph value after a `catch_unwind`-ed
//! panicking update, plus the panic itself caught via `catch_unwind`
//! (an `Err`). We assert: (a) the update closure DID mutate its local
//! (so the panic is genuinely mid-mutation, not before), (b) `peek()`
//! still returns the original `7`, and (c) a subsequent normal `update`
//! and `flush` work, proving the runtime borrow state was not corrupted
//! by the unwind.
//!
//! # Classification: GREEN-expected.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn update_closure_panic_preserves_pre_update_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(7_i32);

            // A spy that proves the closure DID run far enough to mutate
            // its local copy before panicking — so the test exercises the
            // genuine "mid-mutation panic" path, not a panic-before-touch.
            let mutated = Rc::new(Cell::new(false));
            let mutated_in = Rc::clone(&mutated);

            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                s.update(|v| {
                    *v = 99; // mutate the LOCAL copy …
                    mutated_in.set(true);
                    panic!("boom"); // … then unwind before write-back
                });
            }));

            assert!(
                result.is_err(),
                "the panicking update closure must propagate the panic out \
                 of update() (caught here via catch_unwind)"
            );
            assert!(
                mutated.get(),
                "spy: the closure must have mutated its local copy to 99 \
                 before panicking — proves this is a genuine mid-update \
                 unwind, not a panic-before-touch"
            );

            // (b) The cell preserves the pre-update value: write-back
            //     (signal.rs:936-950) never ran because the unwind
            //     happened at signal.rs:924.
            assert_eq!(
                s.peek(),
                7,
                "G6: update closure panicked before write-back, so the cell \
                 must still hold the pre-update value 7 (signal.rs:798-830 \
                 panic-safety contract), observed {}",
                s.peek()
            );

            // (c) The runtime is still coherent: a normal update + flush
            //     works (the unwind did not leave a stuck graph borrow).
            s.update(|v| *v += 1);
            SignalRuntime::flush();
            assert_eq!(
                s.peek(),
                8,
                "post-panic: a normal update(+1) on the preserved value 7 \
                 must yield 8 and flush cleanly — proves the unwind left no \
                 corrupted RefCell borrow, observed {}",
                s.peek()
            );
        });
    });
}
