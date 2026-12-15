//! **Damage-pipeline hardening — three documented-but-untested branches.**
//!
//! The existing P3.7/P3.9 boundary tests cover the *move/resize* case of
//! the `bounds_prev` damage union, the *all-Auto* and *both-Px* corners of
//! the ancestor intrinsic-size stop-condition, and the *bare*
//! `mark_accessibility` primitive. This file fills the gaps that the prose
//! in `runtime.rs` / `dirty.rs` claims but no test pins:
//!
//! 1. **Widget-REMOVED `bounds_prev` survival** (`runtime.rs:2436-2439`):
//!    "`bounds_prev` survives one frame past removal so the damage set
//!    erases the widget's last-painted pixels." Distinct from the move
//!    case — here `bounds_current` is *absent* and the union is just the
//!    prev rect. A mutant that drops removed widgets from the damage walk
//!    must fail.
//!
//! 2. **Percent / mixed-dimension ancestor stop-condition**
//!    (`runtime.rs:ancestor_intrinsic_dep_check`, the documented v0.1
//!    rule): an ancestor is fixed-size (STOPS the cascade) iff BOTH
//!    `width` and `height` are `Dimension::Px`. A `Percent` ancestor, or a
//!    mixed `Auto`+`Px` ancestor, is intrinsic-dependent → the
//!    `layout_dirty` cascade CONTINUES through it. Only all-Auto and
//!    both-Px were previously pinned.
//!
//! 3. **`AccessibilityOnly` FieldTag end-to-end propagation**
//!    (`runtime.rs:2204` arm, reached via `flush_signals` →
//!    `drain_pending_signal_dirty` → `apply_pending_signal_dirty`): an
//!    accessibility-only enqueue flips the per-widget `accessibility_dirty`
//!    bit through the FULL frame-loop drain entry (`flush_signals`, the
//!    method the production frame calls) — NOT just the bare
//!    `DirtyBits::mark_accessibility` primitive — and does NOT spill into
//!    `layout_dirty` / `paint_dirty` (the three bits are independent,
//!    ARCH §12.3).
//!
//! All assertions are over REAL observables: the `paint::damage_rect`
//! trace's `w`/`h` (the damage set's bounding rect, computed inside
//! `Runtime::paint`), the public `bounds_prev_for_test_support` snapshot,
//! and the per-widget `WidgetArena::dirty_bits_for` sidecar — never an
//! `is_some()`-style plumbing proxy.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_style::Dimension;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Runtime, Widget, WidgetArena};

// ── Singleton main-thread worker (signal runtime is `!Send`) ──────────
//
// cargo spawns a fresh OS thread per `#[test]`; the signal runtime + the
// widget-dirty queue are thread-local and main-thread-asserted, so every
// test body is funneled through ONE worker thread.

use openapp_test_worker::on_main;

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 600.0,
};

/// Pull the `w`/`h` floats from the LAST `paint::damage_rect` trace event.
fn damage_rect_wh(records: &[openapp_trace::TraceRecord]) -> Option<(f64, f64)> {
    let ev = records
        .iter()
        .rev()
        .find(|r| r.name == "paint::damage_rect")?;
    let mut w = None;
    let mut h = None;
    for (k, v) in &ev.fields {
        if let OwnedFieldValue::F64(n) = v {
            if k == "w" {
                w = Some(*n);
            } else if k == "h" {
                h = Some(*n);
            }
        }
    }
    Some((w?, h?))
}

fn fresh_runtime(raw: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()))
}

// ══════════════════════════════════════════════════════════════════════
// Fixtures
// ══════════════════════════════════════════════════════════════════════

/// A fixed-size leaf that reads NO signals. Its only job is to occupy a
/// known rect so its `bounds_prev` is a known geometry.
struct FixedLeaf {
    side: f32,
}
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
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
    // P4.15.14-a3 (ruling #12) — Class-1 mirror: no signal to read;
    // the hook mirrors the `layout()` body's side×side intrinsic size
    // so the leaf keeps its known rect on the connected pass (the
    // warmup-time `live_bounds`-fallback geometry collapse is exactly
    // what reddened the Branch-1 legs under the 14-a deletion).
    // `layout()` body UNCHANGED.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.side,
            height: self.side,
        }))
    }
}

