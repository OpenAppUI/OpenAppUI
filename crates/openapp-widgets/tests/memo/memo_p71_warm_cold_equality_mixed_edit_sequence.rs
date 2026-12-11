//! Phase 7.1 — **T1 measure-memo short-circuit**, warm/cold equality across a
//! MIXED edit sequence (mutation-resistant GREEN SEAM; `is_red = false`).
//!
//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║ GREEN SEAM (is_red = false) — EXPECTED TO PASS today AND after the    ║
//! ║ phase7.1 T1 card lands. This is a mutation-resistant ACCEPTANCE GATE  ║
//! ║ for T1's measure-memo short-circuit CORRECTNESS: it extends the       ║
//! ║ inv_p415_layout_warm_cold_equality cache-transparency oracle to the   ║
//! ║ per-KEYSTROKE mark-path the memo touches.                             ║
//! ║                                                                       ║
//! ║ This witness is NOT a behavioral RED for T1 (the DirtyBits-           ║
//! ║ downgrade / zero-solve-invocation observables are RED today and are   ║
//! ║ pinned by the sibling behavioral witness). A clean behavioral RED     ║
//! ║ for the *correctness* half of T1 is infeasible — the correct-today    ║
//! ║ reflow path already produces the right bounds, so warm==cold is       ║
//! ║ GREEN both before and after the memo lands. Per                       ║
//! ║ WORKFLOW_PLANNING_GUIDE "Coverage allowance", this ships as an        ║
//! ║ explicit `is_red = false` GREEN seam gated on the documented          ║
//! ║ mutation below.                                                        ║
//! ║                                                                       ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken `to_bits` equality   ║
//! ║ to an approximate compare. DO NOT replace the fresh-runtime COLD      ║
//! ║ oracle with a same-runtime re-pass (that would let a nothing-dirty    ║
//! ║ skip gate vacuate the whole property — see the sibling p4.15 witness  ║
//! ║ header).                                                              ║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                              ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! # The property (band-aid-immune, vacuity-immune)
//!
//! Drive a **WARM** runtime through a MIXED sequence of edits — some that
//! leave a content-leaf's measured size UNCHANGED and some that CHANGE it —
//! via the production `Signal::set` + `Runtime::flush_signals` +
//! `Runtime::layout` path (end-of-frame `paint` clears every `DirtyBits`
//! between edits, exactly like a real frame loop). After the final edit its
//! committed `WidgetBounds` must be **bit-equal** (`f32::to_bits` on all four
//! rect fields, identical id set / DFS structure) to a **FRESH COLD** runtime
//! that solves the identical FINAL tree at the same viewport.
//!
//! ```text
//!   warm_after_mixed_sequence[id].{x,y,w,h}.to_bits()
//!     == cold_final_tree[id].{x,y,w,h}.to_bits()
//! ```
//!
//! The cold side genuinely computes (a fresh runtime has nothing cached and
//! nothing to skip), so **no present or future nothing-dirty / memo
//! short-circuit skip gate can vacuate this witness** — that is the design
//! delta over a plain same-runtime relayout-determinism shape (which would
//! degenerate to `x == x` under a global skip gate).
//!
//! # Why GREEN today / what the memo must preserve
//!
//! Today (no measure memo — `runtime.rs` `FieldTag::LayoutAffecting` arm
//! ~3275-3292 unconditionally `mark_layout` + `ancestor_walk_for_layout`):
//! EVERY edit — same-size or size-changing — marks the leaf `layout_dirty`,
//! cascades, and reflows. The reflow is correct, so warm == cold. GREEN.
//!
//! After T1 (measure-memo short-circuit at the LayoutAffecting mark path,
//! reading the C61 `layout_constraints` last-resolved-width + last-committed
//! size sidecar): a **same-size** edit is DOWNGRADED to `mark_paint` only —
//! the leaf keeps its prior `layout_dirty`-clear bit, the P4.15.15 skip gate
//! (`runtime.rs` ~8174-8207) skips the whole solve+commit pass, and the leaf
//! RE-USES its prior committed rect. That reused rect must STILL bit-equal a
//! cold solve. A **size-changing** edit skips the memo (measured size
//! differs) and cascades+reflows exactly as today, and that reflow must STILL
//! bit-equal a cold solve. The witness interleaves both so the warm state at
//! the end is a MIX of memo-reused clean subtrees and freshly-reflowed dirty
//! ones — the exact regime where a broken memo bites.
//!
//! # Mutation that flips it RED (greenability trace, Phase-4.8 discipline)
//!
//! The load-bearing mutation this seam catches is a **memo that downgrades a
//! leaf whose size DID change** — i.e. the short-circuit's size-equality test
//! is too loose (compares the wrong key, ignores the resolved-width axis,
//! rounds, or is stubbed to "always equal"). Such a memo would downgrade a
//! genuine size-changing edit to `mark_paint` only; the P4.15.15 skip gate
//! then skips the reflow and the leaf (and every sibling positioned
//! downstream of it) is left at its STALE prior rect on the warm side, while
//! the fresh COLD runtime computes the correct FINAL geometry → bit-
//! divergence → RED at the load-bearing `to_bits` compare. Concretely: revert
//! the T1 memo's `measured_size != last_committed_size ⇒ cascade` guard to an
//! unconditional downgrade and this witness goes RED (AP#18 revert-replay:
//! the guard's presence is what keeps it GREEN).
//!
//! Additional mutations this seam catches:
//! - Memo serves a STALE cached size for the same-size path so the reused
//!   warm rect no longer matches a cold solve → RED at the `to_bits` compare.
//! - Memo suppresses an INDEPENDENTLY-dirty structural widget in the same
//!   flush (over-broad downgrade) → the structural region freezes stale →
//!   RED.
//! - Break fresh-arena id / DFS determinism (id-keyed memo collisions across
//!   rebuilds) → RED at the structural-correspondence assert.
//!
//! # Seam (canonical)
//!
//! All rects via `Runtime::bounds_for_test_support().get(id)`; ids from the
//! recursive `Widget::children` DFS from `Runtime::root()`. Fresh-arena id
//! allocation is deterministic (`WidgetArena::next_id` starts at
//! `NonZeroU64::MIN` per arena) so warm and cold enumerate the IDENTICAL
//! structure — asserted, not assumed. Edits go through the REAL
//! `Signal::set` + `Runtime::flush_signals` path (NOT a test-only mark seam),
//! and each edit is followed by a real `Runtime::paint` so `DirtyBits` are
//! cleared between edits exactly as a production frame loop does — the memo
//! (once it exists) reads the SAME per-frame state a live keystroke produces.
//!
//! Main-thread affinity: the openapp-signals runtime is main-thread-pinned,
//! so every runtime touch runs on the singleton `on_main` worker (the crate's
//! established pattern — see `inv_p413_common`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::on_main;

