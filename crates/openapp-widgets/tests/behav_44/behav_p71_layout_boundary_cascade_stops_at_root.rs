//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 7.1 / Entry T4 (First-class `LayoutBoundary`),
//! mechanism (a) — arena-side cascade stop.
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase7.1 p7-1-30** (First-class
//! `LayoutBoundary`, mechanism (a): the `Widget::layout_boundary()` trait
//! method + the boundary-stop branch in `ancestor_walk_for_layout`). Mechanism
//! (b) (taffy boundary-root — eliminating the ancestor taffy re-solve) is a
//! split-out follow-on card and is NOT what this witness gates; see the
//! "companion / not-the-RED" note on the outside-spy counter below.
//!
//! Registry: docs/build/phase7.1/INDEX.md (RED-test registry, Entry T4 row).
//! Entries source: docs/build/phase7.1/ENTRIES.md §"T4 — First-class
//! `LayoutBoundary`".
//!
//! ── Witness idiom (house AP#15) ─────────────────────────────────────────
//!
//! T4-a introduces a BRAND-NEW `Widget` trait method
//!
//! ```ignore
//! fn layout_boundary(&self) -> bool { false }   // default on `Widget`
//! ```
//!
//! which does NOT exist on the current tree (grep-confirmed absent across
//! `crates/openapp-widget/src/widget.rs`, `crates/openapp-widgets/src/container.rs`,
//! `crates/openapp-widget/src/runtime.rs`). A behavioral witness for an ABSENT
//! trait method is, by the house idiom (`feedback_ap15_red_witness_idiom.md`:
//! "for an ABSENT/WRONG-SIGNATURE symbol = SOURCE-PRESENCE" — you cannot call /
//! override a nonexistent trait method in compiling code), necessarily a
//! **source-presence RED that also drives the production path**: the boundary
//! spy below OVERRIDES `Widget::layout_boundary()` inside its `impl Widget`
//! block, so on the current tree this file is RED by compile (E0407: "method
//! `layout_boundary` is not a member of trait `Widget`"). This is the SAME
//! shape the phase's sibling `seam_p71_dual_walk_cross_check.rs` (Entry T2-b)
//! uses for its absent seam. The moment T4-a lands the trait method (default
//! `{ false }`) the override compiles, and the LOAD-BEARING behavioral
//! assertion below — a REAL arena `DirtyBits` state bit — is what proves the
//! mechanism (never a trace span / return-value / `NextWake` proxy).
//!
//! ═══════════════════════════════════════════════════════════════════════
//! WHY THIS IS RED TODAY (the gap, with file:line — re-derived on
//! `b9313ab4d`, lines drift)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! The dirty cascade stops ONLY at ancestors whose intrinsic size does not
//! depend on content — `Runtime::ancestor_intrinsic_dep_check`
//! (crates/openapp-widget/src/runtime.rs:3449-3468) returns `false` (STOP)
//! iff BOTH `style.width` and `style.height` are `Dimension::Px(_)`. There is
//! NO opt-in for an app author to declare "this container's box does not
//! depend on its content" when the container is otherwise Auto/flex-sized.
//!
//! This witness builds an Auto/flex spine to the window root:
//!
//! ```text
//!   root  = Column            (Auto/flex → intrinsic-dependent)
//!     ├─ boundary = BoundarySpy   (Auto/flex container; WANTS to be a
//!     │      └─ interior = MeasureSpyLeaf   ← the dirtied leaf
//!     └─ outside  = MeasureSpyLeaf          (sibling, OUTSIDE the boundary)
//! ```
//!
//! A size-changing `LayoutAffecting` write on `interior` takes the
//! LayoutAffecting arm of `Runtime::apply_pending_signal_dirty`
//! (runtime.rs:3275-3292) → `mark_layout()` on the leaf →
//! `ancestor_walk_for_layout(interior)` (runtime.rs:3364). The walk hits
//! `boundary` (Auto/flex → `ancestor_intrinsic_dep_check` returns TRUE →
//! CONTINUE), marks it `mark_layout_only`, hits `root` (Auto/flex → TRUE →
//! CONTINUE), marks IT `mark_layout_only`. So the cascade reaches the window
//! ROOT and `arena().dirty_bits_for(root).layout_dirty()` is `true` — this is
//! the state bit the LOAD-BEARING assertion demands be `false`.
//!
//! Empirically verified on this tree (scratch probe, since removed): with the
//! spine above and a size-changing interior edit, `root_layout_dirty == true`
//! today; and when the cascade IS stopped at the boundary (probed by giving
//! the boundary a Px×Px style so `ancestor_intrinsic_dep_check` returns
//! false), `root_layout_dirty` goes `false` — proving observable #1 is
//! reachable EXACTLY by a boundary-stop branch, i.e. greenable by T4-a.
//!
//! ═══════════════════════════════════════════════════════════════════════
//! WHAT GREENS IT (the planned production mechanism — greenability trace)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! T4-a, mechanism (a):
//!   1. `fn layout_boundary(&self) -> bool { false }` added to the `Widget`
//!      trait (crates/openapp-widget/src/widget.rs, first-class declarative
//!      method read directly by the runtime — the `layout_style`/`style`/
//!      `register_children` convention; NOT forwarded through
//!      `impl Widget for Box<dyn Widget>`). → the spy's override below compiles.
//!   2. `ancestor_walk_for_layout` (runtime.rs:3364) consults it: when the
//!      walk reaches a `parent_id` whose `layout_boundary()` is `true`, mark
//!      THAT boundary `mark_layout_only()` (the boundary itself relayouts) then
//!      `break` — BEFORE `ancestor_intrinsic_dep_check`, so it stops even an
//!      Auto/flex container the dep-check would continue past. Ancestors above
//!      the boundary (INCL. the window root) stay clean.
//!   3. `Container::layout_boundary()` builder + `impl Widget for Container`
//!      override (crates/openapp-widgets/src/container.rs) surface it to app
//!      authors (v0.1 public API; doc-foldback owed in the execution commit).
//!
//! Under (a): `dirty_bits_for(root).layout_dirty()` stays `false` (the
//! LOAD-BEARING RED → GREEN state bit). The interior leaf + boundary stay
//! `layout_dirty` (leaf marked directly; boundary marked-then-break), so the
//! selective taffy mark_dirty (runtime.rs:8251-8278) still marks the boundary
//! NodeId, the solve runs, and the commit walk rewrites `interior`'s
//! `WidgetBounds` → the interior content STILL reflows (must-stay-green
//! geometry observable below).
//!
//! ═══════════════════════════════════════════════════════════════════════
//! ON THE OUTSIDE-SPY MEASURE COUNTER (companion — NOT the RED)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! Per ENTRIES.md's T4 CAVEAT: mechanism (a) zeroes the ARENA-side dirty set
//! above the boundary but does NOT eliminate the ancestor TAFFY re-solve
//! (taffy 0.7.7 propagates the boundary NodeId's `mark_dirty` recursively to
//! the taffy root — shadow.rs). Eliminating the ancestor taffy re-solve — the
//! thing that would let an OUTSIDE-the-boundary sibling be provably never
//! re-measured — is mechanism (b) (the split-out follow-on card).
//!
//! Empirically (same scratch probe): the outside sibling's measure CLOSURE is
//! invoked ZERO times at solve time BOTH today and with a boundary-stop
//! (taffy already caches the sibling: marking the boundary/root dirty
//! propagates UP to the root, never to a sibling subtree, so the sibling's
//! taffy cache stays valid and its closure is not re-run). So the outside-spy
//! closure count is NOT a valid RED for mechanism (a) — it is already 0. This
//! witness therefore asserts it as a NON-VACUITY companion (== 0 — the sibling
//! is genuinely outside the re-solve blast, keeping the harness honest), NOT
//! as the load-bearing RED. The load-bearing RED is the ARENA `DirtyBits` bit
//! on the ROOT, which is exactly what mechanism (a) flips.
//!
//! ═══════════════════════════════════════════════════════════════════════
//! AP#18 REVERT-REPLAY NOTE
//! ═══════════════════════════════════════════════════════════════════════
//!
//! When T4-a lands, the load-bearing assertion (`root.layout_dirty() ==
//! false`) flips GREEN. Reverting the boundary-stop branch in
//! `ancestor_walk_for_layout` (back to the unconditional
//! `ancestor_intrinsic_dep_check`-only walk) MUST re-RED this file: the
//! cascade again reaches the root and `root.layout_dirty()` is `true`. If a
//! later card removes the `layout_boundary()` trait method entirely, this file
//! returns to source-presence RED (the override no longer compiles). Either
//! revert re-REDs — the witness asserts the §T4 downstream behavior (a
//! declared boundary stops the arena cascade at itself), not the mechanism's
//! internals. A change that reds this file removed the boundary cascade-stop.
//!
//! ═══════════════════════════════════════════════════════════════════════
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken or invert
//! its assertions (do NOT relax the strict `!root.layout_dirty()` to a
//! non-root bit; do NOT drop the interior-reflow must-stay-green guard or the
//! non-vacuity checks). Per docs/build/WORKFLOW_PLANNING_GUIDE.md ("RED tests
//! on main are the point"), it is an executable acceptance gate that STAYS RED
//! until the T4-a production wiring lands, and is greened ONLY by that wiring.
//! Registry pointer: docs/build/phase7.1/INDEX.md.
//! ═══════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena};
use openapp_widgets::Column;

// ── Singleton main-thread worker (Runtime + SignalRuntime are !Send and
//    thread-affine — `assert_main_thread` pins them; `cargo test` runs each
//    `#[test]` on its own OS thread, so ALL runtime touches funnel onto ONE
//    long-lived worker). The same pattern every sibling behavioral witness in
//    this crate uses (memo_p71_*, perf_p71_*, seam_p71_*). ────────────────

use openapp_widgets_testkit::on_main;

// ── Spy fixture: a content-sized leaf whose measured size DEPENDS on a
//    LayoutAffecting signal, and whose returned measure CLOSURE bumps a real
//    `Cell<usize>` on every SOLVE-time invocation (mirrors T1's spy). Reading
//    the signal inside the closure registers the `(leaf, sig, LayoutAffecting)`
//    subscription edge (the reconcile wraps measure-closure construction in a
//    `push_widget_tracking(id, FieldTag::LayoutAffecting)` guard), so a later
//    `sig.set(..)` takes the LayoutAffecting arm — the cascade under test.
struct MeasureSpyLeaf {
    /// Swapping this LayoutAffecting-tagged signal is the "content edit".
    sig: Signal<u32>,
    /// Real spy counter: bumped once per SOLVE-time measure-closure call.
    solve_calls: Rc<Cell<usize>>,
    /// Base extent; the closure adds +40 to height when `sig > 0` so the edit
    /// is size-CHANGING (proves the interior genuinely reflows).
    w: f32,
    h: f32,
}

impl Renderable for MeasureSpyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for MeasureSpyLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let sig = self.sig.clone();
        let calls = Rc::clone(&self.solve_calls);
        let (w, h) = (self.w, self.h);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                {
                    // Read the signal so the LayoutAffecting edge registers under the
                    // reconcile's tracking guard; size DEPENDS on the value so a
                    // nonzero write reflows this leaf taller.
                    let extra = if sig.get() > 0 { 40.0 } else { 0.0 };
                    calls.set(calls.get() + 1);
                    Size {
                        width: w,
                        height: h + extra,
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

// ── BoundarySpy: an Auto/flex container that DECLARES itself a layout
//    boundary via the T4-a `Widget::layout_boundary()` override. On the
//    current tree this override does not compile (the trait method is absent)
//    — the source-presence RED. Its intrinsic size is left Auto/flex (it
//    exposes NO fixed Px×Px style), so WITHOUT the boundary hook
//    `ancestor_intrinsic_dep_check` returns TRUE for it and the cascade would
//    continue THROUGH it to the root (the gap). The `layout_boundary()` flag
//    is the ONLY thing that stops the cascade here. Emits its one inline child
//    via `children`/`register_children` like the sibling `SpyContainer`
//    fixtures.
struct BoundarySpy {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}

impl Renderable for BoundarySpy {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for BoundarySpy {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BoundarySpy"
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
        // Borrow a real `Column` flex contribution: an Auto/flex container
        // whose intrinsic size depends on its children (so, absent the
        // boundary hook, the ancestor cascade would mark it — and then the
        // root — `layout_dirty`).
        Column::new().taffy_style_contribution()
    }

    // ── T4-a hook: the ABSENT trait method (RED-by-compile today; greens the
    //    LOAD-BEARING assertion when T4-a lands the method + the boundary-stop
    //    branch in `ancestor_walk_for_layout`). ───────────────────────────
    fn layout_boundary(&self) -> bool {
        true
    }
}

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 400.0,
};

/// `Send` result carried back from the worker.
#[derive(Debug)]
struct BoundaryReport {
    /// LOAD-BEARING: the window ROOT's `layout_dirty` bit after the
    /// interior edit + flush. Must be `false` (cascade stopped at boundary).
    root_layout_dirty: bool,
    /// Non-vacuity: the interior leaf DID go `layout_dirty` (the edit landed).
    interior_layout_dirty: bool,
    /// Non-vacuity: the boundary itself relayouts (marked-then-break under
    /// mechanism (a)).
    boundary_layout_dirty: bool,
    /// Must-stay-green geometry: interior committed height before/after the
    /// size-changing edit + second layout pass. Must CHANGE (interior still
    /// reflows) — proves the boundary is an optimization hint, not a
    /// correctness lever that freezes interior content.
    interior_h_before: Option<f32>,
    interior_h_after: Option<f32>,
    /// Companion (NOT the RED): outside sibling's SOLVE-time measure-closure
    /// invocations across pass 2. Already 0 today (taffy caches the sibling);
    /// asserted == 0 as a non-vacuity honesty check.
    outside_solve_calls_pass2: usize,
}

fn run_scenario() -> BoundaryReport {
    let scope = SignalScope::new();
    scope.run(|| {
        let interior_sig = Signal::new(0u32);
        let interior_calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        let outside_calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));

        // interior leaf (the dirtied content leaf, INSIDE the boundary).
        let interior = MeasureSpyLeaf {
            sig: interior_sig.clone(),
            solve_calls: Rc::clone(&interior_calls),
            w: 50.0,
            h: 20.0,
        };
        // boundary container wrapping the interior leaf.
        let boundary = BoundarySpy {
            inline: vec![Box::new(interior)],
            ids: Vec::new(),
        };
        // outside sibling leaf (OUTSIDE the boundary, sibling of it under root).
        let outside = MeasureSpyLeaf {
            sig: Signal::new(7u32),
            solve_calls: Rc::clone(&outside_calls),
            w: 60.0,
            h: 30.0,
        };
        // root: an Auto/flex Column (spine to the window root). Boundary FIRST,
        // outside sibling SECOND.
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7104_000a).unwrap()));
        let root_col = runtime.scope_run(|| Column::new().child(boundary).child(outside));

        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root_col));
        runtime.set_root(root_id);

        // Resolve ids by declaration order (P1.5.5 children-arena contract).
        let mut root_kids = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root Column resides in the arena")
            .children(&mut root_kids);
        assert_eq!(
            root_kids.len(),
            2,
            "fixture sanity: root Column registered exactly its 2 inline children"
        );
        let boundary_id = root_kids[0];
        assert_eq!(
            runtime.arena().get(boundary_id).unwrap().type_name(),
            "BoundarySpy",
            "fixture sanity: the FIRST root child is the boundary container"
        );
        let mut boundary_kids = Vec::new();
        runtime
            .arena()
            .get(boundary_id)
            .expect("boundary resides in the arena")
            .children(&mut boundary_kids);
        assert_eq!(
            boundary_kids.len(),
            1,
            "fixture sanity: boundary registered exactly its 1 inline child"
        );
        let interior_id = boundary_kids[0];

        // ── Pass 1: full solve + paint (registers the LayoutAffecting edge,
        //    populates committed bounds, clears every DirtyBits). ───────────
        runtime.layout(VIEWPORT);
        {
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }

        // Setup sanity: the interior leaf registered its LayoutAffecting edge.
        // (Without it, the edit would not take the LayoutAffecting arm and the
        // witness would be a proxy.) The edge count is a public reader.
        assert_eq!(
            openapp_signals::SignalRuntime::widget_subscription_count(interior_id),
            1,
            "HARNESS PREMISE: the interior content-leaf must register exactly \
             one (leaf, sig, LayoutAffecting) edge from its measure closure — \
             without it, sig.set() would not take the LayoutAffecting arm and \
             the cascade under test would never fire."
        );

        let interior_h_before = runtime
            .bounds_for_test_support()
            .get(interior_id)
            .map(|r| r.size.height);

        // ── The size-changing interior edit ───────────────────────────────
        // A LayoutAffecting write on the interior leaf. Its measured height
        // grows (+40), so a genuine reflow is owed for the interior.
        interior_sig.set(1u32);
        // Drain the pending widget-dirty entry into the arena sidecar via the
        // PRODUCTION path (the T4-a boundary-stop hooks the ancestor walk
        // reached from here).
        let _ = runtime.flush_signals();

        // ── The three arena DirtyBits observables (real state bits) ────────
        let root_layout_dirty = runtime
            .arena()
            .dirty_bits_for(root_id)
            .expect("root has a DirtyBits sidecar entry")
            .layout_dirty();
        let interior_layout_dirty = runtime
            .arena()
            .dirty_bits_for(interior_id)
            .expect("interior leaf has a DirtyBits sidecar entry")
            .layout_dirty();
        let boundary_layout_dirty = runtime
            .arena()
            .dirty_bits_for(boundary_id)
            .expect("boundary has a DirtyBits sidecar entry")
            .layout_dirty();

        // ── Snapshot the outside spy counter, then run pass 2. ─────────────
        let outside_before_pass2 = outside_calls.get();

        // ── Pass 2: SAME viewport. The interior + boundary stay dirty, so the
        //    solve runs and the commit walk rewrites the interior's bounds
        //    (interior reflows); the outside sibling's taffy cache is valid so
        //    its measure closure is not re-invoked. ─────────────────────────
        runtime.layout(VIEWPORT);

        let outside_solve_calls_pass2 = outside_calls.get() - outside_before_pass2;
        let interior_h_after = runtime
            .bounds_for_test_support()
            .get(interior_id)
            .map(|r| r.size.height);

        BoundaryReport {
            root_layout_dirty,
            interior_layout_dirty,
            boundary_layout_dirty,
            interior_h_before,
            interior_h_after,
            outside_solve_calls_pass2,
        }
    })
}

