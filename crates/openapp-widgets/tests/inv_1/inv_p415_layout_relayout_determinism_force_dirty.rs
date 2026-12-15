//! Phase 4.15 invariant — **relayout determinism under FORCED dirty bits**
//! (the force-dirty redesign of L-INV4, per the orchestrator ruling that
//! the determinism witnesses must not go vacuous under a nothing-dirty
//! skip gate).
//!
//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║ GREEN MUTATION-RESISTANT GATE — NOT an intentional-RED witness.       ║
//! ║ is_red = false, by design, per the Phase-4.8 greenability ruling:     ║
//! ║ a clean behavioral RED is INFEASIBLE pre-execution because the gap    ║
//! ║ this witness closes only MATERIALIZES when a future change lands —    ║
//! ║ P4.15.13's nothing-dirty layout skip gate, or the Phase 4.15 connected ║
//! ║ taffy tree serving pass 2 from its per-node cache. Today the property ║
//! ║ holds (L-INV4 is GREEN at this HEAD), but the EXISTING harness        ║
//! ║ (`lay_out_twice`, inv_p413_common/mod.rs) recomputes pass 2 only by   ║
//! ║ ACCIDENT: dirty bits are cleared solely at end-of-paint               ║
//! ║ (runtime.rs `clear_all_dirty_bits` call site) and no paint pass runs  ║
//! ║ in that harness — so under any future skip gate pass 2 becomes a      ║
//! ║ no-op and L-INV4 goes silently VACUOUS. This witness recomputes BY    ║
//! ║ CONSTRUCTION and therefore stays load-bearing across the migration.   ║
//! ║                                                                       ║
//! ║ DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken to an approximate    ║
//! ║ compare. A failure here is an HONEST witness of either (a) layout     ║
//! ║ non-determinism or (b) a relayout path that no longer recomputes      ║
//! ║ when the production dirty bits say it must.                          ║
//! ║                                                                       ║
//! ║ Registry: docs/build/phase4.15/INDEX.md                               ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! # The property (band-aid-immune)
//!
//! Over the EXISTING random `Spec` generator (nested Column / Row
//! containers with fixed `TestBox` leaves AND real wrapping / multi-line
//! `Text` leaves), laid out through the production `Runtime::layout`:
//!
//! ```text
//!   pass 1  →  force EVERY reachable id layout-dirty  →  pass 2
//! ```
//!
//! must yield BIT-IDENTICAL committed `WidgetBounds` (`f32::to_bits` on
//! ALL FOUR rect fields) for every children-walked id. Bit-equality (not
//! approximate `==`) catches sub-ULP non-determinism — e.g. HashMap
//! iteration order leaking into the compute path.
//!
//! # Why force-dirty through the ARENA SEAM (not a viewport bounce)
//!
//! `Arena::mark_layout_dirty_for_test` (arena.rs, __test-support) flips the
//! SAME `DirtyBits::mark_layout` bits that production signal-writes flip.
//! Those bits feed BOTH relayout gatekeepers:
//!
//!   1. the C61 widget-tree cache key (`layout_subtree`:
//!      `cache_hit = !layout_dirty && prev_rect && constraints_match`) —
//!      a forced bit defeats the hit, so `widget.layout()` genuinely
//!      re-executes for every widget on pass 2;
//!   2. the selective taffy `mark_dirty` loop at the top of
//!      `Runtime::layout` — the forced bits mark every sidecar NodeId
//!      dirty, defeating taffy's per-node cache.
//!
//! A viewport bounce (layout at V', then V again) defeats only the C61
//! constraints key; taffy's multi-slot per-node cache could still serve
//! pass 3 from pass 1's slot, leaving the property vacuous. Forcing the
//! same bits production flips survives ANY future nothing-dirty skip
//! gate by construction — that is the mutation this gate pins: delete or
//! bypass the dirty-bit consultation (or make pass 2 a cache readback
//! that diverges bit-wise) and this witness fails.
//!
//! # Non-vacuity seam gates (NEVER load-bearing — AP#15)
//!
//! `Runtime::taffy_node_dirty_for_test` is read at three probe points and
//! used ONLY to prove pass 2 actually consumed the marks (vacuity gates):
//!
//!   - after pass 1: every noded LEAF reads `Some(false)` (computed,
//!     cache-fresh baseline — so the next gate is attributable to OUR
//!     marks, not residue);
//!   - after marking + the production-mirroring selective loop
//!     (`run_selective_mark_dirty_for_test`): EVERY noded id reads
//!     `Some(true)` — the forced bits reached taffy;
//!   - after pass 2: every noded LEAF reads `Some(false)` — pass 2's
//!     `compute_layout` consumed the marks.
//!
//! Leaf-scoped on the clean-reads: a CONTAINER node can be legitimately
//! re-dirtied at end-of-pass by a DESCENDANT container's `set_style`
//! (taffy propagates dirtiness to ancestors; the per-container bridge
//! computes parent stars before child stars). A leaf's node is computed
//! by its own parent's star and sits on no later ancestor chain, so its
//! clean read is unambiguous. The load-bearing observable stays the
//! committed `WidgetBounds` bit-equality — seam reads gate vacuity only,
//! never the property (no trace/return-value proxies).
//!
//! # Seam (canonical, Defect-E-immune)
//!
//! Rects are read via `Runtime::bounds_for_test_support().get(id)`
//! (NEVER `bounds_snapshot_for_test`, Defect E); ids come from the
//! recursive `Widget::children` walk from `Runtime::root()`.
//!
//! # Expected
//!
//! GREEN today AND across the Phase 4.15 taffy migration. Greenability
//! trace: mark_layout_dirty_for_test → DirtyBits.mark_layout (production
//! bits) → C61 cache-key miss → widget.layout re-executes; same bits →
//! selective taffy mark_dirty → per-node cache miss → compute_layout
//! recomputes; recomputed rects committed to WidgetBounds → bit-compared.
//! Zero new production surface — every seam already exists __test-support
//! gated.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::{
    lay_out_force_dirty_twice, on_main, spec_strategy, ForceDirtyPasses, LeafSpec, Spec, VIEW_H,
    VIEW_W,
};

