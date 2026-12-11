//! Stroke parameters for line rendering.

/// Stroke parameters controlling how an outline is rasterized:
/// bundles `width`, [`StrokeCap`], [`StrokeJoin`] and [`StrokePattern`]. The public stroke
/// surface — [`Painter::stroke_rect`](crate::Painter::stroke_rect),
/// [`Painter::stroke_rrect`](crate::Painter::stroke_rrect), and
/// [`Painter::stroke_path`](crate::Painter::stroke_path) — accepts a
/// caller-supplied `&Stroke`, and the Skia backend honors
/// its width/cap/join/pattern via the `build_stroke_paint` converter. Callers
/// that want the historical 1-pixel butt-miter stroke pass
/// [`Stroke::default`] — which is byte-identical to the backend fallback,
/// so the rendered pixels are unchanged.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Stroke {
    /// Stroke width in logical pixels.
    pub width: f32,
    /// End-cap style.
    pub cap: StrokeCap,
    /// Corner-join style.
    pub join: StrokeJoin,
    /// Repeating stroke pattern, measured relative to the stroke width.
    pub pattern: StrokePattern,
}

impl Default for Stroke {
    /// The blessed default stroke: a **1-pixel butt-miter** outline —
    /// `{ width: 1.0, cap: StrokeCap::Butt, join: StrokeJoin::Miter }`.
    ///
    /// This is byte-identical to the hard-coded fallback the Skia
    /// converter (`build_stroke_paint`, `skia/paint_convert.rs`) applies
    /// when no caller stroke is present, so `&Stroke::default()` at every
    /// migrated `stroke_*` call site is PIXEL-IDENTICAL to the pre-ST-1
    /// behavior. Do not change these values without re-blessing every
    /// stroke golden — the pixel-parity contract depends on it.
    fn default() -> Self {
        Stroke {
            width: 1.0,
            cap: StrokeCap::Butt,
            join: StrokeJoin::Miter,
            pattern: StrokePattern::Solid,
        }
    }
}

impl Stroke {
    /// The stroke width, in logical pixels.
    pub const fn with_width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// The end-cap style.
    pub const fn with_cap(mut self, cap: StrokeCap) -> Self {
        self.cap = cap;
        self
    }

    /// The corner-join style.
    pub const fn with_join(mut self, join: StrokeJoin) -> Self {
        self.join = join;
        self
    }

    /// The repeating stroke pattern.
    pub const fn with_pattern(mut self, pattern: StrokePattern) -> Self {
        self.pattern = pattern;
        self
    }
}

/// End-cap style for stroked lines. Stored on the [`Stroke`] struct;
/// consumed by `Painter::stroke_*` calls. `#[non_exhaustive]` so
/// future cap styles can be added without breaking match exhaustivity
/// in downstream `match` arms.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StrokeCap {
    /// Flat cap, terminating exactly at the endpoint.
    Butt,
    /// Round cap, extending past the endpoint by half the stroke width.
    Round,
    /// Square cap, extending past the endpoint by half the stroke width.
    Square,
}

/// Corner-join style for stroked paths. Sister enum of [`StrokeCap`]
/// stored on the [`Stroke`] struct. `#[non_exhaustive]` so future
/// joins can be added; downstream `match` arms must include `_ => ...`
/// fallbacks.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StrokeJoin {
    /// Sharp mitered join. May be clipped if the miter limit is exceeded.
    Miter,
    /// Round join.
    Round,
    /// Beveled (flat) join.
    Bevel,
}

/// Repeating line pattern shared by paths and widget borders. The painter uses
/// the selected pattern with the stroke width; widget border declarations carry
/// the same value so both paths describe the same visible line treatment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StrokePattern {
    /// Continuous outline.
    #[default]
    Solid,
    /// Three stroke-widths of ink followed by three of space, with flat caps.
    Dashed,
    /// Round dots one stroke-width across, with centers three widths apart.
    Dotted,
}
