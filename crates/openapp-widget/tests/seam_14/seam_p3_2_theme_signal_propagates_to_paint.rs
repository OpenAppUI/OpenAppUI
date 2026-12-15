//! **P3.2.0 AP#15 diagnostic — Symptom F / Class E #23: Signal<Theme>
//! writes don't propagate to painted pixels.**
//!
//! **Post-P3.2.2 status: CONTRACT PIN (GREEN).** The pre-fix state
//! documented in `# Closes` below was the AP#15 DIAGNOSTIC PANIC at
//! P3.2.0 landing time; P3.2.2's atomic commit landed the structural
//! fix + un-ignored + body-rewrote this test to a live CONTRACT PIN.
//! The archaeology block is preserved for permanent provenance —
//! DO NOT remove.
//!
//! # Closes
//!
//! - **Class E carrier:** Class E #23 (`Runtime::subscribe_theme`
//!   installs an effect that only flips `theme_paint_dirty`; it does
//!   NOT call `Runtime::set_theme(ComputedStyle)`. `Runtime.theme` is
//!   never mutated by the subscription path. `Runtime::set_theme` is
//!   never called from ANY production site. Paint reads hardcoded
//!   `Color::rgb(0xF5, 0xF5, 0xF7)`. Buttons capture their theme at
//!   construction. Net: `Signal<Theme>` writes are observable via
//!   `theme_signal.peek().primary` but invisible in painted pixels.).
//! - **Forensic evidence:** investigator agent `a709a967af6bb4285`
//!   identified the root cause at
//!   `crates/openapp-widget/src/runtime.rs:1488-1514` — the
//!   `subscribe_theme` effect body is:
//!
//!   ```text
//!   let _theme = signal.get();          // re-fires effect on writes
//!   dirty_for_effect.set(true);          // marks paint-dirty
//!   repaint();                            // requests platform repaint
//!   ```
//!
//!   The effect never touches `self.theme: ComputedStyle` (the per-
//!   window theme field at `runtime.rs:165`). Pre-existing accessor
//!   `Runtime::set_theme(theme: ComputedStyle)` at `runtime.rs:1450`
//!   has zero non-test call sites in the workspace. Paint pass clears
//!   the canvas to a hardcoded constant at `runtime.rs:2913`. Phase 3
//!   hot-reload ship-gate `tests/phase3_hot_reload_state_preservation.rs`
//!   (lines 250 / 281 / 292) passes because it asserts only on
//!   `theme_signal.peek().primary` — Signal-value, NEVER painted pixels.
//! - **Fix card that un-ignores this test:** **P3.2.2** — per
//!   `docs/build/phase3.2/INDEX.md` D2 BINDING. The fix has four
//!   coordinated parts (P3.2.2 ships them atomically per AP#7):
//!   first, `Runtime::subscribe_theme`'s effect body grows: BEFORE
//!   `dirty_for_effect.set(true)`, capture the latest theme value +
//!   call `self.set_theme(...)` so `Runtime.theme` reflects the new
//!   signal value before paint runs. Second, the window-background
//!   clear at `runtime.rs:2913` reads the `Color` form of
//!   `self.theme.background` (matching `Theme::light/dark().background`)
//!   instead of a hardcoded constant. Third, Buttons (and other
//!   per-widget theme consumers) read `PaintCtx.theme` per-paint
//!   instead of caching at construction — the per-paint read closes
//!   the cache-at-construction gap (`button.rs:210-222`). Fourth, a
//!   `#[cfg(any(test, feature = "__test-support"))]` accessor
//!   `Runtime::theme_for_test(&self) -> &ComputedStyle` exposes the
//!   runtime's theme field to this test so the diagnostic-panic body
//!   can be converted to a real contract-pin assert.
//!
//! # Test shape (post-P3.2.2 — CONTRACT PIN)
//!
//! Post-P3.2.2 (atomic commit per AP#7) the test is a CONTRACT PIN
//! against [`openapp_widget::Runtime::theme_for_test`] — the
//! `#[cfg(any(test, feature = "__test-support"))]` accessor introduced
//! in the same commit. The test drives a `Theme::light()` →
//! `Theme::dark()` signal flip, flushes the signal runtime, then
//! asserts:
//!
//! 1. **Pre-flip:** `runtime.theme_for_test().background ==
//!    Paint::Solid(Theme::light().background)` — the subscription's
//!    initial effect-fire writes the light cascade-root.
//! 2. **Post-flip:** `runtime.theme_for_test().background ==
//!    Paint::Solid(Theme::dark().background)` — the signal-driven
//!    effect re-fire writes the dark cascade-root through the
//!    interior-mutable [`Rc<RefCell<ComputedStyle>>`] handle BEFORE
//!    the dirty-bit flip. (Phase 4.2 P4.2.4 deleted the effect's
//!    redundant `repaint_request` closure call; the `Signal<Theme>`
//!    write reaches `SignalRuntime::has_pending()` directly.)
//!
//! Pre-P3.2.2 the test was ignore-attributed and panic-bodied (the
//! DIAGNOSTIC PANIC shape per AP#15 §"Diagnostic panic"); the panic
//! message reported the missing seam empirically. The `# Closes`
//! rustdoc above retains the pre-fix archaeology as permanent
//! provenance. The `#[test]` name is UNCHANGED across the commit so
//! the regression target is stable.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::Theme;
use openapp_widget::Runtime;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_test_worker::on_main;

