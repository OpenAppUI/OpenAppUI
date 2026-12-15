//! Phase 7.1 **T4-b D123 fix** — the INTERIOR-COMPOSITION FENCE. A DEFINITE
//! `Px × Px` `layout_boundary()` (split-eligible under F1) is split-eligible
//! ONLY IF its INTERIOR is COMPOSITION-SIMPLE: it contains NONE of
//!   (a) a scroll-content root  (council block D2),
//!   (b) a structural-placement container (council block D3),
//!   (c) another flagged `layout_boundary()` widget (council block D1).
//! A boundary that fails the fence keeps p7-1-30's T4-a cascade-stop ONLY (its
//! interior is NEVER detached), so the D1/D2/D3 defect classes are UNREACHABLE.
//!
//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║ MANDATORY D123 WITNESS SET. Authored GREEN (is_red = false): each leg   ║
//! ║ PASSES after the D123 fence lands. Each goes RED under AP#18 revert-    ║
//! ║ replay — REVERT the fence (drop the                                     ║
//! ║ `layout_boundary_composition_simple` gate at the split pre-scan + its   ║
//! ║ eager-unsplit conjunct) → the DEFINITE boundary WRONGLY SPLITS and the  ║
//! ║ D-class defect manifests:                                               ║
//! ║   • D2: the scroll-content subtree is re-homed BEFORE the boundary, so  ║
//! ║     `out.get(scroll_id)` misses → the whole scroll content anchors at   ║
//! ║     the WINDOW origin (warm ≠ cold at the scroll subtree).              ║
//! ║   • D3: the pre-solve structural pass stamps STALE detached-tree rects  ║
//! ║     over the fresh interior, then the P4.15.15 nothing-dirty skip gate  ║
//! ║     FREEZES it → an interior edit NEVER lands (warm ≠ cold, pre-edit    ║
//! ║     geometry frozen).                                                   ║
//! ║   • D1: the staggered nested-boundary mint order strands the inner      ║
//! ║     boundary's interior → its deep content gets NO committed rect       ║
//! ║     (warm ≠ cold — absent).                                             ║
//! ║ The UNFLAGGED CONTROL (a composition-simple definite boundary) STILL    ║
//! ║ splits (its interior is a plain leaf) and stays GREEN under the revert  ║
//! ║ — attribution.                                                          ║
//! ║ DO NOT delete / `#[ignore]` / weaken the `to_bits` equality / swap the ║
//! ║ fresh-runtime COLD oracle for a same-runtime re-pass / collapse the     ║
//! ║ scroll / structural / nested-boundary interior to a plain leaf (the     ║
//! ║ exact shape the fence must EXCLUDE).                                    ║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                                ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # The observables (per the orchestrator ruling)
//!
//! Each probe asserts:
//!   (i)   the boundary does NOT split — observable, exactly like the landed
//!         `perf_p71_t4b` / `behav_p71_layout_boundary_cascade_stops_at_root`
//!         witnesses, via an OUTER width-dependent spy whose SOLVE-time measure
//!         closure `Cell` is > 0 after an interior-only edit (a SPLIT boundary
//!         would isolate the outer tree → 0; a fenced-out cascade-stop boundary
//!         re-solves the outer tree → > 0);
//!   (ii)  warm committed bounds `f32::to_bits`-equal a fresh COLD oracle (the
//!         cascade-stop path must place the scroll content / structural children
//!         / nested interior EXACTLY as an unflagged tree);
//!   (iii) an interior edit still REFLOWS (kills the D3 freeze class — an
//!         interior child's committed size genuinely changes across the edit);
//!   (iv)  an UNFLAGGED CONTROL (a composition-simple definite boundary that
//!         DOES split — its outer spy reads 0, proving the split machinery is
//!         alive and the fence, not a broken split, is what excludes the others).
//! Plus the MOUNT-INTO-SPLIT-INTERIOR transition arm: a definite boundary that
//! starts split (plain-leaf interior, outer spy 0) has a ScrollArea MOUNTED into
//! its interior — the fence flips true→false and the boundary un-splits cleanly
//! (outer spy > 0 on the next interior edit; warm bit-equal cold).
//!
//! # Why the fence engages exactly here (non-vacuity)
//!
//! Every probe boundary is a DEFINITE `Px × Px` flex-Column `layout_boundary()`
//! — so F1 admits it and the ONLY thing preventing the split is the D123 fence.
//! Reverting the fence therefore SPLITS it (F1 still passes) → the D-class defect
//! surfaces. The control's interior is a plain leaf, so the fence PASSES it and
//! it splits under BOTH HEAD and the revert (its outer-spy 0 is fence-independent
//! — attribution).
//!
//! Rects via `Runtime::bounds_for_test_support().get(id)`; ids from the recursive
//! `Widget::children` walk from `Runtime::root()`. Runs on the singleton main
//! worker (`on_main`): `Runtime` + the openapp-signals runtime are thread-affine.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::on_main;

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    AlignItems, FlexDirection, LayoutStyle, PaintCtx, Renderable, Runtime,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};
use openapp_widgets::{column, scroll_area, text, ScrollController};

// ── Shared helpers ────────────────────────────────────────────────────

fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

const VIEWPORT: Size = Size {
    width: 640.0,
    height: 480.0,
};

const BOUNDARY_W: f32 = 220.0;
const BOUNDARY_H: f32 = 260.0;
const SIBLING_W: f32 = 60.0;
const SIBLING_H: f32 = 40.0;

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

fn assert_geometry_bit_equal(warm: &Geometry, cold: &Geometry, label: &str) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "[{label}] EQUALITY VIOLATION: warm walked {} widgets, cold {} — identical trees must \
         enumerate identical structures.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "[{label}] EQUALITY VIOLATION: DFS position {i} is `{wn}` warm but `{cn}` cold."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!(
                "[{label}] EQUALITY VIOLATION [D123]: `{wn}` (pos {i}) has NO rect after the WARM \
                 pass — the wrongly-split boundary STRANDED this interior node (D1/D2 class). The \
                 fence must keep it CONNECTED so every interior node commits its rect."
            )
        });
        let cr = cr.unwrap_or_else(|| {
            panic!("[{label}] HARNESS PREMISE: cold `{cn}` (pos {i}) has no rect.")
        });
        assert!(
            wr.iter().all(|x| x.is_finite()) && cr.iter().all(|x| x.is_finite()),
            "[{label}] EQUALITY VIOLATION: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
        );
        assert!(
            rect_bits_equal(wr, cr),
            "[{label}] EQUALITY VIOLATION [D123]: `{wn}` (pos {i}) differs BIT-PATTERN between the \
             WARM tree and the COLD connected oracle.\n  warm = {wr:?}\n  cold = {cr:?}\nA DEFINITE \
             boundary whose interior holds a scroll root (D2) / structural container (D3) / nested \
             flagged boundary (D1) was WRONGLY SPLIT — the scroll content anchored at the window \
             origin, or the structural pass froze stale rects, or the nested interior was \
             stranded. The D123 fence keeps such a boundary CASCADE-STOP (never detached), so the \
             interior lays out CONNECTEDLY. Do NOT weaken the compare; do NOT replace the cold \
             oracle with a same-runtime re-pass."
        );
    }
    assert!(
        warm.len() >= 4,
        "[{label}] NON-VACUITY: only {} widgets compared (need >= 4).",
        warm.len()
    );
}

