//! C61 cache-correctness witness — **window resize must reflow layout.**
//!
//! # The defect this pins
//!
//! `Runtime::layout` rebuilds `BoxConstraints { min: viewport, max:
//! viewport }` from the fresh window size every frame
//! (`runtime.rs` ~5037-5060), so a grown window size DOES reach the
//! root. But the C61 widget-tree layout cache key in `layout_subtree`
//! (`runtime.rs` ~6874-6879) was
//!
//! ```ignore
//! let cache_hit = !layout_dirty && prev_rect.is_some();
//! ```
//!
//! — it OMITTED the incoming `constraints`. On a resize-only frame no
//! signal is written, so every widget reads `layout_dirty == false`,
//! `prev_rect.is_some()` is true → universal cache hit → the runtime
//! returns the prior frame's `rect.size` and SKIPS
//! `widget.layout(&mut ctx, constraints)`, discarding the grown
//! constraints. The whole tree freezes at the old size — maximizing a
//! window does not reflow content.
//!
//! # What this test asserts (the real reflow witness)
//!
//! Drive `Runtime::layout` at viewport A (400x300), settle with a
//! paint (so the dirty bits clear → the next frame is a genuine
//! cache-eligible frame), then `Runtime::layout` at a LARGER viewport
//! B (1200x900) **with NO signal write and no manual dirtying**, and
//! assert the root widget's bounds AND a fill child's bounds GREW to
//! B (not stuck at A).
//!
//! The widget tree mirrors the CORE-confirmed reflow shape: a root
//! container that fills (`c.constrain(c.max)`, like the DevTools root
//! at `window_widget.rs:452-456`) holding a single fill child (like
//! the flame pane at `flame_graph.rs:436-440`). Both reflow IFF the
//! layout body actually runs — so if the cache wrongly skips, the
//! bounds stay at A and this test is RED.
//!
//! Distinct from `openapp-platform/tests/
//! seam_lifecycle_window_resize_invalidates_layout.rs`, which asserts
//! only no-panic + old-size — that test canNOT witness reflow. This
//! one is the regression pin for the fix.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena, WidgetId,
};

// The signal runtime is thread-affine (ARCH §4.3): it is pinned to the
// first thread that touches it and panics on cross-thread access.
// `cargo test` runs test fns on a pool of worker threads in parallel,
// so every signal-touching test in this file must funnel its body onto
// ONE shared worker thread. Mirrors the `on_main` harness in
// `taffy_node_cache_hit_on_unchanged_subtree.rs`.

use openapp_test_worker::on_main;

/// A leaf widget that FILLS its incoming constraints — exactly the
/// shape of the DevTools flame pane (`flame_graph.rs:436-440`, returns
/// `constraints.max`). It reflows to whatever size it is asked to lay
/// out at, so its stored bounds witness whether the layout body ran
/// with the grown constraints.
struct FillLeaf;
impl Renderable for FillLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FillLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FillLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

/// A root container that FILLS the window (`c.constrain(c.max)`, like
/// the DevTools root at `window_widget.rs:452-456`) and places its one
/// child at the full content area. Holds the child inline until arena
/// registration, then drains it into `child_ids` — mirroring the
/// canonical `Column` migration shape (`column.rs:402-419`).
struct FillRoot {
    inline_child: Option<Box<dyn Widget>>,
    child_ids: Vec<WidgetId>,
}
impl FillRoot {
    fn new(child: impl Widget + 'static) -> Self {
        Self {
            inline_child: Some(Box::new(child)),
            child_ids: Vec::new(),
        }
    }
}
impl Renderable for FillRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FillRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FillRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.inline_child.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.child_ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // P4.15.14-a2 — enroll in the post-solve structural-placement pass
        // (ADR §(e)/ruling #8: the driver-independent successor to the
        // retired `__lay_out_children` placement Vec). Children EMPTY —
        // the placement is supplied post-solve by `structural_placement`.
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
        // Place the single child at the FULL solved container box — the
        // same full-content-area rect the retired `__lay_out_children`
        // override returned from its tight `parent_size` pre-measure, now
        // computed from the box the connected solve assigned this root.
        Some(StructuralPlacement::new(
            self.child_ids
                .iter()
                .map(|&id| {
                    StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                            0.0,
                            0.0,
                            own_solved_size.width,
                            own_solved_size.height,
                        ),
                    )
                })
                .collect(),
        ))
    }
}

/// Approximate-equality for logical-pixel sizes (layout/flex math can
/// introduce sub-pixel rounding; the reflow claim is "grew to ~B").
fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

