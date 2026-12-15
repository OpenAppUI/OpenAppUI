//! Phase 7.1 **T4-b F1-B fix** — the SPLIT-EXIT freeze. A flagged
//! `layout_boundary()` that starts DEFINITE (`Px × Px`) and split-engaged, then
//! has its `layout_style` size flipped `Px×Px → Auto` at runtime by a TRACKED
//! signal, must RE-RESOLVE to content size across ONLY settle frames (no
//! interior edit) — warm bit-equal a cold oracle — instead of freezing at the
//! stale `Length×Length` pin forever.
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ MANDATORY F1-B WITNESS. Authored GREEN (is_red = false): it PASSES   ║
//! ║ after the F1-B fix (a boundary the lagged pre-scan splits but whose   ║
//! ║ definiteness flips true→false THIS pass is EAGERLY UN-SPLIT on the    ║
//! ║ flip pass itself — its (4b) proxy pin is SKIPPED so the freshly-      ║
//! ║ resolved FLOW style stands, its children are re-attached to its outer ║
//! ║ node, and its inner root is freed). It goes RED under AP#18 revert-   ║
//! ║ replay (revert the eager-unsplit gate → the flip pass PINS the        ║
//! ║ boundary 200×100 and the runtime's nothing-dirty skip gate swallows   ║
//! ║ every subsequent settle pass → warm frozen 200×100 vs cold 24×20, the ║
//! ║ sibling frozen 80px too low).                                         ║
//! ║ DO NOT delete / `#[ignore]` / weaken `to_bits` equality / swap the   ║
//! ║ fresh-runtime COLD oracle / add an interior edit after the flip (the  ║
//! ║ recovery path must NOT rescue it — settle frames ONLY).               ║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                             ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # Topology
//!
//! ```text
//!   root RootColumn (fills the viewport)
//!     ├─ FlipBoundary(flag = true, flex Column)
//!     │      layout_style size = flip.get() ? Auto×Auto : Px(200)×Px(100)
//!     │    └─ FixedLeaf (interior content: w = 24, h = 20)
//!     └─ FixedLeaf (sibling below)
//! ```
//!
//! `layout_style()` reads a `LayoutAffecting` signal `flip`: while `false` the
//! boundary declares a DEFINITE `Px(200) × Px(100)` box (split-eligible under
//! F1); a `set(true)` drops the size (`Auto × Auto`, content-sized → 24×20). The
//! read happens inside `layout_style()`, which the reconcile per-node loop calls
//! UNDER its `LayoutAffecting` tracking guard, so `set(true)` marks the boundary
//! `layout_dirty` and the flip pass VISITS it.
//!
//! # The one-pass-lag defect this pins closed (council block F1-B)
//!
//! Definiteness is recorded per pass from the PRE-PIN style and read NEXT pass by
//! the split pre-scan (the one-pass lag). On the FLIP pass the pre-scan STILL
//! sees the boundary definite (lagged) → it is added to the split set. Left
//! unchecked, the (4b) proxy would pin its 200×100 box (overwriting the freshly-
//! resolved Auto), and — because the flip CLEARS the boundary's arena dirty bit —
//! the runtime's nothing-dirty skip gate would SKIP every subsequent settle pass
//! and re-publish that stale pin forever (a deferred next-pass un-split never
//! runs). The F1-B fix catches the flip AT the decision site: the per-node loop
//! sees the boundary's CURRENT style is no longer definite and EAGERLY un-splits
//! it the same pass — skips the pin (the resolved `Auto` flow style stands), re-
//! attaches its children to its own outer node, frees its inner root → it
//! re-resolves to 24×20 immediately, the sibling moves up 80px. No second pass
//! is needed, so the skip gate cannot open the freeze.
//!
//! # Band-aid- / vacuity-immune
//!
//! After the flip the harness runs ONLY settle frames (`layout` with NO signal
//! edit) — the LATER-interior-edit recovery path (which DOES rescue a frozen
//! boundary) is deliberately NOT exercised. The COLD side is a FRESH runtime of
//! the Auto-configured tree (nothing cached), and equality is `f32::to_bits` on
//! all four rect fields for EVERY widget. Explicit SHRANK / MOVED gates (the
//! boundary went 200×100 → 24×20, the sibling y went 100 → 20) prove the compare
//! targets a genuinely-recomputed state.
//!
//! A second test asserts the flip pass + every subsequent settle pass run CLEAN
//! under `OPENAPP_SHADOW_DUAL_WALK=1` (no in-reconcile digest panic).

#![deny(unsafe_code)]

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

const DEFINITE_W: f32 = 200.0;
const DEFINITE_H: f32 = 100.0;
const INTERIOR_W: f32 = 24.0;
const INTERIOR_H: f32 = 20.0;
const SIBLING_W: f32 = 50.0;
const SIBLING_H: f32 = 30.0;

const VIEWPORT: Size = Size {
    width: 640.0,
    height: 480.0,
};

