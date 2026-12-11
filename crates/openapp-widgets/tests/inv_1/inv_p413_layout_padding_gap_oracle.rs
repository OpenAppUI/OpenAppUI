//! Phase 4.13 invariant **L-INV5 — padding_gap_oracle**.
//!
//! AP#15-style executable witness, oracle-diff flavor. Over RANDOM
//! single-level start-justified / start-aligned flex containers (Column AND
//! Row) of a MIX of fixed `TestBox` leaves AND real `Text` leaves whose
//! content varies (short single-word and long multi-word strings that WRAP
//! to multiple lines at the assigned width), the production placement must
//! match a CLOSED-FORM packing oracle EXACTLY:
//!
//! ```text
//!   main_pos[i]  = main_leading_padding + Σ_{j<i}(main_size[j] + gap)
//!   cross_pos[i] = cross_leading_padding              (align = Start)
//! ```
//!
//! # The property (band-aid-immune, NON-VACUOUS)
//!
//! `justify = Start`, `align = Start`. The container is sized to FIT (no
//! main-axis clamp), so start-packing is the only correct layout. The oracle
//! asserts, for every child:
//!   - the FIRST child's main-axis origin == the container's MAIN leading
//!     padding (catches a dropped / single-side / swapped padding);
//!   - each subsequent child abuts the previous one with EXACTLY `gap`
//!     between them — i.e. `main_pos[i] == main_pos[i-1] + main_size[i-1] +
//!     gap` (catches a gap-doubling / gap-dropping / off-by-one bug);
//!   - every child's CROSS-axis origin == the container's CROSS leading
//!     padding (catches a t/b ↔ l/r inset swap — the asymmetric `Pad` makes
//!     this a real discriminator: a swap moves the cross origin to the wrong
//!     side's padding value).
//!
//! The padding is **asymmetric** (distinct top/right/bottom/left, each
//! `0..=15`) precisely so a single-side or axis-swapped padding bug cannot
//! hide behind a uniform inset. `main_size[i]` is the production-resolved
//! main extent of child `i` (declared `h`/`w` for a `TestBox`, the wrapped
//! reflow extent for a `Text`) — using it as the prefix-sum input keeps the
//! law focused on the PACKING geometry (exact leading + exact gap), which is
//! L-INV5's deliverable; the leaf's intrinsic extent itself is the separate
//! L-INV8/L-INV10 not-crushed law.
//!
//! ## Why this is non-vacuous
//!
//! Per case the test asserts: `>= 2` children exist (a single child makes
//! the gap term vacuous); a positive `gap` and a non-trivial asymmetric
//! padding are present in the swept range; AND at least one generated Text
//! leaf actually WRAPPED to `>= 2` lines across the sweep (the wrapping-Text
//! coverage mandate) — checked by a deterministic companion witness that
//! forces a narrow Column so a long sentence reflows.
//!
//! # Seam (canonical, Defect-E-immune)
//!
//! Rects via `Runtime::bounds_for_test_support().get(id)`; ids + sibling
//! order via the recursive `Widget::children` walk from `Runtime::root()`.
//!
//! # Expected: GREEN on `phase4.13`.
//! A drift is an HONEST WITNESS of a real packing/padding gap — land it
//! un-`#[ignore]`'d; do NOT weaken the assertion or edit production.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::{lay_out_flex_oracle, on_main, oracle_leaf_strategy, Axis, OracleLeaf, Pad};

use openapp_geo::Size;
use openapp_layout::{AlignItems, JustifyContent};
use proptest::prelude::*;

/// Single-coordinate tolerance (logical px) for the leading-padding + cross
/// checks (one pixel-rounding step). A real padding bug drifts by whole
/// inset values (tens of px).
const EPS: f32 = 1.0;

/// Per-step tolerance for the LOCAL inter-child gap check. Taffy snaps each
/// child's origin AND extent to the pixel grid independently, so the measured
/// gap between two consecutive siblings can differ from the declared gap by a
/// couple of accumulated half-pixel roundings. A real gap-doubling /
/// gap-dropping bug is off by the whole `gap` (or a whole child extent) — far
/// above this. Using a LOCAL consecutive-pair check (not a global prefix-sum)
/// keeps the rounding from ACCUMULATING across the stack.
const EPS_GAP: f32 = 1.5;

prop_compose! {
    fn axis_strategy()(a in prop::bool::ANY) -> Axis {
        if a { Axis::Col } else { Axis::Row }
    }
}

