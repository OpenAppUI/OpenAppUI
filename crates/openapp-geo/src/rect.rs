//! [`Rect`] — an axis-aligned rectangle.

use crate::{
    space::{Point, Rect},
    Size,
};

impl<S> Rect<S> {
    /// Bounding union. Degenerate rectangles retain their origin (including
    /// zero-sized carets). Negative extents contribute only their origin.
    /// Arithmetic uses f64 and clamps every returned component to finite f32;
    /// NaN coordinates become zero and infinities saturate at the finite limit.
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        let finite = |v: f64| {
            if v.is_nan() {
                0.0
            } else {
                v.clamp(-f64::from(f32::MAX), f64::from(f32::MAX))
            }
        };
        let axis = |a: f32, extent_a: f32, b: f32, extent_b: f32| {
            let a = finite(f64::from(a));
            let b = finite(f64::from(b));
            let lo = a.min(b);
            let hi = finite(a + finite(f64::from(extent_a)).max(0.0))
                .max(finite(b + finite(f64::from(extent_b)).max(0.0)));
            (lo as f32, finite(hi - lo).max(0.0) as f32)
        };
        let (x, w) = axis(
            self.origin.x,
            self.size.width,
            other.origin.x,
            other.size.width,
        );
        let (y, h) = axis(
            self.origin.y,
            self.size.height,
            other.origin.y,
            other.size.height,
        );
        Self::new(x, y, w, h)
    }

    /// Fold bounding unions in iterator order; an empty iterator has no bounds.
    pub fn union_all(rects: impl IntoIterator<Item = Self>) -> Option<Self> {
        rects.into_iter().reduce(Self::union)
    }

    /// Resolve a uniform corner radius against this allocation.
    ///
    /// Non-finite or negative radii become zero (square corners). A finite
    /// radius is capped at half the shorter nonnegative finite extent; an
    /// empty or non-finite extent therefore yields zero. This only resolves
    /// the radius: it does not alter the rectangle, reserve border space,
    /// or change a widget's hit target. Paint and rounded child clips use
    /// the same result. The rectangle's origin does not affect its radius.
    ///
    /// ```
    /// use openapp_geo::Rect;
    /// let box_rect = Rect::new(10.0, 20.0, 20.0, 8.0);
    /// assert_eq!(box_rect.normalized_corner_radius(100.0), 4.0);
    /// assert_eq!(box_rect.normalized_corner_radius(f32::INFINITY), 0.0);
    /// ```
    #[inline]
    #[must_use]
    pub fn normalized_corner_radius(&self, radius: f32) -> f32 {
        crate::finitize_length(radius)
            .min(crate::finitize_length(self.size.width) * 0.5)
            .min(crate::finitize_length(self.size.height) * 0.5)
    }

    /// The radius that makes this rectangle a CAPSULE — half its shorter
    /// extent, the one spelling of "fully rounded" in the framework.
    ///
    /// A capsule is a SHAPE, not a token: its radius is defined by the box it
    /// rounds, so it does not move with the theme's corner-radius ramp and must
    /// never be written as a literal that happens to equal half the box today
    /// (a search field at `14.0`, a stepper at `h / 2.0`) — the literal
    /// silently stops being a capsule the moment the box resizes, and
    /// a token would clamp straight back onto this value and look like it had
    /// been honoured. Every pill in the framework reads it from here: search
    /// fields, capsule buttons, slider / progress tracks, badge and chip pills.
    ///
    /// Degenerate boxes round to zero, exactly as
    /// [`Self::normalized_corner_radius`] resolves them.
    ///
    /// ```
    /// use openapp_geo::Rect;
    /// let pill = Rect::new(0.0, 0.0, 80.0, 28.0);
    /// assert_eq!(pill.capsule_radius(), 14.0);
    /// // The same value the painter would clamp an over-large radius to.
    /// assert_eq!(pill.capsule_radius(), pill.normalized_corner_radius(f32::MAX));
    /// assert_eq!(Rect::new(0.0, 0.0, 10.0, f32::NAN).capsule_radius(), 0.0);
    /// ```
    #[inline]
    #[must_use]
    pub fn capsule_radius(&self) -> f32 {
        self.normalized_corner_radius(f32::MAX)
    }

    /// Test whether a point lies inside this rectangle, half-open.
    ///
    /// The boundary semantic is **inclusive on the `origin` (min) edges and
    /// exclusive on the `origin + size` (max) edges** — i.e. the rectangle
    /// covers the region `[x, x + w) × [y, y + h)`. This matches CSS layout
    /// and AppKit's `NSPointInRect`, and ensures that two adjacent rects
    /// sharing an edge never both report a hit on the shared boundary.
    ///
    /// Empty rectangles (`width <= 0.0` or `height <= 0.0`) contain no
    /// points.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{Point, Rect};
    ///
    /// let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    /// assert!(r.contains(Point::new (  0.0,  0.0 )));   // origin: included
    /// assert!(r.contains(Point::new (  5.0,  5.0 )));   // interior
    /// assert!(!r.contains(Point::new (  10.0,  10.0 ))); // far corner: excluded
    /// assert!(!r.contains(Point::new (  10.0,  5.0 ))); // right edge: excluded
    /// ```
    #[inline]
    pub fn contains(&self, p: Point<S>) -> bool {
        p.x >= self.origin.x
            && p.x < self.origin.x + self.size.width
            && p.y >= self.origin.y
            && p.y < self.origin.y + self.size.height
    }

    /// Test whether two rectangles share interior area.
    ///
    /// Returns `true` when the rectangles overlap on a region of strictly
    /// positive area. Two rectangles that meet only on an edge or a corner
    /// (zero-area touch) return `false`. Empty rectangles never intersect
    /// anything.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::Rect;
    ///
    /// let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    /// let b = Rect::new(5.0, 5.0, 10.0, 10.0);
    /// let c = Rect::new(20.0, 20.0, 10.0, 10.0);
    /// assert!(a.intersects(b));
    /// assert!(!a.intersects(c));
    /// ```
    #[inline]
    pub fn intersects(&self, other: Rect<S>) -> bool {
        if self.size.width <= 0.0
            || self.size.height <= 0.0
            || other.size.width <= 0.0
            || other.size.height <= 0.0
        {
            return false;
        }
        let ax0 = self.origin.x;
        let ay0 = self.origin.y;
        let ax1 = ax0 + self.size.width;
        let ay1 = ay0 + self.size.height;
        let bx0 = other.origin.x;
        let by0 = other.origin.y;
        let bx1 = bx0 + other.size.width;
        let by1 = by0 + other.size.height;
        ax0 < bx1 && bx0 < ax1 && ay0 < by1 && by0 < ay1
    }

    /// Compute the rectangular intersection with another rectangle.
    ///
    /// Returns `Some(Rect)` of the overlap region, or `None` when the
    /// rectangles are disjoint (no shared area). Touching rectangles that
    /// share only an edge return `None` because the overlap region has zero
    /// area in at least one dimension.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::Rect;
    ///
    /// let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    /// let b = Rect::new(5.0, 5.0, 10.0, 10.0);
    /// let i = a.intersection(b).unwrap();
    /// assert_eq!(i, Rect::new(5.0, 5.0, 5.0, 5.0));
    ///
    /// let disjoint = Rect::new(20.0, 20.0, 5.0, 5.0);
    /// assert_eq!(a.intersection(disjoint), None);
    /// ```
    #[inline]
    pub fn intersection(&self, other: Rect<S>) -> Option<Rect<S>> {
        if !self.intersects(other) {
            return None;
        }
        let x0 = self.origin.x.max(other.origin.x);
        let y0 = self.origin.y.max(other.origin.y);
        let x1 = (self.origin.x + self.size.width).min(other.origin.x + other.size.width);
        let y1 = (self.origin.y + self.size.height).min(other.origin.y + other.size.height);
        Some(Rect {
            origin: Point::new(x0, y0),
            size: Size {
                width: x1 - x0,
                height: y1 - y0,
            },
        })
    }

    /// Shrink the rectangle uniformly by `by` logical pixels on each edge.
    ///
    /// Use a negative value to grow. The result's origin moves by `(by, by)`
    /// and its size shrinks by `2 * by` in each axis. No clamp is applied,
    /// so an over-large inset can produce a negative-area rectangle (which
    /// the rest of the API treats as empty).
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::Rect;
    ///
    /// let r = Rect::new(10.0, 10.0, 100.0, 80.0).inset(5.0);
    /// assert_eq!(r, Rect::new(15.0, 15.0, 90.0, 70.0));
    /// ```
    #[inline]
    pub fn inset(&self, by: f32) -> Rect<S> {
        Rect {
            origin: Point::new(self.origin.x + by, self.origin.y + by),
            size: Size {
                width: self.size.width - 2.0 * by,
                height: self.size.height - 2.0 * by,
            },
        }
    }

    /// Translate the rectangle by `(dx, dy)`. The size is unchanged.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::Rect;
    ///
    /// let r = Rect::new(0.0, 0.0, 10.0, 10.0).offset(3.0, 4.0);
    /// assert_eq!(r, Rect::new(3.0, 4.0, 10.0, 10.0));
    /// ```
    #[inline]
    pub fn offset(&self, dx: f32, dy: f32) -> Rect<S> {
        Rect {
            origin: Point::new(self.origin.x + dx, self.origin.y + dy),
            size: self.size,
        }
    }
}