/// A leaf whose intrinsic size is driven by a `Signal<f32>` read on its
/// layout-feeding surface — the `layout()` body (bridged walk) AND the
/// per-pass `taffy_style_contribution()` hook (the connected pass's read surface,
/// P4.15.14-a3 Class-1 mirror; `layout()` body UNCHANGED) — registering
/// a LayoutAffecting edge so writing the signal marks it `mark_layout`
/// (all three bits) and resizes it.
struct ResizingLeaf {
    side: Signal<f32>,
}
impl Renderable for ResizingLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ResizingLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ResizingLeaf"
    }
    // P4.15.14-a3 (ruling #12) — Class-1 mirror: the `layout()` body's
    // `side.get()` read + its s×s size on the connected pass's
    // per-pass `taffy_style_contribution → IntrinsicLeaf` hook (the
    // `WarmColdSignalLeaf` precedent), so the LayoutAffecting edge
    // registers under the re-homed `shadow.rs` reconcile guard and the
    // leaf tracks the CURRENT signal value every pass.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let s = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: s,
            height: s,
        }))
    }
}

/// Container with an optional `LayoutStyle` (box-sizing) override + inline
/// children drained at registration. Mirrors the `StyledContainer` shape used
/// by the existing P3.7 ancestor-walk boundary test (both source the fence
/// dimensions from `layout_style()` — refactor #24).
struct StyledContainer {
    layout_override: Option<LayoutStyle>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl StyledContainer {
    fn new() -> Self {
        Self {
            layout_override: None,
            inline: Vec::new(),
            ids: Vec::new(),
        }
    }
    fn with_layout(mut self, s: LayoutStyle) -> Self {
        self.layout_override = Some(s);
        self
    }
    fn child(mut self, c: impl Widget + 'static) -> Self {
        self.inline.push(Box::new(c));
        self
    }
}
impl Renderable for StyledContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StyledContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "StyledContainer"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.layout_override.unwrap_or_default()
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

/// A leaf that reads NO signals — used as a sibling sentinel for the
/// AccessibilityOnly test (its bits must stay clean).
struct QuietLeaf;
impl Renderable for QuietLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for QuietLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "QuietLeaf"
    }
    // P4.15.14-a3 (ruling #12) — Class-1 mirror: no signal to read
    // (quiet BY DESIGN — its clean bits are the sentinel observable);
    // the hook mirrors only the `layout()` body's 30×30 intrinsic size
    // so the leaf keeps real geometry on the connected pass.
    // `layout()` body UNCHANGED.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 30.0,
            height: 30.0,
        }))
    }
}

fn fixed_px_root() -> LayoutStyle {
    LayoutStyle::default()
        .with_width(Dimension::Px(VIEWPORT.width))
        .with_height(Dimension::Px(VIEWPORT.height))
}

fn paint_once(runtime: &mut Runtime) {
    let mut spy = openapp_paint::test_support::MockPainter::default();
    runtime.paint(&mut spy);
}

