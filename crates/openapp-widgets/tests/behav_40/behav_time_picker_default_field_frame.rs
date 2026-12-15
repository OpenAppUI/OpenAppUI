//! **Card C6 — `TimePicker` default field frame.** RED at HEAD -> GREEN with
//! this card.
//!
//! # The defect
//!
//! `TimePicker::paint` (`crates/openapp-widgets/src/time_picker.rs`) draws ONLY
//! the per-segment glyphs (`draw_segment` -> `ctx.painter.draw_paragraph`). It
//! never fills a background nor strokes a border, so a default `time_picker(..)`
//! renders as two naked numbers floating on the page — it does not read as an
//! editable FIELD the way its own family members do:
//!
//! - `NumberField` — `fill_rrect(bounds, 4.0, bg)` + `stroke_rrect(bounds, 4.0,
//!   outline)` (`src/number/mod.rs`).
//! - `ComboBox` — `fill_rrect(input_rect, 4.0, ctx.app_theme().surface)` + a border
//!   (since rule-stragglers: `defaults::border`, the silhouette ink).
//! - `DatePicker` — `fill_rrect(trigger_rect, TRIGGER_RADIUS /* 4.0 */,
//!   ctx.app_theme().surface)` + a hairline border (`src/date_picker.rs`).
//!
//! `DateTimePicker` composes `DatePicker | TimePicker` side by side and paints
//! NO chrome of its own, so today the composite renders a framed left half next
//! to an unframed right half. Framing `TimePicker` is what makes that composite
//! self-consistent (and is why NO `.frameless()` wiring is needed there — there
//! is no host frame to double up with).
//!
//! # Band-aid-immune observable (AP#15)
//!
//! These tests read the GENUINE production paint op-stream through
//! [`MockPainter`], not a flag or a return code:
//!
//! - The DEFAULT arm asserts the recorded stream contains BOTH a
//!   `PaintCall::FillRrect` AND a `PaintCall::StrokeRrect` whose rect is the
//!   widget's own `bounds` and whose radius is the family's `4.0` — and that the
//!   fill paint is the LIVE `ctx.app_theme().surface` (a hard-coded literal would fail
//!   the `Theme::light()` vs `Theme::dark()` cross-check arm).
//! - The ORDER arm asserts the frame is emitted BEFORE the first segment glyph,
//!   so a frame painted over the digits cannot green this.
//! - The DISABLED arm asserts the border ink dims with the control (it carries
//!   the same 0.5 disabled wash the segments use) — a fixed border cannot
//!   green it.
//! - The OPT-OUT arm asserts `.frameless()` emits NO frame op on `bounds` at
//!   all, while STILL painting the segment glyphs.
//!
//! # AP#18 revert-replay
//!
//! Deleting the `fill_rrect`/`stroke_rrect` emission from `TimePicker::paint`
//! drops both ops from the stream -> the DEFAULT arm re-REDs on
//! "must fill a field background".
//!
//! DO NOT delete. DO NOT `#[ignore]`.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widgets::{time_picker, Time, TimePicker};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A surface comfortably fitting a two-segment field-selector row (the
// widget's own INTRINSIC_W x INTRINSIC_H).
const SURFACE_W: f32 = 132.0;
const SURFACE_H: f32 = 28.0;

/// The family corner radius: `NumberField`, `ComboBox` and `DatePicker` all
/// round their field chrome at `4.0` logical px.
const FIELD_RADIUS: f32 = 4.0;

fn surface_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(6.0, 4.0),
        size: Size {
            width: SURFACE_W,
            height: SURFACE_H,
        },
    }
}

