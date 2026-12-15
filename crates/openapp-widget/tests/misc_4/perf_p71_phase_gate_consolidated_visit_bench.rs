//! ════════════════════════════════════════════════════════════════════════
//! Phase 7.1 — CONSOLIDATED PHASE PERF GATE (card p7-1-22, T3/phase tail).
//!
//! This is the optional single-tree ROLL-UP the p7-1-22 card authors: it
//! asserts the phase mandate's three per-keystroke properties on ONE N-spy
//! tree from REAL spy `Cell`s — reconcile visits ≤ dirty spine (criterion 2),
//! commit visits ≤ dirty spine (criterion 3), and a same-size content edit
//! produces ZERO solve work (criterion 1). It consolidates criteria 1–3 over
//! the three constituent witnesses their own cards green
//! (`memo_p71_same_size_edit_downgrades_leaf_to_paint_only.rs` → p7-1-01,
//! `perf_p71_dirty_scoped_reconcile_visit_count.rs` → p7-1-10,
//! `redx_p71_t3_commit_visits_bounded_to_spine.rs` → p7-1-20).
//! ════════════════════════════════════════════════════════════════════════
//!
//! Registry: docs/build/phase7.1/INDEX.md (RED-test registry / perf-gate
//! doctrine note). Card: docs/build/phase7.1/p7-1-22-t3-phase-perf-gate.md.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## What this file is (and is NOT)
//! ────────────────────────────────────────────────────────────────────────
//!
//! * IS the phase perf gate's single-tree convenience ROLL-UP: on ONE fixture
//!   tree it exercises all three mandate criteria with criterion-appropriate
//!   edits + measurement windows, each observable a REAL per-widget spy `Cell`
//!   — never a trace span, return value, or `NextWake` proxy (D-GATE-IS-
//!   SPY-CELLS + the perf-gate doctrine that FORBIDS span proxies as the gate).
//! * IS greened by the three landed mechanisms (T1 p7-1-01 / T2 p7-1-10 /
//!   T3 p7-1-20) — NOT by any production code this card authors (p7-1-22 is a
//!   tests/bench-only consolidation card; D-NO-PRODUCTION-EDIT).
//! * IS NOT a `perf_typing.rs` conversion. `examples/text-playground/tests/
//!   perf_typing.rs` counts via TRACE SPANS and stays measurement-only (no
//!   pass/fail assertions); this gate is on real spy `Cell`s only
//!   (D-PERF-TYPING-STAYS-MEASUREMENT-ONLY).
//!
//! ## Why three edits on one tree (not one edit)
//!
//! Criterion 1 (a same-size CONTENT edit) DOWNGRADES its leaf to paint-only
//! (`!layout_dirty`) so the P4.15.15 skip gate elides the whole next pass —
//! that edit produces NO dirty spine, so it cannot also drive criteria 2/3
//! (which need a genuinely-dirty spine to scope reconcile/commit to). The two
//! regimes are distinct KEYSTROKE CLASSES, so the roll-up performs the
//! criterion-appropriate edit for each on the SAME tree (per-window counter
//! resets keep each measurement clean). This is the honest single-tree shape;
//! the load-bearing gate remains the three constituent witnesses
//! (D-ROLLUP-OPTIONAL) — this file is a convenience confirmation on one tree.
//!
//! ## The fixture tree (N = 10 nodes; RootFrame is Px×Px)
//!
//!   RootFrame (Px×Px)                       ← cascade STOPS here
//!   ├─ T1Branch (flex Column)               ← hosts criterion-1 content leaf
//!   │   └─ EqualSizeContentLeaf             ← measure_context content leaf
//!   ├─ SpineBranch (flex Column)            ← the dirty spine (criteria 2/3)
//!   │   └─ SignalLeaf                       ← taffy_style_contribution leaf
//!   └─ CleanBranch (flex Column)            ← CLEAN — must stay 0 (crit 2 + 3)
//!       └─ SpyLeaf × 4                      ← CLEAN — reconcile/commit spies
//!
//! Because RootFrame is fixed Px×Px, dirtying the SpineBranch's SignalLeaf
//! leaves RootFrame + T1Branch + CleanBranch layout-CLEAN
//! (`ancestor_intrinsic_dep_check` stops the cascade at the Px×Px frame) — the
//! "descendant dirty, ancestor clean" regime T2's reconcile scope + T3's
//! commit prune key on. This mirrors the T3 constituent witness's tree shape.
//!
//! ## AP#18 revert-replay
//!
//! Revert ANY one mechanism → the corresponding criterion's spy-`Cell`
//! assertion re-REDs on the shared tree, with the same teeth as the
//! constituent it mirrors (revert T1's equal-compare → criterion 1's
//! `solve_measure_count` delta > 0; revert T2's dirty-scoped walk → clean-leaf
//! reconcile reads > 0; revert T3's prune → clean-subtree commit sum > 0). The
//! phase gate is a live, falsifiable conjunction over the three mechanisms.
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken/invert its
//! assertions (do NOT relax the clean-count `== 0` to a bound, do NOT swap a
//! real spy `Cell` for a trace-span read). It is an executable acceptance
//! gate for the phase-level perf property, greened ONLY by the three T1/T2/T3
//! mechanisms.
//! ════════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Insets, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    AlignItems, FlexDirection, LayoutStyle, PaintCtx, Renderable, Runtime, TaffyStyleContribution,
    Widget, WidgetArena,
};

