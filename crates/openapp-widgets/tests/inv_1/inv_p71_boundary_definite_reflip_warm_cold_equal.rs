//! Phase 7.1 **T4-b F1-C fix** — the DEFINITE→DIFFERENT-DEFINITE freeze. A
//! flagged `layout_boundary()` that starts DEFINITE (`Px(200) × Px(100)`) and
//! split-engaged, then has its `layout_style` size flipped to a DIFFERENT
//! DEFINITE box (`Px(320) × Px(140)`) by a TRACKED signal, must RE-RESOLVE to
//! the NEW box across ONLY settle frames (no interior edit) — warm bit-equal a
//! cold oracle — instead of freezing at the stale `Length×Length` proxy forever.
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ MANDATORY F1-C WITNESS. Authored GREEN (is_red = false): it PASSES   ║
//! ║ after the F1-C fix (the (4b) pin is now the FRESH resolved declared   ║
//! ║ style, NEVER the stale recorded proxy — for a definite boundary the   ║
//! ║ fresh `Length×Length` box IS a childless-stable pin, so the recorded  ║
//! ║ proxy override is dropped; a `layout_style` flip between two definite ║
//! ║ boxes changes `style.size` ⇒ the change-guarded `set_style` fires ⇒   ║
//! ║ the outer solve RE-PLACES the boundary at the fresh box ⇒ `solve()`   ║
//! ║ records the new box). It goes RED under AP#18 revert-replay (restore  ║
//! ║ the proxy-override pin → the flip pass CLOBBERS the fresh 320×140 back ║
//! ║ to the stale 200×100 echo, `solve()` re-records the echo, and the     ║
//! ║ runtime's nothing-dirty skip gate swallows every settle pass → warm   ║
//! ║ frozen 200×100 vs cold 320×140, the sibling displaced 40px).          ║
//! ║ DO NOT delete / `#[ignore]` / weaken `to_bits` equality / swap the   ║
//! ║ fresh-runtime COLD oracle / add an interior edit before the settle-   ║
//! ║ only compare (the interior-edit recovery leg is SECONDARY and, per the ║
//! ║ council probe, would NOT rescue the unfixed freeze — the settle-only  ║
//! ║ leg is PRIMARY).                                                       ║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                             ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # Topology
//!
//! ```text
//!   root RootColumn (fills the viewport)
//!     ├─ ReflipBoundary(flag = true, flex Column)
//!     │      layout_style size = grow.get() ? Px(320)×Px(140) : Px(200)×Px(100)
//!     │    └─ ContentProbe (interior content: w = len.get()*CHAR_W, h = 20)
//!     └─ FixedLeaf (sibling below)
//! ```
//!
//! `layout_style()` reads a `LayoutAffecting` signal `grow`: while `false` the
//! boundary declares a DEFINITE `Px(200) × Px(100)` box (split-eligible under
//! F1); a `set(true)` declares a DIFFERENT DEFINITE `Px(320) × Px(140)` box —
//! STILL `Length × Length` + `flex_grow 0`, so it stays DEFINITE. The read
//! happens inside `layout_style()`, which the reconcile per-node loop calls UNDER
//! its `LayoutAffecting` tracking guard, so `set(true)` marks the boundary
//! `layout_dirty` and the flip pass VISITS it. `grow.set(false)` from a
//! `Px(320)` start gives the SHRINK arm.
//!
//! # The one-pass-lag defect this pins closed (council block F1-C)
//!
//! Definiteness is recorded per pass from the PRE-PIN style and read NEXT pass by
//! the split pre-scan (the one-pass lag). On the FLIP pass the pre-scan STILL
//! sees the boundary DEFINITE (both boxes are definite — definiteness never
//! changes), so eager-unsplit (which only fires on definiteness LOSS) does NOT
//! engage. The pre-F1-C (4b) pin then CLOBBERED the freshly-declared `320×140`
//! back to the stale recorded proxy `200×100`, `solve()` recorded the pin's own
//! echo (so the proxy never updated), and — because the flip cleared the
//! boundary's arena dirty bit — the runtime's nothing-dirty skip gate SKIPPED
//! every subsequent settle pass and re-published that stale pin FOREVER (a
//! subsequent interior edit re-splits with the echo proxy every pass, so it does
//! NOT rescue it either). The F1-C fix stamps the FRESH resolved style at the
//! pin (never the recorded proxy): the flip changes `style.size` ⇒ `set_style`
//! fires ⇒ the outer solve re-places the boundary at `320×140` ⇒ `solve()`
//! records the new box ⇒ the sibling moves 40px. No second pass is needed.
//!
//! # Band-aid- / vacuity-immune
//!
//! The PRIMARY compare runs ONLY settle frames after the flip (`layout` with NO
//! signal edit) — the later-interior-edit recovery path is deliberately NOT
//! exercised there (and per the council probe would NOT rescue the frozen
//! boundary anyway). The COLD side is a FRESH runtime of the target-configured
//! tree (nothing cached), and equality is `f32::to_bits` on all four rect fields
//! for EVERY widget. Explicit GREW / MOVED gates prove the compare targets a
//! genuinely-recomputed state. GROW and SHRINK arms cover both directions. A
//! SECONDARY interior-edit leg proves content edits INSIDE the re-sized boundary
//! still reflow. A dual-walk leg asserts the flip pass + every settle pass run
//! CLEAN under `OPENAPP_SHADOW_DUAL_WALK=1` (the reference now pins the FRESH box
//! too, so no false digest divergence on the sanctioned transition).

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

