//! Paint enum + supporting gradient / image-paint shapes.

use openapp_geo::space::{Committed, Point};
use openapp_geo::space::{ImagePixels, Rect};

use crate::{Color, Image};

/// Fill or stroke material consumed by `Painter` primitives.
///
/// `#[non_exhaustive]` — additional variants (e.g. pattern paints, sweep
/// gradients) may be added in later phases.
#[non_exhaustive]
#[derive(Clone, Debug)]
pub enum Paint<S = Committed> {
    /// A solid color fill.
    Solid(Color),
    /// A linear gradient between two points with positional color stops.
    LinearGradient(LinearGradient<S>),
    /// A radial gradient centered at a point with positional color stops.
    RadialGradient(RadialGradient<S>),
    /// An image fill, optionally clipped to a sub-rectangle of the image.
    Image(ImagePaint),
    /// A retained native repeating two-color mask, anchored to original source.
    Pattern(crate::PatternPaint<S>),
}

impl<S> Paint<S> {
    /// A fully-transparent solid paint.
    ///
    /// Used as the cascade-reset default for `Style::background` in
    /// the style cascade.
    pub const TRANSPARENT: Self = Paint::Solid(Color::from_rgba_u32(0x00_00_00_00));

    /// The colour of a [`Paint::Solid`] fill, or `None` for every other kind of
    /// paint (a gradient, an image).
    ///
    /// The one way a sibling crate asks "is this a flat colour, and which?":
    /// `Paint` is `#[non_exhaustive]` and matched only here, so a later variant
    /// decides its answer in this match rather than in a caller's wildcard arm.
    pub fn solid_color(&self) -> Option<Color> {
        match self {
            Paint::Solid(c) => Some(*c),
            Paint::LinearGradient(_)
            | Paint::RadialGradient(_)
            | Paint::Image(_)
            | Paint::Pattern(_) => None,
        }
    }

    /// Every colour this paint lays down, when that set is known: the one
    /// colour of a solid, each stop of a gradient (in stop order). `None` for
    /// an image fill, whose pixels are not known here.
    ///
    /// For callers that measure a fill (contrast against an ink) without
    /// caring how the colours are arranged.
    pub fn colors(&self) -> Option<Vec<Color>> {
        match self {
            Paint::Solid(c) => Some(vec![*c]),
            Paint::LinearGradient(g) => Some(g.stops.iter().map(|(_, c)| *c).collect()),
            Paint::RadialGradient(g) => Some(g.stops.iter().map(|(_, c)| *c).collect()),
            Paint::Image(_) => None,
            Paint::Pattern(pattern) => Some(vec![pattern.foreground, pattern.background]),
        }
    }

    /// This paint with its geometry read in coordinate space `T`: the same
    /// numbers re-tagged, for a caller that has already made the geometry
    /// local to `T` (a gradient's points; a solid or an image carries none).
    /// Matched here, so a later variant decides its own mapping.
    pub fn in_space<T>(self) -> Paint<T> {
        let point = |p: Point<S>| Point::<T>::new(p.x, p.y);
        match self {
            Paint::Solid(c) => Paint::Solid(c),
            Paint::LinearGradient(g) => {
                Paint::LinearGradient(LinearGradient::new(point(g.start), point(g.end), g.stops))
            }
            Paint::RadialGradient(g) => {
                Paint::RadialGradient(RadialGradient::new(point(g.center), g.radius, g.stops))
            }
            Paint::Image(image) => Paint::Image(image),
            Paint::Pattern(pattern) => Paint::Pattern(pattern.in_space()),
        }
    }
}

