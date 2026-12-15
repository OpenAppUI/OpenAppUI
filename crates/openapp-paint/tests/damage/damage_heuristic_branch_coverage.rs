//! Branch coverage for the three [`DamageSet`] heuristic branches that
//! survived mutation in the prior audit.
//!
//! These are concrete table-driven behavioral tests (NOT proptest — proptest
//! is not a paint dev-dep). Each asserts a concrete observable rect set / flag,
//! never `is_some()`-style plumbing. Each test pins WHICH branch fired by the
//! exact geometry it produces, so the named mutant goes RED.
//!
//! Covered branches (see `crates/openapp-paint/src/damage.rs`):
//!
//! 1. **Capacity-8 `is_new_pair = true` selection correctness.** The
//!    existing-new merge path (`self.rects[i] = bounding_union(rects[i],
//!    current)`) must merge `current` into the *correct* `rects[i]`, which is
//!    NOT necessarily `rects[0]`. A mutant that hard-codes the merge target to
//!    index 0 produces a wildly different union and fails.
//!
//! 2. **Lowest-combined-index tie-break.** When two candidate pairs share the
//!    minimal growth ratio, the strict `ratio < b` comparison keeps the
//!    first-encountered (lowest combined index) pair. A mutant flipping `<` to
//!    `<=` lets the later equal-ratio pair overwrite the choice, producing a
//!    different merge and failing.
//!
//! 3. **80% FULL_REPAINT_THRESHOLD boundary band.** The strict `> 0.8`
//!    inequality means 79% / 79.9% / exactly-80% stay multi-rect while
//!    80.2% / 81% collapse to a single full-window rect. A mutant moving the
//!    constant to 0.805 fails the 80.2% point; a mutant moving it to 0.795
//!    fails the 79.9% and exactly-80% points.

use openapp_geo::Rect;
use openapp_paint::{DamageSet, DAMAGE_SET_CAPACITY, FULL_REPAINT_THRESHOLD};

/// Helper: collect the set's rects into a Vec for order-independent membership
/// assertions.
fn rects_of(set: &DamageSet) -> Vec<Rect> {
    set.rects().collect()
}

/// Helper: does the set contain exactly this rect (by value)?
fn contains_rect(set: &DamageSet, r: Rect) -> bool {
    set.rects().any(|x| x == r)
}

// ── Branch 1 — capacity-8 `is_new_pair = true` merges into the CORRECT,
//                non-zero index ──────────────────────────────────────────────
//
// Build the set at exactly CAPACITY (8) with 8 disjoint 10×10 rects on a
// 1000-px grid (indices 0..7 at x = 0, 1000, …, 7000). The 9th rect arrives
// touching rects[5] (at x = 5010, adjacent to rects[5] at x = 5000), far from
// everything else.
//
// growth_ratio analysis (verified numerically):
//   - existing-existing pairs: all ≥ 1000-px apart → ratios ≫ 1.0.
//   - existing-new pair (5, current): adjacent → ratio == 1.0 (the minimum).
//   - existing-new pair (0, current): rects[0]@0 vs current@5010 → ratio ≫ 1.0.
//
// So the correct move is is_new_pair=true, merging `current` into rects[5],
// yielding the 20×10 union at x = 5000. A mutant that always merges `current`
// into rects[0] would instead produce a ~5020-wide union spanning x=0..5020 —
// absent here, and rects[5]'s standalone 10×10 would survive.
#[test]
fn capacity8_is_new_pair_merges_into_correct_nonzero_index() {
    // Large window so the threshold (Limit 3) never trips and we isolate Limit 2.
    let mut set = DamageSet::new((10_000, 10_000));
    for i in 0..8 {
        set.add(Rect::new((i as f32) * 1000.0, 0.0, 10.0, 10.0));
    }
    assert_eq!(
        set.len(),
        DAMAGE_SET_CAPACITY,
        "must be at capacity (8) before the 9th add; rects={:?}",
        rects_of(&set)
    );

    // 9th rect: touching rects[5] (x=5000..5010) at x=5010. intersects() is
    // strict (zero-area touch = no intersection), so Limit 1 does NOT coalesce
    // it — it reaches the capacity-8 scan as a standalone `current`.
    set.add(Rect::new(5010.0, 0.0, 10.0, 10.0));

    let rects = rects_of(&set);
    assert_eq!(
        set.len(),
        DAMAGE_SET_CAPACITY,
        "set stays at capacity after the merge; rects={rects:?}"
    );

    // The correct existing-new merge: rects[5] (x=5000) ∪ current (x=5010) =
    // 20×10 at x=5000.
    assert!(
        contains_rect(&set, Rect::new(5000.0, 0.0, 20.0, 10.0)),
        "is_new_pair=true must merge `current` into rects[5] (NOT rects[0]); \
         the 20×10 union at x=5000 must be present; rects={rects:?}"
    );

    // A mutant that always merged into rects[0] would produce this giant union.
    assert!(
        !contains_rect(&set, Rect::new(0.0, 0.0, 5020.0, 10.0)),
        "merge target must NOT be hard-coded to rects[0]; the x=0..5020 union \
         that an always-merge-into-0 mutant produces must be absent; \
         rects={rects:?}"
    );

    // rects[5]'s original standalone 10×10 must be GONE (it was consumed by the
    // merge), proving rects[5] — not some other index — was the merge target.
    assert!(
        !contains_rect(&set, Rect::new(5000.0, 0.0, 10.0, 10.0)),
        "rects[5]'s standalone 10×10 must be consumed by the merge; rects={rects:?}"
    );

    // rects[0] must survive untouched (it was NOT the merge target).
    assert!(
        contains_rect(&set, Rect::new(0.0, 0.0, 10.0, 10.0)),
        "rects[0] must survive untouched as a standalone 10×10; rects={rects:?}"
    );

    // No spurious full-repaint: total area = 9 × 100 = 900 px² ≪ 80% of 100M.
    assert!(
        !set.is_full_repaint(),
        "tiny total area must not trip the 80% threshold; rects={rects:?}"
    );
}

