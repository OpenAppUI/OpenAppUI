//! Round-to-pixel SNAPPING for thin-line widget primitives.
//!
//! The paint pipeline applies the device scale ONCE at the canvas
//! (`canvas.scale(sf, sf)`); widgets paint in LOGICAL coordinates, so a
//! widget at logical coord `L` rasterizes at physical `L * sf`. A thin
//! line is CRISP only when its physical position aligns to the physical
//! pixel grid; otherwise the rasterizer anti-aliases the sub-pixel edge
//! into a blurred band. Snapping is a PAINT-TIME transform on the
//! specific thin primitive (NOT a layout-time change): it transforms a
//! logical coordinate so that, after the canvas multiply, the primitive
//! lands on whole device pixels. The per-frame device scale reaches paint
//! through [`PaintCtx::scale_factor`](crate) (the runtime pulls it live
//! via `WindowHandle::scale_factor()`), which is the prerequisite this
//! module builds on.
//!
//! # Rounding mode (PINNED)
//!
//! Every helper uses [`f32::round`] = **round-half-away-from-zero**
//! (`16.5.round() == 17.0`, `2.5.round() == 3.0`). Using the SAME mode at
//! every call site is what makes the snapped device thickness CONSISTENT
//! across positions (the MF-1 invariant): two thin lines of equal logical
//! thickness snap to the same device thickness regardless of where they
//! sit.
//!
//! # Two parity regimes (T1)
//!
//! Thin lines come in two rasterization flavours, and the correct snap
//! differs by flavour. Snapping with the wrong rule makes a line BLURRIER
//! than not snapping at all, so the distinction is load-bearing.
//!
//! ## Rule A — FILLED thin rect ([`snap_fill_extent`] / [`snap_fill_rect`])
//!
//! A `fill_rect` / `fill_rrect` thin line is a filled band `[near, far)`.
//! Snap the NEAR edge to a device integer, then set the thin extent to a
//! SINGLE-rounded device width. Do NOT round the two edges independently:
//! double-rounding yields a position-DEPENDENT thickness (at sf=1.5 a
//! y=33.33 line goes thinner while an x=10.0 line goes fatter). With this
//! rule every snapped 1px-logical line is exactly the same device width
//! for a given scale, and both band endpoints are device integers (no AA
//! fringe row).
//!
//! ## Rule B — CENTERED stroke ([`snap_stroke_center`] / [`snap_stroke_rect`])
//!
//! A `stroke_rect` / `stroke_rrect` outline rasterizes CENTERED on its
//! path edge. The parity of the device stroke width decides where the
//! center must sit:
//!
//!   * **ODD device width** (e.g. `round(1.0 * 1.0) = 1`, or `* 3.0 = 3`):
//!     the center must land at a HALF device pixel (`floor(c_dev) + 0.5`)
//!     so the odd-width stroke covers whole pixels symmetrically (the
//!     classic `+0.5` rule).
//!   * **EVEN device width** (e.g. `round(1.0 * 2.0) = 2`): the center
//!     must land on an INTEGER device pixel so the two stroke edges fall
//!     on integers.
//!
//! Get this parity wrong and the stroke straddles a pixel boundary with
//! half-coverage on each side — the opposite of the goal.
//!
//! # Defensive band
//!
//! Every helper is a PASSTHROUGH (returns its input unchanged) when the
//! scale is non-finite or `<= 0.0`, or when the coordinate input is
//! non-finite. The device width is floored at `1.0` device px so a
//! sub-device-pixel logical thickness never collapses to zero or goes
//! negative.
//!
//! # Scope
//!
//! Square filled thin lines (dividers / separators) use Rule A; square
//! stroke rings/borders use Rule B. The text caret is deliberately NOT
//! snapped (T2: snapping caret x can collapse adjacent caret positions
//! onto one device pixel, breaking the strict-monotonic caret seam
//! tests). Rounded-rect (`stroke_rrect`) borders are not snapped (snapping
//! the four edges does nothing for the rounded-corner arc pixels where AA is
//! most visible, and the radius is not re-derivable from snapped edges). The
//! stroke helpers take the caller's logical stroke width; the 1px
//! `PaintCtx::snap_stroke_rect` convenience passes `1.0`.

use openapp_geo::Size;
#[cfg(test)]
use openapp_geo::{Point, Rect};

/// True when `scale` is a usable positive, finite device scale.
#[inline]
fn scale_ok(scale: f32) -> bool {
    // Written without a negated `>` so clippy's
    // `neg_cmp_op_on_partial_ord` is satisfied while keeping NaN → false.
    scale.is_finite() && scale > 0.0
}

/// Snap a single LOGICAL edge so its DEVICE image (`logical * scale`)
/// lands on the nearest integer device pixel; the result is returned in
/// LOGICAL space (`round(logical * scale) / scale`).
///
/// Round-to-NEAREST (half-away-from-zero), NOT floor: `10.3 @ sf=1.0 →
/// 10.0`, `10.7 → 11.0`, `10.5 → 11.0`.
///
/// Passthrough (returns `logical` unchanged) when `scale <= 0.0` /
/// non-finite, or when `logical` is non-finite.
#[inline]
#[must_use]
pub fn snap_edge(logical: f32, scale: f32) -> f32 {
    if !scale_ok(scale) || !logical.is_finite() {
        return logical;
    }
    (logical * scale).round() / scale
}