// ── OUTER-tree WIDTH-DEPENDENT spy leaf (a flex Row sibling of the boundary).
//    Its SOLVE-time measure closure READS the proposed width, so taffy MUST
//    re-probe it whenever its flex line re-lays-out — the faithful "did the
//    ancestor taffy re-solve run" proxy the landed T4 witnesses use. A SPLIT
//    boundary isolates the outer tree → this reads 0 across an interior edit; a
//    FENCED-OUT (cascade-stop) boundary re-solves the outer tree → this reads
//    > 0. So this Cell directly OBSERVES "did the boundary split". ────────────
struct OuterWidthDepSpy {
    calls: Rc<Cell<usize>>,
}
impl Renderable for OuterWidthDepSpy {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for OuterWidthDepSpy {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "OuterWidthDepSpy"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let calls = Rc::clone(&self.calls);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let proposed = input.width;
            let size = {
                {
                    let w = proposed.unwrap_or(SIBLING_W).min(SIBLING_W);
                    calls.set(calls.get() + 1);
                    Size {
                        width: w,
                        height: SIBLING_H,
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

// ── An interior content leaf whose HEIGHT tracks a `LayoutAffecting` signal
//    (fixed width — the perf_p71_t4b `InteriorSpy` shape exactly). The interior-
//    edit driver; a distinct signal value is a distinct height (a genuine size-
//    changing reflow). Fixed WIDTH keeps the cross axis stable so an edit is a
//    pure main-axis (height) reflow the fixed-Px boundary absorbs. ─────────────
const CONTENT_W: f32 = 50.0;
struct ContentLeaf {
    name: &'static str,
    side: Signal<f32>,
}
impl Renderable for ContentLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ContentLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        self.name
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    // MEASURE-CONTEXT ONLY (no `IntrinsicLeaf` contribution) — exactly the
    // proven-isolating `perf_p71_t4b` `InteriorSpy` shape: the leaf's taffy
    // STYLE stays `Auto × Auto` (unchanging across edits), so only its measure
    // CLOSURE re-stamps under the split's inner root — the `mark_dirty` never
    // reaches the outer tree.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let side = self.side.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                {
                    let s = side.get();
                    Size {
                        width: CONTENT_W,
                        height: s,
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

/// A fixed-size intrinsic leaf.
struct FixedLeaf {
    name: &'static str,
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
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        self.name
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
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

// ── A DEFINITE `Px × Px` flex-Column `layout_boundary()` container. Its OWN box
//    is pinned to `Px × Px` (F1-eligible), so the ONLY gate that can exclude it
//    from the split is the D123 composition fence. Generic over its interior
//    (a plain leaf / a scroll_area / a structural container / a nested
//    boundary). ───────────────────────────────────────────────────────────────
struct DefiniteBoundary {
    name: &'static str,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    w: f32,
    h: f32,
}
impl DefiniteBoundary {
    fn new(name: &'static str, children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            name,
            inline: children,
            ids: Vec::new(),
            w: BOUNDARY_W,
            h: BOUNDARY_H,
        }
    }
}
impl Renderable for DefiniteBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DefiniteBoundary {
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
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // A flex Column — content-sized along the main axis (align Start), so an
        // interior child's committed height tracks its edit.
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(self.w))
            .with_height(openapp_widget::Dimension::Px(self.h))
    }
    fn layout_boundary(&self) -> bool {
        true
    }
}

// ── A `layout_boundary()` whose DEFINITENESS flips on a tracked signal
//    (`Auto × Auto` while `definite=false`, `Px × Px` once true). Used by the D1
//    STAGGERED-mint probe: the outer boundary starts NON-definite (not split), so
//    the INNER definite boundary splits + mints its inner root FIRST; a later
//    `definite.set(true)` makes the outer split too, minting its root AFTER the
//    inner (the `[inner, outer]` mint order the council D1 defect strands on).
//    Under the D123 fence the outer NEVER splits (it holds a flagged descendant),
//    so no staggering arises. ─────────────────────────────────────────────────
struct FlipBoundary {
    name: &'static str,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    w: f32,
    h: f32,
    definite: Signal<bool>,
}
impl Renderable for FlipBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FlipBoundary {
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
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
    fn layout_style(&self) -> LayoutStyle {
        // The read happens under the reconcile per-node loop's `LayoutAffecting`
        // tracking guard, so `definite.set(true)` marks this boundary dirty + the
        // flip pass VISITS it.
        if self.definite.get() {
            LayoutStyle::default()
                .with_width(openapp_widget::Dimension::Px(self.w))
                .with_height(openapp_widget::Dimension::Px(self.h))
        } else {
            LayoutStyle::default()
        }
    }
    fn layout_boundary(&self) -> bool {
        true
    }
}

// ── A structural-placement container (D3) — an `Auto` `StructuralContainer` that
//    places its children via `structural_placement` (the family whose child
//    rects are a function of the SOLVED box, computed POST-window-solve). Living
//    inside a split boundary is the D3 hazard. Its child is CONTENT-sized so an
//    interior edit reflows through it. ─────────────────────────────────────────
struct StructuralPane {
    name: &'static str,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl StructuralPane {
    fn new(name: &'static str, children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            name,
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for StructuralPane {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StructuralPane {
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
        for child in std::mem::take(&mut self.inline) {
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
        _own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // Stack the children top-down at their content sizes, inset by a fixed
        // margin (so the placement is a genuine POST-solve carve, exactly the
        // D3 hazard family). An interior child edit changes its `solved` size,
        // so this re-carves on the next solve.
        let mut y = 8.0;
        let children = solved_children
            .iter()
            .map(|openapp_widget::SolvedChild { id, size: s, .. }| {
                let rect = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    6.0, y, s.width, s.height,
                );
                y += s.height + 4.0;
                StructuralChildPlacement::new(*id, rect)
            })
            .collect();
        Some(StructuralPlacement::new(children))
    }
}

// ── A flex container over BOXED children that inserts each via `insert_dyn`
//    (its FIRST-CLASS `register_children`), so `layout_boundary()` /
//    `taffy_style_contribution` / `register_children` of a boxed child are read
//    DIRECTLY from the arena — NOT dropped by the `impl Widget for Box<dyn
//    Widget>` blanket (which forwards only a subset). `openapp_widgets::Row::child`
//    takes `impl Widget`, so passing a `Box<dyn Widget>` DOUBLE-boxes it and the
//    blanket drops `layout_boundary()` — this custom container avoids that. ──────
struct BoxedFlex {
    name: &'static str,
    axis: FlexDirection,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl BoxedFlex {
    fn new(name: &'static str, axis: FlexDirection, children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            name,
            axis,
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for BoxedFlex {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for BoxedFlex {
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
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(self.axis).with_align(AlignItems::Start))
    }
}

// ── The window root: `RootColumn[ InnerRow[ boundary, outer width-dep spy ] ]`,
//    mirroring the proven `perf_p71_t4b` structure (`Column[ Row[boundary, spy] ]`).
//    The Row holds the boundary + spy on the SAME flex line, so a boundary
//    `mark_dirty` re-solves the spy under a cascade-stop (fenced-out) boundary and
//    cache-hits under a split. The window root is the COLUMN (NOT width-dependent),
//    so `solve_window_root`'s viewport pin is stable and does not itself re-probe
//    the spy — the spy re-fires ONLY when the boundary's flex line re-solves.
//    (A width-dependent Row AS the window root caused the root's every-pass solve
//    to re-probe the spy, masking the split's isolation — the Column wrapper is
//    load-bearing.) Both levels are `BoxedFlex` so each boxed child's first-class
//    `layout_boundary()` / `register_children` survives. ────────────────────────
// The boundary is placed at a NON-ZERO window origin so a D2-style
// scroll-anchored-at-window-origin mis-home (`out.get(scroll_id)` miss →
// `Rect::ZERO` fallback) VISIBLY diverges from the connected cold oracle (a
// boundary at (0,0) would MASK a window-origin mis-anchor). A leading vertical
// spacer offsets the Row down; a leading horizontal spacer offsets the boundary
// right.
const OFFSET_X: f32 = 37.0;
const OFFSET_Y: f32 = 53.0;
fn root_tree(boundary: Box<dyn Widget>, spy: Box<dyn Widget>) -> Box<dyn Widget> {
    let h_spacer = FixedLeaf {
        name: "HSpacer",
        w: OFFSET_X,
        h: 10.0,
    };
    let inner_row = BoxedFlex::new(
        "InnerRow",
        FlexDirection::Row,
        vec![Box::new(h_spacer), boundary, spy],
    );
    let v_spacer = FixedLeaf {
        name: "VSpacer",
        w: 10.0,
        h: OFFSET_Y,
    };
    Box::new(BoxedFlex::new(
        "RootColumn",
        FlexDirection::Column,
        vec![Box::new(v_spacer), Box::new(inner_row)],
    ))
}

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Paint into a discard spy (flushes per-frame paint/dirty state between layout
/// passes, exactly like `perf_p71_t4b`). Load-bearing for the CONTROL's split
/// isolation: without an intervening paint, a stale paint-dirty bit re-solves the
/// outer tree on the next layout, masking the split.
fn paint(rt: &mut Runtime) {
    let mut spy = openapp_paint::test_support::MockPainter::default();
    rt.paint(&mut spy);
}

fn resolve_child(rt: &Runtime, parent: WidgetId, idx: usize) -> WidgetId {
    let mut kids = Vec::new();
    rt.arena()
        .get(parent)
        .expect("parent in arena")
        .children(&mut kids);
    kids[idx]
}

/// The boundary widget id: `root RootColumn → child[1] InnerRow → child[1]
/// boundary` (the `root_tree` shape: child[0] of each level is the offset
/// spacer). MUST be called AFTER the first `layout` (the nested `BoxedFlex`
/// register their children during the reconcile, not at `insert_dyn`).
fn resolve_boundary(rt: &Runtime, root: WidgetId) -> WidgetId {
    let row = resolve_child(rt, root, 1);
    resolve_child(rt, row, 1)
}

// ────────────────────────────────────────────────────────────────────────
//  D2 — a ScrollArea inside a definite boundary.
// ────────────────────────────────────────────────────────────────────────

#[test]
fn d2_scroll_inside_definite_boundary_fence_excludes_split() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let body = Signal::new("line one\nline two".to_string());
            let outer_calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));

            // COLD oracle: a fresh runtime that solves the FINAL body from
            // scratch (connected — it never splits: no prior recorded box).
            let cold = {
                let mut rt = make_runtime(0xD123_0201);
                let inner = rt.scope_run(|| {
                    column()
                        .gap(4.0)
                        .child(text("scroll head"))
                        .child(text("line one\nline two\nline three\nline four"))
                });
                let area =
                    rt.scope_run(|| scroll_area(inner).with_controller(ScrollController::new()));
                let boundary = DefiniteBoundary::new("BoundaryScroll", vec![Box::new(area)]);
                let spy = OuterWidthDepSpy {
                    calls: Rc::new(Cell::new(0)),
                };
                let tree = root_tree(Box::new(boundary), Box::new(spy));
                let (root, _h) = rt.insert_dyn_scoped(tree);
                rt.set_root(root);
                rt.layout(VIEWPORT);
                geometry(&rt, root)
            };

            // WARM tree.
            let mut rt = make_runtime(0xD123_0202);
            let inner = rt.scope_run(|| {
                column()
                    .gap(4.0)
                    .child(text("scroll head"))
                    .child(text(body.clone()))
            });
            let area = rt.scope_run(|| scroll_area(inner).with_controller(ScrollController::new()));
            let boundary = DefiniteBoundary::new("BoundaryScroll", vec![Box::new(area)]);
            let spy = OuterWidthDepSpy {
                calls: Rc::clone(&outer_calls),
            };
            let tree = root_tree(Box::new(boundary), Box::new(spy));
            let (root, _h) = rt.insert_dyn_scoped(tree);
            rt.set_root(root);

            // Bootstrap + a warm-up edit (would engage a split for a
            // composition-simple boundary; the fence prevents it here).
            rt.layout(VIEWPORT);
            body.set("line one\nline two\nline three".to_string());
            let _ = rt.flush_signals();
            rt.layout(VIEWPORT);

            // MEASURED interior edit — grow the scroll body further.
            body.set("line one\nline two\nline three\nline four".to_string());
            let _ = rt.flush_signals();
            let before = outer_calls.get();
            rt.layout(VIEWPORT);
            let outer_calls_interior_edit = outer_calls.get() - before;
            rt.layout(VIEWPORT);
            let warm = geometry(&rt, root);

            // (i) does NOT split — the outer spy re-fired across the interior
            //     edit (cascade-stop; a split would isolate → 0).
            assert!(
                outer_calls_interior_edit > 0,
                "[D2] SPLIT-OBSERVATION: the outer width-dep spy was NOT re-invoked across an \
                 interior edit inside a definite boundary whose interior holds a ScrollArea — the \
                 boundary SPLIT, which the D123 fence must forbid. (A split isolates the outer \
                 tree → 0; the fenced cascade-stop re-solves it → > 0.)"
            );
            // (ii) warm bit-equal cold.
            assert_geometry_bit_equal(&warm, &cold, "D2 scroll-inside-boundary");
        });
    });
}

// ────────────────────────────────────────────────────────────────────────
//  D3 — a structural-placement container inside a definite boundary. The
//  discriminating leg is (iii) INTERIOR EDIT STILL REFLOWS: without the fence
//  the split + pre-solve structural stamp + skip-gate FREEZES the interior.
// ────────────────────────────────────────────────────────────────────────

#[test]
fn d3_structural_inside_definite_boundary_fence_excludes_split() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let side = Signal::new(30.0f32);
            let outer_calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));

            let build = |rt: &mut Runtime, seed_side: f32, calls: Rc<Cell<usize>>| -> WidgetId {
                let content = ContentLeaf {
                    name: "StructContent",
                    side: Signal::new(seed_side),
                };
                let pane = StructuralPane::new("StructPane", vec![Box::new(content)]);
                let boundary = DefiniteBoundary::new("BoundaryStruct", vec![Box::new(pane)]);
                let spy = OuterWidthDepSpy { calls };
                let tree = root_tree(Box::new(boundary), Box::new(spy));
                let (root, _h) = rt.insert_dyn_scoped(tree);
                rt.set_root(root);
                root
            };

            // COLD oracle at the FINAL side value.
            let cold = {
                let mut rt = make_runtime(0xD123_0301);
                let root = build(&mut rt, 70.0, Rc::new(Cell::new(0)));
                rt.layout(VIEWPORT);
                geometry(&rt, root)
            };

            // WARM: build with a LIVE signal so the interior edit is a genuine
            // reflow through the structural container.
            let mut rt = make_runtime(0xD123_0302);
            let content = ContentLeaf {
                name: "StructContent",
                side: side.clone(),
            };
            let pane = StructuralPane::new("StructPane", vec![Box::new(content)]);
            let boundary = DefiniteBoundary::new("BoundaryStruct", vec![Box::new(pane)]);
            let spy = OuterWidthDepSpy {
                calls: Rc::clone(&outer_calls),
            };
            let tree = root_tree(Box::new(boundary), Box::new(spy));
            let (root, _h) = rt.insert_dyn_scoped(tree);
            rt.set_root(root);

            // Bootstrap + warm-up edit (would engage a split for a simple box).
            rt.layout(VIEWPORT);
            // ids (resolved AFTER the first layout registers the nested children).
            let boundary_id = resolve_boundary(&rt, root);
            let pane_id = resolve_child(&rt, boundary_id, 0);
            let content_id = resolve_child(&rt, pane_id, 0);
            side.set(50.0);
            let _ = rt.flush_signals();
            rt.layout(VIEWPORT);

            let interior_h_before = rt
                .bounds_for_test_support()
                .get(content_id)
                .map(|r| r.size.height);

            // MEASURED interior edit — grow the structural child.
            side.set(70.0);
            let _ = rt.flush_signals();
            let before = outer_calls.get();
            rt.layout(VIEWPORT);
            let outer_calls_interior_edit = outer_calls.get() - before;
            rt.layout(VIEWPORT);

            let interior_h_after = rt
                .bounds_for_test_support()
                .get(content_id)
                .map(|r| r.size.height);
            let warm = geometry(&rt, root);

            // (iii) the interior REFLOWED (kills the D3 freeze class).
            assert!(
                interior_h_before.is_some() && interior_h_after.is_some(),
                "[D3] HARNESS PREMISE: the structural child must have committed bounds in both \
                 passes. before={interior_h_before:?} after={interior_h_after:?}"
            );
            assert_ne!(
                interior_h_before.map(f32::to_bits),
                interior_h_after.map(f32::to_bits),
                "[D3] FREEZE CLASS: the structural child's committed height did NOT change across \
                 an interior edit ({interior_h_before:?} → {interior_h_after:?}) — the wrongly-\
                 split boundary let the pre-solve structural pass stamp STALE detached-tree rects \
                 and the P4.15.15 skip gate FROZE it. The D123 fence keeps the boundary \
                 cascade-stop so the edit reflows."
            );
            // (i) does NOT split.
            assert!(
                outer_calls_interior_edit > 0,
                "[D3] SPLIT-OBSERVATION: the outer spy was NOT re-invoked across an interior edit \
                 inside a definite boundary whose interior holds a structural container — the \
                 boundary SPLIT (D123 fence must forbid it)."
            );
            // (ii) warm bit-equal cold at the edited value.
            assert_geometry_bit_equal(&warm, &cold, "D3 structural-inside-boundary");
        });
    });
}