/// Physical edge from which a rectangle reserves a content or affordance strip.
/// Logical leading/trailing policy is resolved by the caller's layout direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RectEdge {
    /// Reserve the leftmost strip.
    Left,
    /// Reserve the rightmost strip.
    Right,
    /// Reserve the top strip.
    Top,
    /// Reserve the bottom strip.
    Bottom,
}
impl crate::ReflexiveEq for RectEdge {}

impl<S> Rect<S> {
    /// Reserve an edge strip and a gap, returning `(strip, remaining_content)`.
    ///
    /// Extent and gap are finite nonnegative lengths, capped by available space.
    /// Invalid concrete dimensions become zero. Empty remaining content stays at
    /// the parent edge instead of moving beyond it. No allocation or state occurs.
    #[inline]
    pub fn split_edge(self, edge: RectEdge, extent: f32, gap: f32) -> (Rect<S>, Rect<S>) {
        let bounds = Rect::new(
            crate::finite_or(self.origin.x, 0.0),
            crate::finite_or(self.origin.y, 0.0),
            crate::finitize_length(self.size.width),
            crate::finitize_length(self.size.height),
        );
        let horizontal = matches!(edge, RectEdge::Left | RectEdge::Right);
        let span = if horizontal {
            bounds.size.width
        } else {
            bounds.size.height
        };
        let used = crate::finitize_length(extent).min(span);
        let gap = crate::finitize_length(gap).min(span - used);
        let remaining = (span - used - gap).max(0.0);
        let mut strip = bounds;
        let mut content = bounds;
        fn add(a: f32, b: f32) -> f32 {
            (f64::from(a) + f64::from(b)).clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32
        }
        match edge {
            RectEdge::Left => {
                strip.size.width = used;
                content.origin.x = add(bounds.origin.x, used + gap);
                content.size.width = remaining;
            }
            RectEdge::Right => {
                strip.origin.x = add(bounds.origin.x, span - used);
                strip.size.width = used;
                content.size.width = remaining;
            }
            RectEdge::Top => {
                strip.size.height = used;
                content.origin.y = add(bounds.origin.y, used + gap);
                content.size.height = remaining;
            }
            RectEdge::Bottom => {
                strip.origin.y = add(bounds.origin.y, span - used);
                strip.size.height = used;
                content.size.height = remaining;
            }
        }
        (strip, content)
    }

