//! Phase 7.1 **T4-b F1 fix** — an AUTO-SIZED flagged `layout_boundary()` whose
//! interior content GROWS must reflow exactly like a from-scratch (cold) solve:
//! the boundary GROWS and the sibling below it MOVES, WARM bit-equal to COLD.
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ MANDATORY F1 WITNESS (a). Authored GREEN (is_red = false): it PASSES ║
//! ║ after the F1 fix (an Auto/non-definite flagged boundary is EXCLUDED  ║
//! ║ from the p7-1-32 boundary-root split, keeping p7-1-30's T4-a         ║
//! ║ cascade-stop ONLY — so taffy's own `mark_dirty` still reaches the    ║
//! ║ taffy root and the outer solve re-sizes the boundary naturally:      ║
//! ║ "missed optimization, never frozen", the docs contract). It goes RED ║
//! ║ under AP#18 revert-replay (revert the eligibility restriction → the  ║
//! ║ Auto boundary becomes split-eligible → the fixed proxy FREEZES its   ║
//! ║ box at pass-1 (50×40) → the boundary never grows, the sibling never  ║
//! ║ moves, the interior overflows the box → warm ≠ cold).                ║
//! ║ DO NOT delete / `#[ignore]` / weaken `to_bits` equality / swap the   ║
//! ║ fresh-runtime COLD oracle for a same-runtime re-pass.                 ║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                             ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # The council-F1 probe topology (verbatim)
//!
//! ```text
//!   root Column
//!     ├─ AutoBoundary(flag = true, flex Column, Start)   ← the boundary
//!     │    └─ GrowingLeaf  (content h = 40 + 25·v, w = 50)
//!     └─ FixedLeaf  (the sibling BELOW the boundary)
//! ```
//!
//! The boundary is `layout_boundary() -> true` but its OWN box is
//! **Auto × Auto** (a flex `Column` with NO `layout_style` width/height), so
//! its size is CONTENT-DERIVED — it is a NON-DEFINITE boundary the F1
//! restriction EXCLUDES from the boundary-root split. The interior leaf's
//! height tracks a `LayoutAffecting` signal `v` (`h = 40 + 25·v`), so a
//! `set(v)` grows the interior; because the boundary is Start-aligned and
//! content-sized on its main (vertical) axis, the boundary's own height MUST
//! grow to `40 + 25·v` and the sibling below it MUST move down by the same.
//!
//! The council proved the *pre-fix* defect on exactly this shape: after
//! `settle(v=0)` + 3 edits to `v=5`, the WARM boundary stayed **50×40**
//! (frozen at pass-1, the fixed-proxy echo), the sibling stayed at `y=40`,
//! and the interior was committed at `165` — OVERFLOWING the box and
//! OVERLAPPING the sibling — while the COLD oracle put the boundary at
//! **50×165** and the sibling at `y=165`. This witness pins that the fix
//! makes WARM == COLD: the boundary grows, the sibling moves, nothing
//! overflows.
//!
//! # Band-aid- / vacuity-immune
//!
//! The COLD side is a FRESH runtime (nothing cached, nothing to skip), so no
//! nothing-dirty skip gate can vacuate the compare. Equality is `f32::to_bits`
//! on all four rect fields for EVERY widget (boundary + interior + sibling +
//! root). Explicit GROW / MOVE gates (the boundary's committed height changed
//! across the sequence, and the cold boundary is ≈50×165 not ≈50×40) prove the
//! compare targets a genuinely-recomputed state, not a frozen one.
//!
//! # Seam
//!
//! Rects via `Runtime::bounds_for_test_support().get(id)` (never
//! `bounds_snapshot_for_test`, Defect E); ids from the recursive
//! `Widget::children` walk from `Runtime::root()`. Fresh-arena id allocation
//! is deterministic, so warm and cold enumerate the IDENTICAL id set
//! (asserted).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena};

/// Bit-pattern equality on all four rect fields via `f32::to_bits` (do NOT
/// weaken to an approximate compare, per the banner).
fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

const LEAF_W: f32 = 50.0;
/// Interior content height as a function of the signal `v` (the council probe:
/// `h = 40 + 25·v`). Every distinct `v` is a distinct size → a genuine reflow.
fn interior_height(v: u32) -> f32 {
    40.0 + 25.0 * (v as f32)
}

