//! GREEN MUTATION-RESISTANT SEAM — Phase 4.15 card P4.15.5: connected
//! shadow-graph parity harness (gates the P4.15.5 connected-graph
//! reconciler + parity report; style-source handoff verifier for
//! P4.15.6/P4.15.7+ per the ADR design context).
//!
//! **is_red = false BY DESIGN** (Phase-4.8 greenability ruling, SAYING
//! SO): no clean behavioral RED is feasible pre-execution for this
//! entry. The migration's connected shadow tree has NO production-
//! visible effect until the P4.15.13 driver swap — today the ONLY taffy
//! usage is the per-container isolated solve
//! (`crates/openapp-layout/src/layout_ctx.rs:423` `compute_flex_inner`,
//! container size PINNED to `Length(constraints.max)` at
//! layout_ctx.rs:436-439), so there is no production observable a RED
//! witness could assert against. Instead this file IS the harness: a
//! GREEN, mutation-resistant two-producer parity seam that the
//! execution cards green ON (see "Greenability handoff" below).
//! DO NOT delete. DO NOT `#[ignore]`.
//! Registry: docs/build/phase4.15/INDEX.md.
//!
//! ## The two producers (generalizes `seam_layout_parity.rs`)
//!
//! - **Producer A (authoritative, REAL production path):**
//!   `Runtime::layout(viewport)` — the live driver
//!   (retired at P4.15.14-a: `runtime.rs::layout_subtree` → `__lay_out_children` →
//!   `lay_out_flex_with_rects_runtime` → `compute_flex_inner`) — with
//!   per-widget rects read back from the committed `WidgetBounds` via
//!   `bounds_snapshot_for_test()` (REAL-arena-id keyed; Defect-E-fixed
//!   accessor, runtime.rs ~:6518).
//! - **Producer B (the shadow):** ONE connected `taffy::TaffyTree`
//!   keyed by REAL arena `WidgetId`s (topology read live from the
//!   arena via `Widget::children`), ONE
//!   `compute_layout_with_measure` on the shadow root, then an
//!   absolute-rect accumulation walk — exactly the solve shape the
//!   migration makes authoritative at P4.15.13.
//!
//! ## Bootstrap style source + the SIZE-UNPIN rule (ADR P4.15.1 input)
//!
//! Shadow styles mirror capture-from-bridge (recommendation (i) of the
//! P4.15.5 design context): containers carry the SAME
//! direction/gap/padding/align/justify the bridge stamps
//! (`FlexBuilder::gap/align/justify/padding`,
//! layout_ctx.rs:317-341) and fixed leaves carry the bridge's
//! genuine-intrinsic leaf style (`Length(w)×Length(h)`,
//! `flex_grow 0.0`, `flex_shrink 0.0` — `leaf_style_from_constraints`,
//! layout_ctx.rs:77-99) — with ONE deliberate difference: the
//! container size pin (layout_ctx.rs:436-439 stamps
//! `Length(constraints.max)` on BOTH axes) is STRIPPED. Only the ROOT
//! is pinned to the viewport; every non-root node is Auto-sized by the
//! connected solve. That is the size-unpin rule the P4.15.1 ADR must
//! ratify: pinning non-root containers would degenerate the connected
//! solve back into the frozen-pre-measure semantics being retired.
//!
//! ## What this pins (the three observables)
//!
//! 1. **EMPTY parity report on the fixed-leaf corpus.** Nested
//!    `Column[ Row[Leaf, Leaf], Leaf ]` with gaps + padding: every
//!    bounds-committed widget's shadow absolute rect equals its
//!    committed rect within `TOLERANCE_PX` (1.0px default per the
//!    divergence-ledger design; exact agreement is expected here and
//!    the observed max drift is carried in the assert message). Fixed
//!    leaves are width-independent, so old-driver pre-measure and the
//!    connected Auto solve must agree — any disagreement is a real
//!    defect in the shadow semantics (or in the comparator).
//! 2. **Shadow node ids/count stable across passes + freed on widget
//!    removal.** Two reconcile+solve rounds over an unchanged tree
//!    keep the (WidgetId → NodeId) mapping and `total_node_count`
//!    identical; removing a widget through the REAL removal path
//!    (`Runtime::remove_widget` + deferred-drop drain, which prunes
//!    the parent's `child_ids` via `forget_child`, arena.rs:1136)
//!    frees exactly that widget's shadow node and leaves every
//!    survivor's NodeId untouched.
//! 3. **NEGATIVE CONTROL (mutation resistance).** A shadow-style
//!    corruption hook (`corrupt_shadow_style_for_test` — the test-side
//!    twin of the production hook P4.15.5 adds) makes the report
//!    NON-EMPTY and LOCALIZES the corrupted widget, for BOTH
//!    divergence channels: a leaf SIZE corruption and a container
//!    PADDING (position) corruption. Healing the style restores the
//!    EMPTY report. A comparator that is hardwired-empty, drops the
//!    size channel, drops the position channel, or inflates the
//!    tolerance fails this control.
//!
//! ## Greenability handoff (how the execution cards green on this)
//!
//! P4.15.5 moves Producer B into production: a per-window connected
//! shadow tree reconciled during `Runtime::layout`, surfaced as
//! `shadow_parity_report_for_test()` on `Runtime`. The card's verifier
//! re-points this file's Producer B at that accessor — corpus,
//! comparator, tolerance, stability legs, and negative control
//! transfer verbatim, so the SAME harness that is GREEN today gates
//! the reconciler card, then re-gates every wave-3 style-source card
//! (P4.15.6 text measure contexts, P4.15.7 persistent widget styles —
//! when the style source swaps, parity must STAY empty), and finally
//! fences the P4.15.13 authority flip. The known-divergent corpora
//! (row-shrink / round-boundary / chip-wrap text trees, where the
//! shadow is CORRECT and the old driver is WRONG) enter via the
//! classified divergence ledger in those cards — they are
//! deliberately NOT in this fixed-leaf corpus.
//!
//! Runs with: `-p openapp-widget --features __test-support`
//! (`bounds_snapshot_for_test` & friends are gated on it).

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::{AlignItems, JustifyContent};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{Column, Row, Styled};