// ─── singleton main-thread worker (Runtime + SignalRuntime are !Send and
//     thread-affine — `assert_main_thread` pins them). The whole scenario runs
//     inside the worker; only `Send` data crosses back. Same idiom as every
//     sibling p71 behavioral witness. ──────────────────────────────────────

use openapp_test_worker::on_main;

// ─── Criterion-1 spy: a same-size CONTENT leaf ──────────────────────────────
//
// A `measure_context` content leaf (returns `Some`, NO `taffy_style_
// contribution`) whose measure closure returns a FIXED size regardless of its
// content signal — so any two content values measure BYTE-IDENTICAL (the
// same-size edit T1 downgrades to paint-only). It bumps a real `Cell<usize>`
// on EVERY closure invocation (the band-aid-immune solve-work observable).
const CONTENT_W: f32 = 80.0;
const CONTENT_H: f32 = 20.0;

struct EqualSizeContentLeaf {
    content: Signal<u32>,
    solve_measure_count: Rc<Cell<usize>>,
}
impl Renderable for EqualSizeContentLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EqualSizeContentLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EqualSizeContentLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let content = self.content.clone();
        let counter = Rc::clone(&self.solve_measure_count);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                {
                    // (1) Read the content signal so the `(leaf, content,
                    //     LayoutAffecting)` edge registers under the reconcile's
                    //     tracking guard; a later `content.set` takes the
                    //     LayoutAffecting arm — the T1 downgrade site.
                    let _ = content.get();
                    // (2) Record this invocation (real spy `Cell`, never a span).
                    counter.set(counter.get() + 1);
                    // (3) FIXED size regardless of content value.
                    Size {
                        width: CONTENT_W,
                        height: CONTENT_H,
                    }
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

// ─── Criteria-2/3 spy: the dirty-spine leaf ─────────────────────────────────
//
// Intrinsic size reads a `Signal<f32>` (registering the LayoutAffecting edge
// under the reconcile guard) but returns a FIXED extent regardless — so
// `Signal::set(_)` genuinely dirties it via the real production path while its
// measured size stays EQUAL. It is NOT a `measure_context` content leaf, so T1
// does NOT downgrade it: it stays `layout_dirty`, providing the dirty spine
// criteria 2/3 scope to. Its `taffy_style_contribution`/`measure_context`
// reads bump `reconcile_reads`; its commit visit bumps `commit_spy`.
struct SignalLeaf {
    side: Signal<f32>,
    reconcile_reads: Rc<Cell<u32>>,
    commit_spy: Rc<Cell<u64>>,
}
impl Renderable for SignalLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
const SIGNAL_LEAF_SIDE: f32 = 20.0;

impl Widget for SignalLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SignalLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    // NOTE: NO `measure_context` override — this leaf is a
    // `taffy_style_contribution`-only intrinsic leaf whose measured size is a
    // constant regardless of `side`, so `side.set(_)` is a genuine SAME-SIZE
    // edit (mirrors the T3 constituent witness's SignalLeaf). A
    // `measure_context` here would make the closure's size vary with `side` →
    // a size-CHANGING edit that reflows the spine and moves every clean
    // descendant, defeating the T3 prune. The reconcile-read observable is
    // therefore recorded in `taffy_style_contribution` (which reconcile reads
    // per node), which is sufficient for the criterion-2 clean-vs-spine law.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        // Reconcile-time read (main loop + pre-scans). The read of `side` here
        // (under the per-node LayoutAffecting guard) registers the
        // `(leaf, side, LayoutAffecting)` edge so `side.set` genuinely dirties
        // this leaf via the production path; the returned size is a FIXED
        // constant so the edit is same-size.
        self.reconcile_reads.set(self.reconcile_reads.get() + 1);
        let _ = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: SIGNAL_LEAF_SIDE,
            height: SIGNAL_LEAF_SIDE,
        }))
    }
    fn commit_layout_side_effect(
        &self,
        _committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.commit_spy.set(self.commit_spy.get() + 1);
    }
}

