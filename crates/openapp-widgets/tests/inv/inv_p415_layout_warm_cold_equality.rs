//! Phase 4.15 invariant **L-INV-WC — warm-cache-vs-cold-tree equality**
//! (cache-TRANSPARENCY oracle).
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ GREEN WITNESS (is_red = false) — EXPECTED TO PASS today AND after ║
//! ║ every Phase 4.15 card. This is an ACCEPTANCE GATE for P4.15.15    ║
//! ║ (cache/dirty reconciliation + determinism anti-vacuity, ruling 4) ║
//! ║ and the P4.15.13 authority-swap card: it must stay GREEN across   ║
//! ║ the bridge → connected-taffy-tree migration.                      ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken `to_bits`        ║
//! ║ equality to an approximate compare.                               ║
//! ║ Registry: docs/build/phase4.15/INDEX.md.                          ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # Witness-consolidation note (council-1 ledger reconcile)
//!
//! This file is the SURVIVING warm-vs-cold witness of the near-duplicate
//! pair flagged in the council-1 ledger reconcile (`{this file}` vs the
//! deleted `inv_p415_warm_cache_vs_cold_tree_equality.rs`). It was kept as
//! the stronger witness: generative breadth (deterministic fixed-tree leg
//! + two proptest legs over `spec_strategy`), a production-mirroring
//! force-dirty seam, and taffy-node consumption non-vacuity gates that
//! survive the Defect-B steady-dirty collision regime. The deleted file's
//! one UNIQUE regime — a DEEP descendant dirtied through the REAL
//! production signal-write path under a clean Px/Px ancestor (root stays
//! CLEAN) — was MERGED IN as the `deep_descendant_dirty_*` leg below; it
//! pins ruling 4's failure mode (a skip gate keyed on "root dirty" instead
//! of "ANY widget layout_dirty") on the genuine `Signal::set` +
//! `flush_signals` path rather than the test-only mark seam.
//!
//! # The property (band-aid-immune, vacuity-immune)
//!
//! The committed `WidgetBounds` of a **WARM** runtime — `Runtime::layout`
//! at `viewport`, end-of-frame paint (clears every `DirtyBits`), FORCE-
//! dirty via the arena dirty-bit seam, `Runtime::layout` again — must be
//! **bit-equal** (`f32::to_bits` on all FOUR rect fields, same id set) to
//! a **FRESH** runtime's first **COLD** solve of the identical `Spec` at
//! the same viewport:
//!
//! ```text
//!   warm_pass2[id].{x,y,w,h}.to_bits() == cold[id].{x,y,w,h}.to_bits()
//! ```
//!
//! Layout caching must be **transparent**: a cache may only ever change
//! WHEN geometry is computed, never WHAT geometry is committed. The cold
//! side genuinely computes by construction (a fresh runtime has nothing
//! cached and nothing to skip), so **no present or future nothing-dirty
//! skip gate can vacuate this witness** — that is the design delta over
//! the plain L-INV4 relayout-determinism shape, which compares two passes
//! of the SAME runtime and would silently degenerate to `x == x` under a
//! global "nothing dirty → skip layout" gate (P4.15.13 driver swap).
//!
//! # Why GREEN today / what flips it RED
//!
//! Today (per-container frozen-pre-measure bridge + C61 widget-tree
//! dirty-skip): warm pass 2 either recomputes (forced-dirty subtrees;
//! layout is a pure function of (tree, viewport), pinned bit-exact by
//! L-INV4) or reuses pass-1 rects (clean subtrees, C61 cache hit) which
//! are themselves bit-equal to a cold solve — so warm == cold. GREEN.
//!
//! After Phase 4.15 (ONE connected per-window taffy tree, per-node
//! caches, measure-context memos — P4.15.13/P4.15.15): a warm recompute
//! consults taffy's multi-slot per-node caches and any measure memo. A
//! **stale entry** (broken invalidation in the cache/dirty
//! reconciliation), a **key-collided entry** (one node's slot served for
//! another's query), a **measure-memo staleness**, or a **warm-path ≠
//! cold-path compute divergence** (even sub-ULP, e.g. cached partials
//! rounding differently) serves wrong geometry on the warm side while
//! the cold tree computes correctly → bit-divergence → RED. This is
//! exactly the §3.3 stale-PerformLayout-cache failure class that
//! produced the 72→60 L-INV4 red, re-pinned with an oracle that survives
//! the deletion of the reconcile family. (Stale-after-CONTENT-change is
//! covered by the sibling redx/seam P4.15 witnesses that drive real
//! signal writes; THIS witness pins that warm recompute itself is
//! transparent.)
//!
//! # Force-dirty design (BINDING, per the E7 card)
//!
//! - Marks go through the **arena dirty-bit seam**
//!   (`WidgetArena::mark_layout_dirty_for_test`, `arena.rs:1425`) — the
//!   SAME `DirtyBits::mark_layout` bits production signal-writes flip.
//!   NOT a viewport bounce: a bounce defeats only the C61 constraints
//!   key while taffy's multi-slot per-node cache can still serve pass 2
//!   from pass 1's slot, leaving the property vacuous.
//! - The seam reads (`taffy_node_dirty_for_test` `Some(true)` after the
//!   production-mirroring selective gate; consumption after pass 2) are
//!   **non-vacuity gates ONLY** — they prove pass 2 genuinely consumed
//!   marks. The load-bearing observable stays the committed
//!   `WidgetBounds` bit-equality (AP#15: real downstream observable, no
//!   trace/return proxies).
//! - The consumption read is **ATTRIBUTABLE-EXISTENTIAL** (≥ 1
//!   baseline-clean marked id flips `Some(true)` → `Some(false)`/gone
//!   across pass 2), NOT universal. Under today's Defect-B bridge the
//!   `widget_to_node` sidecar is keyed by SYNTHETIC child-index ids
//!   (`flex_helper.rs::synthetic_widget_id`) that collide with real
//!   arena ids, and the per-container node-claim cycle (`set_children`
//!   detach/reparent, `layout_ctx.rs:565-655`) re-dirties
//!   ALREADY-COMPUTED nodes through taffy's upward dirt propagation —
//!   such collided entries are steady-dirty at EVERY pass end, so a
//!   universal per-id gate false-trips (proven empirically: ids
//!   {4,14}/{7} on random shapes while the bit-equality held), and a
//!   chain whose keys are ALL steady-dirty makes even an unscoped
//!   existential read flaky. The harness therefore probes the marked
//!   keys' steady BASELINE state before forcing the marks; consumption
//!   is claimed only over keys the marks demonstrably flipped. ZERO
//!   attributable transitions is the full-skip vacuity this gate exists
//!   to catch (a nothing-dirty gate ate the marks). RATCHET: once
//!   P4.15.3 keys nodes by REAL arena WidgetIds and ONE connected tree
//!   computes per root, P4.15.15 should tighten this gate to universal
//!   per-id consumption (post-migration a pass leaves NO steady-dirty
//!   nodes, so every marked key is attributable).
//! - The `SubtreeSeed` leg closes the picked id UPWARD to the root —
//!   the ancestor chain production signal-write propagation flips — so
//!   the partial-dirt state is production-reachable, and pass 2 MIXES
//!   genuine recompute with cache-served clean subtrees: the regime
//!   where a collided/stale cache slot actually bites.
//!
//! # Seam (canonical, Defect-E-immune)
//!
//! All rects via `Runtime::bounds_for_test_support().get(id)` (NEVER
//! `bounds_snapshot_for_test`, Defect E); ids from the recursive
//! `Widget::children` walk from `Runtime::root()`. Fresh-arena id
//! allocation is deterministic (`WidgetArena::next_id` starts at
//! `NonZeroU64::MIN` per arena), so the warm and cold runtimes enumerate
//! the IDENTICAL id set — asserted, not assumed.
//!
//! # Mutation resistance (greenability trace, Phase-4.8 discipline)
//!
//! - Serve a stale/collided cache slot on the warm recompute → warm
//!   pass 2 diverges from cold → RED at the bit-compare.
//! - Make the warm recompute path compute differently from the cold
//!   build path (post-swap incremental vs full build skew) → RED.
//! - Drop the force-dirty plumbing (marks never reach taffy nodes) →
//!   RED at the `Some(true)` non-vacuity gate.
//! - Make pass 2 skip ENTIRELY (a nothing-dirty skip gate eats the
//!   marks; ZERO baseline-clean forced nodes flip clean) → RED at the
//!   attributable-existential consumption gate.
//! - Make pass 2 PARTIALLY serve stale geometry for skipped subtrees →
//!   RED at the bit-compare (the cold side genuinely computed the
//!   correct rects).
//! - Break fresh-arena id determinism (id-keyed cache collisions across
//!   rebuilds — the Defect-B class) → RED at the id-set equality.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::{
    lay_out_warm_cold, on_main, spec_strategy, LeafSpec, Spec, WarmColdRun, WarmMarkPlan, VIEW_H,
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

