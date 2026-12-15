//! Cross-thread channel-poll integration test (PLAN §8.2 #6).
//!
//! ARCH §13.4 commits to a single canonical pattern for cross-thread
//! state under the `!Send` signal model: a background thread sends
//! through `std::sync::mpsc::Sender`, and a main-thread effect drains
//! the receiver each flush. This file reproduces that pattern end to
//! end and asserts the signal converges within a bounded number of
//! flushes.
//!
//! Per Phase-1 INDEX §"Open Phase-1 ambiguities" item 5 + Q40 staff
//! adjudication: this test uses `std::sync::mpsc` directly. There is
//! no `openapp::channel::unbounded` re-export in P1.1; that ships in
//! Phase 5 (`openapp-async`).
//!
//! ### Why a tick signal?
//!
//! Our effect model re-runs effects only when their tracked dependencies
//! change. ARCH §13.4's "the effect polls the channel each frame" wording
//! is shorthand for "something kicks the effect on every frame so the
//! poll fires." In Phase 1 the widget runtime (P1.12) will own this kick
//! — it writes a per-frame tick signal that polling effects subscribe
//! to. Phase 1's stand-alone integration test reproduces that contract
//! by writing `tick` from the test harness between flush calls.
//!
//! Without this kick the effect would run exactly once at registration
//! (drain whatever was in the channel at that instant — usually nothing,
//! since the worker hasn't started sending yet) and never re-run.

use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use openapp_signals::*;

#[test]
fn cross_thread_channel_poll_round_trip() {
    let scope = SignalScope::new();
    scope.run(|| {
        let (tx, rx) = mpsc::channel::<i32>();
        let signal = Signal::new(0_i32);
        let tick = Signal::new(0_u64);

        let payloads = [1, 2, 3, 4, 5];
        let expected_sum: i32 = payloads.iter().sum();
        let payloads_arc: Arc<[i32]> = Arc::from(payloads);

        // Worker thread sends N payloads then exits.
        let worker = {
            let payloads_arc = Arc::clone(&payloads_arc);
            std::thread::spawn(move || {
                for v in payloads_arc.iter().copied() {
                    tx.send(v).expect("receiver still alive");
                    std::thread::sleep(Duration::from_millis(2));
                }
            })
        };

        // Main-thread effect: subscribes to `tick`, then drains the
        // channel into `signal`. The harness loop below writes `tick`
        // between flushes to re-arm the effect — this stands in for
        // P1.12's frame-tick signal.
        let _eff = guarded_effect({
            let signal = signal.clone();
            let tick = tick.clone();
            move || {
                // Subscribe to the tick so the effect re-runs every flush
                // where `tick` was bumped.
                let _ = tick.get();
                while let Ok(v) = rx.try_recv() {
                    signal.update(|s| *s += v);
                }
            }
        });

        // Pump flushes until convergence or the wall-clock budget.
        for i in 0_u64..200 {
            tick.set(i + 1);
            SignalRuntime::flush();
            if signal.peek() == expected_sum {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }

        worker.join().expect("worker thread panicked");

        // One final tick + flush to drain any straggling messages
        // that arrived after the last poll iteration.
        tick.set(u64::MAX);
        SignalRuntime::flush();

        assert_eq!(
            signal.peek(),
            expected_sum,
            "channel-poll did not converge — observed {} expected {}",
            signal.peek(),
            expected_sum
        );
    });
}