#[test]
fn window_resize_reflows_root_and_fill_child_to_new_viewport() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (root_id, _h) = runtime
                .arena_mut()
                .insert_dyn(Box::new(FillRoot::new(FillLeaf)));
            runtime.set_root(root_id);

            // Resolve the single fill child id from the root widget's
            // registered children (the FillRoot drained its inline child
            // into `child_ids` during arena registration). We read it via
            // `Widget::children` rather than the `widget_to_node` sidecar
            // because that sidecar is only populated by the flex/grid
            // builders — our custom `structural_placement` places the child
            // directly, so the child has a `bounds` entry but no Taffy
            // NodeId entry.
            let child_id = {
                let mut ids = Vec::new();
                runtime
                    .arena()
                    .get(root_id)
                    .expect("root in arena")
                    .children(&mut ids);
                assert_eq!(ids.len(), 1, "FillRoot must have exactly one child");
                ids[0]
            };

            let viewport_a = Size {
                width: 400.0,
                height: 300.0,
            };
            let viewport_b = Size {
                width: 1200.0,
                height: 900.0,
            };

            // ── Frame at viewport A — first layout, then paint so the
            //    end-of-frame clear settles the dirty bits. After this the
            //    tree is CLEAN: the next layout is a genuine cache-eligible
            //    frame (no signal write between).
            runtime.layout(viewport_a);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            let root_a = runtime
                .bounds_for_test_support()
                .get(root_id)
                .expect("root has bounds after layout at A");
            assert!(
                approx(root_a.size.width, viewport_a.width)
                    && approx(root_a.size.height, viewport_a.height),
                "setup: root must fill viewport A {viewport_a:?}, got {:?}",
                root_a.size
            );

            let child_a = runtime
                .bounds_for_test_support()
                .get(child_id)
                .expect("fill child has bounds after layout at A");
            assert!(
                approx(child_a.size.width, viewport_a.width)
                    && approx(child_a.size.height, viewport_a.height),
                "setup: fill child must fill viewport A {viewport_a:?}, got {:?}",
                child_a.size
            );

            // ── RESIZE-ONLY frame at viewport B — NO signal write, NO
            //    manual dirtying. The grown size reaches the root via
            //    `Runtime::layout`'s tight(viewport) rebuild. The C61 cache
            //    must NOT freeze the tree: the root + child must reflow to
            //    the larger viewport B.
            runtime.layout(viewport_b);

            let root_b = runtime
                .bounds_for_test_support()
                .get(root_id)
                .expect("root has bounds after layout at B");
            assert!(
                approx(root_b.size.width, viewport_b.width)
                    && approx(root_b.size.height, viewport_b.height),
                "REFLOW FAILED (the bug): on a resize-only frame the root \
             must reflow to the GROWN viewport B {viewport_b:?}, but its \
             bounds are {:?}. If this equals viewport A {viewport_a:?}, \
             the C61 layout cache wrongly hit (key omits constraints) \
             and the tree froze at the old size.",
                root_b.size,
            );

            let child_b = runtime
                .bounds_for_test_support()
                .get(child_id)
                .expect("fill child has bounds after layout at B");
            assert!(
                approx(child_b.size.width, viewport_b.width)
                    && approx(child_b.size.height, viewport_b.height),
                "REFLOW FAILED (the bug): the fill child must reflow to the \
             GROWN viewport B {viewport_b:?}, but its bounds are {:?}. \
             Stuck at A {viewport_a:?} means the cascade did not reach \
             the child.",
                child_b.size,
            );
        });
    });
}

/// A fill-root with the same registration / fill / placement shape as
/// [`FillRoot`]. (Heat 3 / U5-1 c: its `layout()` invocation counter is
/// retired with `Renderable::layout`; the cache SKIP / MISS reads the
/// `layout::solve` span's `solve_skipped` below.)
struct CountingFillRoot {
    inline_child: Option<Box<dyn Widget>>,
    child_ids: Vec<WidgetId>,
}
impl CountingFillRoot {
    fn new(child: impl Widget + 'static) -> Self {
        Self {
            inline_child: Some(Box::new(child)),
            child_ids: Vec::new(),
        }
    }
}
impl Renderable for CountingFillRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CountingFillRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CountingFillRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.inline_child.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.child_ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // P4.15.14-a2 — enroll in the post-solve structural-placement pass
        // (ADR §(e)/ruling #8: the driver-independent successor to the
        // retired `__lay_out_children` placement Vec). Children EMPTY —
        // the placement is supplied post-solve by `structural_placement`.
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
        // Place the single child at the FULL solved container box — the
        // same full-content-area rect the retired `__lay_out_children`
        // override returned from its tight `parent_size` pre-measure, now
        // computed from the box the connected solve assigned this root.
        Some(StructuralPlacement::new(
            self.child_ids
                .iter()
                .map(|&id| {
                    StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                            0.0,
                            0.0,
                            own_solved_size.width,
                            own_solved_size.height,
                        ),
                    )
                })
                .collect(),
        ))
    }
}