// ── Fixtures ──────────────────────────────────────────────────────────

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

/// The flagged boundary: a flex `Column`. Its `layout_style()` reads a
/// `LayoutAffecting` signal `flip`: `false` ⇒ DEFINITE `Px(200) × Px(100)`
/// (split-eligible under F1); `true` ⇒ NO size (`Auto × Auto`, content-sized).
/// The signal read inside `layout_style()` registers the edge (the reconcile
/// per-node loop calls it under its `LayoutAffecting` tracking guard).
struct FlipBoundary {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    flip: Signal<bool>,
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
        "FlipBoundary"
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
        // The TRACKED flip: read under the reconcile per-node tracking guard, so
        // a `set(true)` marks this boundary `layout_dirty` (the flip pass visits
        // it). `false` ⇒ DEFINITE Px×Px (split-eligible); `true` ⇒ Auto×Auto.
        if self.flip.get() {
            openapp_widget::LayoutStyle::default()
        } else {
            openapp_widget::LayoutStyle::default()
                .with_width(openapp_widget::Dimension::Px(DEFINITE_W))
                .with_height(openapp_widget::Dimension::Px(DEFINITE_H))
        }
    }
    fn layout_boundary(&self) -> bool {
        true
    }
}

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

fn build_tree(flip: Signal<bool>) -> Box<dyn Widget> {
    let boundary = FlipBoundary {
        inline: vec![Box::new(FixedLeaf {
            w: INTERIOR_W,
            h: INTERIOR_H,
        })],
        ids: Vec::new(),
        flip,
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

/// WARM: build DEFINITE (`flip = false`), SETTLE enough passes that the
/// one-pass-lagged split is fully engaged + paints (production steady state),
/// then FLIP the signal to Auto and run `settle_passes` ONLY-settle frames (NO
/// interior edit). Returns (final geometry, boundary rect, sibling rect).
fn run_warm(settle_passes: usize) -> (Geometry, [f32; 4], [f32; 4]) {
    let scope = SignalScope::new();
    scope.run(|| {
        let flip = Signal::new(false);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4715_00a1).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(flip.clone()));
        runtime.set_root(root_id);

        let mut top = Vec::new();
        runtime.arena().get(root_id).unwrap().children(&mut top);
        assert_eq!(top.len(), 2, "HARNESS PREMISE: root = [boundary, sibling]");
        let boundary_id = top[0];
        let sibling_id = top[1];
        assert_eq!(
            runtime.arena().get(boundary_id).unwrap().type_name(),
            "FlipBoundary",
            "HARNESS PREMISE: root child 0 is the FlipBoundary"
        );

        // Settle the DEFINITE tree — several passes so the boundary-root split is
        // fully engaged (pass 1 records the definite box + size; pass 2 splits;
        // more passes confirm it is steady + split).
        for _ in 0..4 {
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }
        // Sanity: the boundary IS 200×100 (definite, split) before the flip.
        let pre = runtime
            .bounds_for_test_support()
            .get(boundary_id)
            .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height])
            .expect("boundary has pre-flip bounds");
        assert!(
            approx(pre[2], DEFINITE_W) && approx(pre[3], DEFINITE_H),
            "HARNESS PREMISE: before the flip the definite boundary must be ≈{DEFINITE_W}×\
             {DEFINITE_H}, got {pre:?}."
        );

        // ── THE FLIP: a tracked-signal `set(true)` drops the layout_style size to
        //    Auto. Then ONLY settle frames — NO interior edit (the later-interior
        //    -edit recovery path must not rescue a frozen boundary). ────────────
        flip.set(true);
        let _ = runtime.flush_signals();
        for _ in 0..settle_passes {
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }

        let g = geometry(&runtime, root_id);
        let b = runtime
            .bounds_for_test_support()
            .get(boundary_id)
            .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height])
            .expect("boundary has post-flip bounds");
        let s = runtime
            .bounds_for_test_support()
            .get(sibling_id)
            .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height])
            .expect("sibling has post-flip bounds");
        (g, b, s)
    })
}

/// COLD (Auto oracle): a FRESH runtime built with `flip = true` from the start
/// (so the boundary is Auto/content-sized), single solve — the from-scratch
/// oracle the warm-after-flip tree must byte-match.
fn cold_auto() -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let flip = Signal::new(true);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4715_00a2).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(flip.clone()));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        geometry(&runtime, root_id)
    })
}