use openapp_geo::Size;
use proptest::prelude::*;

/// Bit-pattern equality on all four rect fields via `f32::to_bits`.
fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

/// The shared assertion body — run for both the proptest cases and the
/// deterministic nested-spec witness. Panics (assert!) so the proptest
/// wrapper converts failures into shrinkable counterexamples via
/// `prop_assert` at the call site; the deterministic test calls it raw.
fn check_force_dirty_determinism(out: &ForceDirtyPasses) {
    // ── VACUITY GATE 0: every reachable id had a live DirtyBits sidecar
    //    entry (mark_layout_dirty_for_test returned true). An unmarked id
    //    would silently exempt that widget from the force-dirty regime.
    assert!(
        out.unmarked.is_empty(),
        "force-dirty determinism VACUITY: {} reachable id(s) had NO DirtyBits \
         sidecar entry and could not be force-marked: {:?}. Every laid-out \
         widget must own a sidecar entry.",
        out.unmarked.len(),
        out.unmarked
    );

    // ── VACUITY GATE 1: the noded subset is non-trivially populated and
    //    stable across the three probe points (same widget_to_node set).
    assert!(
        out.taffy_after_mark.len() >= 2,
        "force-dirty determinism VACUITY: < 2 reachable ids hold a taffy NodeId \
         (got {}); the seam gates would be near-vacuous. reachable = {:?}",
        out.taffy_after_mark.len(),
        out.reachable
    );
    assert_eq!(
        out.taffy_after_pass1.len(),
        out.taffy_after_mark.len(),
        "force-dirty determinism VACUITY: noded-id set changed between the \
         pass-1 probe and the post-mark probe."
    );
    assert_eq!(
        out.taffy_after_mark.len(),
        out.taffy_after_pass2.len(),
        "force-dirty determinism VACUITY: noded-id set changed between the \
         post-mark probe and the post-pass-2 probe."
    );
    assert!(
        out.taffy_after_mark.iter().any(|(_, is_leaf, _)| *is_leaf),
        "force-dirty determinism VACUITY: no LEAF widget holds a taffy NodeId — \
         the leaf-scoped clean-baseline/consumption gates would be vacuous. \
         noded = {:?}",
        out.taffy_after_mark
    );

    // ── VACUITY GATE 2 (baseline attribution): after pass 1, every noded
    //    LEAF is cache-fresh (`Some(false)`) — so Gate 3's `Some(true)` is
    //    attributable to OUR marks, not first-layout residue. (Container
    //    nodes may legitimately read dirty here: a descendant container's
    //    `set_style` re-marks its ancestor chain after the ancestor's own
    //    star computed.)
    let stale_leaves_p1: Vec<u64> = out
        .taffy_after_pass1
        .iter()
        .filter(|(_, is_leaf, dirty)| *is_leaf && *dirty)
        .map(|(id, _, _)| *id)
        .collect();
    assert!(
        stale_leaves_p1.is_empty(),
        "force-dirty determinism VACUITY (baseline): after pass 1, leaf node(s) \
         {:?} still read taffy-dirty == true; the post-mark Some(true) read \
         would not be attributable to the forced bits.",
        stale_leaves_p1
    );

    // ── VACUITY GATE 3 (marks reached taffy): after forcing EVERY
    //    reachable id's layout_dirty bit and running the
    //    production-mirroring selective loop, EVERY noded id reads
    //    `Some(true)`. If this fails, the arena-bits → taffy mark_dirty
    //    propagation (the exact seam a future skip gate must consult) is
    //    broken or bypassed.
    let unmarked_nodes: Vec<u64> = out
        .taffy_after_mark
        .iter()
        .filter(|(_, _, dirty)| !*dirty)
        .map(|(id, _, _)| *id)
        .collect();
    assert!(
        unmarked_nodes.is_empty(),
        "force-dirty determinism VACUITY (propagation): after \
         mark_layout_dirty_for_test on every reachable id + the selective \
         mark_dirty loop, noded id(s) {:?} still read taffy-dirty == false. \
         The forced DirtyBits did NOT reach taffy — pass 2 could be served \
         from cache and the determinism property would be vacuous.",
        unmarked_nodes
    );

    // ── VACUITY GATE 4 (consumption): after pass 2, every noded LEAF
    //    reads `Some(false)` — pass 2's compute_layout genuinely consumed
    //    the marks (recomputed) rather than skipping.
    let unconsumed: Vec<u64> = out
        .taffy_after_pass2
        .iter()
        .filter(|(_, is_leaf, dirty)| *is_leaf && *dirty)
        .map(|(id, _, _)| *id)
        .collect();
    assert!(
        unconsumed.is_empty(),
        "force-dirty determinism VACUITY (consumption): after pass 2, leaf \
         node(s) {:?} still read taffy-dirty == true — pass 2 did NOT \
         recompute them; the bit-equality below would compare pass 1 \
         against a skipped no-op (exactly the P4.15.13 vacuity this witness \
         exists to foreclose).",
        unconsumed
    );

    // ── NON-VACUITY 5: same id SET across the two passes (count + sorted
    //    ids). A re-layout that adds/drops ids must not let the
    //    bit-compare zip pass vacuously.
    assert_eq!(
        out.pass1.len(),
        out.pass2.len(),
        "force-dirty determinism VIOLATION (honest witness): forced re-layout \
         changed the id COUNT ({} → {}).",
        out.pass1.len(),
        out.pass2.len()
    );
    let ids1: Vec<u64> = out.pass1.iter().map(|(id, _)| *id).collect();
    let ids2: Vec<u64> = out.pass2.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        &ids1, &ids2,
        "force-dirty determinism VIOLATION (honest witness): forced re-layout \
         changed the id SET / order.\n  pass1 = {ids1:?}\n  pass2 = {ids2:?}"
    );
    assert!(
        out.pass1.len() >= 2,
        "force-dirty determinism non-vacuity: < 2 rects compared. ids = {ids1:?}"
    );

    // ── LOAD-BEARING OBSERVABLE: every id's committed WidgetBounds rect
    //    is bit-identical across pass 1 and the GENUINELY-RECOMPUTED
    //    pass 2. This — not any seam read above — is the property.
    for ((id1, r1), (id2, r2)) in out.pass1.iter().zip(out.pass2.iter()) {
        assert_eq!(
            id1, id2,
            "force-dirty determinism: zip id mismatch despite equal sorted id \
             sets — internal inconsistency."
        );
        assert!(
            rect_bits_equal(*r1, *r2),
            "force-dirty determinism VIOLATION (honest witness): widget {id1} \
             bounds differ BIT-PATTERN across a forced re-layout.\n  \
             pass1 = {r1:?}\n  pass2 = {r2:?}\n\
             Layout must be a pure function of (tree, viewport): with every \
             dirty bit forced, pass 2 recomputed from scratch and MUST land \
             on the identical bits. A divergence means a non-deterministic \
             input leaked into the compute path (HashMap iteration order, an \
             unstable text-shaping cache, an order-dependent taffy walk). \
             Do NOT weaken to an approximate compare."
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Force-dirty relayout determinism over random nested Column/Row
    /// trees with wrapping Text — pass 2 recomputes BY CONSTRUCTION.
    #[test]
    fn p415_force_dirty_relayout_determinism(spec in spec_strategy()) {
        let viewport = Size { width: VIEW_W, height: VIEW_H };
        let out = on_main(move || lay_out_force_dirty_twice(spec, viewport));
        // assert!-based body → wrap so proptest reports the shrunk spec.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || check_force_dirty_determinism(&out)
        ));
        if let Err(panic) = r {
            let msg = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "non-string panic".to_string());
            prop_assert!(false, "{}", msg);
        }
    }
}

