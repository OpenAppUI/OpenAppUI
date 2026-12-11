//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.6 C4
//! (`Runtime::subscribe_theme` set-site dedup).
//!
//! # What this pins (Stream C — Theme value-equality, the set-site dedup)
//! Phase 6.6 Stream C ("Theme value-equality", `docs/build/phase6.6/INDEX.md`
//! lines 131-164; full design `theme-equality-design.md` approved 2026-06-27)
//! adds a **set-site dedup** to the theme subscription: when the producer fires
//! a `Signal<Theme>` write whose value is **equal to the last-applied theme**,
//! the effect must SKIP the whole-window re-cascade + repaint (no dirty flip,
//! no cell rewrite). A genuine change still re-cascades.
//!
//! This witness drives that observable through EXISTING public + __test-support
//! API (`Runtime::new` / `subscribe_theme` / `Signal::set` / `SignalRuntime::flush`
//! / `consume_theme_paint_dirty` / `has_pending_theme_repaint`) — a behavioral,
//! band-aid-immune AP#15 witness reading the REAL per-window dirty bit, not a
//! return/trace/NextWake proxy.
//!
//! # The gap (ground-truth verified on this tree, HEAD c6f915ba9)
//! `Runtime::subscribe_theme` at `crates/openapp-widget/src/runtime.rs:3891-3992`
//! installs an effect (`effect(move || { … })`, line 3943) whose body, on EVERY
//! fire of `signal.get()` (line 3946):
//!   * writes `*theme_cell.borrow_mut() = ComputedStyle::from_theme(&latest)`
//!     (line 3959) + the resolved-`Theme` dual-write (line 3976), then
//!   * UNCONDITIONALLY flips `dirty_for_effect.set(true)` (line 3978) and
//!     `whole_window_dirty_for_effect.set(true)` (line 3988).
//! There is NO comparison of the incoming `latest` against a last-applied theme
//! — there is **no last-applied field on `Runtime` today** — so
//! `signal.set(same_theme_clone)` + flush re-runs the full re-cascade and flips
//! `theme_paint_dirty`. The observable: `Runtime::consume_theme_paint_dirty()`
//! (runtime.rs:4066) returns `true` after a no-op (value-equal) re-set. The
//! spec demands `false`.
//!
//! # Why RED right now (the genuine assertion that fails)
//! After consuming the initial registration dirt and reaching a clean baseline,
//! re-setting the SAME `Theme` value (a clone) + flush leaves
//! `consume_theme_paint_dirty() == true` (the effect flipped it unconditionally).
//! The witness asserts it should be `false`. The assertion that fails is the
//! real dirty-bit read at the `NO-OP DEDUP` block — NOT a compile/setup error.
//! (`Runtime::new`, `subscribe_theme`, `Signal::set`, `SignalRuntime::flush`,
//! `consume_theme_paint_dirty`, `has_pending_theme_repaint` all exist + compile
//! today; the only thing missing is the effect-body compare that C4 adds.)
//!
//! Note on the C1+C2 dependency: this witness COMPILES on HEAD without
//! `Theme: PartialEq` because the test never compares two `Theme`s itself — it
//! constructs value-equal `Theme`s via `Theme::light()` clones and asserts on
//! the runtime's dirty BIT. The `PartialEq` from C1 (`impl PartialEq for Style`
//! + `paint_eq`) + C2 (`#[derive(PartialEq)]` up the sub-theme/`Theme` tree) is
//! what makes the C4 effect-body compare (`latest == last_applied`) COMPILE in
//! production. So this witness greens only once C4 lands, and C4 only compiles
//! once C1+C2 land — the dependency is real but does not gate THIS file's
//! compile.
//!
//! # Greens on
//! C4 — the `Runtime::subscribe_theme` effect grows a last-applied `Theme`
//! compare: on each fire, if `latest == last_applied` (`Theme: PartialEq` from
//! C1+C2), skip the cell rewrites + the `dirty_for_effect` /
//! `whole_window_dirty_for_effect` flips; otherwise apply + record
//! `last_applied = latest`. The initial registration fire applies (no prior
//! last-applied), which the baseline-consume below tolerates.
//!
//! # AP#18 revert-replay
//! Once C4 lands and this is GREEN: reverting the effect-body compare (back to
//! the unconditional `dirty_for_effect.set(true)`) MUST re-RED the NO-OP DEDUP
//! assertions — the no-op re-set would once again flip the bit. The
//! GENUINE-CHANGE re-cascade assertion stays GREEN across the revert (it is the
//! existing always-fires path), so it does not over-constrain the fix.
//!
//! # DO NOT
//! DO NOT `#[ignore]` this test, delete it, comment it out, or weaken/invert
//! its assertions to make CI green. Its RED status is the executable acceptance
//! gate for C4; flip it GREEN ONLY by landing the real C4 production wiring.
//!
//! # Registry
//! `docs/build/phase6.6/INDEX.md` — Stream C — Theme value-equality (card C4).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::Theme;
use openapp_widget::Runtime;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `openapp-signals` pins its runtime to one thread (`assert_main_thread`).
// Every `Signal`/`Runtime`/`SignalRuntime::flush` touch in this file MUST run
// on the SAME thread, so all test bodies are funneled through one singleton
// worker — the exact harness used by
// `tests/seam_p3_2_theme_signal_propagates_to_paint.rs`.