use std::num::NonZeroU64;

use openapp_geo::Insets;
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    AlignItems, FlexDirection, LayoutStyle, PaintCtx, Renderable, Runtime, TaffyStyleContribution,
    Widget, WidgetArena,
};

/// Bit-pattern equality on all four rect fields via `f32::to_bits`.
fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

/// Fixed-size leaf (intrinsic = declared size) — a clean sibling whose rect
/// must stay put across edits it does not participate in.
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
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.w,
            height: self.h,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

/// The `size(marker)` table: distinct markers that map to the SAME size are
/// "same-size edits" (a content change with no measured-size change — the
/// class T1's memo downgrades to paint-only); markers that map to a DIFFERENT
/// size are "size-changing edits" (the class T1's memo must still reflow).
///
/// Modeling text as an intrinsic-size table (rather than shaping real glyphs)
/// keeps the size boundary EXACT and bit-stable so `to_bits` equality is a
/// deterministic oracle. It is a faithful stand-in for the memo's real key:
/// the memo compares the leaf's re-measured size at its resolved width to its
/// last-committed size — here the table IS that measured size, and the memo
/// (once wired) would compare `size(new_marker)` to `size(old_marker)`.
fn size_for_marker(marker: u32) -> f32 {
    // Markers {0,1,2} all measure 60.0 (same-size class — content differs,
    // size identical); markers {10,11} measure 60.0 too; markers {20,21}
    // measure 140.0; marker 30 measures 96.0. So a 0→1 edit is same-size,
    // a 1→20 edit is size-changing, a 20→21 edit is same-size, a 21→30 edit
    // is size-changing, etc.
    match marker {
        0 | 1 | 2 | 10 | 11 => 60.0,
        20 | 21 => 140.0,
        30 => 96.0,
        _ => 48.0,
    }
}