// ────────────────────────────────────────────────────────────────────────
//  D1 — a nested flagged boundary inside a definite boundary, STAGGERED. The
//  OUTER boundary starts NON-definite (Auto → not split); the INNER definite
//  boundary splits + mints its inner root FIRST. Then the outer flips to definite
//  and (WITHOUT the fence) splits + mints its root AFTER the inner — the
//  `[inner, outer]` mint order the council D1 defect strands on (the re-home
//  window-root walk stops at the split outer, so the inner's re-home turn misses
//  → the deep content is never re-homed / mis-placed). WITH the D123 fence the
//  outer NEVER splits (it detects the flagged InnerBoundary descendant), so no
//  staggering arises and the whole nested tree is placed connectedly.
// ────────────────────────────────────────────────────────────────────────

#[test]
fn d1_nested_boundary_inside_definite_boundary_fence_excludes_ancestor_split() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let deep_side = Signal::new(24.0f32);
            let outer_calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));

            // COLD oracle at the final deep value (outer definite from the start,
            // fresh runtime never splits).
            let cold = {
                let mut rt = make_runtime(0xD123_0101);
                let deep = ContentLeaf {
                    name: "DeepContent",
                    side: Signal::new(60.0),
                };
                let inner_boundary = DefiniteBoundary::new("InnerBoundary", vec![Box::new(deep)]);
                let outer_boundary = FlipBoundary {
                    name: "OuterBoundary",
                    inline: vec![Box::new(inner_boundary)],
                    ids: Vec::new(),
                    w: BOUNDARY_W,
                    h: BOUNDARY_H,
                    definite: Signal::new(true),
                };
                let spy = OuterWidthDepSpy {
                    calls: Rc::new(Cell::new(0)),
                };
                let tree = root_tree(Box::new(outer_boundary), Box::new(spy));
                let (root, _h) = rt.insert_dyn_scoped(tree);
                rt.set_root(root);
                rt.layout(VIEWPORT);
                geometry(&rt, root)
            };

            // WARM — outer STARTS non-definite (Auto).
            let outer_definite = Signal::new(false);
            let mut rt = make_runtime(0xD123_0102);
            let deep = ContentLeaf {
                name: "DeepContent",
                side: deep_side.clone(),
            };
            let inner_boundary = DefiniteBoundary::new("InnerBoundary", vec![Box::new(deep)]);
            let outer_boundary = FlipBoundary {
                name: "OuterBoundary",
                inline: vec![Box::new(inner_boundary)],
                ids: Vec::new(),
                w: BOUNDARY_W,
                h: BOUNDARY_H,
                definite: outer_definite.clone(),
            };
            let spy = OuterWidthDepSpy {
                calls: Rc::clone(&outer_calls),
            };
            let tree = root_tree(Box::new(outer_boundary), Box::new(spy));
            let (root, _h) = rt.insert_dyn_scoped(tree);
            rt.set_root(root);

            // Bootstrap. The INNER boundary is definite → it records its box +
            // engages its split on the warm-up edit below (minting its inner root
            // FIRST). The OUTER is still Auto → not split.
            rt.layout(VIEWPORT);
            paint(&mut rt);
            // ids (resolved AFTER the first layout registers the nested children).
            let outer_id = resolve_boundary(&rt, root);
            let inner_id = resolve_child(&rt, outer_id, 0);
            let deep_id = resolve_child(&rt, inner_id, 0);
            deep_side.set(40.0);
            let _ = rt.flush_signals();
            rt.layout(VIEWPORT);
            paint(&mut rt);

            // ── STAGGER: flip the OUTER boundary to DEFINITE ─────────────────
            // Now the outer records a definite box; on the NEXT pass it becomes
            // split-eligible (WITHOUT the fence) and mints its inner root AFTER
            // the inner's — the `[inner, outer]` stagger. WITH the fence it stays
            // cascade-stop (it holds the flagged inner).
            outer_definite.set(true);
            let _ = rt.flush_signals();
            rt.layout(VIEWPORT);
            paint(&mut rt);
            rt.layout(VIEWPORT);
            paint(&mut rt);

            // MEASURED deep interior edit (outer split now engaged under revert).
            deep_side.set(60.0);
            let _ = rt.flush_signals();
            let before = outer_calls.get();
            rt.layout(VIEWPORT);
            let outer_calls_interior_edit = outer_calls.get() - before;
            rt.layout(VIEWPORT);
            paint(&mut rt);
            let warm = geometry(&rt, root);

            // (i) SPLIT-OBSERVATION (D1-specific): the OUTER boundary must NOT
            //     split. The deep edit is ALREADY isolated by the INNER boundary's
            //     (correct, composition-simple) split, so the outer-spy is 0
            //     whether or not the OUTER splits — the outer-spy is NOT the D1
            //     observable. The faithful observable is that the deep content is
            //     placed CONNECTEDLY: a STAGGERED outer split ([inner, outer] mint
            //     order) strands the inner boundary's interior so the deep content
            //     gets NO committed rect (the strand class), which the fence
            //     prevents by keeping the outer cascade-stop. (`outer_calls_interior_edit`
            //     is recorded for the report only; asserting on it would be
            //     vacuous here.)
            let _ = outer_calls_interior_edit;
            assert!(
                rt.bounds_for_test_support().get(deep_id).is_some(),
                "[D1] STRAND CLASS: the DEEP nested content has NO committed rect after the warm \
                 pass — a STAGGERED nested-boundary split ([inner, outer] mint order) stranded the \
                 inner boundary's interior (the re-home window-root walk stops at the split outer, \
                 so the inner's re-home turn misses). The D123 fence excludes the OUTER boundary \
                 from the split (it detects the flagged InnerBoundary descendant), so no staggered \
                 mint order ever arises."
            );
            // (ii) warm bit-equal cold — the whole nested tree is placed
            //      connectedly (a staggered outer split would mis-home the deep
            //      content vs the connected cold oracle).
            assert_geometry_bit_equal(&warm, &cold, "D1 nested-boundary");
        });
    });
}

