//! **Card A (finding S6) — Slider adopts `SliderTheme` fill / track / thumb.**
//!
//! At the pre-fix HEAD, `Slider::paint` paints its FILLED (played) track with
//! `computed.color` (the cascaded foreground). On `Theme::dark()` the cascaded
//! foreground is `Theme::dark().on_background == #FFFFFF` (WHITE) — so the
//! played portion renders white, NOT the system-blue accent a slider is meant
//! to show. But the resolved `Theme` ALREADY carries a per-slider sub-theme
//! (`Theme::dark().slider : SliderTheme`) whose `track_fill.background` resolves
//! to `palette::PRIMARY_FILL_DARK` — the real accent — and whose `track`
//! resolves to `palette::NEUTRAL_FILL_DARK`. This sub-theme is threaded onto
//! the paint path via `ctx.app_theme().slider` (mirroring the shipped button
//! precedent `ctx.app_theme().buttons.<variant>`; `Slider::paint` already reads
//! `ctx.app_theme().is_dark()` for the focus ring, so `app_theme()` is live).
//!
//! These witnesses paint a horizontal slider through a `MockPainter` with the
//! resolved app `Theme` threaded onto `ctx.app_theme` exactly as the runtime
//! does, then recover the FILLED + UNFILLED track fill colors from the two
//! captured `fill_rrect` track strips and assert:
//!
//!   * the FILLED strip is painted with `SliderTheme::<mode>().track_fill`'s
//!     resolved color (system blue) — specifically NOT white and NOT the
//!     cascaded `computed.color` the pre-fix body used; and
//!   * the UNFILLED strip is painted with `SliderTheme::<mode>().track`'s
//!     resolved color.
//!
//! Both the dark AND light arms run, so the assertion is tied to the RESOLVED
//! sub-theme value (a light slider adopts the LIGHT `track_fill`), not a
//! hard-coded dark palette anchor — a hard-coded blue would fail the "not
//! white" clause on dark yet the light arm proves the adoption tracks the
//! resolved theme.
//!
//! # AP#18 revert-replay
//!
//! Reverting the paint-body adoption (restoring `accent = computed.color` for
//! the filled strip / `surface = solid_of(computed.background)…` for the
//! unfilled strip) drives every arm here RED again: on dark the filled strip
//! goes back to WHITE (`≠` system blue) and the unfilled strip to the backdrop
//! `#1E1E1E` (`≠` `NEUTRAL_FILL_DARK`).
//!
//! (The thumb also adopts `SliderTheme::<mode>().thumb` per the card, but the
//! thumb is a `fill_circle` the `MockPainter` records WITHOUT its paint —
//! `PaintCall::Other` — so the thumb color is not witnessable at this layer;
//! only the two `fill_rrect` track strips carry an observable paint.)

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{PaintCtx, WidgetArena, WidgetId};
use openapp_widgets::{Orientation, Slider};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: f32 = 240.0;
const SURFACE_H: f32 = 32.0;
/// The track strips are `TRACK_THICKNESS`-tall `fill_rrect`s (`slider.rs`
/// `const TRACK_THICKNESS: f32 = 4.0`); the thumb circle + focus ring are
/// excluded by this thickness match.
const TRACK_THICKNESS: f32 = 4.0;

/// Prime the process-global `AccessibilityPreferences::signal()` inside
/// a deliberately-leaked `SignalScope` so its cached thread-local handle's
/// owning scope never drops — `Slider::paint` reads
/// `AccessibilityPreferences::signal().get()`. Mirrors the
/// `slider_paint_drag_geometry_agreement.rs` helper.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

fn surface_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W,
            height: SURFACE_H,
        },
    }
}

/// Extract the solid color of a `SliderTheme` sub-style's background, panicking
/// if it is absent / non-solid (the default sub-themes carry solid fills — this
/// keeps the expectation honest if that ever changes).
fn expect_solid(bg: &Option<Paint>) -> Color {
    match bg {
        Some(Paint::Solid(c)) => *c,
        other => panic!("expected a solid SliderTheme background paint, got {other:?}"),
    }
}

/// The FILLED (narrower) + UNFILLED (wider) horizontal track fill colors
/// recovered from a slider paint capture. `Slider::paint` (Horizontal) emits
/// exactly two `TRACK_THICKNESS`-tall `fill_rrect`s sharing the inset track
/// left edge: the FULL unfilled strip (`width = track_len`) then the FILLED
/// strip (`width = frac * track_len`). At `frac = 0.5` the filled strip is
/// strictly narrower, so width discriminates the two regardless of color.
struct TrackFills {
    filled: Color,
    unfilled: Color,
}

fn recover_track_fills(mock: &MockPainter) -> TrackFills {
    let strips: Vec<(Rect, Paint)> = mock
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect { rect, paint, .. } => Some((*rect, paint.clone())),
            _ => None,
        })
        .filter(|(r, _)| (r.size.height - TRACK_THICKNESS).abs() < 1e-3)
        .collect();
    assert_eq!(
        strips.len(),
        2,
        "expected exactly two {TRACK_THICKNESS}px-tall track strips \
         (unfilled + filled); got {strips:?}"
    );
    let (full, filled) = if strips[0].0.size.width >= strips[1].0.size.width {
        (&strips[0], &strips[1])
    } else {
        (&strips[1], &strips[0])
    };
    assert!(
        (full.0.origin.x - filled.0.origin.x).abs() < 1e-3,
        "the unfilled + filled strips must share the inset track left edge: \
         {full:?} vs {filled:?}"
    );
    let filled_c =
        paint_solid_color(&filled.1).expect("the filled track strip must be a solid paint");
    let unfilled_c =
        paint_solid_color(&full.1).expect("the unfilled track strip must be a solid paint");
    TrackFills {
        filled: filled_c,
        unfilled: unfilled_c,
    }
}