/// Snap a [`Rect`](openapp_geo::space::Rect) OUTWARD so its DEVICE image lands on whole device-pixel
/// grid lines: the MIN edges floor and the MAX edges ceil in device space,
/// so the result is always a SUPERSET of `r` (never smaller). Returned in
/// LOGICAL space (`edge_dev / scale`).
///
/// This is the isotropic sibling of the damage-clip snap in
/// `SkiaPainter::clip_to_damage_rects` (which reads a per-axis device scale
/// straight off the canvas matrix): both round to the SAME device grid, so
/// the widget-side repaint-inclusion test can agree pixel-for-pixel with the
/// region the painter actually clips and clears. A dirtied widget's outward-
/// snapped clip/clear wipes every device pixel a FRACTIONAL damage boundary
/// straddles; snapping the inclusion test's damage bbox on the same grid is
/// what re-invokes the clean neighbour that co-owns such a boundary pixel
/// (its anti-aliased ink contribution to that pixel would otherwise be lost).
///
/// At an INTEGER (whole-device) boundary the floor/ceil are the identity —
/// the snap changes nothing, so a widget whose raw bounds merely TOUCH the
/// raw damage bbox still does not intersect (the strict-`<` edge-touch skip
/// is CORRECT there: no device pixel is shared).
///
/// Passthrough (returns `r` unchanged) on degenerate scale or any non-finite
/// edge — mirroring the painter's unsnapped fallback.
#[inline]
#[must_use]
pub fn snap_out_to_device<S>(
    r: openapp_geo::space::Rect<S>,
    scale: f32,
) -> openapp_geo::space::Rect<S> {
    let x0 = r.origin.x;
    let y0 = r.origin.y;
    let x1 = r.origin.x + r.size.width;
    let y1 = r.origin.y + r.size.height;
    if !scale_ok(scale) || !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite()
    {
        return r;
    }
    let dx0 = (x0 * scale).floor();
    let dy0 = (y0 * scale).floor();
    let dx1 = (x1 * scale).ceil();
    let dy1 = (y1 * scale).ceil();
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(dx0 / scale, dy0 / scale),
        size: Size {
            width: (dx1 - dx0) / scale,
            height: (dy1 - dy0) / scale,
        },
    }
}

/// Rule A core: snap the NEAR edge of a FILLED thin band to a device
/// integer and quantize the device WIDTH with a SINGLE rounding (floored
/// at one device px). Returns `(near', thickness')` in LOGICAL space.
///
/// The single device-width rounding (rather than rounding the far edge
/// independently) is what makes the device thickness POSITION-INDEPENDENT
/// — the MF-1 invariant that keeps every snapped 1px line the same width
/// regardless of where it sits.
///
/// Passthrough on degenerate scale or non-finite `near` / `thickness`.
#[inline]
#[must_use]
pub fn snap_fill_extent(near: f32, thickness: f32, scale: f32) -> (f32, f32) {
    if !scale_ok(scale) || !near.is_finite() || !thickness.is_finite() {
        return (near, thickness);
    }
    let near_dev = (near * scale).round();
    // Never collapse a sub-device-pixel thickness to zero / negative.
    let w_dev = (thickness * scale).round().max(1.0);
    (near_dev / scale, w_dev / scale)
}