// ══════════════════════════════════════════════════════════════════════
// Branch 1 — widget-REMOVED `bounds_prev` survival.
//
// Contract (`runtime.rs:2436-2439`): when a widget is removed, its
// `bounds_prev` (the last-painted rect) survives one frame so the damage
// set on the NEXT frame includes it — erasing the widget's vacated pixels
// — even though its `bounds_current` is gone.
//
// We mount Root[Px,Px] > [ Removable(80×80) , Stable(60×60) ]. We drive a
// frame so both leaves paint and `snapshot_bounds_prev` captures their
// rects. We capture the Removable leaf's last-painted rect. Then we remove
// it (deferred-drop drain). On the NEXT frame's `compute_damage_set`, the
// removed leaf's `bounds_prev` rect MUST contribute to the damage set so
// its pixels are erased. The Root carries a fixed Px/Px style so a child
// removal does not cascade `layout_dirty` to the whole-viewport root and
// drown the signal.
//
// The observable is the `paint::damage_rect` trace's bounding rect: it must
// COVER the removed leaf's last-painted rect.
//
// ── GREEN since the P3.9 removed-widget erasure fix ───────────────────
// Previously `#[ignore]`'d RED: `compute_damage_set` walked ONLY
// `arena.id_to_slot` (the live-widget identity map), so a removed widget —
// gone from `id_to_slot` but with a one-frame-surviving `bounds_prev`
// entry — was never contributed, and its vacated pixels were never erased
// (contradicting the rustdoc at `runtime.rs:2436-2439` / `dirty.rs:57-61`).
// FIXED in `runtime.rs::compute_damage_set`: a second loop now contributes
// the `bounds_prev` rect of every id present in `bounds_prev` but absent
// from the live arena (the removal case), firing exactly once before
// `snapshot_bounds_prev` drops the entry. This test now asserts the
// erasure end-to-end: the `paint::damage_rect` event fires on the
// post-removal frame and its rect covers the removed leaf's 80×80 bounds.
// ══════════════════════════════════════════════════════════════════════
#[test]
fn damage_bounds_prev_removed_and_propagation_removed_widget_contributes_to_next_frame_damage() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = fresh_runtime(1);

            let removable = FixedLeaf { side: 80.0 };
            let stable = FixedLeaf { side: 60.0 };
            let root = StyledContainer::new()
                .with_layout(fixed_px_root())
                .child(removable)
                .child(stable);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // ── Frame 1: lay out + paint. End-of-paint `snapshot_bounds_prev`
            //    captures both leaves' rects; end-of-paint clear zeroes the
            //    dirty bits.
            runtime.layout(VIEWPORT);
            paint_once(&mut runtime);

            // Resolve child ids.
            let mut kids: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut kids);
            assert_eq!(kids.len(), 2, "root has 2 children");
            let removable_id = kids[0];
            let stable_id = kids[1];

            // The removed leaf's last-painted rect — captured from the
            // frame-1 bounds BEFORE removal. This is the geometry the
            // damage set must cover next frame to erase the vacated pixels.
            let removed_last_rect = runtime
                .bounds_for_test_support()
                .get(removable_id)
                .expect("removable leaf has frame-1 bounds");
            assert!(
                (removed_last_rect.size.width - 80.0).abs() < 0.5,
                "setup: removable leaf must be 80 wide in frame 1; got {removed_last_rect:?}"
            );

            // Confirm the prev-frame snapshot now holds the removable
            // leaf's rect (the survival precondition).
            let prev_snapshot = runtime
                .bounds_prev_for_test_support(removable_id)
                .expect("frame-1 snapshot must hold the removable leaf's bounds");
            assert!(
                (prev_snapshot.size.width - 80.0).abs() < 0.5,
                "setup: bounds_prev[removable] must be 80 wide post-frame-1; got {prev_snapshot:?}"
            );

            // ── Remove the leaf (deferred-drop record + drain). After the
            //    drain the leaf is gone from the arena; per the contract its
            //    `bounds_prev` entry survives this one frame.
            runtime.remove_widget(removable_id);
            runtime.drain_drop_queue_for_test_support();
            assert!(
                runtime.arena().get(removable_id).is_none(),
                "post-drain: removable leaf must be gone from the arena"
            );

            // ── Frame 2: lay out, THEN observe the `bounds_prev` survival
            //    half BEFORE paint. The frame-2 `compute_damage_set` runs at
            //    the TOP of paint, reading `bounds_prev` before
            //    `snapshot_bounds_prev` overwrites it at end-of-paint — so
            //    this is the exact state the damage walk sees.
            runtime.layout(VIEWPORT);

            // Survival half (works): the removed leaf's `bounds_prev` entry
            // is STILL present post-removal — `arena.remove` intentionally
            // does NOT prune it (per the one-frame-survival contract,
            // dirty.rs:57-61). This makes the FOLLOWING failure precise: the
            // data the contract relies on exists; only the contribution path
            // in `compute_damage_set` is missing.
            let survived = runtime.bounds_prev_for_test_support(removable_id);
            assert!(
                survived.is_some_and(|r| (r.size.width - 80.0).abs() < 0.5),
                "survival half: bounds_prev[removable] must STILL hold the 80×80 rect after \
                 removal (it survives one frame per dirty.rs:57-61). got {survived:?}. \
                 If this passes but the damage assertion below fails, the bug is precisely \
                 that `compute_damage_set` never CONTRIBUTES the surviving rect."
            );

            let trace = TestSubscriber::install();
            paint_once(&mut runtime);
            let records = trace.subscriber().records();
            drop(trace);

            let (got_w, got_h) = damage_rect_wh(&records).expect(
                "a paint::damage_rect trace event must fire on the post-removal frame so the \
                 removed widget's vacated pixels can be erased",
            );

            // The damage rect must COVER the removed leaf's last-painted
            // rect (80×80). The stable sibling is 60×60 and was clean, so on
            // its own it could not produce an 80px extent — an 80px damage
            // rect is only possible if the removed leaf's `bounds_prev`
            // contributed.
            assert!(
                got_w >= removed_last_rect.size.width as f64 - 0.5
                    && got_h >= removed_last_rect.size.height as f64 - 0.5,
                "Branch-1 (runtime.rs:2436-2439): the post-removal frame's damage rect \
                 ({got_w}×{got_h}) MUST cover the removed leaf's last-painted rect \
                 ({removed_last_rect:?}) so its vacated pixels are erased. A removed widget's \
                 `bounds_prev` must survive one frame and contribute to `compute_damage_set`. \
                 If the damage rect is smaller (or no event fired), the removed widget was \
                 dropped from the damage walk and its pixels would never be erased.",
            );
            // Non-vacuity / sibling-floor: the stable sibling is only 60px,
            // so an 80px extent strictly exceeds anything the sibling alone
            // could produce — proving the removed leaf's contribution.
            let _ = stable_id;
        });
    });
}

