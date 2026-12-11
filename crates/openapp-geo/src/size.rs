//! [`Size`] — a width/height pair.

/// A width/height pair, in logical pixels.
///
/// Both fields are `f32`. Negative values are syntactically allowed (the
/// crate does not panic on construction) but semantically nonsensical;
/// downstream consumers such as [`crate::Rect::contains`] treat zero-or-
/// negative-area sizes as containing no points.
///
/// `Default::default()` returns `Size { width: 0.0, height: 0.0 }`.
///
/// # Example
///
/// ```
/// use openapp_geo::Size;
///
/// let s = Size { width: 100.0, height: 50.0 };
/// assert_eq!(s.width, 100.0);
/// assert_eq!(s.height, 50.0);
/// assert_eq!(Size::default(), Size { width: 0.0, height: 0.0 });
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    /// Horizontal extent, in logical pixels.
    pub width: f32,
    /// Vertical extent, in logical pixels.
    pub height: f32,
}

/// Uniformly fit positive finite intrinsic dimensions inside a positive box.
/// Infinite bounds are allowed; no_upscale selects scale-down instead of contain.
/// Invalid inputs return None before any geometry can be published.
pub fn fit_intrinsic_size(intrinsic: Size, bounds: Size, no_upscale: bool) -> Option<Size> {
    if !intrinsic.width.is_finite()
        || !intrinsic.height.is_finite()
        || intrinsic.width <= 0.0
        || intrinsic.height <= 0.0
        || bounds.width.is_nan()
        || bounds.height.is_nan()
        || bounds.width <= 0.0
        || bounds.height <= 0.0
    {
        return None;
    }
    let mut scale = (bounds.width / intrinsic.width).min(bounds.height / intrinsic.height);
    if no_upscale {
        scale = scale.min(1.0);
    }
    let size = Size {
        width: intrinsic.width * scale,
        height: intrinsic.height * scale,
    };
    (size.width.is_finite() && size.height.is_finite() && size.width > 0.0 && size.height > 0.0)
        .then_some(size)
}