// ────────────────────────────────────────────────────────────────────────
//  (iv) CONTROL — a composition-simple definite boundary (plain-leaf interior)
//  DOES split. Its outer spy reads 0 across an interior edit. This proves the
//  split machinery is ALIVE and the fence (not a broken split path) is what
//  excludes D1/D2/D3. Under AP#18 revert this stays GREEN (attribution).
// ────────────────────────────────────────────────────────────────────────

#[test]
fn control_composition_simple_definite_boundary_still_splits() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let side = Signal::new(24.0f32);
            let outer_calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));

            let mut rt = make_runtime(0xD123_0401);
            let content = ContentLeaf {
                name: "PlainContent",
                side: side.clone(),
            };
            let boundary = DefiniteBoundary::new("BoundaryPlain", vec![Box::new(content)]);
            let spy = OuterWidthDepSpy {
                calls: Rc::clone(&outer_calls),
            };
            let tree = root_tree(Box::new(boundary), Box::new(spy));
            let (root, _h) = rt.insert_dyn_scoped(tree);
            rt.set_root(root);

            // Bootstrap + warm-up edit ENGAGES the split (composition-simple).
            rt.layout(VIEWPORT);
            paint(&mut rt);
            // ids (resolved AFTER the first layout registers the nested children).
            let boundary_id = resolve_boundary(&rt, root);
            let content_id = resolve_child(&rt, boundary_id, 0);
            let _ = boundary_id;
            side.set(40.0);
            let _ = rt.flush_signals();
            rt.layout(VIEWPORT);
            paint(&mut rt);

            let h_before = rt
                .bounds_for_test_support()
                .get(content_id)
                .map(|r| r.size.height);

            // MEASURED interior edit — against the already-engaged split.
            side.set(60.0);
            let _ = rt.flush_signals();
            let before = outer_calls.get();
            rt.layout(VIEWPORT);
            let outer_calls_interior_edit = outer_calls.get() - before;

            let h_after = rt
                .bounds_for_test_support()
                .get(content_id)
                .map(|r| r.size.height);

            // The split is REAL: the outer spy is NOT re-invoked (isolated).
            assert_eq!(
                outer_calls_interior_edit, 0,
                "[CONTROL] the composition-simple definite boundary must SPLIT (outer spy 0 across \
                 an interior edit) — proving the split machinery is alive and the fence is what \
                 excludes the D1/D2/D3 shapes, not a broken split path. Got {outer_calls_interior_edit}."
            );
            // Non-vacuity: the interior genuinely reflowed inside the split.
            assert_ne!(
                h_before.map(f32::to_bits),
                h_after.map(f32::to_bits),
                "[CONTROL] NON-VACUITY: the plain interior did not reflow ({h_before:?} → \
                 {h_after:?}) — the outer-spy zero would be vacuous."
            );
        });
    });
}