/// Paint `w` at `bounds` into a fresh [`MockPainter`] with BOTH theme channels
/// derived from `theme` (`openapp_widgets_testkit::themed_paint_ctx`), so the
/// `surface` role is the live palette surface.
fn paint_into_mock_themed(
    w: &dyn openapp_widget::Widget,
    bounds: Rect,
    theme: &Theme,
) -> MockPainter {
    let mut painter = MockPainter::new();
    // Card w5-116: the geometry pass the runtime runs before every paint (the
    // picker's segments are the locale's time fields, laid out there).
    openapp_widgets_testkit::refresh_widget_geometry(w, bounds);
    // Card w3-05: the arena carries the DISABLED bit the runtime produces from
    // the picker's `.disabled(..)` input (paint no longer writes it).
    let (arena, widget_id) = openapp_widgets_testkit::detached_arena(w);
    // Preparation consumes the same live theme, allocation and pseudo state as paint.
    let style = openapp_style::ComputedStyle::from_theme(theme);
    openapp_widget::GeometryCtx::new_detached(
        &style,
        theme,
        &arena,
        widget_id,
        openapp_geo::Rect::new(
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
        ),
        1.0,
        openapp_geo::LayoutDirection::Ltr,
    )
    .prepare_detached(w, bounds);
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            theme,
            1.0,
            widget_id,
            &arena,
        );
        // Card `w3-03`: as the runtime paints a node — inside its one layer.
        openapp_widgets_testkit::paint_node(&mut ctx, w, bounds);
    }
    painter
}

/// The opacity op `at` composites with: the product of every layer still open
/// when it is recorded (card `w3-03` — a disabled control's dim is the
/// runtime's layer around it, not a per-colour alpha).
fn enclosing_opacity(mock: &MockPainter, at: usize) -> f32 {
    let mut open = Vec::new();
    for call in &mock.calls[..at] {
        match call {
            PaintCall::PushLayer { opacity } => open.push(*opacity),
            PaintCall::PopLayer => {
                open.pop();
            }
            _ => {}
        }
    }
    open.iter().product()
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.01
}

fn rect_is(r: Rect, want: Rect) -> bool {
    near(r.origin.x, want.origin.x)
        && near(r.origin.y, want.origin.y)
        && near(r.size.width, want.size.width)
        && near(r.size.height, want.size.height)
}

/// Index + payload of the first `FillRrect` covering exactly `bounds`.
fn find_frame_fill(mock: &MockPainter, bounds: Rect) -> Option<(usize, f32, Paint)> {
    mock.calls.iter().enumerate().find_map(|(i, c)| match c {
        PaintCall::FillRrect {
            rect,
            radius,
            paint,
        } if rect_is(*rect, bounds) => Some((i, *radius, paint.clone())),
        _ => None,
    })
}

/// Index + payload of the first `StrokeRrect` covering exactly `bounds`.
fn find_frame_stroke(mock: &MockPainter, bounds: Rect) -> Option<(usize, f32, Paint)> {
    mock.calls.iter().enumerate().find_map(|(i, c)| match c {
        PaintCall::StrokeRrect {
            rect,
            radius,
            paint,
        } if rect_is(*rect, bounds.inset(0.5)) => Some((i, *radius, paint.clone())),
        _ => None,
    })
}

fn first_glyph_index(mock: &MockPainter) -> Option<usize> {
    mock.calls
        .iter()
        .position(|c| matches!(c, PaintCall::DrawParagraph { .. }))
}

fn glyph_count(mock: &MockPainter) -> usize {
    mock.calls
        .iter()
        .filter(|c| matches!(c, PaintCall::DrawParagraph { .. }))
        .count()
}

