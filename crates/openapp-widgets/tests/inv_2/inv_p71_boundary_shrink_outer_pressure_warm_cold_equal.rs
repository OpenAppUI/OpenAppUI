//! Phase 7.1 **T4-b F1-D fix** — a `layout_boundary()` with a DEFINITE
//! `Length × Length` `size` but `flex_shrink != 0` is OUTER-DRIVEN (an over-full
//! flex parent COMPRESSES it under sibling pressure), so it is NON-definite and
//! EXCLUDED from the p7-1-32 boundary-root split — it must COMPRESS exactly like
//! an UNFLAGGED box instead of freezing at its declared (uncompressed) width.
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ MANDATORY F1-D WITNESS. Authored GREEN (is_red = false): it PASSES   ║
//! ║ after the F1-D fix (the definiteness predicate now ALSO requires      ║
//! ║ `flex_shrink == 0.0` → a shrink-capable boundary is NON-definite →    ║
//! ║ EXCLUDED from the split → taffy's own outer flex solve compresses it  ║
//! ║ under sibling pressure, exactly like an unflagged box). It goes RED    ║
//! ║ under AP#18 revert-replay (delete the `flex_shrink == 0.0` predicate   ║
//! ║ term → the `Length×Length` size + `flex_grow 0` box wrongly admits the ║
//! ║ boundary DEFINITE even at `flex_shrink 1.0` → split-eligible → the (4b) ║
//! ║ pin zeroes its `flex_shrink` on the SPLIT side only + pins the declared ║
//! ║ box, FREEZING its width at the uncompressed declared value while the    ║
//! ║ unflagged cold path compresses under the over-full row → warm ≠ cold).  ║
//! ║ DO NOT delete / `#[ignore]` / weaken `to_bits` equality / swap the     ║
//! ║ fresh-runtime COLD oracle for a same-runtime re-pass / remove the       ║
//! ║ over-full row (the sibling pressure is what makes the box outer-driven).║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                             ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # The council-F1-D probe topology (verbatim)
//!
//! ```text
//!   root RootRow (flex Row, fills the viewport width 1200 — OVER-FULL)
//!     ├─ ShrinkBoundary(flag, StructuralContainer{own_size:None},
//!     │                 layout_style width = Px(800..850) × height Px(100))
//!     └─ ShrinkSibling (StructuralContainer{own_size:None},
//!                       layout_style width = Px(800) × height Px(100))
//! ```
//!
//! Both children contribute a `StructuralContainer { own_size: None }` and declare
//! `Px(800) × Px(100)` via `layout_style()`. The SWEEP-01 arm
//! (`shadow.rs:3143-3168`) stamps that declared `Length × Length` `size` but
//! builds the rest of the style from `..Default::default()`, whose `flex_shrink`
//! is **1.0** — and the generic W1b overlay + its CSZ-1 grow/shrink zeroing are
//! SUPPRESSED for a `StructuralContainer` contribution
//! (`layout_overlay_applies == false`, `shadow.rs:1381-1387`). So each box reaches
//! the definiteness predicate as `size = Length × Length`, `flex_grow = 0`,
//! `flex_shrink = 1.0`, min/max = `Auto` — SHRINK-CAPABLE.
//!
//! `800 + 800 = 1600 > 1200`: the row is OVER-FULL by 400. taffy distributes the
//! deficit proportional to `flex_shrink · flex_basis`, so each shrink-1 box
//! COMPRESSES from 800 to 600 (an OUTER-driven change — the sibling's presence,
//! not this box's own content, sets its width). The exact "outer-driven" class
//! ruling F1 orders excluded: the (4b) proxy, if the boundary were split, zeroes
//! `flex_shrink` on the split side and pins the DECLARED 800, so it would FREEZE
//! uncompressed while the unflagged cold path compresses to 600 (warm ≠ cold). The
//! F1-D fix rejects `flex_shrink != 0` in the predicate → the boundary is
//! NON-definite → kept UNSPLIT (T4-a cascade-stop only): taffy's outer flex solve
//! compresses it on every over-full frame — "missed optimization, never frozen".
//!
//! This is the SAME outer-driven class the ruling F1-A excluded for a `Percent`
//! clamp; F1-D closes the `flex_shrink` axis of it.
//!
//! # The compares (band-aid- / vacuity-immune)
//!
//! Two legs (BOTH proving the flagged box compresses under sibling pressure):
//!   - (a) SPLIT-ENGAGE via unrelated dirt: build FLAGGED over-full, then run a
//!     SETTLE frame — the one-pass-lagged split would ENGAGE here if the boundary
//!     were eligible (pass 1 recorded the box + definiteness; pass 2 reads them
//!     and would split). Assert warm bit-equal a FRESH COLD UNFLAGGED oracle
//!     (both compressed to 600).
//!   - (b) DEFINITE→DEFINITE' declared flip `Px(800) → Px(850)` on the boundary
//!     via a TRACKED signal, settle, assert warm bit-equal a fresh cold oracle
//!     configured at 850 (both boxes compress; a wrongly-split boundary would
//!     freeze at the FIRST-recorded compressed-then-pinned width across the flip).
//!   - An UNFLAGGED CONTROL runs the identical sequence with NO flag, proving the
//!     flag is the only variable (attribution).
//!   - A dual-walk leg asserts the split-engage settle pass runs CLEAN under
//!     `OPENAPP_SHADOW_DUAL_WALK=1` (no false digest divergence).
//! Equality is `f32::to_bits` on all four rect fields for EVERY widget. A
//! COMPRESSED gate (the flagged boundary's committed width GENUINELY dropped below
//! its declared 800) proves the compare targets a recomputed state, not a frozen
//! one.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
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

