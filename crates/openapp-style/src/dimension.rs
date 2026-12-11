//! [`Dimension`] — logical-pixel sizing for the box-sizing fields on
//! `openapp_widget::LayoutStyle` (`width` / `height` / `min_*` / `max_*`),
//! returned by `Widget::layout_style()`.

/// A logical-pixel dimension.
///
/// - `Px(v)` — a fixed value in logical pixels.
/// - `Percent(v)` — a fraction of the parent's resolved dimension. `1.0`
///   means 100%; `0.5` means 50%.
/// - `Auto` — defer to the layout engine. The default when a
///   `LayoutStyle` axis is unset.
///
/// `#[non_exhaustive]`: an app builds a `Dimension` and the framework reads
/// it; the framework's own crates read it through [`Self::px`] and
/// [`Self::resolve`] and never match on it outside this crate.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Dimension {
    /// Fixed dimension in logical pixels.
    Px(f32),
    /// Fraction of the parent's resolved dimension.
    Percent(f32),
    /// Defer sizing to the layout engine.
    Auto,
}

impl Dimension {
    /// The fixed length of a [`Dimension::Px`], in logical pixels; `None` for
    /// a percentage or `Auto`. The value is returned as stored (not
    /// finitized).
    pub fn px(self) -> Option<f32> {
        match self {
            Dimension::Px(v) => Some(v),
            Dimension::Percent(_) | Dimension::Auto => None,
        }
    }

    /// This dimension as a length in logical pixels against a container
    /// extent of `container`: a [`Dimension::Px`] is its own value, a
    /// [`Dimension::Percent`] is its fraction of `container`, and
    /// [`Dimension::Auto`] is `None` (the layout engine decides).
    ///
    /// A percentage of an indefinite base is `None` too, as in CSS: when
    /// `container` is not a finite, non-negative length there is nothing to
    /// take a fraction of. The result is not finitized; a caller that feeds a
    /// solve guards it (`openapp_geo::finitize_length`).
    pub fn resolve(self, container: f32) -> Option<f32> {
        match self {
            Dimension::Px(v) => Some(v),
            Dimension::Percent(f) if container.is_finite() && container >= 0.0 => {
                Some(f * container)
            }
            Dimension::Percent(_) | Dimension::Auto => None,
        }
    }
}

impl Default for Dimension {
    /// The default is [`Dimension::Auto`] — used as the cascade-reset
    /// default for every dimension field.
    fn default() -> Self {
        Self::Auto
    }
}

/// A bare `f32` is a fixed dimension in **logical pixels** — `300.0` means
/// `Dimension::Px(300.0)`. This is the ergonomic that lets a `Sizable` builder
/// (`impl Into<Dimension>`) accept `.width(300.0)` instead of the verbose
/// `.width(Dimension::Px(300.0))`. Bare numbers are pixels, never a fraction;
/// the explicit-fraction path is `Dimension::Percent`.
impl From<f32> for Dimension {
    fn from(v: f32) -> Self {
        Self::Px(v)
    }
}

/// A bare `i32` is a fixed dimension in **logical pixels** — `300` means
/// `Dimension::Px(300.0)` (the integer-literal call site `.width(300)`). The
/// value is widened to the stored `f32`, then wrapped in `Px`.
impl From<i32> for Dimension {
    fn from(v: i32) -> Self {
        Self::Px(v as f32)
    }
}

/// Ergonomic **whole-percent** constructor — the idiomatic stand-in for the
/// `40%` literal Rust cannot express (there is no postfix `%` operator).
///
/// `40.pct()` reads as "forty percent" and produces
/// [`Dimension::Percent`]`(0.40)` — a WHOLE percentage (so `100.pct()` is full
/// size), matching how sizes are usually stated rather than the raw `0.40`
/// fraction the variant stores. It composes with every `Sizable` builder
/// (which take `impl Into<Dimension>`), so the percent path is as terse as the
/// pixel path:
///
/// ```
/// use openapp_style::{Dimension, Pct};
/// assert_eq!(40.pct(), Dimension::Percent(0.40));
/// // container().width(40.pct())        // 40% of the parent
/// // modal_dialog(open, body).width(40.pct()).max_width(600) // 40%, capped
/// ```
///
/// For a modal/form dialog the percent resolves against the WINDOW (device-
/// flexible: the dialog rescales with the window, zero measure). For an in-flow
/// widget it is the usual parent-relative percent.
///
/// Sealed: implemented for `f32` and `i32` only.
pub trait Pct: pct_sealed::Sealed {
    /// Interpret `self` as a whole-number percentage and produce the matching
    /// [`Dimension::Percent`] (i.e. divided by 100).
    fn pct(self) -> Dimension;
}

mod pct_sealed {
    /// The seal of [`super::Pct`].
    pub trait Sealed {}
    impl Sealed for f32 {}
    impl Sealed for i32 {}
}

/// `12.5_f32.pct()` → `Dimension::Percent(0.125)` — the fractional-percent path.
impl Pct for f32 {
    fn pct(self) -> Dimension {
        Dimension::Percent(self / 100.0)
    }
}

/// `40.pct()` → `Dimension::Percent(0.40)` — the common integer-literal path
/// (a bare integer literal defaults to `i32`).
impl Pct for i32 {
    fn pct(self) -> Dimension {
        Dimension::Percent(self as f32 / 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_auto() {
        assert_eq!(Dimension::default(), Dimension::Auto);
    }

    #[test]
    fn variants_compare_by_value() {
        assert_eq!(Dimension::Px(10.0), Dimension::Px(10.0));
        assert_ne!(Dimension::Px(10.0), Dimension::Px(20.0));
        assert_ne!(Dimension::Px(10.0), Dimension::Percent(10.0));
    }

    #[test]
    fn pct_is_a_whole_percentage() {
        // Exactly-representable percents (equality-safe in f32).
        assert_eq!(50.pct(), Dimension::Percent(0.5));
        assert_eq!(25.pct(), Dimension::Percent(0.25));
        assert_eq!(100.pct(), Dimension::Percent(1.0));
        assert_eq!(0.pct(), Dimension::Percent(0.0));
        // Fractional percent via the f32 impl.
        assert_eq!(12.5_f32.pct(), Dimension::Percent(0.125));
    }

    #[test]
    fn pct_composes_into_dimension_builder_arg() {
        // The `Sizable` builders take `impl Into<Dimension>`; `.pct()` returns
        // a `Dimension`, which is `Into<Dimension>` by the identity blanket.
        fn takes_dim(d: impl Into<Dimension>) -> Dimension {
            d.into()
        }
        assert_eq!(takes_dim(40.pct()), Dimension::Percent(0.40));
        assert_eq!(takes_dim(400.0), Dimension::Px(400.0));
    }
}