fn solid(paint: &Paint) -> Color {
    match paint {
        Paint::Solid(c) => *c,
        other => panic!("expected a Paint::Solid, got {other:?}"),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// DEFAULT arm (RED at HEAD) — a default TimePicker paints a field frame:
// a rounded surface fill AND a hairline rounded border, both on its own
// bounds at the family radius 4.0.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn default_time_picker_paints_field_fill_and_border() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(9, 41, 0));
            let tp = time_picker(value);
            let bounds = surface_bounds();
            let theme = Theme::light();
            let mock = paint_into_mock_themed(&tp, bounds, &theme);

            let (_fill_i, fill_radius, fill_paint) =
                find_frame_fill(&mock, bounds).unwrap_or_else(|| {
                    panic!(
                        "C6 — a DEFAULT TimePicker must fill a field background \
                         (fill_rrect over its own bounds {bounds:?}, radius {FIELD_RADIUS}), \
                         exactly like NumberField / ComboBox / DatePicker. \
                         Recorded ops instead: {:?}",
                        mock.calls
                    )
                });
            assert!(
                near(fill_radius, FIELD_RADIUS),
                "C6 — the field background must use the family corner radius \
                 {FIELD_RADIUS} (got {fill_radius})"
            );
            assert_eq!(
                solid(&fill_paint),
                theme.surface,
                "C6 — the field background must be the LIVE ctx.app_theme().surface, \
                 not an inlined literal (ARCH §8.4.1)"
            );

            let (_stroke_i, stroke_radius, stroke_paint) = find_frame_stroke(&mock, bounds)
                .unwrap_or_else(|| {
                    panic!(
                        "C6 — a DEFAULT TimePicker must stroke a field border \
                         (stroke_rrect over its own bounds {bounds:?}, radius {FIELD_RADIUS}). \
                         Recorded ops instead: {:?}",
                        mock.calls
                    )
                });
            assert!(
                near(stroke_radius, FIELD_RADIUS - 0.5),
                "C6 — the field border must use the family corner radius \
                 {FIELD_RADIUS} (got {stroke_radius})"
            );
            // rule-stragglers: the frame is the picker's only silhouette, so it
            // is THE control-silhouette ink of its field family (>= 3:1 on every
            // ground) — no longer the segment ink at a 0x40 hairline alpha.
            let border = solid(&stroke_paint);
            assert_eq!(
                border,
                openapp_style::defaults::border(&theme),
                "C6 — the field border is the field family's silhouette ink \
                 `defaults::border(theme)` (got {border:?})"
            );

            // The frame is additive: the segment glyphs still paint.
            // H / M plus the en-US day period.
            assert_eq!(
                glyph_count(&mock),
                3,
                "C6 — the default (H/M) picker still draws its segment glyphs: hour, \
                 minute and the en-US day period"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// THEME arm — the fill tracks the live theme surface (a hard-coded white
// literal greens the light arm but fails here).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn field_fill_tracks_the_live_theme_surface() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(9, 41, 0));
            let tp = time_picker(value);
            let bounds = surface_bounds();

            let dark = Theme::dark();
            let mock = paint_into_mock_themed(&tp, bounds, &dark);
            let (_, _, fill_paint) = find_frame_fill(&mock, bounds)
                .expect("C6 — the dark-theme picker must fill a field background too");
            assert_eq!(
                solid(&fill_paint),
                dark.surface,
                "C6 — under Theme::dark the field background must be the DARK surface \
                 (an inlined light literal fails here)"
            );
            assert_ne!(
                dark.surface,
                Theme::light().surface,
                "sanity: the two theme surfaces must differ for this arm to discriminate"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// ORDER arm — the frame is painted UNDER the digits, not over them.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn field_frame_is_painted_before_the_segment_glyphs() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(9, 41, 0));
            let tp = time_picker(value);
            let bounds = surface_bounds();
            let mock = paint_into_mock_themed(&tp, bounds, &Theme::light());

            let (fill_i, _, _) =
                find_frame_fill(&mock, bounds).expect("C6 — field background must be painted");
            let (stroke_i, _, _) =
                find_frame_stroke(&mock, bounds).expect("C6 — field border must be painted");
            let glyph_i =
                first_glyph_index(&mock).expect("C6 — the segment glyphs must still be painted");

            assert!(
                fill_i < glyph_i,
                "C6 — the field background must be painted UNDER the digits \
                 (fill at op {fill_i}, first glyph at op {glyph_i})"
            );
            assert!(
                stroke_i < glyph_i,
                "C6 — the field border must be painted before the digits \
                 (stroke at op {stroke_i}, first glyph at op {glyph_i})"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// DISABLED arm — the border ink dims with the control: card `w3-03`, the whole
// picker composites once at the theme's `disabled_opacity` (the runtime's
// layer), so the border's EFFECTIVE alpha is its own × that layer.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn field_border_dims_with_the_disabled_control() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = surface_bounds();
            let theme = Theme::light();

            let enabled_sig = Signal::new(Time::from_hms(9, 41, 0));
            let enabled = time_picker(enabled_sig);
            let enabled_mock = paint_into_mock_themed(&enabled, bounds, &theme);
            let (e_at, _, enabled_paint) = find_frame_stroke(&enabled_mock, bounds)
                .expect("C6 — the enabled picker must stroke a field border");

            let disabled_sig = Signal::new(Time::from_hms(9, 41, 0));
            let disabled = time_picker(disabled_sig).disabled(true);
            let disabled_mock = paint_into_mock_themed(&disabled, bounds, &theme);
            let (d_at, _, disabled_paint) = find_frame_stroke(&disabled_mock, bounds)
                .expect("C6 — the disabled picker must stroke a field border too");

            let e = f32::from(solid(&enabled_paint).a()) * enclosing_opacity(&enabled_mock, e_at);
            let d = f32::from(solid(&disabled_paint).a()) * enclosing_opacity(&disabled_mock, d_at);
            let token = openapp_style::defaults::disabled_opacity(&theme);
            assert!(
                (d - e * token).abs() <= 1.0,
                "C6 — a .disabled(true) picker's border must dim with the control, by THE \
                 disabled token ({token}): effective alpha enabled {e}, disabled {d} — a fixed \
                 border alpha fails here"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// OPT-OUT arm — `.frameless()` paints bare segments exactly as today.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn frameless_time_picker_paints_no_frame_ops() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(9, 41, 0));
            let tp: TimePicker = time_picker(value).frameless();
            let bounds = surface_bounds();
            let mock = paint_into_mock_themed(&tp, bounds, &Theme::light());

            assert!(
                find_frame_fill(&mock, bounds).is_none(),
                "C6 — `.frameless()` must NOT fill a field background. Recorded: {:?}",
                mock.calls
            );
            assert!(
                find_frame_stroke(&mock, bounds).is_none(),
                "C6 — `.frameless()` must NOT stroke a field border. Recorded: {:?}",
                mock.calls
            );
            // H / M plus the en-US day period.
            assert_eq!(
                glyph_count(&mock),
                3,
                "C6 — `.frameless()` still paints the bare segment glyphs (hour, minute, \
                 the en-US day period)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// SECONDS arm — the frame spans the WHOLE control, not just one segment
// (a per-segment frame would be a different, wrong shape).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn field_frame_spans_the_whole_three_segment_control() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(9, 41, 7));
            let tp = time_picker(value).seconds(true);
            let bounds = surface_bounds();
            let mock = paint_into_mock_themed(&tp, bounds, &Theme::light());

            assert!(
                find_frame_fill(&mock, bounds).is_some(),
                "C6 — the H/M/S picker frames its WHOLE bounds. Recorded: {:?}",
                mock.calls
            );
            let frame_fills = mock
                .calls
                .iter()
                .filter(|c| matches!(c, PaintCall::FillRrect { .. }))
                .count();
            assert_eq!(
                frame_fills, 1,
                "C6 — exactly ONE field frame is filled (not one per segment)"
            );
            // H / M / S plus the en-US day period.
            assert_eq!(
                glyph_count(&mock),
                4,
                "C6 — `.seconds(true)` still draws its segment glyphs (H / M / S and \
                 the en-US day period)"
            );
        });
    });
}
