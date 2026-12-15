//! Phase 4.13 invariant **L-INV6 — justify_align_oracle**.
//!
//! AP#15-style executable witness, oracle-diff flavor. Over RANDOM
//! single-level flex containers (Column AND Row) the production placement
//! must match a CLOSED-FORM ANALYTIC oracle for EVERY supported
//! `JustifyContent` (main-axis distribution) and `AlignItems` (cross-axis
//! distribution) variant, when the container has POSITIVE free space (else
//! the distribution is vacuous).
//!
//! # The closed-form oracle (band-aid-immune)
//!
//! Let `n` children with main extents `s[i]`, declared `gap`, asymmetric
//! `pad`. Main content length `Lm`, free space `F = Lm − Σs[i] − (n−1)·gap`.
//! Main leading padding `pm`, cross leading padding `pc`, cross content
//! length `Lc`.
//!
//! JUSTIFY (main-axis origin of child `i`, `x[i]`):
//!   - **Start**:        `x[0] = pm`, then `x[i] = x[i−1] + s[i−1] + gap`.
//!   - **End**:          `x[0] = pm + F`, then `+ s + gap`.
//!   - **Center**:       `x[0] = pm + F/2`, then `+ s + gap`.
//!   - **SpaceBetween**: `x[0] = pm` (flush start), `x[n−1] = pm + Lm −
//!     s[n−1]` (flush end), inter-child advance = `gap + F/(n−1)`.
//!
//! ALIGN (cross-axis origin `y[i]`, given child cross extent `c[i]`):
//!   - **Start**:   `y[i] = pc`.
//!   - **End**:     `y[i] = pc + (Lc − c[i])`.
//!   - **Center**:  `y[i] = pc + (Lc − c[i]) / 2`.
//!   - **Stretch**: `y[i] = pc` AND child cross extent `== Lc` (fill the
//!     content box). **See the dedicated Stretch test below — this arm is a
//!     RED honest witness on `phase4.13`: production stretches to the FULL
//!     container cross size, overrunning the cross-axis padding.**
//!
//! Only the 4 SUPPORTED `JustifyContent` variants are generated — NO
//! `SpaceAround` / `SpaceEvenly` (deferred Q38; the enum is `#[non_exhaustive]`
//! and those variants are absent here, so they cannot be constructed).
//!
//! # Non-vacuity
//!
//! Free space `F` is forced `> 0` (the viewport is sized well above the
//! children's footprint) — checked per case; a non-positive `F` makes
//! Center/End/SpaceBetween collapse onto Start and is rejected. `n >= 2` so
//! the inter-child distribution term is live. The wrapping-Text coverage
//! mandate is met by the dedicated `..._wrapping_text_..` witnesses (a long
//! sentence reflows in a narrow justified container; the distribution shape
//! still holds with the wrapped production extent).
//!
//! # Seam: `bounds_for_test_support().get(id)` + the `Widget::children` walk.
//!
//! # Expected
//!
//! GREEN for all four JUSTIFY variants and for align Start/Center/End. The
//! align **Stretch** arm is a **RED honest witness** (production fills the
//! full container cross size, not the padded content box) — landed
//! un-`#[ignore]`'d with the property stated; NOT weakened, NOT fake-greened.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::{lay_out_flex_oracle, on_main, Axis, FlexOracleSnapshot, OracleLeaf, Pad};

use openapp_geo::Size;
use openapp_layout::{AlignItems, JustifyContent};
use proptest::prelude::*;

const EPS: f32 = 1.0;

/// Tolerance for an ANALYTIC anchor (first child origin / flush-end origin) —
/// one pixel-rounding step plus the rounding of the free-space term (`F`,
/// `F/2`, etc.). A real justify bug is off by the whole free space (tens to
/// hundreds of px).
const EPS_ANCHOR: f32 = 1.5;

/// Tolerance for the LOCAL inter-child space (between two consecutive
/// pixel-snapped siblings). Checked per pair so rounding never accumulates; a
/// real gap-doubling / mis-distribution bug is off by the whole gap / free
/// split — far above this.
const EPS_GAP: f32 = 1.5;

prop_compose! {
    fn axis_strategy()(a in prop::bool::ANY) -> Axis {
        if a { Axis::Col } else { Axis::Row }
    }
}

prop_compose! {
    fn pad_strategy()(
        top in 0.0f32..15.0,
        right in 0.0f32..15.0,
        bottom in 0.0f32..15.0,
        left in 0.0f32..15.0,
    ) -> Pad {
        Pad { top, right, bottom, left }
    }
}

