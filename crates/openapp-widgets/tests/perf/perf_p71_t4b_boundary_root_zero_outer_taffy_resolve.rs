//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 7.1 / Entry T4 (First-class `LayoutBoundary`),
//! mechanism (b) — the boundary as its OWN taffy root (full ancestor-solve
//! isolation). AUTHORED BY p7-1-32 AT EXECUTION (`is_red = true`).
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase7.1 p7-1-32** (T4 mechanism (b): the
//! boundary subtree is solved as its own detached `compute_layout_with_measure`
//! root, minted INTERNALLY by the shadow tree; the boundary's OWN node stays an
//! outer child pinned to a fixed `Length×Length` proxy box; interior absolute
//! rects are re-homed from the boundary's committed origin). Mechanism (a) —
//! p7-1-30's arena-side cascade stop — is ALREADY landed and is NOT what this
//! witness gates; the three T4 witnesses gate (a). This gates the RESIDUAL (a)
//! cannot close: the ancestor TAFFY re-solve above the boundary.
//!
//! Registry: docs/build/phase7.1/INDEX.md (RED-test registry, Entry T4 row,
//! p7-1-32). Entries source: docs/build/phase7.1/ENTRIES.md §"T4 — First-class
//! `LayoutBoundary`".
//!
//! ═══════════════════════════════════════════════════════════════════════
//! WHY THIS IS RED TODAY (the residual (a) leaves, re-derived on the landed
//! tree — line numbers drift; the mechanism, not the digits, is load-bearing)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! Under mechanism (a) alone, an interior `LayoutAffecting` edit inside a
//! `layout_boundary()` container leaves the boundary node still a plain taffy
//! CHILD of its parent in the connected shadow tree
//! (`crates/openapp-widget/src/shadow.rs`, the connected `(id, kids)`
//! child-wiring loop). The dirtied interior leaf's shadow node is a DESCENDANT
//! of the boundary node, so the reconcile's change-guarded `set_node_context`
//! re-stamp of the interior leaf `mark_dirty`s the interior's taffy node — and
//! **taffy 0.7.7 propagates `mark_dirty` RECURSIVELY up to the taffy root**
//! (`shadow.rs`, the typing-perf `set_style`/`set_node_context` guard comment:
//! *"`mark_dirty` propagates RECURSIVELY up to the root"*). So every ancestor
//! taffy cache above the boundary — INCLUDING the window root and the boundary's
//! own flex-line parent — is invalidated, and the window-root
//! `compute_layout_with_measure` re-solves the outer tree.
//!
//! Empirically (scratch probe, since removed): with an OUTER-tree
//! WIDTH-DEPENDENT measure-leaf that is a flex sibling of the boundary in a
//! `Row`, an interior-only edit re-invokes that OUTER sibling's SOLVE-TIME
//! measure closure ~6 times today — because the Row re-lays-out (its boundary
//! child is taffy-marked) and taffy re-probes the width-dependent sibling at the
//! row's proposed widths. THAT non-zero count is this witness's load-bearing RED.
//! On the pre-(b) tree this holds for EVERY interior edit (there is no split), so
//! the warm-up edit below re-solves the outer tree too — the measured edit's
//! outer count is still non-zero.
//!
//! **The one-pass-lagged bootstrap (why a WARM-UP edit precedes the measured
//! edit).** The (b) split is a ONE-PASS-LAGGED bootstrap (the card's
//! §Design-point): pass 1 records the boundary's solved size, and the split's
//! structural setup (detach the boundary's children under the internal inner
//! root + pin the fixed proxy) engages on the NEXT pass that actually SOLVES.
//! A pure settle frame is elided by the P4.15.15 nothing-dirty skip gate, so the
//! split first engages on the first real interior edit — whose OWN pass pays the
//! ONE-TIME split-setup cost (the outer detach `set_children` marks the outer
//! tree once). That one-time transition is NOT the recurring per-keystroke cost
//! the mandate ("O(dirty spine) per keystroke") targets. So this witness drives
//! a WARM-UP interior edit to engage the split, then MEASURES a SUBSEQUENT
//! interior edit against the already-engaged split — the steady-state
//! per-keystroke isolation. On the pre-(b) tree the warm-up buys nothing (there
//! is no split), so the measured edit's outer count is the same non-zero RED.
//!
//! A width-dependent leaf is essential: a fixed-size sibling's taffy cache stays
//! valid across a same-available-space re-solve (taffy cache-hits it and never
//! calls its closure), so a fixed sibling reads ZERO under (a) too — it is not a
//! valid RED (this is exactly the caveat the sibling
//! `behav_p71_layout_boundary_cascade_stops_at_root.rs` companion documents).
//! The width dependency forces taffy to re-probe the sibling on every re-solve
//! of its line, so the sibling's closure count is a faithful proxy for "did the
//! ancestor taffy re-solve run".
//!
//! ═══════════════════════════════════════════════════════════════════════
//! WHAT GREENS IT (the planned production mechanism — greenability trace)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! T4-b (p7-1-32), mirroring the `scroll_content_roots` precedent:
//!   1. Pre-scan `layout_boundary()` containers with a prior solved size; mint
//!      an INTERNAL inner-root `taffy::NodeId` per boundary and re-parent the
//!      boundary's children's taffy nodes under it.
//!   2. Detach: filter the boundary's child nodes out of the boundary's OWN
//!      taffy children (the boundary node keeps its outer edge to its parent).
//!   3. Pin the boundary's own node to a fixed `Length×Length` proxy = its
//!      last-committed solved size (unchanged on an interior-only edit).
//!   4. Solve each inner root separately at the boundary's resolved box.
//!   5. Re-home the interior absolute rects from the boundary's committed origin.
//!
//! Under (b), an interior edit re-stamps the interior leaf's closure, which now
//! marks the DETACHED inner root (the leaf's taffy node lives under it) — the
//! mark propagates only up to the inner root and STOPS (the inner root is
//! parentless in the outer tree). The boundary's own proxy node is UNCHANGED
//! (its fixed size did not change) so its change-guarded `set_style`/
//! `set_node_context` are no-ops → the boundary node is not `mark_dirty`'d → its
//! flex-line parent + the window root keep valid caches → the window-root solve
//! CACHE-HITS the whole outer tree → the OUTER width-dependent sibling's closure
//! is NOT re-invoked → its `Cell` records ZERO (the load-bearing GREEN). The
//! interior is re-measured in the SEPARATE inner-root solve (the edit landed —
//! the interior spy stays > 0, non-vacuity).
//!
//! ═══════════════════════════════════════════════════════════════════════
//! AP#18 REVERT-REPLAY NOTE
//! ═══════════════════════════════════════════════════════════════════════
//!
//! When T4-b lands, the load-bearing assertion (outer width-dep sibling's
//! solve-closure `Cell` == 0 after an interior-only edit) flips GREEN.
//! REVERTING the boundary-root split — restoring the boundary to an ordinary
//! outer child so its children re-attach under it and the interior leaf is again
//! an outer-tree descendant — re-attaches the interior's `mark_dirty` recursion
//! through the boundary to the outer root → the window-root solve re-invokes the
//! outer sibling's closure → the `Cell` is > 0 → this witness re-REDs. The
//! interior non-vacuity + the boundary-size-change legs are wiring-independent of
//! the split (they hold before AND after), keeping the gate honest.
//!
//! ═══════════════════════════════════════════════════════════════════════
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken or invert its
//! assertions (do NOT relax the strict `== 0` outer-spy zero; do NOT drop the
//! interior non-vacuity or the boundary-size-change leg). Per
//! docs/build/WORKFLOW_PLANNING_GUIDE.md ("RED tests on main are the point"), it
//! is an executable acceptance gate that STAYS RED until the T4-b production
//! wiring lands, and is greened ONLY by that wiring. Registry pointer:
//! docs/build/phase7.1/INDEX.md.
//! ═══════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena};
use openapp_widgets::{Column, Row};

// ── Singleton main-thread worker (Runtime + SignalRuntime are !Send and
//    thread-affine; the same idiom every sibling behavioral witness uses). ──

use openapp_widgets_testkit::on_main;

// ── OUTER-tree WIDTH-DEPENDENT spy leaf. Its measure closure READS the proposed
//    width, so taffy MUST re-probe it whenever its flex line re-lays-out — the
//    faithful "did the ancestor taffy re-solve run" proxy. A fixed-size sibling
//    would be cache-hit (0 under (a) too), so it would be an invalid RED. ─────
struct WidthDepSpy {
    /// Bumped once per SOLVE-time measure-closure invocation (real spy `Cell`).
    calls: Rc<Cell<usize>>,
}

impl Renderable for WidthDepSpy {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for WidthDepSpy {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "WidthDepSpy"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let calls = Rc::clone(&self.calls);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let proposed = input.width;
            let size = {
                {
                    // READ the proposed width so taffy must re-probe on every re-solve
                    // of the line (the width dependency is what makes this a valid RED).
                    let w = proposed.unwrap_or(40.0).min(40.0);
                    calls.set(calls.get() + 1);
                    Size {
                        width: w,
                        height: 30.0,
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

// ── INTERIOR spy leaf (INSIDE the boundary), the dirtied content leaf. Its
//    measure closure reads a `LayoutAffecting` signal so `sig.set` takes the
//    LayoutAffecting arm. Bumps its own `Cell` per solve-time invocation
//    (non-vacuity: the interior DID re-solve — the edit landed). ─────────────
struct InteriorSpy {
    sig: Signal<u32>,
    calls: Rc<Cell<usize>>,
}
/// The interior leaf's content height = `20 + sig*10`, so EVERY distinct `sig`
/// value is a distinct size (a genuine size-changing edit) — needed because the
/// witness drives two DIFFERENT edits (a split-warm-up edit + the measured
/// edit) and both must actually reflow.
fn interior_height(sig: u32) -> f32 {
    20.0 + (sig as f32) * 10.0
}
impl Renderable for InteriorSpy {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InteriorSpy {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InteriorSpy"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let sig = self.sig.clone();
        let calls = Rc::clone(&self.calls);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                {
                    calls.set(calls.get() + 1);
                    Size {
                        width: 50.0,
                        height: interior_height(sig.get()),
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

// ── The BOUNDARY: a FIXED-size flex `Column` container declaring itself a
//    `layout_boundary()`. Its OWN box is pinned to a definite `Px×Px` via
//    `layout_style()` (so an interior edit does NOT change the boundary's own
//    size — a TRUE interior-only edit, the WHERE-not-WHAT the (b) split relies
//    on, and the (4b) proxy the outer solve sees), while it flex-lays-out its
//    child along the main axis with `align_items: Start` (NOT stretch), so the
//    interior child is CONTENT-sized on the main axis and its committed height
//    genuinely tracks the edit (the interior still reflows). It wraps the
//    interior leaf as its only child. ────────────────────────────────────────
struct FixedBoundary {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    w: f32,
    h: f32,
}
impl Renderable for FixedBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedBoundary {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedBoundary"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // A flex `Column` — its child lays out along the main axis, content-
        // sized (`align_items: Start`, no main-axis stretch), so the interior's
        // committed height tracks the edit.
        Some(
            TaffyStyleContribution::flex(openapp_widget::FlexDirection::Column)
                .with_align(openapp_widget::AlignItems::Start),
        )
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        // Pin the boundary's OWN box to a definite `Px×Px`, so an interior edit
        // leaves its own size unchanged (the interior-only invariant).
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(self.w))
            .with_height(openapp_widget::Dimension::Px(self.h))
    }
    fn layout_boundary(&self) -> bool {
        true
    }
}

/// `Send` report carried back from the worker.
#[derive(Debug)]
struct Report {
    /// LOAD-BEARING (RED on the landed tree): the OUTER width-dependent
    /// sibling's SOLVE-time closure invocations across the interior-only edit
    /// frame. Must be 0 under (b) (window-root/row solve cache-hit); > 0 today.
    outer_solve_calls_interior_edit: usize,
    /// Non-vacuity: the interior spy's solve-time invocations across the same
    /// frame. Must be > 0 (the edit landed — the interior genuinely re-solved).
    interior_solve_calls_interior_edit: usize,
    /// Safe-by-default: the OUTER sibling's solve-time invocations across a
    /// GENUINE resize (a viewport change that re-sizes the boundary's own box).
    /// Must be > 0 (a real resize DOES re-solve the outer tree — proving the
    /// interior-edit zero is real isolation, not a frozen tree).
    outer_solve_calls_resize: usize,
    /// Fixture premise: the boundary's own committed box is UNCHANGED across the
    /// interior-only edit (so it is a true interior-only edit, not a resize).
    boundary_rect_before: Option<Rect>,
    boundary_rect_after_interior: Option<Rect>,
    /// Fixture premise: the interior leaf's committed height CHANGED across the
    /// interior edit (the reflow reached its bounds — the re-home walk works).
    interior_h_before: Option<f32>,
    interior_h_after: Option<f32>,
}

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 800.0,
};
const VIEWPORT_LARGER: Size = Size {
    width: 700.0,
    height: 1200.0,
};

fn run_scenario() -> Report {
    let scope = SignalScope::new();
    scope.run(|| {
        let interior_sig = Signal::new(0u32);
        let interior_calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        let outer_calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));

        let interior = InteriorSpy {
            sig: interior_sig.clone(),
            calls: Rc::clone(&interior_calls),
        };
        // Fixed 200×200 boundary → its own box is invariant under interior edits.
        let boundary = FixedBoundary {
            inline: vec![Box::new(interior)],
            ids: Vec::new(),
            w: 200.0,
            h: 200.0,
        };
        // The OUTER width-dependent sibling shares a Row with the boundary, so
        // its taffy line is exactly what a boundary `mark_dirty` re-solves under
        // (a) and cache-hits under (b).
        let outer = WidthDepSpy {
            calls: Rc::clone(&outer_calls),
        };
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7104_00b2).unwrap()));
        // sizing-ssot-32: anchor the scaffold Row's cross-axis to Start
        // explicitly. Under the S3 bare-`Row::new()` cross-default flip
        // (Start → Stretch), the outer WidthDepSpy sibling's cross (height)
        // would be stretched to the row's height (the fixed 200 boundary),
        // giving it a definite cross extent that taffy caches — so a genuine
        // viewport resize no longer re-probes its width-dependent measure
        // closure (the safe-by-default `outer_solve_calls_resize > 0` leg reads
        // 0, a frozen-tree false signal). This perf witness measures ancestor
        // taffy re-solve behavior and depends on the outer sibling staying a
        // cross-intrinsic measure leaf, so it opts out of the flip with the
        // sanctioned explicit `.align(Start)`. Assertions UNCHANGED — this
        // restores the byte-identical pre-flip measured counts (outer==0 on the
        // interior edit, outer>0 on the resize).
        let row = runtime.scope_run(|| {
            Row::new()
                .align(AlignItems::Start)
                .child(boundary)
                .child(outer)
        });
        let root_col = runtime.scope_run(|| Column::new().child(row));

        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root_col));
        runtime.set_root(root_id);

        // Resolve ids by declaration order.
        let mut root_kids = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root Column in arena")
            .children(&mut root_kids);
        let row_id = root_kids[0];
        let mut row_kids = Vec::new();
        runtime
            .arena()
            .get(row_id)
            .expect("Row in arena")
            .children(&mut row_kids);
        assert_eq!(
            row_kids.len(),
            2,
            "fixture sanity: Row has boundary + outer sibling"
        );
        let boundary_id = row_kids[0];
        assert_eq!(
            runtime.arena().get(boundary_id).unwrap().type_name(),
            "FixedBoundary",
            "fixture sanity: Row child[0] is the FixedBoundary"
        );
        let mut b_kids = Vec::new();
        runtime
            .arena()
            .get(boundary_id)
            .expect("boundary in arena")
            .children(&mut b_kids);
        assert_eq!(
            b_kids.len(),
            1,
            "fixture sanity: boundary has exactly the 1 interior leaf"
        );
        let interior_id = b_kids[0];

        // ── Pass 1: full solve + paint (registers the LayoutAffecting edge,
        //    populates committed bounds + the boundary's solved size, clears
        //    every DirtyBits). ────────────────────────────────────────────────
        runtime.layout(VIEWPORT);
        {
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }

        // Setup sanity: the interior leaf registered its LayoutAffecting edge
        // (else the edit would not take the LayoutAffecting arm).
        assert_eq!(
            openapp_signals::SignalRuntime::widget_subscription_count(interior_id),
            1,
            "HARNESS PREMISE: the interior content-leaf must register exactly one \
             (leaf, sig, LayoutAffecting) edge from its measure closure."
        );

        // ── WARM-UP interior edit: ENGAGE the (b) split ─────────────────────
        // The split is a ONE-PASS-LAGGED bootstrap (the card's §Design-point):
        // pass 1 records the boundary's solved size, and the split's structural
        // setup (detach the boundary's children under the internal inner root +
        // pin the fixed proxy) engages on the NEXT pass that actually solves. A
        // pure SETTLE frame is elided by the P4.15.15 nothing-dirty skip gate
        // (no widget is dirty ⇒ no reconcile/solve ⇒ no split engagement), so we
        // engage the split with a real (warm-up) interior edit here. This
        // warm-up's OWN pass pays the ONE-TIME split-setup cost (the outer
        // detach `set_children` marks the outer tree once); it is DELIBERATELY
        // NOT measured. The MEASURED edit below is a subsequent interior edit,
        // against the already-engaged split — the steady-state per-keystroke
        // isolation the mandate ("O(dirty spine) per keystroke") targets. The
        // interior-still-reflows + boundary-unchanged premises are asserted
        // against the MEASURED edit, and the resize leg proves the isolation is
        // real (not a frozen tree).
        interior_sig.set(1u32);
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);
        {
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }

        let boundary_rect_before = runtime.bounds_for_test_support().get(boundary_id);
        let interior_h_before = runtime
            .bounds_for_test_support()
            .get(interior_id)
            .map(|r| r.size.height);

        // ── The MEASURED interior-only edit (split already engaged) ─────────
        // A size-changing LayoutAffecting write on the interior leaf (a DISTINCT
        // value from the warm-up, so it is a genuine reflow). The boundary is
        // fixed 200×200, so its OWN box does NOT change (true interior-only
        // edit); the interior grows inside the fixed box.
        interior_sig.set(2u32);
        let _ = runtime.flush_signals();

        let outer_before = outer_calls.get();
        let interior_before = interior_calls.get();
        runtime.layout(VIEWPORT);
        let outer_solve_calls_interior_edit = outer_calls.get() - outer_before;
        let interior_solve_calls_interior_edit = interior_calls.get() - interior_before;

        let boundary_rect_after_interior = runtime.bounds_for_test_support().get(boundary_id);
        let interior_h_after = runtime
            .bounds_for_test_support()
            .get(interior_id)
            .map(|r| r.size.height);

        // ── Settle, then a GENUINE resize (safe-by-default): a viewport change
        //    re-sizes the boundary's own box → the outer tree MUST re-solve →
        //    the outer width-dep sibling's closure re-fires. Proves the
        //    interior-edit zero is real isolation, not a frozen tree. ──────────
        {
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }
        let outer_before_resize = outer_calls.get();
        runtime.layout(VIEWPORT_LARGER);
        let outer_solve_calls_resize = outer_calls.get() - outer_before_resize;

        Report {
            outer_solve_calls_interior_edit,
            interior_solve_calls_interior_edit,
            outer_solve_calls_resize,
            boundary_rect_before,
            boundary_rect_after_interior,
            interior_h_before,
            interior_h_after,
        }
    })
}

