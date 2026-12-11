//! [`Insets`] — top/right/bottom/left padding-style edge offsets.

/// Edge insets in logical pixels, in CSS order: top, right, bottom, left.
///
/// `Insets` represents an inward offset for each edge of a rectangle, used
/// for padding, margin, and border-thickness computations. All fields are
/// `f32`.
///
/// `Default::default()` returns zero on all four edges.
///
/// # Example
///
/// ```
/// use openapp_geo::Insets;
///
/// let pad = Insets { top: 4.0, right: 8.0, bottom: 4.0, left: 8.0 };
/// assert_eq!(pad.top, 4.0);
/// assert_eq!(pad.left, 8.0);
/// assert_eq!(Insets::default(), Insets { top: 0.0, right: 0.0, bottom: 0.0, left: 0.0 });
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    /// Inset from the top edge.
    pub top: f32,
    /// Inset from the right edge.
    pub right: f32,
    /// Inset from the bottom edge.
    pub bottom: f32,
    /// Inset from the left edge.
    pub left: f32,
}

impl Insets {
    /// Zero insets on all four edges.
    ///
    /// Equivalent to [`Insets::default`], exposed as a `const` so it can
    /// initialise other `const` items.
    pub const ZERO: Insets = Insets {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    /// The same inset on all four edges — the common "uniform padding" case.
    ///
    /// `const` so it can initialise other `const` items.
    ///
    /// ```
    /// use openapp_geo::Insets;
    /// assert_eq!(Insets::uniform(8.0), Insets { top: 8.0, right: 8.0, bottom: 8.0, left: 8.0 });
    /// ```
    pub const fn uniform(all: f32) -> Insets {
        Insets {
            top: all,
            right: all,
            bottom: all,
            left: all,
        }
    }

    /// Symmetric insets: `vertical` on the top/bottom edges, `horizontal` on
    /// the left/right edges — the common "row/column padding" case.
    ///
    /// `const` so it can initialise other `const` items.
    ///
    /// ```
    /// use openapp_geo::Insets;
    /// assert_eq!(
    ///     Insets::symmetric(4.0, 12.0),
    ///     Insets { top: 4.0, right: 12.0, bottom: 4.0, left: 12.0 },
    /// );
    /// ```
    pub const fn symmetric(vertical: f32, horizontal: f32) -> Insets {
        Insets {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }
}

/// Resolved, finite, nonnegative content insets shared by measurement and placement.
///
/// Unlike raw [`Insets`] (also used for margins), this value has padding semantics.
/// It allocates nothing and preserves unbounded layout constraints. Widgets resolve
/// their existing style/signal inputs before constructing this value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContentInsets(Insets);

impl crate::MemoEq for ContentInsets {
    fn memo_eq(&self, other: &Self) -> bool {
        crate::MemoEq::memo_eq(&self.0, &other.0)
    }
}

impl ContentInsets {
    /// Normalize physical padding. Negative and non-finite sides become zero.
    #[inline]
    pub fn new(insets: Insets) -> Self {
        Self(Insets {
            top: crate::finitize_length(insets.top),
            right: crate::finitize_length(insets.right),
            bottom: crate::finitize_length(insets.bottom),
            left: crate::finitize_length(insets.left),
        })
    }
    /// Add logical edges before normalization, using the resolved direction.
    #[inline]
    pub fn directed(
        insets: Insets,
        start: f32,
        end: f32,
        direction: crate::LayoutDirection,
    ) -> Self {
        let (left, right) = if direction.is_rtl() {
            (end, start)
        } else {
            (start, end)
        };
        Self::new(Insets {
            left: insets.left + left,
            right: insets.right + right,
            ..insets
        })
    }
    /// The normalized physical sides, for layout engines and specialized consumers.
    #[inline]
    pub fn edges(self) -> Insets {
        self.0
    }
    /// Total horizontal reservation, saturating finite overflow.
    #[inline]
    pub fn horizontal(self) -> f32 {
        (self.0.left + self.0.right).min(f32::MAX)
    }
    /// Total vertical reservation, saturating finite overflow.
    #[inline]
    pub fn vertical(self) -> f32 {
        (self.0.top + self.0.bottom).min(f32::MAX)
    }
    /// Limit each edge to a concrete viewport extent for geometry consumers.
    /// This leaves the resulting empty content at the viewport edge, while raw
    /// insets remain available for intrinsic measurement before bounds exist.
    #[inline]
    pub fn bounded(self, size: crate::Size) -> Self {
        let w = size.width.max(0.0);
        let h = size.height.max(0.0);
        Self(Insets {
            left: self.0.left.min(w),
            right: self.0.right.min(w),
            top: self.0.top.min(h),
            bottom: self.0.bottom.min(h),
        })
    }
    /// Deflate a size, flooring empty content at zero. Positive infinity survives.
    #[inline]
    pub fn deflate(self, size: crate::Size) -> crate::Size {
        crate::Size {
            width: (size.width - self.horizontal()).max(0.0),
            height: (size.height - self.vertical()).max(0.0),
        }
    }
    /// Add reserved edges to measured content. Infinite content remains unbounded.
    #[inline]
    pub fn expand(self, size: crate::Size) -> crate::Size {
        fn add(value: f32, extra: f32) -> f32 {
            if value == f32::INFINITY {
                value
            } else {
                (value.max(0.0) + extra).min(f32::MAX)
            }
        }
        crate::Size {
            width: add(size.width, self.horizontal()),
            height: add(size.height, self.vertical()),
        }
    }
    /// Deflate both constraint bounds, retaining their ordering and unbounded maxima.
    #[inline]
    pub fn constraints(self, constraints: crate::BoxConstraints) -> crate::BoxConstraints {
        let min = self.deflate(constraints.min);
        let max = self.deflate(constraints.max);
        crate::BoxConstraints {
            min,
            max: crate::Size {
                width: max.width.max(min.width),
                height: max.height.max(min.height),
            },
        }
    }
    /// Translate a content point outward by the requested inset edges.
    /// Unlike content_rect, this is an unclamped coordinate conversion: it
    /// preserves offscreen points and does not require an allocated size.
    #[inline]
    pub fn content_to_outer<S>(self, point: crate::space::Point<S>) -> crate::space::Point<S> {
        crate::space::Point::new(point.x + self.0.left, point.y + self.0.top)
    }
    /// Translate an outer point into content coordinates without clipping.
    /// Callers apply window origins and scrolling at their own mapping boundary.
    #[inline]
    pub fn outer_to_content<S>(self, point: crate::space::Point<S>) -> crate::space::Point<S> {
        crate::space::Point::new(point.x - self.0.left, point.y - self.0.top)
    }
    /// Content rectangle inside an outer box. Oversized leading padding stops at
    /// the box's far edge; content dimensions cannot become negative.
    #[inline]
    pub fn content_rect<S>(self, bounds: crate::space::Rect<S>) -> crate::space::Rect<S> {
        crate::space::Rect {
            origin: crate::space::Point::new(
                bounds.origin.x + self.0.left.min(bounds.size.width.max(0.0)),
                bounds.origin.y + self.0.top.min(bounds.size.height.max(0.0)),
            ),
            size: self.deflate(bounds.size),
        }
    }
}

#[cfg(test)]
mod content_tests {
    use super::*;
    use crate::{BoxConstraints, LayoutDirection, Rect, Size};
    #[test]
    fn zero_is_identity() {
        let p = ContentInsets::default();
        let r = Rect::new(7.0, 9.0, 30.0, 40.0);
        assert_eq!(p.content_rect(r), r);
        assert_eq!(p.expand(r.size), r.size);
    }
    #[test]
    fn asymmetric_measure_and_placement_agree() {
        let p = ContentInsets::new(Insets {
            left: 3.0,
            right: 7.0,
            top: 5.0,
            bottom: 11.0,
        });
        let r = Rect::new(10.0, 20.0, 50.0, 60.0);
        assert_eq!(p.content_rect(r), Rect::new(13.0, 25.0, 40.0, 44.0));
        assert_eq!(p.expand(p.deflate(r.size)), r.size);
    }
    #[test]
    fn invalid_edges_are_zero() {
        assert_eq!(
            ContentInsets::new(Insets {
                left: f32::NAN,
                right: f32::INFINITY,
                top: f32::NEG_INFINITY,
                bottom: -3.0
            }),
            ContentInsets::default()
        );
    }
    #[test]
    fn oversized_padding_has_bounded_origin_and_empty_content() {
        assert_eq!(
            ContentInsets::new(Insets::uniform(100.0))
                .content_rect(Rect::new(2.0, 3.0, 20.0, 30.0)),
            Rect::new(22.0, 33.0, 0.0, 0.0)
        );
    }
    #[test]
    fn logical_edges_resolve_before_normalization() {
        let raw = Insets {
            left: -2.0,
            right: 8.0,
            ..Insets::ZERO
        };
        assert_eq!(
            ContentInsets::directed(raw, 5.0, -3.0, LayoutDirection::Ltr).edges(),
            Insets {
                left: 3.0,
                right: 5.0,
                ..Insets::ZERO
            }
        );
        assert_eq!(
            ContentInsets::directed(raw, 5.0, -3.0, LayoutDirection::Rtl).edges(),
            Insets {
                left: 0.0,
                right: 13.0,
                ..Insets::ZERO
            }
        );
    }
    #[test]
    fn unbounded_constraints_stay_unbounded() {
        let p = ContentInsets::new(Insets::uniform(8.0));
        let c = p.constraints(BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: f32::INFINITY,
                height: 40.0,
            },
        });
        assert_eq!(
            c.max,
            Size {
                width: f32::INFINITY,
                height: 24.0
            }
        );
        assert_eq!(p.expand(c.max).width, f32::INFINITY);
    }
    #[test]
    fn finite_extreme_totals_do_not_overflow() {
        let p = ContentInsets::new(Insets::uniform(f32::MAX));
        assert_eq!(p.horizontal(), f32::MAX);
        assert_eq!(p.vertical(), f32::MAX);
        assert_eq!(
            p.expand(Size {
                width: 1.0,
                height: 1.0
            }),
            Size {
                width: f32::MAX,
                height: f32::MAX
            }
        );
    }
    #[test]
    fn malformed_constraints_remain_ordered() {
        let p = ContentInsets::new(Insets::uniform(1.0));
        let c = p.constraints(BoxConstraints {
            min: Size {
                width: 20.0,
                height: 10.0,
            },
            max: Size {
                width: 0.0,
                height: 0.0,
            },
        });
        assert_eq!(c.min, c.max);
    }
}