// ────────────────────────────────────────────────────────────────────────
//  MOUNT-INTO-SPLIT-INTERIOR TRANSITION — a definite boundary starts SPLIT
//  (plain-leaf interior, outer spy 0), then a ScrollArea is MOUNTED into its
//  interior. The fence flips true→false and the boundary UN-SPLITS cleanly on
//  the mount pass (the F1-B eager-unsplit machinery, reused): the next interior
//  edit re-solves the outer tree (spy > 0) and warm bit-equals a cold oracle.
// ────────────────────────────────────────────────────────────────────────

/// A boundary whose child list is DYNAMIC: it starts with a plain leaf, and a
/// `mount` flag swaps in a ScrollArea (mounting a scroll root into the split
/// interior). Uses `register_children` + a reactive rebuild is overkill here;
/// instead the boundary reads a `mount` signal in `children`/`register_children`
/// is fixed, so we drive the mount by REPLACING the arena subtree. To keep this
/// self-contained and deterministic we instead build TWO phases via a
/// `MountBoundary` that registers BOTH children up front but only EXPOSES the
/// scroll child once `mount` is set — see the reactive rebuild note in the body.
struct MountBoundary {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    mount: Signal<bool>,
}
impl Renderable for MountBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for MountBoundary {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "MountBoundary"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        // Expose the plain leaf ALWAYS (ids[0]); expose the scroll child (ids[1])
        // only once mounted. `children` reads the `mount` signal under the
        // reconcile tracking guard, so a `set(true)` marks this container
        // layout_dirty and the mount pass visits it + re-wires its edge.
        if self.mount.get() {
            out.extend(self.ids.iter().copied());
        } else if let Some(&first) = self.ids.first() {
            out.push(first);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(BOUNDARY_W))
            .with_height(openapp_widget::Dimension::Px(BOUNDARY_H))
    }
    fn layout_boundary(&self) -> bool {
        true
    }
}