/// **C61 perf-preservation witness — the fix did NOT disable the
/// cache.** Proves both halves of the corrected key, re-anchored at
/// **P4.15.14-b** to the ADR §(g) successor observable:
///
///   1. **same constraints + clean → HIT.** A repeated SAME-size
///      `Runtime::layout` (no signal write) emits a `layout::solve` span
///      with `solve_skipped == true` (the P4.15.15 nothing-dirty skip
///      gate — the solve-level successor to the retired per-widget
///      `cache_hit == true` skip) AND the root's committed bounds are
///      unchanged.
///   2. **changed constraints → MISS.** A resize (`Runtime::layout`
///      at a different viewport) emits `layout::solve` with
///      `solve_skipped == false` (a real solve ran) AND the root's
///      committed bounds GROW to the new viewport.
///
/// **Why the re-anchor.** Pre-`-a` this pinned the per-widget
/// `widget::layout` span's `cache_hit` attribute + a per-widget
/// `layout()` call counter. P4.15.14-a retired the old per-container
/// driver; the connected solve measures via `measure_context` /
/// places via `structural_placement`, so the custom root's per-widget
/// `layout()` body is no longer the skip unit and the `widget::layout`
/// span is retired (ADR §(g)). The behavioral intent — "same-size frame
/// is cheap, resize reflows" — is preserved on the SUCCESSOR span
/// (`layout::solve{solve_skipped}`) emitted by P4.15.13 + the P4.15.15
/// skip gate, plus the genuine reflow observable (committed bounds).
///
/// Mutation-resistance:
/// - Drop the constraints term from the skip-gate key (`prev_layout_viewport
///   == Some(viewport)`) → the resize frame would WRONGLY skip
///   (`solve_skipped == true`) and the bounds would freeze at A → claim
///   #2's bounds-grow + `solve_skipped == false` both fail.
/// - Force the gate to never skip → the same-size clean frame would run a
///   real solve (`solve_skipped == false`) → claim #1 fails.
#[test]
fn same_size_frame_hits_cache_but_resize_misses() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut _trace = TestSubscriber::install();

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (root_id, _h) = runtime
                .arena_mut()
                .insert_dyn(Box::new(CountingFillRoot::new(FillLeaf)));
            runtime.set_root(root_id);

            let viewport_a = Size {
                width: 400.0,
                height: 300.0,
            };
            let viewport_b = Size {
                width: 1200.0,
                height: 900.0,
            };

            // The `solve_skipped` attribute of the most-recent `layout::solve`
            // span — the ADR §(g) solve-level successor to the retired
            // per-widget `cache_hit`.
            let last_solve_skipped =
                |trace: &openapp_trace::InstalledTestSubscriber| -> Option<bool> {
                    trace
                        .subscriber()
                        .records()
                        .iter()
                        .filter(|r| r.name == "layout::solve")
                        .filter_map(|r| {
                            r.fields.iter().find_map(|(k, v)| {
                                if k == "solve_skipped" {
                                    if let OwnedFieldValue::Bool(b) = v {
                                        Some(*b)
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                }
                            })
                        })
                        .next_back()
                };
            let root_size = |runtime: &Runtime| -> Size {
                runtime
                    .bounds_for_test_support()
                    .get(root_id)
                    .expect("root has bounds")
                    .size
            };

            // ── Frame 1 (DIRTY first frame) — layout + paint so the
            //    end-of-frame clear settles the dirty bits. A real solve
            //    runs (the tree was dirty at insert).
            runtime.layout(viewport_a);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
            assert!(
                approx(root_size(&runtime).width, viewport_a.width),
                "setup: the root must fill viewport A after the first frame"
            );

            // ── Claim #1 — SAME-size, CLEAN frame → solve SKIPPED (cache hit).
            let _ = _trace.subscriber_mut().drain();
            runtime.layout(viewport_a);
            assert_eq!(
                last_solve_skipped(&_trace),
                Some(true),
                "C61 perf #1 (HIT): a SAME-size clean frame MUST emit \
             layout::solve{{solve_skipped == true}} — the P4.15.15 nothing-dirty \
             skip gate (the solve-level successor to the retired per-widget \
             cache_hit). If false, the gate ran a real solve on a clean \
             same-size frame (cache disabled). Records: {:?}",
                _trace.subscriber().records()
            );
            // The committed bounds are unchanged across the skipped frame.
            assert!(
                approx(root_size(&runtime).width, viewport_a.width)
                    && approx(root_size(&runtime).height, viewport_a.height),
                "C61 perf #1 (HIT): the skipped same-size frame must re-publish \
             the prior bounds (root stays at viewport A {viewport_a:?}), got \
             {:?}",
                root_size(&runtime)
            );

            // ── Claim #2 — RESIZE (changed constraints) → solve RAN (cache miss).
            let _ = _trace.subscriber_mut().drain();
            runtime.layout(viewport_b);
            assert_eq!(
                last_solve_skipped(&_trace),
                Some(false),
                "C61 perf #2 (MISS): a RESIZE frame MUST emit \
             layout::solve{{solve_skipped == false}} — a real solve ran because \
             the viewport changed (the skip-gate constraints term). If true, \
             the gate wrongly skipped the resize and the tree froze at the old \
             size (the maximize-no-reflow bug). Records: {:?}",
                _trace.subscriber().records()
            );
            // The genuine reflow observable: the root grew to viewport B.
            assert!(
                approx(root_size(&runtime).width, viewport_b.width)
                    && approx(root_size(&runtime).height, viewport_b.height),
                "C61 perf #2 (MISS): the resize frame MUST reflow the root to \
             the GROWN viewport B {viewport_b:?}, got {:?}. Stuck at A means \
             the cache wrongly hit on the resize.",
                root_size(&runtime)
            );
        });
    });
}