// ── Branch 2 — lowest-combined-index tie-break on EQUAL growth ratio ─────────
//
// Two existing-existing pairs are each exactly adjacent (growth ratio 1.0):
//   pair A: rects[0]@x=0  &  rects[1]@x=10    (combined index 0+1 = 1)
//   pair B: rects[2]@x=2000 & rects[3]@x=2010 (combined index 2+3 = 5)
// rects[4..7] are ≥1000 px apart; `current` (the 9th add) is far from all → its
// existing-new ratios are all ≫ 1.0, so the minimum is the 1.0 tie between
// pair A and pair B.
//
// Iteration order visits (0,1) before (2,3). With the correct strict `ratio < b`
// the first minimum (pair A) is KEPT. A mutant flipping to `ratio <= b` lets the
// later equal-ratio pair B overwrite the choice.
//
// Observable discriminator:
//   correct: pair A merged → 20×10 union at x=0 present; rects[2] & rects[3]
//            survive SEPARATELY (two 10×10 at x=2000 and x=2010).
//   mutant : pair B merged → 20×10 union at x=2000 present; rects[0] & rects[1]
//            survive separately.
#[test]
fn capacity8_tie_break_keeps_lowest_combined_index_pair() {
    let mut set = DamageSet::new((10_000, 10_000));
    // pair A — adjacent at x=10 (touching, not intersecting → both retained).
    set.add(Rect::new(0.0, 0.0, 10.0, 10.0)); // index 0
    set.add(Rect::new(10.0, 0.0, 10.0, 10.0)); // index 1
                                               // pair B — adjacent at x=2010 (touching).
    set.add(Rect::new(2000.0, 0.0, 10.0, 10.0)); // index 2
    set.add(Rect::new(2010.0, 0.0, 10.0, 10.0)); // index 3
                                                 // four far-apart fillers → 8 total (at capacity).
    set.add(Rect::new(4000.0, 0.0, 10.0, 10.0)); // index 4
    set.add(Rect::new(5000.0, 0.0, 10.0, 10.0)); // index 5
    set.add(Rect::new(6000.0, 0.0, 10.0, 10.0)); // index 6
    set.add(Rect::new(7000.0, 0.0, 10.0, 10.0)); // index 7
    assert_eq!(
        set.len(),
        DAMAGE_SET_CAPACITY,
        "must be at capacity (8) before the 9th add; rects={:?}",
        rects_of(&set)
    );

    // 9th rect, far from everything → all existing-new ratios ≫ 1.0; the tie is
    // strictly between pair A and pair B at ratio 1.0.
    set.add(Rect::new(9000.0, 0.0, 10.0, 10.0));

    let rects = rects_of(&set);
    assert_eq!(
        set.len(),
        DAMAGE_SET_CAPACITY,
        "stays at capacity after the merge; rects={rects:?}"
    );

    // CORRECT (strict `<`): pair A (lowest combined index) wins.
    assert!(
        contains_rect(&set, Rect::new(0.0, 0.0, 20.0, 10.0)),
        "tie-break must keep the lowest-combined-index pair A (rects[0]&[1]); \
         its 20×10 union at x=0 must be present; rects={rects:?}"
    );
    // pair B must remain SEPARATE — the proof that B was NOT the chosen merge.
    assert!(
        contains_rect(&set, Rect::new(2000.0, 0.0, 10.0, 10.0)),
        "rects[2] must survive as a standalone 10×10 (pair B NOT merged); \
         rects={rects:?}"
    );
    assert!(
        contains_rect(&set, Rect::new(2010.0, 0.0, 10.0, 10.0)),
        "rects[3] must survive as a standalone 10×10 (pair B NOT merged); \
         rects={rects:?}"
    );

    // MUTANT (`<=`): pair B would have been chosen → these must be ABSENT.
    assert!(
        !contains_rect(&set, Rect::new(2000.0, 0.0, 20.0, 10.0)),
        "a `<=` mutant would merge pair B into a 20×10 union at x=2000; it must \
         be absent under the correct strict-`<` tie-break; rects={rects:?}"
    );
    // …and under the mutant, pair A would survive separately → rects[1] alone.
    assert!(
        !contains_rect(&set, Rect::new(10.0, 0.0, 10.0, 10.0)),
        "rects[1] must be consumed by the pair-A merge (NOT survive standalone, \
         which is what the `<=` mutant would leave); rects={rects:?}"
    );

    assert!(
        !set.is_full_repaint(),
        "tiny total area must not trip the 80% threshold; rects={rects:?}"
    );
}

