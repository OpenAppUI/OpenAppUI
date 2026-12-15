//! [`VerticalAlign`] — where an editable-text widget positions its shaped
//! paragraph BLOCK within a box that is TALLER than the content.
//!
//! The editable-text widgets ([`crate::TextField`], [`crate::TextArea`]) draw a
//! shaped paragraph inside a box whose height is decided by layout, not by the
//! ink. A [`TextField`] can be stretched by a taller sibling / a fixed-height
//! row; a [`TextArea`] is [`IntrinsicFill`] — it takes its height straight from
//! the parent. When the box is taller than one line of text, the paragraph has
//! always ridden the TOP of the box (a single "Hello" in a 34px composer row
//! sat ~6px below the top with ~17px of empty space below it). `VerticalAlign`
//! is the opt-in that lets the caller center or bottom-anchor that block
//! instead.
//!
//! [`TextField`]: crate::TextField
//! [`TextArea`]: crate::TextArea
//! [`IntrinsicFill`]: openapp_widget::TaffyStyleContribution::IntrinsicFill

/// Vertical placement of an editable-text widget's shaped paragraph block
/// inside a box taller than the content.
///
/// The default is [`VerticalAlign::Top`] — the historical top-anchored
/// behavior — so a widget that never calls `.vertical_align(..)` is
/// byte-identical (the pixel goldens stay green). `Center` / `Bottom` are
/// opt-in and only diverge when the box is strictly taller than the content;
/// a box no taller than its ink yields the same top anchor for every variant
/// (the offset clamps at `0`).
///
/// The offset is applied to the paragraph BLOCK as a whole — a single line
/// centers in a taller box, and a multi-line block centers as one unit — and
/// the caret / selection / hit-test all shift by the SAME offset so nothing
/// drifts from the drawn ink.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum VerticalAlign {
    /// Paragraph pinned to the top of the (padded) content box. **The default**
    /// and the pre-existing behavior; the offset it contributes is always `0`.
    #[default]
    Top,
    /// Paragraph block centered vertically: the slack `(available − content)` is
    /// split evenly above and below, clamped `≥ 0`.
    Center,
    /// Paragraph block pinned to the bottom of the (padded) content box: the
    /// whole slack `(available − content)` sits above it, clamped `≥ 0`.
    Bottom,
}