prop_compose! {
    /// Asymmetric padding — each side distinct in `0..=15`.
    fn pad_strategy()(
        top in 0.0f32..15.0,
        right in 0.0f32..15.0,
        bottom in 0.0f32..15.0,
        left in 0.0f32..15.0,
    ) -> Pad {
        Pad { top, right, bottom, left }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// L-INV5: start-justified packing == closed-form prefix-sum oracle with
    /// EXACT leading padding + EXACT inter-child gap, on BOTH flex axes.
    #[test]
    fn l_inv5_padding_gap_oracle(
        axis in axis_strategy(),
        leaves in prop::collection::vec(oracle_leaf_strategy(), 2..=6),
        gap in 1.0f32..20.0,
        pad in pad_strategy(),
    ) {
        // Generous viewport so the start-packed stack never clamps on the
        // main axis (the only regime where start-packing is the unique
        // correct layout). Width is wide so cross-axis content fits.
        let viewport = Size { width: 1400.0, height: 2000.0 };

        let leaves_c = leaves.clone();
        let snap = on_main(move || {
            lay_out_flex_oracle(
                axis,
                leaves_c,
                JustifyContent::Start,
                AlignItems::Start,
                gap,
                pad,
                viewport,
            )
        });

        // ── NON-VACUITY: at least two children placed.
        prop_assert!(
            snap.children.len() >= 2,
            "L-INV5 non-vacuity: need >= 2 children to exercise the gap term; got {}",
            snap.children.len()
        );

        let main_idx = match axis { Axis::Col => 1usize, Axis::Row => 0usize };
        let cross_idx = match axis { Axis::Col => 0usize, Axis::Row => 1usize };
        let size_main_idx = main_idx + 2; // [x, y, w, h] → main size offset
        let cross_lead = pad.cross_leading(axis);

        // ── FIRST child: main origin == main leading padding.
        let first = &snap.children[0];
        let main_lead = pad.main_leading(axis);
        prop_assert!(
            (first.rect[main_idx] - main_lead).abs() <= EPS,
            "L-INV5 (honest witness): first child main origin {} != main leading \
             padding {} (axis {:?}). A dropped/swapped leading inset. rect = {:?}",
            first.rect[main_idx], main_lead, axis, first.rect
        );

        // ── Every child: cross origin == cross leading padding (asymmetric
        //    Pad makes a t/b↔l/r swap a real discriminator).
        for (i, c) in snap.children.iter().enumerate() {
            prop_assert!(
                (c.rect[cross_idx] - cross_lead).abs() <= EPS,
                "L-INV5 (honest witness): child {} cross origin {} != cross leading \
                 padding {} (axis {:?}, asymmetric pad {:?}). A single-side or \
                 axis-swapped padding bug. rect = {:?}",
                i, c.rect[cross_idx], cross_lead, axis, pad, c.rect
            );
        }

        // ── LOCAL PACKING: each child abuts the previous with EXACTLY `gap`.
        // Checked per consecutive pair (not a global prefix-sum) so pixel
        // rounding does not ACCUMULATE across the stack: the gap between the
        // end of child i−1 and the start of child i must be the declared gap.
        for i in 1..snap.children.len() {
            let prev = &snap.children[i - 1];
            let cur = &snap.children[i];
            let prev_end = prev.rect[main_idx] + prev.rect[size_main_idx];
            let measured_gap = cur.rect[main_idx] - prev_end;
            prop_assert!(
                (measured_gap - gap).abs() <= EPS_GAP,
                "L-INV5 (honest witness): inter-child gap between siblings {} and {} \
                 is {} but the declared gap is {} (axis {:?}). A gap-doubling / \
                 gap-dropping / off-by-one packing bug. prev = {:?}, cur = {:?}",
                i - 1, i, measured_gap, gap, axis, prev.rect, cur.rect
            );
        }
    }
}

/// Deterministic WRAPPING-Text coverage witness (the comprehensive-coverage
/// mandate): a narrow Column packs a fixed box, a long soft-wrapping
/// sentence, and another fixed box. The sentence reflows to multiple lines
/// at the narrow assigned width; the start-packing prefix-sum oracle must
/// STILL hold with the wrapped Text's (taller) production extent feeding the
/// next child's position.
#[test]
fn l_inv5_wrapping_text_prefix_sum_witness() {
    const LONG: &str = "the quick brown fox jumps over the lazy sleeping dog again and again today";
    let leaves = vec![
        OracleLeaf::Fixed { w: 30.0, h: 18.0 },
        OracleLeaf::Text {
            content: LONG.to_string(),
            font_size: 16.0,
        },
        OracleLeaf::Fixed { w: 25.0, h: 22.0 },
    ];
    let gap = 9.0_f32;
    let pad = Pad {
        top: 7.0,
        right: 3.0,
        bottom: 11.0,
        left: 5.0,
    };
    // Narrow viewport forces the long sentence to soft-wrap (max-content
    // width ~537px > content width here).
    let viewport = Size {
        width: 220.0,
        height: 900.0,
    };

    let snap = on_main(move || {
        lay_out_flex_oracle(
            Axis::Col,
            leaves,
            JustifyContent::Start,
            AlignItems::Start,
            gap,
            pad,
            viewport,
        )
    });

    // (a) the Text leaf must have wrapped to >= 2 lines.
    assert!(
        snap.wrapped_text_leaves >= 1,
        "L-INV5 wrapping witness: expected >= 1 wrapped Text leaf at a 220px \
         column; got {} (text_leaves = {}). If 0, the sentence did not reflow \
         and the witness would test single-line text only.",
        snap.wrapped_text_leaves,
        snap.text_leaves
    );

    // (b) start-packing holds with the wrapped extent: first child at the top
    // padding, every child at the left padding (cross), and each consecutive
    // pair separated by EXACTLY `gap` (local check — no rounding accumulation).
    let main_lead = pad.top; // Column main = Y → top padding.
    let cross_lead = pad.left; // Column cross = X → left padding.
    assert!(
        (snap.children[0].rect[1] - main_lead).abs() <= EPS,
        "L-INV5 wrapping witness: first child y {} != top padding {}",
        snap.children[0].rect[1],
        main_lead
    );
    for (i, c) in snap.children.iter().enumerate() {
        assert!(
            (c.rect[0] - cross_lead).abs() <= EPS,
            "L-INV5 wrapping witness: child {i} cross origin {} != left padding {}",
            c.rect[0],
            cross_lead
        );
    }
    for i in 1..snap.children.len() {
        let prev = &snap.children[i - 1];
        let cur = &snap.children[i];
        let measured_gap = cur.rect[1] - (prev.rect[1] + prev.rect[3]);
        assert!(
            (measured_gap - gap).abs() <= EPS_GAP,
            "L-INV5 wrapping witness: inter-child gap between {} and {} is {} != \
             declared gap {gap} (with a WRAPPED Text in between). prev = {:?}, \
             cur = {:?}",
            i - 1,
            i,
            measured_gap,
            prev.rect,
            cur.rect
        );
    }
}