// ── Singleton worker (per Phase-1 thread-affinity routing) ────────────

use openapp_widgets_testkit::on_main;

// ── Fixture: fixed-leaf corpus ────────────────────────────────────────

/// Fixed-size leaf. No text, no signals, no Spacer — every leaf is a
/// "genuine intrinsic" in the bridge's GROW-FILL discriminator
/// (pre-measured main extent strictly below the parent content box,
/// layout_ctx.rs:507-526), so the old driver freezes it at its
/// intrinsic and the connected Auto solve places it identically.
///
/// P4.15.14-a2 — carries a first-class `IntrinsicLeaf` style source
/// (`taffy_style_contribution`, the a0 Mechanism A: the reconciler stamps
/// `Length(w)×Length(h) + flex_grow 0 + flex_shrink 0`, byte-identical
/// to the capture-from-bridge stamp), so the corpus solves identically
/// in BOTH worlds — the still-bridged one AND under the P4.15.14-a
/// deletion (where the capture fallback is retired and a hook-less
/// fixture leaf would collapse to `Size::ZERO`). `Renderable::layout`
/// is unchanged (a0 discipline).
struct ParityLeaf {
    w: f32,
    h: f32,
}

impl Renderable for ParityLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ParityLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ParityLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.w,
            height: self.h,
        }))
    }
}

const VIEWPORT_W: f32 = 200.0;
const VIEWPORT_H: f32 = 200.0;
const COL_GAP: f32 = 8.0;
const COL_PAD: f32 = 10.0;
const ROW_GAP: f32 = 6.0;
const ROW_PAD: f32 = 4.0;
const LEAF_A: (f32, f32) = (40.0, 30.0);
const LEAF_B: (f32, f32) = (50.0, 20.0);
const LEAF_C: (f32, f32) = (60.0, 25.0);
/// Divergence-ledger default tolerance (P4.15.5 design context): exact
/// agreement preferred and expected on this corpus (whole-px inputs,
/// both producers round through the same taffy 0.7.7 rounding); 1.0px
/// absorbs rounding-composition differences (per-container solves
/// round per-solve, the connected solve rounds once) without ever
/// masking a real placement defect, which is whole flex-shares away.
const TOLERANCE_PX: f32 = 1.0;

fn viewport() -> Size {
    Size {
        width: VIEWPORT_W,
        height: VIEWPORT_H,
    }
}

fn uniform(p: f32) -> Insets {
    Insets {
        top: p,
        right: p,
        bottom: p,
        left: p,
    }
}