const BOX_W: f32 = 800.0;
const BOX_W_FLIP: f32 = 850.0;
const BOX_H: f32 = 100.0;
/// OVER-FULL: `BOX_W + BOX_W = 1600 > 1200`, so both shrink-1 boxes compress.
const VIEWPORT: Size = Size {
    width: 1200.0,
    height: 600.0,
};

// ── Fixtures ──────────────────────────────────────────────────────────

/// A `StructuralContainer { own_size: None }` box with a declared `Px × Px`
/// `layout_style` size. The SWEEP-01 arm stamps the size but leaves
/// `flex_shrink = 1.0` (`..Default::default()`), and the W1b/CSZ-1 overlay is
/// suppressed for a `StructuralContainer` — so the box is SHRINK-CAPABLE and, in
/// the over-full row, OUTER-driven. `flag` toggles `layout_boundary()`; the width
/// is read from a `LayoutAffecting` signal so leg (b) can flip it definite→
/// definite'. Childless (the shrink freeze is about the box's OWN width, not any
/// interior).
struct ShrinkBox {
    flag: bool,
    width: Signal<f32>,
}
impl Renderable for ShrinkBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ShrinkBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ShrinkBox"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        // DEFINITE Px×Px size, but the StructuralContainer arm leaves flex_shrink
        // 1.0 → under F1-D this box is NON-definite (outer-driven), EXCLUDED from
        // the split. Pre-fix (AP#18 revert) the predicate ignored flex_shrink, so
        // `Length×Length` size + `flex_grow 0` wrongly admitted it DEFINITE. The
        // width read is a `LayoutAffecting` `get()` so a `set(..)` marks this node
        // `layout_dirty` and the flip pass VISITS it (leg (b)).
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(self.width.get()))
            .with_height(openapp_widget::Dimension::Px(BOX_H))
    }
    fn layout_boundary(&self) -> bool {
        self.flag
    }
}

/// The root: a flex `Row` filling the viewport width over `[ boundary, sibling ]`.
struct RootRow {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Renderable for RootRow {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RootRow {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RootRow"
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
            TaffyStyleContribution::flex(openapp_widget::FlexDirection::Row)
                .with_align(openapp_widget::AlignItems::Start),
        )
    }
}

