//! ════════════════════════════════════════════════════════════════════════
//! Phase 7.1 fix-tail **F2** — the dual-walk digest is SOLVE-STATE-AWARE for
//! placement-owned style fields. MUST-STAY-GREEN regression witness.
//! ════════════════════════════════════════════════════════════════════════
//!
//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║ MUST-STAY-GREEN (is_red = FALSE). This witness GATES the F2 fix        ║
//! ║ (`normalize_placement_owned_style` in `shadow.rs`) that closes the     ║
//! ║ council block: the debug dual-walk cross-check panicked with           ║
//! ║ `OPENAPP_SHADOW_DUAL_WALK=1` on a tree with a clean, post-solve-placed ║
//! ║ (structural_placement) child, because it compared two DIFFERENT        ║
//! ║ lifecycle snapshots of the placement-owned `taffy::Style` fields. DO   ║
//! ║ NOT delete / `#[ignore]` / weaken. Registry: docs/build/phase7.1.     ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # THE BUG THIS PINS (the false divergence the council found)
//!
//! With `OPENAPP_SHADOW_DUAL_WALK=1` the in-`reconcile` debug cross-check
//! (`shadow.rs`) runs a scratch FULL reconcile alongside every incremental
//! reconcile and `debug_assert!`s their `DualWalkDigest`s agree. On a tree
//! whose containers are DRIVER-INDEPENDENT (their `taffy_style_contribution`
//! returns `StructuralContainer { children: EMPTY }`; the child placement is
//! carved by the POST-solve `structural_placement` pass), a CLEAN placed child
//! that a typing-style dirty-scoped walk LEAVES UNVISITED keeps the PREVIOUS
//! pass's post-solve `Absolute` + inset + size stamp
//! (`apply_structural_child_placement`). The scratch tree is a FRESH reconcile
//! and the structural pass runs only in `solve` (which the pre-solve
//! cross-check never calls), so it holds the PRE-solve FLOW style
//! (`Relative`/`Auto`). Comparing those two lifecycle snapshots is a FALSE
//! divergence — geometry is UNAFFECTED (the pass re-carves it on the next
//! solve regardless), a fail-safe-direction false alarm — but it PANICS the
//! cross-check, making the defensive trio's (b) leg unusable on the common
//! typing scenario and drowning any genuine divergence in the noise.
//!
//! The F2 fix: NORMALIZE the placement-owned style surface. For a child of a
//! registered `structural_placement_containers` entry (the same set the pass
//! applies to), EXCLUDE the placement-owned fields (position, inset, size,
//! min_size, max_size — exactly what `apply_structural_child_placement`
//! stamps) from the per-node `Style` digest on BOTH sides. Every OTHER field
//! of those nodes, and every field of every non-placed node, still compares.
//!
//! # WHAT THIS WITNESS DOES (three legs, all real observables)
//!
//!   * **Leg 1 — the production panic path, GREEN under the fix.** With
//!     `OPENAPP_SHADOW_DUAL_WALK=1` set for the whole process, drive a
//!     SplitView/Sidebar-shape tree (a `StructuralContainer` root that
//!     structural-places a boundary pane + an exterior; the boundary pane
//!     structural-places a content probe + a CLEAN interior sibling) through a
//!     typing-style dirty edit (`Signal::set` on the probe + `flush_signals`
//!     + `layout`). Every `layout` re-runs the incremental reconcile with the
//!     env-gated in-reconcile cross-check ARMED: with the F2 fix it does NOT
//!     panic (digest agreement). AP#18: reverting `normalize_placement_owned_style`
//!     re-panics THIS leg at `shadow.rs`'s `debug_assert!`.
//!
//!   * **Leg 2 — explicit accessor agreement.** After the same typing edit,
//!     `Runtime::shadow_dual_walk_divergence_for_test` returns `None` (the
//!     accessor runs both walks and diffs — this is the same digest the
//!     in-reconcile check uses, surfaced as a value rather than a panic).
//!
//!   * **Leg 3 — the anti-over-mask NEGATIVE CONTROL.** Corrupt a
//!     NON-placement-owned field (`margin`) of a CLEAN PLACED child, then run
//!     the accessor: it MUST return `Some`. This proves the normalization
//!     drops ONLY the five placement-owned fields — a genuine divergence on
//!     ANY other field of a placed child (or any field of a non-placed node)
//!     still surfaces. A normalization that (wrongly) dropped the whole style
//!     for placed children, or reset extra fields, would MISS this and return
//!     `None` → this leg RED.
//!
//! # AP#18 REVERT-REPLAY
//!
//! Revert the body of `normalize_placement_owned_style` (make it a no-op):
//! Leg 1 re-panics under the env var (the in-reconcile cross-check) AND Leg 2
//! returns `Some` (accessor divergence) — the false-divergence bug is back.
//! Restore → all three legs GREEN. Leg 3 is invariant to the fix direction
//! (its corruption is on a non-normalized field), so it stays `Some` either
//! way — it guards against an OVER-broad normalization, not the fix itself.
//!
//! # Seam discipline (AP#15)
//!
//! The observable is the digest verdict over the REAL production `taffy::Style`
//! surface the next solve consumes (the in-reconcile `debug_assert!` and the
//! accessor's own `dual_walk_divergence`), NOT a trace span / return sentinel /
//! `NextWake` proxy. The dirtying goes through the production `Signal::set` +
//! `Runtime::flush_signals` + `Runtime::layout` path. The `!Send` `Runtime` +
//! thread-affine signals runtime run on the crate's singleton main-thread
//! worker (the `on_main` idiom the sibling `behav_p71_*` witnesses use).