const SIBLING_W: f32 = 30.0;
const SIBLING_H: f32 = 20.0;

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 800.0,
};

// ── Fixtures ──────────────────────────────────────────────────────────

/// The INTERIOR content leaf: `w = 50`, `h = 40 + 25·v`, `v` a
/// `LayoutAffecting` signal read in `measure_context` (registers the edge, so
/// `set` marks it `layout_dirty`) AND `layout()` / `taffy_style_contribution`
/// (Auto content leaf). A distinct `v` is a distinct size.
struct GrowingLeaf {
    v: Signal<u32>,
}
impl Renderable for GrowingLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for GrowingLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GrowingLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let v = self.v.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: LEAF_W,
                    height: interior_height(v.get()),
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// The AUTO-sized flagged boundary: a flex `Column` (`align_items: Start`,
/// content-sized on its main axis) that declares `layout_boundary() -> true`
/// but carries NO `layout_style` width/height — so its OWN box is
/// **Auto × Auto** (content-derived), the NON-DEFINITE case the F1 restriction
/// EXCLUDES from the boundary-root split. Wraps the single growing leaf.
struct AutoBoundary {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Renderable for AutoBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for AutoBoundary {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "AutoBoundary"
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
        // A flex Column, Start-aligned (no main-axis stretch), so it is
        // content-sized on its vertical main axis → its own box GROWS with the
        // interior. NO `layout_style` size ⇒ the reconciler's non-root
        // size-unpin leaves it Auto × Auto (the NON-DEFINITE box F1 excludes).
        Some(
            TaffyStyleContribution::flex(openapp_widget::FlexDirection::Column)
                .with_align(openapp_widget::AlignItems::Start),
        )
    }
    fn layout_boundary(&self) -> bool {
        true
    }
}

/// The SIBLING below the boundary: a fixed leaf whose `y` is downstream of the
/// boundary's committed height — a frozen boundary leaves it at the wrong `y`.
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
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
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

/// The ROOT: a flex `Column` (gap 0, Start) over `[ AutoBoundary, FixedLeaf ]`.
/// A custom root so the boundary + its sibling are DIRECT flex children (the
/// sibling's `y` == the boundary's committed height).
struct RootColumn {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Renderable for RootColumn {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RootColumn {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RootColumn"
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
        Some(
            TaffyStyleContribution::flex(openapp_widget::FlexDirection::Column)
                .with_align(openapp_widget::AlignItems::Start),
        )
    }
}

fn build_tree(v: Signal<u32>) -> Box<dyn Widget> {
    let boundary = AutoBoundary {
        inline: vec![Box::new(GrowingLeaf { v })],
        ids: Vec::new(),
    };
    Box::new(RootColumn {
        inline: vec![
            Box::new(boundary),
            Box::new(FixedLeaf {
                w: SIBLING_W,
                h: SIBLING_H,
            }),
        ],
        ids: Vec::new(),
    })
}

/// `(type_name, Option<[x,y,w,h]>)` in a stable DFS order — the real geometry
/// observable (interior + boundary + sibling + root), `Send`.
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

/// Structural ids: root → [boundary, sibling]; boundary → [interior]. The
/// `interior` / `sibling` fields document the resolved structure the harness
/// asserts on (read by the geometry compare via `type_name`, not by field).
#[allow(dead_code)]
struct Ids {
    root: WidgetId,
    boundary: WidgetId,
    interior: WidgetId,
    sibling: WidgetId,
}
fn resolve_ids(runtime: &Runtime, root_id: WidgetId) -> Ids {
    let mut top = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut top);
    assert_eq!(
        top.len(),
        2,
        "HARNESS PREMISE: root must be [AutoBoundary, FixedLeaf]"
    );
    let boundary = top[0];
    let sibling = top[1];
    assert_eq!(
        runtime.arena().get(boundary).unwrap().type_name(),
        "AutoBoundary",
        "HARNESS PREMISE: root child 0 must be the AutoBoundary"
    );
    assert_eq!(
        runtime.arena().get(sibling).unwrap().type_name(),
        "FixedLeaf",
        "HARNESS PREMISE: root child 1 must be the sibling FixedLeaf"
    );
    let mut inner = Vec::new();
    runtime.arena().get(boundary).unwrap().children(&mut inner);
    assert_eq!(
        inner.len(),
        1,
        "HARNESS PREMISE: boundary must hold exactly the interior GrowingLeaf"
    );
    let interior = inner[0];
    assert_eq!(
        runtime.arena().get(interior).unwrap().type_name(),
        "GrowingLeaf",
        "HARNESS PREMISE: boundary child 0 must be the GrowingLeaf"
    );
    Ids {
        root: root_id,
        boundary,
        interior,
        sibling,
    }
}