// Load-bearing companion: prove the Branch-1 witness is NOT vacuous by
// pinning that the removed leaf's last rect (80) STRICTLY exceeds the
// stable sibling's rect (60). If they were equal the 80px damage assertion
// could not distinguish "removed leaf contributed" from "sibling alone".
#[test]
fn damage_bounds_prev_removed_and_propagation_removed_rect_strictly_exceeds_clean_sibling() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = fresh_runtime(2);
            let removable = FixedLeaf { side: 80.0 };
            let stable = FixedLeaf { side: 60.0 };
            let root = StyledContainer::new()
                .with_layout(fixed_px_root())
                .child(removable)
                .child(stable);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);
            runtime.layout(VIEWPORT);
            paint_once(&mut runtime);

            let mut kids: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut kids);
            let removable_rect = runtime
                .bounds_for_test_support()
                .get(kids[0])
                .expect("removable bounds");
            let stable_rect = runtime
                .bounds_for_test_support()
                .get(kids[1])
                .expect("stable bounds");
            assert!(
                removable_rect.size.width > stable_rect.size.width + 1.0,
                "vacuity guard: the removable leaf ({removable_rect:?}) must be STRICTLY larger \
                 than the clean sibling ({stable_rect:?}) so the Branch-1 damage assertion \
                 genuinely distinguishes the removed leaf's contribution."
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════
// Branch 1b — removed-widget erasure FIRES EXACTLY ONCE (no perpetual
// re-erase). [council hole #2 MEDIUM]
//
// Contract (`runtime.rs:2526-2541` + `:2531-2537`): the removed-widget
// contribution in `compute_damage_set` "fires exactly once" because
// `snapshot_bounds_prev` (`runtime.rs:2383-2403`, run at end-of-paint)
// CLEARS `bounds_prev` and repopulates it ONLY from the *live* `id_to_slot`
// set. So:
//   • Frame 2 paint: removed id is in `bounds_prev` (snapshotted frame 1)
//     but absent from the live arena → the second loop contributes its
//     last-painted rect → erasure fires (paint::damage_rect covers 80×80).
//     Then frame-2 end-of-paint `snapshot_bounds_prev` DROPS the removed
//     id from `bounds_prev` (it is no longer live).
//   • Frame 3 paint: removed id is NO LONGER in `bounds_prev`, so
//     `compute_damage_set` cannot re-contribute it → the vacated rect is
//     NOT re-erased.
//
// This is the invariant the fix's rustdoc claims ("no perpetual re-erase")
// but no test pinned — `bounds_prev_len_for_test_support` had ZERO call
// sites before this test. We assert, on frame 3:
//   (a) bounds_prev_for_test_support(removed_id) is None AND the removed id
//       was dropped from bounds_prev (len shrank by exactly that entry —
//       compared against the live-only count), and
//   (b) frame 3's paint::damage_rect either does NOT fire or does NOT cover
//       the vacated 80×80 rect.
//
// MUTATION RESISTANCE: a mutant where `snapshot_bounds_prev` fails to prune
// the removed id (e.g. drops the `bounds_prev.clear()`, or re-inserts dead
// entries → re-erase forever) leaves the removed id in `bounds_prev` on
// frame 3. Then (a) bounds_prev_for_test_support(removed_id) would be
// Some(80×80), the len would NOT have shrunk, AND (b) frame 3's damage rect
// would again cover the vacated 80×80 — all three failing the assertions
// below. The env-gated partial-repaint clip is irrelevant here: the
// `paint::damage_rect` trace + DamageSet are computed UNCONDITIONALLY
// (`runtime.rs:5694-5713`), so no OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT / env
// mutex is needed (same as the Branch-1 sibling test above).
// ══════════════════════════════════════════════════════════════════════
#[test]
fn damage_bounds_prev_removed_and_propagation_erasure_fires_once_no_perpetual_re_erase() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = fresh_runtime(7);

            let removable = FixedLeaf { side: 80.0 };
            let stable = FixedLeaf { side: 60.0 };
            let root = StyledContainer::new()
                .with_layout(fixed_px_root())
                .child(removable)
                .child(stable);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // ── Frame 1: lay out + paint. End-of-paint snapshot captures
            //    both leaves' rects into bounds_prev; dirty bits clear.
            runtime.layout(VIEWPORT);
            paint_once(&mut runtime);

            let mut kids: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut kids);
            assert_eq!(kids.len(), 2, "root has 2 children");
            let removable_id = kids[0];
            let stable_id = kids[1];

            // The vacated rect (removed leaf's last-painted geometry) — the
            // 80×80 the erasure must cover on frame 2 and must NOT re-cover
            // on frame 3.
            let vacated_rect = runtime
                .bounds_for_test_support()
                .get(removable_id)
                .expect("removable leaf has frame-1 bounds");
            assert!(
                (vacated_rect.size.width - 80.0).abs() < 0.5,
                "setup: removable leaf must be 80 wide in frame 1; got {vacated_rect:?}"
            );

            // ── Remove the leaf + drain. Its bounds_prev entry survives one
            //    frame (the survival precondition).
            runtime.remove_widget(removable_id);
            runtime.drain_drop_queue_for_test_support();
            assert!(
                runtime.arena().get(removable_id).is_none(),
                "post-drain: removable leaf must be gone from the arena"
            );

            // ── Frame 2: layout, then paint. The TOP-of-paint
            //    `compute_damage_set` sees the surviving bounds_prev entry +
            //    absent-from-live → contributes → erasure FIRES. We assert
            //    the frame-2 damage rect covers the vacated 80×80.
            runtime.layout(VIEWPORT);

            // Pre-frame-2 survival precondition: the removed id is STILL in
            // bounds_prev (it has not been pruned yet — that happens at
            // frame-2 end-of-paint).
            assert!(
                runtime
                    .bounds_prev_for_test_support(removable_id)
                    .is_some_and(|r| (r.size.width - 80.0).abs() < 0.5),
                "frame-2 precondition: bounds_prev[removable] must STILL hold the 80×80 rect \
                 before frame-2 paint (survives one frame)."
            );

            let trace2 = TestSubscriber::install();
            paint_once(&mut runtime);
            let records2 = trace2.subscriber().records();
            drop(trace2);

            let (f2_w, f2_h) = damage_rect_wh(&records2).expect(
                "frame 2 (the post-removal frame) MUST emit a paint::damage_rect so the removed \
                 widget's vacated pixels are erased",
            );
            assert!(
                f2_w >= vacated_rect.size.width as f64 - 0.5
                    && f2_h >= vacated_rect.size.height as f64 - 0.5,
                "frame-2 erasure: the post-removal frame's damage rect ({f2_w}×{f2_h}) MUST \
                 cover the vacated 80×80 rect ({vacated_rect:?}). The stable sibling is only \
                 60px, so an 80px extent is only possible via the removed leaf's bounds_prev \
                 contribution.",
            );

            // ── Post-frame-2 PRUNE (assertion (a)): frame-2 end-of-paint
            //    `snapshot_bounds_prev` cleared + repopulated bounds_prev
            //    from the LIVE id set only, so the removed id is GONE.
            assert!(
                runtime.bounds_prev_for_test_support(removable_id).is_none(),
                "(a) PRUNE: after frame-2 paint, bounds_prev[removable] MUST be None — \
                 `snapshot_bounds_prev` (runtime.rs:2383-2403) clears + repopulates from the \
                 live arena, dropping the removed id. A mutant that fails to prune (re-erase \
                 forever) leaves this Some(80×80)."
            );
            // The bounds_prev map now holds EXACTLY the live ids with bounds
            // (root + stable). Compute that live-with-bounds count directly
            // and compare against `bounds_prev_len_for_test_support` — this
            // pins that the removed id was dropped AND nothing else leaked.
            // (`bounds_prev_len_for_test_support` had ZERO call sites before
            // this test; this is the council-flagged gap.)
            let live_with_bounds = {
                let bounds = runtime.bounds_for_test_support();
                let mut n = 0usize;
                if bounds.get(root_id).is_some() {
                    n += 1;
                }
                if bounds.get(stable_id).is_some() {
                    n += 1;
                }
                n
            };
            assert_eq!(
                runtime.bounds_prev_len_for_test_support(),
                live_with_bounds,
                "(a) LEN: after frame-2 paint, bounds_prev must hold ONLY the {live_with_bounds} \
                 surviving live widgets (root + stable) — the removed id was dropped, leaving \
                 no stale entry. Got bounds_prev_len = {}. A non-pruning mutant would carry the \
                 removed id and report {} (one extra).",
                runtime.bounds_prev_len_for_test_support(),
                live_with_bounds + 1,
            );

            // ── Frame 3: layout + paint with a FRESH subscriber so we read
            //    ONLY frame-3 events. The removed id is no longer in
            //    bounds_prev, and no widget is paint_dirty, so
            //    `compute_damage_set` must NOT re-contribute the vacated rect.
            runtime.layout(VIEWPORT);
            let trace3 = TestSubscriber::install();
            paint_once(&mut runtime);
            let records3 = trace3.subscriber().records();
            drop(trace3);

            // (b) Frame 3 either fires NO paint::damage_rect (empty damage →
            //     bounding_rect None → no event) OR fires one that does NOT
            //     cover the vacated 80×80. Either way the removed widget is
            //     NOT re-contributed.
            match damage_rect_wh(&records3) {
                None => {
                    // No damage event at all — nothing dirty, nothing
                    // removed-surviving. This is the clean "fires once" path.
                }
                Some((f3_w, f3_h)) => {
                    assert!(
                        f3_w < vacated_rect.size.width as f64 - 0.5
                            || f3_h < vacated_rect.size.height as f64 - 0.5,
                        "(b) NO RE-ERASE: frame 3's damage rect ({f3_w}×{f3_h}) MUST NOT cover \
                         the vacated 80×80 rect ({vacated_rect:?}). The removed widget already \
                         had its single erasure on frame 2 and was pruned from bounds_prev; a \
                         frame-3 rect covering the vacated region means `snapshot_bounds_prev` \
                         failed to prune and the erasure is firing perpetually."
                    );
                }
            }
        });
    });
}