/// Shared assertion body for both legs. `Result`-returning so the
/// proptest legs surface failures as `prop_assert!`-style errors via
/// `?` while the deterministic leg unwraps.
fn check_warm_cold(run: &WarmColdRun, leg: &str) -> Result<(), String> {
    macro_rules! ensure {
        ($cond:expr, $($msg:tt)+) => {
            if !$cond {
                return Err(format!($($msg)+));
            }
        };
    }

    // ── SETUP: every force-dirty mark landed on a live sidecar. ──────
    ensure!(
        run.mark_failed.is_empty(),
        "[{leg}] SETUP: mark_layout_dirty_for_test returned false for ids {:?} — \
         every laid-out widget must own a DirtyBits sidecar entry.",
        run.mark_failed
    );

    // ── NON-VACUITY 1: warm and cold enumerate the SAME widget set. Widget
    //    ids are process-unique, so the cold runtime's ids follow the warm
    //    one's; the identical Spec mints them in the same order, so each id's
    //    offset from its run's first id names the same widget (a skew would
    //    also let the bit-compare zip pass vacuously). ─────────────────────
    fn offsets(ids: &[u64]) -> Vec<u64> {
        let base = ids.first().copied().unwrap_or(0);
        ids.iter().map(|id| id - base).collect()
    }
    let warm_ids: Vec<u64> = run.warm_pass2.iter().map(|(id, _)| *id).collect();
    let cold_ids: Vec<u64> = run.cold.iter().map(|(id, _)| *id).collect();
    ensure!(
        offsets(&warm_ids) == offsets(&cold_ids),
        "[{leg}] L-INV-WC VIOLATION (honest witness): warm and cold runtimes \
         enumerated DIFFERENT widget sets (by mint order) for the identical Spec.\n  \
         warm = {:?}\n  cold = {:?}\nFresh-arena id allocation must follow the \
         build order — an id-keyed cache keyed on skewed ids is the Defect-B class.",
        warm_ids,
        cold_ids
    );

    // ── NON-VACUITY 2: a real, populated tree. ───────────────────────
    ensure!(
        run.warm_pass2.len() >= 2,
        "[{leg}] non-vacuity: < 2 rects compared ({}) — equality law near-vacuous.",
        run.warm_pass2.len()
    );

    // ── NON-VACUITY 3: the variable-height text-measure path is
    //    exercised (>= 1 multi-line Text leaf) — post-migration this is
    //    the measure-context/memo path whose staleness this witness
    //    exists to catch. ───────────────────────────────────────────
    ensure!(
        run.wrapped_text_leaves >= 1,
        "[{leg}] non-vacuity: no multi-line Text leaf laid out ({} text leaves \
         total) — the witness would not exercise the width→Size measure path.",
        run.text_leaves
    );

    // ── NON-VACUITY 4 (gate, NOT the observable): the forced marks
    //    genuinely reached taffy nodes (Some(true) after the
    //    production-mirroring selective gate)... ──────────────────────
    ensure!(
        !run.taffy_marked_after_gate.is_empty(),
        "[{leg}] non-vacuity gate: NONE of the {} marked ids holds a taffy \
         NodeId — the force-dirty seam no longer reaches the per-window taffy \
         tree; the warm pass 2 would not be a genuine cache-path recompute.",
        run.marked.len()
    );
    let undirtied: Vec<u64> = run
        .taffy_marked_after_gate
        .iter()
        .filter(|(_, dirty)| !dirty)
        .map(|(id, _)| *id)
        .collect();
    ensure!(
        undirtied.is_empty(),
        "[{leg}] non-vacuity gate: marked ids {:?} hold taffy NodeIds but read \
         Some(false) after the selective mark_dirty gate — the forced \
         DirtyBits never propagated to their taffy nodes (the production \
         selective loop dropped them).",
        undirtied
    );

    // ── NON-VACUITY 5 (gate, NOT the observable): ...and pass 2
    //    CONSUMED marks. The claim is scoped to ATTRIBUTABLE keys —
    //    baseline-CLEAN before our marks, TRUE after the gate — and is
    //    EXISTENTIAL: at least one attributable key flips
    //    Some(true) → Some(false) across pass 2, OR its NodeId was
    //    freed+rebuilt by the pass (structural recompute; the probe
    //    reads None and drops it).
    //
    //    Why scoped + existential (not universal): under the Defect-B
    //    bridge the sidecar is synthetic-id-collided and `set_children`
    //    reparent dirt re-dirties already-computed nodes AFTER their
    //    final compute — such keys are steady-dirty at EVERY pass end
    //    (baseline true), so neither their after-gate `true` nor their
    //    after-pass-2 `true` says anything about OUR marks. A key that
    //    was baseline-clean and forced true, however, can only read
    //    clean again because pass 2 did taffy work. If NO attributable
    //    key exists (every probed key was steady-dirty — rare collided
    //    chains under WarmMarkPlan::SubtreeSeed), consumption is
    //    unattributable for this case and the gate degrades to gates
    //    1–4 — the All leg + fixed leg structurally guarantee
    //    attributable keys (the root-claimed band is steady-clean), so
    //    consumption coverage never vanishes from the witness as a
    //    whole. P4.15.15 ratchets this gate to universal per-id
    //    consumption once nodes are keyed by real arena WidgetIds (one
    //    connected tree leaves NO steady-dirty nodes after a pass).
    //
    //    ZERO attributable transitions = pass 2 consumed nothing = the
    //    full-skip vacuity scenario this gate exists to catch (a
    //    nothing-dirty skip gate cannot fake a transition: it would
    //    leave the forced `true` in place). ──────────────────────────
    let baseline: std::collections::HashMap<u64, bool> =
        run.taffy_marked_baseline.iter().copied().collect();
    let after_pass2: std::collections::HashMap<u64, bool> =
        run.taffy_marked_after_pass2.iter().copied().collect();
    let attributable: Vec<u64> = run
        .taffy_marked_after_gate
        .iter()
        .filter(|(id, after_gate_dirty)| *after_gate_dirty && baseline.get(id) == Some(&false))
        .map(|(id, _)| *id)
        .collect();
    if !attributable.is_empty() {
        let consumed_any = attributable.iter().any(|id| match after_pass2.get(id) {
            // Node freed + rebuilt during pass 2 → structural recompute.
            None => true,
            // Some(false): the marked node was computed clean.
            Some(dirty) => !*dirty,
        });
        ensure!(
            consumed_any,
            "[{leg}] non-vacuity gate: NOT ONE of the {} ATTRIBUTABLE \
             taffy-marked ids {:?} (baseline-clean → forced-true) flipped \
             clean across warm pass 2 (after-pass-2 reads: {:?}) — the second \
             layout consumed NO marks (a nothing-dirty skip gate ate them); \
             the equality below would be vacuous.",
            attributable.len(),
            attributable,
            run.taffy_marked_after_pass2
        );
    }

    // ── SANITY (diagnostic separation): warm pass 1 — a first solve in
    //    its own runtime — already bit-equals cold. If THIS trips, the
    //    divergence is cross-runtime nondeterminism, NOT a cache bug;
    //    if only the pass-2 leg below trips, the cache is the culprit. ─
    // Same widget = same mint offset from its run's first id (see NON-VACUITY 1).
    let first = |v: &[(u64, [f32; 4])]| v.first().map_or(0, |(id, _)| *id);
    let (warm1_base, warm2_base, cold_base) = (
        first(&run.warm_pass1),
        first(&run.warm_pass2),
        first(&run.cold),
    );
    for ((wid, wrect), (cid, crect)) in run.warm_pass1.iter().zip(run.cold.iter()) {
        ensure!(
            wid - warm1_base == cid - cold_base && rect_bits_equal(*wrect, *crect),
            "[{leg}] SANITY (cross-runtime determinism, not a cache bug): \
             warm PASS 1 vs cold first-solve diverged at widget {wid}.\n  \
             warm_pass1 = {wrect:?}\n  cold = {crect:?}\nTwo first solves of \
             the identical Spec at the identical viewport must agree \
             bit-for-bit before warm-vs-cold can attribute divergence to \
             cache transparency."
        );
    }

    // ── LOAD-BEARING OBSERVABLE: warm pass 2 (recompute against WARM
    //    caches) bit-equals the cold tree's first solve, for EVERY id. ─
    for ((wid, wrect), (cid, crect)) in run.warm_pass2.iter().zip(run.cold.iter()) {
        ensure!(
            wid - warm2_base == cid - cold_base,
            "[{leg}] zip id mismatch ({wid} vs {cid}) despite equal mint-order \
             widget sets — internal inconsistency."
        );
        ensure!(
            rect_bits_equal(*wrect, *crect),
            "[{leg}] L-INV-WC VIOLATION (honest witness): widget {wid} \
             committed bounds differ BIT-PATTERN between the WARM recompute \
             and a COLD first solve of the identical Spec at the identical \
             viewport.\n  warm_pass2 = {wrect:?}\n  cold = {crect:?}\n\
             Layout caching must be TRANSPARENT: a stale, key-collided, or \
             memo-stale cache entry served wrong geometry on the warm path \
             (the §3.3 stale-PerformLayout-cache class), or the warm \
             recompute path computes differently from the cold build path. \
             Fix the cache/dirty reconciliation (P4.15.15) — do NOT weaken \
             this to an approximate compare, do NOT pad geometry to mask it."
        );
    }

    Ok(())
}