/// `Column[ Row[LeafA, LeafB], LeafC ]` — minimal NESTED two-container
/// tree with non-zero gaps + padding on both containers, so the parity
/// compare exercises the knob→coordinate mapping, not just (0,0)
/// stacking. Alignment is explicit `Start` (the Stretch leg is the
/// independent wave-1 defect-#4 card with its own RED witnesses —
/// `redx_p413_stretch-ignores-padding.rs` — and is deliberately NOT in
/// this corpus).
///
/// Expected geometry (both producers; derivation in each test):
///   Column (root)  (0,   0,  200, 200)   ← root pinned to viewport
///   Row            (10, 10,  104,  38)   ← shrink-wraps: 4+40+6+50+4 ×
///                                           max(30,20)+8
///   LeafC          (10, 56,   60,  25)   ← 10 + 38 + gap 8
///   LeafA          (14, 14,   40,  30)   ← row origin + row padding
///   LeafB          (60, 14,   50,  20)   ← 14 + 40 + gap 6
fn build_corpus() -> Column {
    let row = Row::new()
        .align(AlignItems::Start)
        .justify(JustifyContent::Start)
        .gap(ROW_GAP)
        .padding(uniform(ROW_PAD))
        .child(ParityLeaf {
            w: LEAF_A.0,
            h: LEAF_A.1,
        })
        .child(ParityLeaf {
            w: LEAF_B.0,
            h: LEAF_B.1,
        });
    Column::new()
        .align(AlignItems::Start)
        .justify(JustifyContent::Start)
        .gap(COL_GAP)
        .padding(uniform(COL_PAD))
        .child(row)
        .child(ParityLeaf {
            w: LEAF_C.0,
            h: LEAF_C.1,
        })
}

fn children_of(runtime: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    if let Some(w) = runtime.arena().get(id) {
        w.children(&mut out);
    }
    out
}

// ── Shadow styles (capture-from-bridge mirror + size-unpin) ──────────

/// Container style: byte-for-byte what `LayoutCtxExt::flex` +
/// `FlexBuilder::{gap,align,justify,padding}` stamp
/// (layout_ctx.rs:172-194/:317-341, mappings
/// taffy_integration.rs:72-99) — MINUS the size pin of
/// layout_ctx.rs:436-439. `size` stays `Auto`: the size-unpin rule.
fn shadow_flex_container_style(
    direction: taffy::FlexDirection,
    gap: f32,
    padding: f32,
) -> taffy::Style {
    taffy::Style {
        display: taffy::Display::Flex,
        flex_direction: direction,
        gap: taffy::Size {
            width: taffy::LengthPercentage::length(gap),
            height: taffy::LengthPercentage::length(gap),
        },
        padding: taffy::Rect {
            top: taffy::LengthPercentage::length(padding),
            right: taffy::LengthPercentage::length(padding),
            bottom: taffy::LengthPercentage::length(padding),
            left: taffy::LengthPercentage::length(padding),
        },
        align_items: Some(taffy::AlignItems::START),
        justify_content: Some(taffy::JustifyContent::START),
        ..Default::default()
    }
}

/// Fixed-leaf style: the bridge's genuine-intrinsic leaf
/// (`leaf_style_from_constraints` with `flex_grow == 0.0` ⇒
/// `flex_shrink == 0.0`, layout_ctx.rs:77-99) at the leaf's intrinsic
/// size.
fn shadow_fixed_leaf_style(w: f32, h: f32) -> taffy::Style {
    taffy::Style {
        size: taffy::Size {
            width: taffy::Dimension::length(w),
            height: taffy::Dimension::length(h),
        },
        flex_grow: 0.0,
        flex_shrink: 0.0,
        ..Default::default()
    }
}

// ── The shadow graph (Producer B) ─────────────────────────────────────

