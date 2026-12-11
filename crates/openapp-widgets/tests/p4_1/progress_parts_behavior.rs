//! **progress-parts — the part builders of ProgressBar / ProgressSpinner /
//! RangeSlider / Dial reach the paint, one part at a time.**
//!
//! `docs/build/style-axes/progress-parts.md`. Recorded-op witnesses (the
//! MockPainter records every fill / stroke with its paint), pinning the PARTS
//! invariants rather than absolute geometry:
//!
//! 1. **isolation** — a part override moves THAT part's ops and leaves the
//!    sibling parts' ops put;
//! 2. **identity** — an all-unset part on every slot records the exact op
//!    stream of no part call (an unset part keeps today's pixels);
//! 3. **reactive** — a part bound to a `Signal` repaints with the new value
//!    (the resolve is a live read, not a construction-time snapshot);
//! 4. **defaults** — the unset fill / arc / indicator still follows its role
//!    (the cascaded accent), and the progress TRACK still derives from the
//!    resolved fill while its own part is unset.
//!
//! AP#18: routing any widget's paint around its part (painting the token
//! default directly) re-REDs its isolation + reactive arms.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_signals::Signal;
use openapp_style::{Border, Theme};
use openapp_widget::{RingStyle, SurfaceStyle, Widget};
use openapp_widgets::{Dial, ProgressBar, ProgressSpinner, RangeSlider};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter, PaintCall};

const BAR: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 200.0,
        height: 40.0,
    },
};
const SQUARE: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};

const X: Color = Color::rgb(0xC0, 0x11, 0xEE);
const Y: Color = Color::rgb(0x11, 0xAA, 0x33);

/// `(rect, radius, color)` of every solid `FillRrect`, in paint order.
fn rrects(p: &MockPainter) -> Vec<(Rect, f32, Color)> {
    p.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect {
                rect,
                radius,
                paint: Paint::Solid(color),
            } => Some((*rect, *radius, *color)),
            _ => None,
        })
        .collect()
}

/// `(color, stroke width)` of every solid `StrokePath`, in paint order.
fn strokes(p: &MockPainter) -> Vec<(Color, f32)> {
    p.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::StrokePath {
                paint: Paint::Solid(color),
                stroke,
                ..
            } => Some((*color, stroke.width)),
            _ => None,
        })
        .collect()
}

fn stroke_rrect_colors(p: &MockPainter) -> Vec<Color> {
    p.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::StrokeRrect {
                paint: Paint::Solid(color),
                ..
            } => Some(*color),
            _ => None,
        })
        .collect()
}

fn ops(p: &MockPainter) -> String {
    format!("{:?}", p.calls)
}

fn rgb(c: Color) -> (u8, u8, u8) {
    (c.r(), c.g(), c.b())
}

/// Paint under an explicit cascade root + resolved theme (the accent arms).
fn paint_themed(w: &dyn Widget, bounds: Rect, theme: &Theme) -> MockPainter {
    let mut painter = MockPainter::new();
    let fixture = openapp_widgets_testkit::PaintFixture::new(theme);
    openapp_widgets_testkit::paint_prepared_fixture((w, bounds, &fixture), &mut painter);
    painter
}

fn solid(c: Color) -> SurfaceStyle {
    SurfaceStyle::new().background(Paint::Solid(c))
}

// ─── ProgressBar ─────────────────────────────────────────────────────────

fn bar() -> ProgressBar {
    ProgressBar::new(Signal::new(0.5_f32)).bar_height(8.0)
}

#[test]
fn bar_fill_part_recolors_the_fill_and_the_derived_track_follows() {
    on_main(|| {
        let base = rrects(&paint_into_mock(&bar(), BAR));
        let got = rrects(&paint_into_mock(&bar().fill_style(solid(X)), BAR));
        assert_eq!(base.len(), 2, "track + fill: {base:?}");
        let (track, fill) = (got[0], got[1]);
        assert_eq!(fill.2, X, "the fill part paints the fill");
        assert_eq!(
            rgb(track.2),
            rgb(X),
            "an unset track derives from the resolved fill"
        );
        assert!(track.2.a() < X.a(), "…at a whisper of its alpha: {track:?}");
        assert_eq!(
            (track.0, fill.0),
            (base[0].0, base[1].0),
            "geometry unchanged"
        );
    });
}

#[test]
fn bar_track_part_decouples_the_track_from_the_fill() {
    on_main(|| {
        let base = rrects(&paint_into_mock(&bar(), BAR));
        let got = rrects(&paint_into_mock(&bar().track_style(solid(Y)), BAR));
        assert_eq!(got[0].2, Y, "the track part paints the track");
        assert_eq!(got[1], base[1], "the fill is untouched by the track part");
    });
}

