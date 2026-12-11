//! Phase 7.1 **T4-b F1 fix** — an OUTER-driven change (a viewport resize) on a
//! NON-definite (`Percent`-sized) flagged `layout_boundary()` reflows EXACTLY
//! like an UNFLAGGED tree: the flag is a genuine no-op for a boundary whose box
//! an outer change can re-size, so WARM-flagged == COLD-unflagged bit-for-bit.
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ MANDATORY F1 WITNESS (b). Authored GREEN (is_red = false): it PASSES ║
//! ║ after the F1 fix (a `Percent`/`Auto`/flex-grow boundary is NON-      ║
//! ║ definite → EXCLUDED from the p7-1-32 boundary-root split → taffy's   ║
//! ║ own outer solve re-sizes it on a viewport change, exactly as an      ║
//! ║ unflagged tree). It goes RED under AP#18 revert-replay (revert the   ║
//! ║ eligibility restriction → the Percent boundary becomes split-        ║
//! ║ eligible → the fixed proxy FREEZES its width at the pass-1 viewport  ║
//! ║ → a resize does NOT re-size it → warm-flagged ≠ cold-unflagged).     ║
//! ║ DO NOT delete / `#[ignore]` / weaken `to_bits` equality / swap the   ║
//! ║ fresh-runtime COLD oracle for a same-runtime re-pass.                 ║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                             ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # Why `Percent` / flex-grow boundaries are excluded (ruling F1)
//!
//! A `Percent`-width boundary's box depends on its PARENT's resolved width, so
//! an OUTER change (a viewport resize, a sibling removal) re-sizes it. A
//! definite (`Length×Length`) boundary can be split because "the pin IS the
//! style" — the recorded size can never diverge from truth. A `Percent` /
//! flex-grow boundary CANNOT: the fixed proxy would pin its pass-1 size and
//! FREEZE it against the very outer change that should re-size it (a two-way
//! size dependency cannot be split without same-pass iteration). So the F1
//! restriction excludes it, and it keeps p7-1-30's T4-a cascade-stop ONLY —
//! taffy's own `mark_dirty` still reaches the taffy root, so the outer solve
//! re-sizes it naturally on the resize. "Missed optimization, never frozen."
//!
//! # Topology
//!
//! ```text
//!   root RootColumn (fills the viewport)
//!     ├─ PercentBoundary(flag, width = Percent(1.0), height = Auto, Column)
//!     │    └─ GrowingLeaf (fixed content: w = 40, h = 60)
//!     └─ FixedLeaf (sibling below)
//! ```
//!
//! The boundary's WIDTH = `Percent(1.0)` (fills the root width, which is the
//! viewport width), HEIGHT = `Auto` (content). On a viewport WIDTH change the
//! boundary's committed WIDTH must track it. The interior leaf is fixed-size
//! (this leg isolates the OUTER-driven change from any interior edit).
//!
//! # The compare (band-aid- / vacuity-immune)
//!
//! Build the FLAGGED tree, warm-solve at viewport A, paint (clears DirtyBits),
//! resize to viewport B, and compare the final geometry BIT-EQUAL (`to_bits`,
//! all four fields, every widget) to a FRESH COLD runtime of the UNFLAGGED tree
//! solved directly at viewport B. If the flag is a genuine no-op for a
//! non-definite boundary, they are identical. A RESIZE gate (the flagged
//! boundary's committed width CHANGED from A to B, and equals ≈B) proves the
//! compare targets a genuinely-recomputed state; comparing against the
//! UNFLAGGED oracle proves the flag changed NOTHING.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena};

fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

const INTERIOR_W: f32 = 40.0;
const INTERIOR_H: f32 = 60.0;
const SIBLING_W: f32 = 30.0;
const SIBLING_H: f32 = 20.0;

const VIEWPORT_A: Size = Size {
    width: 400.0,
    height: 800.0,
};
const VIEWPORT_B: Size = Size {
    width: 640.0,
    height: 800.0,
};

