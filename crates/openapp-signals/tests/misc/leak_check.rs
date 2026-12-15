//! C-11 WITNESS (AMENDMENTS.md A5) — the public `LeakCheck` __test-support harness.
//!
//! `LeakCheck` captures the three reactive-cell population counts
//! (`signal_count` + `computation_count` + `scope_count`) before and after a
//! closure, settling the runtime (flush) at each edge, and PANICS naming which
//! index grew and by how much. `LeakCheck::new().warm_up(..)` runs first-touch
//! closures BEFORE the baseline so a cache that legitimately grows once (a
//! first-touch singleton, the one-time disposable anchor scope) is absorbed into
//! the baseline and does not read as a leak.
//!
//! Witnesses (A5):
//!   * W11-1 `catches_leaky_process_global_loop` — a body minting immortal
//!     `new_process_global` cells in a loop PANICS, naming the `signals` index.
//!   * W11-2 `passes_for_scoped_and_disposable_churn` — scope + disposable churn
//!     that nets zero growth returns normally (no panic).
//!   * W11-3 `warm_up_absorbs_first_touch_singleton` — a warm-up closure priming
//!     a first-touch singleton makes the same body flat (no panic).
//!   * W11-3b `without_warm_up_first_touch_singleton_trips` — the load-bearing
//!     pair for W11-3: the SAME first-touch inside the checked region (no
//!     warm-up) DOES panic, proving warm-up is not vacuous.
//!   * W11-4 `catches_leaked_root_effect_forever` — a leaked default-scope
//!     computation PANICS naming the `computations` index (NOT the signals
//!     index — the per-index precision that a cell-count-only harness would miss).
//!   * W11-5 `catches_forgotten_scope` — a forgotten (never-dropped) `SignalScope`
//!     PANICS naming the `scopes` index.
//!   * W11-6 `snapshot_assert_flat_since_api` — the `LeakSnapshot::settled()` +
//!     `assert_flat_since()` surface catches growth and passes on churn.
//!
//! Harness: singleton `on_main` worker (mirrors `tests/disposable_signal_soak.rs`
//! / `tests/leak_sentinel.rs`). The runtime is thread-local and every count
//! accessor asserts the worker thread, so all runtime work is funnelled onto the
//! one worker. Run with `-- --test-threads=1`.

use std::cell::OnceCell;

use openapp_signals::leak_check::{LeakCheck, LeakSnapshot};
use openapp_signals::{root_effect, Signal, SignalScope};

use openapp_test_worker::on_main;

// ── First-touch singletons for the warm-up witnesses ────────────────────────
// Each hands out a `Signal` copy over a cell minted lazily ONCE via the
// doc-hidden `new_process_global` seam and retained forever by the thread-local
// `OnceCell` (the "library lazy singleton" A1 pattern). First touch mints (+1
// signal); every later touch reuses. DISTINCT cells per witness so ordering on
// the shared worker never lets one witness pre-prime another.

// v2 NOTE: the singletons formerly minted via the deleted doc-hidden
// `Signal::new_process_global` seam; under v2 an immortal first-touch
// singleton is simply a `Signal::new` handle retained forever by the
// thread-local `OnceCell` (the handle never drops, so the cell is never
// reclaimed). Same observable: first touch mints +1 signal, later touches
// reuse.
fn touch_singleton_a() -> i32 {
    thread_local! {
        static S: OnceCell<Signal<i32>> = const { OnceCell::new() };
    }
    S.with(|c| c.get_or_init(|| Signal::new(7)).peek())
}

fn touch_singleton_b() -> i32 {
    thread_local! {
        static S: OnceCell<Signal<i32>> = const { OnceCell::new() };
    }
    S.with(|c| c.get_or_init(|| Signal::new(11)).peek())
}

// W11-1 (`catches_leaky_process_global_loop`) DELETED in v2: its subject was
// the `Signal::new_process_global` mint-site, an API removed by the signals-v2
// redesign (last-handle-drop reclaim; no immortal-mint constructor).

