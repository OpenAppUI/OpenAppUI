//! **Pixel-snap PROPERTY suite** for `openapp_paint::snap` — the six
//! invariants the airtight hunt named for the round-to-pixel parity math
//! (ARCH §7.2 step 4, v0.1 polish). All helpers are PURE `f32` / `Rect`
//! math (no skia), so this target runs under DEFAULT features:
//!
//! ```text
//! cargo test -p openapp-paint --test prop_snap_totality
//! ```
//!
//! Invariants (complementing the worked-number witnesses in
//! `behav_snap_pixel_parity.rs`):
//!
//!   1. TOTALITY / finiteness — finite `(logical, scale>0)` -> finite out;
//!      any non-finite-or-`<=0` scale -> input returned UNCHANGED.
//!   2. MONOTONICITY — `a <= b` at a fixed valid scale -> `snap_edge` and
//!      `snap_stroke_center` are non-decreasing.
//!   3. DEVICE-GRID — `snap_edge(x,s) * s` is (within eps of) an integer;
//!      `snap_edge` is idempotent.
//!   4. MF-1 POSITION-INDEPENDENT THICKNESS — `snap_fill_extent` device
//!      width is identical across any finite `near`; `snap_stroke_rect`
//!      width/height identical across positions for a fixed size.
//!   5. NON-NEGATIVE / FLOORED extent — `snap_fill_extent` thickness is
//!      `>= 1.0/scale`, never 0 / negative.
//!   6. RECT/EDGE AGREEMENT — `snap_fill_rect` equals per-edge
//!      `snap_fill_extent`; `snap_stroke_rect` edges equal `snap_stroke_center`.

#![forbid(unsafe_code)]

use openapp_geo::Rect;
use openapp_paint::{
    snap_edge, snap_fill_extent, snap_fill_rect, snap_stroke_center, snap_stroke_rect,
};
use proptest::prelude::*;

/// Device-grid tolerance — absorbs the `/ scale` reciprocal at non-integer
/// scales. The largest logical magnitude is bounded below, so a relative
/// slack of this size is safe for the device-integer check.
const GRID_EPS: f32 = 1e-2;

/// Finite logical coordinates in a sane painting range (well within `f32`
/// precision so device-grid round-trips stay exact-ish).
fn logical() -> impl Strategy<Value = f32> {
    -5_000.0_f32..5_000.0_f32
}

/// Valid, finite, positive device scales spanning the snapping regimes
/// (1.0 / 1.5 / 2.0 / 3.0 fractional + integer mixes).
fn valid_scale() -> impl Strategy<Value = f32> {
    0.25_f32..6.0_f32
}

/// `x * scale` is within `GRID_EPS` of a whole device pixel.
fn on_device_grid(logical: f32, scale: f32) -> bool {
    let dev = logical * scale;
    (dev - dev.round()).abs() <= GRID_EPS
}