// ── Fixtures ──────────────────────────────────────────────────────────

/// Fixed-size interior leaf (this leg isolates the outer-driven change from
/// any interior edit — the boundary's size changes ONLY because the viewport
/// did).
struct GrowingLeaf;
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
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: INTERIOR_W,
            height: INTERIOR_H,
        }))
    }
}

/// The NON-definite flagged boundary: a flex `Column` with `width =
/// Percent(1.0)` + `height = Auto` (its box depends on the outer width, so a
/// viewport resize re-sizes it). `flag` toggles `layout_boundary()`.
struct PercentBoundary {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    flag: bool,
}
impl Renderable for PercentBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PercentBoundary {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PercentBoundary"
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
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        // width = Percent(1.0) → tracks the outer (viewport) width; height =
        // Auto → content. `Percent` maps to `taffy::Dimension::Percent`, NOT
        // `Length` → NON-DEFINITE → EXCLUDED from the boundary-root split (F1).
        openapp_widget::LayoutStyle::default().with_width(openapp_widget::Dimension::Percent(1.0))
    }
    fn layout_boundary(&self) -> bool {
        self.flag
    }
}

/// The sibling below the boundary.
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

/// The root: a flex `Column` (fills the viewport) over `[ boundary, sibling ]`.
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

fn build_tree(flag: bool) -> Box<dyn Widget> {
    let boundary = PercentBoundary {
        inline: vec![Box::new(GrowingLeaf)],
        ids: Vec::new(),
        flag,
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

fn find_rect(g: &Geometry, name: &str) -> [f32; 4] {
    g.iter()
        .find(|(n, _)| n == name)
        .and_then(|(_, r)| *r)
        .unwrap_or_else(|| panic!("geometry missing a committed rect for `{name}`"))
}

/// WARM (FLAGGED): build at viewport A, solve + paint (clears DirtyBits),
/// resize to viewport B, layout. Returns (final geometry, boundary width at A,
/// boundary width at B).
fn run_warm_flagged() -> (Geometry, f32, f32) {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4712_00b1).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(true));
        runtime.set_root(root_id);

        let mut top = Vec::new();
        runtime.arena().get(root_id).unwrap().children(&mut top);
        assert_eq!(top.len(), 2, "HARNESS PREMISE: root = [boundary, sibling]");
        let boundary_id = top[0];
        assert_eq!(
            runtime.arena().get(boundary_id).unwrap().type_name(),
            "PercentBoundary",
            "HARNESS PREMISE: root child 0 is the PercentBoundary"
        );

        // Pass 1 — solve at viewport A.
        runtime.layout(VIEWPORT_A);
        let w_a = runtime
            .bounds_for_test_support()
            .get(boundary_id)
            .map(|r| r.size.width)
            .expect("boundary has pass-A bounds");
        // End-of-frame paint (clears DirtyBits — production steady state).
        let mut spy = openapp_paint::test_support::MockPainter::default();
        runtime.paint(&mut spy);

        // ── The OUTER-driven change: resize to viewport B. The boundary's
        //    Percent width must track the new viewport width. ─────────────────
        runtime.layout(VIEWPORT_B);
        let w_b = runtime
            .bounds_for_test_support()
            .get(boundary_id)
            .map(|r| r.size.width)
            .expect("boundary has pass-B bounds");

        (geometry(&runtime, root_id), w_a, w_b)
    })
}

/// COLD (UNFLAGGED): a FRESH runtime of the UNFLAGGED tree, single solve at
/// viewport B — the from-scratch oracle proving the flag changed NOTHING.
fn cold_unflagged_at_b() -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4712_00b2).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(false));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT_B);
        geometry(&runtime, root_id)
    })
}

