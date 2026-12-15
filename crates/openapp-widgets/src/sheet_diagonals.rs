//! Physical diagonal cell strokes, clipped before they enter the paint stream.
use crate::{SheetCellBorder, SheetCellBorderPattern};
use openapp_geo::space::{Committed, Point, Rect};

/// A physical cell diagonal, independent of the sheet's text direction.
/// `Up` joins the bottom-left corner to the top-right; `Down` joins the
/// top-left to the bottom-right. These physical corner pairs stay unchanged
/// when a right-to-left sheet reverses column placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetCellDiagonal {
    /// Bottom left to top right.
    Up,
    /// Top left to bottom right.
    Down,
}

/// Independently styled diagonal strokes. These do not change cell padding,
/// track sizes, editor bounds or the physical perimeter's shared-edge rules.
/// A merged cell uses its anchor's strokes across the complete merged rectangle.
#[derive(Clone, Default)]
pub struct SheetCellDiagonals {
    /// Bottom left to top right.
    pub up: Option<SheetCellBorder>,
    /// Top left to bottom right.
    pub down: Option<SheetCellBorder>,
}

impl SheetCellBorder {
    /// Visit filled convex polygons for the visible part of a diagonal stroke.
    /// Polygons contain at most eight committed points, clipped to both the cell
    /// and viewport. The visitor borrows inline storage; no fragment list is
    /// allocated. Width clamps to 0.01–16 coordinate units, as for `fragments`.
    ///
    /// Dashes start at the full cell's left corner, so scrolling does not reset
    /// their phase. Subpixel or extremely dense patterns become continuous;
    /// work is bounded by the visible area, with at most 32,768 fragments.
    /// Double proportions describe the negative-normal stroke, gap, then the
    /// positive-normal stroke, using the left-to-right tangent's normal (-y,x).
    pub fn visit_diagonal_fragments(
        &self,
        rect: Rect<Committed>,
        clip: Rect<Committed>,
        direction: SheetCellDiagonal,
        mut visit: impl FnMut(&[Point<Committed>]),
    ) {
        let values = [
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
            clip.origin.x,
            clip.origin.y,
            clip.size.width,
            clip.size.height,
            self.width,
        ];
        if values.iter().any(|v| !v.is_finite())
            || rect.size.width <= 0.0
            || rect.size.height <= 0.0
            || clip.size.width <= 0.0
            || clip.size.height <= 0.0
            || self.width <= 0.0
        {
            return;
        }
        let [x, y, w, h, cx, cy, cw, ch, _] = values.map(f64::from);
        let bounds = [
            x.max(cx),
            y.max(cy),
            (x + w).min(cx + cw).min(f64::from(f32::MAX)),
            (y + h).min(cy + ch).min(f64::from(f32::MAX)),
        ];
        if bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
            return;
        }
        let length = w.hypot(h);
        let ty = match direction {
            SheetCellDiagonal::Down => h / length,
            SheetCellDiagonal::Up => -h / length,
        };
        // A centered parameter retains viewport precision when a very large
        // merged rectangle extends equally far outside both sides of the view.
        let mx = x + w / 2.0;
        let my = y + h / 2.0;
        let tx = w / length;
        // Projection onto the tangent bounds all possibly visible fragments.
        // The normal extrusion contributes zero tangent distance.
        let along = |px: f64, py: f64| (px - mx) * tx + (py - my) * ty;
        let ends = [
            along(bounds[0], bounds[1]),
            along(bounds[0], bounds[3]),
            along(bounds[2], bounds[1]),
            along(bounds[2], bounds[3]),
        ];
        let lo = ends
            .into_iter()
            .fold(f64::INFINITY, f64::min)
            .max(-length / 2.0);
        let hi = ends
            .into_iter()
            .fold(f64::NEG_INFINITY, f64::max)
            .min(length / 2.0);
        if hi <= lo {
            return;
        }
        let width = f64::from(self.width.clamp(0.01, 16.0));
        let mut strip = |a: f64, b: f64, low: f64, high: f64| {
            let at = |t: f64, n: f64| [tx.mul_add(t, mx) - ty * n, ty.mul_add(t, my) + tx * n];
            let quad = [at(a, low), at(b, low), at(b, high), at(a, high)];
            clipped(quad, bounds, &mut visit);
        };
        if self.pattern == SheetCellBorderPattern::Solid || width < 0.25 {
            strip(lo, hi, -width / 2.0, width / 2.0);
            return;
        }
        if self.pattern == SheetCellBorderPattern::Double {
            let parts = self.normalized_double_parts();
            strip(lo, hi, -width / 2.0, -width / 2.0 + width * parts[0]);
            strip(lo, hi, width / 2.0 - width * parts[2], width / 2.0);
            return;
        }
        let lengths = self.pattern.dash_lengths();
        let period = lengths.iter().sum::<f64>() * width;
        let phase = (lo.rem_euclid(period) + (length / 2.0).rem_euclid(period)).rem_euclid(period);
        let mut start = lo - phase;
        // Leave room for both fringe periods. Finite but enormous coordinates
        // can also lose period precision; never enter a non-advancing loop.
        if (hi - lo) / period * (lengths.len() / 2) as f64 > 32760.0 || start + period <= start {
            strip(lo, hi, -width / 2.0, width / 2.0);
            return;
        }
        let mut count = 0;
        while start < hi && count < 32768 {
            let mut offset = 0.0;
            for (i, part) in lengths.iter().enumerate() {
                let end = start + offset + part * width;
                if i % 2 == 0 {
                    let a = (start + offset).max(lo);
                    let b = end.min(hi);
                    if b > a {
                        strip(a, b, -width / 2.0, width / 2.0);
                        count += 1;
                    }
                }
                offset += part * width;
            }
            start += period;
        }
    }
}

// Sutherland–Hodgman for a convex quad and an axis-aligned rectangle. Their
// intersection has at most eight vertices; both work arrays stay on the stack.
fn clipped(quad: [[f64; 2]; 4], bounds: [f64; 4], visit: &mut impl FnMut(&[Point<Committed>])) {
    let mut points = [[0.0; 2]; 8];
    points[..4].copy_from_slice(&quad);
    let mut count = 4;
    for (side, &bound) in bounds.iter().enumerate() {
        let axis = side % 2;
        let inside = |p: [f64; 2]| {
            if side < 2 {
                p[axis] >= bound
            } else {
                p[axis] <= bound
            }
        };
        let mut next = [[0.0; 2]; 8];
        let mut len = 0;
        let mut previous = points[count - 1];
        let mut was_inside = inside(previous);
        for &point in &points[..count] {
            let is_inside = inside(point);
            if is_inside != was_inside {
                let t = (bound - previous[axis]) / (point[axis] - previous[axis]);
                let mut crossing = [
                    previous[0] + t * (point[0] - previous[0]),
                    previous[1] + t * (point[1] - previous[1]),
                ];
                crossing[axis] = bound;
                next[len] = crossing;
                len += 1;
            }
            if is_inside {
                next[len] = point;
                len += 1;
            }
            previous = point;
            was_inside = is_inside;
        }
        if len < 3 {
            return;
        }
        points = next;
        count = len;
    }
    let mut output = [Point::new(0.0, 0.0); 8];
    for (out, p) in output.iter_mut().zip(points).take(count) {
        *out = Point::new(
            (p[0] as f32).clamp(bounds[0] as f32, bounds[2] as f32),
            (p[1] as f32).clamp(bounds[1] as f32, bounds[3] as f32),
        );
    }
    visit(&output[..count]);
}
