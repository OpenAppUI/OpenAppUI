//! Normalized, framework-owned composition style values.

use crate::Color;

/// A backdrop sampled before an element's own content in the composition graph.
///
/// Values normalize at construction. Software, print, legacy rendering and reduced
/// transparency use the declared opaque fallback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropMaterial {
    enabled: bool,
    sigma: f32,
    saturation: f32,
    tint: Color,
    fallback: Color,
}

impl BackdropMaterial {
    /// No backdrop operation; also the non-inherited style default.
    pub const NONE: Self = Self {
        enabled: false,
        sigma: 0.0,
        saturation: 1.0,
        // PALETTE-EXEMPT: paint-level disabled sentinel; openapp-style depends on
        // openapp-paint, so this foundational constant cannot consume its palette.
        tint: Color::rgba(0, 0, 0, 0),
        fallback: Color::rgb(0, 0, 0),
    };

    /// Construct a material with logical-pixel blur, saturation, tint and fallback.
    /// Nonfinite/negative sigma becomes zero; finite sigma caps at 64. Nonfinite
    /// saturation becomes one; finite saturation clamps to 0–2. Fallback is opaque.
    pub fn new(sigma: f32, saturation: f32, tint: Color, opaque_fallback: Color) -> Self {
        Self {
            enabled: true,
            sigma: if sigma.is_finite() {
                sigma.clamp(0.0, 64.0)
            } else {
                0.0
            },
            saturation: if saturation.is_finite() {
                saturation.clamp(0.0, 2.0)
            } else {
                1.0
            },
            tint,
            fallback: opaque_fallback.with_alpha(255),
        }
    }
    /// Whether this value requests a backdrop operation.
    pub const fn is_enabled(self) -> bool {
        self.enabled
    }
    /// Gaussian sigma in logical pixels, in 0–64.
    pub const fn blur_sigma(self) -> f32 {
        self.sigma
    }
    /// Linear-light saturation multiplier, in 0–2.
    pub const fn saturation(self) -> f32 {
        self.saturation
    }
    /// Straight sRGB tint, composited source-over after filtering.
    pub const fn tint(self) -> Color {
        self.tint
    }
    /// Fully opaque fallback for software, print and reduced transparency.
    pub const fn opaque_fallback(self) -> Color {
        self.fallback
    }
}
impl Default for BackdropMaterial {
    fn default() -> Self {
        Self::NONE
    }
}
impl openapp_geo::MemoEq for BackdropMaterial {
    fn memo_eq(&self, other: &Self) -> bool {
        self == other
    }
}

/// Whether a composition group starts a new transparent backdrop scope.
///
/// [`Self::Isolate`] keeps descendant [`BackdropMaterial`] operations from
/// sampling content outside the group. [`Self::Auto`] shares the enclosing
/// backdrop until another composition operation creates an isolated group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompositionIsolation {
    /// Share the enclosing scope unless group opacity requires isolation.
    #[default]
    Auto,
    /// Start transparent; descendants sample only earlier content in this group.
    Isolate,
}
openapp_geo::reflexive_eq!(CompositionIsolation);

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::MemoEq;
    #[test]
    fn material_normalization_is_total_and_fallback_is_opaque() {
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.] {
            let m = BackdropMaterial::new(
                invalid,
                f32::NAN,
                Color::rgba(1, 2, 3, 4),
                Color::rgba(5, 6, 7, 8),
            );
            assert_eq!(m.blur_sigma(), 0.);
            assert_eq!(m.saturation(), 1.);
            assert_eq!(m.opaque_fallback(), Color::rgb(5, 6, 7));
            assert!(m.memo_eq(&m));
        }
        assert_eq!(
            BackdropMaterial::new(100., 5., Color::default(), Color::default()).blur_sigma(),
            64.
        );
        assert_eq!(
            BackdropMaterial::new(0., -5., Color::default(), Color::default()).saturation(),
            0.
        );
        assert!(!BackdropMaterial::NONE.is_enabled());
        assert!(BackdropMaterial::new(0., 1., Color::default(), Color::default()).is_enabled());
    }
}
