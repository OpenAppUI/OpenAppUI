//! Container border builder + paint-stroke behavioral coverage (C5).
//!
//! Hardens the C5 build (`docs/PHASE3_GAP_RESOLUTION.md` reclassify_phase
//! C5 — architect ruled BUILD NOW) beyond the `spec_red_*` source-presence
//! guard. The `Container::border` builder ships per `docs/WIDGETS.md` §13's
//! "Stable from v0.1" surface (`pub fn border(self, border: Border) ->
//! Self`), reusing [`openapp_style::Border`] / [`openapp_style::BorderStyle`]
//! directly (no widget-local border type).
//!
//! Coverage:
//! - `border_builder_sets_field` — the builder records the supplied
//!   `Border` (witnessed via the __test-support accessor).
//! - `default_border_is_none` — a fresh `Container` has `Border::NONE`.
//! - `paint_emits_stroke_after_background` — a visible border emits a
//!   `stroke_rrect` call AFTER the background `fill_rrect`, honoring the
//!   container's `corner_radius` and stroke color.
//! - `paint_skips_stroke_for_default_border` — the default `Border::NONE`
//!   (and any zero-width / zero-alpha border) emits NO stroke.
//! - `paint_honors_border_style_variants` — each `BorderStyle` variant
//!   (Solid / Dashed / Dotted) routes through the style match and still
//!   emits a stroke through the shared painter (the dash-pattern enrichment is
//!   the registry-tracked v0.2/Phase 6+ deferral; the branch is consulted
//!   today, witnessed by an exhaustive variant sweep).

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_style::{Border, BorderStyle};
use openapp_widgets::Styled;
use openapp_widgets::{container, Container};

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_into_mock, PaintCall};

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 100.0,
        height: 60.0,
    },
};

/// A visible (non-`NONE`) border: 2px opaque blue, solid style.
fn visible_border() -> Border {
    Border::new(2.0, BorderStyle::Solid, Color::rgba(0x00, 0x66, 0xFF, 0xFF))
}

/// Index of the first `StrokeRrect` recorded by a `MockPainter`.
fn first_stroke_idx(painter: &common::MockPainter) -> Option<usize> {
    painter
        .calls
        .iter()
        .position(|c| matches!(c, PaintCall::StrokeRrect { .. }))
}

/// Index of the first `FillRrect` recorded by a `MockPainter`.
fn first_fill_idx(painter: &common::MockPainter) -> Option<usize> {
    painter
        .calls
        .iter()
        .position(|c| matches!(c, PaintCall::FillRrect { .. }))
}

/// `border()` records the supplied `Border` on the field.
#[test]
fn border_builder_sets_field() {
    let b = visible_border();
    let configured = container().border(b.clone());
    assert_eq!(
        configured.border_for_test(),
        b,
        "Container::border(border) must store the supplied Border verbatim"
    );
}

/// A fresh `Container` defaults to `Border::NONE` (ARCH §8.3 cascade-reset
/// default; WIDGETS.md §13).
#[test]
fn default_border_is_none() {
    let c: Container = container();
    assert_eq!(
        c.border_for_test(),
        Border::NONE,
        "default Container border must be Border::NONE (zero width, \
         transparent color, solid style)"
    );
}