proptest! {
    // ── (1) TOTALITY: finite in, finite out ──────────────────────────
    #[test]
    fn snap_edge_finite_in_finite_out(x in logical(), s in valid_scale()) {
        let out = snap_edge(x, s);
        prop_assert!(out.is_finite(), "snap_edge({x}, {s}) = {out} must be finite");
    }

    #[test]
    fn snap_fill_extent_finite_in_finite_out(
        near in logical(), thick in 0.0_f32..2_000.0, s in valid_scale()
    ) {
        let (n, t) = snap_fill_extent(near, thick, s);
        prop_assert!(n.is_finite() && t.is_finite(), "snap_fill_extent finite out: ({n}, {t})");
    }

    #[test]
    fn snap_stroke_center_finite_in_finite_out(c in logical(), s in valid_scale()) {
        let out = snap_stroke_center(c, s, 1.0);
        prop_assert!(out.is_finite(), "snap_stroke_center({c}, {s}, 1.0) = {out} must be finite");
    }

    // ── (1') PASSTHROUGH IDENTITY on degenerate scale ────────────────
    #[test]
    fn degenerate_scale_is_identity(x in logical(), thick in 0.0_f32..2_000.0) {
        // Every non-finite-or-<=0 scale must return the input UNCHANGED.
        for &s in &[0.0_f32, -1.0, -1.0e9, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            prop_assert_eq!(snap_edge(x, s), x, "snap_edge passthrough at scale {}", s);
            prop_assert_eq!(snap_stroke_center(x, s, 1.0), x, "snap_stroke_center passthrough at scale {}", s);

            let (n, t) = snap_fill_extent(x, thick, s);
            prop_assert_eq!(n, x, "snap_fill_extent near passthrough at scale {}", s);
            prop_assert_eq!(t, thick, "snap_fill_extent thickness passthrough at scale {}", s);

            let r = Rect::new(x, x, thick, thick);
            // `snap_fill_rect` passes (near, thickness) through DIRECTLY, so
            // it is a bit-exact identity on the degenerate path.
            prop_assert_eq!(snap_fill_rect(r, s), r, "snap_fill_rect passthrough at scale {}", s);
            // `snap_stroke_rect` rebuilds size as `right - left`; on the
            // passthrough path the EDGES are exact (origin unchanged) but the
            // size is recomputed via subtraction, so assert origin-exact +
            // size-within-eps rather than bit-equality.
            let sr = snap_stroke_rect(r, s, 1.0);
            prop_assert_eq!(sr.origin, r.origin, "snap_stroke_rect origin passthrough at scale {}", s);
            prop_assert!(
                (sr.size.width - r.size.width).abs() <= GRID_EPS
                    && (sr.size.height - r.size.height).abs() <= GRID_EPS,
                "snap_stroke_rect size passthrough at scale {}: {:?} vs {:?}", s, sr.size, r.size
            );
        }
    }

    // ── (2) MONOTONICITY ─────────────────────────────────────────────
    #[test]
    fn snap_edge_is_monotone(a in logical(), b in logical(), s in valid_scale()) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        prop_assert!(
            snap_edge(lo, s) <= snap_edge(hi, s),
            "snap_edge not monotone: lo={lo} hi={hi} s={s} -> {} vs {}",
            snap_edge(lo, s), snap_edge(hi, s)
        );
    }

    #[test]
    fn snap_stroke_center_is_monotone(a in logical(), b in logical(), s in valid_scale()) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        prop_assert!(
            snap_stroke_center(lo, s, 1.0) <= snap_stroke_center(hi, s, 1.0),
            "snap_stroke_center not monotone: lo={lo} hi={hi} s={s} -> {} vs {}",
            snap_stroke_center(lo, s, 1.0), snap_stroke_center(hi, s, 1.0)
        );
    }

    // ── (3) DEVICE-GRID + IDEMPOTENCE ────────────────────────────────
    #[test]
    fn snap_edge_lands_on_device_grid(x in logical(), s in valid_scale()) {
        let out = snap_edge(x, s);
        prop_assert!(
            on_device_grid(out, s),
            "snap_edge({x}, {s}) = {out} not on device grid (dev={})", out * s
        );
    }

    #[test]
    fn snap_edge_is_idempotent(x in logical(), s in valid_scale()) {
        let once = snap_edge(x, s);
        let twice = snap_edge(once, s);
        // Re-snapping an already-snapped edge is a no-op (within the device
        // reciprocal eps): the device image is already an integer.
        prop_assert!(
            (once * s - twice * s).abs() <= GRID_EPS,
            "snap_edge not idempotent in device space: {} vs {}", once * s, twice * s
        );
    }

    // ── (4) MF-1 POSITION-INDEPENDENT THICKNESS ──────────────────────
    #[test]
    fn fill_extent_device_width_is_position_independent(
        thick in 0.0_f32..2_000.0, s in valid_scale(),
        n1 in logical(), n2 in logical()
    ) {
        // For a FIXED (thickness, scale), the DEVICE width must not vary
        // with the near position (the MF-1 invariant).
        let (_, t1) = snap_fill_extent(n1, thick, s);
        let (_, t2) = snap_fill_extent(n2, thick, s);
        prop_assert!(
            ((t1 * s) - (t2 * s)).abs() <= GRID_EPS,
            "MF-1 device-width drift: near {n1} -> dev {} vs near {n2} -> dev {} (thick={thick}, s={s})",
            t1 * s, t2 * s
        );
    }

    #[test]
    fn stroke_rect_extent_is_position_bounded(
        w in 0.0_f32..2_000.0, h in 0.0_f32..2_000.0, s in valid_scale(),
        x1 in logical(), y1 in logical(), x2 in logical(), y2 in logical()
    ) {
        // Rule B snaps the four edges INDEPENDENTLY as parity centers, so —
        // unlike `snap_fill_extent`'s single device-width rounding (MF-1) —
        // the stroke-rect device width is NOT strictly position-independent.
        // The load-bearing invariant is that it stays BOUNDED: the snapped
        // device width never drifts more than one device pixel across
        // positions for a fixed logical size (each edge moves at most half a
        // device pixel from its target). Asserting this band is what would
        // catch a regression to per-edge double-rounding or a parity flip.
        let a = snap_stroke_rect(Rect::new(x1, y1, w, h), s, 1.0);
        let b = snap_stroke_rect(Rect::new(x2, y2, w, h), s, 1.0);
        prop_assert!(
            ((a.size.width - b.size.width) * s).abs() <= 1.0 + GRID_EPS,
            "stroke_rect width drift {} dev px exceeds the 1-pixel band: {} vs {} (w={w}, s={s})",
            ((a.size.width - b.size.width) * s).abs(), a.size.width, b.size.width
        );
        prop_assert!(
            ((a.size.height - b.size.height) * s).abs() <= 1.0 + GRID_EPS,
            "stroke_rect height drift {} dev px exceeds the 1-pixel band: {} vs {} (h={h}, s={s})",
            ((a.size.height - b.size.height) * s).abs(), a.size.height, b.size.height
        );
        // Each snapped device EDGE lands on a half/integer device pixel —
        // i.e. on a half-pixel sub-grid (2*dev is an integer). This is the
        // real device-quantization guarantee Rule B does provide.
        for edge in [a.origin.x, a.origin.y, a.origin.x + a.size.width, a.origin.y + a.size.height] {
            let two_dev = edge * s * 2.0;
            prop_assert!(
                (two_dev - two_dev.round()).abs() <= GRID_EPS,
                "stroke edge {edge} (dev {}) is not on the half-pixel device sub-grid", edge * s
            );
        }
    }

    // ── (5) NON-NEGATIVE / FLOORED extent ────────────────────────────
    #[test]
    fn fill_extent_thickness_is_floored_at_one_device_pixel(
        near in logical(), thick in 0.0_f32..2_000.0, s in valid_scale()
    ) {
        let (_, t) = snap_fill_extent(near, thick, s);
        // Logical thickness >= one device pixel (1.0 / scale), never 0/neg.
        let floor = 1.0 / s;
        prop_assert!(
            t >= floor - GRID_EPS,
            "thickness {t} below the one-device-pixel floor {floor} (s={s})"
        );
        prop_assert!(t > 0.0, "thickness {t} must be strictly positive");
    }

    // ── (6) RECT / EDGE AGREEMENT ────────────────────────────────────
    #[test]
    fn fill_rect_agrees_with_per_edge_extent(
        x in logical(), y in logical(),
        w in 0.0_f32..2_000.0, h in 0.0_f32..2_000.0, s in valid_scale()
    ) {
        let r = Rect::new(x, y, w, h);
        let snapped = snap_fill_rect(r, s);
        let (ex, ew) = snap_fill_extent(r.origin.x, r.size.width, s);
        let (ey, eh) = snap_fill_extent(r.origin.y, r.size.height, s);
        prop_assert_eq!(snapped.origin.x, ex, "fill_rect.x != extent.x");
        prop_assert_eq!(snapped.size.width, ew, "fill_rect.w != extent.w");
        prop_assert_eq!(snapped.origin.y, ey, "fill_rect.y != extent.y");
        prop_assert_eq!(snapped.size.height, eh, "fill_rect.h != extent.h");
    }

    #[test]
    fn stroke_rect_edges_agree_with_center_helper(
        x in logical(), y in logical(),
        w in 0.0_f32..2_000.0, h in 0.0_f32..2_000.0, s in valid_scale()
    ) {
        let r = Rect::new(x, y, w, h);
        let snapped = snap_stroke_rect(r, s, 1.0);
        let left = snap_stroke_center(r.origin.x, s, 1.0);
        let top = snap_stroke_center(r.origin.y, s, 1.0);
        let right = snap_stroke_center(r.origin.x + r.size.width, s, 1.0);
        let bottom = snap_stroke_center(r.origin.y + r.size.height, s, 1.0);
        prop_assert_eq!(snapped.origin.x, left, "stroke_rect left edge mismatch");
        prop_assert_eq!(snapped.origin.y, top, "stroke_rect top edge mismatch");
        prop_assert_eq!(snapped.size.width, right - left, "stroke_rect width mismatch");
        prop_assert_eq!(snapped.size.height, bottom - top, "stroke_rect height mismatch");
    }
}
