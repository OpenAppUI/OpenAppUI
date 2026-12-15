//! INTENTIONAL RED — Phase 7.1 **T2 (card p7-1-10, T2-a: dirty-scoped
//! reconcile walk)**.
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ EXPECTED TO FAIL until phase7.1 p7-1-10 (T2-a — dirty-scoped        ║
//! ║ reconcile walk). This witness is a committed, executable acceptance ║
//! ║ gate for the Phase 7.1 mandate "reconcile visits ≤ spine". It is    ║
//! ║ RED on `main` by design and STAYS RED until the production wiring   ║
//! ║ lands.                                                              ║
//! ║                                                                    ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the         ║
//! ║ assertions (do NOT relax `== 0` on the clean leaves to `<= N`,      ║
//! ║ do NOT drop the non-vacuity spine check). Green it ONLY by landing  ║
//! ║ the dirty-scoped reconcile walk — never by editing this test.       ║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                            ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # The gap (re-derived on `b9313ab4d`, lines drift)
//!
//! `crate::shadow::ShadowTree::reconcile` (`crates/openapp-widget/src/shadow.rs:287`)
//! is **O(tree) every pass**, regardless of how small the dirty set is:
//!   1. a full pre-order topology snapshot into `topo`/`live` from the root
//!      via `children_of` (`shadow.rs:324-355`) — the ONLY `continue` is the
//!      stale-arena-slot tolerance at `:343`, never a dirty short-circuit;
//!   2. THREE pre-scan sets cleared + re-derived WHOLESALE each pass
//!      (`scroll_content_roots` / `natural_measure_bodies` /
//!      `structural_placement_containers`, `shadow.rs:304-317`) via SIX
//!      separate `for … in &topo` iterations that call
//!      `taffy_style_contribution` / `measure_context` per node
//!      (`shadow.rs:413,435,470,507`);
//!   3. the main per-node loop reads `taffy_style_contribution`
//!      (`shadow.rs:577,588,610,648,830`) and `measure_context` under a
//!      `layout::measure_context` span (`shadow.rs:935-946`) for EVERY node.
//!
//! So a CLEAN leaf far outside the dirty spine has its
//! `taffy_style_contribution` and `measure_context` read multiple times
//! during a reconcile pass that touched only one unrelated leaf.
//!
//! # Why RED today (the genuine downstream observable, band-aid-immune)
//!
//! This witness builds a `Column` container of `N` sibling **spy leaves**
//! (each a childless `Widget` whose `measure_context` AND
//! `taffy_style_contribution` bump a per-widget `Rc<Cell<u32>>` counter —
//! REAL state, not a trace span or return-value proxy), does one warm
//! `Runtime::layout(viewport)` + `paint` to register the `LayoutAffecting`
//! edges and clear every `DirtyBits`, then dirties **ONE** leaf through the
//! real `Signal::set` + `Runtime::flush_signals` path (LayoutAffecting →
//! marks that leaf `layout_dirty`, ancestor-cascades the container). It
//! **resets every spy counter to 0** so the measurement window is exactly
//! the next reconcile, then calls `Runtime::shadow_reconcile_for_test(viewport)`
//! — the SAME `ShadowTree::reconcile` `Runtime::layout` drives at
//! `runtime.rs:8475` (the seam is `runtime.rs:10628`).
//!
//! - **Load-bearing (fails today):** every CLEAN spy leaf OUTSIDE the dirty
//!   spine must read its counter `== 0` for that reconcile. RED today
//!   because the O(tree) walk visits ALL nodes, so every clean leaf's
//!   counter is `> 0`.
//! - **Non-vacuity (stays green through the fix, keeps the gate honest):**
//!   the dirty leaf AND its container ancestor (the spine) DID get visited
//!   (counter `> 0`) — so the gate cannot be band-aided by a reconcile that
//!   visits NOTHING, and it proves the harness actually exercises the walk.
//!
//! # Greenability trace (Phase-4.8 discipline)
//!
//! Greens on **p7-1-10 (T2-a)**: make the reconcile WALK dirty-driven while
//! keeping the shadow nodes persistent (`self.nodes` NodeIds are already
//! stable). Enumerate `layout_dirty` widgets from `arena.dirty` (the SAME
//! map the selective taffy `mark_dirty` loop at `runtime.rs:8251-8259` and
//! `n_dirty_subtrees` at `runtime.rs:8351-8354` read); visit each dirty
//! widget AND its subtree (a dirty container may have changed
//! placements/full-bleed/grid-tracks its clean children read via
//! `parent_of`) but NOT its clean siblings; maintain the 3 pre-scan sets
//! INCREMENTALLY (update visited, drop dead) instead of clear-all; keep the
//! dead-node sweep and the `children_changed` re-wire behind their existing
//! compares for visited containers only. Under that walk a clean leaf
//! outside the spine records ZERO reconcile-time reads while committed
//! `WidgetBounds` stay bit-identical (the T2 warm/cold gate). The
//! observable this file asserts (a real per-widget `Cell` read count) is
//! reachable EXACTLY by that mechanism — reconcile is the sole reader of
//! every widget's `taffy_style_contribution`/`measure_context`
//! (grep-confirmed), so scoping the walk zeroes the clean counters.
//!
//! # AP#18 revert-replay note
//!
//! Once p7-1-10 greens this file, reverting the dirty-scoped-walk wiring
//! must re-RED it (the reconcile falls back to O(tree) and the clean
//! counters go `> 0` again). If a future refactor makes this file GREEN
//! without the walk being dirty-scoped, the fix band-aided the observable —
//! investigate, do NOT accept the green.
//!
//! # Seam discipline
//!
//! Counters are REAL per-widget `Rc<Cell<u32>>` state read after the pass
//! (AP#15: never a return/trace/`NextWake` proxy). `DirtyBits` are read via
//! `Runtime::dirty_bits_for` (real state bits). The dirtying goes through
//! the production `Signal::set` + `Runtime::flush_signals` path, NOT a
//! test-only mark seam, so the `LayoutAffecting` edge + ancestor cascade
//! are exercised exactly as production. The `!Send` `Runtime` runs on the
//! crate's singleton main-thread worker (the `on_main` idiom the sibling
//! `inv_p41x` witnesses use); the whole scenario executes inside the worker
//! and asserts there, so panics surface as ordinary test failures.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget};
use openapp_widgets::{column, Column};

// ── Singleton main-thread worker (Runtime + SignalRuntime are !Send and
//    thread-affine — assert_main_thread pins them). The whole scenario
//    runs inside the worker; only `Send` data crosses back. ─────────────

use openapp_widgets_testkit::on_main;

// ── Spy leaf: a childless content-sized leaf. Its `measure_context` AND
//    `taffy_style_contribution` bodies each bump the SAME per-widget
//    counter — the reconcile pass reads both per node (pre-scans +
//    main loop + the `layout::measure_context` span), so a VISITED leaf
//    records `> 0` and a SKIPPED leaf records `0`. Its intrinsic size
//    tracks a `Signal<f32>` read inside both bodies, so the reconcile's
//    per-widget `LayoutAffecting` tracking guard (shadow.rs:564) registers
//    the `(leaf, signal, LayoutAffecting)` edge and a later `Signal::set` +
//    `flush_signals` marks exactly this leaf `layout_dirty`. ─────────────
struct SpyLeaf {
    /// Per-widget reconcile-read counter (real state; the observable).
    reads: Rc<Cell<u32>>,
    /// Intrinsic side length, tracked reactively so a `set` dirties the leaf.
    side: Signal<f32>,
}

impl Renderable for SpyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SpyLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SpyLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        // Reconcile-time read #1 (main loop, shadow.rs:935-946 under the
        // `layout::measure_context` span; also the natural-measure pre-scan
        // at shadow.rs:470). Bump BEFORE reading the signal so the count is
        // recorded even if the value read is optimized around.
        self.reads.set(self.reads.get() + 1);
        let s = self.side.get();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _w = input.width;
            let size = {
                Size {
                    width: s,
                    height: s,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }

    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        // Reconcile-time read #2 (main loop shadow.rs:577 + the parent
        // full-bleed/grid reads + the scroll/structural pre-scans at
        // shadow.rs:413,507). Bump on EVERY call.
        self.reads.set(self.reads.get() + 1);
        let s = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: s,
            height: s,
        }))
    }
}