const SMALL_W: f32 = 200.0;
const SMALL_H: f32 = 100.0;
const BIG_W: f32 = 320.0;
const BIG_H: f32 = 140.0;
const INTERIOR_H: f32 = 20.0;
const CHAR_W: f32 = 8.0;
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

/// The interior content leaf: its width is `len.get() * CHAR_W` (a tracked
/// `LayoutAffecting` signal). Used ONLY by the SECONDARY interior-edit leg to
/// prove content edits INSIDE the re-sized boundary still reflow; on the PRIMARY
/// settle-only legs `len` never changes.
struct ContentProbe {
    len: Signal<usize>,
}
impl Renderable for ContentProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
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
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let w = self.len.get() as f32 * CHAR_W;
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: w,
            height: INTERIOR_H,
        }))
    }
}

/// The flagged boundary: a flex `Column`. Its `layout_style()` reads a
/// `LayoutAffecting` signal `grow`: `false` ⇒ DEFINITE `Px(200) × Px(100)`;
/// `true` ⇒ DIFFERENT DEFINITE `Px(320) × Px(140)`. BOTH are split-eligible
/// under F1 (`Length × Length` + `flex_grow 0`, no `Percent` clamp). The signal
/// read inside `layout_style()` registers the edge (the reconcile per-node loop
/// calls it under its `LayoutAffecting` tracking guard).
struct ReflipBoundary {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    grow: Signal<bool>,
}
impl Renderable for ReflipBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ReflipBoundary {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ReflipBoundary"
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
        // a `set(...)` marks this boundary `layout_dirty` (the flip pass visits
        // it). BOTH branches are DEFINITE `Px × Px` (split-eligible under F1).
        let (w, h) = if self.grow.get() {
            (BIG_W, BIG_H)
        } else {
            (SMALL_W, SMALL_H)
        };
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(w))
            .with_height(openapp_widget::Dimension::Px(h))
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

fn build_tree(grow: Signal<bool>, len: Signal<usize>) -> Box<dyn Widget> {
    let boundary = ReflipBoundary {
        inline: vec![Box::new(ContentProbe { len })],
        ids: Vec::new(),
        grow,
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

fn rect_of(runtime: &Runtime, id: WidgetId) -> [f32; 4] {
    runtime
        .bounds_for_test_support()
        .get(id)
        .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height])
        .expect("widget has bounds")
}

fn ids_of(runtime: &Runtime, root_id: WidgetId) -> (WidgetId, WidgetId) {
    let mut top = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut top);
    assert_eq!(top.len(), 2, "HARNESS PREMISE: root = [boundary, sibling]");
    let boundary_id = top[0];
    let sibling_id = top[1];
    assert_eq!(
        runtime.arena().get(boundary_id).unwrap().type_name(),
        "ReflipBoundary",
        "HARNESS PREMISE: root child 0 is the ReflipBoundary"
    );
    (boundary_id, sibling_id)
}