/// Producer B — **re-pointed at the production reconciler (P4.15.5)**.
///
/// Through council #1 + the planning pass this was an in-test
/// `ShadowGraph` that rebuilt the connected `taffy::TaffyTree` itself.
/// P4.15.5 moved that connected tree into production (per-window
/// `Runtime::shadow_*_for_test` accessors over `crate::shadow::ShadowTree`,
/// reconciled with styles CAPTURED from the live authoritative tree),
/// so this struct is now a thin HANDLE that delegates every operation
/// to the production reconciler and caches its outputs for the
/// immutable-borrow comparator (`parity_report(&runtime, &shadow, ..)`).
///
/// The reconcile/solve happen ON `Runtime` (which owns the connected
/// tree + the captured-from-bridge style source); the handle caches the
/// resolved absolute rects, the (WidgetId → NodeId) mapping, the live
/// node count, and the per-widget node presence so the comparator,
/// stability legs, removal leg, and negative control read EXACTLY what
/// they read before — corpus, comparator math, tolerance, all three
/// observables, the closed-form anchor, and the negative-control
/// assertions are unchanged (AP#18). The negative-control corruption
/// now drives a REAL production style mutation
/// (`Runtime::corrupt_shadow_style_for_test`), not a test-local one.
struct ShadowGraph {
    rects: HashMap<WidgetId, Rect>,
    mapping: Vec<(u64, openapp_widget::RootNodeKey)>,
    node_count: usize,
    present: HashSet<WidgetId>,
}

impl ShadowGraph {
    fn new() -> Self {
        Self {
            rects: HashMap::new(),
            mapping: Vec::new(),
            node_count: 0,
            present: HashSet::new(),
        }
    }

    /// Reconcile the PRODUCTION connected shadow tree against the live
    /// arena topology (real-id keyed, captured-from-bridge styles,
    /// size-unpin rule), then refresh the cached mapping / count /
    /// presence. Delegates to `Runtime::shadow_reconcile_for_test`.
    fn reconcile(&mut self, runtime: &mut Runtime, viewport: Size) {
        runtime.root_layout_for_test(viewport, openapp_widget::RootLayoutTestStep::Reconcile);
        self.refresh_topology(runtime);
    }

    /// Run ONE connected `compute_layout_with_measure` on the
    /// production shadow root, then refresh the cached absolute rects.
    /// Delegates to `Runtime::shadow_solve_for_test`.
    fn solve(&mut self, runtime: &mut Runtime, viewport: Size) {
        runtime.root_layout_for_test(viewport, openapp_widget::RootLayoutTestStep::Finish);
        self.rects = runtime
            .shadow_absolute_rects_for_test()
            .into_iter()
            .collect();
    }

    fn refresh_topology(&mut self, runtime: &Runtime) {
        self.mapping = runtime.shadow_mapping_snapshot_for_test();
        self.node_count = runtime.shadow_total_node_count_for_test();
        self.present = self
            .mapping
            .iter()
            .filter_map(|(wid, _)| NonZeroU64::new(*wid).map(WidgetId::from_raw))
            .collect();
    }

    /// The connected solve's per-widget absolute rects (parent-relative
    /// taffy locations accumulated from the root) — Producer B's
    /// geometry the comparator diffs against the authoritative bounds.
    fn absolute_rects(&self) -> HashMap<WidgetId, Rect> {
        self.rects.clone()
    }

    /// Sorted `(widget raw id, node raw id)` snapshot — the stability
    /// observable (refreshed by `reconcile`).
    fn mapping_snapshot(&self) -> Vec<(u64, openapp_widget::RootNodeKey)> {
        self.mapping.clone()
    }

    /// Total live node count in the connected shadow tree — the
    /// completeness observable.
    fn total_node_count(&self) -> usize {
        self.node_count
    }

    /// Whether the given widget currently has a shadow node — the
    /// removal observable.
    fn contains_node(&self, id: WidgetId) -> bool {
        self.present.contains(&id)
    }

    /// NEGATIVE-CONTROL hook — now drives a REAL production style
    /// mutation (`Runtime::corrupt_shadow_style_for_test`). Overwrites
    /// one live shadow node's style so the next `solve` diverges; the
    /// comparator MUST see it.
    fn corrupt_shadow_style_for_test(
        &mut self,
        runtime: &mut Runtime,
        id: WidgetId,
        style: taffy::Style,
    ) {
        runtime.corrupt_shadow_style_for_test(id, style);
    }
}

// ── The comparator ────────────────────────────────────────────────────

#[derive(Debug)]
#[allow(dead_code)] // fields exist for the {:#?} failure dump
struct Divergence {
    widget: u64,
    committed: Rect,
    shadow: Option<Rect>,
    max_drift_px: f32,
}

