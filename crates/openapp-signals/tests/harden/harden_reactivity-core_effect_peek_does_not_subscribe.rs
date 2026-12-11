//! HARDENING WITNESS — Reactivity core / G5: `Signal::peek` does NOT
//! subscribe the active computation even when called from inside an
//! EFFECT body (the derived variant is covered by
//! `seam_p3_2_derived_resubscribes_on_inner_signal.rs`; this pins the
//! bare-effect path).
//!
//! # Property
//!
//! `Signal::peek` (`src/signal.rs:220-239`) reads the value WITHOUT
//! calling `Graph::record_read`, so no dependency edge is recorded. An
//! effect whose body reads a signal ONLY via `.peek()` therefore records
//! no edge to it, and a subsequent `.set(...)` on that signal must NOT
//! re-fire the effect.
//!
//! # Band-aid immunity (AP#15)
//!
//! Observable is an `Rc<Cell<u64>>` counter the effect bumps. We assert
//! ZERO re-fires after writing the peeked-only signal, and a CONTROL
//! signal the same effect reads via `.get()` DOES re-fire it — the
//! contrast proves the effect is alive and that `peek` (not effect
//! death) is what suppressed the fire.
//!
//! # Classification: GREEN-expected.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn effect_peek_only_read_does_not_subscribe() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let peeked = Signal::new(0_i32); // read only via .peek()
            let tracked = Signal::new(0_i32); // read via .get() — control

            let fires = Rc::new(Cell::new(0_u64));
            let fires_eff = Rc::clone(&fires);
            let _eff = guarded_effect({
                let peeked = peeked.clone();
                let tracked = tracked.clone();
                move || {
                    // peek does NOT subscribe; get DOES.
                    // PEEK-IN-SCOPE-OK: spec asserts peek() creates no subscription edge (the whole point of this test)
                    let _ = peeked.peek();
                    let _ = tracked.get();
                    fires_eff.set(fires_eff.get() + 1);
                }
            });

            SignalRuntime::flush();
            fires.set(0);

            // ── Writing the peeked-only signal must NOT re-fire. ──
            peeked.set(123);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                0,
                "G5: the effect read `peeked` only via .peek() \
                 (signal.rs:220 — no record_read), so no dep edge exists; \
                 peeked.set(123) must NOT re-fire the effect, observed {}",
                fires.get()
            );

            // ── CONTROL: writing the .get()-tracked signal MUST re-fire,
            //    proving the effect is live and peek (not death) suppressed
            //    the fire above. ──
            tracked.set(456);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "control: the effect reads `tracked` via .get() (a real \
                 dep), so tracked.set(456) must re-fire it exactly once, \
                 observed {}",
                fires.get()
            );
        });
    });
}