/// WARM: build DEFINITE at `start` size, SETTLE enough passes that the one-pass-
/// lagged split is fully engaged + paints (production steady state), then FLIP
/// `grow` to declare the OTHER definite size and run `settle_passes` ONLY-settle
/// frames (NO interior edit). Returns (final geometry, boundary rect,
/// sibling rect, root_id, boundary_id, len signal, runtime — for the interior
/// leg). Boxed closure not needed; return by value.
fn run_warm(start_grow: bool, settle_passes: usize) -> (Geometry, [f32; 4], [f32; 4], [f32; 4]) {
    let scope = SignalScope::new();
    scope.run(|| {
        let grow = Signal::new(start_grow);
        let len = Signal::new(3usize);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4715_00c1).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(grow.clone(), len.clone()));
        runtime.set_root(root_id);

        let (boundary_id, sibling_id) = ids_of(&runtime, root_id);

        // Settle the START-definite tree — several passes so the boundary-root
        // split is fully engaged (pass 1 records the definite box + size; pass 2
        // splits; more passes confirm it is steady + split).
        for _ in 0..4 {
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }
        // Sanity: the boundary IS the START box (definite, split) before the flip.
        let (sw, sh) = if start_grow {
            (BIG_W, BIG_H)
        } else {
            (SMALL_W, SMALL_H)
        };
        let pre = rect_of(&runtime, boundary_id);
        assert!(
            approx(pre[2], sw) && approx(pre[3], sh),
            "HARNESS PREMISE: before the flip the definite boundary must be ≈{sw}×{sh}, got {pre:?}."
        );

        // ── THE FLIP: a tracked-signal `set(!start_grow)` declares the OTHER
        //    DEFINITE box. Then ONLY settle frames — NO interior edit. ─────────
        grow.set(!start_grow);
        let _ = runtime.flush_signals();
        for _ in 0..settle_passes {
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }

        let g = geometry(&runtime, root_id);
        let b = rect_of(&runtime, boundary_id);
        let s = rect_of(&runtime, sibling_id);
        (g, b, s, pre)
    })
}

/// COLD (target oracle): a FRESH runtime built with `grow = target` from the
/// start, single solve — the from-scratch oracle the warm-after-flip tree must
/// byte-match.
fn cold(target_grow: bool) -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let grow = Signal::new(target_grow);
        let len = Signal::new(3usize);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4715_00c2).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(grow.clone(), len.clone()));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        geometry(&runtime, root_id)
    })
}

fn assert_geometry_bit_equal(warm: &Geometry, cold: &Geometry, label: &str) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "[{label}] EQUALITY VIOLATION: warm walked {} widgets, cold {}.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "[{label}] EQUALITY VIOLATION: DFS position {i} is `{wn}` warm but `{cn}` cold."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!("[{label}] EQUALITY VIOLATION: `{wn}` (pos {i}) has NO rect after the flip.")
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
            "[{label}] EQUALITY VIOLATION [F1-C]: `{wn}` (pos {i}) differs BIT-PATTERN between the \
             warm tree (definite → split, then TRACKED flip to a DIFFERENT definite box, then \
             settle frames only) and the cold oracle.\n  warm = {wr:?}\n  cold = {cr:?}\nThe \
             definite→different-definite freeze: the (4b) pin clobbered the freshly-declared box \
             with the stale recorded proxy, `solve()` re-recorded the echo, and the runtime \
             nothing-dirty skip gate swallowed every settle pass so the stale pin was never \
             replaced. The F1-C fix stamps the FRESH resolved style at the pin so the outer solve \
             re-places the boundary. Do NOT weaken the compare."
        );
    }
    assert!(
        warm.len() >= 4,
        "[{label}] NON-VACUITY: only {} widgets compared (need >= 4).",
        warm.len()
    );
}