/// How many spy leaves the container holds (M). Large enough that a
/// dirty-scoped walk's win over O(tree) is unambiguous.
const N_LEAVES: usize = 8;

/// Which leaf gets dirtied (index into the container's children).
const DIRTY_LEAF_IDX: usize = 3;

const VIEWPORT: Size = Size {
    width: 480.0,
    height: 800.0,
};

/// `Send` result carried back from the worker: for each leaf, whether it is
/// the dirty one plus its reconcile-read count; the container's read count
/// and dirty bits; and the dirty leaf's dirty bits — enough to assert both
/// the load-bearing law and the non-vacuity spine check off-thread if
/// desired. (This harness asserts INSIDE the worker, but returning the
/// numbers keeps a failure legible.)
#[derive(Debug)]
struct ReconcileVisitReport {
    /// `(leaf_index, is_dirty_leaf, reconcile_reads)` for every leaf.
    leaf_reads: Vec<(usize, bool, u32)>,
    /// The container's own reconcile-read count (spine non-vacuity).
    container_reads: u32,
    /// The dirty leaf's `layout_dirty` bit after `flush_signals`.
    dirty_leaf_layout_dirty: bool,
    /// The container's `layout_dirty` bit after `flush_signals`
    /// (ancestor-cascade non-vacuity: the container IS part of the spine).
    container_layout_dirty: bool,
}

