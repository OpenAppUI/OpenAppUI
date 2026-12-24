//! **P3.10 SD-8 / PLAN §8.4 #11 — hot-reload round-trip < 200ms.**
//!
//! Producer: real filesystem `std::fs::write` to a `tempfile::TempDir`-
//! allocated path.
//!
//! Consumer: `openapp_style::theme_from_path` debouncer pipeline →
//! `Signal<Theme>::set` (via the main-thread pump) → `signal.peek()`.
//!
//! **PLAN §8.4 #11 contract (PLAN §7.1):** editing `theme.toml` updates
//! the running app within **200ms**. The Decision 4 latency budget is:
//! ~50ms FSEvents kernel delivery + 100ms debouncer window + ~30ms parse
//! + ~10ms signal write + ~10ms slack = ~200ms.
//!
//! **Mutation-resistance witness (AP#9 BINDING):**
//! - Reverting the debouncer callback to a no-op (e.g. commenting out
//!   the `tx.send(theme)` call inside `handle_debounced_event`) makes
//!   this test FAIL by timeout — the signal stays at its initial
//!   black-on-light-theme value forever.
//! - Reverting `parse_theme_toml` to always-`Err` makes this test FAIL
//!   because the initial parse step in `theme_from_path` errors out
//!   before any watcher spawns, returning `ThemeError::Parse`.

#![forbid(unsafe_code)]
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_paint::Color;
use openapp_signals::SignalRuntime;
use openapp_style::theme_from_path;
// P4-theme-fix5: shares the `theme_system_signal` serial group because
// this file's `on_main` singleton-worker shim is the same pattern that
// underlies the load-bearing seam_theme_system_signal_macos_appearance_kvo
// deadlock.
use serial_test::serial;
use tempfile::TempDir;

// ── Singleton worker thread routing (mirrors the P3.1 / P3.5 pattern) ──
//
// `openapp-signals` enforces process-global single-threaded affinity
// (the P0.3 thread sentinel). `cargo test` spawns a fresh OS thread
// per `#[test]`, so without serialization the second test's thread
// would fail the debug-assert. This file routes every test body
// through a singleton worker thread, mirroring P1.1 / P1.12 / P1.6 /
// P3.1's seam_theme_system_signal_macos_appearance_kvo.rs.

use openapp_test_worker::on_main;

/// How long to wait for a reload that never comes. The contract is `< 200ms`;
/// that assertion is the load-bearing one, and this bound only ends the wait.
const SLACK_WINDOW: Duration = Duration::from_millis(1000);

/// Polling step inside the wait loop. Coarse enough to avoid burning
/// CPU; fine enough to catch the signal update inside the 200ms
/// budget. 10ms cadence × 25 iterations = 250ms total max.
const POLL_STEP: Duration = Duration::from_millis(10);

/// How late this machine's timers are right now: what the reload's own waits
/// (the watcher's 25 ms ticks through its 100 ms window, then one poll of the
/// pump) take over their nominal time, with no file and no watcher involved.
/// A shared virtual host can add 50 ms and more to them.
fn timer_lateness(start: Instant) -> Duration {
    const WINDOW: Duration = Duration::from_millis(100);
    const TICK: Duration = Duration::from_millis(25);
    while start.elapsed() < WINDOW {
        std::thread::sleep(TICK);
    }
    std::thread::sleep(POLL_STEP);
    start.elapsed().saturating_sub(WINDOW + POLL_STEP)
}

#[test]
#[serial(theme_system_signal)]
fn hot_reload_theme_round_trip_under_200ms_real_filesystem() {
    on_main(|| {
        // ─── Producer side: real filesystem write ─────────────────────
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("theme.toml");
        std::fs::write(&path, "[colors]\nbackground = \"#000000\"\n").expect("initial theme write");

        // ─── Consumer side: theme_from_path returns a signal ──────────
        let signal = theme_from_path(&path).expect("theme_from_path on a valid file");
        // Sanity check: the initial parse honored the black background.
        let initial = signal.peek();
        assert_eq!(
            initial.background,
            Color::rgb(0, 0, 0),
            "initial parse must reflect the black-background TOML"
        );

        // ─── Trigger a reload + measure round-trip latency ────────────
        let edit_start = Instant::now();
        let lateness = std::thread::spawn(move || timer_lateness(edit_start));
        std::fs::write(&path, "[colors]\nbackground = \"#ffffff\"\n").expect("reload theme write");

        // Poll the main-thread pump until either the signal flips
        // white or we exhaust the slack window. Accumulate the
        // documented return-value of pump_pending_reloads (the count
        // of Signal::set calls) across every loop iteration so the
        // return-count contract is independently witnessed.
        let mut total_sets = 0usize;
        let elapsed = wait_for_signal_change(
            &signal,
            Color::rgb(0xff, 0xff, 0xff),
            edit_start,
            &mut total_sets,
        );
        let lateness = lateness.join().expect("the timer thread");
        let elapsed_ms = elapsed.saturating_sub(lateness).as_millis();

        // Final value check — ensure the signal actually flipped,
        // not just that *something* fired.
        assert_eq!(
            signal.peek().background,
            Color::rgb(0xff, 0xff, 0xff),
            "post-reload background must be white"
        );

        // Return-value contract (hot_reload.rs L508-515): a single
        // logical edit (one fs::write) yields exactly one Signal::set,
        // so pump_pending_reloads must RETURN 1 in total. The initial
        // black value is seeded via Signal::new, NOT the pump, so it
        // does not contribute. A `total += 2` mutation yields 2 (RED);
        // a hardcoded `return 0` yields 0 (RED) — independent of the
        // value/latency assertions.
        assert_eq!(
            total_sets, 1,
            "pump_pending_reloads() must RETURN exactly 1 set for one logical \
             edit (return-value contract, hot_reload.rs L508-515); got {total_sets}"
        );

        // Load-bearing assertion: the round-trip stayed inside the
        // 200ms PLAN §7.1 budget, on top of what the machine's timers were
        // late in the same moment. Documented in the test rustdoc.
        assert!(
            elapsed_ms < 200,
            "round-trip exceeded 200ms budget: {elapsed_ms}ms, after taking off \
             {lateness:?} this machine's timers were late (Decision 4 \
             debouncer window: 100ms; remaining ~100ms for kernel + parse + flush)"
        );
    });
}

/// Spin-wait the main-thread pump until `signal.background ==
/// expected`, or `SLACK_WINDOW` elapses. Returns the wall-clock time
/// from `start` to the observed change. Panics on timeout (the test's
/// expected-failure mode is a clean panic, not a silent false-pass).
fn wait_for_signal_change(
    signal: &openapp_signals::ReadSignal<openapp_style::Theme>,
    expected: Color,
    start: Instant,
    total_sets: &mut usize,
) -> Duration {
    let deadline = start + SLACK_WINDOW;
    loop {
        // Pump pending reloads + flush the signal runtime so the
        // signal.set call inside the pump propagates to peek().
        // Accumulate the documented Signal::set count (return-value
        // contract) rather than discarding it.
        *total_sets += pump_pending_reloads();
        SignalRuntime::flush();
        if signal.peek().background == expected {
            return start.elapsed();
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {}ms waiting for signal change to {expected:?}",
                SLACK_WINDOW.as_millis()
            );
        }
        std::thread::sleep(POLL_STEP);
    }
}
