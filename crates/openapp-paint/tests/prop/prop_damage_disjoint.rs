//! **openapp-paint airtight — card B-damage: DamageSet DISJOINTNESS oracle.**
//!
//! Property (the documented core invariant — `damage.rs` module docs §1 /
//! the [`DamageSet`] struct docstring): for ANY sequence of finite,
//! non-empty [`Rect`]s fed to [`DamageSet::add`], once the set is NOT in
//! the full-repaint state, its retained rects are **pairwise disjoint** —
//! no `i < j` pair strictly intersects (shares positive interior area).
//!
//! This is the band-aid-immune oracle for the cache-damage-1 fix: the
//! capacity-8 existing-existing merge branch (`is_new_pair == false`)
//! merges two existing rects into their bounding union, then pushes the
//! incoming `current` standalone — but the pre-fix code never re-ran the
//! Limit-1 overlap-coalesce scan over the result. The merged bounding-union
//! rect can geometrically CONTAIN (or strictly overlap) the standalone
//! `current` (or a third rect), leaving the set holding an intersecting
//! pair. That overlap area is then double-counted in the Limit-3
//! `total_area` sum, which can spuriously flip the strict `> 0.8`
//! full-repaint decision.
//!
//! The witness drives the *real* public `DamageSet::add` / `rects()` /
//! `is_full_repaint()` surface — no hand-rolled geometry, no source greps.
//!
//! Why this property is sound to assert unconditionally:
//!   - Empty / degenerate rects are silently dropped by `add()`, so they
//!     cannot create a phantom overlap.
//!   - In the full-repaint state the set is intentionally a single
//!     full-window rect (trivially disjoint — only one rect), so we assert
//!     the pairwise-disjoint invariant only in the non-full-repaint state,
//!     which is exactly where the multi-clip path consumes `rects()`.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-paint --features __test-support \
//!     --test prop_damage_disjoint
//! ```

use openapp_geo::Rect;
use openapp_paint::DamageSet;
use proptest::prelude::*;

/// A fully-arbitrary finite, non-empty rect over a moderate plane. Sizes
/// are strictly positive (>= 1.0) so `add()` never drops the rect as empty
/// — keeping the search focused on the disjointness logic, not the
/// drop-empty fast path.
fn arbitrary_nonempty_rect() -> impl Strategy<Value = Rect> {
    (
        -1_000.0f32..1_000.0f32,
        -1_000.0f32..1_000.0f32,
        1.0f32..400.0f32,
        1.0f32..400.0f32,
    )
        .prop_map(|(x, y, w, h)| Rect::new(x, y, w, h))
}