    /// Largest centered square no larger than the requested side or allocation.
    /// Invalid concrete sizes collapse to zero; the result stays finite.
    #[inline]
    pub fn centered_square(self, maximum_side: f32) -> Rect<S> {
        let bounds = self.split_edge(RectEdge::Left, 0.0, 0.0).1;
        let side = crate::finitize_length(maximum_side)
            .min(bounds.size.width)
            .min(bounds.size.height);
        let add = |origin: f32, offset: f32| {
            (f64::from(origin) + f64::from(offset)).clamp(f64::from(f32::MIN), f64::from(f32::MAX))
                as f32
        };
        Rect::new(
            add(bounds.origin.x, (bounds.size.width - side) * 0.5),
            add(bounds.origin.y, (bounds.size.height - side) * 0.5),
            side,
            side,
        )
    }

    /// An indexed cell in a uniform rectangular partition, without building a
    /// collection. Zero counts or out-of-range indices return None; invalid
    /// concrete extents collapse to zero. Row/column ordering belongs to callers.
    #[inline]
    pub fn grid_cell(
        self,
        columns: usize,
        rows: usize,
        column: usize,
        row: usize,
    ) -> Option<Rect<S>> {
        if columns == 0 || rows == 0 || column >= columns || row >= rows {
            return None;
        }
        let width = crate::finitize_length(self.size.width) / columns as f32;
        let height = crate::finitize_length(self.size.height) / rows as f32;
        let x = (f64::from(crate::finite_or(self.origin.x, 0.0)) + f64::from(width) * column as f64)
            .clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
        let y = (f64::from(crate::finite_or(self.origin.y, 0.0)) + f64::from(height) * row as f64)
            .clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
        Some(Rect::new(x, y, width, height))
    }
}