/// Per-widget shadow-vs-committed compare over the FULL committed
/// bounds map (Producer A, real production `Runtime::layout` output).
/// Empty report == parity. A committed widget with NO shadow node is a
/// divergence (infinite drift), so a reconciler that silently drops
/// subtrees cannot pass by omission.
fn parity_report(runtime: &Runtime, shadow: &ShadowGraph, tolerance: f32) -> Vec<Divergence> {
    let shadow_rects = shadow.absolute_rects();
    let mut committed: Vec<(WidgetId, Rect)> = runtime.bounds_snapshot_for_test();
    committed.sort_by_key(|(wid, _)| wid.raw().get());
    let mut report = Vec::new();
    for (wid, rect) in committed {
        match shadow_rects.get(&wid) {
            None => report.push(Divergence {
                widget: wid.raw().get(),
                committed: rect,
                shadow: None,
                max_drift_px: f32::INFINITY,
            }),
            Some(s) => {
                let drift = (rect.origin.x - s.origin.x)
                    .abs()
                    .max((rect.origin.y - s.origin.y).abs())
                    .max((rect.size.width - s.size.width).abs())
                    .max((rect.size.height - s.size.height).abs());
                if drift > tolerance {
                    report.push(Divergence {
                        widget: wid.raw().get(),
                        committed: rect,
                        shadow: Some(*s),
                        max_drift_px: drift,
                    });
                }
            }
        }
    }
    report
}

// ── Shared setup ──────────────────────────────────────────────────────

struct CorpusIds {
    root: WidgetId,
    row: WidgetId,
    /// LeafA's real arena id. Kept to document the corpus's full id set
    /// (`Column[Row[LeafA, LeafB], LeafC]`); no observable reads it
    /// directly now that the shadow styles are captured from the live
    /// tree in production (Producer B re-pointed, P4.15.5) — the
    /// negative control drives LeafB, the root, the Row, and LeafC.
    #[allow(dead_code)]
    leaf_a: WidgetId,
    leaf_b: WidgetId,
    leaf_c: WidgetId,
}

/// Build the corpus, run ONE real production layout pass, discover the
/// REAL arena ids, and stand up the shadow graph. Must be called
/// inside an active `SignalScope::run`.
fn setup(window_raw: u64) -> (Runtime, ShadowGraph, CorpusIds) {
    let mut runtime = Runtime::new(WindowId::from_raw(
        NonZeroU64::new(window_raw).expect("non-zero window id"),
    ));
    let built = runtime.scope_run(build_corpus);
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(built));
    runtime.set_root(root_id);
    runtime.layout(viewport());

    let col_kids = children_of(&runtime, root_id);
    assert_eq!(
        col_kids.len(),
        2,
        "fixture sanity: Column has [Row, LeafC] (got {col_kids:?})"
    );
    let row_id = col_kids[0];
    let leaf_c = col_kids[1];
    let row_kids = children_of(&runtime, row_id);
    assert_eq!(
        row_kids.len(),
        2,
        "fixture sanity: Row has [LeafA, LeafB] (got {row_kids:?})"
    );
    let ids = CorpusIds {
        root: root_id,
        row: row_id,
        leaf_a: row_kids[0],
        leaf_b: row_kids[1],
        leaf_c,
    };

    // Producer B re-pointed at production (P4.15.5): the connected
    // shadow tree + its styles now live on `Runtime` — the reconciler
    // captures each widget's genuine `taffy::Style` from the live
    // authoritative tree this `layout()` pass just populated (the
    // capture-from-bridge source the ADR §(a) ratifies) and applies the
    // size-unpin rule. No test-local style map is built here.
    let shadow = ShadowGraph::new();
    (runtime, shadow, ids)
}

/// Independent closed-form anchor on Producer A (two rects), so a
/// SHARED wrong-in-the-same-way failure mode (shadow styles authored
/// to mirror a wrong production solve) cannot keep parity vacuously
/// empty. Full-corpus oracles live in the `inv_p413_layout_*` suite;
/// two anchors suffice here.
fn assert_committed_anchor(runtime: &Runtime, ids: &CorpusIds) {
    let committed: HashMap<WidgetId, Rect> =
        runtime.bounds_snapshot_for_test().into_iter().collect();
    let row = committed[&ids.row];
    let leaf_c = committed[&ids.leaf_c];
    // Row: shrink-wraps to (4+40+6+50+4) × (max(30,20)+8) at the
    // Column's content-box origin (10,10).
    for (got, want, what) in [
        (row.origin.x, 10.0, "row.x"),
        (row.origin.y, 10.0, "row.y"),
        (row.size.width, 104.0, "row.w"),
        (row.size.height, 38.0, "row.h"),
        (leaf_c.origin.x, 10.0, "leaf_c.x"),
        (leaf_c.origin.y, 56.0, "leaf_c.y"),
        (leaf_c.size.width, 60.0, "leaf_c.w"),
        (leaf_c.size.height, 25.0, "leaf_c.h"),
    ] {
        assert!(
            (got - want).abs() <= TOLERANCE_PX,
            "closed-form anchor on the PRODUCTION committed bounds: {what} \
             expected {want}, got {got} (row={row:?}, leaf_c={leaf_c:?})"
        );
    }
}

