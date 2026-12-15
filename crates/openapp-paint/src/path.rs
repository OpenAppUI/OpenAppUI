//! Opaque path type. Paths are built with `PathBuilder`; the geometry is
//! backed by `skia_safe::Path` behind the `skia`
//! feature.

use openapp_geo::space::{Committed, Point as PaintPoint, Rect as PaintRect};

/// 2D path used by `Painter::fill_path` / `Painter::stroke_path`.
///
/// `Path` is an opaque, default-constructible value; the
/// internal Skia-backed storage is feature-gated. Public path-building
/// goes through `PathBuilder`.
#[derive(Clone, Debug)]
pub struct Path<S = Committed> {
    /// Crate-private; consumed by `SkiaPainter::fill_path` /
    /// `stroke_path` / `draw_shadow` when the `skia` feature is
    /// on. A default-constructed `Path` reads `None`; `PathBuilder::build`
    /// populates the field.
    #[cfg(feature = "skia")]
    pub(crate) skia: Option<skia_safe::Path>,
    pub(crate) _marker: core::marker::PhantomData<fn() -> S>,
}

/// A feature-INDEPENDENT path-segment IR.
///
/// A plain enum of geometry points — NOT a Skia type — so `PathBuilder` and
/// [`Path`] are constructible and round-trip in BOTH the default (no-skia) and
/// `skia` feature sets. [`PathBuilder::build`] lowers each variant onto
/// `skia_safe::PathBuilder` (under `#[cfg(feature = "skia")]`) exactly as the
/// internal SVG lowering precedent at `src/icon.rs:518-538`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathSegment<S = Committed> {
    /// Start a new subpath at `Point`.
    MoveTo(PaintPoint<S>),
    /// Straight line from the current point to `Point`.
    LineTo(PaintPoint<S>),
    /// Quadratic bezier with one control point.
    QuadTo {
        /// The single control point.
        ctrl: PaintPoint<S>,
        /// The end point.
        to: PaintPoint<S>,
    },
    /// Cubic bezier with two control points.
    CubicTo {
        /// The first control point.
        c1: PaintPoint<S>,
        /// The second control point.
        c2: PaintPoint<S>,
        /// The end point.
        to: PaintPoint<S>,
    },
    /// Close the current subpath back to its start.
    Close,
}

/// Accumulates [`PathSegment`]s via chainable by-value mutators, then lowers
/// them into a [`Path`] via [`PathBuilder::build`].
///
/// The accumulated `Vec<PathSegment>` is feature-INDEPENDENT; only
/// [`build`](PathBuilder::build) is feature-aware. Under
/// `#[cfg(feature = "skia")]` `build()` lowers the segments onto
/// `skia_safe::PathBuilder` (mirroring the `src/icon.rs:518-538` precedent) and
/// populates the resulting `Path`'s crate-private `skia` field; under no-skia it
/// yields a `Path` whose storage stays the `_marker` (identical degradation to
/// every Skia-gated primitive).
///
/// ```ignore
/// use openapp_geo::space::{Point, Committed};
/// type PaintPoint = Point<Committed>;
/// use openapp_paint::PathBuilder;
/// let triangle = PathBuilder::new()
///     .move_to(PaintPoint::new (  100.0,  40.0 ))
///     .line_to(PaintPoint::new (  160.0,  160.0 ))
///     .line_to(PaintPoint::new (  40.0,  160.0 ))
///     .close()
///     .build();
/// ```
#[derive(Clone, Debug)]
pub struct PathBuilder<S = Committed> {
    segments: Vec<PathSegment<S>>,
}

impl<S> Default for PathBuilder<S> {
    fn default() -> Self {
        Self {
            segments: Vec::new(),
        }
    }
}
impl<S> Default for Path<S> {
    fn default() -> Self {
        Self {
            #[cfg(feature = "skia")]
            skia: None,
            _marker: core::marker::PhantomData,
        }
    }
}
impl<S> PathBuilder<S> {
    /// Construct an empty builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a new subpath at `p`.
    pub fn move_to(mut self, p: PaintPoint<S>) -> Self {
        self.segments.push(PathSegment::MoveTo(p));
        self
    }

    /// Straight segment from the current point to `p`.
    pub fn line_to(mut self, p: PaintPoint<S>) -> Self {
        self.segments.push(PathSegment::LineTo(p));
        self
    }

    /// Quadratic bezier from the current point to `to` with control `ctrl`.
    pub fn quad_to(mut self, ctrl: PaintPoint<S>, to: PaintPoint<S>) -> Self {
        self.segments.push(PathSegment::QuadTo { ctrl, to });
        self
    }

    /// Cubic bezier from the current point to `to` with controls `c1` and `c2`.
    pub fn cubic_to(mut self, c1: PaintPoint<S>, c2: PaintPoint<S>, to: PaintPoint<S>) -> Self {
        self.segments.push(PathSegment::CubicTo { c1, c2, to });
        self
    }

    /// Close the current subpath back to its start point.
    pub fn close(mut self) -> Self {
        self.segments.push(PathSegment::Close);
        self
    }

    /// Append an axis-aligned rectangle as a closed subpath (a convenience that
    /// expands to `move_to` the top-left corner, three `line_to`s around the
    /// corners, then `close`).
    pub fn rect(self, rect: PaintRect<S>) -> Self {
        let x = rect.origin.x;
        let y = rect.origin.y;
        let w = rect.size.width;
        let h = rect.size.height;
        self.move_to(PaintPoint::new(x, y))
            .line_to(PaintPoint::new(x + w, y))
            .line_to(PaintPoint::new(x + w, y + h))
            .line_to(PaintPoint::new(x, y + h))
            .close()
    }