/// Leaf whose intrinsic size is `size(marker)` where `marker` is read from a
/// `Signal<u32>`. The read (in BOTH `Renderable::layout` and
/// `taffy_style_contribution`) registers the `LayoutAffecting` edge, so
/// `Signal::set` + `Runtime::flush_signals` marks exactly this leaf
/// `layout_dirty` — the production per-keystroke mark path T1's memo hooks.
///
/// Crucially: a same-size edit (marker 0→1) STILL genuinely dirties this leaf
/// through the real signal path (the tracked value changed), so the memo
/// short-circuit — not the absence of a dirty — is what must downgrade it.
struct ContentLeaf {
    marker: Signal<u32>,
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
        "ContentLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let s = size_for_marker(self.marker.get());
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: s,
            height: s,
        }))
    }
}

const FRAME_W: f32 = 260.0;
const FRAME_H: f32 = 260.0;

/// Fixed-size (Px/Px-styled) frame container. Because BOTH `width` and
/// `height` are `Dimension::Px`, the dirty cascade from its descendant STOPS
/// here (`ancestor_intrinsic_dep_check` returns `false`), so the frame and the
/// root stay layout-CLEAN while the content leaf is dirty — the "descendant
/// dirty, root clean" regime the P4.15.15 skip gate (and T1's memo) key on.
/// No custom placement hook (default fallback stacking path runs each child's
/// own `layout()` under its own tracking guard). Mirrors the sibling
/// inv_p415 `FixedFrame`; if a future card retires the fallback path,
/// re-derive this fixture — the behavioral contract (warm == cold) is what
/// must survive.
struct FixedFrame {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl FixedFrame {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(FRAME_W))
                .with_height(Dimension::Px(FRAME_H)),
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for FixedFrame {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedFrame {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedFrame"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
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
}

/// Root Column-like stacking container: lays its children out top-to-bottom
/// with a fixed gap. A trailing clean leaf sits BELOW the frame so its
/// position is downstream of the frame's committed content — a warm pass that
/// mis-commits the content leaf after a mixed sequence displaces this clean
/// sibling and breaks equality. Self-contained (not the `column()` builder) so
/// the fixture is robust against builder-surface churn.
struct RootStack {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl RootStack {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        // A plain flex Column with a small gap via the TaffyStyleContribution
        // below; the root sizes to the viewport / content per the
        // reconciler's root rules — matching a real app root.
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for RootStack {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RootStack {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RootStack"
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
        Some(
            TaffyStyleContribution::flex(FlexDirection::Column)
                .with_gap(6.0)
                .with_padding(Insets {
                    top: 4.0,
                    right: 4.0,
                    bottom: 4.0,
                    left: 4.0,
                })
                .with_align(AlignItems::Start),
        )
    }
}

const VIEWPORT: Size = Size {
    width: 480.0,
    height: 800.0,
};

/// Root over [ContentLeaf-A, FixedFrame[ContentLeaf-B, FixedLeaf], trailing
/// FixedLeaf]. TWO independent content leaves so the mixed sequence can dirty
/// them in different edit classes on the same flush (leaf A same-size while
/// leaf B size-changing, etc.) — exercising the "same flush dirties a
/// downgrade-eligible leaf AND a genuine-reflow leaf" interaction ENTRIES
/// calls out. The Px/Px frame keeps leaf B's cascade off the root; leaf A
/// sits at root level so ITS cascade DOES reach the root (mixing the clean-
/// root and dirty-root regimes across the sequence).
fn build_tree(marker_a: Signal<u32>, marker_b: Signal<u32>) -> Box<dyn Widget> {
    let frame = FixedFrame::new(vec![
        Box::new(ContentLeaf { marker: marker_b }),
        Box::new(FixedLeaf { w: 70.0, h: 70.0 }),
    ]);
    let root = RootStack::new(vec![
        Box::new(ContentLeaf { marker: marker_a }),
        Box::new(frame),
        Box::new(FixedLeaf { w: 50.0, h: 20.0 }),
    ]);
    Box::new(root)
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

fn assert_warm_equals_cold(warm: &Geometry, cold: &Geometry, leg: &str) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "WARM/COLD EQUALITY VIOLATION [{leg}]: warm walked {} widgets, cold {} — \
         identical final specs must enumerate identical structures.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "WARM/COLD EQUALITY VIOLATION [{leg}]: DFS position {i} is `{wn}` warm but \
             `{cn}` cold — structural correspondence broken (id/DFS determinism)."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!(
                "WARM/COLD EQUALITY VIOLATION [{leg}]: `{wn}` (pos {i}) has NO rect after the \
                 WARM mixed sequence — a skip gate suppressed the bounds-commit walk for a \
                 widget the cold oracle DID commit."
            )
        });
        let cr = cr.unwrap_or_else(|| {
            panic!("HARNESS PREMISE BROKEN [{leg}]: cold `{cn}` (pos {i}) has no rect.")
        });
        assert!(
            wr.iter().all(|v| v.is_finite()) && cr.iter().all(|v| v.is_finite()),
            "WARM/COLD EQUALITY VIOLATION [{leg}]: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
        );
        assert!(
            rect_bits_equal(wr, cr),
            "WARM/COLD EQUALITY VIOLATION [{leg}]: `{wn}` (pos {i}) differs BIT-PATTERN between \
             the WARM runtime (after a mixed same-size / size-changing edit sequence) and the \
             COLD fresh-runtime oracle solving the identical FINAL tree.\n  warm = {wr:?}\n  \
             cold = {cr:?}\nThe load-bearing T1 mutation: a memo that DOWNGRADES a leaf whose \
             size DID change serves this stale rect on the warm side while the cold tree \
             computes the correct FINAL geometry. Fix the memo's size-equality guard (phase7.1 \
             T1); do NOT weaken to an approximate compare; do NOT replace the cold oracle with a \
             same-runtime re-pass."
        );
    }
    assert!(
        warm.len() >= 6,
        "NON-VACUITY [{leg}]: only {} widgets compared (need >= 6: RootStack + 2 ContentLeaf + \
         FixedFrame + 2 FixedLeaf).",
        warm.len()
    );
}