/// **The load-bearing witness.** After an interior-only `LayoutAffecting` edit
/// inside a `layout_boundary()` container, the OUTER-tree width-dependent
/// sibling's SOLVE-time measure closure must NOT be re-invoked (the boundary is
/// solved as its own detached taffy root, so no `mark_dirty` reaches the outer
/// tree → the window-root solve cache-hits → the outer sibling is not
/// re-probed). RED today: the boundary is an outer taffy child, its interior's
/// `mark_dirty` recurses to the outer root, the outer solve re-probes the
/// sibling.
#[test]
fn boundary_root_zero_outer_taffy_resolve_on_interior_edit() {
    let report = on_main(run_scenario);

    // ── NON-VACUITY: the interior genuinely re-solved (the edit landed). A
    //    mechanism that satisfied the load-bearing zero by freezing the whole
    //    tree must NOT pass. ──────────────────────────────────────────────────
    assert!(
        report.interior_solve_calls_interior_edit > 0,
        "NON-VACUITY BROKEN: the interior leaf's measure closure was NOT invoked \
         at solve time after the interior edit — the edit never landed / the \
         interior did not re-solve, so the outer zero below is vacuous. Under (b) \
         the interior is re-solved in the DETACHED inner-root solve; it MUST stay \
         > 0. full report: {report:#?}"
    );

    // ── MUST-STAY-TRUE fixture premise: the boundary's OWN box did NOT change
    //    across the interior edit (a true interior-only edit, not a resize). ──
    assert!(
        report.boundary_rect_before.is_some() && report.boundary_rect_after_interior.is_some(),
        "HARNESS PREMISE: the boundary must have committed bounds in both passes. \
         full report: {report:#?}"
    );
    assert_eq!(
        report.boundary_rect_before, report.boundary_rect_after_interior,
        "HARNESS PREMISE BROKEN: the boundary's OWN committed box changed across \
         the interior edit ({:?} → {:?}) — then this is not an interior-ONLY edit \
         and the outer zero would not isolate (b) from a genuine resize. The \
         FixedBoundary must absorb the interior growth. full report: {report:#?}",
        report.boundary_rect_before, report.boundary_rect_after_interior,
    );

    // ── MUST-STAY-TRUE: the interior still reflows (the re-home walk (4d)
    //    commits the interior's new bounds). Safe-by-default — the boundary is
    //    an optimization hint, never a freeze. ──────────────────────────────
    assert!(
        report.interior_h_before.is_some() && report.interior_h_after.is_some(),
        "HARNESS PREMISE: the interior leaf must have committed bounds in both \
         passes. full report: {report:#?}"
    );
    assert_ne!(
        report.interior_h_before, report.interior_h_after,
        "SAFE-BY-DEFAULT VIOLATION: the size-changing interior edit did NOT reach \
         the interior's committed height (before={:?} after={:?}). The (b) split \
         must re-home the interior's absolute rects from the detached inner solve \
         — a boundary root that drops the interior's bounds froze its content. \
         full report: {report:#?}",
        report.interior_h_before, report.interior_h_after,
    );

    // ── SAFE-BY-DEFAULT non-vacuity: a GENUINE resize DOES re-solve the outer
    //    tree (the outer sibling's closure re-fires). Proves the interior-edit
    //    zero is real isolation, not a frozen tree. ─────────────────────────
    assert!(
        report.outer_solve_calls_resize > 0,
        "SAFE-BY-DEFAULT BROKEN: a genuine viewport resize did NOT re-invoke the \
         OUTER sibling's measure closure ({} times) — the (b) split must NOT \
         freeze the outer tree; a boundary-size change reflows both sides exactly \
         as today. If this is 0, the split froze the outer tree and the \
         interior-edit zero below is a frozen-tree artifact, not isolation. \
         full report: {report:#?}",
        report.outer_solve_calls_resize,
    );

    // ── LOAD-BEARING (RED on the landed tree): the OUTER width-dependent
    //    sibling's solve-time closure was NOT re-invoked on the interior-only
    //    edit. RED today (the boundary is an outer taffy child → its interior's
    //    `mark_dirty` recurses to the outer root → the outer solve re-probes the
    //    sibling ~6 times). Greens on T4-b (the boundary-root split → the outer
    //    caches stay valid → the outer sibling is not re-probed). ────────────
    assert_eq!(
        report.outer_solve_calls_interior_edit, 0,
        "T4-b ANCESTOR-TAFFY-RESOLVE VIOLATION: an interior-ONLY LayoutAffecting \
         edit inside a `layout_boundary()` container re-invoked the OUTER-tree \
         width-dependent sibling's SOLVE-time measure closure {} time(s) — it \
         must be 0. The ancestor TAFFY re-solve above the boundary must be \
         ELIMINATED: the boundary's interior is solved as its OWN detached taffy \
         root so an interior `mark_dirty` never reaches the outer tree, and the \
         boundary's own node is a fixed proxy the outer solve cache-hits. Under \
         mechanism (a) alone the boundary is an outer taffy child and its \
         interior's `mark_dirty` recurses to the outer root (shadow.rs — the \
         `set_node_context`/`set_style` `mark_dirty`-propagates-to-root guard), \
         so the outer solve re-probes this sibling. Do NOT weaken to a non-zero \
         bound; do NOT `#[ignore]`; green it only by landing the T4-b \
         boundary-root split. AP#18: reverting the split re-REDs this assertion. \
         full report: {report:#?}",
        report.outer_solve_calls_interior_edit,
    );
}