/// Deterministic fixed-tree leg: nested Column/Row with hard-multi-line
/// Text (>= 5 lines at any band font), a soft-wrapping long sentence, and
/// fixed boxes — every structural regime of the generator, pinned so a
/// regression reproduces without a proptest seed.
fn fixed_spec() -> Spec {
    Spec::Col {
        gap: 6.0,
        padding: 4.0,
        children: vec![
            Spec::Leaf(LeafSpec::Text {
                content: "first body line\nsecond body line\nthird body line\n\
                          fourth body line\nfifth body line"
                    .to_string(),
                font_size: 16.0,
            }),
            Spec::Leaf(LeafSpec::Fixed { w: 40.0, h: 24.0 }),
            Spec::Row {
                gap: 3.0,
                padding: 2.0,
                leaves: vec![
                    LeafSpec::Fixed { w: 30.0, h: 18.0 },
                    LeafSpec::Text {
                        content: "the quick brown fox jumps over the lazy sleeping \
                                  dog again and again today"
                            .to_string(),
                        font_size: 14.0,
                    },
                ],
            },
            Spec::Col {
                gap: 2.0,
                padding: 3.0,
                children: vec![
                    Spec::Leaf(LeafSpec::Fixed { w: 22.0, h: 10.0 }),
                    Spec::Leaf(LeafSpec::Text {
                        content: "ok".to_string(),
                        font_size: 13.0,
                    }),
                ],
            },
        ],
    }
}