/// Build the tree. `boundary_width` is the boundary's declared width signal; the
/// sibling is always `Px(800)`. `flag` toggles the boundary's `layout_boundary()`.
fn build_tree(flag: bool, boundary_width: Signal<f32>) -> Box<dyn Widget> {
    Box::new(RootRow {
        inline: vec![
            Box::new(ShrinkBox {
                flag,
                width: boundary_width,
            }),
            Box::new(ShrinkBox {
                flag: false,
                width: Signal::new(BOX_W),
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

fn boundary_width(runtime: &Runtime, boundary_id: WidgetId) -> f32 {
    runtime
        .bounds_for_test_support()
        .get(boundary_id)
        .map(|r| r.size.width)
        .expect("boundary has committed bounds")
}

fn assert_geometry_bit_equal(warm: &Geometry, cold: &Geometry, leg: &str) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "EQUALITY VIOLATION [{leg}]: flagged-warm walked {} widgets, unflagged-cold {}.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "EQUALITY VIOLATION [{leg}]: DFS position {i} is `{wn}` flagged but `{cn}` unflagged."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!("EQUALITY VIOLATION [{leg}]: `{wn}` (pos {i}) has NO rect after the resize.")
        });
        let cr = cr.unwrap_or_else(|| {
            panic!("HARNESS PREMISE: unflagged cold `{cn}` (pos {i}) has no rect.")
        });
        assert!(
            wr.iter().all(|x| x.is_finite()) && cr.iter().all(|x| x.is_finite()),
            "EQUALITY VIOLATION [{leg}]: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
        );
        assert!(
            rect_bits_equal(wr, cr),
            "EQUALITY VIOLATION [F1-D / {leg}]: `{wn}` (pos {i}) differs BIT-PATTERN between the \
             FLAGGED warm-after-settle and the UNFLAGGED cold oracle.\n  flagged   = {wr:?}\n  \
             unflagged = {cr:?}\nThe flag on a shrink-capable boundary in an OVER-FULL flex row \
             was NOT a no-op — the F1-D defect: the definiteness predicate ignored `flex_shrink`, \
             so a `Length×Length` size + `flex_grow 0` wrongly admitted the boundary DEFINITE even \
             at `flex_shrink 1.0` → it was boundary-root-split, and the (4b) pin zeroed its shrink \
             on the split side + pinned the DECLARED width, FREEZING it uncompressed while the \
             unflagged cold path compressed under the over-full row. Under the F1-D fix a \
             `flex_shrink != 0` boundary is NON-definite → EXCLUDED from the split (kept T4-a \
             cascade-stop only), so the outer flex solve compresses it exactly as unflagged. Do \
             NOT weaken to an approximate compare; do NOT replace the cold oracle."
        );
    }
    assert!(
        warm.len() >= 3,
        "NON-VACUITY [{leg}]: only {} widgets compared (need >= 3).",
        warm.len()
    );
}

/// COLD (UNFLAGGED): a FRESH runtime of the UNFLAGGED tree, single solve at the
/// viewport — the from-scratch oracle proving the flag changed NOTHING. The
/// boundary declares `boundary_w`.
fn cold_unflagged(boundary_w: f32, window_lo: u64) -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(0x71d4_0000 | window_lo).unwrap(),
        ));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(false, Signal::new(boundary_w)));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        geometry(&runtime, root_id)
    })
}

/// LEG (a) — SPLIT-ENGAGE via a settle frame. Build FLAGGED over-full, solve, then
/// run a SETTLE frame (the pass the one-pass-lagged split would engage on). The
/// flagged boundary must stay COMPRESSED (== unflagged), not freeze at 800.
#[test]
fn shrink_boundary_split_engage_compresses_like_unflagged() {
    on_main(|| {
        let scope = SignalScope::new();
        let (warm_geom, warm_w) = scope.run(|| {
            let width = Signal::new(BOX_W);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7113_00a1).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(true, width.clone()));
            runtime.set_root(root_id);

            let mut top = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut top);
            assert_eq!(top.len(), 2, "HARNESS PREMISE: root = [boundary, sibling]");
            let boundary_id = top[0];
            assert_eq!(
                runtime.arena().get(boundary_id).unwrap().type_name(),
                "ShrinkBox",
                "HARNESS PREMISE: root child 0 is the ShrinkBox boundary"
            );

            // Pass 1 — solve over-full (both boxes compress 800 → 600).
            runtime.layout(VIEWPORT);
            // Pass 2 — SETTLE. The one-pass-lagged boundary-root split ENGAGES here
            // IF the boundary is admitted definite (pass 1 recorded the definite
            // box + size; pass 2 reads them and would split). Under the F1-D fix
            // the boundary is NON-definite (`flex_shrink 1.0`) → NEVER split → it
            // stays compressed. Under AP#18 revert it is split HERE and the (4b)
            // pin FREEZES it at the declared 800.
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            (
                geometry(&runtime, root_id),
                boundary_width(&runtime, boundary_id),
            )
        });

        let cold = cold_unflagged(BOX_W, 0x00a2);

        // ── COMPRESSED gate: the FLAGGED boundary GENUINELY compressed below its
        //    declared 800 (a frozen/wrongly-split boundary reports 800). ─────────
        assert!(
            warm_w < BOX_W - 0.5,
            "F1-D FREEZE (leg a): after the settle frame the flagged boundary's committed width is \
             {warm_w}, not compressed below the declared {BOX_W} — it FROZE uncompressed (the F1-D \
             defect: a shrink-capable boundary wrongly split, the (4b) pin zeroed its shrink and \
             pinned the declared width)."
        );
        // The cold oracle IS the compressed width; assert the compare is non-vacuous
        // (the boundary really moved off 800).
        let cold_b = cold
            .iter()
            .find(|(n, _)| n == "ShrinkBox")
            .and_then(|(_, r)| *r)
            .expect("cold boundary rect");
        assert!(
            cold_b[2] < BOX_W - 0.5,
            "HARNESS PREMISE: the unflagged cold boundary must compress below {BOX_W} in the \
             over-full row (got width {}).",
            cold_b[2]
        );

        // ── THE LOAD-BEARING compare: flagged-warm == unflagged-cold, bit-for-bit.
        assert_geometry_bit_equal(&warm_geom, &cold, "a/split-engage");
    });
}

