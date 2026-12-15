//! ════════════════════════════════════════════════════════════════════════
//! PROVE-IT RED witness — BUG #06 [P2]
//! `debounce()` leaks a `root_effect` permanently (mem::forget into the
//! never-swept default scope).
//! ════════════════════════════════════════════════════════════════════════
//!
//! # The bug (crates/openapp-widget/src/timer.rs:561-606)
//!
//! `pub fn debounce<T>(input, delay) -> Signal<T>` builds an internal bridge
//! effect via `root_effect(move || …)` and then `std::mem::forget`s the
//! returned `EffectHandle` (timer.rs:604). `root_effect` (effect.rs:109-114)
//! homes the new `ComputationCell { kind: Effect }` in the runtime's
//! `default_scope()` — the never-disposed thread-local scope that NO
//! `SignalScope::drop` ever sweeps (scope.rs:90-160 removes only the cells
//! registered against the dropping scope's OWN key; the default scope is a
//! different key). The `mem::forget`'d `EffectHandle` was the ONLY remaining
//! reclaim path (EffectHandle::drop → dispose_computation, effect.rs:196-209).
//! With the handle forgotten, the effect cell is unreachable for disposal and
//! lives until the thread exits.
//!
//! Consequence: EVERY public `debounce(input, delay)` call leaves one Effect
//! computation cell behind FOREVER — even when the caller drops the returned
//! `Signal` and tears down the enclosing build scope. Over a session that
//! rebuilds a debounced search field on each navigation / list-virtualization
//! pass, the live Effect-cell count grows linearly and never reclaims.
//!
//! # The realistic trigger (NOT a contrived call of a private internal)
//!
//! A search field is rebuilt on every navigation. Each rebuild runs the
//! field's construction inside its OWN per-build `SignalScope` (exactly the
//! `build_child` shape reactive.rs:369-375 / the per-row scope of
//! `behav_p5_3_for_each_churn_no_leak.rs`), calls the PUBLIC
//! `openapp_widget::debounce(query, 200ms)` to derive the debounced query,
//! then NAVIGATES AWAY — the per-build `SignalScope` is dropped. A correct
//! `debounce` would let that scope sweep reclaim everything it minted; the
//! buggy one homes its bridge effect in the default scope, so the per-build
//! scope drop cannot reach it and it leaks.
//!
//! We drive the genuine public combinator — never `root_effect`/`mem::forget`
//! directly, never the panicking line. The leak is observed through the
//! production reactive runtime's own cell census.
//!
//! # What this asserts (Style-A RED witness: the CORRECT post-fix behavior)
//!
//! Census `SignalRuntime::effect_count()` (the per-kind reactive Effect-CELL
//! count — the LOAD-BEARING column: an inert leaked effect cell is invisible
//! to flush / edge-counting / widget-count witnesses, only this catches it,
//! see openapp-signals runtime.rs:679-702) BEFORE the rebuild loop and AFTER
//! N=200 build-debounce-teardown cycles. A correct `debounce` returns the
//! Effect-cell count to (near) baseline because each per-build scope drop
//! reclaims that cycle's bridge effect. We assert BOUNDED growth:
//!   after_effects - baseline_effects  <=  SLACK  (a small constant, NOT ∝ N).
//!
//! # Predicted origin/main outcome — RED (assertion failure)
//!
//! On buggy origin/main the bridge effect is `mem::forget`'d into the default
//! scope, so each of the N cycles leaks exactly one Effect cell that the
//! per-build scope drop cannot sweep. `after - baseline` is ≈ N (200), which
//! is FAR above SLACK → the `assert!(growth <= SLACK, …)` fails with a message
//! reporting ~200 leaked cells. After the fix (e.g. `effect(...)` homed in the
//! active scope, or holding the handle in the returned signal's lifetime) the
//! growth collapses to 0 and the test passes.
//!
//! # Why this is not a tautology / not a false fail
//!
//!   * The leak column is proven NON-VACUOUS first: a single `debounce` call
//!     inside a LIVE scope is shown to mint ≥1 Effect cell (so the census
//!     genuinely observes the construct under test).
//!   * The transient `SignalScope` drop is proven to be a working reclaim
//!     mechanism for a NORMAL scope-owned `effect(...)`: a control cycle that
//!     mints a plain `effect` inside a per-build scope and drops it returns
//!     `effect_count()` to baseline. So a non-zero residual after the
//!     `debounce` loop is specifically the default-scope homing, not a flaky
//!     census or a scope that fails to sweep.
//!   * We assert the Effect-CELL count, not a tick/return-value proxy. The
//!     bug is a CELL leak; the cell census is the direct observable.
//!
//! Touches the `openapp-signals` main-thread-pinned runtime, so every body
//! runs on the `on_main` singleton-worker serializer (dodging the
//! `task_7cb0d392` cross-thread `assert_main_thread` flake — the canonical
//! template from `behav_p61_debounce_trailing.rs` /
//! `behav_p5_3_for_each_churn_no_leak.rs`).

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};
use openapp_widget::debounce;

// ── `on_main` single-worker serializer (canonical template) ──────────────────

use openapp_test_worker::on_main;

/// Number of "search field rebuilt on navigation" cycles. A real session
/// easily reaches this over its lifetime; on buggy main the leak == this.
const REBUILDS: usize = 200;

