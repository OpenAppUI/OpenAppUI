//! SOAK — Toast push→dismiss must not leak the per-toast slide-in
//! `Signal<f32>` GRAPH CELL across N toasts (TOAST-LEAK bug #4 guard).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE LEAK BEING SOAKED (TOAST-LEAK bug #4 — CrossFade-sibling leak class)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `ActiveToast::new` (`toast.rs`) mints its slide-in animation via
//! `animated::<f32>(start_x, SLIDE_IN_DURATION, EaseOut)`. `animated()` calls
//! `Signal::new(initial)` (`animation.rs:618`), which binds the new
//! `Signal<f32>` GRAPH CELL to whatever `SignalScope` is on the thread-local
//! scope stack AT MINT TIME (`scope.rs:61-81` push, `signal.rs` `Signal::new`).
//!
//! Dropping an `Animated<f32>` only UNREGISTERS it from the animation registry
//! (`animation.rs:537-550`); it does NOT dispose the `Signal<f32>` graph cell —
//! a signal cell is reclaimed ONLY by a `SignalScope` sweep on drop
//! (`scope.rs:135-141`). In production an `ActiveToast` is minted in the
//! long-lived per-window `Runtime` scope (the runtime's top-level scope), so the
//! slide-in cell binds to a scope that lives for the WHOLE window lifetime. Each
//! pushed-then-dismissed toast therefore leaks EXACTLY `+1` `Signal<f32>` cell
//! that is freed only at Runtime teardown — an unbounded per-toast graph-cell
//! leak in any app that shows toasts over its lifetime.
//!
//! This is the SAME leak class the CrossFade fix (c8440af6 / `reactive.rs:749`
//! `track_scope`) closed for its fade tracks, and the soak that guards it is
//! `tests/../openapp-widget/tests/soak_crossfade_swap_no_slot_leak.rs` GATE 3.
//!
//! The FIX: give `ActiveToast` its OWN `scope: SignalScope` field and mint the
//! slide-in INSIDE `scope.run(|| animated::<f32>(...))`, storing the scope on the
//! toast. The cell now binds to the toast's OWN disposable scope; when the toast
//! is removed from `visible` (programmatic dismiss, auto-dismiss tick, or
//! promote-replacement), the `ActiveToast` drops, its `scope` field's
//! `SignalScope::drop` sweeps the slide-in cell, and `signal_count` returns to
//! baseline. (`slide_in` is declared BEFORE `scope` so the `Animated<f32>`
//! handle drops first, mirroring the CrossFade ordering note at
//! `reactive.rs:1224-1234`.)
//!
//! ─────────────────────────────────────────────────────────────────────────────
//! WHAT THIS SOAK ASSERTS (the band-aid-immune contract)
//!
//! Drive N (= 50) push→dismiss cycles through the REAL `ToastQueue` lifecycle,
//! then assert:
//!
//!   GATE 1 (visible drained): `visible_count() == 0` after each sampled cycle —
//!     the toast actually left the visible slot set (so the `ActiveToast` — and
//!     hence its scope — is genuinely dropped, not merely hidden).
//!
//!   GATE 2 (no signal-cell leak): `SignalRuntime::signal_count()` returns to the
//!     warm-up baseline (tolerance is a TIGHT, N-INDEPENDENT constant). Under the
//!     bug each push leaks `+1` slide-in cell that dismiss never frees, so
//!     `signal_count` grows EXACTLY `+1` per toast (= baseline + N). Under the
//!     fix the per-toast scope frees the cell on dismiss, so the column is FLAT.
//!
//! Three lifecycle EDGES are each soaked so the fix is proven on EVERY path that
//! drops an `ActiveToast`:
//!
//!   EDGE A — programmatic dismiss (`ToastQueue::dismiss` → `dismiss_at`).
//!   EDGE B — auto-dismiss expiry (`ToastQueue::tick_at` past the duration →
//!            `dismiss_at`).
//!   EDGE C — promote_queued (a queued toast PROMOTED into a freed slot: the
//!            promotion ALSO mints an `ActiveToast` via `ActiveToast::new`, so
//!            the queued→visible→dismissed round-trip must ALSO be leak-flat).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//! AP#18 revert-replay (proves the gate is a real gate, not a tautology):
//!   - Revert the `scope: SignalScope` field + `scope.run(|| animated(...))`
//!     mint (back to a bare `animated::<f32>(...)` minted in the ambient scope)
//!     → each toast's slide-in cell binds to the long-lived outer scope and is
//!     NOT freed on dismiss → `signal_count` grows +1/toast (≈ +50 at N=50) →
//!     GATE 2 goes RED.
//!   - Restore the per-toast scope → GREEN again.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert. This is a falsifiable
//! acceptance gate on the production Toast push/dismiss lifecycle.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp_geo::Size;
use openapp_signals::SignalRuntime;
use openapp_widgets::{Toast, ToastQueue};