/// LEG (b) — DEFINITE→DEFINITE' declared flip `Px(800) → Px(850)`. Build FLAGGED
/// over-full at 800, settle (split would engage), FLIP the boundary's declared
/// width to 850 via a tracked signal, settle, assert warm bit-equal a cold oracle
/// configured at 850. A wrongly-split boundary freezes at the first-recorded
/// compressed-then-pinned width across the flip.
#[test]
fn shrink_boundary_definite_flip_compresses_like_unflagged() {
    on_main(|| {
        let scope = SignalScope::new();
        let (warm_geom, warm_w) = scope.run(|| {
            let width = Signal::new(BOX_W);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7113_00b1).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(true, width.clone()));
            runtime.set_root(root_id);
            let mut top = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut top);
            let boundary_id = top[0];

            // Solve + settle at 800 (both compress to 600).
            runtime.layout(VIEWPORT);
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // FLIP the boundary's declared width 800 → 850 (still Px, still
            // shrink-1 → still NON-definite under F1-D). The `LayoutAffecting`
            // set marks the boundary layout_dirty so the flip pass VISITS it.
            width.set(BOX_W_FLIP);
            runtime.layout(VIEWPORT);
            // A settle frame after the flip.
            runtime.layout(VIEWPORT);

            (
                geometry(&runtime, root_id),
                boundary_width(&runtime, boundary_id),
            )
        });

        // Cold oracle configured at the FLIPPED width 850.
        let cold = cold_unflagged(BOX_W_FLIP, 0x00b2);

        // ── COMPRESSED gate at the flipped width: after the flip the boundary's
        //    declared basis is 850 but the row is still over-full (850+800=1650 >
        //    1200), so it compresses; a frozen boundary reports its stale pin. ────
        let cold_b = cold
            .iter()
            .find(|(n, _)| n == "ShrinkBox")
            .and_then(|(_, r)| *r)
            .expect("cold boundary rect");
        assert!(
            cold_b[2] < BOX_W_FLIP - 0.5,
            "HARNESS PREMISE: the unflagged cold boundary (declared {BOX_W_FLIP}) must compress in \
             the over-full row (got width {}).",
            cold_b[2]
        );
        assert!(
            approx(warm_w, cold_b[2]),
            "F1-D FREEZE (leg b): after the definite→definite' flip to {BOX_W_FLIP} the flagged \
             boundary's committed width is {warm_w}, not the compressed {} the unflagged cold path \
             resolves — it FROZE at the first-recorded compressed-then-pinned width across the \
             flip (the F1-D defect on the definite→definite' transition).",
            cold_b[2]
        );

        assert_geometry_bit_equal(&warm_geom, &cold, "b/definite-flip");
    });
}

/// UNFLAGGED CONTROL (attribution): the SAME split-engage sequence with NO flag
/// must produce the SAME geometry as the flagged warm leg — proving the flag is
/// the only variable and both reduce to the plain unflagged solve.
#[test]
fn unflagged_control_matches_the_cold_oracle() {
    on_main(|| {
        let scope = SignalScope::new();
        let control_geom = scope.run(|| {
            let width = Signal::new(BOX_W);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7113_00c1).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(false, width.clone()));
            runtime.set_root(root_id);
            runtime.layout(VIEWPORT);
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
            geometry(&runtime, root_id)
        });
        let cold = cold_unflagged(BOX_W, 0x00c2);
        assert_geometry_bit_equal(&control_geom, &cold, "control/unflagged");
    });
}