fn run_scenario() -> ReconcileVisitReport {
    let scope = SignalScope::new();
    scope.run(|| {
        // Per-widget spy counters + reactive sides. The container gets its
        // own counter too (it is a real spy: a `Column` reads its
        // `taffy_style_contribution` at shadow.rs:577 every pass, so a
        // dirty-scoped walk that visits the spine still bumps it).
        let container_reads = Rc::new(Cell::new(0u32));

        let mut leaf_reads: Vec<Rc<Cell<u32>>> = Vec::with_capacity(N_LEAVES);
        let mut leaf_sides: Vec<Signal<f32>> = Vec::with_capacity(N_LEAVES);

        // Build the container: a spy container wrapping M spy leaves. We use
        // the production `Column` (a real flex container whose intrinsic
        // size depends on its children, so the ancestor cascade marks it
        // `layout_dirty` when a child is dirtied) but attach a spy counter
        // by wrapping it — actually, `Column` is a concrete production type
        // we cannot subclass; instead we make the CONTAINER a `SpyContainer`
        // (below) so its reconcile reads are observable, and it emits the
        // spy leaves as arena children.
        let mut leaves: Vec<Box<dyn Widget>> = Vec::with_capacity(N_LEAVES);
        for i in 0..N_LEAVES {
            let reads = Rc::new(Cell::new(0u32));
            let side = Signal::new(20.0 + i as f32);
            leaf_reads.push(Rc::clone(&reads));
            leaf_sides.push(side.clone());
            leaves.push(Box::new(SpyLeaf { reads, side }));
        }

        let container = SpyContainer::new(Rc::clone(&container_reads), leaves);

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7101_000a).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(container));
        runtime.set_root(root_id);

        // Enumerate the container's children (the spy leaves) in order.
        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root present")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            N_LEAVES,
            "HARNESS PREMISE: container must hold exactly {N_LEAVES} spy leaves"
        );
        let dirty_leaf_id = child_ids[DIRTY_LEAF_IDX];
        assert_eq!(
            runtime.arena().get(dirty_leaf_id).unwrap().type_name(),
            "SpyLeaf",
            "HARNESS PREMISE: the dirtied child must be a SpyLeaf"
        );

        // ── Warm frame: one layout + paint. `Runtime::layout` drives the
        //    SAME `ShadowTree::reconcile` (runtime.rs:8475) under the
        //    per-widget `LayoutAffecting` tracking guard, registering each
        //    leaf's `(leaf, side, LayoutAffecting)` edge; paint clears every
        //    `DirtyBits`. ────────────────────────────────────────────────
        runtime.layout(VIEWPORT);
        {
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }

        // ── Dirty ONE leaf through the production signal path. ────────────
        leaf_sides[DIRTY_LEAF_IDX].set(500.0);
        let _ = runtime.flush_signals();

        // HARNESS PREMISE: the write reached the leaf as `layout_dirty` (the
        // LayoutAffecting edge is registered) and ancestor-cascaded to the
        // container (its intrinsic size depends on the child). If either is
        // false the RED below would be for the WRONG reason.
        let dirty_leaf_layout_dirty = runtime
            .arena()
            .dirty_bits_for(dirty_leaf_id)
            .expect("dirty leaf has a DirtyBits sidecar")
            .layout_dirty();
        assert!(
            dirty_leaf_layout_dirty,
            "HARNESS PREMISE BROKEN: `side.set` + `flush_signals` did NOT mark the \
             target leaf `layout_dirty` — the LayoutAffecting edge is not registered, \
             so the dirty set is empty and the visit-count law would be measuring the \
             wrong pass. Re-derive the fixture."
        );
        let container_layout_dirty = runtime
            .arena()
            .dirty_bits_for(root_id)
            .expect("container has a DirtyBits sidecar")
            .layout_dirty();
        assert!(
            container_layout_dirty,
            "HARNESS PREMISE BROKEN: the container did NOT go `layout_dirty` via the \
             ancestor cascade — the spine would be a single leaf and the spine \
             non-vacuity check would be trivially satisfiable. Re-derive the fixture \
             (the container's intrinsic size must depend on its children)."
        );

        // Every OTHER leaf must be CLEAN (only DIRTY_LEAF_IDX was set). If a
        // sibling is dirty the measurement window is contaminated.
        for (i, id) in child_ids.iter().enumerate() {
            if i == DIRTY_LEAF_IDX {
                continue;
            }
            let sib_dirty = runtime
                .arena()
                .dirty_bits_for(*id)
                .expect("sibling leaf has a DirtyBits sidecar")
                .layout_dirty();
            assert!(
                !sib_dirty,
                "HARNESS PREMISE BROKEN: clean sibling leaf #{i} is `layout_dirty` \
                 before the measured reconcile — only leaf #{DIRTY_LEAF_IDX} was set."
            );
        }

        // ── Reset the measurement window to EXACTLY the next reconcile. ───
        container_reads.set(0);
        for r in &leaf_reads {
            r.set(0);
        }

        // ── The measured pass: the SAME reconcile `Runtime::layout` drives
        //    (runtime.rs:8475 vs the seam runtime.rs:10628). ──────────────
        runtime.root_layout_for_test(VIEWPORT, openapp_widget::RootLayoutTestStep::Reconcile);

        // Collect the real per-widget counters.
        let mut out_leaf_reads: Vec<(usize, bool, u32)> = Vec::with_capacity(N_LEAVES);
        for (i, r) in leaf_reads.iter().enumerate() {
            out_leaf_reads.push((i, i == DIRTY_LEAF_IDX, r.get()));
        }

        ReconcileVisitReport {
            leaf_reads: out_leaf_reads,
            container_reads: container_reads.get(),
            dirty_leaf_layout_dirty,
            container_layout_dirty,
        }
    })
}