// ── Observable 1 + 2 (stability half) ─────────────────────────────────

#[test]
fn shadow_parity_report_empty_on_fixed_leaf_corpus_and_stable_across_passes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, mut shadow, ids) = setup(1);
            assert_committed_anchor(&runtime, &ids);

            // Pass 1: reconcile + one connected solve + compare.
            shadow.reconcile(&mut runtime, viewport());
            shadow.solve(&mut runtime, viewport());
            let report = parity_report(&runtime, &shadow, TOLERANCE_PX);
            assert!(
                report.is_empty(),
                "shadow-parity harness: the connected real-id-keyed shadow \
                 solve must match the old driver's committed WidgetBounds on \
                 the fixed-leaf corpus within {TOLERANCE_PX}px, but \
                 {n} widget(s) diverge:\n{report:#?}\n\
                 (Producer A = Runtime::layout / compute_flex_inner per-\
                 container solves, layout_ctx.rs:423; Producer B = one \
                 compute_layout_with_measure on the connected shadow root \
                 with the layout_ctx.rs:436-439 size pin stripped.)",
                n = report.len(),
            );

            // Tree completeness: one shadow node per bounds-committed
            // widget (5 = Column + Row + 3 leaves) — the property
            // Defect B (flex_helper.rs synthetic ids) breaks in the
            // production sidecar, pinned RED by
            // redx_p415_real-widgetid-node-keying.rs.
            let committed_n = runtime.bounds_snapshot_for_test().len();
            assert_eq!(committed_n, 5, "fixture sanity: 5 widgets committed");
            assert_eq!(
                shadow.total_node_count(),
                committed_n,
                "connected shadow graph holds exactly one node per \
                 bounds-committed widget"
            );

            // Pass 2 over the unchanged tree: ids + count stable,
            // parity still empty.
            let map1 = shadow.mapping_snapshot();
            let count1 = shadow.total_node_count();
            runtime.layout(viewport());
            shadow.reconcile(&mut runtime, viewport());
            assert_eq!(
                map1,
                shadow.mapping_snapshot(),
                "(WidgetId -> shadow NodeId) mapping must be identical \
                 across two reconcile passes over an unchanged tree"
            );
            assert_eq!(
                count1,
                shadow.total_node_count(),
                "shadow node count must be stable across passes (no \
                 per-pass minting)"
            );
            shadow.solve(&mut runtime, viewport());
            let report2 = parity_report(&runtime, &shadow, TOLERANCE_PX);
            assert!(
                report2.is_empty(),
                "pass-2 parity must hold (steady-state, reuse-arm \
                 reconcile):\n{report2:#?}"
            );
        });
    });
}

// ── Observable 2 (removal half) ───────────────────────────────────────