// ══════════════════════════════════════════════════════════════════════
// Branch 2 — Percent / mixed-dimension ancestor stop-condition.
//
// `ancestor_intrinsic_dep_check` (`runtime.rs`): an ancestor STOPS the
// `layout_dirty` cascade iff BOTH width AND height are `Dimension::Px`
// (fully fixed). Any other shape — `Percent`, or mixed `Auto`+`Px` — is
// intrinsic-dependent, so the cascade CONTINUES through it. The existing
// proptest pins all-Auto (continue) and both-Px (stop); these two cases
// pin the Percent and mixed-dimension corners.
// ══════════════════════════════════════════════════════════════════════

/// **Case A — Percent ancestor CONTINUES the cascade.**
///
/// Root[Auto] > MidPercent[Percent(50%),Percent(50%)] > Inner[Auto] >
/// Leaf(reads signal). Writing the Leaf marks Leaf + Inner + MidPercent +
/// Root: a Percent ancestor depends on its parent's resolved dimension
/// (transitively on content), so it is intrinsic-dependent and does NOT
/// stop the walk. Contrast the both-Px case (which DOES stop).
#[test]
fn damage_bounds_prev_removed_and_propagation_percent_ancestor_continues_cascade() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let side_signal = Signal::new(40.0_f32);
            let mut runtime = fresh_runtime(3);

            let leaf = ResizingLeaf {
                side: side_signal.clone(),
            };
            let inner = StyledContainer::new().child(leaf);
            let mid_percent = StyledContainer::new()
                .with_layout(
                    LayoutStyle::default()
                        .with_width(Dimension::Percent(0.5))
                        .with_height(Dimension::Percent(0.5)),
                )
                .child(inner);
            let root = StyledContainer::new().child(mid_percent);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            warmup(&mut runtime);

            let (mid_id, inner_id, leaf_id) = resolve_chain(&runtime, root_id);

            side_signal.set(200.0);
            let _ = runtime.flush_signals();

            assert!(
                dirty(&runtime, leaf_id).layout_dirty(),
                "caseA: leaf.layout_dirty == true (it owns the LayoutAffecting edge)"
            );
            assert!(
                dirty(&runtime, inner_id).layout_dirty(),
                "caseA: inner.layout_dirty == true (Auto ancestor, walk continues)"
            );
            assert!(
                dirty(&runtime, mid_id).layout_dirty(),
                "caseA: mid_percent.layout_dirty == true — a Percent ancestor is \
                 intrinsic-dependent (its size resolves against its parent / transitively \
                 content), so the cascade MUST continue through it. \
                 (`ancestor_intrinsic_dep_check` stops ONLY for both-Px ancestors.)"
            );
            assert!(
                dirty(&runtime, root_id).layout_dirty(),
                "caseA: root.layout_dirty == true (Auto root reached because the Percent \
                 ancestor did not stop the walk)"
            );
        });
    });
}

