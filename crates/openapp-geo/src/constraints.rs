//! [`BoxConstraints`] — a `[min, max]` size range for the layout pass.

use crate::Size;

/// A `[min, max]` size range used by the layout pass to negotiate widget
/// sizes top-down through the widget tree.
///
/// `min` and `max` are component-wise; `min.width <= max.width` and
/// `min.height <= max.height` is the well-formed contract, but
/// [`BoxConstraints::constrain`] is robust to malformed inputs (`max < min`,
/// `NaN`, infinity, negative) — it always returns a
/// size that lies within `[min, max]`.
///
/// Unlike the other types in this crate, `BoxConstraints` does not derive
/// `Default` because there is no obvious sensible default (zero-min /
/// zero-max would silently swallow bugs in callers that forgot to set max).
///
/// # Example
///
/// ```
/// use openapp_geo::{BoxConstraints, Size};
///
/// let c = BoxConstraints {
///     min: Size { width: 10.0, height: 10.0 },
///     max: Size { width: 100.0, height: 100.0 },
/// };
/// let s = c.constrain(Size { width: 50.0, height: 200.0 });
/// assert_eq!(s, Size { width: 50.0, height: 100.0 });
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxConstraints {
    /// Minimum size — the result of `constrain` is never component-wise less.
    pub min: Size,
    /// Maximum size — the result of `constrain` is never component-wise greater.
    pub max: Size,
}

impl BoxConstraints {
    /// Clamp `s` into the range `[min, max]` component-wise.
    ///
    /// Adversarial-input safe. Sanitization is applied
    /// to BOTH the input size AND the `min` / `max` clamp bounds — a `NaN` or
    /// negative *bound* is as malformed as a `NaN` or negative *input*, and a
    /// raw `NaN` lower bound would otherwise panic `f32::clamp`:
    ///
    /// - `NaN` is sanitized to `0.0` before clamping (input, `min`, and `max`).
    /// - Negative values are sanitized to `0.0` before clamping (input,
    ///   `min`, and `max`).
    /// - `+∞` survives sanitization: a `+∞` input clamps to `max`, and a `+∞`
    ///   `max` bound leaves the upper bound unbounded.
    /// - When `max < min` (a malformed `BoxConstraints`), the result is
    ///   contracted to `min` rather than allowed below it; the per-axis
    ///   clamp uses `finitize_keep_inf(max.X).max(finitize_keep_inf(min.X))` as the upper bound.
    ///
    /// The function never panics and always returns a finite-or-`+∞`, non-`NaN`
    /// `Size` whose fields satisfy
    /// `finitize_keep_inf(min) <= field <= finitize_keep_inf(max).max(finitize_keep_inf(min))`.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{BoxConstraints, Size};
    ///
    /// let c = BoxConstraints {
    ///     min: Size { width: 5.0, height: 5.0 },
    ///     max: Size { width: 100.0, height: 100.0 },
    /// };
    /// // NaN sanitizes to 0.0 then clamps up to min.
    /// let s = c.constrain(Size { width: f32::NAN, height: 50.0 });
    /// assert_eq!(s.width, 5.0);
    /// assert_eq!(s.height, 50.0);
    /// // +∞ clamps to max.
    /// let s = c.constrain(Size { width: f32::INFINITY, height: 50.0 });
    /// assert_eq!(s.width, 100.0);
    /// ```
    #[inline]
    pub fn constrain(&self, s: Size) -> Size {
        // Sanitize the bounds, not only the input. A raw `NaN` lower bound
        // panics `f32::clamp` ("min > max, or either was NaN"); sanitizing it
        // to `0.0` upholds the documented never-panic contract. `max` is
        // floored at the sanitized `min` so a malformed `max < min` still
        // contracts to `min` (the existing behavior) rather than below it.
        let min_w = finitize_keep_inf(self.min.width);
        let min_h = finitize_keep_inf(self.min.height);
        let max_w = finitize_keep_inf(self.max.width).max(min_w);
        let max_h = finitize_keep_inf(self.max.height).max(min_h);
        let w = finitize_keep_inf(s.width).clamp(min_w, max_w);
        let h = finitize_keep_inf(s.height).clamp(min_h, max_h);
        Size {
            width: w,
            height: h,
        }
    }

