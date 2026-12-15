//! Behavioral witness — the `Dialog` / `ModalDialog` / `FormDialog` card
//! chrome casts a REAL Gaussian drop shadow via `Painter::draw_shadow` (the
//! same blurred primitive `Container::shadow` uses), sourced from the
//! themeable `Theme.dialog.base.shadow` slot — NOT the pre-fix hard-edged
//! `fill_rrect` band.
//!
//! # What it proves (band-aid-immune observables, AP#15)
//!
//! A `Dialog` is mounted as a `Runtime` root and a genuine
//! `Runtime::paint(&mut MockPainter)` pass is captured. The chrome helper
//! `paint_card_chrome_around` paints the shadow through `draw_shadow`
//! (recorded as `PaintCall::DrawShadow`), so:
//!
//! 1. **Default** — a `DrawShadow` is recorded carrying the framework default
//!    (`palette::DIALOG_SHADOW_SOFT`: non-zero blur + non-zero alpha), and NO
//!    non-opaque `fill_rrect` band appears (the pre-fix flat slab is gone).
//! 2. **Themeable** — injecting a custom `Theme.dialog.base.shadow` through the
//!    production `Runtime::subscribe_theme` seam makes the recorded
//!    `DrawShadow` carry that exact custom shadow (blur + color).
//! 3. **Opt-out** — `Some(Shadow::NONE)` (zero alpha) records NO `DrawShadow`
//!    (skipped for zero rasterizer cost) — the shadow is disable-able.
//!
//! # AP#18 (revert-replay)
//!
//! Reverting the chrome helper's Layer A back to
//! `fill_rrect(shadow_rect, .., Paint::Solid(DEFAULT_SHADOW_COLOR))` records a
//! `FillRrect` instead of a `DrawShadow` → witness 1's `DrawShadow` search
//! fails RED, and witness 2's themeability is lost (the hard band read a
//! hardcoded color, not `dialog.base.shadow`).
//!
//! Runtime `subscribe_theme` + singleton-worker harness mirrored verbatim from
//! `behav_p57_custom_dialog_theme_recolors_dialog.rs`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Painter, Shadow};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{palette, Theme};
use openapp_widget::Runtime;
use openapp_widgets::{dialog, Dialog};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────────

use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// A minimal `Widget` leaf for the dialog body — paints nothing, so the only
/// paint ops recorded are the dialog's own card chrome.
struct EmptyLeaf;

impl openapp_widget::Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

/// Mount a non-modal `Dialog` under `theme`, run a real `Runtime::paint` pass
/// into a `MockPainter`, and return every recorded [`PaintCall`].
fn paint_dialog_calls(theme: Theme) -> Vec<PaintCall> {
    on_main(move || {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(71).unwrap()));
        let dlg: Dialog = runtime.scope_run(|| dialog(EmptyLeaf));

        let (root_id, _h) = runtime.arena_mut().insert(Box::new(dlg));
        runtime.set_root(root_id);

        let theme_signal: Signal<Theme> = Signal::new(theme);
        runtime.subscribe_theme(theme_signal);
        SignalRuntime::flush();

        runtime.layout(VIEWPORT);

        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let calls = painter.calls.clone();

        drop(runtime);
        SignalRuntime::flush();
        calls
    })
}

fn recorded_shadow(calls: &[PaintCall]) -> Option<Shadow> {
    calls.iter().find_map(|c| match c {
        PaintCall::DrawShadow { shadow } => Some(*shadow),
        _ => None,
    })
}

/// Witness 1 — the DEFAULT dialog casts a real blurred `draw_shadow`, and the
/// pre-fix hard `fill_rrect` shadow band is gone.
#[test]
fn dialog_casts_real_blurred_draw_shadow_by_default() {
    let calls = paint_dialog_calls(Theme::light());

    let shadow = recorded_shadow(&calls).unwrap_or_else(|| {
        panic!(
            "expected a PaintCall::DrawShadow from the Dialog card chrome (the \
             real blurred drop shadow); recorded calls = {calls:?}"
        )
    });

    // The default shadow is the framework soft shadow: a genuine Gaussian blur
    // with visible ink. A revert to the flat `fill_rrect` band records no
    // DrawShadow at all (the `unwrap` above panics).
    assert_eq!(
        shadow,
        palette::DIALOG_SHADOW_SOFT,
        "the default Dialog shadow must be palette::DIALOG_SHADOW_SOFT"
    );
    assert!(
        shadow.blur > 0.0,
        "the dialog drop shadow must have a non-zero Gaussian blur (got {}) — \
         a hard-edged band is the pre-fix defect",
        shadow.blur
    );
    assert!(
        shadow.color.a() != 0,
        "the dialog drop shadow must have visible (non-zero alpha) ink"
    );

    // No non-opaque `fill_rrect` band: the ONLY rounded-rect fills are opaque
    // (the card surface). The pre-fix code painted a 25%-alpha `fill_rrect`
    // shadow band — its absence proves the hard slab is gone.
    let non_opaque_rrect = calls.iter().any(|c| {
        matches!(
            c,
            PaintCall::FillRrect { paint: openapp_paint::Paint::Solid(col), .. }
                if col.a() != 0xFF
        )
    });
    assert!(
        !non_opaque_rrect,
        "no non-opaque fill_rrect shadow band should remain (the hard slab is \
         replaced by draw_shadow); recorded calls = {calls:?}"
    );
}

/// Witness 2 — a custom `Theme.dialog.base.shadow` flows through to the
/// recorded `draw_shadow` (themeability).
#[test]
fn custom_theme_shadow_recolors_and_reshapes_dialog_shadow() {
    // A custom shadow distinct on EVERY field from the default.
    let custom = Shadow::new(
        Point::new(3.0, 17.0),
        41.0,
        Color::rgba(0x00, 0x80, 0x40, 0xC0),
    )
    .with_spread(2.0);
    assert_ne!(
        custom,
        palette::DIALOG_SHADOW_SOFT,
        "test-setup invariant: the custom shadow must differ from the default"
    );

    let mut theme = Theme::light();
    theme.elevation.dialog = custom; // CARD B1: dialog shadow reads the elevation token

    let calls = paint_dialog_calls(theme);
    let shadow = recorded_shadow(&calls).expect("a themed Dialog must still record a DrawShadow");

    assert_eq!(
        shadow, custom,
        "the recorded dialog shadow must be the injected custom \
         Theme.dialog.base.shadow (color + offset + blur + spread), proving the \
         shadow reads ctx.app_theme().dialog.base.shadow. Got {shadow:?}"
    );
}

/// Witness 3 — `Some(Shadow::NONE)` (zero-alpha) disables the shadow entirely.
#[test]
fn shadow_none_theme_slot_disables_dialog_shadow() {
    let mut theme = Theme::light();
    theme.elevation.dialog = Shadow::NONE; // CARD B1: elevation token

    let calls = paint_dialog_calls(theme);

    assert!(
        recorded_shadow(&calls).is_none(),
        "Some(Shadow::NONE) must skip the draw_shadow call (zero rasterizer \
         cost); recorded calls = {calls:?}"
    );
}