/// Build a warm runtime, drive the given `(marker_a, marker_b)` edit sequence
/// through the REAL `Signal::set` + `flush_signals` + `layout` + `paint` frame
/// loop, and return the committed geometry after the LAST edit. `initial` is
/// laid out first (pass 1, the "opened document" state); each subsequent step
/// is one keystroke-frame.
fn warm_after_sequence(window_raw: u64, initial: (u32, u32), steps: &[(u32, u32)]) -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let marker_a = Signal::new(initial.0);
        let marker_b = Signal::new(initial.1);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
        let (root_id, _h) =
            runtime.insert_dyn_scoped(build_tree(marker_a.clone(), marker_b.clone()));
        runtime.set_root(root_id);

        // Pass 1 + paint (opened-document frame; clears DirtyBits).
        runtime.layout(VIEWPORT);
        let mut spy = openapp_paint::test_support::MockPainter::default();
        runtime.paint(&mut spy);

        // Each step = one keystroke-frame: set signals, flush (bridges the
        // enqueued (widget, LayoutAffecting) marks onto arena layout_dirty
        // bits + runs the ancestor cascade / T1 memo), layout, paint.
        for &(a, b) in steps {
            marker_a.set(a);
            marker_b.set(b);
            let _ = runtime.flush_signals();
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }

        geometry(&runtime, root_id)
    })
}

/// Build a FRESH COLD runtime that solves the identical FINAL tree in one
/// solve — nothing cached, nothing to skip.
fn cold_at_final(window_raw: u64, final_markers: (u32, u32)) -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let marker_a = Signal::new(final_markers.0);
        let marker_b = Signal::new(final_markers.1);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(marker_a, marker_b));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        geometry(&runtime, root_id)
    })
}