/// **Case B — mixed `Auto`+`Px` ancestor CONTINUES the cascade.**
///
/// Root[Auto] > MidMixed[Px(100),Auto] > Inner[Auto] > Leaf(reads signal).
/// MidMixed has a FIXED width but an AUTO height — it is NOT fully fixed,
/// so its intrinsic (height) size still depends on the leaf. The cascade
/// MUST continue: MidMixed AND Root both get `layout_dirty`. This is the
/// mutation-resistant edge of "BOTH dimensions must be Px to stop" — a
/// mutant that stopped on EITHER dimension being Px would wrongly clear
/// Root here.
#[test]
fn damage_bounds_prev_removed_and_propagation_mixed_auto_px_ancestor_continues_cascade() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let side_signal = Signal::new(40.0_f32);
            let mut runtime = fresh_runtime(4);

            let leaf = ResizingLeaf {
                side: side_signal.clone(),
            };
            let inner = StyledContainer::new().child(leaf);
            let mid_mixed = StyledContainer::new()
                .with_layout(
                    LayoutStyle::default()
                        .with_width(Dimension::Px(100.0))
                        .with_height(Dimension::Auto),
                )
                .child(inner);
            let root = StyledContainer::new().child(mid_mixed);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            warmup(&mut runtime);

            let (mid_id, inner_id, leaf_id) = resolve_chain(&runtime, root_id);

            side_signal.set(200.0);
            let _ = runtime.flush_signals();

            assert!(
                dirty(&runtime, leaf_id).layout_dirty(),
                "caseB: leaf.layout_dirty == true"
            );
            assert!(
                dirty(&runtime, inner_id).layout_dirty(),
                "caseB: inner.layout_dirty == true (Auto, walk continues)"
            );
            assert!(
                dirty(&runtime, mid_id).layout_dirty(),
                "caseB: mid_mixed.layout_dirty == true — a mixed Auto+Px ancestor is NOT fully \
                 fixed (its Auto height still depends on the child), so the cascade continues. \
                 A mutant that stopped on EITHER dimension being Px would wrongly leave this \
                 false."
            );
            assert!(
                dirty(&runtime, root_id).layout_dirty(),
                "caseB MUTATION-RESISTANCE: root.layout_dirty == true. If \
                 `ancestor_intrinsic_dep_check` stopped on EITHER width OR height being Px \
                 (instead of requiring BOTH), the mixed Auto+Px ancestor would wrongly stop \
                 the cascade and Root would read false."
            );
        });
    });
}