/// Snap a FILLED thin [`Rect`](openapp_geo::space::Rect) on BOTH axes via [`snap_fill_extent`]: the
/// origin moves to device integers and the width/height are recomputed
/// from the single-rounded device extents. Snapping the long axis too is
/// cheap and crisps the band's corners.
///
/// Passthrough on degenerate scale (each axis degrades independently if
/// its input is non-finite).
#[inline]
#[must_use]
pub fn snap_fill_rect<S>(
    r: openapp_geo::space::Rect<S>,
    scale: f32,
) -> openapp_geo::space::Rect<S> {
    let (x, w) = snap_fill_extent(r.origin.x, r.size.width, scale);
    let (y, h) = snap_fill_extent(r.origin.y, r.size.height, scale);
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// Rule B core: snap the LOGICAL CENTER of a CENTERED stroke so the
/// stroke's device band tiles whole pixels, choosing the half-pixel /
/// integer target by the parity of the device stroke width. Returns the
/// snapped center in LOGICAL space.
///
/// `stroke_w` is the LOGICAL stroke width. The device
/// width `round(stroke_w * scale).max(1.0)` decides parity:
///
///   * ODD  → center at `floor(c_dev) + 0.5` (half device pixel),
///   * EVEN → center at `round(c_dev)` (integer device pixel).
///
/// Passthrough on degenerate scale or non-finite `center`.
#[inline]
#[must_use]
pub fn snap_stroke_center(center: f32, scale: f32, stroke_w: f32) -> f32 {
    if !scale_ok(scale) || !center.is_finite() {
        return center;
    }
    let c_dev = center * scale;
    let w_dev = (stroke_w * scale).round().max(1.0);
    let target = if (w_dev as i64) % 2 == 1 {
        c_dev.floor() + 0.5
    } else {
        c_dev.round()
    };
    target / scale
}

/// Snap a SQUARE stroke [`Rect`](openapp_geo::space::Rect) by snapping all four edges as parity
/// stroke centers via [`snap_stroke_center`], then rebuilding the rect.
/// Each edge then tiles whole device pixels for the given stroke width.
///
/// `stroke_w` is the LOGICAL stroke width. Rounded-rect borders are not
/// snapped (see module docs).
///
/// Passthrough on degenerate scale (each edge degrades independently if
/// its input is non-finite).
#[inline]
#[must_use]
pub fn snap_stroke_rect<S>(
    r: openapp_geo::space::Rect<S>,
    scale: f32,
    stroke_w: f32,
) -> openapp_geo::space::Rect<S> {
    let left = snap_stroke_center(r.origin.x, scale, stroke_w);
    let top = snap_stroke_center(r.origin.y, scale, stroke_w);
    let right = snap_stroke_center(r.origin.x + r.size.width, scale, stroke_w);
    let bottom = snap_stroke_center(r.origin.y + r.size.height, scale, stroke_w);
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(left, top),
        size: Size {
            width: right - left,
            height: bottom - top,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect {
            origin: Point::new(x, y),
            size: Size {
                width: w,
                height: h,
            },
        }
    }

    // At a WHOLE-device boundary the outward snap is the IDENTITY — this is
    // what keeps the strict edge-touch skip correct (no shared device pixel).
    // If floor/ceil ever became round-to-nearest with a bias, an integer
    // rect could still move; pin that it does not.
    #[test]
    fn snap_out_identity_on_integer_edges_scale_1() {
        let r = rect(10.0, 20.0, 30.0, 40.0);
        let s = snap_out_to_device(r, 1.0);
        assert_eq!(s.origin.x, 10.0);
        assert_eq!(s.origin.y, 20.0);
        assert_eq!(s.size.width, 30.0);
        assert_eq!(s.size.height, 40.0);
    }

    // A device-integer rect at scale 2 is still on the device grid → identity.
    #[test]
    fn snap_out_identity_on_device_grid_scale_2() {
        // logical edges 10.0 / 25.0 map to device 20 / 50 (whole pixels).
        let r = rect(10.0, 10.0, 15.0, 15.0);
        let s = snap_out_to_device(r, 2.0);
        assert_eq!(s.origin.x, 10.0);
        assert_eq!(s.size.width, 15.0);
    }

    // A FRACTIONAL boundary grows OUTWARD to whole device pixels: min floors,
    // max ceils. This is the fix — the snapped rect is a strict SUPERSET that
    // covers the boundary device pixel the painter's clip/clear wipes.
    #[test]
    fn snap_out_grows_fractional_edges_outward_scale_1() {
        // x0 = 200.3 → floor 200; x1 = 200.3 + 0.4 = 200.7 → ceil 201.
        let r = rect(200.3, 40.0, 0.4, 20.0);
        let s = snap_out_to_device(r, 1.0);
        assert_eq!(s.origin.x, 200.0, "min edge floored to whole device px");
        assert_eq!(s.origin.x + s.size.width, 201.0, "max edge ceiled");
        // Superset: covers strictly more than the raw rect on x.
        assert!(s.origin.x <= 200.3);
        assert!(s.origin.x + s.size.width >= 200.7);
    }

    // Sub-pixel fractional straddle at scale 2: the device grid is halved, so
    // a 200.3 logical edge (device 400.6) floors to device 400 = logical 200.0.
    #[test]
    fn snap_out_uses_device_grid_scale_2() {
        // y0 = 32.15 → device 64.3 → floor 64 → logical 32.0.
        // y1 = 32.15 + 0.5 = 32.65 → device 65.3 → ceil 66 → logical 33.0.
        let r = rect(10.0, 32.15, 4.0, 0.5);
        let s = snap_out_to_device(r, 2.0);
        assert_eq!(s.origin.y, 32.0);
        assert_eq!(s.origin.y + s.size.height, 33.0);
    }

    // Degenerate scale (<= 0 / non-finite) and non-finite edges pass through
    // UNCHANGED — mirroring the painter's unsnapped fallback.
    #[test]
    fn snap_out_passthrough_on_degenerate_scale_and_nonfinite() {
        let r = rect(200.3, 40.0, 0.4, 20.0);
        assert_eq!(snap_out_to_device(r, 0.0).origin.x, 200.3);
        assert_eq!(snap_out_to_device(r, -1.0).origin.x, 200.3);
        assert_eq!(snap_out_to_device(r, f32::NAN).origin.x, 200.3);
        let nan_rect = rect(f32::NAN, 40.0, 0.4, 20.0);
        assert!(snap_out_to_device(nan_rect, 1.0).origin.x.is_nan());
    }
}