fn assert_geometry_bit_equal(warm: &Geometry, cold: &Geometry) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "EQUALITY VIOLATION: flagged-warm walked {} widgets, unflagged-cold {} — identical \
         structures required.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "EQUALITY VIOLATION: DFS position {i} is `{wn}` flagged but `{cn}` unflagged."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!("EQUALITY VIOLATION: `{wn}` (pos {i}) has NO rect after the flagged resize.")
        });
        let cr = cr.unwrap_or_else(|| {
            panic!("HARNESS PREMISE: unflagged cold `{cn}` (pos {i}) has no rect.")
        });
        assert!(
            wr.iter().all(|x| x.is_finite()) && cr.iter().all(|x| x.is_finite()),
            "EQUALITY VIOLATION: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
        );
        assert!(
            rect_bits_equal(wr, cr),
            "EQUALITY VIOLATION [F1]: `{wn}` (pos {i}) differs BIT-PATTERN between the FLAGGED \
             warm-after-resize and the UNFLAGGED cold oracle.\n  flagged = {wr:?}\n  unflagged = \
             {cr:?}\nThe flag on a NON-definite (`Percent`) boundary was NOT a no-op — the F1 \
             defect: the Percent boundary was wrongly boundary-root-split, so the fixed proxy \
             FROZE its width at the pass-A viewport and the resize did not re-size it. Under the \
             F1 fix a Percent/flex-grow boundary is EXCLUDED from the split (kept T4-a cascade-stop \
             only), so the outer solve re-sizes it exactly as the unflagged tree. Do NOT weaken to \
             an approximate compare; do NOT replace the cold oracle with a same-runtime re-pass."
        );
    }
    // Non-vacuity: root + boundary + interior + sibling = 4.
    assert!(
        warm.len() >= 4,
        "NON-VACUITY: only {} widgets compared (need >= 4).",
        warm.len()
    );
}

/// F1 witness (b): an outer-driven change (viewport resize) on a NON-definite
/// (`Percent`) flagged boundary reflows EXACTLY as unflagged (bit-equal).
#[test]
fn percent_boundary_outer_resize_reflows_like_unflagged() {
    on_main(|| {
        let (warm, w_a, w_b) = run_warm_flagged();
        let cold = cold_unflagged_at_b();

        // ── RESIZE gate: the flagged boundary's committed width GENUINELY
        //    changed from A to B (and equals ≈B). A frozen (wrongly-split)
        //    boundary would report the pass-A width at B → this fires FIRST. ──
        assert!(
            approx(w_a, VIEWPORT_A.width),
            "HARNESS PREMISE: at viewport A the Percent(1.0) boundary width must be ≈{}, got {w_a}.",
            VIEWPORT_A.width
        );
        assert!(
            approx(w_b, VIEWPORT_B.width),
            "F1 FREEZE: after resizing to viewport B (width {}), the flagged Percent boundary's \
             committed width is {w_b}, not ≈{} — it FROZE at the pass-A width (the F1 defect: a \
             non-definite boundary wrongly split, the fixed proxy pinned its width). It must track \
             the outer width exactly as an unflagged boundary. (pass-A width was {w_a}.)",
            VIEWPORT_B.width,
            VIEWPORT_B.width,
        );
        assert!(
            !approx(w_a, w_b),
            "HARNESS PREMISE: the two viewports must give DIFFERENT boundary widths (A={w_a}, \
             B={w_b}) — else the resize does not exercise the outer-driven re-size."
        );

        // ── Oracle target sanity: the UNFLAGGED cold boundary IS ≈{B width}. ─
        let cold_boundary = find_rect(&cold, "PercentBoundary");
        assert!(
            approx(cold_boundary[2], VIEWPORT_B.width),
            "HARNESS PREMISE: unflagged cold boundary width must be ≈{} at viewport B, got \
             {cold_boundary:?}.",
            VIEWPORT_B.width
        );

        // ── THE LOAD-BEARING compare: flagged-warm == unflagged-cold, bit-for-
        //    bit, every widget — the flag is a genuine no-op for a Percent box.
        assert_geometry_bit_equal(&warm, &cold);
    });
}
