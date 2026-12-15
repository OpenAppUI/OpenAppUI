//! [`MemoEq`](openapp_geo::MemoEq) declarations for this crate's public value
//! types — what makes them usable as a `openapp_signals::derived` output.
//!
//! `derived` memoizes on a **total** equality (reflexive, `NaN` included)
//! rather than `PartialEq`, because `NaN != NaN` permanently defeated the memo
//! (adversarial finding P1). Every public value type therefore declares which
//! of the two routes it takes:
//!
//! * [`reflexive_eq!`](openapp_geo::reflexive_eq) — the type is [`Eq`], so `==`
//!   is already total. The macro will not accept a float-bearing type:
//!   `ReflexiveEq`'s supertrait is `Eq`.
//! * [`memo_eq_fields!`](openapp_geo::memo_eq_fields) — the type carries an
//!   `f32`/`f64`, so the compare goes **field-wise** (a changed sibling field
//!   stays visible next to a `NaN` one). The macro pins the field list: adding
//!   a field to the struct without adding it here is a compile error.
//!
//! Adding a public value type to this crate? Add it here in the same change.

use openapp_geo::{memo_eq_fields, reflexive_eq, MemoEq};

use crate::metal::Size as MetalSize;
use crate::{
    Color, ColorParseError, GradientKey, ImageHash, LinearGradient, PaintCacheKey, PathSegment,
    RadialGradient, Shadow, Stroke, StrokeCap, StrokeJoin, StrokePattern, TextKind,
};

reflexive_eq!(
    Color,
    ColorParseError,
    ImageHash,
    PaintCacheKey,
    StrokeCap,
    StrokeJoin,
    StrokePattern,
    TextKind,
);

// `GradientKey` is the gradient cache's internal key; the umbrella does not
// export it, so its impl stays off the documented surface instead of naming a
// type no app can name.
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for GradientKey {}

// NOT declared: `test_support::GoldenMode`. It is public, `Clone` and
// `PartialEq`, but it is the golden-image comparison TOLERANCE knob a test
// harness hands to `assert_golden` — behind
// `#[cfg(any(feature = "__test-support", all(test, feature = "skia")))]`, never
// on the ship path, and never a reactive value. Declaring it would make the
// tier's coverage claim ("every public value type of this crate can be a
// `derived` output") true of a test fixture, which is not the claim; the
// `derived_with_eq` hatch covers the hypothetical consumer. This is the
// test-cfg class rule stated in `openapp_geo::memo_eq` ("Where a crate
// declares its types, and what is out of scope") — the same rule under which
// `openapp-platform` excludes `DialogKind` / `CapturedDialogConfig` /
// `ImeTraceEvent` and `openapp-signals` excludes `leak_check::LeakSnapshot`.

// `metal::Size` is the LOGICAL-pixel swap-chain input — `f64` extents, so it
// takes the field-wise route (`0.0 / 0.0` on a degenerate window is the exact
// P1 shape).
memo_eq_fields!(MetalSize { width, height });

memo_eq_fields!(Stroke {
    width,
    cap,
    join,
    pattern
});
memo_eq_fields!(Shadow {
    color,
    offset,
    blur,
    spread
});
impl<S> MemoEq for LinearGradient<S> {
    fn memo_eq(&self, other: &Self) -> bool {
        self.start.memo_eq(&other.start)
            && self.end.memo_eq(&other.end)
            && self.stops.memo_eq(&other.stops)
    }
}
impl<S> MemoEq for RadialGradient<S> {
    fn memo_eq(&self, other: &Self) -> bool {
        self.center.memo_eq(&other.center)
            && self.radius.memo_eq(&other.radius)
            && self.stops.memo_eq(&other.stops)
    }
}

/// Element-wise for the enum: a `NaN` control point is reflexive through
/// [`Point`](openapp_geo::Point)'s field-wise impl, and a **variant** change
/// always compares unequal (the catch-all arm), which is the safe direction.
impl<S> MemoEq for PathSegment<S> {
    fn memo_eq(&self, other: &Self) -> bool {
        use PathSegment::*;
        match (self, other) {
            (MoveTo(a), MoveTo(b)) | (LineTo(a), LineTo(b)) => a.memo_eq(b),
            (QuadTo { ctrl: c1, to: t1 }, QuadTo { ctrl: c2, to: t2 }) => {
                c1.memo_eq(c2) && t1.memo_eq(t2)
            }
            (
                CubicTo {
                    c1: a1,
                    c2: a2,
                    to: t1,
                },
                CubicTo {
                    c1: b1,
                    c2: b2,
                    to: t2,
                },
            ) => a1.memo_eq(b1) && a2.memo_eq(b2) && t1.memo_eq(t2),
            (Close, Close) => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_flows_through_the_marker() {
        let c = Color::from_rgba_u32(0xFF_00_00_FF);
        assert!(c.memo_eq(&c));
        assert!(!c.memo_eq(&Color::from_rgba_u32(0x00_FF_00_FF)));
    }

    #[test]
    fn float_bearing_paint_types_are_reflexive_on_nan() {
        let s = Stroke {
            width: f32::NAN,
            cap: StrokeCap::Butt,
            join: StrokeJoin::Miter,
            ..Default::default()
        };
        assert!(s.memo_eq(&s));
        // A changed NON-float sibling field is still seen next to the NaN.
        assert!(!s.memo_eq(&Stroke {
            cap: StrokeCap::Round,
            ..s
        }));

        let sh = Shadow {
            blur: f32::NAN,
            ..Shadow::NONE
        };
        assert!(sh.memo_eq(&sh));
        assert!(!sh.memo_eq(&Shadow { spread: 3.0, ..sh }));

        // The swap-chain input on a degenerate window: `0.0 / 0.0` is the exact
        // P1 shape, and it must still be reflexive.
        // A window collapsed to a zero extent, divided by a zero scale: the
        // width lands on NaN. (Two separate bindings, not the `0.0 / 0.0`
        // literal — `clippy::eq_op` / `clippy::zero_divided_by_zero` are
        // deny-by-default correctness lints on the spelled-out form.)
        let zero_extent = 0.0_f64;
        let zero_scale = 0.0_f64;
        let degenerate = MetalSize::new(zero_extent / zero_scale, 600.0);
        assert!(degenerate.width.is_nan(), "precondition");
        assert!(degenerate.memo_eq(&degenerate));
        // …while a changed sibling extent next to the NaN is still SEEN (the
        // over-suppression guard).
        assert!(!degenerate.memo_eq(&MetalSize::new(degenerate.width, 601.0)));
    }
}