/// **Case C — both-Px CONTROL (the documented STOP).**
///
/// Co-located so the Percent / mixed CONTINUE cases above are read against
/// their counterpart STOP case using the SAME harness: Root[Auto] >
/// MidFixed[Px,Px] > Inner[Auto] > Leaf. The cascade STOPS at MidFixed;
/// Root stays clean. This is the discriminator that proves cases A and B
/// are not trivially passing because "everything cascades to root."
#[test]
fn damage_bounds_prev_removed_and_propagation_both_px_ancestor_stops_cascade_control() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let side_signal = Signal::new(40.0_f32);
            let mut runtime = fresh_runtime(5);

            let leaf = ResizingLeaf {
                side: side_signal.clone(),
            };
            let inner = StyledContainer::new().child(leaf);
            let mid_fixed = StyledContainer::new()
                .with_layout(
                    LayoutStyle::default()
                        .with_width(Dimension::Px(120.0))
                        .with_height(Dimension::Px(80.0)),
                )
                .child(inner);
            let root = StyledContainer::new().child(mid_fixed);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            warmup(&mut runtime);

            let (mid_id, inner_id, leaf_id) = resolve_chain(&runtime, root_id);

            side_signal.set(200.0);
            let _ = runtime.flush_signals();

            assert!(
                dirty(&runtime, leaf_id).layout_dirty(),
                "caseC: leaf.layout_dirty == true"
            );
            assert!(
                dirty(&runtime, inner_id).layout_dirty(),
                "caseC: inner.layout_dirty == true (Auto below the fixed ancestor)"
            );
            assert!(
                !dirty(&runtime, mid_id).layout_dirty(),
                "caseC: mid_fixed.layout_dirty == false (both-Px ancestor stops the cascade — \
                 not marked)"
            );
            assert!(
                !dirty(&runtime, root_id).layout_dirty(),
                "caseC CONTROL: root.layout_dirty == false (the both-Px ancestor halted the \
                 walk). This is the STOP counterpart that proves cases A/B's CONTINUE results \
                 are real, not 'everything reaches root anyway.'"
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════
// Branch 3 — `AccessibilityOnly` FieldTag end-to-end propagation.
//
// An accessibility-only enqueue (the producer the `mark_dirty(a11y)` /
// signal-write path feeds) flips the per-widget `accessibility_dirty` bit
// through the FULL frame-loop drain entry — `flush_signals`, the method the
// production frame calls — and does NOT spill into `layout_dirty` /
// `paint_dirty`. This exercises the `FieldTag::AccessibilityOnly` arm in
// `apply_pending_signal_dirty` (`runtime.rs:2204`) reached via
// `flush_signals → drain_pending_signal_dirty → apply_pending_signal_dirty`
// — distinct from the bare `DirtyBits::mark_accessibility` unit test and
// distinct from the existing `drain_pending_signal_dirty`-only seam.
// ══════════════════════════════════════════════════════════════════════
#[test]
fn damage_bounds_prev_removed_and_propagation_accessibility_only_flips_a11y_via_flush_signals() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = fresh_runtime(6);

            let target = QuietLeaf;
            let sibling = QuietLeaf;
            let root = StyledContainer::new()
                .with_layout(fixed_px_root())
                .child(target)
                .child(sibling);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // Warm up: layout + paint registers + clears all dirty bits.
            warmup(&mut runtime);

            let mut kids: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut kids);
            assert_eq!(kids.len(), 2, "root has 2 children");
            let target_id = kids[0];
            let sibling_id = kids[1];

            // Baseline: post-warmup the target's bits are CLEAN — proves the
            // assertion below observes the flush's effect, not a stale
            // insert-time bit.
            let base = dirty(&runtime, target_id);
            assert!(
                !base.layout_dirty() && !base.paint_dirty() && !base.accessibility_dirty(),
                "[baseline] post-warmup the target's three bits must all be false (got \
                 layout={} paint={} a11y={}); otherwise the test cannot attribute the flip to \
                 the AccessibilityOnly drain.",
                base.layout_dirty(),
                base.paint_dirty(),
                base.accessibility_dirty(),
            );

            // ── Producer: enqueue an AccessibilityOnly entry for the target.
            //    This is the SAME queue the signal-write / `mark_dirty(a11y)`
            //    path feeds (`enqueue_pending_widget_dirty`,
            //    `signals/runtime.rs:558`).
            SignalRuntime::enqueue_pending_widget_dirty(target_id, FieldTag::AccessibilityOnly);

            // ── Drive the FULL frame-loop drain entry the production frame
            //    uses: `flush_signals` → `drain_pending_signal_dirty` →
            //    `apply_pending_signal_dirty` (the AccessibilityOnly arm).
            let _ = runtime.flush_signals();

            let bits = dirty(&runtime, target_id);

            // #1 — accessibility_dirty MUST be true: the AccessibilityOnly
            //      arm's spec-mandated effect (the §12.6 publish-walk gate).
            assert!(
                bits.accessibility_dirty(),
                "[#1] Branch-3 (runtime.rs:2204 AccessibilityOnly arm): an AccessibilityOnly \
                 enqueue driven through `flush_signals` MUST flip the target's per-widget \
                 `accessibility_dirty` bit (`mark_accessibility`). This is the FULL \
                 queue→flush→arena pipeline, not the bare `DirtyBits::mark_accessibility` \
                 primitive."
            );

            // #2 — layout_dirty MUST stay false (three bits independent).
            assert!(
                !bits.layout_dirty(),
                "[#2] AccessibilityOnly MUST NOT flip layout_dirty (ARCH §12.3 — the three \
                 dirty bits are independent). A band-aid that over-routed a11y as \
                 LayoutAffecting is caught here."
            );

            // #3 — paint_dirty MUST stay false (three bits independent).
            assert!(
                !bits.paint_dirty(),
                "[#3] AccessibilityOnly MUST NOT flip paint_dirty (the a11y bit is independent \
                 of paint). A band-aid that routed a11y as PaintOnly is caught here."
            );

            // #4 — the un-marked sibling's accessibility_dirty MUST stay
            //      false. Catches a global 'mark everything a11y-dirty'
            //      over-fix that would green #1 without per-widget routing.
            let sib = dirty(&runtime, sibling_id);
            assert!(
                !sib.accessibility_dirty(),
                "[#4] an un-marked sibling MUST NOT have accessibility_dirty flipped — the \
                 AccessibilityOnly arm routes the enqueued id only, not a global flip."
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════
// Shared helpers for the Branch-2 / Branch-3 cases.
// ══════════════════════════════════════════════════════════════════════

/// Drive one layout + paint cycle to register edges + clear dirty bits.
fn warmup(runtime: &mut Runtime) {
    runtime.layout(VIEWPORT);
    paint_once(runtime);
}

/// Snapshot the live `DirtyBits` for `id` (panics if absent — the chain
/// resolution already proved the id is live).
fn dirty(runtime: &Runtime, id: WidgetId) -> openapp_widget::DirtyBits {
    runtime
        .arena()
        .dirty_bits_for(id)
        .unwrap_or_else(|| panic!("widget {id:?} must have a DirtyBits sidecar entry"))
}

/// Resolve the (mid, inner, leaf) ids of a Root > Mid > Inner > Leaf chain.
fn resolve_chain(runtime: &Runtime, root_id: WidgetId) -> (WidgetId, WidgetId, WidgetId) {
    let mut buf: Vec<WidgetId> = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut buf);
    let mid_id = buf[0];
    buf.clear();
    runtime.arena().get(mid_id).unwrap().children(&mut buf);
    let inner_id = buf[0];
    buf.clear();
    runtime.arena().get(inner_id).unwrap().children(&mut buf);
    let leaf_id = buf[0];
    (mid_id, inner_id, leaf_id)
}
