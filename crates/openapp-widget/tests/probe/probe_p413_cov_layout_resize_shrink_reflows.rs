//! [P4.13 cov] C61 cache-correctness — **window resize SHRINK reflows
//! the tree to the SMALLER viewport.**
//!
//! # Why this probe exists (the uncovered cache-key edge)
//!
//! `seam_resize_reflows_layout.rs` (sibling file) pins the C61
//! constraints-in-cache-key fix in the GROW direction only: both of its
//! fns drive viewport A=400x300 → B=1200x900 (B strictly LARGER). The
//! SHRINK direction (A large → B small) is the opposite cache-key edge
//! and had no coverage.
//!
//! The defect class: `Runtime::layout` rebuilds `tight(viewport)` every
//! frame, so the new size reaches the root. But the C61 layout cache key
//! in `layout_subtree` (`runtime.rs` ~6874) originally omitted the
//! incoming `constraints` — on a resize-only frame (no signal write)
//! every widget reads `layout_dirty == false` + `prev_rect.is_some()` →
//! universal cache HIT → the runtime returns the prior frame's
//! `rect.size` and skips `widget.layout()`, freezing the tree at the old
//! size. A SHRINK is the more pernicious half: a frozen-large tree
//! overflows the smaller window (content spills past the viewport),
//! whereas a frozen-small tree on grow merely under-fills. The fixed key
//! must MISS on a shrink just as on a grow.
//!
//! # What this asserts (the real shrink-reflow witness)
//!
//! Drive `Runtime::layout` at a LARGE viewport A=1200x900, settle with a
//! paint (dirty bits clear → next frame is genuinely cache-eligible),
//! then `Runtime::layout` at a SMALLER viewport B=400x300 **with NO
//! signal write and no manual dirtying**, and assert the root widget's
//! bounds AND a fill child's bounds SHRANK to ~B (strictly smaller than
//! A, ~= B on both axes).
//!
//! Band-aid-immune discriminators:
//! - Setup asserts root+child filled the LARGE A first (so "already
//!   small" can't pass vacuously).
//! - Post-resize asserts `< A` (strictly shrank) AND `~= B` (landed on
//!   the new size, not some intermediate). A frozen-cache bug leaves the
//!   bounds at A, failing both the `< A` and `~= B` clauses.
//!
//! Widget shape mirrors the sibling seam (FillRoot holding one FillLeaf,
//! both `c.constrain(c.max)`), the CORE-confirmed reflow shape.
//!
//! Expected: GREEN — regression pin for the C61 fix in the SHRINK
//! direction.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena, WidgetId,
};

// The signal runtime is thread-affine (ARCH §4.3): pinned to the first
// thread that touches it, panics on cross-thread access. `cargo test`
// runs fns on a parallel worker pool, so every signal-touching body must
// funnel onto ONE shared worker thread. Mirrors the sibling seam's
// `on_main` harness.

use openapp_test_worker::on_main;

/// A leaf that FILLS its incoming constraints (like the DevTools flame
/// pane, `flame_graph.rs:436-440`). Its stored bounds witness whether
/// the layout body ran with the new constraints.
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

/// A root container that FILLS the window and places its one child at the
/// full content area. Drains its inline child into `child_ids` at arena
/// registration (canonical `Column` migration shape).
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

/// Approximate-equality for logical-pixel sizes (sub-pixel rounding).
fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

#[test]
fn window_resize_shrink_reflows_root_and_fill_child_to_smaller_viewport() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (root_id, _h) = runtime
                .arena_mut()
                .insert_dyn(Box::new(FillRoot::new(FillLeaf)));
            runtime.set_root(root_id);

            // Resolve the single fill child id from the root's registered
            // children (read via `Widget::children`, not the
            // `widget_to_node` sidecar which only the flex/grid builders
            // populate — our custom `structural_placement` places the child
            // directly).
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

            // A is LARGE, B is SMALL — the SHRINK direction (opposite of
            // the sibling seam's grow A→B).
            let viewport_a = Size {
                width: 1200.0,
                height: 900.0,
            };
            let viewport_b = Size {
                width: 400.0,
                height: 300.0,
            };

            // ── Frame at the LARGE viewport A — layout then paint so the
            //    end-of-frame clear settles the dirty bits. After this
            //    the tree is CLEAN: the next layout is a genuine
            //    cache-eligible frame (no signal write between).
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
                "setup: root must fill the LARGE viewport A {viewport_a:?}, got {:?}",
                root_a.size
            );

            let child_a = runtime
                .bounds_for_test_support()
                .get(child_id)
                .expect("fill child has bounds after layout at A");
            assert!(
                approx(child_a.size.width, viewport_a.width)
                    && approx(child_a.size.height, viewport_a.height),
                "setup: fill child must fill the LARGE viewport A {viewport_a:?}, got {:?}",
                child_a.size
            );

            // ── RESIZE-ONLY frame at the SMALLER viewport B — NO signal
            //    write, NO manual dirtying. The shrunk size reaches the
            //    root via `Runtime::layout`'s tight(viewport) rebuild.
            //    The C61 cache must MISS on a shrink (constraints
            //    changed): the root + child must reflow DOWN to B.
            runtime.layout(viewport_b);

            let root_b = runtime
                .bounds_for_test_support()
                .get(root_id)
                .expect("root has bounds after layout at B");
            assert!(
                root_b.size.width < viewport_a.width && root_b.size.height < viewport_a.height,
                "SHRINK REFLOW FAILED (the bug): on a resize-only frame the root must \
                 reflow DOWN, strictly smaller than the LARGE viewport A {viewport_a:?}, \
                 but its bounds are {:?}. If this still equals A, the C61 layout cache \
                 wrongly HIT on the shrink (key omits constraints) and the tree froze \
                 large — content would overflow the smaller window.",
                root_b.size,
            );
            assert!(
                approx(root_b.size.width, viewport_b.width)
                    && approx(root_b.size.height, viewport_b.height),
                "SHRINK REFLOW FAILED: the root must land on the SMALLER viewport B \
                 {viewport_b:?}, but its bounds are {:?}.",
                root_b.size,
            );

            let child_b = runtime
                .bounds_for_test_support()
                .get(child_id)
                .expect("fill child has bounds after layout at B");
            assert!(
                child_b.size.width < viewport_a.width && child_b.size.height < viewport_a.height,
                "SHRINK REFLOW FAILED (the bug): the fill child must reflow DOWN, strictly \
                 smaller than A {viewport_a:?}, but its bounds are {:?}. Stuck at A means \
                 the shrink cascade did not reach the child.",
                child_b.size,
            );
            assert!(
                approx(child_b.size.width, viewport_b.width)
                    && approx(child_b.size.height, viewport_b.height),
                "SHRINK REFLOW FAILED: the fill child must land on the SMALLER viewport B \
                 {viewport_b:?}, but its bounds are {:?}.",
                child_b.size,
            );
        });
    });
}