use openapp_test_worker::on_main;

/// **Stream C / C4 — `subscribe_theme` dedups a no-op (value-equal) re-set
/// while a genuine change still re-cascades (RED until C4).**
///
/// Drives the production subscription path with EXISTING API and asserts the
/// REAL per-window theme dirty bit (`consume_theme_paint_dirty` /
/// `has_pending_theme_repaint`):
///
/// 1. **Baseline:** install the subscription with `Theme::light()`; consume the
///    initial registration dirt + flush + drain pending → clean.
/// 2. **NO-OP DEDUP (the C4 closure target — RED on HEAD):** `signal.set(a clone
///    of the SAME light theme)` + flush → the dirty bit must stay `false` (no
///    re-cascade), and `has_pending_theme_repaint()` must be `false`.
/// 3. **GENUINE CHANGE (always-fires — GREEN on HEAD, kept GREEN by C4):**
///    `signal.set(Theme::dark())` + flush → the dirty bit must be `true`.
///
/// On HEAD the effect flips the dirty bit unconditionally, so step 2 observes
/// `true` and the NO-OP DEDUP assertion fails — RED for the right reason.
#[test]
fn behav_p66_subscribe_theme_dedups_noop_set() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Per-window runtime, mirroring `App::window_created` →
            // `Runtime::new(window_id)`. The id value is irrelevant (no event
            // dispatch); mint a fresh one via `from_raw`.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

            // Producer holds the light theme. Keep a separate clone of the
            // SAME light value for the no-op re-set below. `Theme: Debug` so the
            // value-carrying `Signal::<T: Debug>::set` path is selected; no
            // `PartialEq` is required to construct or set these.
            let light = Theme::light();
            let signal: Signal<Theme> = Signal::new(light.clone());

            // Install the subscription. Its effect fires ONCE at registration,
            // writing the light cascade root + flipping the per-window
            // theme-paint-dirty bit synchronously.
            runtime.subscribe_theme(signal.clone());
            assert!(
                runtime.has_theme_subscription(),
                "SETUP: subscription was installed (sanity check)."
            );

            // ── Clean baseline. ───────────────────────────────────────────
            // Drain the initial registration dirt so the NO-OP DEDUP assertion
            // below proves the RE-SET path, not the registration-fire path.
            runtime.consume_theme_paint_dirty();
            SignalRuntime::flush();
            // The registration fire may have re-queued; drain once more so the
            // baseline dirty bit is genuinely clean before the no-op re-set.
            runtime.consume_theme_paint_dirty();
            assert!(
                !runtime.has_pending_theme_repaint(),
                "BASELINE: theme paint-dirty is clean after consuming the \
                 registration dirt + flush (precondition for the no-op witness)."
            );

            // ── NO-OP DEDUP (C4 closure target — RED on HEAD). ────────────
            // Re-set the producer to a value EQUAL to the last-applied theme
            // (a clone of the same `Theme::light()`). `Signal::set` does NOT
            // dedup at the signal layer (signal.rs:586 always queues
            // invalidation), so the subscribe_theme effect WILL re-fire on the
            // flush below. On HEAD the effect body unconditionally flips
            // `theme_paint_dirty` (runtime.rs:3978) — there is no last-applied
            // compare — so the dirty bit ends up `true`. C4 adds the
            // `latest == last_applied` compare that skips the flip.
            signal.set(light.clone());
            SignalRuntime::flush();

            assert!(
                !runtime.consume_theme_paint_dirty(),
                "NO-OP DEDUP (C4): re-setting the SAME Theme value (a \
                 Theme::light() clone) must NOT flip the per-window \
                 theme-paint-dirty bit — the subscribe_theme effect must \
                 compare the incoming theme against the last-applied value \
                 and SKIP the whole-window re-cascade when they are equal. \
                 RED on HEAD c6f915ba9: the effect at runtime.rs:3978 flips \
                 `dirty_for_effect.set(true)` UNCONDITIONALLY on every fire \
                 (no last-applied field exists), so a value-equal re-set \
                 spuriously re-cascades the whole window."
            );
            assert!(
                !runtime.has_pending_theme_repaint(),
                "NO-OP DEDUP (C4): after the value-equal re-set + flush there \
                 is no pending theme repaint — the deduped no-op leaves the \
                 dirty bit clean (it was just consumed above; this re-reads \
                 the still-clean bit)."
            );

            // ── GENUINE CHANGE (always-fires; GREEN on HEAD, kept by C4). ──
            // A real theme change MUST still re-cascade. This arm is the
            // existing always-fires path; it stays GREEN across an AP#18
            // revert of C4, so the dedup fix is not over-constrained into
            // dropping real changes.
            signal.set(Theme::dark());
            SignalRuntime::flush();

            assert!(
                runtime.consume_theme_paint_dirty(),
                "GENUINE CHANGE: setting a DIFFERENT Theme (dark vs the \
                 last-applied light) MUST flip the per-window \
                 theme-paint-dirty bit — the C4 dedup skips only value-equal \
                 re-sets, never a genuine change. If this fails, the dedup \
                 over-fired and swallowed a real theme transition."
            );
        });
    });
}