/// WARM: build at `initial`, first solve + paint (clears DirtyBits), then for
/// each `edit` in `seq`: `set` + `flush_signals` + `layout`. Returns the final
/// geometry + the sequence of committed boundary heights (for the GROW gate).
fn run_warm(initial: u32, seq: &[u32]) -> (Geometry, Vec<f32>, f32) {
    let scope = SignalScope::new();
    scope.run(|| {
        let v = Signal::new(initial);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4711_00a1).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(v.clone()));
        runtime.set_root(root_id);
        let ids = resolve_ids(&runtime, root_id);

        // Pass 1 — first solve at `initial`.
        runtime.layout(VIEWPORT);
        let mut boundary_heights: Vec<f32> = Vec::new();
        if let Some(r) = runtime.bounds_for_test_support().get(ids.boundary) {
            boundary_heights.push(r.size.height);
        }
        // End-of-frame paint → clears every DirtyBits (production steady state).
        let mut spy = openapp_paint::test_support::MockPainter::default();
        runtime.paint(&mut spy);

        let mut current = initial;
        for &target in seq {
            v.set(target);
            let _ = runtime.flush_signals();
            runtime.layout(VIEWPORT);
            if let Some(r) = runtime.bounds_for_test_support().get(ids.boundary) {
                boundary_heights.push(r.size.height);
            }
            // Paint between edits (production steady state; each edit is the
            // only dirt for its pass).
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
            current = target;
        }

        let g = geometry(&runtime, ids.root);
        let final_bh = boundary_heights.last().copied().unwrap_or(f32::NAN);
        let _ = current;
        (g, boundary_heights, final_bh)
    })
}

/// COLD: a FRESH runtime at `final_value`, single solve — the from-scratch
/// oracle (nothing cached, nothing to skip).
fn cold_oracle(final_value: u32) -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let v = Signal::new(final_value);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4711_00a2).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(v.clone()));
        runtime.set_root(root_id);
        let ids = resolve_ids(&runtime, root_id);
        runtime.layout(VIEWPORT);
        geometry(&runtime, ids.root)
    })
}

fn find_rect(g: &Geometry, name: &str) -> [f32; 4] {
    g.iter()
        .find(|(n, _)| n == name)
        .and_then(|(_, r)| *r)
        .unwrap_or_else(|| panic!("geometry missing a committed rect for `{name}`"))
}

fn assert_warm_equals_cold(warm: &Geometry, cold: &Geometry) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "WARM/COLD EQUALITY VIOLATION: warm walked {} widgets, cold {} — identical \
         trees must enumerate identical structures.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "WARM/COLD EQUALITY VIOLATION: DFS position {i} is `{wn}` warm but `{cn}` \
             cold — structural correspondence broken."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!(
                "WARM/COLD EQUALITY VIOLATION: `{wn}` (pos {i}) has NO rect after the WARM \
                 sequence — a skip gate suppressed the bounds-commit walk."
            )
        });
        let cr = cr.unwrap_or_else(|| {
            panic!("HARNESS PREMISE BROKEN: cold `{cn}` (pos {i}) has no rect.")
        });
        assert!(
            wr.iter().all(|x| x.is_finite()) && cr.iter().all(|x| x.is_finite()),
            "WARM/COLD EQUALITY VIOLATION: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
        );
        assert!(
            rect_bits_equal(wr, cr),
            "WARM/COLD EQUALITY VIOLATION [F1]: `{wn}` (pos {i}) differs BIT-PATTERN between the \
             WARM incremental growth sequence and the COLD fresh-runtime oracle.\n  warm = {wr:?}\n  \
             cold = {cr:?}\nThe AUTO-sized flagged boundary FROZE at its pass-1 box instead of \
             growing (the F1 defect: a non-definite boundary was wrongly boundary-root-split, so \
             the fixed proxy pinned its size forever). Under the F1 fix an Auto/non-definite \
             boundary is EXCLUDED from the split and keeps T4-a cascade-stop only, so the outer \
             solve re-sizes it naturally (missed optimization, never frozen). Do NOT weaken to an \
             approximate compare; do NOT replace the cold oracle with a same-runtime re-pass."
        );
    }
    // Non-vacuity: root + boundary + interior + sibling = 4.
    assert!(
        warm.len() >= 4,
        "NON-VACUITY: only {} widgets compared (need >= 4).",
        warm.len()
    );
}

