//! P3.8 boundary test — Taffy layout cache hits when subtree
//! unchanged (post-P3.8 selective `mark_dirty` is load-bearing).
//!
//! **Producer:** [`openapp_widget::Runtime::layout`]'s selective
//! `taffy.mark_dirty(node_id)` loop — only marks widgets whose
//! `DirtyBits.layout_dirty == true`. Combined with the persistent
//! NodeId sidecar from S1, clean widgets' Taffy nodes survive the
//! frame-start mark_dirty pass with `dirty == false`, so Taffy's
//! `compute_layout` hits cache for those subtrees.
//!
//! **Consumer:** the per-widget `widget::layout` trace span emitted
//! by `layout_subtree` (and by the parent's pre-measure pass via
//! `compute_child_layouts_from_arena`). Cache-hit widgets — those
//! whose Taffy node was NOT mark_dirty'd this frame — would still
//! emit `widget::layout` spans on the production path (the span
//! wraps `widget.layout(...)` unconditionally; Taffy cache hits
//! only short-circuit Taffy's INTERNAL recomputation, not the
//! per-widget span emission).
//!
//! So the canonical cache-hit observable is harder to assert. We
//! pin a weaker but still load-bearing claim:
//!
//! 1. After 100 frames of `runtime.layout(viewport)` with NO signal
//!    writes, the sidecar size + Taffy total_node_count are STABLE
//!    (no monotonic growth — the Decision #3 perf primitive).
//! 2. Sidecar NodeIds remain stable across frames (each entry's
//!    NodeId value unchanged across iterations).
//!
//! Together these pin the "Taffy doesn't re-allocate nodes when
//! the subtree is clean" contract — which IS the cache-hit
//! behavior at the Taffy slab layer.
//!
//! # Mutation-resistance pin
//!
//! Revert P3.8 S2 (the selective `mark_dirty` loop in
//! `Runtime::layout`) — replace it with the SA32-era
//! `self.taffy.clear()`. The test FAILS at assertion #1 because
//! `taffy.total_node_count()` would drop to 0 each frame after the
//! `clear()` (the sidecar would still hold stale NodeIds pointing
//! at freed slots; further layout passes would `set_style` against
//! those stale ids and either panic or silently fail).
//!
//! Per P3.8 spec Sub-deliverable S7 (PLAN §8.4 test #15).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget, WidgetId};
use openapp_widgets::Column;

use openapp_widgets_testkit::on_main;

struct LeafW;
impl Renderable for LeafW {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for LeafW {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 25.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn taffy_layout_cache_hit_skips_widget_layout_spans_on_clean_subtree() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            // Build a wider tree (8 children) to make node-stability
            // assertions more robust against alloc/dealloc patterns.
            let mut column = Column::new();
            for _ in 0..8 {
                column = runtime.scope_run(|| column.child(LeafW));
            }
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(column));
            runtime.set_root(root_id);

            let viewport = Size {
                width: 400.0,
                height: 400.0,
            };

            // **P4.15.14-b re-anchor.** Frame 1 — first layout populates the
            // CONNECTED per-window tree. The structural observables move from
            // the old-driver `widget_to_node` / `self.taffy` (emptied by the
            // P4.15.14-a deletion) to the authoritative connected tree:
            // `bounds_snapshot_for_test` (the committed real-id universe),
            // `shadow_mapping_snapshot_for_test` (WidgetId→NodeId on the
            // shadow tree), and `shadow_total_node_count_for_test`. The
            // behavioral pin is UNCHANGED — node stability across clean
            // frames (no per-frame realloc) IS the cache-hit behavior at the
            // taffy-slab layer.
            runtime.layout(viewport);
            let snap_initial = runtime.shadow_mapping_snapshot_for_test();
            let initial_node_count = runtime.shadow_total_node_count_for_test();
            let initial_population = runtime.bounds_snapshot_for_test().len();

            assert_eq!(
                initial_population, 9,
                "P3.8 BT-4 setup: the connected solve commits 9 entries \
                 (1 parent + 8 children)"
            );