#[test]
fn bar_part_radius_overrides_the_pill_per_part() {
    on_main(|| {
        let base = rrects(&paint_into_mock(&bar(), BAR));
        let got = rrects(&paint_into_mock(
            &bar().fill_style(SurfaceStyle::new().corner_radius(0.0)),
            BAR,
        ));
        assert_eq!(
            got[1].1, 0.0,
            "the fill part's corner_radius replaces the pill"
        );
        assert_eq!(got[0].1, base[0].1, "the track keeps its pill");
    });
}

#[test]
fn bar_unset_parts_are_the_identity() {
    on_main(|| {
        let base = ops(&paint_into_mock(&bar(), BAR));
        let unset = ops(&paint_into_mock(
            &bar()
                .track_style(SurfaceStyle::new())
                .fill_style(SurfaceStyle::new()),
            BAR,
        ));
        assert_eq!(base, unset);
        let busy_bar = || {
            ProgressBar::new(Signal::new(openapp_widgets::Progress::Indeterminate)).bar_height(8.0)
        };
        let busy = ops(&paint_into_mock(&busy_bar(), BAR));
        let busy_unset = ops(&paint_into_mock(
            &busy_bar().fill_style(SurfaceStyle::new()),
            BAR,
        ));
        assert_eq!(busy, busy_unset);
    });
}

#[test]
fn bar_fill_part_signal_repaints() {
    on_main(|| {
        let fill = Signal::new(Paint::Solid(X));
        let w = bar().fill_style(SurfaceStyle::new().background(fill.clone()));
        assert_eq!(rrects(&paint_into_mock(&w, BAR))[1].2, X);
        fill.set(Paint::Solid(Y));
        assert_eq!(rrects(&paint_into_mock(&w, BAR))[1].2, Y);
    });
}

#[test]
fn bar_fill_default_follows_the_derived_indicator_role() {
    on_main(|| {
        let mut t = Theme::light();
        t.primary = X;
        let got = rrects(&paint_themed(&bar(), BAR, &t));
        assert_eq!(
            got[1].2,
            openapp_style::defaults::indicator(&t),
            "an unset fill is the derived indicator role"
        );
    });
}

// ─── ProgressSpinner ─────────────────────────────────────────────────────

fn spinner() -> ProgressSpinner {
    ProgressSpinner::new().size(40.0)
}

/// An unset track derives from the resolved arc through one contrast-preserving
/// token; thickness follows.
#[test]
fn spinner_arc_part_sets_color_and_thickness_and_the_track_follows_the_indicator() {
    on_main(|| {
        let got = strokes(&paint_into_mock(
            &spinner().arc_style(RingStyle::new().color(X).thickness(5.0)),
            SQUARE,
        ));
        assert_eq!(got.len(), 2, "track ring + arc: {got:?}");
        let (track, arc) = (got[0], got[1]);
        assert_eq!(arc, (X, 5.0), "the arc part sets color + thickness");
        assert_eq!(
            track.0,
            openapp_style::defaults::track(X, &openapp_style::Theme::light()),
            "an unset track derives from the resolved indicator"
        );
        assert_eq!(track.1, 5.0, "…at the arc thickness");
    });
}

#[test]
fn spinner_track_part_decouples_the_ring() {
    on_main(|| {
        let base = strokes(&paint_into_mock(&spinner(), SQUARE));
        let got = strokes(&paint_into_mock(
            &spinner().track_style(RingStyle::new().color(Y).thickness(2.0)),
            SQUARE,
        ));
        assert_eq!(got[0], (Y, 2.0), "the track part sets the ring");
        assert_eq!(got[1], base[1], "the arc is untouched by the track part");
    });
}

#[test]
fn spinner_unset_parts_are_the_identity() {
    on_main(|| {
        // The arc's PATH rotates with the clock between two instances (and a
        // path's debug form carries a per-object id), so the identity compares
        // every stroke's paint + width — the ring's radius derives from the
        // width alone.
        let base = paint_into_mock(&spinner(), SQUARE);
        let unset = paint_into_mock(
            &spinner()
                .arc_style(RingStyle::new())
                .track_style(RingStyle::new()),
            SQUARE,
        );
        assert_eq!(strokes(&base), strokes(&unset));
        assert_eq!(strokes(&base).len(), 2);
    });
}

#[test]
fn spinner_arc_color_signal_repaints() {
    on_main(|| {
        let color = Signal::new(X);
        let w = spinner().arc_style(RingStyle::new().color(color.clone()));
        assert_eq!(strokes(&paint_into_mock(&w, SQUARE))[1].0, X);
        color.set(Y);
        assert_eq!(strokes(&paint_into_mock(&w, SQUARE))[1].0, Y);
    });
}

// ─── RangeSlider ─────────────────────────────────────────────────────────