#[cfg(test)]
mod point_translation_tests {
    use super::*;
    use crate::{Point, Rect, Size};
    #[test]
    fn asymmetric_point_translation_round_trips_offscreen_coordinates() {
        let p = ContentInsets::new(Insets {
            left: 3.0,
            right: 7.0,
            top: 5.0,
            bottom: 11.0,
        });
        for point in [
            Point::ZERO,
            Point::new(-100.0, 900.0),
            Point::new(42.0, -73.0),
        ] {
            let outer = p.content_to_outer(point);
            assert_eq!(outer, Point::new(point.x + 3.0, point.y + 5.0));
            assert_eq!(p.outer_to_content(outer), point);
        }
    }
    #[test]
    fn coordinate_translation_does_not_clamp_like_a_concrete_rectangle() {
        let p = ContentInsets::new(Insets::uniform(16.0));
        assert_eq!(p.content_to_outer(Point::ZERO), Point::new(16.0, 16.0));
        assert_eq!(
            p.content_rect(Rect::new(0.0, 0.0, 0.0, 0.0)).origin,
            Point::ZERO
        );
    }
    #[test]
    fn optical_trim_uses_inverse_offset_and_keeps_width() {
        let trim = ContentInsets::new(Insets {
            top: 7.0,
            bottom: 3.0,
            ..Insets::ZERO
        });
        assert_eq!(
            trim.outer_to_content(Point::new(100.0, 50.0)),
            Point::new(100.0, 43.0)
        );
        assert_eq!(
            trim.deflate(Size {
                width: f32::INFINITY,
                height: 40.0
            }),
            Size {
                width: f32::INFINITY,
                height: 30.0
            }
        );
    }
    #[test]
    fn invalid_edges_do_not_poison_point_translation() {
        let p = ContentInsets::new(Insets {
            left: f32::NAN,
            top: f32::INFINITY,
            right: -5.0,
            bottom: f32::NEG_INFINITY,
        });
        let point = Point::new(100.0, -20.0);
        assert_eq!(p.content_to_outer(point), point);
        assert_eq!(p.outer_to_content(point), point);
    }
}