// ─── Clean-branch spy: outside the dirty spine ──────────────────────────────
//
// A childless spy leaf with a fixed intrinsic size (never dirtied). Its
// `taffy_style_contribution`/`measure_context` reads bump `reconcile_reads`
// (criterion 2: MUST stay 0 outside the spine) and its commit visit bumps
// `commit_spy` (criterion 3: MUST stay 0 in the pruned commit).
const SPY_SIDE: f32 = 30.0;

struct SpyLeaf {
    reconcile_reads: Rc<Cell<u32>>,
    commit_spy: Rc<Cell<u64>>,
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
        self.reconcile_reads.set(self.reconcile_reads.get() + 1);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _w = input.width;
            let size = {
                Size {
                    width: SPY_SIDE,
                    height: SPY_SIDE,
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
        self.reconcile_reads.set(self.reconcile_reads.get() + 1);
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: SPY_SIDE,
            height: SPY_SIDE,
        }))
    }
    fn commit_layout_side_effect(
        &self,
        _committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.commit_spy.set(self.commit_spy.get() + 1);
    }
}

// ─── Branch: a flex-Column container. Also a commit spy. ────────────────────
struct Branch {
    name: &'static str,
    commit_spy: Rc<Cell<u64>>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Branch {
    fn new(name: &'static str, commit_spy: Rc<Cell<u64>>, children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            name,
            commit_spy,
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for Branch {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Branch {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        self.name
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
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::flex(FlexDirection::Column)
                .with_gap(4.0)
                .with_padding(Insets {
                    top: 2.0,
                    right: 2.0,
                    bottom: 2.0,
                    left: 2.0,
                })
                .with_align(AlignItems::Start),
        )
    }
    fn commit_layout_side_effect(
        &self,
        _committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.commit_spy.set(self.commit_spy.get() + 1);
    }
}

// ─── RootFrame: fixed Px×Px. Because BOTH width and height are Dimension::Px,
//     the dirty cascade from a deep leaf STOPS here
//     (`ancestor_intrinsic_dep_check` returns false), so the frame + the clean
//     + T1 branches stay layout-CLEAN while the SignalLeaf is dirty — the
//     "descendant dirty, ancestor clean" regime criteria 2/3 key on. Also a
//     commit spy. ──────────────────────────────────────────────────────────
const FRAME_W: f32 = 400.0;
const FRAME_H: f32 = 400.0;

struct RootFrame {
    commit_spy: Rc<Cell<u64>>,
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl RootFrame {
    fn new(commit_spy: Rc<Cell<u64>>, children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            commit_spy,
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(FRAME_W))
                .with_height(Dimension::Px(FRAME_H)),
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for RootFrame {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RootFrame {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RootFrame"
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
    fn commit_layout_side_effect(
        &self,
        _committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.commit_spy.set(self.commit_spy.get() + 1);
    }
}

const VIEWPORT: Size = Size {
    width: 480.0,
    height: 800.0,
};

// The handles the scenario collects to drive + observe the three criteria.
struct Fixture {
    runtime: Runtime,
    root_id: WidgetId,
    // Criterion 1:
    content: Signal<u32>,
    content_leaf_id: WidgetId,
    solve_measure_count: Rc<Cell<usize>>,
    // Criteria 2/3:
    side: Signal<f32>,
    dirty_leaf_id: WidgetId,
    // Reconcile-read spies (criterion 2): dirty leaf + the 4 clean spy leaves.
    dirty_leaf_reads: Rc<Cell<u32>>,
    clean_reads: Vec<Rc<Cell<u32>>>,
    // Commit spies (criterion 3).
    root_commit: Rc<Cell<u64>>,
    spine_branch_commit: Rc<Cell<u64>>,
    dirty_leaf_commit: Rc<Cell<u64>>,
    clean_commit: Vec<Rc<Cell<u64>>>,
}

const N_CLEAN_LEAVES: usize = 4;
/// Spine after a SignalLeaf dirty = RootFrame → SpineBranch → SignalLeaf.
const SPINE_LEN: u64 = 3;
/// Total nodes: RootFrame + 3 branches + content leaf + signal leaf + 4 clean.
const N_NODES: u64 = 10;

fn build() -> Fixture {
    // Criterion-1 handles.
    let content = Signal::new(0u32);
    let solve_measure_count: Rc<Cell<usize>> = Rc::new(Cell::new(0));

    // Criteria-2/3 handles.
    let side = Signal::new(1.0f32);
    let dirty_leaf_reads: Rc<Cell<u32>> = Rc::new(Cell::new(0));
    let dirty_leaf_commit: Rc<Cell<u64>> = Rc::new(Cell::new(0));

    // Branch commit spies.
    let root_commit: Rc<Cell<u64>> = Rc::new(Cell::new(0));
    let t1_branch_commit: Rc<Cell<u64>> = Rc::new(Cell::new(0));
    let spine_branch_commit: Rc<Cell<u64>> = Rc::new(Cell::new(0));
    let clean_branch_commit: Rc<Cell<u64>> = Rc::new(Cell::new(0));

    // Clean-leaf spies.
    let clean_reads: Vec<Rc<Cell<u32>>> =
        (0..N_CLEAN_LEAVES).map(|_| Rc::new(Cell::new(0))).collect();
    let clean_commit: Vec<Rc<Cell<u64>>> =
        (0..N_CLEAN_LEAVES).map(|_| Rc::new(Cell::new(0))).collect();

    // T1 branch: [ EqualSizeContentLeaf ].
    let t1_branch = Branch::new(
        "T1Branch",
        Rc::clone(&t1_branch_commit),
        vec![Box::new(EqualSizeContentLeaf {
            content: content.clone(),
            solve_measure_count: Rc::clone(&solve_measure_count),
        })],
    );

    // Spine branch: [ SignalLeaf ].
    let spine_branch = Branch::new(
        "SpineBranch",
        Rc::clone(&spine_branch_commit),
        vec![Box::new(SignalLeaf {
            side: side.clone(),
            reconcile_reads: Rc::clone(&dirty_leaf_reads),
            commit_spy: Rc::clone(&dirty_leaf_commit),
        })],
    );

    // Clean branch: [ SpyLeaf × N_CLEAN_LEAVES ].
    let clean_leaves: Vec<Box<dyn Widget>> = (0..N_CLEAN_LEAVES)
        .map(|i| {
            Box::new(SpyLeaf {
                reconcile_reads: Rc::clone(&clean_reads[i]),
                commit_spy: Rc::clone(&clean_commit[i]),
            }) as Box<dyn Widget>
        })
        .collect();
    let clean_branch = Branch::new("CleanBranch", Rc::clone(&clean_branch_commit), clean_leaves);

    let root = RootFrame::new(
        Rc::clone(&root_commit),
        vec![
            Box::new(t1_branch),
            Box::new(spine_branch),
            Box::new(clean_branch),
        ],
    );

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x0701_0022).unwrap()));
    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
    runtime.set_root(root_id);

    // Resolve ids from the arena topology (declaration order, P1.5.5).
    let mut top: Vec<WidgetId> = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut top);
    assert_eq!(
        top.len(),
        3,
        "HARNESS PREMISE: RootFrame owns [T1Branch, SpineBranch, CleanBranch]"
    );
    let t1_branch_id = top[0];
    let spine_branch_id = top[1];

    let mut t1_kids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(t1_branch_id)
        .unwrap()
        .children(&mut t1_kids);
    assert_eq!(
        t1_kids.len(),
        1,
        "HARNESS PREMISE: T1Branch owns exactly [EqualSizeContentLeaf]"
    );
    let content_leaf_id = t1_kids[0];
    assert_eq!(
        runtime.arena().get(content_leaf_id).unwrap().type_name(),
        "EqualSizeContentLeaf",
        "HARNESS PREMISE: the T1 content leaf must be the EqualSizeContentLeaf"
    );

    let mut spine_kids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(spine_branch_id)
        .unwrap()
        .children(&mut spine_kids);
    assert_eq!(
        spine_kids.len(),
        1,
        "HARNESS PREMISE: SpineBranch owns exactly [SignalLeaf]"
    );
    let dirty_leaf_id = spine_kids[0];
    assert_eq!(
        runtime.arena().get(dirty_leaf_id).unwrap().type_name(),
        "SignalLeaf",
        "HARNESS PREMISE: the dirty spine leaf must be the SignalLeaf"
    );

    // The clean-branch commit spy joins the clean-commit set (it too must stay
    // 0 in the pruned commit — it is outside the dirty spine).
    let mut clean_commit_full = clean_commit;
    clean_commit_full.insert(0, Rc::clone(&clean_branch_commit));
    // The T1 branch's commit spy is likewise outside the SignalLeaf spine on the
    // criteria-2/3 edit, so it belongs to the clean-commit set for that regime.
    clean_commit_full.insert(0, Rc::clone(&t1_branch_commit));

    Fixture {
        runtime,
        root_id,
        content,
        content_leaf_id,
        solve_measure_count,
        side,
        dirty_leaf_id,
        dirty_leaf_reads,
        clean_reads,
        root_commit,
        spine_branch_commit,
        dirty_leaf_commit,
        clean_commit: clean_commit_full,
    }
}

/// The `Send` roll-up report carried back from the worker.
#[derive(Debug)]
struct PhaseGateReport {
    // ── Criterion 1 (T1): same-size content edit → zero solve work. ──
    content_leaf_paint_dirty: bool,
    content_leaf_layout_dirty: bool,
    solve_invocations_pass2: usize,
    // ── Criterion 2 (T2): reconcile visits ≤ dirty spine. ──
    dirty_leaf_reconcile_reads: u32,
    clean_reconcile_reads: Vec<u32>,
    dirty_leaf_layout_dirty: bool,
    // ── Criterion 3 (T3): commit visits ≤ dirty spine. ──
    dirty_leaf_layout_dirty_c3: bool,
    clean_commit_sum: u64,
    total_commit_sum: u64,
    spine_commit_sum: u64,
}

fn run_scenario() -> PhaseGateReport {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut fx = build();

        // ── Frame 1: baseline full solve + commit + paint. Registers the two
        //    LayoutAffecting edges (content, side), populates committed bounds +
        //    the solve-time measure-memo, clears every DirtyBits. ─────────────
        fx.runtime.layout(VIEWPORT);
        {
            let mut spy = openapp_paint::test_support::MockPainter::default();
            fx.runtime.paint(&mut spy);
        }

        // Setup sanity: each dirtiable leaf registered exactly one edge, so its
        // set() takes the LayoutAffecting arm (not a proxy).
        assert_eq!(
            SignalRuntime::widget_subscription_count(fx.content_leaf_id),
            1,
            "HARNESS PREMISE: the content leaf must register exactly one \
             (leaf, content, LayoutAffecting) edge"
        );
        assert_eq!(
            SignalRuntime::widget_subscription_count(fx.dirty_leaf_id),
            1,
            "HARNESS PREMISE: the SignalLeaf must register exactly one \
             (leaf, side, LayoutAffecting) edge"
        );

        // ════════════════════════════════════════════════════════════════
        // CRITERION 1 — a same-size CONTENT edit produces ZERO solve work.
        // (T1 / p7-1-01; mirrors
        //  memo_p71_same_size_edit_downgrades_leaf_to_paint_only.rs)
        // ════════════════════════════════════════════════════════════════
        fx.content.set(1u32);
        let _ = fx.runtime.flush_signals();

        // Real DirtyBits: the equal-size content edit must downgrade to
        // paint-only (paint_dirty && !layout_dirty).
        let content_bits = fx
            .runtime
            .arena()
            .dirty_bits_for(fx.content_leaf_id)
            .expect("content leaf has a DirtyBits sidecar");
        let content_leaf_paint_dirty = content_bits.paint_dirty();
        let content_leaf_layout_dirty = content_bits.layout_dirty();

        // Snapshot the solve-work counter AFTER the flush (any memo re-measure
        // fired during flush_signals), so the delta counts ONLY solve-time
        // closure invocations across the next `layout` pass.
        let count_before_pass2 = fx.solve_measure_count.get();
        fx.runtime.layout(VIEWPORT);
        let solve_invocations_pass2 = fx.solve_measure_count.get() - count_before_pass2;

        // Re-paint to clear dirty bits before the criteria-2/3 regime, so the
        // next edit starts from a clean frame.
        {
            let mut spy = openapp_paint::test_support::MockPainter::default();
            fx.runtime.paint(&mut spy);
        }

        // ════════════════════════════════════════════════════════════════
        // CRITERION 2 — reconcile visits ≤ dirty spine.
        // (T2 / p7-1-10; mirrors
        //  perf_p71_dirty_scoped_reconcile_visit_count.rs)
        //
        // This regime uses the reconcile-only test seam
        // (`shadow_reconcile_for_test`), so it is measured in ISOLATION from the
        // commit regime below — criterion 3 gets its OWN fresh edit + full
        // solve/commit pass afterward, so neither perturbs the other's prune
        // state (per-criterion measurement windows on the SAME tree — the
        // honest single-tree roll-up shape; see the header note).
        // ════════════════════════════════════════════════════════════════
        fx.side.set(2.0f32);
        let _ = fx.runtime.flush_signals();

        // Non-vacuity: the edit dirtied the SignalLeaf's layout; the Px×Px
        // RootFrame stopped the cascade so the clean/T1 branches stay clean.
        let dirty_leaf_layout_dirty = fx
            .runtime
            .arena()
            .dirty_bits_for(fx.dirty_leaf_id)
            .map(|b| b.layout_dirty())
            .unwrap_or(false);

        // Reset the reconcile-read window to EXACTLY the next reconcile.
        fx.dirty_leaf_reads.set(0);
        for r in &fx.clean_reads {
            r.set(0);
        }
        fx.runtime
            .root_layout_for_test(VIEWPORT, openapp_widget::RootLayoutTestStep::Reconcile);
        let dirty_leaf_reconcile_reads = fx.dirty_leaf_reads.get();
        let clean_reconcile_reads: Vec<u32> = fx.clean_reads.iter().map(|r| r.get()).collect();

        // Re-clean the tree to a fully-committed baseline before criterion 3:
        // run a real `layout` + `paint` so `prev_bounds` == committed bounds and
        // every DirtyBits is cleared. (The reconcile-only seam above committed
        // nothing; a real solve/commit re-establishes the prune baseline.)
        fx.runtime.layout(VIEWPORT);
        {
            let mut spy = openapp_paint::test_support::MockPainter::default();
            fx.runtime.paint(&mut spy);
        }

        // ════════════════════════════════════════════════════════════════
        // CRITERION 3 — commit visits ≤ dirty spine.
        // (T3 / p7-1-20; mirrors
        //  redx_p71_t3_commit_visits_bounded_to_spine.rs)
        //
        // A FRESH same-size SignalLeaf edit on the now-clean tree, then reset
        // the commit-spy window and run the real commit-bearing `layout` pass —
        // exactly the T3 constituent's baseline→edit→measured-frame sequence.
        // ════════════════════════════════════════════════════════════════
        fx.side.set(3.0f32);
        let _ = fx.runtime.flush_signals();
        let dirty_leaf_layout_dirty_c3 = fx
            .runtime
            .arena()
            .dirty_bits_for(fx.dirty_leaf_id)
            .map(|b| b.layout_dirty())
            .unwrap_or(false);

        // Reset the commit-spy window, then run the real commit-bearing pass.
        fx.root_commit.set(0);
        fx.spine_branch_commit.set(0);
        fx.dirty_leaf_commit.set(0);
        for s in &fx.clean_commit {
            s.set(0);
        }
        fx.runtime.layout(VIEWPORT);

        let clean_commit_sum: u64 = fx.clean_commit.iter().map(|s| s.get()).sum();
        let spine_commit_sum =
            fx.root_commit.get() + fx.spine_branch_commit.get() + fx.dirty_leaf_commit.get();
        let total_commit_sum = spine_commit_sum + clean_commit_sum;

        // Keep the borrow of the arena alive only until here.
        let _ = fx.root_id;

        PhaseGateReport {
            content_leaf_paint_dirty,
            content_leaf_layout_dirty,
            solve_invocations_pass2,
            dirty_leaf_reconcile_reads,
            clean_reconcile_reads,
            dirty_leaf_layout_dirty,
            dirty_leaf_layout_dirty_c3,
            clean_commit_sum,
            total_commit_sum,
            spine_commit_sum,
        }
    })
}