/// F1-C witness — GROW arm: a `Px(200)×Px(100) → Px(320)×Px(140)` layout_style
/// flip on a split boundary re-resolves to the NEW box across ONLY settle frames
/// (no interior edit), warm bit-equal a cold `grow = true` oracle.
#[test]
fn definite_grow_reflip_reresolves_across_settle_frames() {
    on_main(|| {
        // 6 settle frames after the flip — far more than the 1 the fix needs, but
        // a FROZEN (buggy) boundary stays frozen for ALL of them.
        let (warm, boundary, sibling, pre) = run_warm(false, 6);
        let cold = cold(true);

        // ── GREW gate: the boundary went 200×100 → ≈320×140. A frozen (pinned)
        //    boundary reports 200×100 for ALL settle frames → this fires FIRST. ─
        assert!(
            approx(pre[2], SMALL_W) && approx(pre[3], SMALL_H),
            "HARNESS PREMISE: pre-flip boundary must be ≈{SMALL_W}×{SMALL_H}, got {pre:?}."
        );
        assert!(
            approx(boundary[2], BIG_W) && approx(boundary[3], BIG_H),
            "F1-C FREEZE (GROW): after flipping layout_style to {BIG_W}×{BIG_H} + 6 settle frames, \
             the boundary is {boundary:?}, not ≈{BIG_W}×{BIG_H} — it FROZE at the stale definite \
             pin ({SMALL_W}×{SMALL_H}). The lagged pre-scan re-pinned the recorded proxy every \
             pass and the nothing-dirty skip gate swallowed every settle pass, so the fresh box \
             was never adopted.",
        );
        // ── MOVED gate: the sibling y went 100 → ≈140 (displaced DOWN 40px,
        //    downstream of the boundary's grown height). ───────────────────────
        assert!(
            approx(sibling[1], BIG_H),
            "F1-C FREEZE (GROW): the sibling y is {}, not ≈{BIG_H} — it is frozen 40px too high \
             (downstream of the frozen boundary height).",
            sibling[1],
        );

        // ── THE LOAD-BEARING compare: warm-after-flip == cold, bit-for-bit.
        assert_geometry_bit_equal(&warm, &cold, "GROW");
    });
}

/// F1-C witness — SHRINK arm: a `Px(320)×Px(140) → Px(200)×Px(100)` layout_style
/// flip on a split boundary re-resolves to the NEW box across ONLY settle frames,
/// warm bit-equal a cold `grow = false` oracle. (The freeze is symmetric — a
/// stale-proxy pin would clobber the fresh SMALLER box back to the BIG one too.)
#[test]
fn definite_shrink_reflip_reresolves_across_settle_frames() {
    on_main(|| {
        let (warm, boundary, sibling, pre) = run_warm(true, 6);
        let cold = cold(false);

        assert!(
            approx(pre[2], BIG_W) && approx(pre[3], BIG_H),
            "HARNESS PREMISE: pre-flip boundary must be ≈{BIG_W}×{BIG_H}, got {pre:?}."
        );
        // ── SHRANK gate: 320×140 → ≈200×100. ────────────────────────────────
        assert!(
            approx(boundary[2], SMALL_W) && approx(boundary[3], SMALL_H),
            "F1-C FREEZE (SHRINK): after flipping layout_style to {SMALL_W}×{SMALL_H} + 6 settle \
             frames, the boundary is {boundary:?}, not ≈{SMALL_W}×{SMALL_H} — it FROZE at the \
             stale definite pin ({BIG_W}×{BIG_H}).",
        );
        // ── MOVED gate: the sibling y went 140 → ≈100 (up 40px). ─────────────
        assert!(
            approx(sibling[1], SMALL_H),
            "F1-C FREEZE (SHRINK): the sibling y is {}, not ≈{SMALL_H} — it is frozen 40px too low.",
            sibling[1],
        );

        assert_geometry_bit_equal(&warm, &cold, "SHRINK");
    });
}