#[cfg(test)]
mod region_tests {
    use super::*;
    use crate::Rect;
    #[test]
    fn strips_and_gaps_partition_each_axis() {
        let r = Rect::new(10.0, 20.0, 100.0, 80.0);
        let cases = [
            (
                RectEdge::Left,
                Rect::new(10.0, 20.0, 12.0, 80.0),
                Rect::new(25.0, 20.0, 85.0, 80.0),
            ),
            (
                RectEdge::Right,
                Rect::new(98.0, 20.0, 12.0, 80.0),
                Rect::new(10.0, 20.0, 85.0, 80.0),
            ),
            (
                RectEdge::Top,
                Rect::new(10.0, 20.0, 100.0, 12.0),
                Rect::new(10.0, 35.0, 100.0, 65.0),
            ),
            (
                RectEdge::Bottom,
                Rect::new(10.0, 88.0, 100.0, 12.0),
                Rect::new(10.0, 20.0, 100.0, 65.0),
            ),
        ];
        for (edge, strip, rest) in cases {
            assert_eq!(r.split_edge(edge, 12.0, 3.0), (strip, rest));
        }
    }
    #[test]
    fn oversized_reservations_do_not_escape() {
        let r = Rect::new(10.0, 20.0, 4.0, 3.0);
        for edge in [
            RectEdge::Left,
            RectEdge::Right,
            RectEdge::Top,
            RectEdge::Bottom,
        ] {
            let (strip, rest) = r.split_edge(edge, 100.0, 100.0);
            assert_eq!(strip, r);
            assert!(rest.origin.x >= 10.0 && rest.origin.x <= 14.0);
            assert!(rest.origin.y >= 20.0 && rest.origin.y <= 23.0);
            assert!(rest.size.width == 0.0 || rest.size.height == 0.0);
        }
    }
    #[test]
    fn gap_is_capped_after_reservation() {
        assert_eq!(
            Rect::new(0.0, 0.0, 10.0, 5.0)
                .split_edge(RectEdge::Left, 8.0, 8.0)
                .1,
            Rect::new(10.0, 0.0, 0.0, 5.0)
        );
    }
    #[test]
    fn invalid_lengths_do_not_poison_regions() {
        for extent in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
            let (a, b) =
                Rect::new(0.0, 0.0, 10.0, 20.0).split_edge(RectEdge::Left, extent, f32::NAN);
            assert_eq!(a.size.width, 0.0);
            assert_eq!(b, Rect::new(0.0, 0.0, 10.0, 20.0));
        }
    }
    #[test]
    fn cells_preserve_nonzero_origin_and_order() {
        let r = Rect::new(10.0, 20.0, 90.0, 60.0);
        assert_eq!(
            r.grid_cell(3, 2, 2, 1),
            Some(Rect::new(70.0, 50.0, 30.0, 30.0))
        );
    }
    #[test]
    fn cell_indices_are_total() {
        let r = Rect::new(0.0, 0.0, 100.0, 100.0);
        for (cols, rows, col, row) in [
            (0, 1, 0, 0),
            (1, 0, 0, 0),
            (1, 1, usize::MAX, 0),
            (1, 1, 0, 1),
        ] {
            assert_eq!(r.grid_cell(cols, rows, col, row), None);
        }
    }
    #[test]
    fn cells_and_strips_are_finite_for_extreme_inputs() {
        let r = Rect::new(f32::MAX, f32::MAX, f32::MAX, f32::MAX);
        let (a, b) = r.split_edge(RectEdge::Left, f32::MAX, 1.0);
        for r in [a, b, r.grid_cell(2, 2, 1, 1).unwrap()] {
            assert!(
                r.origin.x.is_finite()
                    && r.origin.y.is_finite()
                    && r.size.width.is_finite()
                    && r.size.height.is_finite()
            );
        }
    }
    #[test]
    fn composed_regions_share_the_same_boundaries() {
        let outer = Rect::new(10.0, 20.0, 200.0, 100.0);
        let padded = crate::ContentInsets::new(crate::Insets::uniform(4.0)).content_rect(outer);
        let (footer, body) = padded.split_edge(RectEdge::Bottom, 20.0, 6.0);
        let (icon, label) = body.split_edge(RectEdge::Left, 16.0, 4.0);
        assert_eq!(footer.origin.y, 96.0);
        assert_eq!(body.size.height, 66.0);
        assert_eq!(label.origin.x, icon.origin.x + icon.size.width + 4.0);
    }
}