/// **The load-bearing witness.** After one warm frame + a single-leaf dirty
/// through the production signal path, the reconcile must visit ONLY the
/// dirty spine: every clean spy leaf outside the spine reads its real
/// per-widget counter `== 0`. RED today (O(tree) reconcile reads them all).
#[test]
fn reconcile_skips_clean_sibling_leaves_visiting_only_the_dirty_spine() {
    let report = on_main(run_scenario);

    // ── Non-vacuity (keeps the gate honest; stays GREEN through the fix): the
    //    dirty spine WAS visited. A reconcile that visited nothing must NOT
    //    satisfy this witness. ─────────────────────────────────────────────
    assert!(
        report.dirty_leaf_layout_dirty && report.container_layout_dirty,
        "NON-VACUITY: the harness must have dirtied the leaf + cascaded the container."
    );
    let dirty_leaf_reads = report
        .leaf_reads
        .iter()
        .find(|(_, is_dirty, _)| *is_dirty)
        .map(|(_, _, reads)| *reads)
        .expect("dirty leaf present in the report");
    assert!(
        dirty_leaf_reads > 0,
        "SPINE NON-VACUITY: the DIRTY leaf recorded {dirty_leaf_reads} reconcile reads \
         — it must be visited (> 0). A reconcile that skips the dirty leaf itself is \
         wrong, and a zero here would make the clean-leaf law below vacuous."
    );
    assert!(
        report.container_reads > 0,
        "SPINE NON-VACUITY: the container (a dirty spine ancestor) recorded \
         {} reconcile reads — it must be visited (> 0).",
        report.container_reads
    );

    // ── LOAD-BEARING: every CLEAN leaf outside the spine recorded ZERO
    //    reconcile-time reads. RED on `main` (the O(tree) reconcile reads
    //    every node's `taffy_style_contribution`/`measure_context`).
    //    Greens on p7-1-10 (T2-a) when the walk becomes dirty-scoped. ──────
    let offenders: Vec<(usize, u32)> = report
        .leaf_reads
        .iter()
        .filter(|(_, is_dirty, reads)| !*is_dirty && *reads > 0)
        .map(|(i, _, reads)| (*i, *reads))
        .collect();
    assert!(
        offenders.is_empty(),
        "DIRTY-SCOPED RECONCILE VIOLATION (T2 / p7-1-10): {} clean spy leaf(leaves) \
         OUTSIDE the dirty spine had their `taffy_style_contribution`/`measure_context` \
         read during a reconcile that touched only leaf #{DIRTY_LEAF_IDX} + its \
         container. Per-leaf reconcile-read counts (index, reads): {offenders:?}. The \
         reconcile walk is O(tree) today (`shadow.rs:287` — full topology snapshot + \
         6 whole-`topo` pre-scans + the per-node main loop); it must become \
         dirty-driven (enumerate `arena.dirty` layout-dirty widgets, visit each + its \
         subtree, keep the pre-scan sets incremental). A CLEAN leaf must record 0 \
         reconcile reads. Do NOT relax this to `<= N`; do NOT `#[ignore]`; green it \
         only by landing the dirty-scoped walk.\n  full report: {:#?}",
        offenders.len(),
        report.leaf_reads
    );
}