/// Paint a mid-value horizontal slider with `theme` threaded onto
/// `ctx.app_theme` exactly as the runtime does, and recover the track fills.
/// The `ctx.theme` cascade root is `ComputedStyle::from_theme(theme)` — the
/// same resolved `ComputedStyle` the runtime derives — so the pre-fix body's
/// `computed.color` matches production for this mode (white on dark).
fn paint_track_fills(theme: &Theme) -> (TrackFills, Color) {
    let bounds = surface_bounds();
    // Continuous slider seeded at the exact midpoint so the filled strip is a
    // non-degenerate 0.5 of the track (strictly narrower than the unfilled
    // strip, and away from either clamp end).
    let value = Signal::<f32>::new(50.0);
    let slider = Slider::new(value)
        .range(0.0, 100.0)
        .orientation(Orientation::Horizontal);

    let root = ComputedStyle::from_theme(theme);
    // The cascaded foreground the PRE-FIX body used for the filled strip — the
    // color the fix must move AWAY from.
    let prefs = openapp_style::AccessibilityPreferences::signal().get();
    let computed =
        openapp_style::cascade_with_accessibility(&root, &openapp_style::Style::default(), prefs);
    let pre_fix_accent = computed.ink(theme);

    let mut painter = MockPainter::new();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            root,
            1.0,
            widget_id,
            &arena,
        );
        // Thread the RESOLVED `Theme` onto `ctx.app_theme` exactly as the
        // runtime does at `Runtime::subscribe_theme` — the channel
        // `Slider::paint` reads via `ctx.app_theme().slider`.
        ctx = ctx.with_app_theme(Rc::new(theme.clone()));
        openapp_widgets_testkit::refresh_widget_geometry(&slider, bounds);
        openapp_widgets_testkit::paint_node(&mut ctx, &slider, bounds);
    }
    (recover_track_fills(&painter), pre_fix_accent)
}

// ─────────────────────────────────────────────────────────────────────────
// RED (primary) — on `Theme::dark()`, the FILLED track adopts
//   `SliderTheme::dark().track_fill` (system blue), NOT white / the cascaded
//   foreground the pre-fix body painted.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn dark_filled_track_adopts_slider_theme_track_fill() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let (fills, pre_fix_accent) = paint_track_fills(&Theme::dark());
                let expected = expect_solid(&Some(openapp_paint::Paint::Solid(
                    openapp_style::palette::PRIMARY_FILL_DARK,
                )));

                assert_eq!(
                    fills.filled, expected,
                    "the FILLED (played) track on Theme::dark() must adopt \
                     SliderTheme::dark().track_fill's resolved color \
                     (system blue {expected:?}); got {:?}.",
                    fills.filled
                );
                // The specific defect: the pre-fix body painted the cascaded
                // foreground, which on dark is WHITE.
                assert_ne!(
                    fills.filled,
                    Color::rgb(0xFF, 0xFF, 0xFF),
                    "the filled track must NOT be white — that is the S6 defect \
                     (computed.color == Theme::dark().on_background)."
                );
                assert_ne!(
                    fills.filled, pre_fix_accent,
                    "the filled track must NOT be the cascaded computed.color \
                     ({pre_fix_accent:?}) the pre-fix body used."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// RED (secondary) — on `Theme::dark()`, the UNFILLED track adopts
//   `SliderTheme::dark().track` (a distinct dark grey), NOT the cascaded
//   backdrop the pre-fix `solid_of(computed.background)` path used.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn dark_unfilled_track_adopts_slider_theme_track() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let (fills, _) = paint_track_fills(&Theme::dark());
                let expected = expect_solid(&Some(openapp_paint::Paint::Solid(
                    openapp_style::palette::NEUTRAL_FILL_DARK,
                )));
                assert_eq!(
                    fills.unfilled, expected,
                    "the UNFILLED track on Theme::dark() must adopt \
                     SliderTheme::dark().track's resolved color ({expected:?}); \
                     got {:?}.",
                    fills.unfilled
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Theme-tracking arm — on `Theme::light()`, the FILLED track adopts the LIGHT
//   `track_fill`. Proves the adoption reads the RESOLVED sub-theme (not a
//   hard-coded dark anchor): a dark-hardcode would mis-color the light slider.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn light_filled_track_adopts_slider_theme_track_fill() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let (fills, _) = paint_track_fills(&Theme::light());
                let expected = expect_solid(&Some(openapp_paint::Paint::Solid(
                    openapp_style::palette::PRIMARY_FILL_LIGHT,
                )));
                assert_eq!(
                    fills.filled, expected,
                    "the FILLED track on Theme::light() must adopt \
                     SliderTheme::light().track_fill's resolved color \
                     ({expected:?}); got {:?}.",
                    fills.filled
                );
                // Sanity: the two modes resolve to DIFFERENT fills, so this arm
                // genuinely exercises theme-tracking (not the dark value).
                let dark = expect_solid(&Some(openapp_paint::Paint::Solid(
                    openapp_style::palette::PRIMARY_FILL_DARK,
                )));
                assert_ne!(
                    expected, dark,
                    "precondition: light vs dark track_fill must differ so the \
                     theme-tracking arm is meaningful."
                );
            });
        });
    });
}