#![deny(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena, WidgetId,
};

// ── Singleton main-thread worker (thread-affinity routing, ARCH §4.3). ───────

use openapp_test_worker::on_main;

// ── Content oracle ───────────────────────────────────────────────────────────
const CHAR_W: f32 = 12.0;
const CONTENT_H: f32 = 20.0;
const SIBLING_W: f32 = 30.0;
const EXTERIOR_H: f32 = 25.0;

fn content_size_for(len: i32) -> Size {
    Size {
        width: CHAR_W * (len.max(1) as f32),
        height: CONTENT_H,
    }
}

// ── Fixtures (the SplitView/Sidebar shape — a `StructuralContainer` whose child
//    placement is carved by the POST-solve `structural_placement` pass, so its
//    children are placement-OWNED) ─────────────────────────────────────────────

/// Content leaf whose measured content WIDTH tracks a `Signal<i32>` (a real
/// typing-style content-sized leaf). It IS a placed child of the boundary pane.
struct ContentProbe {
    len: Signal<i32>,
}
impl Renderable for ContentProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ContentProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ContentProbe"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let len = self.len.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _p = input.width;
            let size = { content_size_for(len.get()) };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// A fixed-width interior sibling — the CLEAN placed child (never edited, never
/// subscribed to `len`). This is the node the council's panic named (WidgetId
/// 2, size 30×20): the dirty-scoped walk leaves it unvisited on a typing edit,
/// so it keeps the previous pass's post-solve `Absolute` stamp while the scratch
/// holds the pre-solve flow style — the exact false divergence F2 normalizes.
struct InteriorSibling {
    margin: bool,
}
impl Renderable for InteriorSibling {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InteriorSibling {
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        {
            let mut v = openapp_widget::LayoutStyle::default();
            v.margin = self
                .margin
                .then(|| openapp_geo::Insets::uniform(3.0).into());
            v
        }
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InteriorSibling"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _p = input.width;
            let size = {
                Size {
                    width: SIBLING_W,
                    height: CONTENT_H,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// A fixed leaf OUTSIDE the boundary (the exterior) — also a placed child of the
/// root.
struct ExteriorLeaf;
impl Renderable for ExteriorLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ExteriorLeaf {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height: EXTERIOR_H,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ExteriorLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

/// The BOUNDARY PANE — an Auto-sized `StructuralContainer` (children EMPTY;
/// placement carved by the post-solve hook), center-anchoring its interior row.
struct BoundaryPane {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl BoundaryPane {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for BoundaryPane {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for BoundaryPane {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BoundaryPane"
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
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let total: f32 = solved_children.iter().map(|child| child.size.width).sum();
        let mut x = ((own_solved_size.width - total) / 2.0).max(0.0);
        let children = solved_children
            .iter()
            .map(|openapp_widget::SolvedChild { id, size: s, .. }| {
                let rect = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    x, 0.0, s.width, CONTENT_H,
                );
                x += s.width;
                StructuralChildPlacement::new(*id, rect)
            })
            .collect();
        Some(StructuralPlacement::new(children))
    }
}

/// The window root — fills the viewport and structural-places a top boundary
/// band + a bottom exterior band.
struct SplitRoot {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl SplitRoot {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for SplitRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SplitRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SplitRoot"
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
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let boundary_h = (own_solved_size.height - EXTERIOR_H).max(0.0);
        let mut children = Vec::new();
        if let Some(&bid) = self.ids.first() {
            children.push(StructuralChildPlacement::new(
                bid,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0,
                    0.0,
                    own_solved_size.width,
                    boundary_h,
                ),
            ));
        }
        if let Some(&eid) = self.ids.get(1) {
            children.push(StructuralChildPlacement::new(
                eid,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0,
                    boundary_h,
                    own_solved_size.width,
                    EXTERIOR_H,
                ),
            ));
        }
        Some(StructuralPlacement::new(children))
    }
}

// The full resolved topology; only `interior_sib` (the clean placed child) is
// load-bearing in the assertions, the rest document the fixture shape.
#[allow(dead_code)]
struct Ids {
    root: WidgetId,
    boundary: WidgetId,
    probe: WidgetId,
    interior_sib: WidgetId,
    exterior: WidgetId,
}

/// Build `SplitRoot[ BoundaryPane[ContentProbe(len), InteriorSibling], ExteriorLeaf ]`.
fn build(runtime: &mut Runtime, len: Signal<i32>) -> Ids {
    build_with_margin(runtime, len, false)
}

fn build_with_margin(runtime: &mut Runtime, len: Signal<i32>, margin: bool) -> Ids {
    let interior: Vec<Box<dyn Widget>> = vec![
        Box::new(ContentProbe { len }),
        Box::new(InteriorSibling { margin }),
    ];
    let boundary = BoundaryPane::new(interior);
    let root = SplitRoot::new(vec![Box::new(boundary), Box::new(ExteriorLeaf)]);

    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
    runtime.set_root(root_id);

    let mut root_kids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root SplitRoot in arena")
        .children(&mut root_kids);
    assert_eq!(root_kids.len(), 2, "fixture: SplitRoot has 2 children");
    let boundary_id = root_kids[0];
    let exterior_id = root_kids[1];
    assert_eq!(
        runtime.arena().get(boundary_id).unwrap().type_name(),
        "BoundaryPane",
        "fixture: child[0] is BoundaryPane"
    );

    let mut b_kids = Vec::new();
    runtime
        .arena()
        .get(boundary_id)
        .expect("boundary in arena")
        .children(&mut b_kids);
    assert_eq!(b_kids.len(), 2, "fixture: BoundaryPane has 2 children");

    Ids {
        root: root_id,
        boundary: boundary_id,
        probe: b_kids[0],
        interior_sib: b_kids[1],
        exterior: exterior_id,
    }
}

const VP_A: Size = Size {
    width: 200.0,
    height: 400.0,
};

/// **F2 — Leg 1 (production panic path) + Leg 2 (accessor agreement).**
///
/// With `OPENAPP_SHADOW_DUAL_WALK=1` a typing-style dirty edit re-runs the
/// env-gated in-`reconcile` dual-walk cross-check on a tree with a clean
/// post-solve-placed child. Under the F2 normalization it does NOT panic (Leg
/// 1) and the accessor agrees (`None`, Leg 2). AP#18: reverting
/// `normalize_placement_owned_style` re-panics Leg 1 + reds Leg 2.
#[test]
#[allow(unsafe_code)]
fn typing_edit_under_dual_walk_env_does_not_panic_and_accessor_agrees() {
    on_main(|| {
        // Arm the env-gated in-reconcile cross-check. Set INSIDE the worker
        // closure so the write happens on the SAME singleton worker thread that
        // later READS it during reconcile (`std::env::var_os`) — no cross-thread
        // env data race. Both F2 tests funnel their Runtime work onto this one
        // worker; the sibling negative-control leg is flag-agnostic (its accessor
        // suppresses the in-reconcile check), so a set-and-never-clear is safe.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env("OPENAPP_SHADOW_DUAL_WALK", "1") };
        let scope = SignalScope::new();
        scope.run(|| {
            let len = Signal::new(2_i32);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x0701_00F2).unwrap()));
            let ids = build(&mut runtime, len.clone());

            // Pass 1 — full layout at len == 2 (the in-reconcile cross-check
            // runs here too; a first pass has no clean-unvisited placed child so
            // it agrees regardless). Paint settles the dirty bits.
            runtime.layout(VP_A);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // HARNESS PREMISE — the interior sibling IS a placement-owned child
            // (a member of a registered structural_placement_containers entry).
            // If it were not, F2 would not touch it and the leg would prove
            // nothing. We assert it via the placement snapshot accessor.
            let placed = runtime.shadow_structural_placement_children_for_test();
            assert!(
                placed.contains(&ids.interior_sib),
                "HARNESS PREMISE BROKEN: the interior sibling must be a \
                 placement-owned child (in structural_placement_containers), but \
                 the placed-child set is {placed:?}. Re-derive the fixture."
            );

            // ── Leg 1 — the typing-style dirty edit. `len.set` + flush_signals
            //    marks ONLY the probe layout_dirty; the dirty-scoped walk leaves
            //    the CLEAN interior sibling unvisited (it keeps its post-solve
            //    Absolute stamp). `layout` re-runs the incremental reconcile with
            //    the env-gated in-reconcile cross-check ARMED — under F2 it does
            //    NOT panic. Repeat a few keystrokes to exercise several
            //    dirty-scoped passes (the real typing scenario).
            for k in 3..=6 {
                len.set(k);
                let _ = runtime.flush_signals();
                // If normalize_placement_owned_style were a no-op (AP#18 revert),
                // THIS `layout` panics inside reconcile's debug_assert! on the
                // clean interior sibling's placement-owned Style mismatch.
                runtime.layout(VP_A);
                runtime.paint(&mut spy);
            }

            // ── Leg 2 — explicit accessor agreement after the same edit. Do one
            //    more keystroke, flush, THEN ask the accessor (which runs both
            //    walks and diffs, suppressing the in-reconcile check). Under F2
            //    the placement-owned fields are normalized on both sides ⇒ None.
            len.set(7);
            let _ = runtime.flush_signals();
            let divergence = runtime.shadow_dual_walk_divergence_for_test(VP_A);
            assert!(
                divergence.is_none(),
                "F2 (Leg 2 / accessor agreement): after a typing-style dirty edit \
                 on a tree with a clean post-solve-placed child, the dual-walk \
                 accessor must return None (the placement-owned Style fields are \
                 normalized on both sides), but it diverged:\n\n  diff = {divergence:?}\n\n\
                 This is the false divergence F2 fixes — do NOT weaken the accessor; \
                 restore normalize_placement_owned_style."
            );
        });
    });
}

/// **F2 — Leg 3 (anti-over-mask negative control).**
///
/// Corrupt a NON-placement-owned field (`margin`) of a CLEAN PLACED child, then
/// run the accessor: it MUST return `Some`. This proves the F2 normalization
/// drops ONLY the five placement-owned fields — a genuine divergence on any
/// OTHER field of a placed child still surfaces. An over-broad normalization
/// (dropping the whole style for placed children, or resetting extra fields)
/// would MISS this and return `None` → this leg RED.
#[test]
fn corrupting_a_non_placement_field_on_a_placed_child_still_diverges() {
    // The env var is process-global; whether armed or not, the accessor
    // suppresses the in-reconcile check and returns the diff as a value, so this
    // leg is independent of the flag.
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let len = Signal::new(2_i32);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x0701_00F3).unwrap()));
            let ids = build(&mut runtime, len);

            // Settle a clean tree: full layout + paint clears every DirtyBits, so
            // the corrupted node is CLEAN and the incremental walk leaves it
            // untouched (the corruption survives to the compare).
            runtime.layout(VP_A);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // The interior sibling is a placement-owned clean child.
            let placed = runtime.shadow_structural_placement_children_for_test();
            assert!(
                placed.contains(&ids.interior_sib),
                "HARNESS PREMISE: interior sibling must be placement-owned; got {placed:?}"
            );

            // Sanity: the settled clean tree agrees before the corruption (so the
            // leg measures the DELTA the corruption causes, not a pre-existing
            // divergence — and confirms F2 normalization does not spuriously
            // report Some on a genuinely-agreeing tree).
            assert!(
                runtime.shadow_dual_walk_divergence_for_test(VP_A).is_none(),
                "HARNESS PREMISE: a settled clean tree must dual-walk-agree (None) \
                 before the corruption."
            );

            // Corrupt the placed child's shadow style: keep the placement-owned
            // fields at whatever the live tree holds, but set a NON-DEFAULT
            // `margin` (a field F2 does NOT normalize). Read the live style first
            // so only `margin` diverges from what the scratch full walk stamps.
            let mut corrupt = runtime
                .shadow_node_style_for_test(ids.interior_sib)
                .expect("interior sibling has a live shadow node style");
            corrupt.margin = taffy::Rect {
                left: taffy::LengthPercentageAuto::length(13.0),
                right: taffy::LengthPercentageAuto::length(17.0),
                top: taffy::LengthPercentageAuto::length(0.0),
                bottom: taffy::LengthPercentageAuto::length(0.0),
            };
            runtime.corrupt_shadow_style_for_test(ids.interior_sib, corrupt);

            // The incremental walk leaves the CLEAN corrupt node untouched while
            // the scratch FULL walk stamps the CORRECT (default-margin) style ⇒
            // the NON-normalized `margin` field diverges ⇒ accessor MUST see it.
            let divergence = runtime.shadow_dual_walk_divergence_for_test(VP_A);
            assert!(
                divergence.is_some(),
                "F2 (Leg 3 / anti-over-mask): after corrupting a NON-placement \
                 field (margin) of a clean PLACED child, the accessor returned \
                 None — the normalization is OVER-BROAD (it dropped more than the \
                 five placement-owned fields, masking a genuine divergence). F2 \
                 must drop ONLY position/inset/size/min_size/max_size."
            );
            // Belt-and-braces: the reported diff names the placed child's Style
            // surface (not some unrelated node), so we know it is the margin edge.
            let diff = divergence.unwrap();
            assert!(
                diff.contains("Style"),
                "F2 (Leg 3): the divergence must be on the per-node Style surface \
                 (the corrupted margin), got: {diff}"
            );
        });
    });
}

#[test]
fn consumed_structural_margin_does_not_create_a_false_dual_walk_divergence() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let len = Signal::new(2_i32);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x0701_00F4).unwrap()));
            let ids = build_with_margin(&mut runtime, len.clone(), true);
            runtime.layout(VP_A);
            runtime.paint(&mut openapp_paint::test_support::MockPainter::default());
            assert!(runtime
                .shadow_structural_placement_children_for_test()
                .contains(&ids.interior_sib));
            len.set(7);
            let _ = runtime.flush_signals();
            let divergence = runtime.shadow_dual_walk_divergence_for_test(VP_A);
            assert!(
                divergence.is_none(),
                "consumed flow margin must compare consistently: {divergence:?}"
            );
        });
    });
}