/// Deterministic nested-spec leg — a fixed Col{ Text-multiline, Col{ Box,
/// Text-wrap }, Row[ Box, Text ] } tree so a failure reproduces without
/// proptest shrinking and the seam-gate transitions are pinned on a tree
/// with BOTH nested containers and mixed leaves.
#[test]
fn p415_force_dirty_relayout_determinism_nested_witness() {
    let spec = Spec::Col {
        gap: 6.0,
        padding: 4.0,
        children: vec![
            Spec::Leaf(LeafSpec::Text {
                content: "first body line\nsecond body line\nthird body line\nfourth body line\nfifth body line".to_string(),
                font_size: 16.0,
            }),
            Spec::Col {
                gap: 3.0,
                padding: 2.0,
                children: vec![
                    Spec::Leaf(LeafSpec::Fixed { w: 60.0, h: 24.0 }),
                    Spec::Leaf(LeafSpec::Text {
                        content: "wrapping multi word body content that should reflow across several distinct lines".to_string(),
                        font_size: 14.0,
                    }),
                ],
            },
            Spec::Row {
                gap: 5.0,
                padding: 3.0,
                leaves: vec![
                    LeafSpec::Fixed { w: 40.0, h: 18.0 },
                    LeafSpec::Text {
                        content: "Save".to_string(),
                        font_size: 13.0,
                    },
                ],
            },
        ],
    };
    let viewport = Size {
        width: VIEW_W,
        height: VIEW_H,
    };
    let out = on_main(move || lay_out_force_dirty_twice(spec, viewport));
    check_force_dirty_determinism(&out);
}