#[cfg(test)]
mod square_region_tests {
    use crate::Rect;
    #[test]
    fn square_fits_and_centers() {
        assert_eq!(
            Rect::new(17.0, 23.0, 100.0, 80.0).centered_square(32.0),
            Rect::new(51.0, 47.0, 32.0, 32.0)
        );
    }
    #[test]
    fn square_shrinks_to_short_axis() {
        assert_eq!(
            Rect::new(17.0, 23.0, 4.0, 6.0).centered_square(32.0),
            Rect::new(17.0, 24.0, 4.0, 4.0)
        );
    }
    #[test]
    fn square_invalid_sizes_are_empty() {
        let r = Rect::new(0.0, 0.0, f32::NAN, 10.0).centered_square(20.0);
        assert_eq!(r.size.width, 0.0);
        assert!(r.origin.x.is_finite() && r.origin.y.is_finite());
    }
}

#[cfg(test)]
mod radius_contract_tests {
    use crate::Rect;

    #[test]
    fn normalized_corner_radius_bounds_invalid_and_tiny_allocations() {
        for (width, height, expected) in [
            (20.0, 8.0, 4.0),
            (1.0, 20.0, 0.5),
            (20.0, 1.0, 0.5),
            (0.0, 8.0, 0.0),
            (-1.0, 8.0, 0.0),
            (8.0, f32::INFINITY, 0.0),
            (f32::NAN, 8.0, 0.0),
            (f32::MAX, f32::MAX, f32::MAX * 0.5),
        ] {
            let bounds = Rect::new(10.0, -20.0, width, height);
            assert_eq!(bounds.normalized_corner_radius(f32::MAX), expected);
            for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
                assert_eq!(bounds.normalized_corner_radius(invalid), 0.0);
            }
            assert_eq!(bounds.normalized_corner_radius(expected), expected);
        }
    }

    /// **The capsule is a shape, so nothing about the theme reaches it.**
    ///
    /// Pins the INVARIANT the token sweeps lean on: a capsule radius is half
    /// the box's shorter side whatever radius anyone asks for, so a ramp step
    /// tripled by `radius_ramp_reaches_every_rounded_rect` lands back on the
    /// same pixel — which is why a pill must be spelled as one and is exempt
    /// from the ramp, and why a literal that merely equals half the box today
    /// is a latent bug rather than a capsule.
    #[test]
    fn capsule_radius_is_half_the_short_side_whatever_the_ask() {
        for (w, h) in [(80.0, 28.0), (28.0, 80.0), (9.0, 9.0), (1.0, 1000.0)] {
            let r = Rect::new(3.0, 5.0, w, h);
            let half = w.min(h) * 0.5;
            assert_eq!(r.capsule_radius(), half);
            // Any ask at or above the capsule resolves to the capsule.
            for ask in [half, half + 1.0, half * 3.0, f32::MAX] {
                assert_eq!(r.normalized_corner_radius(ask), half, "{w}x{h} asked {ask}");
            }
            // The origin never enters it.
            assert_eq!(
                r.capsule_radius(),
                Rect::new(-90.0, 0.25, w, h).capsule_radius()
            );
        }
        // Degenerate boxes have no shape to round.
        for (w, h) in [
            (0.0, 10.0),
            (10.0, 0.0),
            (-4.0, 10.0),
            (f32::NAN, 10.0),
            (10.0, f32::INFINITY),
        ] {
            assert_eq!(Rect::new(0.0, 0.0, w, h).capsule_radius(), 0.0, "{w}x{h}");
        }
    }
}