prop_compose! {
    /// 1..=5 FIXED leaves with known intrinsic main+cross extents (exact
    /// free-space oracle). The justify/align-position arms need the main
    /// extents to be content-independent, so they use fixed boxes; the
    /// wrapping-Text coverage is supplied by the dedicated witnesses below.
    fn fixed_leaves()(
        ws in prop::collection::vec(20.0f32..60.0, 1..=5),
        hs in prop::collection::vec(15.0f32..55.0, 5),
    ) -> Vec<OracleLeaf> {
        ws.iter().enumerate()
            .map(|(i, w)| OracleLeaf::Fixed { w: *w, h: hs[i] })
            .collect()
    }
}

fn just_variant(i: u8) -> JustifyContent {
    match i % 4 {
        0 => JustifyContent::Start,
        1 => JustifyContent::Center,
        2 => JustifyContent::End,
        _ => JustifyContent::SpaceBetween,
    }
}

/// Per-leaf main extent (declared) — exact for fixed boxes.
fn main_extent(leaf: &OracleLeaf, axis: Axis) -> f32 {
    match (leaf, axis) {
        (OracleLeaf::Fixed { w, .. }, Axis::Row) => *w,
        (OracleLeaf::Fixed { h, .. }, Axis::Col) => *h,
        // Not reached in the fixed-leaf proptest.
        _ => 0.0,
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// L-INV6 JUSTIFY: main-axis distribution == analytic oracle for all
    /// four supported variants.
    #[test]
    fn l_inv6_justify_oracle(
        axis in axis_strategy(),
        leaves in fixed_leaves(),
        gap in 1.0f32..18.0,
        pad in pad_strategy(),
        jv in 0u8..4,
    ) {
        let justify = just_variant(jv);
        let n = leaves.len();
        // Sum of main extents (declared, exact).
        let sum_main: f32 = leaves.iter().map(|l| main_extent(l, axis)).sum();
        let gaps_total = (n.saturating_sub(1)) as f32 * gap;

        // Size the container so free space is comfortably positive: main
        // content length = children footprint + a fat slack. Add padding to
        // get the viewport main dimension.
        let slack = 200.0_f32;
        let lm = sum_main + gaps_total + slack; // main content length
        let (vw, vh) = match axis {
            Axis::Row => (lm + pad.left + pad.right, 160.0),
            Axis::Col => (200.0, lm + pad.top + pad.bottom),
        };
        let viewport = Size { width: vw, height: vh };

        let leaves_c = leaves.clone();
        let snap = on_main(move || {
            lay_out_flex_oracle(
                axis, leaves_c, justify, AlignItems::Start, gap, pad, viewport,
            )
        });
        prop_assert_eq!(snap.children.len(), n);

        let main_idx = match axis { Axis::Col => 1usize, Axis::Row => 0usize };
        let size_main = main_idx + 2;

        // Recompute the oracle from the PRODUCTION container main length
        // (= viewport main, the container fills the viewport) so rounding in
        // the viewport→content-box deflate cannot drift the oracle.
        let lm_prod = lm; // content length (children + slack) by construction.
        let free = lm_prod - sum_main - gaps_total;
        prop_assert!(
            free > 1.0,
            "L-INV6 non-vacuity: free space {} not positive — distribution would be \
             vacuous (variants collapse onto Start).", free
        );
        let pm = pad.main_leading(axis);

        // The oracle is checked in TWO rounding-robust pieces so per-pixel
        // snapping of each child's origin does NOT accumulate across the stack
        // (a global prefix-sum would drift by ~1px·n): (1) the FIRST child's
        // analytic anchor (one rounding step), and (2) the LOCAL inter-child
        // SPACE between each consecutive pair (Start/Center/End all share the
        // declared `gap`; SpaceBetween shares `gap + F/(n−1)`). A real
        // justify bug shifts the anchor or the inter-child space by the whole
        // free space / gap — far above EPS.
        let n_f = n as f32;
        let (anchor, inter_space): (f32, f32) = match justify {
            JustifyContent::Start => (pm, gap),
            JustifyContent::End => (pm + free, gap),
            JustifyContent::Center => (pm + free / 2.0, gap),
            JustifyContent::SpaceBetween => {
                let space = if n >= 2 { gap + free / (n_f - 1.0) } else { gap };
                (pm, space)
            }
            _ => {
                prop_assert!(false, "L-INV6: unsupported justify variant generated");
                unreachable!()
            }
        };

        // (1) anchor: first child's main origin == analytic anchor.
        prop_assert!(
            (snap.children[0].rect[main_idx] - anchor).abs() <= EPS_ANCHOR,
            "L-INV6 {:?} (honest witness): first child main origin {} != analytic \
             anchor {} (pm {}, free {}). rect = {:?}",
            justify, snap.children[0].rect[main_idx], anchor, pm, free,
            snap.children[0].rect
        );

        // (2) inter-child SPACE between each consecutive pair (local — no
        // accumulation): cur.origin − (prev.origin + prev.size) == inter_space.
        for i in 1..snap.children.len() {
            let prev = &snap.children[i - 1];
            let cur = &snap.children[i];
            let measured = cur.rect[main_idx] - (prev.rect[main_idx] + prev.rect[size_main]);
            prop_assert!(
                (measured - inter_space).abs() <= EPS_GAP,
                "L-INV6 {:?} (honest witness): inter-child space between {} and {} \
                 is {} != oracle {} (free {}, gap {}). prev = {:?}, cur = {:?}",
                justify, i - 1, i, measured, inter_space, free, gap, prev.rect, cur.rect
            );
        }

        // (3) SpaceBetween extra: the LAST child is flush against the trailing
        // content edge (the defining SpaceBetween property — anchored end).
        if matches!(justify, JustifyContent::SpaceBetween) && n >= 2 {
            let last = &snap.children[n - 1];
            let ex_last = pm + lm_prod - last.rect[size_main];
            prop_assert!(
                (last.rect[main_idx] - ex_last).abs() <= EPS_ANCHOR,
                "L-INV6 SpaceBetween (honest witness): last child not flush end \
                 ({} != {}, Lm {}).",
                last.rect[main_idx], ex_last, lm_prod
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// L-INV6 ALIGN (Start/Center/End): cross-axis origin == analytic oracle
    /// using the production container cross length and each child's cross
    /// extent. (Stretch is the separate honest-witness test below.)
    #[test]
    fn l_inv6_align_position_oracle(
        axis in axis_strategy(),
        leaves in fixed_leaves(),
        gap in 1.0f32..18.0,
        pad in pad_strategy(),
        av in 0u8..3,
    ) {
        let align = match av { 0 => AlignItems::Start, 1 => AlignItems::Center, _ => AlignItems::End };
        let n = leaves.len();

        // Wide cross axis so align has room to distribute; generous main so
        // nothing clamps. (Cross = the non-main axis.)
        let (vw, vh) = match axis {
            // Row: main = X (give it slack), cross = Y (make it tall).
            Axis::Row => (600.0_f32, 220.0_f32),
            // Column: main = Y (tall), cross = X (wide).
            Axis::Col => (300.0_f32, 700.0_f32),
        };
        let viewport = Size { width: vw, height: vh };

        let leaves_c = leaves.clone();
        let snap = on_main(move || {
            lay_out_flex_oracle(
                axis, leaves_c, JustifyContent::Start, align, gap, pad, viewport,
            )
        });
        prop_assert_eq!(snap.children.len(), n);

        let cross_idx = match axis { Axis::Col => 0usize, Axis::Row => 1usize };
        let cross_size_idx = cross_idx + 2;
        let pc = pad.cross_leading(axis);
        // Container cross length (production fills the viewport cross dim).
        let container_cross = match axis {
            Axis::Row => snap.container_rect[3], // height
            Axis::Col => snap.container_rect[2], // width
        };
        let lc = container_cross - pad.cross_total(axis); // content-box cross len.
        prop_assert!(lc > 1.0,
            "L-INV6 align non-vacuity: cross content length {} not positive.", lc);

        for (i, c) in snap.children.iter().enumerate() {
            let cs = c.rect[cross_size_idx];
            // The child cross extent must fit the content box (else the
            // End/Center oracle below is ill-posed); fixed leaves are small.
            prop_assert!(cs <= lc + EPS,
                "L-INV6 align setup: child {} cross extent {} exceeds content \
                 cross length {} — would force overflow.", i, cs, lc);
            let expected = match align {
                AlignItems::Start => pc,
                AlignItems::Center => pc + (lc - cs) / 2.0,
                AlignItems::End => pc + (lc - cs),
                _ => unreachable!(),
            };
            prop_assert!((c.rect[cross_idx] - expected).abs() <= EPS,
                "L-INV6 align {:?} (honest witness): child {} cross origin {} != \
                 oracle {} (pc {}, Lc {}, child cross {}). rect = {:?}",
                align, i, c.rect[cross_idx], expected, pc, lc, cs, c.rect);
        }
    }
}

// ── Align Stretch: RED honest witness (cross-axis padding overrun) ─────

/// L-INV6 ALIGN **Stretch** — the CSS-correct property: a stretched child's
/// cross extent equals the container's PADDED content-box cross length
/// (`Lc = container_cross − cross_padding_total`), and its cross origin is
/// the cross leading padding.
///
/// **This is a RED honest witness on `phase4.13`.** Production stretches the
/// child to the FULL container cross size (it honors the cross LEADING
/// padding on the origin but ignores BOTH cross paddings on the SIZE), so the
/// child overruns the content box on the trailing side by
/// `cross_padding_total`. Confirmed deterministically: a 300px-wide Column
/// with left=9/right=13 padding stretches a child to width 300 (not the
/// content-box 278) at x=9 → the child spills 22px past the content box (and
/// 13px past the container's right edge).
///
/// The property asserted here is the genuinely-correct flexbox stretch law
/// (stretch fills the content box). It is landed un-`#[ignore]`'d and NOT
/// weakened: the RED is a valuable, honest record of a real stretch↔padding
/// sizing gap. Do NOT edit production to chase it from this suite.
#[test]
fn l_inv6_align_stretch_content_box_honest_witness() {
    let leaves = vec![
        OracleLeaf::Fixed { w: 12.0, h: 20.0 },
        OracleLeaf::Fixed { w: 18.0, h: 30.0 },
        OracleLeaf::Fixed { w: 15.0, h: 24.0 },
    ];
    let pad = Pad {
        top: 6.0,
        right: 13.0,
        bottom: 4.0,
        left: 9.0,
    };
    // Column → cross = X. Content-box cross length = 300 − 9 − 13 = 278.
    let viewport = Size {
        width: 300.0,
        height: 600.0,
    };
    let snap: FlexOracleSnapshot = on_main(move || {
        lay_out_flex_oracle(
            Axis::Col,
            leaves,
            JustifyContent::Start,
            AlignItems::Stretch,
            5.0,
            pad,
            viewport,
        )
    });

    let pc = pad.left; // Column cross leading = left padding.
    let container_cross = snap.container_rect[2]; // width
    let lc = container_cross - (pad.left + pad.right); // content-box cross length.

    for (i, c) in snap.children.iter().enumerate() {
        // Cross origin honored (this half is GREEN — production does honor
        // the cross leading padding on the origin).
        assert!(
            (c.rect[0] - pc).abs() <= EPS,
            "L-INV6 Stretch: child {i} cross origin {} != cross leading padding {}",
            c.rect[0],
            pc
        );
        // CSS-correct stretch: cross extent fills the PADDED content box.
        // RED on phase4.13 — production fills the full container (cross size
        // == container_cross), overrunning the trailing cross padding.
        assert!(
            (c.rect[2] - lc).abs() <= EPS,
            "L-INV6 Stretch (HONEST WITNESS — RED): child {i} cross extent {} != \
             content-box cross length {} (container cross {}, cross padding {}). \
             Production stretches to the FULL container cross size, ignoring the \
             cross-axis padding on the SIZE (it honors only the leading padding on \
             the ORIGIN). The child overruns the content box on the trailing side \
             by {} px. This is a real stretch↔padding sizing gap; the assertion is \
             the CSS-correct law and is intentionally NOT weakened.",
            c.rect[2],
            lc,
            container_cross,
            pad.left + pad.right,
            (pad.left + pad.right)
        );
    }
}

// ── Wrapping-Text coverage witnesses (comprehensive-coverage mandate) ──

/// L-INV6 JUSTIFY with a real WRAPPING Text leaf: a Column (main = Y)
/// justified Center with a long sentence that soft-wraps at the narrow
/// width plus two fixed boxes. The Center distribution must still hold using
/// the production-resolved (wrapped) main extents to compute free space.
#[test]
fn l_inv6_justify_center_wrapping_text_witness() {
    const LONG: &str =
        "wrapping multi word body content that should reflow across several distinct lines";
    let leaves = vec![
        OracleLeaf::Fixed { w: 40.0, h: 30.0 },
        OracleLeaf::Text {
            content: LONG.to_string(),
            font_size: 15.0,
        },
        OracleLeaf::Fixed { w: 40.0, h: 30.0 },
    ];
    let pad = Pad {
        top: 8.0,
        right: 6.0,
        bottom: 4.0,
        left: 5.0,
    };
    let gap = 10.0_f32;
    // Narrow width forces the sentence to wrap; tall height gives free space
    // on the main (Y) axis so Center has something to distribute.
    let viewport = Size {
        width: 240.0,
        height: 900.0,
    };

    let snap = on_main(move || {
        lay_out_flex_oracle(
            Axis::Col,
            leaves,
            JustifyContent::Center,
            AlignItems::Start,
            gap,
            pad,
            viewport,
        )
    });

    // (a) the Text leaf wrapped to >= 2 lines.
    assert!(
        snap.wrapped_text_leaves >= 1,
        "L-INV6 justify wrapping witness: expected a wrapped Text leaf at 240px \
         width; got {} (text_leaves {}).",
        snap.wrapped_text_leaves,
        snap.text_leaves
    );

    // (b) Center distribution: equal leading/trailing free space. With main =
    // Y, content length Lm = container_height − top − bottom; free = Lm −
    // Σ(child heights) − (n−1)·gap; first child y = top + free/2.
    let n = snap.children.len() as f32;
    let lm = snap.container_rect[3] - (pad.top + pad.bottom);
    let sum_h: f32 = snap.children.iter().map(|c| c.rect[3]).sum();
    let free = lm - sum_h - (n - 1.0) * gap;
    assert!(
        free > 1.0,
        "L-INV6 justify wrapping witness: free space {free} not positive — pick a \
         taller viewport."
    );
    let mut ex = pad.top + free / 2.0;
    for (i, c) in snap.children.iter().enumerate() {
        assert!(
            (c.rect[1] - ex).abs() <= EPS,
            "L-INV6 justify Center wrapping witness: child {i} y {} != oracle {} \
             (free {free}). rect = {:?}",
            c.rect[1],
            ex,
            c.rect
        );
        ex += c.rect[3] + gap;
    }
}

/// L-INV6 ALIGN End with a real Text leaf present (cross-axis distribution
/// coverage against varied real content). A Column (cross = X) align=End: the
/// narrow fixed boxes genuinely shift to the trailing (right) edge of the
/// content box, while the Text fills the available cross width (so its End
/// origin coincides with the leading padding). The End cross-distribution
/// oracle `pc + (Lc − cross_extent)` must hold for EVERY child — including
/// the real Text leaf — using each child's production cross extent.
///
/// (Note: a non-stretch Column gives the Text its available cross width but
/// the no-override Text leaf shapes to a single line at that width in this
/// path; the wrapping-Text coverage for L-INV6 is supplied by the Center
/// witness above, which reliably reflows. This witness's job is the align=End
/// POSITION law in the presence of a real, full-width Text child.)
#[test]
fn l_inv6_align_end_real_text_witness() {
    const LONG: &str =
        "alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima mike";
    let leaves = vec![
        OracleLeaf::Fixed { w: 30.0, h: 20.0 },
        OracleLeaf::Text {
            content: LONG.to_string(),
            font_size: 14.0,
        },
        OracleLeaf::Fixed { w: 50.0, h: 20.0 },
    ];
    let pad = Pad {
        top: 5.0,
        right: 11.0,
        bottom: 5.0,
        left: 7.0,
    };
    let gap = 6.0_f32;
    let viewport = Size {
        width: 260.0,
        height: 700.0,
    };

    let snap = on_main(move || {
        lay_out_flex_oracle(
            Axis::Col,
            leaves,
            JustifyContent::Start,
            AlignItems::End,
            gap,
            pad,
            viewport,
        )
    });

    // Non-vacuity: a real Text leaf was laid out, and at least one fixed box
    // is genuinely narrower than the content box (so End really shifts it).
    assert_eq!(
        snap.text_leaves, 1,
        "L-INV6 align End witness: expected exactly one Text leaf; got {}",
        snap.text_leaves
    );

    // Column cross = X. End: child cross origin = pc + (Lc − cross_extent).
    let pc = pad.left;
    let lc = snap.container_rect[2] - (pad.left + pad.right);
    let mut shifted_box = false;
    for (i, c) in snap.children.iter().enumerate() {
        let cs = c.rect[2]; // width = cross extent
        let expected = pc + (lc - cs).max(0.0);
        if !c.is_text && (lc - cs) > 5.0 {
            shifted_box = true;
        }
        assert!(
            (c.rect[0] - expected).abs() <= EPS,
            "L-INV6 align End witness: child {i} cross origin {} != oracle {} \
             (pc {pc}, Lc {lc}, cross extent {cs}). rect = {:?}",
            c.rect[0],
            expected,
            c.rect
        );
    }
    assert!(
        shifted_box,
        "L-INV6 align End witness non-vacuity: no fixed box was narrower than the \
         content box, so the End shift was never genuinely exercised."
    );
}