fn range() -> RangeSlider {
    RangeSlider::new(Signal::new((0.25_f32, 0.75_f32)))
}

#[test]
fn range_track_and_fill_parts_are_isolated() {
    on_main(|| {
        let base = rrects(&paint_into_mock(&range(), BAR));
        assert_eq!(
            base.len(),
            4,
            "track + between + two primary thumbs: {base:?}"
        );
        let track = rrects(&paint_into_mock(&range().track_style(solid(X)), BAR));
        assert_eq!(track[0].2, X);
        assert_eq!(
            track[1..],
            base[1..],
            "span and both thumbs are untouched by the track part"
        );
        let fill = rrects(&paint_into_mock(&range().track_fill_style(solid(Y)), BAR));
        assert_eq!(fill[1].2, Y);
        assert_eq!(fill[0], base[0], "the track is untouched by the fill part");
        assert_eq!(
            fill[2..],
            base[2..],
            "both thumbs are untouched by the fill part"
        );
    });
}

#[test]
fn range_thumb_part_reaches_both_thumbs_only() {
    on_main(|| {
        let ring = Border::solid(1.5, X);
        let base = paint_into_mock(&range(), BAR);
        let got = paint_into_mock(&range().thumb_style(SurfaceStyle::new().border(ring)), BAR);
        assert_eq!(
            stroke_rrect_colors(&got)
                .iter()
                .filter(|c| **c == X)
                .count(),
            2,
            "one border per thumb (both share the part)"
        );
        assert_eq!(rrects(&got), rrects(&base), "the track parts are untouched");
    });
}

#[test]
fn range_unset_parts_are_the_identity() {
    on_main(|| {
        let base = ops(&paint_into_mock(&range(), BAR));
        let unset = ops(&paint_into_mock(
            &range()
                .track_style(SurfaceStyle::new())
                .track_fill_style(SurfaceStyle::new())
                .thumb_style(SurfaceStyle::new()),
            BAR,
        ));
        assert_eq!(base, unset);
    });
}

#[test]
fn range_fill_part_signal_repaints() {
    on_main(|| {
        let fill = Signal::new(Paint::Solid(X));
        let w = range().track_fill_style(SurfaceStyle::new().background(fill.clone()));
        assert_eq!(rrects(&paint_into_mock(&w, BAR))[1].2, X);
        fill.set(Paint::Solid(Y));
        assert_eq!(rrects(&paint_into_mock(&w, BAR))[1].2, Y);
    });
}

// ─── Dial ────────────────────────────────────────────────────────────────

fn dial() -> Dial {
    Dial::new(Signal::new(0.5_f32))
}

#[test]
fn dial_track_and_indicator_parts_are_isolated() {
    on_main(|| {
        let base = rrects(&paint_into_mock(&dial(), SQUARE));
        assert!(base.len() > 2, "blade dots + indicator: {base:?}");
        let (blades, indicator) = base.split_at(base.len() - 1);
        let track = rrects(&paint_into_mock(&dial().track_style(solid(X)), SQUARE));
        assert!(
            track[..blades.len()].iter().all(|b| b.2 == X),
            "every blade dot is the track part"
        );
        assert_eq!(
            track[blades.len()],
            indicator[0],
            "the indicator is untouched"
        );
        let ind = rrects(&paint_into_mock(&dial().indicator_style(solid(Y)), SQUARE));
        assert_eq!(ind[blades.len()].2, Y);
        assert_eq!(&ind[..blades.len()], blades, "the blades are untouched");
    });
}

#[test]
fn dial_unset_parts_are_the_identity() {
    on_main(|| {
        let base = ops(&paint_into_mock(&dial(), SQUARE));
        let unset = ops(&paint_into_mock(
            &dial()
                .track_style(SurfaceStyle::new())
                .indicator_style(SurfaceStyle::new()),
            SQUARE,
        ));
        assert_eq!(base, unset);
    });
}

#[test]
fn dial_indicator_default_follows_the_brand_accent() {
    on_main(|| {
        let mut t = Theme::light();
        t.primary = X;
        let got = rrects(&paint_themed(&dial(), SQUARE, &t));
        assert_eq!(
            got.last().unwrap().2,
            X,
            "an unset indicator is the `primary` accent"
        );
    });
}

#[test]
fn dial_indicator_signal_repaints() {
    on_main(|| {
        let fill = Signal::new(Paint::Solid(X));
        let w = dial().indicator_style(SurfaceStyle::new().background(fill.clone()));
        assert_eq!(rrects(&paint_into_mock(&w, SQUARE)).last().unwrap().2, X);
        fill.set(Paint::Solid(Y));
        assert_eq!(rrects(&paint_into_mock(&w, SQUARE)).last().unwrap().2, Y);
    });
}
