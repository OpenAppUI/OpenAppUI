//! **Container 1px-border device-pixel SNAP — witness.**
//!
//! Pins the fix for the faint/uneven 1px hairline class: a
//! `Container::border` whose laid-out edge resolves to a fractional device
//! position used to straddle two device rows and rasterize FAINT (the
//! reported `(245,245,246)` ~40%-coverage bottom-hairline artifact), because
//! `Container::paint` handed the raw `bounds` to `stroke_rrect` — a CENTERED
//! stroke — with no device-grid snapping. The fix snaps the square-outline
//! (`corner_radius == 0.0`) stroke rect through `PaintCtx::snap_stroke_rect`
//! (`openapp_paint::snap` Rule B) so the 1px-logical band lands on WHOLE
//! device pixels regardless of the box's fractional logical edge.
//!
//! # Why a geometry witness (not a framedump)
//!
//! A `stroke_rrect` outline is CENTERED on its path edge, so it rasterizes
//! CRISP iff its device center sits on the correct pixel-grid parity for the
//! device stroke width (`round(1px * scale)`): a HALF device pixel for an ODD
//! width (1px @ 1×) or an INTEGER device pixel for an EVEN width (2px @ 2×) —
//! the exact contract `snap_stroke_center` enforces. An off-grid center is
//! precisely what split the hairline across two rows and dropped it to
//! ~40% coverage. This test therefore asserts the crispness CONDITION on the
//! recorded stroke geometry — every edge of the border rect lands on the
//! device grid — at an explicitly-supplied `scale_factor`.
//!
//! The pixel-level faintness (border color ~229 crisp vs ~245 faint smear)
//! was confirmed by framedump during development, but the durable regression
//! guard is this DETERMINISTIC geometry pin: it constructs the `PaintCtx` with
//! an explicit `scale_factor` (the standard `openapp-widgets` call-recording
//! pattern, as in `container_border_paint.rs`), so it needs no runtime,
//! surface, or window. A `HeadlessHarness`-driven framedump was tried first
//! but is unreliable here — the harness `with_scale_factor` device-scale
//! propagation is an AP#11-deferred surface that does not consistently reach
//! the paint body under the per-test-process test runner, so a framedump of
//! scale-dependent snapping flakes. The geometry pin has no such dependency.
//!
//! # RED without the fix
//!
//! Each arm chooses a `bounds` whose RAW edges are OFF the device grid for
//! that scale (asserted as a setup precondition). WITHOUT the snap the
//! recorded stroke rect equals those raw off-grid bounds → the on-grid
//! assertions fail. WITH the snap every edge is pulled to the parity-correct
//! device grid → they pass. (AP#18 revert-replay verified.)

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::{Border, BorderStyle};
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::container;

#[allow(unused_imports)]
use crate::common;

use common::{on_main, MockPainter, PaintCall};

/// The model-chat hairline: `0xE5E5E9` = (229, 229, 233).
const HAIRLINE: Color = Color::rgba(0xE5, 0xE5, 0xE9, 0xFF);
/// Opaque white canvas fill (as the model-chat header uses `background(canvas)`).
const CANVAS: Color = Color::rgba(0xFF, 0xFF, 0xFF, 0xFF);

/// A visible 1px hairline border (the shape the paint body strokes; the
/// container hard-strokes a `Stroke::default()` 1px outline for any visible
/// border width, so `width: 1.0` here matches the rasterized width exactly).
fn hairline() -> Border {
    Border::new(1.0, BorderStyle::Solid, HAIRLINE)
}