            // Drive 100 more layout frames with NO signal writes
            // (so DirtyBits stay clean across iterations). The
            // selective `mark_dirty` loop is a no-op every frame;
            // Taffy's cache should hit on every node; no fresh
            // NodeId allocations should happen.
            for _ in 0..100 {
                runtime.layout(viewport);
            }
            let snap_final = runtime.shadow_mapping_snapshot_for_test();
            let final_node_count = runtime.shadow_total_node_count_for_test();
            let final_population = runtime.bounds_snapshot_for_test().len();

            // ── Load-bearing assertions ───────────────────────
            // #1: committed population unchanged — no widget entries
            // added during the 100-frame loop.
            assert_eq!(
                final_population, initial_population,
                "P3.8 BT-4 #1: the connected solve's committed population must \
                 stay at {} entries across 100 clean-layout frames (no \
                 per-frame node minting on an unchanged subtree).",
                initial_population
            );

            // #2: connected-tree total_node_count unchanged — no new nodes
            // allocated during the 100-frame loop. This is the load-bearing
            // cache-hit observable: a tree that re-allocated nodes every
            // frame (no reuse) would grow its node count.
            assert_eq!(
                final_node_count, initial_node_count,
                "P3.8 BT-4 #2 (THE cache-hit pin): the connected shadow tree's \
                 total_node_count must remain {} across 100 clean-layout \
                 frames. Mutation-resistance: minting fresh nodes per pass \
                 instead of reusing the persistent real-id-keyed nodes → \
                 total_node_count would explode (9 nodes × 100 frames), \
                 proving the reuse wasn't load-bearing.",
                initial_node_count
            );

            // #3: every WidgetId → NodeId pair is stable across the
            // 100-frame loop. This is the strongest form of cache-
            // hit detection at the test boundary — the connected tree's
            // persistent real-id-keyed nodes must not be re-minted.
            let mut s_initial = snap_initial.clone();
            let mut s_final = snap_final.clone();
            s_initial.sort_by_key(|(wid, _)| *wid);
            s_final.sort_by_key(|(wid, _)| *wid);
            assert_eq!(
                s_initial, s_final,
                "P3.8 BT-4 #3: WidgetId → NodeId mapping on the connected tree \
                 must be bit-identical across 100 frames (NodeIds are stable)."
            );
        });
    });
}