    /// Lower the accumulated segments into a [`Path`].
    ///
    /// Under `#[cfg(feature = "skia")]` this walks `self.segments` onto a fresh
    /// `skia_safe::PathBuilder` (the EXACT arm mapping of `src/icon.rs:518-538`:
    /// `MoveTo → move_to`, `LineTo → line_to`, `QuadTo → quad_to`,
    /// `CubicTo → cubic_to`, `Close → close`), calls `.detach()`, and writes the
    /// resulting `skia_safe::Path` into the new `Path`'s crate-private `skia`
    /// field. Under no-skia it returns an empty-geometry `Path` (the `skia` field
    /// does not exist in that cfg).
    pub fn build(self) -> Path<S> {
        #[cfg(feature = "skia")]
        {
            let mut builder = skia_safe::PathBuilder::new();
            for seg in &self.segments {
                match seg {
                    PathSegment::MoveTo(p) => {
                        builder.move_to((p.x, p.y));
                    }
                    PathSegment::LineTo(p) => {
                        builder.line_to((p.x, p.y));
                    }
                    PathSegment::QuadTo { ctrl, to } => {
                        builder.quad_to((ctrl.x, ctrl.y), (to.x, to.y));
                    }
                    PathSegment::CubicTo { c1, c2, to } => {
                        builder.cubic_to((c1.x, c1.y), (c2.x, c2.y), (to.x, to.y));
                    }
                    PathSegment::Close => {
                        builder.close();
                    }
                }
            }
            Path {
                skia: Some(builder.detach()),
                _marker: core::marker::PhantomData,
            }
        }
        #[cfg(not(feature = "skia"))]
        {
            let _ = &self.segments;
            Path::new()
        }
    }
}

impl<S> Path<S> {
    /// Construct an empty path.
    pub fn new() -> Self {
        Self::default()
    }

    /// Conservative axis-aligned bounding box of the path's geometry, or
    /// `None` for an empty/geometry-less path (and always under no-skia,
    /// where no geometry storage exists). The GEOMETRY box only — a stroke's
    /// width/caps extend past it by up to half the stroke width; callers
    /// (e.g. the MockPainter stroked-arc witnesses) outset accordingly if
    /// they need the inked extent.
    pub fn bounds(&self) -> Option<PaintRect<S>> {
        #[cfg(feature = "skia")]
        {
            let b = self.skia.as_ref()?.compute_tight_bounds();
            if b.width() <= 0.0 && b.height() <= 0.0 {
                return None;
            }
            Some(PaintRect {
                origin: PaintPoint::new(b.left(), b.top()),
                size: openapp_geo::Size {
                    width: b.width(),
                    height: b.height(),
                },
            })
        }
        #[cfg(not(feature = "skia"))]
        {
            None
        }
    }

    /// Build a `Path` whose geometry is the rounded rectangle `rect` with a
    /// uniform corner radius `radius` — the EXACT silhouette that
    /// [`crate::Painter::fill_rrect`] / [`crate::Painter::stroke_rrect`]
    /// rasterize. All three use [`PaintRect::normalized_corner_radius`]
    /// before lowering to Skia, so a shadow cast from this path traces the same box the fill /
    /// stroke paint (a plain rectangle at `radius <= 0.0`).
    ///
    /// This is the public path-construction entry point widgets use to cast
    /// a drop shadow from their real rounded box: `Container::paint` builds
    /// it from the committed bounds + `corner_radius` and hands it to
    /// [`crate::Painter::draw_shadow`] (whose Skia impl no-ops on a
    /// geometry-less [`Path::new`]). A non-finite or negative `radius`
    /// degrades to `0.0` (a square box) rather than reaching Skia with a
    /// garbage radius.
    ///
    /// Under no-skia this yields an empty-geometry `Path` (identical
    /// degradation to every Skia-gated primitive — there is no rasterizer to
    /// consume it).
    pub fn rounded_rect(rect: PaintRect<S>, radius: f32) -> Self {
        #[cfg(feature = "skia")]
        {
            let r = skia_safe::Rect::from_xywh(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            );
            let r_uniform = rect.normalized_corner_radius(radius);
            let rrect = skia_safe::RRect::new_rect_xy(r, r_uniform, r_uniform);
            Self {
                skia: Some(skia_safe::Path::rrect(rrect, None)),
                _marker: core::marker::PhantomData,
            }
        }
        #[cfg(not(feature = "skia"))]
        {
            let _ = (rect, radius);
            Self::new()
        }
    }

    /// Test-support seam: build a `Path` whose Skia geometry is the
    /// axis-aligned rectangle `rect`.
    ///
    /// A shortcut for tests that need a real rectangle path without going
    /// through [`PathBuilder`]. This seam lets the
    /// `test_support` ship-gates drive geometry-bearing primitives
    /// (`fill_path` / `stroke_path` / `draw_shadow`) over a real, non-empty
    /// footprint — e.g. the C3 `Shadow::spread` behavioral witness, which
    /// needs a real casting rect to measure the shadow footprint.
    ///
    /// Visibility: `pub` under `cfg(any(test, feature = "__test-support"))`
    /// per the crate's `*_for_test` precedent
    /// (`icon::rasterize_to_rgba_for_test`, `skia/painter.rs::for_test`);
    /// NOT part of the stable surface.
    #[cfg(all(feature = "skia", any(test, feature = "__test-support")))]
    pub fn rect_for_test(rect: PaintRect<S>) -> Self {
        let sk = skia_safe::Rect::from_xywh(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        );
        Self {
            skia: Some(skia_safe::Path::rect(sk, None)),
            _marker: core::marker::PhantomData,
        }
    }
}