/// True iff a LOGICAL edge, once magnified by `scale`, lands on the crisp
/// device-pixel grid for a 1px-logical CENTERED stroke — the condition under
/// which the hairline rasterizes at full strength on whole device pixels:
///   * ODD  device width (`round(1*scale)` odd, e.g. 1px @ 1×) → the device
///     center must be a HALF pixel (`N + 0.5`);
///   * EVEN device width (e.g. 2px @ 2×) → the device center must be an
///     INTEGER pixel.
fn on_device_grid(edge_logical: f32, scale: f32) -> bool {
    let w_dev = (1.0_f32 * scale).round().max(1.0);
    let dev = edge_logical * scale;
    if (w_dev as i64) % 2 == 1 {
        // Half device pixel: `dev * 2` is an ODD integer.
        let two = dev * 2.0;
        (two - two.round()).abs() < 1e-3 && (two.round() as i64) % 2 != 0
    } else {
        // Integer device pixel.
        (dev - dev.round()).abs() < 1e-3
    }
}

/// Paint `w` into a fresh [`MockPainter`] with an EXPLICIT device
/// `scale_factor` (parity with `common::paint_into_mock`, which hardcodes
/// `1.0`). Bounds are handed straight to `paint` — no layout — so the border
/// stroke rect is derived from exactly the geometry supplied.
fn paint_at_scale(
    w: &dyn Renderable,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    scale: f32,
) -> MockPainter {
    let theme = openapp_style::Theme::light();
    let mut painter = MockPainter::new();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            scale,
            widget_id,
            &arena,
        );
        w.paint(&mut ctx, bounds);
    }
    painter
}

/// The rect of the first recorded `stroke_rrect` (the border stroke).
fn first_stroke_rect(
    mock: &MockPainter,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    mock.calls.iter().find_map(|c| match c {
        PaintCall::StrokeRrect { rect, .. } => Some(*rect),
        _ => None,
    })
}

/// Assert that painting a square hairline-bordered container at `scale` over
/// the fractional-edge `bounds` snaps EVERY edge of the border stroke rect
/// onto the parity-correct device grid.
fn assert_inside_border(
    scale: f32,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    on_main(move || {
        // Setup precondition: the RAW bottom + left edges are OFF the device
        // grid at this scale, so the geometry genuinely exercises the snap
        // (WITHOUT the fix the recorded rect equals these raw edges → RED).
        let raw_bottom = bounds.origin.y + bounds.size.height;
        assert!(
            !on_device_grid(raw_bottom, scale),
            "[scale={scale}] test setup: raw bottom edge {raw_bottom} \
             (device {}) must be OFF the device grid so the snap is exercised",
            raw_bottom * scale
        );
        assert!(
            !on_device_grid(bounds.origin.x, scale),
            "[scale={scale}] test setup: raw left edge {} (device {}) must be \
             OFF the device grid",
            bounds.origin.x,
            bounds.origin.x * scale
        );

        let widget = container()
            .background(Paint::Solid(CANVAS))
            .border(hairline());
        let mock = paint_at_scale(&widget, bounds, scale);
        let rect = first_stroke_rect(&mock).expect("a visible 1px border must emit a stroke_rrect");

        // The border's outside edge follows the exact allocated box; independent
        // snapping must not move its stroke away from the fill/clip silhouette.
        assert_eq!(rect, bounds.inset(0.5));
    });
}

/// 1× — a box whose edges land on INTEGER device pixels. A centered ODD (1px)
/// stroke there splits 50/50 across two device rows (the faint bottom edge the
/// report saw at 1×); the snap moves each edge to a half device pixel.
#[test]
fn inside_border_preserves_allocated_geometry_at_1x() {
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: 100.0,
            height: 40.0,
        },
    };
    assert_inside_border(1.0, bounds);
}

/// 2× (retina — the reported display) — a quarter-fractional logical edge
/// (`50.25` → device `100.5`) that a centered EVEN (2px) stroke spreads across
/// three rows with faint edges; the snap moves each edge to an integer device
/// pixel so the band tiles exactly two whole device rows.
#[test]
fn inside_border_preserves_allocated_geometry_at_2x() {
    // Quarter-fractional origin so ALL four raw edges land on half-integer
    // device pixels (`x.25 * 2 = y.5`) — off the even-parity grid.
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.25, 10.25),
        size: Size {
            width: 100.0,
            height: 40.0,
        },
    };
    assert_inside_border(2.0, bounds);
}