// ── `on_main` single-worker serializer (canonical crate template) ─────────────
//
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
// single-worker serializer runs the WHOLE soak body on ONE worker thread so the
// thread-affinity flake (task_7cb0d392) cannot fire AND so every soak in this
// process samples the SAME thread-local signal runtime.

use openapp_widgets_testkit::on_main;

// ── Geometry / cadence ────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Number of push→dismiss cycles to soak per edge. Large enough that a
/// per-toast `+1` cell leak would be unmistakable (= baseline + N) versus the
/// at-most-one in-flight bounded constant under the fix.
const N: usize = 50;

// ── Lifecycle helpers (each drives the REAL ToastQueue API) ───────────────────

/// A fresh queue with the viewport captured so `push` promotes into a visible
/// slot (and `compute_slide_xs` produces a real start/target X).
fn fresh_queue(max_visible: usize) -> ToastQueue {
    let q = ToastQueue::with_max_visible(max_visible);
    q.set_viewport_size(VIEWPORT);
    q
}

// ═════════════════════════════════════════════════════════════════════════════
//  EDGE A — programmatic dismiss (`ToastQueue::dismiss`)
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn soak_toast_programmatic_dismiss_no_signal_cell_leak() {
    on_main(|| {
        let q = fresh_queue(1);

        // ── WARM-UP to steady state: run one full push→dismiss cycle so the
        //    baseline is the true steady state (not a cold first-alloc).
        q.push(Toast::info("warm"));
        assert_eq!(
            q.visible_count(),
            1,
            "warm-up: push must promote to visible"
        );
        q.dismiss(0);
        assert_eq!(q.visible_count(), 0, "warm-up: dismiss must drain visible");

        let baseline = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };

        // ── SOAK LOOP: N push→dismiss cycles. Each push mints one slide-in
        //    Signal<f32> cell (ActiveToast::new → animated → Signal::new);
        //    each dismiss must DROP the ActiveToast and (under the fix) free
        //    that cell via the per-toast SignalScope.
        for i in 0..N {
            q.push(Toast::info(format!("toast-{i}")));
            assert_eq!(
                q.visible_count(),
                1,
                "iter {i}: push must promote (max_visible=1, prior dismissed)"
            );
            q.dismiss(0);
            // GATE 1 (visible drained): the toast genuinely left the slot set,
            // so its ActiveToast (and hence its scope) is dropped — not hidden.
            assert_eq!(
                q.visible_count(),
                0,
                "GATE 1 (iter {i}): dismiss must drain the visible slot so the \
                 ActiveToast is dropped"
            );
        }

        let after = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };

        // ── GATE 2 (no signal-cell leak): signal_count BOUNDED to baseline ──
        // Each push mints one slide-in Signal<f32> cell; dropping the Animated
        // only unregisters the registry tickable (animation.rs:537-550) — a
        // signal cell is freed ONLY by its owning SignalScope's drop
        // (scope.rs:135-141). Under the bug the cell binds to the ambient
        // (long-lived) scope and dismiss never frees it → signal grows +1/toast
        // (= baseline + N). The fix mints the slide-in inside a per-toast
        // SignalScope stored on ActiveToast and freed on dismiss → FLAT.
        const SLACK: usize = 1; // at-most-one in-flight toast's cell.
        eprintln!(
            "REPORT soak_toast_programmatic_dismiss: N={N} push→dismiss cycles. \
             signal cells {baseline} -> {after} (Δ={}, must be FLAT — slide-in \
             Signal<f32> cell swept per toast by the per-toast ActiveToast::scope).",
            after.saturating_sub(baseline),
        );
        assert!(
            after <= baseline + SLACK,
            "GATE 2 (TOAST-LEAK bug #4 — slide-in signal-cell leak): after {N} \
             programmatic dismisses the signal-cell count must stay BOUNDED to the \
             warm-up baseline (+{SLACK}), but it grew. signal {baseline} -> {after} \
             (Δ={}). Each ToastQueue::push mints one slide-in Animated<f32> (owning \
             a Signal<f32> graph cell, animation.rs:618); a signal cell is freed \
             ONLY by its owning SignalScope's drop (scope.rs:135-141). The slide-in \
             MUST be minted inside a per-toast SignalScope (ActiveToast::scope) so \
             dismiss (which drops the ActiveToast) reclaims the cell. A Δ ≈ +N here \
             means the slide-in is binding to the ambient long-lived scope and \
             leaking +1/toast. FIX: add `scope: SignalScope` to ActiveToast and \
             mint the slide-in inside scope.run(|| animated::<f32>(...)) (mirror \
             CrossFade::track_scope, reactive.rs:749).",
            after.saturating_sub(baseline),
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  EDGE B — auto-dismiss expiry (`ToastQueue::tick_at` past the duration)
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn soak_toast_auto_dismiss_no_signal_cell_leak() {
    on_main(|| {
        let q = fresh_queue(1);

        // Short duration so a single tick past it expires the toast.
        let dur = Duration::from_millis(10);
        let t0 = Instant::now();

        // Warm-up: one full push→auto-dismiss cycle.
        q.push_at(Toast::info("warm").duration(dur), t0);
        assert_eq!(
            q.visible_count(),
            1,
            "warm-up: push must promote to visible"
        );
        q.tick_at(t0 + dur + Duration::from_millis(1));
        assert_eq!(
            q.visible_count(),
            0,
            "warm-up: tick past duration must expire"
        );

        let baseline = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };

        for i in 0..N {
            // Advance the baseline instant each iter so the timer math is real.
            let base = t0 + Duration::from_secs((i as u64) + 1);
            q.push_at(Toast::info(format!("auto-{i}")).duration(dur), base);
            assert_eq!(q.visible_count(), 1, "iter {i}: push must promote");
            // Tick past the (short) duration → auto-dismiss via dismiss_at.
            q.tick_at(base + dur + Duration::from_millis(1));
            assert_eq!(
                q.visible_count(),
                0,
                "GATE 1 (iter {i}): tick past duration must auto-dismiss the toast"
            );
        }

        let after = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };

        const SLACK: usize = 1;
        eprintln!(
            "REPORT soak_toast_auto_dismiss: N={N} push→tick-expire cycles. \
             signal cells {baseline} -> {after} (Δ={}, must be FLAT).",
            after.saturating_sub(baseline),
        );
        assert!(
            after <= baseline + SLACK,
            "GATE 2 (TOAST-LEAK bug #4 — auto-dismiss path): after {N} auto-dismiss \
             expiries the signal-cell count must stay BOUNDED to baseline (+{SLACK}), \
             but it grew. signal {baseline} -> {after} (Δ={}). The auto-dismiss \
             (tick_at→dismiss_at) path drops the ActiveToast exactly as the \
             programmatic path does; under the fix its per-toast SignalScope frees \
             the slide-in cell. A Δ ≈ +N here means the slide-in leaks +1/toast. \
             FIX: mint the slide-in inside ActiveToast::scope.run(...).",
            after.saturating_sub(baseline),
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  EDGE C — promote_queued (a queued toast promoted into a freed slot ALSO
//  mints an ActiveToast via ActiveToast::new, so the queued round-trip must be
//  leak-flat too).
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn soak_toast_promote_queued_no_signal_cell_leak() {
    on_main(|| {
        // max_visible = 1 so the SECOND push of each pair QUEUES; dismissing the
        // visible one PROMOTES the queued one (the promotion mints a fresh
        // ActiveToast via dismiss_at→ActiveToast::new — the path under test).
        let q = fresh_queue(1);

        // Warm-up: push (visible) + push (queued) → dismiss (promotes queued) →
        // dismiss (drains the promoted one). One full queued round-trip.
        q.push(Toast::info("warm-vis"));
        q.push(Toast::info("warm-queued"));
        assert_eq!(q.visible_count(), 1, "warm-up: first push visible");
        assert_eq!(q.queued_count(), 1, "warm-up: second push queued (cap=1)");
        q.dismiss(0); // promotes the queued toast into the freed slot
        assert_eq!(
            q.visible_count(),
            1,
            "warm-up: dismiss promotes the queued toast"
        );
        assert_eq!(q.queued_count(), 0, "warm-up: queue drained by promotion");
        q.dismiss(0); // drain the promoted toast
        assert_eq!(
            q.visible_count(),
            0,
            "warm-up: final dismiss drains visible"
        );

        let baseline = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };

        for i in 0..N {
            q.push(Toast::info(format!("vis-{i}")));
            q.push(Toast::info(format!("queued-{i}")));
            assert_eq!(q.visible_count(), 1, "iter {i}: first push visible");
            assert_eq!(q.queued_count(), 1, "iter {i}: second push queued");
            // PROMOTE: dismiss the visible toast → the queued toast is promoted
            // into the freed slot (mints a fresh ActiveToast via ActiveToast::new
            // inside dismiss_at). Both the dismissed AND the promoted toast each
            // own a slide-in cell across this step.
            q.dismiss(0);
            assert_eq!(
                q.visible_count(),
                1,
                "GATE 1 (iter {i}): dismiss must promote the queued toast"
            );
            assert_eq!(q.queued_count(), 0, "iter {i}: queue drained by promotion");
            // Drain the promoted toast so the cycle returns to empty.
            q.dismiss(0);
            assert_eq!(
                q.visible_count(),
                0,
                "GATE 1 (iter {i}): final dismiss must drain the promoted toast"
            );
        }

        let after = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };

        // Both the original AND the promoted toast mint a slide-in cell each
        // iter; under the bug that is +2/iter (= baseline + 2·N). The fix frees
        // both on their respective drops → FLAT.
        const SLACK: usize = 1;
        eprintln!(
            "REPORT soak_toast_promote_queued: N={N} push²→dismiss² (promote) cycles. \
             signal cells {baseline} -> {after} (Δ={}, must be FLAT — BOTH the \
             dismissed and the promoted toast's slide-in cells swept).",
            after.saturating_sub(baseline),
        );
        assert!(
            after <= baseline + SLACK,
            "GATE 2 (TOAST-LEAK bug #4 — promote_queued path): after {N} \
             queued-promotion cycles the signal-cell count must stay BOUNDED to \
             baseline (+{SLACK}), but it grew. signal {baseline} -> {after} (Δ={}). \
             The promote path (dismiss_at → ActiveToast::new for the queued toast) \
             mints a slide-in cell exactly as a direct push does; under the bug both \
             the dismissed and the promoted toast leak their slide-in cell \
             (≈ +2/iter). FIX: mint the slide-in inside ActiveToast::scope.run(...) \
             so EVERY ActiveToast — direct OR promoted — frees its cell on drop.",
            after.saturating_sub(baseline),
        );
    });
}