/// F1-C SECONDARY leg — an interior content edit INSIDE the re-sized boundary
/// STILL reflows. Distinct from the primary settle-only legs: this proves the
/// boundary is not merely un-frozen but genuinely LIVE after the definite reflip
/// (the interior split root still re-solves on a content edit). Per the council
/// probe this path would NOT have rescued the unfixed settle-only freeze, which
/// is why the settle-only legs above are primary; this only proves the interior
/// stays functional post-fix.
#[test]
fn definite_reflip_then_interior_edit_still_reflows() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let grow = Signal::new(false);
            let len = Signal::new(3usize);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4715_00c3).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(grow.clone(), len.clone()));
            runtime.set_root(root_id);
            let (boundary_id, _sibling_id) = ids_of(&runtime, root_id);
            let mut probe = Vec::new();
            runtime
                .arena()
                .get(boundary_id)
                .unwrap()
                .children(&mut probe);
            let probe_id = probe[0];

            // Settle small-definite + split.
            for _ in 0..4 {
                runtime.layout(VIEWPORT);
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }
            // Flip to the BIG definite box + settle.
            grow.set(true);
            let _ = runtime.flush_signals();
            for _ in 0..3 {
                runtime.layout(VIEWPORT);
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }
            let boundary_after_flip = rect_of(&runtime, boundary_id);
            assert!(
                approx(boundary_after_flip[2], BIG_W) && approx(boundary_after_flip[3], BIG_H),
                "PREMISE: boundary must be ≈{BIG_W}×{BIG_H} after the reflip, got \
                 {boundary_after_flip:?}."
            );
            let probe_before = rect_of(&runtime, probe_id);
            assert!(
                approx(probe_before[2], 3.0 * CHAR_W),
                "PREMISE: interior probe width must be ≈{} for len=3, got {}.",
                3.0 * CHAR_W,
                probe_before[2]
            );

            // ── INTERIOR EDIT: grow the content len 3 → 9. The interior probe
            //    width must change; the boundary's OWN box stays the definite
            //    320×140 (an interior edit does not change the declared size). ──
            len.set(9usize);
            let _ = runtime.flush_signals();
            for _ in 0..2 {
                runtime.layout(VIEWPORT);
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }
            let probe_after = rect_of(&runtime, probe_id);
            assert!(
                approx(probe_after[2], 9.0 * CHAR_W),
                "F1-C interior leg: after len 3→9 the interior probe width must be ≈{} (it \
                 REFLOWED inside the re-sized boundary), got {}.",
                9.0 * CHAR_W,
                probe_after[2]
            );
            assert!(
                probe_after[2].to_bits() != probe_before[2].to_bits(),
                "F1-C interior leg: the interior probe width did NOT change on a content edit \
                 (before {}, after {}) — the interior froze.",
                probe_before[2],
                probe_after[2]
            );
            // The boundary's OWN definite box is unchanged by the interior edit.
            let boundary_after_edit = rect_of(&runtime, boundary_id);
            assert!(
                approx(boundary_after_edit[2], BIG_W) && approx(boundary_after_edit[3], BIG_H),
                "F1-C interior leg: the boundary's own definite box must stay ≈{BIG_W}×{BIG_H} \
                 across an interior edit, got {boundary_after_edit:?}."
            );
        });
    });
}

/// F1-C dual-walk witness: the definite→different-definite flip pass + every
/// subsequent settle pass run CLEAN under `OPENAPP_SHADOW_DUAL_WALK=1` (the
/// in-reconcile debug cross-check does not panic), AND the final geometry still
/// matches the cold oracle. The env var is set for the WHOLE warm run so the flip
/// pass itself is checked. Post-fix the pin-only reference pins the FRESH box too
/// (identical pin block), so the flip pass does NOT false-diverge.
#[test]
#[allow(unsafe_code)]
fn definite_reflip_runs_clean_under_dual_walk() {
    on_main(|| {
        // SAFETY: single-threaded `on_main` serializer; the var is set + removed
        // within this closure so no other test observes it.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env("OPENAPP_SHADOW_DUAL_WALK", "1") };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_warm(false, 6)));
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env("OPENAPP_SHADOW_DUAL_WALK") };

        let (warm, boundary, _sibling, _pre) = result.unwrap_or_else(|_| {
            panic!(
                "F1-C: the flip pass or a subsequent settle pass PANICKED under \
                 OPENAPP_SHADOW_DUAL_WALK=1 — the in-reconcile dual-walk digest diverged on the \
                 definite→different-definite transition. Post-fix the pin-only reference must pin \
                 the FRESH box (the SAME pin block runs in both modes), so a divergence here means \
                 the reference is still seeded to the stale proxy while production pins fresh."
            )
        });
        assert!(
            approx(boundary[2], BIG_W) && approx(boundary[3], BIG_H),
            "F1-C: under dual-walk the boundary must still re-resolve to ≈{BIG_W}×{BIG_H}, got \
             {boundary:?}."
        );
        let cold = cold(true);
        assert_geometry_bit_equal(&warm, &cold, "DUAL_WALK");
    });
}

// ── Matrix cell (4): NON-DEFINITE → DEFINITE (split RE-ENTRY) ───────────
//
// The ruling's transition matrix completeness item (4): a flagged boundary that
// starts NON-DEFINITE (Auto, unsplit — only T4-a cascade-stop) and is flipped to
// DEFINITE (`Px × Px`) at runtime must cleanly ENGAGE the split and re-resolve to
// the definite box — warm bit-equal a cold Px oracle. Round-2 council checked
// this clean; this arm PINS it. It exercises the SAME pin block from the "other
// side": on the flip-to-definite pass the boundary was NOT split last pass (no
// recorded definiteness), so the split engages one pass later (the §Design-point
// one-pass bootstrap lag) and the fresh-style pin adopts the definite box.