/// **The load-bearing witness.** A `LayoutAffecting` edit on a leaf INSIDE a
/// declared `layout_boundary()` container (under an Auto/flex spine to the
/// window root) must NOT cascade the arena `layout_dirty` bit past the
/// boundary: the window ROOT's real `DirtyBits.layout_dirty()` must be
/// `false`. RED today (no boundary hook → `ancestor_intrinsic_dep_check`
/// returns true for the Auto spine → the cascade reaches the root).
#[test]
fn layout_boundary_stops_arena_cascade_at_root() {
    let report = on_main(run_scenario);

    // ── NON-VACUITY (keeps the gate honest; stays GREEN through the fix): the
    //    edit genuinely landed on the interior leaf and the boundary itself is
    //    marked. A mechanism that satisfied the load-bearing assertion by
    //    dirtying NOTHING (e.g. dropping the whole cascade) must NOT pass. ──
    assert!(
        report.interior_layout_dirty,
        "NON-VACUITY BROKEN: the interior leaf did NOT go `layout_dirty` after \
         `sig.set` + `flush_signals` — the LayoutAffecting edge is not \
         registered, so the cascade under test never fired and the load-bearing \
         assertion below would be vacuously satisfied. Re-derive the fixture. \
         full report: {report:#?}"
    );
    assert!(
        report.boundary_layout_dirty,
        "NON-VACUITY BROKEN: the boundary container did NOT go `layout_dirty`. \
         Under T4-a mechanism (a) the boundary is `mark_layout_only`'d THEN the \
         walk breaks (the boundary itself relayouts), so it MUST be dirty. If \
         the boundary is clean, the cascade stopped one node too early (a \
         degenerate stop that also freezes the boundary's own relayout) — the \
         mechanism is wrong. full report: {report:#?}"
    );

    // ── MUST-STAY-GREEN geometry (T4 safe-by-default): the interior content
    //    STILL reflows. The boundary is an optimization HINT, never a
    //    correctness lever — a size-changing interior edit must reach the
    //    interior's committed `WidgetBounds`. This holds today (RED assertion
    //    below trips first) and must keep holding after T4-a. ───────────────
    assert!(
        report.interior_h_before.is_some() && report.interior_h_after.is_some(),
        "HARNESS PREMISE: the interior leaf must have committed bounds in both \
         passes. full report: {report:#?}"
    );
    assert_ne!(
        report.interior_h_before, report.interior_h_after,
        "SAFE-BY-DEFAULT VIOLATION: the size-changing interior edit did NOT \
         reach the interior's committed height (before={:?} after={:?}). A \
         layout boundary must NOT freeze its interior content — it stops the \
         ARENA cascade ABOVE itself, while the boundary + interior stay dirty \
         and the solve/commit rewrite interior bounds. If this reds, the \
         boundary wrongly suppressed the interior's own reflow. full report: {report:#?}",
        report.interior_h_before, report.interior_h_after,
    );

    // ── COMPANION non-vacuity (NOT the RED — see the file banner): the
    //    outside sibling is genuinely OUTSIDE the re-solve blast (its measure
    //    closure is not re-invoked at solve time). Already 0 today (taffy
    //    caches the sibling); the ancestor-taffy-solve elimination that would
    //    make this a load-bearing zero is mechanism (b), a follow-on card. ──
    assert_eq!(
        report.outside_solve_calls_pass2, 0,
        "COMPANION: the OUTSIDE-the-boundary sibling's measure closure was \
         invoked {} time(s) at solve time on pass 2 — it must be 0 (the sibling \
         is outside the dirty spine; taffy's per-node cache keeps its closure \
         from being re-run). full report: {report:#?}",
        report.outside_solve_calls_pass2,
    );

    // ── LOAD-BEARING (RED on `main`): the window ROOT's arena `DirtyBits`
    //    `layout_dirty` bit stays `false` — the declared boundary stopped the
    //    cascade at itself. RED today: no `layout_boundary` hook exists, so
    //    `ancestor_intrinsic_dep_check` returns true for the Auto spine and the
    //    cascade marks the root `layout_dirty`. Greens on T4-a (the
    //    `Widget::layout_boundary()` method + the boundary-stop branch in
    //    `ancestor_walk_for_layout`, runtime.rs:3364). ─────────────────────
    assert!(
        !report.root_layout_dirty,
        "LAYOUT-BOUNDARY VIOLATION (T4 / T4-a): a LayoutAffecting edit on a leaf \
         INSIDE a `layout_boundary()` container cascaded the arena \
         `layout_dirty` bit all the way to the window ROOT (root.layout_dirty() \
         == true). The dirty cascade must STOP at the declared boundary: \
         ancestors above it (incl. the root) must stay clean. gap: \
         `ancestor_walk_for_layout` (crates/openapp-widget/src/runtime.rs:3364) \
         consults ONLY `ancestor_intrinsic_dep_check` \
         (runtime.rs:3449-3468), which returns true for the Auto/flex spine, so \
         the walk continues through the boundary to the root. T4-a adds \
         `Widget::layout_boundary()` + a boundary-stop branch (mark the \
         boundary `mark_layout_only`, then break BEFORE the dep-check) that \
         greens this. Do NOT weaken to a non-root bit; do NOT `#[ignore]`; \
         green it only by landing the T4-a boundary cascade-stop. AP#18: \
         reverting the boundary-stop branch re-REDs this assertion. \
         full report: {report:#?}"
    );
}