/// The consolidated phase perf gate: all three mandate criteria, on ONE tree,
/// from real spy `Cell`s. GREEN iff T1 + T2 + T3 have all landed.
#[test]
fn phase_gate_consolidated_visit_bench_asserts_all_three_criteria() {
    let report = on_main(run_scenario);

    // ════════════════════════════════════════════════════════════════════
    // CRITERION 1 — same-size content edit produces ZERO solve work.
    // ════════════════════════════════════════════════════════════════════
    assert!(
        report.content_leaf_paint_dirty,
        "CRITERION 1 (T1): a same-size content edit must still repaint the leaf \
         (paint_dirty)."
    );
    assert!(
        !report.content_leaf_layout_dirty,
        "CRITERION 1 (T1): a same-size content edit must NOT mark the content leaf \
         layout_dirty — it must downgrade to paint-only so the P4.15.15 skip gate \
         fires. Greened by p7-1-01's measure-memo short-circuit; AP#18: reverting \
         the equal-compare re-REDs this."
    );
    assert_eq!(
        report.solve_invocations_pass2, 0,
        "CRITERION 1 (T1): the layout pass after a same-size content edit must do \
         ZERO solve work — the content leaf's measure-closure spy Cell must record \
         no invocations across the pass (the skip gate fired). Got {} (real spy \
         Cell, never a trace span). Greened by p7-1-01; AP#18: reverting the \
         downgrade re-REDs this.",
        report.solve_invocations_pass2,
    );

    // ════════════════════════════════════════════════════════════════════
    // CRITERION 2 — reconcile visits ≤ dirty spine.
    // ════════════════════════════════════════════════════════════════════
    // Non-vacuity: the dirty spine WAS visited (a reconcile that visits nothing
    // must not satisfy this gate).
    assert!(
        report.dirty_leaf_layout_dirty,
        "NON-VACUITY (T2): the SignalLeaf edit must have dirtied its layout."
    );
    assert!(
        report.dirty_leaf_reconcile_reads > 0,
        "SPINE NON-VACUITY (T2): the DIRTY leaf recorded {} reconcile reads — it \
         must be visited (> 0), else the clean-leaf law below is vacuous.",
        report.dirty_leaf_reconcile_reads,
    );
    let reconcile_offenders: Vec<(usize, u32)> = report
        .clean_reconcile_reads
        .iter()
        .enumerate()
        .filter(|(_, reads)| **reads > 0)
        .map(|(i, reads)| (i, *reads))
        .collect();
    assert!(
        reconcile_offenders.is_empty(),
        "CRITERION 2 (T2 / p7-1-10): {} clean spy leaf(leaves) OUTSIDE the dirty \
         spine had their taffy_style_contribution/measure_context read during a \
         reconcile that touched only the SignalLeaf + its spine. Per-leaf reads \
         (index, reads): {:?}. A CLEAN leaf must record 0 reconcile reads (real \
         spy Cell). Greened by p7-1-10's dirty-scoped walk; AP#18: reverting it \
         re-REDs this.",
        reconcile_offenders.len(),
        reconcile_offenders,
    );

    // ════════════════════════════════════════════════════════════════════
    // CRITERION 3 — commit visits ≤ dirty spine.
    // ════════════════════════════════════════════════════════════════════
    assert!(
        report.dirty_leaf_layout_dirty_c3,
        "NON-VACUITY (T3): the criterion-3 SignalLeaf edit must have dirtied its \
         layout, else there is no dirty spine to bound the commit to."
    );
    assert!(
        report.spine_commit_sum > 0,
        "SPINE NON-VACUITY (T3): the dirty spine (RootFrame → SpineBranch → \
         SignalLeaf) must have been committed (> 0), got {}.",
        report.spine_commit_sum,
    );
    assert_eq!(
        report.clean_commit_sum, 0,
        "CRITERION 3 (T3 / p7-1-20): after a same-size edit on the dirty spine \
         leaf, the bounds-commit walk must NOT re-visit the clean-subtree nodes \
         (T1Branch + its content leaf-region, CleanBranch + its 4 leaves) — their \
         subtrees are same-size and carry no dirty descendant, so the pruned \
         descent skips them and their commit spy Cells stay 0. Got clean-subtree \
         commit-visit sum = {} (real spy Cell). Greened by p7-1-20's descent \
         prune; AP#18: reverting it re-REDs this.",
        report.clean_commit_sum,
    );
    assert!(
        report.total_commit_sum <= SPINE_LEN,
        "CRITERION 3 (T3 / p7-1-20): total bounds-commit visits must be bounded to \
         the dirty spine length ({}) < N ({}) after a same-size edit on the deep \
         SignalLeaf. Got total = {} (spine_sum={}, clean_sum={}). Greened by \
         p7-1-20; AP#18: reverting the prune re-REDs this.",
        SPINE_LEN,
        N_NODES,
        report.total_commit_sum,
        report.spine_commit_sum,
        report.clean_commit_sum,
    );
}