/// A randomized "GAP-TRAP" sequence — the structural shape that exercises
/// the cache-damage-1 breach.
///
/// The breach fires when, at capacity, the smallest-growth pair is two
/// EXISTING rects whose bounding union geometrically ENGULFS a third,
/// standalone-inserted rect. Crucially, in Limit 1 the incoming rect is
/// already coalesced against every existing rect, so it overlaps NONE of
/// them individually — the engulfing rect only appears once two existing
/// rects merge across the gap the incoming rect sits in. Fully-random rects
/// hit this needle far too rarely (dense clusters get coalesced away in
/// Limit 1; sparse ones never produce an engulfing union), so this strategy
/// generates a parametric family of the breach shape directly:
///
///   - two parallel horizontal strips at `y0` and `y0 + strip_h + gap`
///     (a vertical gap of height `gap >= 2.0` between them so they do NOT
///     touch and both survive Limit 1),
///   - a NARROW "trap" rect placed strictly INSIDE that gap (so it overlaps
///     neither strip, but DOES fall inside their bounding union),
///   - six far-apart filler rects to drive the set to capacity (8) so the
///     trap insert hits the capacity-8 branch.
///
/// The strips' growth ratio (`area(union)/(area_a+area_b) = 1 + gap/(2·h)`)
/// is the global minimum precisely when (a) the gap is small relative to the
/// strip height, so merging the two strips wastes little, AND (b) the trap is
/// NARROW relative to the strips, so merging the trap into either strip would
/// inflate the union across the full strip width plus the gap — an expensive
/// existing-new move. Under those conditions the existing-existing strip pair
/// is selected and the trap inserts standalone, reproducing the exact pre-fix
/// breach. Parameters are randomized (within the breach-firing region,
/// verified by an offline ratio sweep) so the property is not a single
/// hard-coded vector. The disjointness invariant must hold for EVERY instance.
fn gap_trap_sequence() -> impl Strategy<Value = Vec<Rect>> {
    (
        -500.0f32..500.0f32, // y0 — strips' base y
        -500.0f32..500.0f32, // x0 — strips' base x
        20.0f32..300.0f32,   // strip_w — strip width
        5.0f32..40.0f32,     // strip_h — strip height
        // gap kept SMALL relative to strip_h so the strip pair is the cheapest
        // merge (ratio 1 + gap/(2·h) stays well below the trap-into-strip
        // ratio). Expressed as a fraction of strip_h via `gap_frac` below.
        0.1f32..1.5f32, // gap_frac — gap = gap_frac · strip_h (clamped >= 2.0)
    )
        .prop_map(|(y0, x0, strip_w, strip_h, gap_frac)| {
            // Gap small relative to strip height, but >= 2.0 so the strips do
            // NOT touch (intersects() is strict) and both survive Limit 1.
            let gap = (gap_frac * strip_h).max(2.0);
            // Two non-touching horizontal strips bounding the vertical gap.
            let top = Rect::new(x0, y0, strip_w, strip_h);
            let bot = Rect::new(x0, y0 + strip_h + gap, strip_w, strip_h);
            // A NARROW trap rect (width ~10% of the strip) that SPANS THE FULL
            // GAP height: its top edge touches the upper strip's bottom edge and
            // its bottom edge touches the lower strip's top edge. `intersects()`
            // is strict, so an edge touch is NOT an overlap — the trap overlaps
            // NEITHER strip in Limit 1 and survives standalone. Spanning the
            // whole gap is what makes merging the trap INTO a strip expensive
            // (the union grows by the entire gap span), so the cheap strip-strip
            // pair wins the smallest-growth scan and the trap inserts STANDALONE
            // — landing strictly inside the merged strip bounding-union (the
            // exact pre-fix breach). A short, vertically-centered trap (the
            // earlier shape) made trap-into-strip cheap enough to win the scan
            // instead, so the existing-existing branch never fired and this
            // oracle was vacuously green even on the pre-fix code.
            let trap_w = (strip_w * 0.1).max(1.0);
            let trap_x = x0 + strip_w * 0.5 - trap_w * 0.5;
            let trap_y = y0 + strip_h;
            let trap_h = gap;
            let trap = Rect::new(trap_x, trap_y, trap_w, trap_h);
            // Six far-apart fillers (well outside the strips' region) so the
            // set reaches capacity 8 before the trap arrives, and so every
            // existing-new growth ratio for the trap is large.
            let mut seq = vec![top, bot];
            for k in 1..=6i32 {
                seq.push(Rect::new(
                    5_000.0 + (k as f32) * 1_000.0,
                    5_000.0,
                    10.0,
                    10.0,
                ));
            }
            seq.push(trap);
            seq
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, ..ProptestConfig::default() })]

    /// THE oracle (arbitrary inputs): after feeding ANY sequence of finite
    /// non-empty rects, if the set is not in full-repaint mode, every
    /// retained pair is pairwise non-intersecting. This is the broad
    /// totality sweep; the targeted `gap_trap` variant below is what
    /// reliably exercises the cache-damage-1 breach region.
    #[test]
    fn add_keeps_rects_pairwise_disjoint_when_not_full_repaint(
        // 9..=40 rects guarantees we cross CAPACITY (8) and exercise the
        // capacity-8 replacement branch (both is_new_pair arms) repeatedly.
        seq in prop::collection::vec(arbitrary_nonempty_rect(), 9..=40),
        // A large window keeps the set in the multi-rect (partial-repaint)
        // form — where the disjointness invariant MUST hold — instead of
        // the 80% threshold collapsing it to a single full-window rect
        // (which would make the property vacuously true and mask the bug).
        win_w in 4_000u32..20_000u32,
        win_h in 4_000u32..20_000u32,
    ) {
        assert_disjoint_after_adds(&seq, (win_w, win_h));
    }

    /// THE oracle (targeted GAP-TRAP shape): the same disjointness invariant
    /// over the parametric breach family. FAILS on the pre-fix code (the
    /// existing-existing union engulfs the standalone trap rect); PASSES once
    /// the re-coalesce pass is restored.
    #[test]
    fn gap_trap_capacity_8_existing_existing_merge_stays_disjoint(
        seq in gap_trap_sequence(),
    ) {
        // Large fixed window — the gap-trap geometry is a tiny fraction of
        // it, so the 80% threshold never fires and the set stays multi-rect.
        assert_disjoint_after_adds(&seq, (10_000, 10_000));
    }
}

/// Drive `add()` over `seq` and assert the pairwise-disjoint invariant in
/// the non-full-repaint state.
fn assert_disjoint_after_adds(seq: &[Rect], window: (u32, u32)) {
    let mut set = DamageSet::new(window);
    for r in seq {
        set.add(*r);
    }

    // In full-repaint state the set is a single full-window rect — the
    // pairwise invariant is vacuously true; the meaningful assertion is the
    // multi-rect (partial-repaint) state.
    if set.is_full_repaint() {
        return;
    }

    let rects: Vec<Rect> = set.rects().collect();
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            assert!(
                !rects[i].intersects(rects[j]),
                "DISJOINT invariant breached: rects[{i}]={:?} intersects \
                 rects[{j}]={:?}\nfull set = {rects:?}\nwindow = {window:?}\n\
                 input seq = {seq:?}",
                rects[i],
                rects[j],
            );
        }
    }
}
