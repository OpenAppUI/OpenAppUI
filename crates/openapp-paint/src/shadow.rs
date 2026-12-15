//! Drop-shadow parameters.

use openapp_geo::Point;

use crate::Color;

/// Drop-shadow parameters consumed by [`crate::Painter::draw_shadow`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Shadow {
    /// Shadow color (alpha channel governs the shadow's opacity).
    // ROLE-REJECTED: this is the RESOLVED shadow. The paint leaf knows nothing
    // about themes, and `ShadowKey` hashes this colour to key rasterised
    // shadows — a cache key may never hold an unresolved value. The
    // role-capable DECLARATION is `openapp_style::ShadowStyle`, resolved at
    // `ComputedStyle::shadow(theme)` before it reaches this type.
    pub color: Color,
    /// Offset of the shadow relative to the casting path, in logical pixels.
    pub offset: Point,
    /// Gaussian blur radius in logical pixels.
    pub blur: f32,
    /// Outward expansion of the casting path, in logical pixels, before
    /// the blur is applied. Negative values contract the shadow.
    pub spread: f32,
}

impl Shadow {
    /// A shadow offset by `offset`, blurred by `blur`, in `color`, with no
    /// spread. The argument order is the shadow / border / outline family's:
    /// geometry first, the colour last.
    pub const fn new(offset: Point, blur: f32, color: Color) -> Self {
        Shadow {
            color,
            offset,
            blur,
            spread: 0.0,
        }
    }

    /// The shadow color.
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// The offset relative to the casting path, in logical pixels.
    pub const fn with_offset(mut self, offset: Point) -> Self {
        self.offset = offset;
        self
    }

    /// The Gaussian blur radius, in logical pixels.
    pub const fn with_blur(mut self, blur: f32) -> Self {
        self.blur = blur;
        self
    }

    /// The outward expansion before the blur; negative contracts.
    pub const fn with_spread(mut self, spread: f32) -> Self {
        self.spread = spread;
        self
    }

    /// The "no shadow" default: zero offset, zero blur, zero spread, fully
    /// transparent color.
    ///
    /// Used as the cascade-reset default for `Style::shadow` in
    /// the style cascade.
    pub const NONE: Shadow = Shadow {
        color: Color::from_rgba_u32(0x00_00_00_00),
        offset: Point::new(0.0, 0.0),
        blur: 0.0,
        spread: 0.0,
    };
}