// ── Branch 3 — 80% FULL_REPAINT_THRESHOLD boundary band ──────────────────────
//
// Window 1000×1000 = 1,000,000 px². A single w×1000 rect has area w×1000 px²,
// so coverage = w / 1000. All chosen widths give EXACTLY representable f64
// products (no f32 rounding error), pinning the ratio precisely:
//
//   width  area      ratio   correct(>0.80)  mut(>0.805)  mut(>0.795)
//   790    790_000   0.790   false           false        false?(0.79<0.795 → false)
//   799    799_000   0.799   false           false        TRUE  ← kills 0.795 mutant
//   800    800_000   0.800   false (strict!) false        TRUE  ← kills 0.795 mutant + pins exact boundary
//   802    802_000   0.802   TRUE            FALSE         true  ← kills 0.805 mutant
//   810    810_000   0.810   true            true          true
//
// The strict-`>` contract (documented: "exactly 80% does NOT trigger") makes
// the 800-px point the load-bearing boundary witness. The 802 and 799/800
// points fence the constant on both sides of 0.80.
#[test]
fn full_repaint_threshold_boundary_band() {
    // Document the constant the band is fenced against (guards against the
    // crate silently changing the threshold out from under these widths).
    assert!(
        (FULL_REPAINT_THRESHOLD - 0.8).abs() < 1e-12,
        "this band assumes FULL_REPAINT_THRESHOLD == 0.8; got {FULL_REPAINT_THRESHOLD}"
    );

    // (width, expected_full_repaint, label)
    let cases: &[(f32, bool, &str)] = &[
        (790.0, false, "79.0% — comfortably below the 80% threshold"),
        (
            799.0,
            false,
            "79.9% — just below; a 0.795 mutant would wrongly trip here",
        ),
        (
            800.0,
            false,
            "exactly 80.0% — strict `>` means this must NOT trip",
        ),
        (
            802.0,
            true,
            "80.2% — just above; a 0.805 mutant would wrongly NOT trip here",
        ),
        (810.0, true, "81.0% — comfortably above the 80% threshold"),
    ];

    for &(w, expect_full, label) in cases {
        let mut set = DamageSet::new((1000, 1000));
        // Single rect: w × 1000 → coverage = w / 1000 of the window.
        set.add(Rect::new(0.0, 0.0, w, 1000.0));

        assert_eq!(
            set.is_full_repaint(),
            expect_full,
            "case [{label}]: rect {w}×1000 over a 1000×1000 window → \
             is_full_repaint() must be {expect_full}; got {}",
            set.is_full_repaint()
        );

        if expect_full {
            // Collapsed: a single full-window rect.
            assert_eq!(
                set.len(),
                1,
                "case [{label}]: full-repaint state holds exactly one rect"
            );
            assert_eq!(
                set.rects().next(),
                Some(Rect::new(0.0, 0.0, 1000.0, 1000.0)),
                "case [{label}]: the single rect must be the full window"
            );
        } else {
            // Multi-rect (here: the single input rect, unchanged).
            assert_eq!(
                set.len(),
                1,
                "case [{label}]: below-threshold keeps the input rect"
            );
            assert_eq!(
                set.rects().next(),
                Some(Rect::new(0.0, 0.0, w, 1000.0)),
                "case [{label}]: below-threshold rect must be unchanged (NOT \
                 collapsed to the full window)"
            );
        }
    }
}