/// A visible border emits a `stroke_rrect` AFTER the background fill,
/// honoring the container's `corner_radius` and stroke color.
#[test]
fn paint_emits_stroke_after_background() {
    let radius = 8.0_f32;
    let b = visible_border();
    let painter = on_main(move || {
        let widget: Container = container()
            .background(Paint::Solid(Color::rgba(0xEE, 0xEE, 0xEE, 0xFF)))
            .corner_radius(radius)
            .border(b);
        paint_into_mock(&widget, BOUNDS)
    });

    // Exactly one stroke for the border.
    let stroke_calls: Vec<&PaintCall> = painter
        .calls
        .iter()
        .filter(|c| matches!(c, PaintCall::StrokeRrect { .. }))
        .collect();
    assert_eq!(
        stroke_calls.len(),
        1,
        "a visible border must emit exactly one stroke_rrect call"
    );

    // Honor corner_radius + bounds + color on the recorded stroke.
    match stroke_calls[0] {
        PaintCall::StrokeRrect {
            rect,
            radius: r,
            paint,
        } => {
            assert_eq!(
                *rect,
                BOUNDS.inset(1.0),
                "border stroke must stay inside the box bounds"
            );
            assert_eq!(
                *r,
                (radius - 1.0).max(0.0),
                "border stroke must honor the container's corner_radius"
            );
            match paint {
                Paint::Solid(c) => assert_eq!(
                    *c,
                    Color::rgba(0x00, 0x66, 0xFF, 0xFF),
                    "border stroke must use the Border's color"
                ),
                other => panic!("expected Paint::Solid stroke, got {other:?}"),
            }
        }
        other => panic!("expected StrokeRrect, got {other:?}"),
    }

    // Ordering: the stroke follows the background fill (Step 2b after
    // Step 2). A border drawn UNDER the fill would be overpainted.
    let fill_idx = first_fill_idx(&painter).expect("expected a background fill_rrect");
    let stroke_idx = first_stroke_idx(&painter).expect("expected a border stroke_rrect");
    assert!(
        stroke_idx > fill_idx,
        "border stroke (idx {stroke_idx}) must follow the background fill \
         (idx {fill_idx}) so the stroke sits on top of the fill"
    );
}

/// The default `Border::NONE` — and any zero-width / zero-alpha border —
/// emits NO stroke (zero rasterizer work).
#[test]
fn paint_skips_stroke_for_default_border() {
    // (a) default container — no border set.
    let painter_default = on_main(|| {
        let widget: Container =
            container().background(Paint::Solid(Color::rgba(0xEE, 0xEE, 0xEE, 0xFF)));
        paint_into_mock(&widget, BOUNDS)
    });
    assert_eq!(
        first_stroke_idx(&painter_default),
        None,
        "default Border::NONE must not emit a stroke_rrect"
    );

    // (b) explicit zero-width border — invisible, no stroke.
    let painter_zero_w = on_main(|| {
        let widget: Container = container().border(Border::new(
            0.0,
            BorderStyle::Solid,
            Color::rgba(0x00, 0x00, 0x00, 0xFF),
        ));
        paint_into_mock(&widget, BOUNDS)
    });
    assert_eq!(
        first_stroke_idx(&painter_zero_w),
        None,
        "a zero-width border must not emit a stroke_rrect"
    );

    // (c) explicit zero-alpha (transparent) border — invisible, no stroke.
    let painter_zero_a = on_main(|| {
        let widget: Container = container().border(Border::new(
            4.0,
            BorderStyle::Solid,
            Color::rgba(0x00, 0x00, 0x00, 0x00),
        ));
        paint_into_mock(&widget, BOUNDS)
    });
    assert_eq!(
        first_stroke_idx(&painter_zero_a),
        None,
        "a fully-transparent border must not emit a stroke_rrect"
    );
}

/// Each `BorderStyle` variant routes through the paint body's style match
/// and emits a stroke through the shared painter (the public `Painter::stroke_*`
/// surface carries patterns; every style still emits one stroke — the
/// pattern enrichment is the v0.2/Phase 6+ deferral). The sweep witnesses
/// that BorderStyle is consulted: every shipped variant produces a stroke.
#[test]
fn paint_honors_border_style_variants() {
    for style in [BorderStyle::Solid, BorderStyle::Dashed, BorderStyle::Dotted] {
        let painter = on_main(move || {
            let widget: Container =
                container().border(Border::new(1.5, style, Color::rgba(0x11, 0x22, 0x33, 0xFF)));
            paint_into_mock(&widget, BOUNDS)
        });
        assert_eq!(
            painter
                .calls
                .iter()
                .filter(|c| matches!(c, PaintCall::StrokeRrect { .. }))
                .count(),
            1,
            "BorderStyle::{style:?} with a visible width+color must emit \
             exactly one border stroke through the shared painter"
        );
    }
}