// ── SpyContainer: a real flex container of M spy leaves whose own
//    reconcile reads are observable. Emits its children via `children`
//    (so the topology walk finds them) and inserts them in
//    `register_children` (like the sibling `FixedFrame` fixtures). Returns
//    a `FlexContainer`-shaped contribution so reconcile treats it as a
//    container (size-unpinned to Auto); its intrinsic size therefore
//    depends on its children, so a dirty child ancestor-cascades
//    `layout_dirty` onto it (`ancestor_intrinsic_dep_check` → true because
//    it exposes NO fixed `Px×Px` style). Both facts are asserted in
//    `run_scenario`, so a future change to either the cascade rule or the
//    reconcile-read set re-reds the harness premise, not the law. ─────────
struct SpyContainer {
    reads: Rc<Cell<u32>>,
    /// Boxed children pending `register_children` insertion.
    inline: Vec<Box<dyn Widget>>,
    /// Arena ids after insertion.
    ids: Vec<WidgetId>,
    /// The `Column` we borrow the flex contribution from (so the shape
    /// matches a real production container without hand-rolling
    /// `FlexDirection`/`Insets`/… enums). Kept for its
    /// `taffy_style_contribution`.
    proto: Column,
}

impl SpyContainer {
    fn new(reads: Rc<Cell<u32>>, children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            reads,
            inline: children,
            ids: Vec::new(),
            proto: column().gap(4.0),
        }
    }
}

impl Renderable for SpyContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SpyContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SpyContainer"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // Reconcile-time read (main loop shadow.rs:577 + pre-scans). Bump
        // the container's own counter so the spine non-vacuity check is a
        // genuine observable of the container being visited.
        self.reads.set(self.reads.get() + 1);
        // Borrow a real `Column` (FlexContainer) contribution: a flex
        // container whose intrinsic size depends on its children.
        self.proto.taffy_style_contribution()
    }
}
