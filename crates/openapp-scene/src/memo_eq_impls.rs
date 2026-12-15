//! [`MemoEq`](openapp_geo::MemoEq) declarations for this crate's public value
//! types — what makes them usable as an `openapp_signals::derived` output.
//!
//! `derived` memoizes on a **total** equality (reflexive, `NaN` included)
//! rather than `PartialEq`, because `NaN != NaN` permanently defeated the memo
//! (adversarial finding P1). [`reflexive_eq!`](openapp_geo::reflexive_eq)
//! declares an [`Eq`] type (it will not accept a float-bearing one);
//! [`memo_eq_fields!`](openapp_geo::memo_eq_fields) compares a float-bearing
//! struct **field-wise**, pinning the field list against drift.
//!
//! The candidate set is exactly this crate's `pub` types that are
//! `Clone + PartialEq` — `derived`'s bound is `T: Clone + MemoEq`, so a
//! non-`Clone` type can never be a `derived` output.
//!
//! Adding a public value type to this crate? Add it here in the same change.

use openapp_geo::{memo_eq_fields, reflexive_eq, MemoEq};

use crate::viewport::{ScrollAction, Viewport, ViewportGestures, Zoom, ZoomBounds, ZoomCurve};

reflexive_eq!(ScrollAction, ZoomCurve);

/// `Zoom` is a newtype over a clamped `f32` whose private field is not
/// reachable from here; the compare goes through the public accessor and the
/// float impl, so it is reflexive even if a `NaN` ever reached the field.
impl MemoEq for Zoom {
    fn memo_eq(&self, other: &Self) -> bool {
        self.get().memo_eq(&other.get())
    }
}

impl MemoEq for Viewport {
    fn memo_eq(&self, other: &Self) -> bool {
        self.pan().memo_eq(&other.pan())
            && self.zoom().memo_eq(&other.zoom())
            && self.vertical_zoom().memo_eq(&other.vertical_zoom())
            && self.rotation().memo_eq(&other.rotation())
    }
}
memo_eq_fields!(ViewportGestures {
    plain_scroll,
    accel_scroll,
    pinch_zoom,
    rotate_gesture,
    zoom_curve,
    zoom_rate,
    invert_pan,
    rotate_snap_deg,
    zoom_bounds
});
memo_eq_fields!(ZoomBounds { min, max });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_is_reflexive_after_invalid_rotation_is_sanitized() {
        let v = Viewport::IDENTITY.with_rotation(f32::NAN);
        assert!(v.memo_eq(&v));
        assert!(!v.memo_eq(&v.panned_by(1.0, 0.0)));
    }
}