/// L-INV-WC, deterministic leg — full force-dirty (every reachable id
/// marked): warm pass 2 is a whole-tree recompute against warm caches;
/// it must bit-equal a cold first solve.
#[test]
fn warm_full_force_dirty_equals_cold_fixed_tree() {
    let viewport = Size {
        width: VIEW_W,
        height: VIEW_H,
    };
    let run = on_main(move || lay_out_warm_cold(fixed_spec(), viewport, WarmMarkPlan::All));
    if let Err(msg) = check_warm_cold(&run, "fixed/All") {
        panic!("{msg}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 24,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// L-INV-WC, generative leg A — full force-dirty over random
    /// mixed-leaf trees: the whole-tree warm recompute bit-equals a cold
    /// first solve for every generated shape.
    #[test]
    fn warm_full_force_dirty_equals_cold(spec in spec_strategy()) {
        let viewport = Size { width: VIEW_W, height: VIEW_H };
        let run = on_main(move || lay_out_warm_cold(spec, viewport, WarmMarkPlan::All));
        if let Err(msg) = check_warm_cold(&run, "proptest/All") {
            return Err(TestCaseError::fail(msg));
        }
    }

    /// L-INV-WC, generative leg B — PARTIAL force-dirty (one seed-picked
    /// id + its ancestor chain, the upward closure production
    /// signal-writes flip): warm pass 2 MIXES genuine recompute with
    /// cache-served clean subtrees — the regime where a stale or
    /// key-collided per-node cache slot actually serves wrong geometry —
    /// and must still bit-equal a cold first solve.
    #[test]
    fn warm_subtree_force_dirty_equals_cold(spec in spec_strategy(), seed in any::<u64>()) {
        let viewport = Size { width: VIEW_W, height: VIEW_H };
        let run = on_main(move || {
            lay_out_warm_cold(spec, viewport, WarmMarkPlan::SubtreeSeed(seed))
        });
        if let Err(msg) = check_warm_cold(&run, "proptest/Subtree") {
            return Err(TestCaseError::fail(msg));
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════
// MERGED LEG (council-1 consolidation) — DEEP descendant dirtied through
// the REAL production signal-write path under a clean Px/Px ancestor, root
// CLEAN: the warm pass must converge to a cold oracle built at the new
// value. Adopted from the deleted `inv_p415_warm_cache_vs_cold_tree_equality.rs`
// (its unique regime). This pins ruling 4's failure mode — a skip gate
// keyed on "root dirty" instead of "ANY widget layout_dirty" — on the
// genuine `Signal::set` + `flush_signals` path, NOT the test-only mark
// seam the legs above use. Self-contained fixtures (not `Spec`-expressible:
// the Px/Px frame must stop the dirty cascade); reuses `on_main`.
// ═══════════════════════════════════════════════════════════════════════

mod deep_dirty_merged {
    use std::num::NonZeroU64;

    use openapp_geo::{Size, WidgetId};
    use openapp_platform::WindowId;
    use openapp_signals::{Signal, SignalScope};
    use openapp_style::Dimension;
    use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Runtime, Widget, WidgetArena};
    use openapp_widgets::{column, text, Column};

    use super::inv_p413_common::on_main;
    use super::rect_bits_equal;
    use openapp_widget::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

    /// Fixed-size leaf (intrinsic = declared size).
    struct FixedLeaf {
        w: f32,
        h: f32,
    }
    impl Renderable for FixedLeaf {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for FixedLeaf {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size {
                width: self.w,
                height: self.h,
            }))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "FixedLeaf"
        }
        fn children(&self, _out: &mut Vec<WidgetId>) {}
    }

    /// Leaf whose intrinsic size tracks a `Signal<f32>` read in `layout()`
    /// — the read registers the `LayoutAffecting` edge, so `Signal::set` +
    /// `Runtime::flush_signals` marks exactly this leaf `layout_dirty`.
    ///
    /// P4.15.14-a2 (Class-1 sweep) — carries a first-class intrinsic
    /// source read from the signal at RECONCILE time (`taffy_style_contribution` →
    /// `IntrinsicLeaf`, re-read every pass, so the stamped `Length`
    /// tracks the CURRENT signal value in both worlds; the exact
    /// `Length + flex_shrink 0` pin keeps the leaf at its intrinsic — a
    /// measured `Auto` leaf would cross-stretch under the hook-less
    /// `FixedFrame`'s default align). `Renderable::layout` unchanged
    /// (a0 discipline: the A-side edge registration + measure body stay).
    struct WarmColdSignalLeaf {
        side: Signal<f32>,
    }
    impl Renderable for WarmColdSignalLeaf {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for WarmColdSignalLeaf {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "WarmColdSignalLeaf"
        }
        fn children(&self, _out: &mut Vec<WidgetId>) {}
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            let s = self.side.get();
            Some(openapp_widget::IntrinsicSize::rigid(Size {
                width: s,
                height: s,
            }))
        }
    }

    const FRAME_W: f32 = 240.0;
    const FRAME_H: f32 = 240.0;

    /// Fixed-size (Px/Px-styled) frame container. Because BOTH `width` and
    /// `height` are `Dimension::Px`, the dirty cascade from its descendant
    /// STOPS here (`ancestor_intrinsic_dep_check` returns `false`), so the
    /// frame and the root stay layout-CLEAN while the descendant is dirty.
    /// NO custom placement hook on purpose (P4.15.14-a2: neither the
    /// retired `__lay_out_children` Vec nor its ADR §(e)
    /// `structural_placement` successor) — the default routes
    /// children onto the runtime's fallback stacking path where each
    /// child's own `layout()` runs under its OWN tracking guard (precise
    /// per-leaf `LayoutAffecting` attribution). If a future card retires
    /// the fallback path, re-derive this fixture — the behavioral contract
    /// (warm == cold) is what must survive.
    struct FixedFrame {
        sizing: LayoutStyle,
        inline: Vec<Box<dyn Widget>>,
        ids: Vec<WidgetId>,
    }
    impl FixedFrame {
        fn new(children: Vec<Box<dyn Widget>>) -> Self {
            Self {
                sizing: LayoutStyle::default()
                    .with_width(Dimension::Px(FRAME_W))
                    .with_height(Dimension::Px(FRAME_H)),
                inline: children,
                ids: Vec::new(),
            }
        }
    }
    impl Renderable for FixedFrame {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for FixedFrame {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "FixedFrame"
        }
        fn layout_style(&self) -> LayoutStyle {
            self.sizing
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(self.ids.iter().copied());
        }
        fn register_children(&mut self, arena: &mut WidgetArena) {
            let drained = std::mem::take(&mut self.inline);
            self.ids.reserve(drained.len());
            for child in drained {
                let (id, _h) = arena.insert_dyn(child);
                self.ids.push(id);
            }
        }
    }

    const VIEWPORT: Size = Size {
        width: 480.0,
        height: 800.0,
    };
    const MULTILINE: &str =
        "first body line\nsecond body line\nthird body line\nfourth body line\nfifth body line";

    /// Signal tree: production Column root over [multiline Text, FixedFrame
    /// [WarmColdSignalLeaf, FixedLeaf], trailing FixedLeaf]. The Px/Px
    /// frame pins the "descendant dirty, root clean" regime; the trailing
    /// root-level leaf sits BELOW the frame so its position is downstream
    /// of the frame's committed size — a warm pass that mis-commits the
    /// frame after the deep-dirty relayout displaces this clean sibling and
    /// breaks the equality.
    fn build_signal_tree(side: Signal<f32>) -> Box<dyn Widget> {
        let frame = FixedFrame::new(vec![
            Box::new(WarmColdSignalLeaf { side }),
            Box::new(FixedLeaf { w: 70.0, h: 70.0 }),
        ]);
        let root: Column = column()
            .gap(6.0)
            .child(text(MULTILINE.to_string()).font_size(14.0))
            .child_boxed(Box::new(frame))
            .child(FixedLeaf { w: 50.0, h: 20.0 });
        Box::new(root)
    }

    type Geometry = Vec<(String, Option<[f32; 4]>)>;

    fn geometry(runtime: &Runtime, root: WidgetId) -> Geometry {
        let bounds = runtime.bounds_for_test_support();
        let arena = runtime.arena();
        let mut out: Geometry = Vec::new();
        let mut stack: Vec<WidgetId> = vec![root];
        while let Some(id) = stack.pop() {
            let Some(w) = arena.get(id) else { continue };
            let rect = bounds
                .get(id)
                .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height]);
            out.push((w.type_name().to_string(), rect));
            let mut kids: Vec<WidgetId> = Vec::new();
            w.children(&mut kids);
            for k in kids.into_iter().rev() {
                stack.push(k);
            }
        }
        out
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.5
    }

    fn assert_warm_equals_cold(warm: &Geometry, cold: &Geometry, leg: &str) {
        assert_eq!(
            warm.len(),
            cold.len(),
            "WARM/COLD EQUALITY VIOLATION [{leg}]: warm walked {} widgets, cold {} — \
             identical specs must enumerate identical structures.",
            warm.len(),
            cold.len()
        );
        for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
            assert_eq!(
                wn, cn,
                "WARM/COLD EQUALITY VIOLATION [{leg}]: DFS position {i} is `{wn}` warm but \
                 `{cn}` cold — structural correspondence broken."
            );
            let wr = wr.unwrap_or_else(|| {
                panic!(
                    "WARM/COLD EQUALITY VIOLATION [{leg}]: `{wn}` (pos {i}) has NO rect after \
                     the WARM pass — a skip gate suppressed the bounds-commit walk."
                )
            });
            let cr = cr.unwrap_or_else(|| {
                panic!("HARNESS PREMISE BROKEN [{leg}]: cold `{cn}` (pos {i}) has no rect.")
            });
            assert!(
                wr.iter().all(|v| v.is_finite()) && cr.iter().all(|v| v.is_finite()),
                "WARM/COLD EQUALITY VIOLATION [{leg}]: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
            );
            assert!(
                rect_bits_equal(wr, cr),
                "WARM/COLD EQUALITY VIOLATION [{leg}]: `{wn}` (pos {i}) differs BIT-PATTERN \
                 between the warm pass and the cold fresh-runtime oracle.\n  warm = {wr:?}\n  \
                 cold = {cr:?}\nA divergence means the skip gate served STALE rects (ruling 4: \
                 a gate keyed on 'root dirty' froze the deep leaf). Do NOT weaken to an \
                 approximate compare; do NOT replace the cold oracle with a same-runtime re-pass."
            );
        }
        assert!(
            warm.len() >= 6,
            "NON-VACUITY [{leg}]: only {} widgets compared (need >= 6).",
            warm.len()
        );
    }

    /// L-INV-WC, MERGED leg — deep descendant dirty under a clean Px/Px
    /// ancestor (root clean) via the REAL production signal path: the warm
    /// pass must converge to the cold oracle built at the NEW value.
    #[test]
    fn warm_pass_after_deep_descendant_dirty_under_clean_root_equals_cold_tree_at_new_value() {
        const V0: f32 = 40.0;
        const V1: f32 = 120.0;

        on_main(|| {
            let warm = {
                let scope = SignalScope::new();
                scope.run(|| {
                    let side = Signal::new(V0);
                    let mut runtime =
                        Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4514_0003).unwrap()));
                    let built = runtime.scope_run(|| build_signal_tree(side.clone()));
                    let (root_id, _h) = runtime.insert_dyn_scoped(built);
                    runtime.set_root(root_id);

                    let mut top: Vec<WidgetId> = Vec::new();
                    runtime.arena().get(root_id).unwrap().children(&mut top);
                    assert_eq!(top.len(), 3, "root must have [Text, FixedFrame, FixedLeaf]");
                    let frame_id = top[1];
                    let mut inner: Vec<WidgetId> = Vec::new();
                    runtime.arena().get(frame_id).unwrap().children(&mut inner);
                    assert_eq!(inner.len(), 2, "frame must have [signal leaf, fixed leaf]");
                    let leaf_id = inner[0];
                    assert_eq!(
                        runtime.arena().get(leaf_id).unwrap().type_name(),
                        "WarmColdSignalLeaf",
                        "frame child 0 must be the signal leaf"
                    );

                    runtime.layout(VIEWPORT); // pass 1 at V0
                    let leaf_r1 = runtime
                        .bounds_for_test_support()
                        .get(leaf_id)
                        .expect("signal leaf has pass-1 bounds");
                    assert!(
                        approx(leaf_r1.size.width, V0) && approx(leaf_r1.size.height, V0),
                        "HARNESS PREMISE BROKEN [deep-dirty]: signal leaf must lay out at its \
                         INITIAL {V0}×{V0}; got {leaf_r1:?}."
                    );

                    let mut spy = openapp_paint::test_support::MockPainter::default();
                    runtime.paint(&mut spy);

                    side.set(V1);
                    let _ = runtime.flush_signals();

                    let leaf_bits = runtime.arena().dirty_bits_for(leaf_id).unwrap();
                    assert!(
                        leaf_bits.layout_dirty(),
                        "HARNESS PREMISE BROKEN [deep-dirty]: the signal write did not mark the \
                         leaf layout_dirty — the LayoutAffecting edge is not registered."
                    );
                    let frame_bits = runtime.arena().dirty_bits_for(frame_id).unwrap();
                    assert!(
                        !frame_bits.layout_dirty(),
                        "HARNESS PREMISE BROKEN [deep-dirty]: the Px/Px FixedFrame went \
                         layout_dirty — the cascade no longer stops at fixed-size ancestors. \
                         Re-derive the fixture."
                    );
                    let root_bits = runtime.arena().dirty_bits_for(root_id).unwrap();
                    assert!(
                        !root_bits.layout_dirty(),
                        "HARNESS PREMISE BROKEN [deep-dirty]: the ROOT went layout_dirty — the \
                         leg no longer distinguishes a root-keyed gate from an any-widget-keyed \
                         gate. Re-derive the fixture."
                    );

                    runtime.layout(VIEWPORT); // WARM pass: deep leaf dirty, root clean

                    let leaf_r2 = runtime
                        .bounds_for_test_support()
                        .get(leaf_id)
                        .expect("signal leaf has warm-pass bounds");
                    assert!(
                        approx(leaf_r2.size.width, V1) && approx(leaf_r2.size.height, V1),
                        "STALE RECTS SERVED [deep-dirty]: after the deep descendant went \
                         layout_dirty (root CLEAN), the warm pass left the leaf at {leaf_r2:?} \
                         instead of ≈{V1}×{V1}. A skip gate keyed on 'root dirty' (instead of \
                         'ANY widget layout_dirty') skips real work exactly like this — the \
                         failure mode ruling 4 exists to forbid."
                    );

                    geometry(&runtime, root_id)
                })
            };

            let cold = {
                let scope = SignalScope::new();
                scope.run(|| {
                    let side = Signal::new(V1);
                    let mut runtime =
                        Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4514_0004).unwrap()));
                    let built = runtime.scope_run(|| build_signal_tree(side.clone()));
                    let (root_id, _h) = runtime.insert_dyn_scoped(built);
                    runtime.set_root(root_id);
                    runtime.layout(VIEWPORT);
                    geometry(&runtime, root_id)
                })
            };

            assert!(
                (V1 - V0).abs() > 1.0,
                "test design: V1 must differ from V0 so stale-vs-fresh is observable"
            );
            let cold_leaf = cold
                .iter()
                .find(|(n, _)| n == "WarmColdSignalLeaf")
                .and_then(|(_, r)| *r)
                .expect("cold oracle contains the signal leaf with a rect");
            assert!(
                approx(cold_leaf[2], V1) && approx(cold_leaf[3], V1),
                "HARNESS PREMISE BROKEN [deep-dirty]: cold oracle's signal leaf is {cold_leaf:?}, \
                 not ≈{V1}×{V1}."
            );

            assert_warm_equals_cold(&warm, &cold, "deep-dirty");
        });
    }
}