/// A re-entry boundary: `enable.get()` false ⇒ NON-DEFINITE (`Auto`, via
/// `LayoutStyle::default()`, content-sized); true ⇒ DEFINITE `Px(200)×Px(100)`.
struct ReentryBoundary {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    enable: Signal<bool>,
}
impl Renderable for ReentryBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ReentryBoundary {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ReentryBoundary"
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
        if self.enable.get() {
            openapp_widget::LayoutStyle::default()
                .with_width(openapp_widget::Dimension::Px(SMALL_W))
                .with_height(openapp_widget::Dimension::Px(SMALL_H))
        } else {
            // NON-DEFINITE: Auto (content-sized). The interior probe (len=3) makes
            // it 24×20.
            openapp_widget::LayoutStyle::default()
        }
    }
    fn layout_boundary(&self) -> bool {
        true
    }
}

fn build_reentry_tree(enable: Signal<bool>) -> Box<dyn Widget> {
    let boundary = ReentryBoundary {
        inline: vec![Box::new(ContentProbe {
            len: Signal::new(3usize),
        })],
        ids: Vec::new(),
        enable,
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

/// Matrix cell (4) — non-definite → definite split re-entry: start Auto
/// (unsplit), settle, flip to `Px(200)×Px(100)` (definite), settle → warm
/// bit-equal a cold Px oracle. Proves the split cleanly ENGAGES from a
/// non-definite start (the fresh-style pin adopts the definite box).
#[test]
fn nondefinite_to_definite_split_reentry_warm_cold_equal() {
    on_main(|| {
        let (warm, boundary) = {
            let scope = SignalScope::new();
            scope.run(|| {
                let enable = Signal::new(false);
                let mut runtime =
                    Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4715_00c4).unwrap()));
                let (root_id, _h) = runtime.insert_dyn_scoped(build_reentry_tree(enable.clone()));
                runtime.set_root(root_id);
                let mut top = Vec::new();
                runtime.arena().get(root_id).unwrap().children(&mut top);
                let boundary_id = top[0];

                // Settle Auto (non-definite, UNSPLIT — T4-a cascade-stop only).
                for _ in 0..4 {
                    runtime.layout(VIEWPORT);
                    let mut spy = openapp_paint::test_support::MockPainter::default();
                    runtime.paint(&mut spy);
                }
                let pre = rect_of(&runtime, boundary_id);
                assert!(
                    approx(pre[2], 3.0 * CHAR_W) && approx(pre[3], INTERIOR_H),
                    "PREMISE: pre-flip Auto boundary must be content-sized ≈{}×{INTERIOR_H}, got \
                     {pre:?}.",
                    3.0 * CHAR_W
                );

                // FLIP to DEFINITE Px×Px + settle (the split engages one pass
                // later — the bootstrap lag — then the fresh-style pin holds it).
                enable.set(true);
                let _ = runtime.flush_signals();
                for _ in 0..6 {
                    runtime.layout(VIEWPORT);
                    let mut spy = openapp_paint::test_support::MockPainter::default();
                    runtime.paint(&mut spy);
                }
                let g = geometry(&runtime, root_id);
                let b = rect_of(&runtime, boundary_id);
                (g, b)
            })
        };

        // ── ENGAGED gate: the boundary went content-sized → ≈200×100. ────────
        assert!(
            approx(boundary[2], SMALL_W) && approx(boundary[3], SMALL_H),
            "RE-ENTRY: after enabling the definite Px box + 6 settle frames, the boundary is \
             {boundary:?}, not ≈{SMALL_W}×{SMALL_H} — the split failed to engage from a \
             non-definite start."
        );

        // ── warm == cold Px oracle, bit-for-bit. ─────────────────────────────
        let cold_geom = {
            let scope = SignalScope::new();
            scope.run(|| {
                let enable = Signal::new(true);
                let mut runtime =
                    Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4715_00c5).unwrap()));
                let (root_id, _h) = runtime.insert_dyn_scoped(build_reentry_tree(enable.clone()));
                runtime.set_root(root_id);
                runtime.layout(VIEWPORT);
                geometry(&runtime, root_id)
            })
        };
        assert_geometry_bit_equal(&warm, &cold_geom, "REENTRY");
    });
}
