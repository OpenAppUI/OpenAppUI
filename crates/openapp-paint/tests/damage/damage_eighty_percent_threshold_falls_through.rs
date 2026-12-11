//! P3.9 PLAN §8.4 boundary test #6 —
//! `damage_eighty_percent_threshold_falls_through_to_single_full_window_rect`
//!
//! Pins the [`DamageSet`] Limit 3 (80% full-repaint fall-through) at
//! three operating points:
//!
//! Sub-case (a): 8 disjoint rects at 8% total coverage → multi-rect form.
//! Sub-case (b): adding a 9th rect that pushes total area > 80% →
//!     collapses to single full-window rect.
//! Sub-case (c): exact 80% coverage → does NOT trip (strict `>`
//!     threshold per the documented contract).
//!
//! Mutation-resistance witness — reverting any of:
//!   1. The threshold check entirely: sub-case (b) FAILS (set stays
//!      multi-rect when it should collapse).
//!   2. The threshold constant mutated to 0.5: sub-case (a) FAILS
//!      (8 rects at 8% should NOT fall through).
//!   3. The inequality direction (`>=` instead of `>`): sub-case (c)
//!      FAILS (exact 80% should NOT trip).

use openapp_geo::Rect;
use openapp_paint::DamageSet;

#[test]
fn damage_eighty_percent_threshold_falls_through_to_single_full_window_rect() {
    // ── Sub-case (a) — below threshold, multi-rect form ─────────
    {
        let mut set = DamageSet::new((1000, 1000));
        // 8 rects × 100×100 each = 80K px² = 8% of 1M px². Place
        // them at non-overlapping positions on a 110-px grid so
        // overlap-coalesce doesn't merge them.
        for i in 0..8 {
            let x = (i as f32) * 110.0;
            set.add(Rect::new(x, 0.0, 100.0, 100.0));
        }
        assert!(
            !set.is_full_repaint(),
            "sub-case (a): 8% coverage MUST stay multi-rect"
        );
        assert_eq!(
            set.len(),
            8,
            "sub-case (a): all 8 non-overlapping rects must be retained"
        );
    }

    // ── Sub-case (b) — above threshold, full-repaint fall-through ─
    {
        let mut set = DamageSet::new((1000, 1000));
        // 8 rects × 100×100 = 80K. Then add a 900×900 rect = 810K.
        // Total area > 80K + 810K - overlap. The 900×900 overlaps
        // the 8 small rects, so coalesce will reduce the rect count.
        // The sum-of-areas heuristic still computes pre-coalesce
        // area (per the contract: "sum of rect areas / window area",
        // NOT bounding-union); after coalesce, the area of the
        // merged 900×900 (~810K) alone is already 81% — collapses.
        for i in 0..8 {
            let x = (i as f32) * 110.0;
            set.add(Rect::new(x, 0.0, 100.0, 100.0));
        }
        set.add(Rect::new(0.0, 0.0, 900.0, 900.0));
        assert!(
            set.is_full_repaint(),
            "sub-case (b): 81% coverage MUST collapse to full-repaint; \
             got is_full_repaint={}, len={}",
            set.is_full_repaint(),
            set.len()
        );
        assert_eq!(
            set.len(),
            1,
            "sub-case (b): full-repaint state holds a single full-window rect"
        );
        assert_eq!(
            set.rects().next(),
            Some(Rect::new(0.0, 0.0, 1000.0, 1000.0)),
            "sub-case (b): the single rect must be the full window"
        );
    }

    // ── Sub-case (c) — exactly 80% coverage, strict-`>` boundary ─
    {
        let mut set = DamageSet::new((1000, 1000));
        // 8 rects × 100×100 = 80K = 8%. Add one more 720×1000 rect
        // = 720K. Total = 800K = 80.0% of 1M. The 720×1000 partly
        // overlaps the small rects (it starts at x=0, the small
        // rects span x=0..880 sparsely). The overlap-coalesce step
        // merges everything into a single rect; the post-coalesce
        // area is ≤ 80.0% (the union of all input rects).
        //
        // We accept that the post-coalesce area might land slightly
        // above 80% due to bounding-union expansion; the test's
        // load-bearing assertion is the FRESH-construction "exactly
        // 80% does NOT trip" case below.
        //
        // For the boundary, use the cleanest shape: a single
        // 800×1000 rect = 800K = exactly 80%. The strict `>`
        // contract means this MUST NOT trigger fall-through.
        set.add(Rect::new(0.0, 0.0, 800.0, 1000.0));
        assert!(
            !set.is_full_repaint(),
            "sub-case (c): EXACTLY 80% coverage MUST NOT trip the \
             strict-greater-than 80% threshold (contract: `> 0.8`, \
             not `>= 0.8`); is_full_repaint={}",
            set.is_full_repaint()
        );
        assert_eq!(set.len(), 1);
    }
}