#[test]
fn widget_removal_frees_shadow_node_and_parity_holds() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, mut shadow, ids) = setup(2);
            shadow.reconcile(&mut runtime, viewport());
            shadow.solve(&mut runtime, viewport());
            assert!(
                parity_report(&runtime, &shadow, TOLERANCE_PX).is_empty(),
                "precondition: parity empty before removal"
            );
            let count_before = shadow.total_node_count();
            let survivors_before: Vec<(u64, openapp_widget::RootNodeKey)> = shadow
                .mapping_snapshot()
                .into_iter()
                .filter(|(wid, _)| *wid != ids.leaf_c.raw().get())
                .collect();

            // REAL removal path: deferred-drop queue + drain (the
            // production teardown — arena slot drop, parent
            // forget_child prune via arena.rs:1136).
            runtime.remove_widget(ids.leaf_c);
            runtime.drain_drop_queue_for_test_support();
            assert!(
                runtime.arena().get(ids.leaf_c).is_none(),
                "post-drain: LeafC gone from the arena"
            );
            runtime.layout(viewport());
            assert!(
                !runtime
                    .bounds_snapshot_for_test()
                    .iter()
                    .any(|(wid, _)| *wid == ids.leaf_c),
                "post-removal layout must not commit bounds for LeafC"
            );

            shadow.reconcile(&mut runtime, viewport());
            assert!(
                !shadow.contains_node(ids.leaf_c),
                "removed widget's shadow node must be freed from the \
                 (WidgetId -> NodeId) mapping"
            );
            assert_eq!(
                shadow.total_node_count(),
                count_before - 1,
                "shadow node slab must shrink by exactly the removed \
                 widget (no leak, no over-free)"
            );
            assert_eq!(
                survivors_before,
                shadow.mapping_snapshot(),
                "survivors' shadow NodeIds must be untouched by the removal"
            );

            shadow.solve(&mut runtime, viewport());
            let report = parity_report(&runtime, &shadow, TOLERANCE_PX);
            assert!(
                report.is_empty(),
                "post-removal parity must hold on the surviving \
                 4-widget tree:\n{report:#?}"
            );
        });
    });
}

// ── Observable 3 (negative control — mutation resistance) ────────────

#[test]
fn negative_control_corrupted_shadow_style_makes_report_nonempty() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, mut shadow, ids) = setup(3);
            shadow.reconcile(&mut runtime, viewport());
            shadow.solve(&mut runtime, viewport());
            assert!(
                parity_report(&runtime, &shadow, TOLERANCE_PX).is_empty(),
                "precondition: parity empty before corruption"
            );

            // Channel 1 — leaf SIZE corruption: LeafB widened by 37px.
            shadow.corrupt_shadow_style_for_test(
                &mut runtime,
                ids.leaf_b,
                shadow_fixed_leaf_style(LEAF_B.0 + 37.0, LEAF_B.1),
            );
            shadow.solve(&mut runtime, viewport());
            let r = parity_report(&runtime, &shadow, TOLERANCE_PX);
            assert!(
                !r.is_empty(),
                "comparator must detect a divergent shadow solve (size \
                 channel): corrupting LeafB's shadow width by +37px left \
                 the report EMPTY — the harness cannot gate anything"
            );
            assert!(
                r.iter().any(|d| d.widget == ids.leaf_b.raw().get()),
                "report must LOCALIZE the corrupted widget (LeafB id {}); \
                 got:\n{r:#?}",
                ids.leaf_b.raw().get(),
            );

            // Heal: detection must be style-driven, not incidental.
            shadow.corrupt_shadow_style_for_test(
                &mut runtime,
                ids.leaf_b,
                shadow_fixed_leaf_style(LEAF_B.0, LEAF_B.1),
            );
            shadow.solve(&mut runtime, viewport());
            assert!(
                parity_report(&runtime, &shadow, TOLERANCE_PX).is_empty(),
                "healing the corrupted style must restore the EMPTY report"
            );

            // Channel 2 — container PADDING corruption (pure position
            // divergence: children of the root shift by -10px while
            // every size is unchanged). Root keeps its viewport pin —
            // reconcile re-applies it.
            shadow.corrupt_shadow_style_for_test(&mut runtime, ids.root, {
                let mut s = shadow_flex_container_style(taffy::FlexDirection::Column, COL_GAP, 0.0);
                s.size = taffy::Size {
                    width: taffy::Dimension::length(VIEWPORT_W),
                    height: taffy::Dimension::length(VIEWPORT_H),
                };
                s
            });
            shadow.solve(&mut runtime, viewport());
            let r2 = parity_report(&runtime, &shadow, TOLERANCE_PX);
            assert!(
                r2.iter().any(|d| d.widget == ids.row.raw().get())
                    && r2.iter().any(|d| d.widget == ids.leaf_c.raw().get()),
                "comparator must detect POSITION-only divergence: zeroing \
                 the shadow Column's padding shifts Row + LeafC by 10px \
                 with all sizes unchanged, so a comparator that only \
                 checks sizes false-passes here; got:\n{r2:#?}"
            );

            // Full heal closes the loop.
            shadow.reconcile(&mut runtime, viewport());
            shadow.solve(&mut runtime, viewport());
            assert!(
                parity_report(&runtime, &shadow, TOLERANCE_PX).is_empty(),
                "reconcile (style re-stamp) + solve must restore parity"
            );
        });
    });
}
