//! **P3.1 — `WidgetApp::appearance()` one-line convenience proof.**
//!
//! Asserts that `WidgetApp::new(body).appearance(openapp_widget::Appearance::Auto)` actually
//! installs a theme signal on the orchestrator (closing the AP#11
//! "shipped-but-unwired" failure mode for `Theme::system_signal`).
//!
//! **Producer:** the one-line builder call
//! `WidgetApp::new(body).appearance(openapp_widget::Appearance::Auto)`.
//!
//! **Consumer:** the orchestrator's `theme_signal: Option<Signal<Theme>>`
//! field, observable via the __test-support gated
//! `WidgetApp::has_theme()` accessor.
//!
//! **Production code cited (BINDING per AP#11):**
//!
//! - `crates/openapp-widget/src/app.rs` (`WidgetApp::appearance`)
//!   — the one-liner: `self.theme(Theme::system_signal())`.
//! - `crates/openapp-widget/src/app.rs` (`WidgetApp::theme`) — the
//!   builder that installs the signal + subscribes already-allocated
//!   runtimes.
//! - `crates/openapp-style/src/theme.rs` (`Theme::system_signal`) —
//!   constructs the signal + (on macOS) installs the appearance
//!   observer via `platform_bridge`.
//!
//! **Mutation-resistance witness (AP#9 BINDING).** Reverting
//! `WidgetApp::appearance`'s body to `self` (no
//! `theme(Theme::system_signal())` call) FAILS RED this test
//! because `has_theme()` returns false post-construction.
//! Reverting `WidgetApp::theme`'s body to `self` (no
//! `self.theme_signal = Some(signal)` assignment) ALSO FAILS RED
//! for the same reason.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton worker. Same shape as multi_window_handle_open.rs. ─────

use openapp_test_worker::on_main;

// ── Stub widget. No children, no signals. ────────────────────────────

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

/// **AC #4 — `app().appearance(openapp_widget::Appearance::Auto)` one-line convenience.**
///
/// Constructs `WidgetApp::new(body).appearance(openapp_widget::Appearance::Auto)` and
/// asserts `has_theme()` returns true post-construction.
#[test]
fn seam_widgetapp_follow_system_theme_one_line() {
    on_main(|| {
        let body = || WidgetApp::root(StubWidget);
        let app = WidgetApp::new(body).appearance(openapp_widget::Appearance::Auto);

        assert!(
            app.has_theme(),
            "WidgetApp::new(body).appearance(openapp_widget::Appearance::Auto) MUST install a \
             theme signal on the orchestrator (AP#11 production-caller \
             cite for Theme::system_signal). Mutation target: revert \
             `follow_system_theme` to `self` (no `theme(...)` call) — \
             this assertion FAILS RED."
        );
    });
}

/// **AC #4 sibling — `WidgetApp::theme(Signal<Theme>)` explicit builder.**
///
/// The card's spec lists both `theme(signal)` and `follow_system_theme()`
/// as production builders. The explicit form lets the user construct
/// their own theme signal (e.g., from `theme_from_path("theme.toml")`
/// in P3.10). This test pins the explicit-builder path.
#[test]
fn seam_widgetapp_theme_explicit_builder() {
    on_main(|| {
        use openapp_signals::Signal;
        use openapp_style::Theme;

        let body = || WidgetApp::root(StubWidget);
        let custom_signal: Signal<Theme> = Signal::new(Theme::light());
        let app = WidgetApp::new(body).theme(custom_signal);

        assert!(
            app.has_theme(),
            "WidgetApp::new(body).theme(custom_signal) MUST install the \
             signal on the orchestrator. Mutation target: revert \
             `WidgetApp::theme` to a no-op self return — this assertion \
             FAILS RED."
        );
    });
}