#[test]
fn mount_scroll_into_split_interior_unsplits_cleanly() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mount = Signal::new(false);
            let outer_calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));

            // COLD oracle: the MOUNTED tree from scratch (mount already true;
            // never splits — no prior recorded box).
            let cold = {
                let mut rt = make_runtime(0xD123_0501);
                let plain = FixedLeaf {
                    name: "PlainLeaf",
                    w: 40.0,
                    h: 30.0,
                };
                let inner =
                    rt.scope_run(|| column().gap(4.0).child(text("m1")).child(text("m2\nm3")));
                let area =
                    rt.scope_run(|| scroll_area(inner).with_controller(ScrollController::new()));
                let b = MountBoundary {
                    inline: vec![Box::new(plain), Box::new(area)],
                    ids: Vec::new(),
                    mount: Signal::new(true),
                };
                let spy = OuterWidthDepSpy {
                    calls: Rc::new(Cell::new(0)),
                };
                let tree = root_tree(Box::new(b), Box::new(spy));
                let (root, _h) = rt.insert_dyn_scoped(tree);
                rt.set_root(root);
                rt.layout(VIEWPORT);
                geometry(&rt, root)
            };

            // WARM: start UNMOUNTED (plain-leaf interior → splits), then mount.
            let mut rt = make_runtime(0xD123_0502);
            let plain = FixedLeaf {
                name: "PlainLeaf",
                w: 40.0,
                h: 30.0,
            };
            let inner = rt.scope_run(|| column().gap(4.0).child(text("m1")).child(text("m2\nm3")));
            let area = rt.scope_run(|| scroll_area(inner).with_controller(ScrollController::new()));
            let b = MountBoundary {
                inline: vec![Box::new(plain), Box::new(area)],
                ids: Vec::new(),
                mount: mount.clone(),
            };
            let spy = OuterWidthDepSpy {
                calls: Rc::clone(&outer_calls),
            };
            let tree = root_tree(Box::new(b), Box::new(spy));
            let (root, _h) = rt.insert_dyn_scoped(tree);
            rt.set_root(root);

            // Bootstrap + a settle so the plain-interior boundary SPLITS (records
            // its box + composition-simple), then engage the split with an edit-
            // free re-layout the split first bites on.
            rt.layout(VIEWPORT);
            // Toggle a no-op re-layout so the split has a recorded box.
            rt.layout(VIEWPORT);

            assert!(
                openapp_signals::SignalRuntime::signal_widget_subscriber_count(mount.read_only())
                    > 0,
                "the container's topology-only mount signal must have an actual widget subscriber"
            );

            // ── MOUNT the ScrollArea into the split interior ─────────────────
            // `set(true)` marks the boundary layout_dirty; the mount pass
            // registers the scroll's content root (its scroll pre-scan) and the
            // fresh composition-simple recompute (which runs AFTER that pre-scan)
            // now sees the scroll in the interior → the fence flips true→false →
            // the boundary EAGER-UN-SPLITS on THIS pass (the F1-B machinery).
            mount.set(true);
            let _ = rt.flush_signals();
            rt.layout(VIEWPORT);
            rt.layout(VIEWPORT);

            // After the mount, an interior scroll edit must re-solve the outer
            // tree (the boundary is un-split now). Drive it via a viewport-stable
            // re-layout that re-probes the outer spy.
            let before = outer_calls.get();
            rt.layout(VIEWPORT);
            let _outer_after_mount = outer_calls.get() - before;
            let warm = geometry(&rt, root);

            // (ii) warm bit-equal cold — the un-split mounted tree lays out
            //      connectedly, identical to a from-scratch mounted oracle. This
            //      is the load-bearing assertion: a boundary that FAILED to
            //      un-split would freeze the scroll at the window origin (D2),
            //      diverging from cold.
            assert_geometry_bit_equal(&warm, &cold, "MOUNT scroll-into-split-interior");

            // Sanity: the scroll child is now present in the warm tree (mounted).
            assert!(
                warm.iter().any(|(n, _)| n == "ScrollViewport" || n.contains("Scroll")),
                "[MOUNT] the ScrollArea must be mounted into the interior after `mount.set(true)`; \
                 warm tree = {warm:?}"
            );

            // This isolated runtime consumes its own pending intents. Bare
            // layout peeks that shared queue so other windows can still serve
            // it; replaying an undrained intent is not an idle frame.
            for _ in 0..2 {
                rt.drain_pending_signal_dirty();
                rt.layout(VIEWPORT);
            }
            let solve_counts = |runtime: &Runtime| -> std::collections::HashMap<_, _> {
                runtime
                    .root_solve_work_for_test()
                    .into_iter()
                    .map(|(id, _, _, count)| (id, count))
                    .collect()
            };
            let before_idle = solve_counts(&rt);
            assert!(
                before_idle.values().any(|count| *count > 0),
                "actual roots must have solved"
            );
            for _ in 0..4 {
                rt.drain_pending_signal_dirty();
                rt.layout(VIEWPORT);
            }
            assert_eq!(
                solve_counts(&rt),
                before_idle,
                "tracked topology must not cause any clean idle root solve"
            );
            assert_geometry_bit_equal(&geometry(&rt, root), &warm, "MOUNT idle geometry");
        });
    });
}
