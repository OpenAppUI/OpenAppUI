//! Shared edge-scroll rate policy, originally used by SheetView.
use openapp_geo::space::{Local, Point as SpacePoint};
use openapp_geo::{Point, Size};
use std::time::Duration;
/// Auto-scroll driver tick period — the repeating [`interval`](crate::interval) cadence that steps
/// the offset while a latched drag overshoots the edge. `16ms` ≈ a 60fps repaint
/// beat: fast enough to read as continuous, coarse enough that the per-tick
/// reveal plus selection extension is not wasteful. Clamped
/// up to the timer scheduling floor ([`crate::interval`]'s `MIN_PERIOD`)
/// like any interval.
pub const AUTOSCROLL_PERIOD: Duration = Duration::from_millis(16);

/// Proportional gain: logical px the offset advances PER logical px of pointer
/// overshoot, PER tick, before clamping. `0.5` — a pointer 1 cell (~20px) past
/// the edge crawls; a pointer a screen past races (up to the max clamp). Excel's
/// distance-proportional feel.
pub const AUTOSCROLL_GAIN: f32 = 0.5;

/// Minimum per-tick step (logical px) once auto-scrolling engages — so a pointer
/// a hair past the edge still makes visible, steady progress rather than stalling
/// at a sub-pixel crawl.
pub const AUTOSCROLL_MIN_STEP: f32 = 8.0;

/// Maximum per-tick step (logical px) — caps a far-overshoot pointer so the sheet
/// never teleports whole screens per tick (a sane ceiling keeps the swept
/// selection legible as it grows).
pub const AUTOSCROLL_MAX_STEP: f32 = 64.0;

/// Signed pointer OVERSHOOT beyond the widget's painted rect — `size` at the
/// widget-local origin, `local` already in that space — per axis (`0` inside). Positive = past the RIGHT/BOTTOM edge (scroll right/down); negative =
/// past the LEFT/TOP edge (scroll left/up). Measured against the outer painted
/// bounds so the frozen HEADER bands — which live INSIDE `bounds` — never count as
/// "outside", while the RIGHT/BOTTOM
/// bounds edges coincide with the scrollable quadrant's far edges (frozen panes
/// are LEADING only). The offset the driver steps only ever moves the body
/// quadrant; paint zeroes the frozen quadrants' offset, so the frozen rows/cols
/// are never scrolled over.
pub fn autoscroll_overshoot(size: Size, local: SpacePoint<Local>) -> Point {
    let x = if local.x > size.width {
        local.x - size.width
    } else if local.x < 0.0 {
        local.x
    } else {
        0.0
    };
    let y = if local.y > size.height {
        local.y - size.height
    } else if local.y < 0.0 {
        local.y
    } else {
        0.0
    };
    Point::new(x, y)
}

/// Per-axis auto-scroll step: `overshoot` px mapped to an offset delta at
/// [`AUTOSCROLL_GAIN`], clamped to `[AUTOSCROLL_MIN_STEP, AUTOSCROLL_MAX_STEP]`
/// magnitude and re-signed. `0` overshoot ⇒ `0` step (that axis is not
/// auto-scrolling).
pub fn autoscroll_axis_step(overshoot: f32) -> f32 {
    if overshoot == 0.0 {
        return 0.0;
    }
    let mag = (overshoot.abs() * AUTOSCROLL_GAIN).clamp(AUTOSCROLL_MIN_STEP, AUTOSCROLL_MAX_STEP);
    if overshoot < 0.0 {
        -mag
    } else {
        mag
    }
}