fn assert_geometry_bit_equal(warm: &Geometry, cold: &Geometry) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "EQUALITY VIOLATION: warm-after-flip walked {} widgets, cold-Auto {}.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "EQUALITY VIOLATION: DFS position {i} is `{wn}` warm but `{cn}` cold."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!("EQUALITY VIOLATION: `{wn}` (pos {i}) has NO rect after the flip.")
        });
        let cr = cr
            .unwrap_or_else(|| panic!("HARNESS PREMISE: cold-Auto `{cn}` (pos {i}) has no rect."));
        assert!(
            wr.iter().all(|x| x.is_finite()) && cr.iter().all(|x| x.is_finite()),
            "EQUALITY VIOLATION: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
        );
        assert!(
            rect_bits_equal(wr, cr),
            "EQUALITY VIOLATION [F1-B]: `{wn}` (pos {i}) differs BIT-PATTERN between the warm tree \
             (definite → split, then TRACKED flip to Auto, then settle frames only) and the cold \
             Auto oracle.\n  warm = {wr:?}\n  cold = {cr:?}\nThe split-exit freeze: the boundary's \
             definiteness flipped true→false while the lagged pre-scan still split it, and the (4b) \
             proxy pinned it 200×100; the runtime nothing-dirty skip gate then swallowed every \
             settle pass so the stale pin was never replaced. The F1-B fix EAGERLY un-splits the \
             boundary on the flip pass (skip the pin, re-attach children, free the inner root) so \
             it re-resolves to content size ({INTERIOR_W}×{INTERIOR_H}), the sibling moves up. Do \
             NOT weaken the compare; do NOT add an interior edit after the flip (that path rescues \
             it separately)."
        );
    }
    assert!(
        warm.len() >= 4,
        "NON-VACUITY: only {} widgets compared (need >= 4).",
        warm.len()
    );
}

/// F1-B witness: a definite→Auto layout_style flip on a split boundary re-
/// resolves to content size across ONLY settle frames (no interior edit),
/// warm bit-equal a cold Auto oracle. Uses a generous settle count so any
/// finite-pass recovery (the fix) succeeds while an unbounded freeze (the bug)
/// still fails.
#[test]
fn split_exit_flip_to_auto_reresolves_across_settle_frames() {
    on_main(|| {
        // 6 settle frames after the flip — far more than the 1 the fix needs,
        // but a FROZEN (buggy) boundary stays frozen for ALL of them.
        let (warm, boundary, sibling) = run_warm(6);
        let cold = cold_auto();

        // ── SHRANK gate: the boundary went 200×100 → ≈24×20 across 6 settle
        //    frames after the flip. A frozen (pinned) boundary reports 200×100
        //    for ALL of them → this fires FIRST. ──────────────────────────────
        assert!(
            approx(boundary[2], INTERIOR_W) && approx(boundary[3], INTERIOR_H),
            "F1-B FREEZE: after flipping layout_style to Auto + 6 settle frames, the boundary is \
             {boundary:?}, not ≈{INTERIOR_W}×{INTERIOR_H} — it FROZE at the stale definite pin \
             (200×100). The lagged pre-scan pinned it, and the nothing-dirty skip gate swallowed \
             every settle pass, so the stale `Length×Length` proxy was never replaced.",
        );
        // ── MOVED gate: the sibling y went 100 → ≈20 (displaced up 80px,
        //    downstream of the boundary's re-resolved height). ────────────────
        assert!(
            approx(sibling[1], INTERIOR_H),
            "F1-B FREEZE: the sibling y is {}, not ≈{INTERIOR_H} — it is frozen 80px too low \
             (downstream of the frozen boundary height).",
            sibling[1],
        );

        // ── THE LOAD-BEARING compare: warm-after-flip == cold-Auto, bit-for-bit.
        assert_geometry_bit_equal(&warm, &cold);
    });
}

/// F1-B dual-walk witness: the flip pass + every subsequent settle pass run
/// CLEAN under `OPENAPP_SHADOW_DUAL_WALK=1` (the in-reconcile debug cross-check
/// does not panic), AND the final geometry still matches the cold Auto oracle.
/// The env var is set for the WHOLE warm run so the flip pass itself is checked.
#[test]
#[allow(unsafe_code)]
fn split_exit_flip_runs_clean_under_dual_walk() {
    on_main(|| {
        // SAFETY: single-threaded `on_main` serializer; the var is set + removed
        // within this closure so no other test observes it.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env("OPENAPP_SHADOW_DUAL_WALK", "1") };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_warm(6)));
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env("OPENAPP_SHADOW_DUAL_WALK") };

        let (warm, boundary, _sibling) = result.unwrap_or_else(|_| {
            panic!(
                "F1-B: the flip pass or a subsequent settle pass PANICKED under \
                 OPENAPP_SHADOW_DUAL_WALK=1 — the in-reconcile dual-walk digest diverged on the \
                 split-exit transition (the incremental walk and the scratch reference must split \
                 the SAME boundaries on the flip pass and after)."
            )
        });
        assert!(
            approx(boundary[2], INTERIOR_W) && approx(boundary[3], INTERIOR_H),
            "F1-B: under dual-walk the boundary must still re-resolve to ≈{INTERIOR_W}×{INTERIOR_H}, \
             got {boundary:?}."
        );
        let cold = cold_auto();
        assert_geometry_bit_equal(&warm, &cold);
    });
}