/// W11-2 — scoped signals (handles dropped inside the region) net ZERO growth:
/// `LeakCheck::around` returns normally. (The v1 disposable-churn arm is gone
/// with `Signal::new_disposable`; handle-drop reclaim is now the same path.)
#[test]
fn w11_2_passes_for_scoped_and_disposable_churn() {
    on_main(|| {
        // Prime the ONE-TIME lazily-allocated default scope (v2 counterpart of
        // v1's disposable-anchor-scope prime) so it sits in the baseline rather
        // than reading as a +1 scope leak inside the checked region.
        drop(Signal::new(0_i32));

        LeakCheck::around(|| {
            for i in 0..100_i32 {
                let scope = SignalScope::new();
                scope.run(|| {
                    let s = Signal::new(i);
                    let _ = s.peek();
                });
                drop(scope); // sweeps the scope's computations + the scope cell

                // v2 handle-drop churn (replaces the deleted `new_disposable`):
                // the last handle drops here → the cell is graveyard-reclaimed.
                let d = Signal::new(i);
                let _ = d.peek();
                drop(d);
            }
        });
        // Reaching here (no panic) IS the assertion.
    });
}

/// W11-3 — a warm-up closure primes the first-touch singleton BEFORE the
/// baseline, so the body's repeated touches are flat: no panic.
#[test]
fn w11_3_warm_up_absorbs_first_touch_singleton() {
    on_main(|| {
        LeakCheck::new()
            .warm_up(|| {
                let _ = touch_singleton_a();
            })
            .run(|| {
                for _ in 0..50 {
                    assert_eq!(touch_singleton_a(), 7, "singleton reuses its cell");
                }
            });
    });
}

/// W11-3b (load-bearing pair for W11-3) — WITHOUT warm-up the same first-touch
/// singleton mints its cell INSIDE the checked region, so the harness PANICS.
/// Proves the warm-up in W11-3 is doing real work (not a vacuous pass).
#[test]
#[should_panic(expected = "signals")]
fn w11_3b_without_warm_up_first_touch_singleton_trips() {
    on_main(|| {
        LeakCheck::around(|| {
            // First touch of singleton B mints its immortal cell here.
            let _ = touch_singleton_b();
            let _ = touch_singleton_b();
        });
    });
}

/// W11-4 — a leaked default-scope computation (`root_effect_forever`, no handle
/// to dispose) grows the `computations` index. The panic must name `computations`
/// and NOT `signals` — the per-index precision a cell-count-only harness misses.
/// The signal the effects read is a WARMED singleton, so `signals` stays flat.
#[test]
#[should_panic(expected = "computations")]
fn w11_4_catches_leaked_root_effect_forever() {
    on_main(|| {
        LeakCheck::new()
            .warm_up(|| {
                let _ = touch_singleton_a();
            })
            .run(|| {
                for _ in 0..10 {
                    // Immortal computation cell in the never-disposed default scope.
                    root_effect(|| {
                        let _ = touch_singleton_a();
                    });
                }
            });
    });
}

/// W11-5 — a forgotten (never-dropped) `SignalScope` leaks the `scopes` index.
#[test]
#[should_panic(expected = "scopes")]
fn w11_5_catches_forgotten_scope() {
    on_main(|| {
        LeakCheck::around(|| {
            for _ in 0..5 {
                // `mem::forget` skips the scope's Drop → its scope cell is never
                // reclaimed → scope_count grows.
                std::mem::forget(SignalScope::new());
            }
        });
    });
}

/// W11-6 — the `LeakSnapshot::settled()` + `assert_flat_since()` surface: it
/// passes over zero-net churn and (via a caught unwind) trips on real growth.
#[test]
fn w11_6_snapshot_assert_flat_since_api() {
    on_main(|| {
        // Prime the ONE-TIME lazily-allocated default scope (see W11-2).
        drop(Signal::new(0_i32));

        // Pass arm: zero-net churn → assert_flat_since returns quietly.
        // (v2: handle-drop churn replaces the deleted `new_disposable`.)
        let snap = LeakSnapshot::settled();
        for i in 0..20_i32 {
            let d = Signal::new(i);
            let _ = d.peek();
            drop(d);
        }
        snap.assert_flat_since();

        // Trip arm: a real leak → assert_flat_since panics. Catch it here so the
        // test as a whole still passes (and we assert the message names signals).
        // (v2: a forgotten handle is the immortal-cell leak — replaces the
        // deleted `new_process_global` mint.)
        let leaky_snap = LeakSnapshot::settled();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for _ in 0..16_i32 {
                std::mem::forget(Signal::new(0_i32));
            }
            leaky_snap.assert_flat_since();
        }));
        let payload = result.expect_err("assert_flat_since must panic on a real leak");
        let msg = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("");
        assert!(
            msg.contains("signals"),
            "assert_flat_since panic must name the grown `signals` index; got: {msg}"
        );
    });
}