impl VerticalAlign {
    /// The vertical offset (logical px, always `≥ 0`) to add to the content's
    /// top edge so the block sits at this alignment within a content region of
    /// height `available_h` holding `content_h` of ink.
    ///
    /// - [`Top`](Self::Top) is always `0.0` (the historical anchor).
    /// - [`Center`](Self::Center) returns half the slack.
    /// - [`Bottom`](Self::Bottom) returns the full slack.
    ///
    /// The slack `available_h − content_h` is clamped at `0`, so a box no taller
    /// than its content (or a non-finite input, which the `.max(0.0)` also
    /// coerces down) never pushes the content off the top.
    ///
    /// Callers own their own padding: a widget with symmetric padding passes the
    /// PADDED content height as `available_h` and adds its own top pad to the
    /// result, so `Bottom` respects the bottom pad and `Center` stays centered
    /// within the padded region. A padding-free widget (the base [`TextArea`],
    /// which draws at `bounds.origin`) passes the raw box height.
    ///
    /// [`TextArea`]: crate::TextArea
    pub(crate) fn offset(self, available_h: f32, content_h: f32) -> f32 {
        let slack = (available_h - content_h).max(0.0);
        // api-harden3 (text-offsets): finitize the slack. `f32::max` already
        // collapses a NaN operand (`NaN.max(0.0) == 0.0`), but `Inf.max(0.0)` is
        // `Inf` — a `+Inf` `available_h` (a degenerate/unbounded box height) would
        // flow a NON-finite offset into every caret/selection/paint x-site. The
        // rustdoc contract already claims "a non-finite input ... coerces down";
        // enforce it for `+Inf` too so the returned offset is always finite (>= 0).
        let slack = if slack.is_finite() { slack } else { 0.0 };
        match self {
            VerticalAlign::Top => 0.0,
            VerticalAlign::Center => slack * 0.5,
            VerticalAlign::Bottom => slack,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::VerticalAlign;

    #[test]
    fn top_is_always_zero() {
        assert_eq!(VerticalAlign::Top.offset(100.0, 20.0), 0.0);
        assert_eq!(VerticalAlign::Top.offset(20.0, 20.0), 0.0);
        assert_eq!(VerticalAlign::Top.offset(0.0, 20.0), 0.0);
    }

    #[test]
    fn center_splits_slack_evenly() {
        // 100-tall box, 20-tall ink → 80 slack → 40 above.
        assert_eq!(VerticalAlign::Center.offset(100.0, 20.0), 40.0);
    }

    #[test]
    fn bottom_takes_full_slack() {
        assert_eq!(VerticalAlign::Bottom.offset(100.0, 20.0), 80.0);
    }

    #[test]
    fn no_slack_clamps_to_zero_for_every_variant() {
        // Box exactly the ink height — no room to move.
        for a in [
            VerticalAlign::Top,
            VerticalAlign::Center,
            VerticalAlign::Bottom,
        ] {
            assert_eq!(a.offset(20.0, 20.0), 0.0);
        }
        // Content TALLER than the box (a scrolled / overflowing area) → never
        // negative, so it can't push the head below the top.
        for a in [
            VerticalAlign::Top,
            VerticalAlign::Center,
            VerticalAlign::Bottom,
        ] {
            assert_eq!(a.offset(20.0, 80.0), 0.0);
        }
    }

    #[test]
    fn default_is_top() {
        assert_eq!(VerticalAlign::default(), VerticalAlign::Top);
    }

    // ─────────────────────────────────────────────────────────────────────
    // api-harden3 (text-offsets) — finiteness totality. The offset is added to
    // the paint origin y AND threaded through every caret/selection/hit-test
    // x-site, so a non-finite result silently corrupts editable-text geometry.
    // Property: for ARBITRARY (available_h, content_h) — incl NaN / ±Inf /
    // negative / huge — the offset is always finite and non-negative. Pure
    // compute, no FFI → miri-viable.
    // ─────────────────────────────────────────────────────────────────────
    use proptest::prelude::*;

    /// f32 generator that mixes the finite range with the exact non-finite /
    /// boundary values the finiteness guard must survive.
    fn any_dim() -> impl Strategy<Value = f32> {
        prop_oneof![
            Just(f32::NAN),
            Just(f32::INFINITY),
            Just(f32::NEG_INFINITY),
            Just(0.0f32),
            Just(-0.0f32),
            (-1.0e30f32..1.0e30f32),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        #[test]
        fn offset_is_always_finite_and_non_negative(
            available_h in any_dim(),
            content_h in any_dim(),
        ) {
            for a in [VerticalAlign::Top, VerticalAlign::Center, VerticalAlign::Bottom] {
                let off = a.offset(available_h, content_h);
                prop_assert!(
                    off.is_finite(),
                    "{:?}.offset({}, {}) = {} is not finite",
                    a,
                    available_h,
                    content_h,
                    off
                );
                prop_assert!(
                    off >= 0.0,
                    "{:?}.offset({}, {}) = {} is negative",
                    a,
                    available_h,
                    content_h,
                    off
                );
            }
            // Top is always the historical zero anchor.
            prop_assert_eq!(VerticalAlign::Top.offset(available_h, content_h), 0.0);
            // Center never exceeds Bottom (it is half the same clamped slack).
            let c = VerticalAlign::Center.offset(available_h, content_h);
            let b = VerticalAlign::Bottom.offset(available_h, content_h);
            prop_assert!(c <= b, "Center {} exceeds Bottom {}", c, b);
        }
    }

    /// Regression pin for the exact `+Inf available_h` defect (api-harden3): a
    /// non-finite box height must NOT emit an infinite offset (pre-fix
    /// `Inf.max(0.0) == Inf` flowed straight through Center/Bottom).
    #[test]
    fn inf_available_height_coerces_to_zero_offset() {
        assert_eq!(VerticalAlign::Center.offset(f32::INFINITY, 20.0), 0.0);
        assert_eq!(VerticalAlign::Bottom.offset(f32::INFINITY, 20.0), 0.0);
        // NaN was already coerced by `f32::max`; keep it pinned.
        assert_eq!(VerticalAlign::Center.offset(f32::NAN, 20.0), 0.0);
        assert_eq!(VerticalAlign::Bottom.offset(f32::NAN, 20.0), 0.0);
    }
}