/// Bounded-growth slack. The fix returns the Effect-cell count to baseline
/// (growth 0). We allow a tiny constant for any incidental, NON-∝-N census
/// jitter; it is orders of magnitude below the buggy ≈200 leak, so the test
/// stays RED on main and GREEN on the fix with a wide margin.
const SLACK: usize = 8;

#[test]
fn debounce_does_not_leak_a_root_effect_per_call() {
    on_main(|| {
        // ── Census the Effect-CELL count at a quiescent baseline. ──
        let baseline_effects = SignalRuntime::effect_count();

        // ── Non-vacuity #1: a single `debounce` inside a LIVE scope mints
        //    at least one Effect cell. If it did not, the leak column would be
        //    vacuous and a "no growth" pass would be meaningless. We mint it
        //    inside a transient scope and DROP the scope; on the FIX this
        //    reclaims the cell, on buggy main it does not — either way it
        //    proves the census observes the construct under test. ──
        {
            let probe_scope = SignalScope::new();
            let minted = probe_scope.run(|| {
                let before = SignalRuntime::effect_count();
                let query = Signal::new(String::new());
                let _debounced = debounce(query, Duration::from_millis(200));
                SignalRuntime::effect_count() - before
            });
            assert!(
                minted >= 1,
                "PROVE-06 setup: a single `debounce()` call must mint at least one Effect \
                 computation cell (the internal bridge effect) — got {minted}. If this is 0 the \
                 leak census is vacuous and the witness proves nothing. (timer.rs:575 \
                 `root_effect(...)`)"
            );
            drop(probe_scope);
        }

        // ── Non-vacuity #2 / control: prove that a per-build `SignalScope`
        //    drop IS a working reclaim path for a NORMAL scope-owned
        //    `effect(...)`. A cycle that mints a plain `effect` inside a
        //    per-build scope and drops the scope must return `effect_count()`
        //    to where it started. This rules out "the scope never sweeps" /
        //    "the census is monotonic" as the cause of any residual the
        //    `debounce` loop below leaves behind — isolating the residual to
        //    `debounce`'s default-scope homing specifically. ──
        {
            let control_before = SignalRuntime::effect_count();
            for _ in 0..REBUILDS {
                let build_scope = SignalScope::new();
                build_scope.run(|| {
                    let s = Signal::new(0u32);
                    let s_for_effect = s;
                    let h = guarded_effect(move || {
                        let _ = s_for_effect.get();
                    });
                    // Forget the handle so ONLY the per-build SCOPE owns the
                    // effect — the exact `mem::forget` shape `debounce` uses,
                    // but homed in the ACTIVE (droppable) scope via `effect`,
                    // not the default scope via `root_effect`.
                    std::mem::forget(h);
                });
                drop(build_scope);
            }
            let control_after = SignalRuntime::effect_count();
            assert!(
                control_after <= control_before + SLACK,
                "PROVE-06 control: a scope-owned `effect(...)` mem::forget'd into a per-build \
                 `SignalScope` MUST be reclaimed when that scope drops — but the Effect-cell \
                 count grew from {control_before} to {control_after} over {REBUILDS} build/drop \
                 cycles. If THIS control fails, the harness (not `debounce`) is broken; do not \
                 read the main assertion as a `debounce` finding."
            );
        }

        // ── The realistic trigger: a debounced search field rebuilt on every
        //    navigation. Each rebuild runs construction inside its OWN
        //    per-build `SignalScope`, derives the debounced query via the
        //    PUBLIC `debounce(...)` combinator, then navigates away (scope
        //    dropped). A correct `debounce` lets the per-build scope reclaim
        //    its bridge effect; the buggy one homes it in the default scope so
        //    it survives every drop. ──
        let pre_loop_effects = SignalRuntime::effect_count();
        for nav in 0..REBUILDS {
            let build_scope = SignalScope::new();
            build_scope.run(|| {
                // The user's live search query for THIS navigation's field.
                let query = Signal::new(format!("nav-{nav}"));
                // Derive the debounced query the same way an app would.
                let _debounced = debounce(query, Duration::from_millis(200));
                // (returned Signal goes out of scope at end of this build — the
                // app navigated away; nothing holds the field alive)
            });
            // Navigate away: the per-build scope is torn down.
            drop(build_scope);
        }
        let after_effects = SignalRuntime::effect_count();

        // ── The CORRECT post-fix behavior: bounded Effect-cell growth. ──
        let growth = after_effects.saturating_sub(pre_loop_effects);
        assert!(
            growth <= SLACK,
            "BUG #06 [P2] — `debounce()` leaks a root_effect per call. After {REBUILDS} \
             build-debounce-navigate-away cycles the live Effect computation-cell count grew by \
             {growth} (from {pre_loop_effects} to {after_effects}), which is ∝ N rather than \
             bounded. Each `debounce()` `mem::forget`s its bridge `EffectHandle` into the \
             never-swept default scope (timer.rs:604 + effect.rs:109-114), so the per-build \
             `SignalScope` drop cannot reclaim it. EXPECTED on the fix: growth ≈ 0 (≤ {SLACK}). \
             baseline (pre-probe) effect_count was {baseline_effects}."
        );
    });
}
