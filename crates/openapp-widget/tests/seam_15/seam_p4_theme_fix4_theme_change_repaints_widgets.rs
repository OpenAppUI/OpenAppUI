//! **P4-theme-fix4 Sub-C — Theme cascade reactivity ship-gate (BINDING).**
//!
//! Drives a `Signal<Theme>` change in the per-window Runtime and
//! verifies the subsequent paint pass observes the new cascaded
//! `ComputedStyle`. The witness shape:
//!
//! 1. Construct `WidgetApp::new(body).theme(theme_signal)`.
//! 2. Drive `App::window_created`. The `subscribe_theme` effect fires
//!    once at install time, writing the initial theme value through
//!    the per-window cascade cell.
//! 3. Snapshot `runtime.theme_for_test().color`.
//! 4. Write a different theme through the signal +
//!    `SignalRuntime::flush()` (the effect re-fires).
//! 5. Snapshot again — value MUST differ.
//! 6. Additionally pin `runtime.has_pending_whole_window_repaint()`
//!    returns true (the dirty-bit flip witness from P3.5.8).
//!
//! # Why not a pixel-diff test
//!
//! The card spec calls out "different rendered pixels on the next
//! paint" as the witness. This test uses the cheaper observable —
//! the cascade-resolved `ComputedStyle` field — for two reasons:
//!
//! - Pixel diff requires constructing a full SkiaPainter and
//!   `HeadlessHarness`, which is heavier than the cascade-cell read.
//! - The cascade write IS the mechanism witness — if it fires, the
//!   paint body that reads `ctx.theme.*` produces different pixels by
//!   construction. The `seam_p3_2_theme_signal_propagates_to_paint.rs`
//!   established this pattern.
//!
//! # AP#18 revert-replay
//!
//! Stash the `theme_cell.borrow_mut() = ComputedStyle::from_theme(...)`
//! write inside `Runtime::subscribe_theme`'s effect closure (the
//! P3.2.2 D2-BINDING cascade-write seam). Pre-revert: snapshot-after
//! reads `Theme::dark().on_background` (NEUTRAL_SURFACE_WHITE).
//! Post-revert: snapshot-after stays at the initial light-theme
//! value — the signal write fires but the cell never receives the
//! new value.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{palette, Theme};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton main-thread worker (P1.1 thread-affinity pattern). ────

use openapp_test_worker::on_main;

struct StubWidget;

impl Renderable for StubWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for StubWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StubWidget"
    }
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L7; kind=ship-gate;
//   mechanism=`Signal<Theme>::set` → `subscribe_theme` effect re-fires
//   → `theme_cell.borrow_mut()` writes the new `ComputedStyle` →
//   `runtime.theme_for_test().color` reads the new value AND
//   `runtime.has_pending_whole_window_repaint()` returns true.
/// **AC #7 — theme signal change triggers cascade-write.** Load-bearing
/// reactivity ship-gate.
#[test]
fn theme_signal_change_triggers_cascade_write() {
    on_main(|| {
        // Start at Theme::light().
        let theme_signal = Signal::new(Theme::light());
        let body = || WidgetApp::root(StubWidget);
        let mut app = WidgetApp::new(body).theme(theme_signal.clone());

        // Drive window_created — subscribe_theme effect fires once,
        // writing Theme::light() through the cascade cell.
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("p4-theme-fix4-reactivity");
        app.window_created(WindowId::MAIN, &cfg, &main_handle);

        // Snapshot the initial cascaded value.
        let runtime = app
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime allocated post-window_created");
        let color_before = runtime.theme_for_test().ink(&runtime.app_theme_for_test());
        assert_eq!(
            color_before,
            palette::NEUTRAL_TEXT_BLACK,
            "Pre-write witness: initial cascade should resolve light theme's \
             on_background (NEUTRAL_TEXT_BLACK). Got {:?}. If this fires, the \
             initial-write arm of `subscribe_theme` did not execute at \
             effect-registration time.",
            color_before
        );

        // Consume any leftover dirty-bit from the initial install so
        // the post-write assertion measures the fresh flip.
        let runtime_mut = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime mutable accessor");
        let _ = runtime_mut.consume_theme_paint_dirty();

        // Drive the theme signal change.
        theme_signal.set(Theme::dark());
        // Flush the signal runtime so the subscribe_theme effect re-fires.
        SignalRuntime::flush();

        // Snapshot after — must differ.
        let runtime = app
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime allocated post-window_created");
        let color_after = runtime.theme_for_test().ink(&runtime.app_theme_for_test());
        let has_pending_repaint = runtime.has_pending_whole_window_repaint();

        assert_ne!(
            color_after, color_before,
            "[P4-theme-fix4 Sub-C reactivity ship-gate] Theme signal change \
             MUST flow through the `subscribe_theme` effect's cascade-write \
             seam to produce a different `theme.color` on the next read. \
             Got color_before={color_before:?} == color_after={color_after:?}. \
             AP#18 mutation target: stash the \
             `theme_cell.borrow_mut() = ComputedStyle::from_theme(...)` write \
             inside `Runtime::subscribe_theme`'s effect closure → this \
             assertion fires RED with the same-color diagnostic."
        );
        assert_eq!(
            color_after,
            palette::NEUTRAL_SURFACE_WHITE,
            "Post-write contract pin: after `signal.set(Theme::dark())` + \
             flush, the cascade-resolved color MUST be \
             NEUTRAL_SURFACE_WHITE (the dark-theme on_background). Got \
             {:?}. If this fires, the cascade applied a wrong theme or \
             ComputedStyle::from_theme is broken.",
            color_after
        );
        assert!(
            has_pending_repaint,
            "[P4-theme-fix4 Sub-C reactivity dirty-bit witness] The \
             `subscribe_theme` effect MUST flip the runtime-level \
             `whole_window_paint_dirty` flag on every theme write \
             (P3.5.8 Class E #27 contract). Got has_pending_whole_window_repaint=false. \
             If this fires, the dirty-bit flip arm in `subscribe_theme`'s \
             effect closure was stashed; the next paint pass would \
             skip the whole-window repaint and partial-repaint would \
             leave the window-clear stale."
        );
    });
}
