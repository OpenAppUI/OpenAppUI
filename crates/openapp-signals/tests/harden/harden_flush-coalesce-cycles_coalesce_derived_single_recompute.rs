//! HARDEN — Flush, coalescing & dependency cycles — Witness W2.
//!
//! **GAP-A (H2): derived coalescing + memo gate unpinned.** N pre-flush
//! writes to a SOURCE signal must drive ONE downstream-effect run (the
//! dependent derived recomputes, its effect fires once), AND an effect
//! subscribed to a DIFFERENT derived whose value the writes do not change
//! must NOT fire (the `write_derived_memoized` change-gate).
//!
//! **Property pinned.**
//! - Source `s` written N (=30) times pre-flush.
//! - `live = derived(|| s.get())` — its value tracks `s`, so after the
//!   writes it CHANGES → its subscriber effect fires exactly once.
//! - `parity = derived(|| s.get() % 1 )` — always `0` regardless of `s`,
//!   so the memo gate suppresses re-notification → its subscriber effect
//!   fires ZERO times across the flush.
//!
//! **Mechanism (file:line, verified).**
//! - `write_derived_memoized` (`signal.rs:455-483`) writes + enqueues
//!   ONLY when `*old != new_value` (line 470-476); equal values return
//!   `false` and skip `enqueue_write`.
//! - `Graph::enqueue_write` idempotent dirty-queue (`graph.rs:214-217`).
//!
//! **Band-aid-immunity (AP#15).** Two `Rc<Cell<u64>>` spies the two
//! effects bump — real run-counts, not return values / `has_pending`.
//!
//! **Harness.** Singleton-worker mirror (`runtime.rs:869-916`); run with
//! `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// W2 — N pre-flush source writes drive the change-tracking derived's
/// effect exactly once; the memo-stable derived's effect zero times.
#[test]
fn coalesce_derived_single_recompute_and_memo_gate() {
    on_main(|| {
        let scope = SignalScope::new();

        let live_runs: Rc<Cell<u64>> = Rc::new(Cell::new(0));
        let parity_runs: Rc<Cell<u64>> = Rc::new(Cell::new(0));
        let live_out = Rc::clone(&live_runs);
        let parity_out = Rc::clone(&parity_runs);

        scope.run(|| {
            let s = Signal::new(0_i32);

            // `live` tracks `s` directly — its value changes with `s`.
            let live = derived({
                let s = s.clone();
                move || s.get()
            });
            // `parity` is memo-stable: `s % 1` is always 0, no matter
            // what `s` is. The memo gate must suppress re-notification.
            // `% 1` is the intended memo-stable construction (reads `s` to
            // register the dep, always yields 0) — not a bug.
            #[allow(clippy::modulo_one)]
            let parity = derived({
                let s = s.clone();
                move || s.get() % 1
            });

            let live_spy = Rc::clone(&live_runs);
            let _eff_live = guarded_effect(move || {
                let _ = live.get();
                live_spy.set(live_spy.get() + 1);
            });

            let parity_spy = Rc::clone(&parity_runs);
            let _eff_parity = guarded_effect(move || {
                let _ = parity.get();
                parity_spy.set(parity_spy.get() + 1);
            });

            // Registration runs already bumped each spy once. Reset so we
            // count ONLY flush-driven re-runs.
            live_runs.set(0);
            parity_runs.set(0);

            // N writes to the source, NO intervening flush.
            for i in 1..=30_i32 {
                s.set(i);
            }
            SignalRuntime::flush();
        });

        assert_eq!(
            live_out.get(),
            1,
            "W2 coalesced derived recompute (LOAD-BEARING): 30 pre-flush \
             source writes MUST drive the value-changing derived's \
             subscriber effect EXACTLY ONCE. A regression that re-ran the \
             effect per write, or that lost the idempotent dirty-queue \
             gate (graph.rs:214), would inflate this past 1."
        );
        assert_eq!(
            parity_out.get(),
            0,
            "W2 memo gate (LOAD-BEARING): a derived whose recomputed value \
             never changes MUST NOT re-notify its subscribers. A \
             regression that dropped the `*old == new_value` change-gate \
             in write_derived_memoized (signal.rs:470) — always \
             enqueueing — would fire this effect."
        );
    });
}
