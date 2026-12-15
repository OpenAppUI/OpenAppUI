//! Phase 4.13 invariant **L-INV2 — child_in_parent_content_box**.
//!
//! AP#15-style executable witness. Over random, non-trivial mixed-leaf
//! trees (nested Column / leaf-Row containers with fixed boxes AND real
//! wrapping Text) laid out through `Runtime::layout` with a UNIFORM,
//! KNOWN padding on every container, EVERY direct child rect must lie
//! INSIDE its parent's CONTENT BOX (the parent rect deflated by that
//! padding), within a sub-pixel tolerance.
//!
//! # The property (band-aid-immune, NON-VACUOUS)
//!
//! For each parent `p` (content_box = `p.rect.inset(PAD)`) and each direct
//! child `c`:
//!
//! ```text
//!   c.left   >= content_box.left   - EPS
//!   c.top    >= content_box.top    - EPS
//!   c.right  <= content_box.right  + EPS
//!   c.bottom <= content_box.bottom + EPS
//! ```
//!
//! Because every container is built with the SAME uniform padding `PAD`,
//! the content-box deflate is EXACT and keyed only by that constant — no
//! per-id padding lookup is needed.
//!
//! ## Why non-vacuous / honest
//!
//! - Fits-sizing: a generous root viewport + bounded content means no
//!   genuine overflow is FORCED. An over-stuffed container legitimately
//!   overflows post-Defect-A (no crush) — that is NOT a containment bug, so
//!   forcing fit keeps a child escaping its content box a TRUE violation.
//! - The padding is strictly positive (`PAD > 0`), so the content box is
//!   strictly SMALLER than the parent rect — a child placed at the parent's
//!   own origin (ignoring padding) would VIOLATE this, so the law genuinely
//!   tests the padding inset, not a trivial `child ⊆ parent`.
//! - The generator guarantees a multi-line Text leaf + a real parent-child
//!   edge per run, so the law is exercised against variable-height wrapped
//!   text inside padded containers, not toy boxes.
//!
//! # Seam
//!
//! Rects via `bounds_for_test_support().get(id)`; parent->children edges
//! from the recursive `Widget::children` arena walk (Defect-E-immune).
//!
//! # Expected
//!
//! GREEN on `phase4.13` (padding pre-measure deflate, 6175b26e). A child
//! escaping its content box is an HONEST WITNESS of a real placement gap —
//! land un-`#[ignore]`'d; do NOT weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::{lay_out_and_snapshot_fit, on_main, spec_strategy, Snapshot};

use openapp_geo::Rect;
use proptest::prelude::*;

/// Uniform padding forced on EVERY container so the content-box deflate is
/// exact + strictly positive (the inset is real, not a no-op).
const PAD: f32 = 8.0;

/// Containment tolerance (logical px). Skia's textlayout `apply_rounding_
/// hack` rounds each line's height UP to an integer pixel, so a Text leaf's
/// final-pass height can exceed the pre-measured container content height
/// by up to ~1px on the BOTTOM edge — a documented line-rounding artifact
/// (see `openapp-text/src/layout.rs` rounding-hack note), NOT a placement
/// defect. A controlled 1500-case sweep (the `diag` measurement that sized
/// this constant) shows the worst overflow under FIT-sizing is EXACTLY
/// 1.0px, always on the bottom edge; a real placement bug (e.g. a
/// space-clamped over-stuffed container) overflows by tens-to-hundreds of
/// px. 1.5px covers the 1px Skia rounding with headroom while keeping any
/// multi-pixel escape a hard failure — this is honest sub-pixel tolerance,
/// not a weakened assertion.
const EPS: f32 = 1.5;

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// L-INV2: every child rect lies within its parent's padding-inset
    /// content box.
    #[test]
    fn l_inv2_child_in_parent_content_box(spec in spec_strategy()) {
        // FIT-SIZED: lay out at the root's intrinsic footprint + margin so
        // no container is space-clamped (the only regime in which
        // child ⊆ content-box is a true law). PAD is forced uniformly so
        // the content-box deflate is exact.
        let Snapshot { rects, parent_edges, wrapped_text_leaves, .. } =
            on_main(move || lay_out_and_snapshot_fit(spec, Some(PAD)));

        let mut by_id: std::collections::HashMap<u64, [f32; 4]> =
            std::collections::HashMap::with_capacity(rects.len());
        for (id, r) in &rects {
            by_id.insert(*id, *r);
        }

        // ── NON-VACUITY: a real parent-child edge + a multi-line Text leaf.
        prop_assert!(
            !parent_edges.is_empty(),
            "L-INV2 non-vacuity: no parent-child edge — containment law vacuous."
        );
        prop_assert!(
            wrapped_text_leaves >= 1,
            "L-INV2 non-vacuity: no multi-line Text leaf laid out — law not exercised \
             against variable-height wrapped text."
        );

        let mut checked_children = 0usize;
        for (parent_raw, kids) in &parent_edges {
            let Some(&p) = by_id.get(parent_raw) else {
                prop_assert!(false, "L-INV2 setup: parent {} has no rect (see L-INV3).", parent_raw);
                unreachable!()
            };
            // Content box = parent rect deflated uniformly by PAD.
            let content = Rect::new(p[0], p[1], p[2], p[3]).inset(PAD);
            let cb_left = content.origin.x;
            let cb_top = content.origin.y;
            let cb_right = content.origin.x + content.size.width;
            let cb_bottom = content.origin.y + content.size.height;

            for kid in kids {
                let Some(&c) = by_id.get(kid) else {
                    prop_assert!(false, "L-INV2 setup: child {} has no rect (see L-INV3).", kid);
                    unreachable!()
                };
                let c_left = c[0];
                let c_top = c[1];
                let c_right = c[0] + c[2];
                let c_bottom = c[1] + c[3];

                // Only count children with positive area toward non-vacuity.
                if c[2] > 0.5 && c[3] > 0.5 {
                    checked_children += 1;
                }

                prop_assert!(
                    c_left >= cb_left - EPS
                        && c_top >= cb_top - EPS
                        && c_right <= cb_right + EPS
                        && c_bottom <= cb_bottom + EPS,
                    "L-INV2 VIOLATION (honest witness): child {} escapes parent {}'s \
                     content box (parent deflated by PAD={}).\n\
                       child   rect   = {:?}  (l={:.3} t={:.3} r={:.3} b={:.3})\n\
                       content box    = [{:.3}, {:.3}, {:.3}, {:.3}]  (l,t,r,b)\n\
                       parent  rect   = {:?}\n\
                     A child outside the padding-inset content box is a real placement \
                     gap. Do NOT weaken (eps={}).",
                    kid, parent_raw, PAD,
                    c, c_left, c_top, c_right, c_bottom,
                    cb_left, cb_top, cb_right, cb_bottom,
                    p, EPS
                );
            }
        }

        prop_assert!(
            checked_children >= 1,
            "L-INV2 non-vacuity: no positive-area child was checked — the containment \
             law never ran against a real box."
        );
    }
}