impl<S> Paint<S>
where
    LinearGradient<S>: PartialEq,
    RadialGradient<S>: PartialEq,
{
    /// Conservative value equality. A solid or a gradient equals a paint of
    /// the same kind with equal fields; an image fill is never reported
    /// equal (not even to itself), and neither are two paints of different
    /// kinds. `Paint` has no `PartialEq` because an image fill has no cheap
    /// value equality; a caller that only needs "certainly the same value"
    /// uses this.
    pub fn value_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Paint::Solid(a), Paint::Solid(b)) => a == b,
            (Paint::LinearGradient(a), Paint::LinearGradient(b)) => a == b,
            (Paint::RadialGradient(a), Paint::RadialGradient(b)) => a == b,
            (Paint::Pattern(a), Paint::Pattern(b)) => a.value_eq(b),
            (
                Paint::Solid(_)
                | Paint::LinearGradient(_)
                | Paint::RadialGradient(_)
                | Paint::Image(_)
                | Paint::Pattern(_),
                _,
            ) => false,
        }
    }
}

/// Linear gradient parameters. Stored on a
/// [`Paint::LinearGradient`] variant; consumed by `Painter::fill_*`
/// and `Painter::stroke_*` methods. Stop positions are normalized to
/// `[0.0, 1.0]` along the [`Self::start`] → [`Self::end`] axis.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct LinearGradient<S = Committed> {
    /// Start of the gradient axis (corresponds to stop position 0.0).
    pub start: Point<S>,
    /// End of the gradient axis (corresponds to stop position 1.0).
    pub end: Point<S>,
    /// Color stops as `(position, color)` pairs in `[0.0, 1.0]`.
    pub stops: Vec<(f32, Color)>,
}

impl<S> LinearGradient<S> {
    /// A gradient from `start` to `end` with `(position, color)` stops.
    pub fn new(start: Point<S>, end: Point<S>, stops: Vec<(f32, Color)>) -> Self {
        LinearGradient { start, end, stops }
    }
}

/// Radial gradient parameters. Companion to [`LinearGradient`] for
/// concentric paint fills. Consumed by `Painter::fill_*` /
/// `Painter::stroke_*` via the [`Paint::RadialGradient`] variant. Stop
/// positions are normalized along the radius from center (0.0) to
/// `radius` (1.0).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct RadialGradient<S = Committed> {
    /// Center of the gradient (corresponds to stop position 0.0).
    pub center: Point<S>,
    /// Outer radius in logical pixels (corresponds to stop position 1.0).
    pub radius: f32,
    /// Color stops as `(position, color)` pairs in `[0.0, 1.0]`.
    pub stops: Vec<(f32, Color)>,
}

impl<S> RadialGradient<S> {
    /// A gradient around `center` out to `radius` with `(position, color)` stops.
    pub fn new(center: Point<S>, radius: f32, stops: Vec<(f32, Color)>) -> Self {
        RadialGradient {
            center,
            radius,
            stops,
        }
    }
}

/// Image-fill parameters carried by the [`Paint::Image`] variant.
/// `image` names the source bitmap, `src` (optional) selects a
/// sub-rectangle to sample. Combined with the destination rectangle
/// at the `Painter::fill_*` call site to drive bitmap blits.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ImagePaint {
    /// The image to draw.
    pub image: Image,
    /// Optional source-pixel crop, independent of destination coordinates.
    /// `None` means use the full image bounds.
    ///
    /// ```compile_fail
    /// use openapp_paint::{Image, ImagePaint};
    /// use openapp_geo::space::{Window, Rect};
    /// let _ = ImagePaint::new(Image::new_empty()).with_src(Some(Rect::<Window>::new(0.0,0.0,4.0,4.0)));
    /// ```
    pub src: Option<Rect<ImagePixels>>,
}

impl ImagePaint {
    /// Fill with the whole of `image`.
    pub fn new(image: Image) -> Self {
        ImagePaint { image, src: None }
    }

    /// Sample only this source-pixel crop, or the whole image for `None`.
    pub fn with_src(mut self, src: impl Into<Option<Rect<ImagePixels>>>) -> Self {
        self.src = src.into();
        self
    }
}