/// P3.8 BT-2 — selective `mark_dirty` GATE mechanism-witness.
///
/// The stability test above only catches the SA32 `taffy.clear()`
/// regression (node_count → 0). It never builds a mixed dirty/clean
/// tree, so it cannot detect a regression of the *selective gate*
/// itself — `Runtime::layout`'s `if bits.layout_dirty()` predicate
/// that marks ONLY layout-dirty widgets' Taffy nodes and SKIPS clean
/// siblings (ARCHITECTURE.md §12.1 L4652 "walk dirty subtrees only" +
/// §12.3 L4782-4795 selective taffy `mark_dirty` keyed by
/// `layout_dirty`).
///
/// This witness pins the gate directly: with a fully-clean tree,
/// flip ONE leaf's `layout_dirty` bit, run the selective mark step,
/// and assert that ONLY that leaf's Taffy node became dirty while
/// every sibling stayed clean.
///
/// Mutation-resistance (the gate is the mutation target):
/// - Make the mark unconditional (drop the `layout_dirty()` guard) →
///   a clean sibling's node reports `Some(true)` → RED.
/// - Invert the guard (skip dirty, mark clean) → the marked leaf
///   reports `Some(false)` (and siblings `Some(true)`) → RED.
#[test]
fn taffy_selective_mark_dirty_marks_only_dirty_widget_node_not_clean_siblings() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let mut column = Column::new();
            for _ in 0..8 {
                column = runtime.scope_run(|| column.child(LeafW));
            }
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(column));
            runtime.set_root(root_id);

            let viewport = Size {
                width: 400.0,
                height: 400.0,
            };

            // Drive a full layout + paint cycle so every widget's
            // DirtyBits get cleared at end-of-frame (paint runs the
            // end-of-frame clear) AND every Taffy node's cache is
            // populated clean by `compute_layout`.
            runtime.layout(viewport);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // **P4.15.14-b re-anchor.** Enumerate the leaf ids from the
            // CONNECTED solve's committed real-id universe
            // (`bounds_snapshot_for_test`), except the root Column — the
            // old-driver `widget_to_node` sidecar is emptied by the
            // P4.15.14-a deletion. Same population; authoritative source.
            let leaf_ids: Vec<_> = runtime
                .bounds_snapshot_for_test()
                .into_iter()
                .map(|(wid, _rect)| wid)
                .filter(|wid| *wid != root_id)
                .collect();
            assert_eq!(leaf_ids.len(), 8, "setup: expected 8 leaf widgets");

            // ── Clean baseline: every leaf's Taffy node is clean and
            //    its DirtyBits.layout_dirty is false. ──────────────
            for leaf in &leaf_ids {
                assert_eq!(
                    runtime.taffy_node_dirty_for_test(*leaf),
                    Some(false),
                    "baseline: leaf {leaf:?} Taffy node must be clean after \
                     a full layout+paint frame"
                );
                let bits = runtime
                    .arena()
                    .dirty_bits_for(*leaf)
                    .expect("leaf has a sidecar entry");
                assert!(
                    !bits.layout_dirty(),
                    "baseline: leaf {leaf:?} DirtyBits.layout_dirty must be \
                     false after end-of-frame clear"
                );
            }

            // ── Flip ONE leaf's layout-dirty bit (the production
            //    signal-write propagation would do this; the test
            //    hook flips it directly without a real signal). ────
            let target = leaf_ids[0];
            assert!(
                runtime.arena().mark_layout_dirty_for_test(target),
                "target leaf {target:?} must have a sidecar entry to mark"
            );

            // ── Run ONLY the selective mark_dirty gate step (mirrors
            //    the production `Runtime::layout` loop body), WITHOUT
            //    the downstream compute_layout that would re-clear the
            //    node dirty flags. ─────────────────────────────────
            runtime.run_selective_mark_dirty_for_test();

            // ── The gate must have marked ONLY the dirty leaf's node;
            //    every clean sibling's node stays clean. ───────────
            assert_eq!(
                runtime.taffy_node_dirty_for_test(target),
                Some(true),
                "selective gate: the layout-dirty leaf {target:?} MUST have \
                 its Taffy node marked dirty (so it re-lays-out). If RED, the \
                 gate was inverted (skips dirty widgets)."
            );
            for sibling in leaf_ids.iter().filter(|w| **w != target) {
                assert_eq!(
                    runtime.taffy_node_dirty_for_test(*sibling),
                    Some(false),
                    "selective gate: clean sibling {sibling:?} MUST stay \
                     Taffy-clean (cache hit). If RED, the gate became \
                     unconditional (marks every node regardless of \
                     layout_dirty) — ARCHITECTURE.md §12.1/§12.3 \
                     'walk dirty subtrees only' violated."
                );
            }
        });
    });
}

/// A fixed-size leaf. A `&'static str` type_name is supplied so the per-node
/// `layout::commit` span's `type_name` attribute (ADR §(g)) is observable.
/// (Heat 3 / U5-1 c: its `layout()` call counter is retired with
/// `Renderable::layout`; the relayout signal was already the span taxonomy.)
struct CountingLeaf;
impl Renderable for CountingLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CountingLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CountingLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 30.0,
        }))
    }
}