/// GREEN SEAM — warm/cold equality after a MIXED same-size / size-changing
/// edit sequence driven through the production signal path.
///
/// The sequence deliberately interleaves both edit classes on both leaves so
/// the FINAL warm state is a mix of memo-reused (same-size) and freshly-
/// reflowed (size-changing) subtrees. See per-step annotations.
#[test]
fn warm_mixed_edit_sequence_equals_cold_final_tree() {
    let (warm, cold) = on_main(|| {
        // initial: A=0 (60), B=0 (60).
        let initial = (0u32, 0u32);
        // Mixed keystroke-frames. size_for_marker: {0,1,2,10,11}=60,
        // {20,21}=140, {30}=96, else=48.
        let steps: &[(u32, u32)] = &[
            (1, 0),   // A: 0→1 SAME-SIZE (60→60); B unchanged.
            (1, 20),  // B: 0→20 SIZE-CHANGING (60→140); A unchanged.
            (20, 20), // A: 1→20 SIZE-CHANGING (60→140); B unchanged.
            (20, 21), // B: 20→21 SAME-SIZE (140→140); A unchanged.
            (2, 21),  // A: 20→2 SIZE-CHANGING (140→60); B unchanged.
            (2, 11),  // B: 21→11 SIZE-CHANGING (140→60); A unchanged.
            (10, 11), // A: 2→10 SAME-SIZE (60→60); B unchanged.
            (10, 30), // B: 11→30 SIZE-CHANGING (60→96); A unchanged.
        ];
        let final_markers = *steps.last().unwrap(); // (10, 30)

        let warm = warm_after_sequence(0x7100_0001, initial, steps);
        let cold = cold_at_final(0x7100_0002, final_markers);
        (warm, cold)
    });

    // Harness premise: cold oracle's content leaves ended at their FINAL
    // sizes (guards against the table / signal wiring silently no-op'ing).
    let content_rects: Vec<[f32; 4]> = cold
        .iter()
        .filter(|(n, _)| n == "ContentLeaf")
        .filter_map(|(_, r)| *r)
        .collect();
    assert_eq!(
        content_rects.len(),
        2,
        "HARNESS PREMISE BROKEN: cold oracle must contain exactly 2 ContentLeaf rects, got {}.",
        content_rects.len()
    );
    // final A marker 10 → 60, final B marker 30 → 96.
    let a_size = size_for_marker(10);
    let b_size = size_for_marker(30);
    assert!(
        content_rects
            .iter()
            .any(|r| r[2].to_bits() == a_size.to_bits() && r[3].to_bits() == a_size.to_bits()),
        "HARNESS PREMISE BROKEN: no cold ContentLeaf at final A size {a_size}×{a_size}; \
         rects = {content_rects:?}."
    );
    assert!(
        content_rects
            .iter()
            .any(|r| r[2].to_bits() == b_size.to_bits() && r[3].to_bits() == b_size.to_bits()),
        "HARNESS PREMISE BROKEN: no cold ContentLeaf at final B size {b_size}×{b_size}; \
         rects = {content_rects:?}."
    );
    // A and B ended at DIFFERENT sizes, so at least one size-changing edit
    // genuinely reflowed (non-vacuity of the size-changing arm).
    assert_ne!(
        a_size.to_bits(),
        b_size.to_bits(),
        "test design: final A and B sizes must differ so a size-changing reflow is observable."
    );

    assert_warm_equals_cold(&warm, &cold, "mixed-sequence");
}

/// GREEN SEAM — a sequence of ONLY same-size edits still converges to the cold
/// oracle. Isolates the memo's downgrade path: after several same-size edits
/// the warm rects (once the memo reuses them) must STILL equal a cold solve at
/// the final markers. Today (no memo) this reflows; after T1 the leaves are
/// downgraded to paint-only and the reused rects are what get compared —
/// either way, warm == cold.
#[test]
fn warm_same_size_only_sequence_equals_cold() {
    let (warm, cold) = on_main(|| {
        let initial = (0u32, 10u32); // A=60, B=60
        let steps: &[(u32, u32)] = &[
            (1, 10),  // A: 0→1 same-size (60→60)
            (2, 10),  // A: 1→2 same-size (60→60)
            (2, 11),  // B: 10→11 same-size (60→60)
            (10, 11), // A: 2→10 same-size (60→60)
        ];
        let final_markers = *steps.last().unwrap();
        let warm = warm_after_sequence(0x7100_0003, initial, steps);
        let cold = cold_at_final(0x7100_0004, final_markers);
        (warm, cold)
    });
    assert_warm_equals_cold(&warm, &cold, "same-size-only");
}

/// GREEN SEAM — a sequence of ONLY size-changing edits converges to the cold
/// oracle. Isolates the memo's reflow (non-downgrade) path: every edit changes
/// the measured size, so the memo (once wired) must NEVER downgrade and the
/// warm reflow must equal a cold solve at the final markers.
#[test]
fn warm_size_changing_only_sequence_equals_cold() {
    let (warm, cold) = on_main(|| {
        let initial = (0u32, 0u32); // A=60, B=60
        let steps: &[(u32, u32)] = &[
            (20, 0),  // A: 60→140
            (20, 20), // B: 60→140
            (30, 20), // A: 140→96
            (30, 30), // B: 140→96
            (0, 30),  // A: 96→60
        ];
        let final_markers = *steps.last().unwrap();
        let warm = warm_after_sequence(0x7100_0005, initial, steps);
        let cold = cold_at_final(0x7100_0006, final_markers);
        (warm, cold)
    });
    assert_warm_equals_cold(&warm, &cold, "size-changing-only");
}