    /// Construct loose constraints: `min` is zero, `max` is `max`.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{BoxConstraints, Size};
    ///
    /// let c = BoxConstraints::loose(Size { width: 100.0, height: 100.0 });
    /// assert_eq!(c.min, Size::default());
    /// assert_eq!(c.max, Size { width: 100.0, height: 100.0 });
    /// ```
    #[inline]
    pub fn loose(max: Size) -> Self {
        Self {
            min: Size::default(),
            max,
        }
    }

    /// Construct tight constraints: `min == max == size`, forcing an exact
    /// size on the constrained child.
    ///
    /// This is the root's constraint shape (the
    /// window viewport is handed to the tree as a tight box) and the
    /// `openapp-widget` runtime's intent when it builds
    /// `BoxConstraints { min: viewport, max: viewport }`.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{BoxConstraints, Size};
    ///
    /// let vp = Size { width: 800.0, height: 600.0 };
    /// let c = BoxConstraints::tight(vp);
    /// assert_eq!(c.min, vp);
    /// assert_eq!(c.max, vp);
    /// // Any input is forced to the exact size.
    /// assert_eq!(c.constrain(Size { width: 10.0, height: 9000.0 }), vp);
    /// ```
    #[inline]
    pub fn tight(size: Size) -> Self {
        Self {
            min: size,
            max: size,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// Numeric sanitizers + grid-limit constants — the SSOT (A2-09)
// ─────────────────────────────────────────────────────────────────────
//
// These were hand-copied, byte-identical, across the connected reconciler
// (`openapp-widget` shadow tree), the layout bridge (`openapp-layout`), the
// detached ephemeral-flex path (`openapp-widgets` flex_helper) and the scene
// viewport, each pinned only by a "MUST stay in lockstep" comment. `openapp-geo`
// is the lowest common tier every layout/paint crate already depends on, so it
// is the natural single home. Behaviour is byte-identical to the twins it
// replaces — the per-crate tests that pinned each twin now pin the delegation.

/// Finitize a raw declared length — a `Px` value, a resolved `Percent`, a gap /
/// padding / margin / track fraction, or a measured leaf extent — before it is
/// stamped into the layout solver: `NaN` / `±Inf` / negative all collapse to
/// `0.0`; a finite non-negative value passes through unchanged.
///
/// `+Inf` collapses to `0.0` (not a huge finite value), matching the
/// "non-negative or nothing" CSS contract for these properties, and keeping
/// adversarial declared lengths out of the taffy solve entirely.
///
/// # Example
/// ```
/// use openapp_geo::finitize_length;
/// assert_eq!(finitize_length(12.5), 12.5);
/// assert_eq!(finitize_length(0.0), 0.0);
/// assert_eq!(finitize_length(-4.0), 0.0);
/// assert_eq!(finitize_length(f32::NAN), 0.0);
/// assert_eq!(finitize_length(f32::INFINITY), 0.0);
/// assert_eq!(finitize_length(f32::NEG_INFINITY), 0.0);
/// ```
#[inline]
pub fn finitize_length(v: f32) -> f32 {
    if v.is_finite() {
        v.max(0.0)
    } else {
        0.0
    }
}

/// Floor `NaN` and negatives (including `-Inf`) to `0.0`; a finite non-negative
/// `v` **and `+Inf`** pass through unchanged.
///
/// The bound-sanitizing policy: an infinite upper bound is the legal "no
/// ceiling" (a max-content query, an unbounded constraint), so it must
/// survive, while `NaN` — which panics `f32::clamp` — and a negative length
/// must not. Distinct from [`finitize_length`], which also maps `+Inf` to
/// `0.0`. Used by [`BoxConstraints::constrain`] for its bounds and input, and
/// by openapp-layout's measure for the inbound constraint bounds.
///
/// # Example
/// ```
/// use openapp_geo::finitize_keep_inf;
/// assert_eq!(finitize_keep_inf(12.5), 12.5);
/// assert_eq!(finitize_keep_inf(-4.0), 0.0);
/// assert_eq!(finitize_keep_inf(f32::NAN), 0.0);
/// assert_eq!(finitize_keep_inf(f32::NEG_INFINITY), 0.0);
/// assert_eq!(finitize_keep_inf(f32::INFINITY), f32::INFINITY);
/// ```
#[inline]
pub fn finitize_keep_inf(v: f32) -> f32 {
    if v.is_nan() || v < 0.0 {
        0.0
    } else {
        v
    }
}

/// Neutralize a `NaN` `v` to `fallback` before a two-sided `f32::clamp`; every
/// other value — **including `±Inf`** — passes through unchanged.
///
/// `f32::clamp` returns `self` unchanged when `self` is `NaN`
/// (`NaN.clamp(lo, hi) == NaN`), so an app-owned `NaN` escapes the clamp's
/// bounds as non-finite geometry. `±Inf` is deliberately left to the clamp,
/// which bounds it correctly (`+Inf → hi`, `-Inf → lo`), so this closes only
/// the `NaN` hole. Distinct from [`finite_or`], which also replaces `±Inf`.
///
/// # Example
/// ```
/// use openapp_geo::finitize_for_clamp;
/// assert_eq!(finitize_for_clamp(3.0, 9.0), 3.0);
/// assert_eq!(finitize_for_clamp(f32::NAN, 9.0), 9.0);
/// assert_eq!(finitize_for_clamp(f32::INFINITY, 9.0).clamp(0.0, 5.0), 5.0);
/// assert_eq!(finitize_for_clamp(f32::NEG_INFINITY, 9.0), f32::NEG_INFINITY);
/// ```
#[inline]
pub fn finitize_for_clamp(v: f32, fallback: f32) -> f32 {
    if v.is_nan() {
        fallback
    } else {
        v
    }
}

/// Replace a non-finite `v` (`NaN` / `±Inf`) with a finite `fallback`; a finite
/// `v` — **including a negative one** — passes through unchanged.
///
/// Distinct from [`finitize_length`], which additionally floors negatives to
/// `0.0`. Use `finite_or` where the sign is meaningful and the caller supplies
/// the replacement: an untrusted reflowed `Size` read back off the solver
/// (fallback = that axis's min floor); a gesture pan / rotation delta
/// (fallback = the prior well-formed value).
///
/// # Example
/// ```
/// use openapp_geo::finite_or;
/// assert_eq!(finite_or(3.0, 9.0), 3.0);
/// assert_eq!(finite_or(-3.0, 9.0), -3.0);
/// assert_eq!(finite_or(f32::NAN, 9.0), 9.0);
/// assert_eq!(finite_or(f32::INFINITY, 9.0), 9.0);
/// assert_eq!(finite_or(f32::NEG_INFINITY, 9.0), 9.0);
/// ```
#[inline]
pub fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

/// Grid placement validation / cast-safety bounds — the SSOT for the clamps the
/// grid solvers apply so an adversarial cell index / span / `MinMax` nesting
/// depth stays cast-safe and O(1)-bounded instead of overflowing taffy's
/// `OriginZeroLine` (`i16`) or blowing up implicit-track allocation. The
/// connected reconciler and the layout bridge both read these three numbers
/// from here, so they cannot drift apart.
pub mod grid_limits {
    /// Absolute hard ceiling for a clamped grid line index AND a clamped span.
    /// Chosen so a worst-case placement — a child anchored at the ceiling line
    /// spanning the ceiling number of tracks — keeps the resulting taffy end
    /// line `(line + 1) + span ≈ 8193` comfortably below `i16::MAX` (32767),
    /// making the `as i16` / `as u16` conversions in the grid-leaf style total
    /// (no silent wrap, no negative line, no truncation-to-zero span) AND
    /// bounding the implicit-track allocation taffy performs for an
    /// out-of-range cell (an in-range column index of millions would otherwise
    /// force millions of implicit tracks — an O(index) memory blow-up). 4096
    /// tracks is far beyond any realistic UI grid, so legitimate placements
    /// are never perturbed.
    pub const MAX_LINE: usize = 4096;

    /// Implicit-track budget added on top of the declared track count when
    /// clamping a child's cell index / span. A child may legitimately be
    /// placed a little past the declared tracks (taffy then synthesises
    /// implicit `Auto` tracks), so the effective ceiling is
    /// `declared_tracks + IMPLICIT_TRACK_BUDGET` — but never above [`MAX_LINE`].
    pub const IMPLICIT_TRACK_BUDGET: usize = 256;

    /// Maximum `MinMax` nesting depth honored before an over-deep remainder
    /// collapses to the unconstrained `Auto` track. Bounds the recursion in
    /// the track-map builders so an adversarial deeply-nested `MinMax` tower
    /// (depth ~200k) returns a finite result instead of overflowing the stack
    /// before taffy is reached. 64 is far beyond any realistic `minmax(minmax(…))`
    /// nesting (CSS itself does not nest `minmax`), so legitimate tracks
    /// resolve exactly; only a pathological tower hits the cap.
    pub const MINMAX_MAX_DEPTH: usize = 64;
}