/// C61 SHIP-GATE (PLAN §8.4 #15) — one-solve subtree-skip + `cache_hit`
/// successor (ADR §(g), migrated by **P4.15.17**).
///
/// This is the STRENGTHENED form of the weaker node-count-stability
/// pin above. The module-level docstring on
/// `taffy_layout_cache_hit_skips_widget_layout_spans_on_clean_subtree`
/// admits it *cannot* assert the canonical cache-hit observable
/// ("the span wraps `widget.layout(...)` unconditionally"). C61
/// closes exactly that gap.
///
/// **P4.15.17 re-anchor (ADR §(g) one-solve-per-root taxonomy).** Under
/// one-solve-per-root the per-widget `widget::layout` span + per-widget
/// `cache_hit` attribute are RETIRED (they INVERT — there is no per-widget
/// solve to hit-or-miss). The driver swap (P4.15.13) emits instead a per-root
/// `layout::solve` span carrying `n_dirty_subtrees` (u64) + `solve_skipped`
/// (bool) — the `layout::pass`/`cache_hit`-clean successor — plus a per-node
/// `layout::commit` span carrying `widget` (id) + `type_name` +
/// `commit_cache_hit` (bool), the per-widget `widget::layout`/`cache_hit`
/// successor (one per node in the single bounds-commit walk).
///
/// On the nothing-dirty skip path (P4.15.15 skip gate) the commit walk is
/// BYPASSED, so the clean frame emits ONLY `layout::solve{solve_skipped=true}`
/// (no `layout::commit` spans). The connected solve also never calls the leaf's
/// `Renderable::layout()` body (first-class `taffy_style_contribution`/`measure_context`
/// hooks replace it), so the call counter is 0 — the SKIP signal moves from the
/// per-widget call counter to the per-root `solve_skipped` flag.
///
/// The witness pins all load-bearing claims directly, NOT by proxy:
///
///   1. **Skip:** after a full layout+paint frame clears the root's
///      DirtyBits, a SECOND `Runtime::layout` emits `layout::solve` with
///      `solve_skipped == true` and emits NO `layout::commit` span (the
///      commit walk is bypassed on a skip).
///   2. **`commit_cache_hit` is a real signal:** the dirty first frame's
///      per-node `layout::commit` span for the root carries
///      `commit_cache_hit == false` (first-ever commit, no prior rect) AND
///      attributes to the root's `widget` id.
///   3. **`solve_skipped` is a real signal:** the dirty frame's
///      `layout::solve` carries `solve_skipped == false`; the clean frame's
///      carries `solve_skipped == true` (so neither is a constant).
///   4. **`layout::solve` span** is emitted per frame carrying an
///      `n_dirty_subtrees` (u64) attribute (ADR §(g), successor to the
///      `layout::pass` span's field).
///
/// Mutation-resistance (this gate IS the C61 mutation target):
/// - Drop the dirty-skip (re-solve on a clean frame) → claim #1/#3 RED
///   (`solve_skipped` would be false on the clean frame).
/// - Hard-code `commit_cache_hit => true` → claim #2 RED.
/// - Hard-code `solve_skipped => true` → claim #3 RED (dirty-frame leg).
/// - Remove the `layout::solve` emission → claim #4 RED.
///
/// Per PLAN §8.4 #15 + PHASE3_GAP_RESOLUTION.md C61.
#[test]
fn widget_layout_skipped_and_cache_hit_emitted_on_clean_subtree() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut _trace = TestSubscriber::install();

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let leaf = CountingLeaf;
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(leaf));
            runtime.set_root(root_id);

            let viewport = Size {
                width: 400.0,
                height: 400.0,
            };

            // ── Frame 1 — the root is DIRTY (DirtyBits::new_dirty at
            //    insert). The per-root `layout::solve` runs (NOT skipped) and
            //    the single bounds-commit walk emits one per-node
            //    `layout::commit` span carrying `commit_cache_hit == false`
            //    (no prior rect). We layout THEN paint so the end-of-frame
            //    clear settles the dirty bits to clean.
            //
            //    **P4.15.17.** The relayout signal is `solve_skipped`
            //    (per-root) and `commit_cache_hit` (per-node); there is no
            //    per-widget `layout()` call (deleted at heat 3 / U5-1 c).
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.layout(viewport);
                runtime.paint(&mut spy);
            }

            // ── Claim #2 — the DIRTY frame's per-node `layout::commit` span
            //    for the root carries `commit_cache_hit == false` (the first
            //    commit has no prior rect) AND attributes to the root's
            //    `widget` id (so the attribute is a real per-node signal).
            let dirty_commits = _trace.subscriber().find(
                "layout::commit",
                &[("commit_cache_hit", OwnedFieldValue::Bool(false))],
            );
            assert!(
                dirty_commits.iter().any(|r| {
                    r.fields.iter().any(|(k, v)| {
                        k == "widget" && *v == OwnedFieldValue::U64(root_id.raw().get())
                    })
                }),
                "C61 claim #2 (ADR §(g)): the DIRTY frame's per-node \
                 `layout::commit` span for the root (widget == {}) must carry \
                 `commit_cache_hit == false` — the attribute must be a real \
                 signal, not a constant. If RED, the commit span is missing \
                 the attribute, hard-coded true, or not emitted per node.",
                root_id.raw().get()
            );

            // ── Claim #3 (dirty leg) — the DIRTY frame's per-root
            //    `layout::solve` carries `solve_skipped == false`.
            let dirty_solve = _trace.subscriber().find(
                "layout::solve",
                &[("solve_skipped", OwnedFieldValue::Bool(false))],
            );
            assert!(
                !dirty_solve.is_empty(),
                "C61 claim #3 (ADR §(g), dirty leg): the DIRTY frame's \
                 `layout::solve` span must carry `solve_skipped == false`. \
                 If RED, the skip gate fired on a dirty frame (or the flag is \
                 hard-coded true)."
            );

            // ── Claim #4 — the dirty frame's `layout::solve` span (ADR §(g)
            //    successor to `layout::pass`) carries an `n_dirty_subtrees`
            //    (u64) attribute.
            let pass_spans = _trace.subscriber().records();
            let layout_solve = pass_spans.iter().find(|r| r.name == "layout::solve");
            let layout_solve = layout_solve.expect(
                "C61 claim #4 (ADR §(g)): Runtime::layout must emit a \
                 `layout::solve` span once per root per frame.",
            );
            assert!(
                layout_solve
                    .fields
                    .iter()
                    .any(|(k, v)| k == "n_dirty_subtrees"
                        && matches!(v, OwnedFieldValue::U64(n) if *n > 0)),
                "C61 claim #4: the `layout::solve` span must carry an \
                 `n_dirty_subtrees` (u64) attribute (ADR §(g)). \
                 Fields seen: {:?}",
                layout_solve.fields
            );

            // ── Frame 2 — the root is now CLEAN (end-of-frame clear ran
            //    in paint). No signal write happened, so layout_dirty
            //    stays false. The P4.15.15 nothing-dirty skip gate MUST fire:
            //    the per-root `layout::solve` carries `solve_skipped == true`
            //    and the bounds-commit walk is BYPASSED (no `layout::commit`
            //    span). This is the ADR §(g) per-root successor to the old
            //    per-widget clean `cache_hit == true`.

            // Confirm the clean baseline so the skip claim is honest.
            let bits = runtime
                .arena()
                .dirty_bits_for(root_id)
                .expect("root has a sidecar entry");
            assert!(
                !bits.layout_dirty(),
                "C61 precondition: after a full layout+paint frame the \
                 root's layout_dirty bit must be clear (end-of-frame \
                 clear). If this fails the skip cannot be exercised."
            );

            // Drain setup records so the next-frame query only sees the
            // clean frame's spans.
            let _ = _trace.subscriber_mut().drain();

            runtime.layout(viewport);

            // ── Claim #1 (the SKIP, ADR §(g) per-root successor) — the clean
            //    frame's `layout::solve` carries `solve_skipped == true`.
            let clean_solve = _trace.subscriber().find(
                "layout::solve",
                &[("solve_skipped", OwnedFieldValue::Bool(true))],
            );
            assert!(
                !clean_solve.is_empty(),
                "C61 claim #1 (PLAN §8.4 #15 / ARCH §6.5; ADR §(g)): on a \
                 CLEAN subtree the runtime MUST SKIP the solve — the clean \
                 frame's `layout::solve` span must carry `solve_skipped == \
                 true`. Mutation: drop the dirty-skip gate → a real solve runs \
                 → `solve_skipped == false` → RED."
            );

            assert!(
                clean_solve.iter().all(|record| record
                    .fields
                    .iter()
                    .any(|(key, value)| key == "n_dirty_subtrees"
                        && *value == OwnedFieldValue::U64(0))),
                "the clean skip reports zero dirty nodes; dirty and clean counts are not constants"
            );

            // ── Claim #1b — the skip BYPASSES the commit walk: the clean
            //    frame emits NO `layout::commit` span (the per-widget body is
            //    not re-committed). This is the strongest skip observable.
            let clean_commits = _trace.subscriber().count_spans_named("layout::commit");
            assert_eq!(
                clean_commits, 0,
                "C61 claim #1b (ADR §(g)): the CLEAN skip frame must emit ZERO \
                 `layout::commit` spans (the bounds-commit walk is bypassed on \
                 a skip). Got {clean_commits}. Mutation: a skip that still runs \
                 the commit walk → commit spans appear → RED."
            );
        });
    });
}