/// **Symptom F / Class E #23 — Theme signal writes propagate to
/// painted pixels (CONTRACT PIN — post-P3.2.2 GREEN).**
///
/// **Post-P3.2.2 state:** [`openapp_widget::Runtime::subscribe_theme`]
/// installs an effect whose body now (a) reads the latest
/// [`openapp_style::Theme`] from the signal, (b) writes
/// [`openapp_style::ComputedStyle::from_theme(&latest)`] through the
/// interior-mutable [`Rc<RefCell<ComputedStyle>>`] handle BEFORE the
/// dirty-bit flip + repaint request, and (c) flips the dirty bit +
/// requests a platform repaint. The window-background clear at
/// `runtime.rs` (the partial-repaint branch) reads
/// `ctx.theme.background` as a `Paint::Solid(Color)` to drive the
/// canvas clear. The test asserts the post-flush `Runtime.theme` value
/// through the __test-support accessor
/// [`openapp_widget::Runtime::theme_for_test`].
///
/// **Pre-P3.2.2 archaeology** is preserved in the file-level
/// `# Closes` rustdoc block above. The pre-fix test body was an AP#15
/// DIAGNOSTIC PANIC under the `ignore` attribute; reading either
/// through git blame or the historical `# Closes` block surfaces the
/// missing-seam state the panic message documented.
///
/// **Why the ignore attribute is removed:** post-P3.2.2 the test is
/// a live CONTRACT PIN. Re-ignoring it would silence the regression
/// target (P3.2.2's structural fix). The `#[test]` name is UNCHANGED
/// across the commit so external references to the regression target
/// remain stable per `docs/build/phase3.2/INDEX.md` D4 BINDING.
#[test]
fn seam_p3_2_theme_signal_propagates_to_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Stand up a per-window `Runtime` mirroring the production
            // construction path (`App::window_created` →
            // `Runtime::new(window_id)`). `WindowId::MAIN` is
            // not Copy-constructible from outside the platform crate;
            // we mint a fresh id via `from_raw(NonZeroU64::new(1))`
            // because the value is irrelevant to this test (no event
            // dispatch occurs).
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

            // Producer-side `Signal<Theme>` initially holding the
            // light theme.
            let signal: Signal<Theme> = Signal::new(Theme::light());

            // Install the subscription. The production body (post-
            // P3.2.2) registers an effect that (1) writes the cascade
            // root `ComputedStyle::from_theme(&Theme::light())` into
            // `Runtime.theme` through the interior-mutable handle,
            // (2) flips `theme_paint_dirty`, (3) calls
            // `repaint_request`. The effect's INITIAL run (at
            // registration) writes the cascade root + sets the dirty
            // bit synchronously; we consume that initial dirt so the
            // post-write assertion below proves the SIGNAL-FIRE path,
            // not the registration-fire path. The initial cascade
            // write into `Runtime.theme` is the PRE-FLIP witness
            // checked below.
            runtime.subscribe_theme(signal.clone());
            runtime.consume_theme_paint_dirty();
            assert!(
                runtime.has_theme_subscription(),
                "PRE: subscription was successfully installed (sanity check)"
            );

            // Pre-flip sanity: light theme is the producer's current
            // value; the runtime got a subscription but its
            // theme-paint-dirty flag was just consumed so it should be
            // clean.
            assert!(
                !runtime.has_pending_theme_repaint(),
                "PRE: clean post-consume (sanity check)"
            );

            // ── CONTRACT PIN (pre-flip). ──────────────────────────
            //
            // The subscription's INITIAL effect-fire (at registration
            // time) wrote `ComputedStyle::from_theme(&Theme::light())`
            // into the per-window theme cell. Without this pin a
            // future regression where the initial effect-fire writes
            // a stale value (e.g., `ComputedStyle::root_default`
            // because the effect body was reverted) would not be
            // caught by the post-flip assertion alone — the test
            // would still observe the dark theme after the signal
            // write but would miss the initial-state contract.
            let pre_flip = runtime.theme_for_test();
            // Extract `Paint::Solid` color via `if let`. The
            // non-`Solid` branch is `unreachable!(...)` — the
            // production seam (`ComputedStyle::from_theme`) produces
            // `Paint::Solid(theme.background)` unconditionally; a
            // gradient or image variant here would mean the
            // cascade-root constructor was rewritten in a non-back-
            // compat way. AP#15 DIAGNOSTIC PANIC was removed from
            // the test body in P3.2.2's atomic commit — what remains
            // is an idiomatic exhaustiveness guard.
            let pre_fill = pre_flip.fill(&runtime.app_theme_for_test());
            let pre_color = if let openapp_paint::Paint::Solid(c) = pre_fill {
                c
            } else {
                unreachable!(
                    "PRE-FLIP exhaustiveness guard — expected \
                     Paint::Solid, got {pre_fill:?}"
                )
            };
            assert_eq!(
                pre_color,
                Theme::light().background,
                "PRE-FLIP CONTRACT PIN: Runtime.theme.background \
                 carries the light theme's background after \
                 subscribe_theme's initial effect-fire writes \
                 ComputedStyle::from_theme(&Theme::light())"
            );

            // ── Band-aid-immune precondition. ─────────────────────
            // The dirty queue is drained before we write, so the
            // one-state pending-work channel starts clean (mirrors the
            // be40071 acceptance-witness precondition).
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "PRE-WRITE: SignalRuntime::has_pending() is false after a \
                 flush (clean baseline for the post-write witness)."
            );

            // ── Producer fires once. ──────────────────────────────
            signal.set(Theme::dark());

            // **Phase 4.2 one-state witness (re-points the deleted
            // `repaint_request` closure fire-count to the framework's
            // own pending-work channel).** The `Signal<Theme>` write
            // enqueues on `openapp_signals::SignalRuntime`'s dirty
            // queue, so `has_pending()` is `true` BEFORE the flush —
            // the band-aid-immune proof that the theme write reaches
            // the canonical wake path (ARCH §12.2) WITHOUT any
            // per-window repaint closure.
            assert!(
                SignalRuntime::has_pending(),
                "POST-WRITE: SignalRuntime::has_pending() is true after \
                 the Signal<Theme> write — the theme change registered \
                 on the framework's one-state pending-work channel."
            );

            SignalRuntime::flush();

            // The existing seam works: the per-window dirty bit flips
            // on signal write (closed by P3.1's SA74 closure work for
            // M7.a cross-window propagation).
            assert!(
                runtime.has_pending_theme_repaint(),
                "POST-FLIP SANITY: the subscribe_theme effect's \
                 dirty-bit flip is the EXISTING propagation seam \
                 (P3.1 SA74). If THIS assertion fails, the dirty-bit \
                 seam is broken; the cascade-completion CONTRACT PIN \
                 below is moot until that's restored."
            );

            // ── CONTRACT PIN (post-flip — P3.2.2 closure target). ─
            //
            // The signal-driven effect re-fire writes
            // `ComputedStyle::from_theme(&Theme::dark())` through
            // the interior-mutable `Rc<RefCell<ComputedStyle>>`
            // handle BEFORE the dirty-bit flip (Pitfall 1 ordering).
            // This is the load-bearing structural assertion for
            // Class E #23 closure: pre-P3.2.2 the subscribe_theme
            // body discarded the theme value (only flipped the dirty
            // bit), `Runtime::set_theme` had zero non-test callers,
            // and the per-window theme field stayed at
            // `ComputedStyle::root_default` forever. Post-P3.2.2 the
            // value tracks the latest `Signal<Theme>` write.
            //
            // Paint::Solid destructure (not assert_eq! on Paint) —
            // `openapp_paint::Paint` does not derive PartialEq
            // because gradient/image variants would require bitwise
            // stop-list equality which is out of scope.
            let post_flip = runtime.theme_for_test();
            let post_fill = post_flip.fill(&runtime.app_theme_for_test());
            let post_color = if let openapp_paint::Paint::Solid(c) = post_fill {
                c
            } else {
                unreachable!(
                    "POST-FLIP exhaustiveness guard — expected \
                     Paint::Solid(Theme::dark().background), got {post_fill:?}"
                )
            };
            assert_eq!(
                post_color,
                Theme::dark().background,
                "POST-FLIP CONTRACT PIN (Class E #23 closure): \
                 Runtime.theme.background tracks the latest \
                 Signal<Theme> value after flush. \
                 signal.set(Theme::dark()) + SignalRuntime::flush() \
                 caused the subscribe_theme effect to write \
                 ComputedStyle::from_theme(&Theme::dark()) into \
                 Runtime.theme through the Rc<RefCell<_>> handle \
                 BEFORE the dirty-bit flip. Pre-P3.2.2 this \
                 assertion would NOT reach this far — the test \
                 was ignored and panic-bodied because no \
                 production seam existed and no public observable \
                 on Runtime exposed the per-window theme field."
            );

            // Color cascade — `theme.on_background` also rides
            // through `ComputedStyle::from_theme` into
            // `Runtime.theme.color`. Pin this too so a future regression
            // where `from_theme` drops the color line surfaces here.
            assert_eq!(
                post_flip.ink(&runtime.app_theme_for_test()),
                Theme::dark().on_background,
                "POST-FLIP CONTRACT PIN: ComputedStyle::from_theme \
                 also wires theme.on_background into the cascade root's \
                 `color` field — reverting that line in `from_theme` \
                 fails this assertion."
            );
        });
    });
}