/// The council-F1 probe, exact: settle at `v=0`, then 3 edits driving to `v=5`.
/// After the sequence the AUTO boundary must have GROWN (50×165) and the
/// sibling MOVED (y=165) — WARM bit-equal to COLD.
#[test]
fn auto_boundary_interior_growth_warm_equals_cold() {
    on_main(|| {
        // settle(v=0) + 3 edits to v=5 (the exact probe cadence: distinct
        // intermediate values so each is a genuine growth reflow, ending at 5).
        let seq = [2u32, 4u32, 5u32];
        let (warm, boundary_heights, final_bh) = run_warm(0, &seq);
        let cold = cold_oracle(5);

        // ── GROW gate: the boundary's committed height genuinely GREW across
        //    the sequence (pass-1 ≈ 40, final ≈ 165). A frozen (wrongly-split)
        //    boundary would report 40 forever → this fires FIRST. ─────────────
        let first_bh = boundary_heights.first().copied().unwrap();
        assert!(
            approx(first_bh, interior_height(0)),
            "HARNESS PREMISE: pass-1 boundary height must be ≈{} (v=0), got {first_bh}.",
            interior_height(0)
        );
        assert!(
            approx(final_bh, interior_height(5)),
            "F1 FREEZE: after growing the interior to v=5 the WARM boundary's committed height is \
             {final_bh}, not ≈{} — the Auto boundary FROZE at its pass-1 box (the F1 defect: it \
             was wrongly boundary-root-split and the fixed proxy pinned its size). It must GROW \
             with its content. boundary heights across the sequence: {boundary_heights:?}",
            interior_height(5),
        );

        // ── COLD-oracle target sanity: the cold boundary IS ≈50×165 and the
        //    cold sibling IS at y≈165 (proves we compare against a genuinely
        //    recomputed grown state, not the frozen 50×40). ─────────────────
        let cold_boundary = find_rect(&cold, "AutoBoundary");
        assert!(
            approx(cold_boundary[2], LEAF_W) && approx(cold_boundary[3], interior_height(5)),
            "HARNESS PREMISE: cold boundary must be ≈{}×{} at v=5, got {cold_boundary:?}.",
            LEAF_W,
            interior_height(5)
        );
        let cold_sibling = find_rect(&cold, "FixedLeaf");
        assert!(
            approx(cold_sibling[1], interior_height(5)),
            "HARNESS PREMISE: cold sibling must sit at y≈{} (below the grown boundary), got \
             {cold_sibling:?}.",
            interior_height(5)
        );

        // ── MOVE gate: the WARM sibling MOVED to y≈165 (a frozen boundary
        //    would leave it at y≈40 → the overlap the council proved). ──────
        let warm_sibling = find_rect(&warm, "FixedLeaf");
        assert!(
            approx(warm_sibling[1], interior_height(5)),
            "F1 SIBLING OVERLAP: after the boundary grew to {}, the WARM sibling is at y={} \
             instead of ≈{} — a frozen boundary left it stacked under the pass-1 box (the \
             council's overlap). It must move down as the boundary grows. warm sibling = \
             {warm_sibling:?}",
            interior_height(5),
            warm_sibling[1],
            interior_height(5),
        );

        // ── THE LOAD-BEARING compare: WARM == COLD, bit-for-bit, every widget.
        assert_warm_equals_cold(&warm, &cold);
    });
}
