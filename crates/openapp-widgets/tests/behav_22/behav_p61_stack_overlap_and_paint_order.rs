//! BEHAVIORAL witness for phase6.1 p61-01 — `Stack` z-layered overlap.
//!
//! The band-aid-immune downstream observable for the `Stack` container's two
//! §16 contracts, read from REAL runtime state — NOT a return value, NOT source
//! text, NOT a trace proxy:
//!
//! 1. **Overlap (same content-box rect).** Two FIXED-size children laid out
//!    through the GENUINE production connected-solve + structural-placement +
//!    bounds-commit path (`Runtime::layout` → `ShadowTree::solve` →
//!    `Stack::structural_placement` → committed `WidgetBounds`) resolve to the
//!    SAME content-box origin (they OVERLAP), NOT to a flowed/stacked layout
//!    (where the second child would carry a y-offset = the first child's
//!    height). The observable is each child's COMMITTED `Rect`, read back from
//!    the runtime's `bounds_for_test_support()` sidecar — the very rects the
//!    runtime paints from.
//!
//! 2. **Paint order == declaration order (z-order: later child on top).** The
//!    REAL recorded paint-op stream (`MockPainter.calls`, read AFTER the
//!    production `Runtime::tick` paint walk through `paint_subtree`) places the
//!    LATER-declared child's body `fill_rect` AFTER the earlier-declared
//!    child's — so the last-declared child paints last → on top.
//!
//! # Why these are band-aid-immune (a real Cell/buffer/rect, not a proxy)
//!
//! - The overlap rects are the runtime's committed `WidgetBounds` — the same
//!   sidecar hit-test + paint read. A `Stack::structural_placement` that does
//!   NOT stamp every child at the same box (e.g. a flow/offset placement) gives
//!   the two children DISTINCT origins and re-REDs assertion #1.
//! - The paint order is the ACTUAL `fill_rect` call sequence in the recorded
//!   `MockPainter` op stream — a real ordered call-list, identified by each
//!   child's distinct solid fill color (geometry-independent). Reversing
//!   `Stack::children()` order (or breaking declaration-order registration in
//!   `register_children`) inverts the recorded sequence and re-REDs
//!   assertion #3.
//!
//! # AP#18 revert-replay (verified by the execution maker)
//!
//! - Revert the same-box stamp in `Stack::structural_placement` (give the
//!   second child a flowed/offset rect instead of the shared content-box rect)
//!   → the two children's origins NO LONGER share → assertion #1 (`overlap`)
//!   re-REDs.
//! - Reverse `Stack::children()` order (or break declaration-order
//!   registration) → the recorded `fill_rect` sequence inverts → assertion #3
//!   (`paint order == declaration order`) re-REDs.
//!
//! GREEN ⇔ both children share an origin AND paint in declaration order.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=$WORKTREE
//! cargo test -p openapp-widgets --test behav_p61_stack_overlap_and_paint_order
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Alignment, Size, WidgetId};
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{stack, Stack};

// ── `on_main` single-worker serializer (canonical crate template). The
//    `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
//    single-worker serializer runs every test body on ONE worker thread so the
//    thread-affinity flake (task_7cb0d392) cannot fire. ───────────────────────

use openapp_widgets_testkit::on_main;

// ── A FIXED-size colored leaf — one Stack child. Declares its intrinsic size
//    as a `TaffyStyleContribution::IntrinsicLeaf` (so the own-size-only
//    `Stack` lets it solve its intrinsic size IN-FLOW before the post-solve
//    structural-placement pass re-stamps it `Absolute`), and paints a single
//    `fill_rect` body in its marker color so the recorded paint stream carries
//    a distinguishable per-child "body" entry. ─────────────────────────────────

struct FixedLeaf {
    width: f32,
    height: f32,
    fill: u32,
}
impl FixedLeaf {
    fn new(width: f32, height: f32, fill: u32) -> Self {
        Self {
            width,
            height,
            fill,
        }
    }
}
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(self.fill)));
    }
}
impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.width,
            height: self.height,
        }))
    }
}

// ── Distinct marker fills (opaque) so each child's body draw is identifiable
//    in the recorded paint stream by its solid color, independent of geometry
//    or declaration order. ──────────────────────────────────────────────────
const FIRST_FILL: u32 = 0xFF_00_00_FF; // opaque red   — the FIRST-declared child
const SECOND_FILL: u32 = 0x00_FF_00_FF; // opaque green — the SECOND-declared child

// ── Fixed Stack box (the viewport the root `Stack` fills via the ADR §(a)
//    root → viewport size-unpin rule). ──────────────────────────────────────
const BOX: Size = Size {
    width: 80.0,
    height: 80.0,
};
// FIRST child: 40×40. SECOND child: 20×20 (distinguishable).
const FIRST: Size = Size {
    width: 40.0,
    height: 40.0,
};
const SECOND: Size = Size {
    width: 20.0,
    height: 20.0,
};

/// Drive `stack` (made the connected-tree ROOT) through the production
/// `Runtime::layout` path under `BOX`, and read back each child's COMMITTED
/// absolute rect from the runtime's `WidgetBounds` sidecar, in
/// `Stack::children(...)` declaration order.
fn production_child_rects(
    stack: impl FnOnce() -> Stack,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(61).unwrap()));
        let stack = runtime.scope_run(stack);
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(stack));
        runtime.set_root(root_id);
        runtime.layout(BOX);

        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("stack root present in arena")
            .children(&mut child_ids);

        let bounds = runtime.bounds_for_test_support();
        child_ids
            .iter()
            .map(|id| {
                bounds
                    .get(*id)
                    .expect("each stack child must have a committed bounds entry after layout")
            })
            .collect()
    })
}

/// Observable #1 — OVERLAP. Two fixed-size children under `align(TopLeft)`
/// resolve to the SAME content-box origin (both pinned to the box top-left),
/// NOT to a flowed/stacked layout. `TopLeft` makes the same-origin equality
/// crisp: both children's intrinsic-sized rect anchors at the box origin, so
/// their origins are IDENTICAL — the cleanest discriminator vs a flow container
/// (a `Column` would give the second child a y-offset = the first child's
/// height = 40).
#[test]
fn stack_two_children_overlap_at_same_origin() {
    let rects = on_main(|| {
        let s = move || {
            stack()
                .align(Alignment::TopLeft)
                .child(FixedLeaf::new(FIRST.width, FIRST.height, FIRST_FILL))
                .child(FixedLeaf::new(SECOND.width, SECOND.height, SECOND_FILL))
        };
        production_child_rects(s)
    });

    assert_eq!(
        rects.len(),
        2,
        "Stack must report 2 committed child rects through the production layout path, got {}",
        rects.len()
    );

    let first = rects[0];
    let second = rects[1];

    // The two children OVERLAP: same content-box origin (TopLeft → both at the
    // box origin (0, 0)).
    assert!(
        (first.origin.x - second.origin.x).abs() < 0.5
            && (first.origin.y - second.origin.y).abs() < 0.5,
        "p61-01: Stack's two children must OVERLAP at the SAME origin (z-layered \
         overlap, WIDGETS.md §16), got first={:?} second={:?}. Distinct origins mean \
         Stack::structural_placement is NOT stamping every child at the shared \
         content-box rect — it is flowing/offsetting them.",
        first.origin,
        second.origin
    );

    // Both anchor at the box top-left (0, 0) under TopLeft alignment.
    assert!(
        first.origin.x.abs() < 0.5 && first.origin.y.abs() < 0.5,
        "p61-01: under align(TopLeft) the first child must anchor at the box origin \
         (0, 0), got {:?}",
        first.origin
    );

    // BAND-AID-IMMUNE FLOW DISCRIMINATOR: a flow container (Column) would place
    // the second child at y = first child's height (40), NOT at y = 0. The
    // overlap contract is exactly the NEGATION of that.
    assert!(
        second.origin.y.abs() < 0.5,
        "p61-01: the second child must NOT be flowed below the first — its origin.y \
         is {}, but a flow layout would put it at y={} (the first child's height). \
         Stack must OVERLAP, not stack/flow.",
        second.origin.y,
        FIRST.height
    );

    // Each child keeps its OWN intrinsic size (overlap ≠ stretch).
    assert!(
        (first.size.width - FIRST.width).abs() < 0.5
            && (first.size.height - FIRST.height).abs() < 0.5,
        "p61-01: first child must keep its intrinsic 40×40 size, got {:?}",
        first.size
    );
    assert!(
        (second.size.width - SECOND.width).abs() < 0.5
            && (second.size.height - SECOND.height).abs() < 0.5,
        "p61-01: second child must keep its intrinsic 20×20 size, got {:?}",
        second.size
    );
}

/// Observable #1b — ALIGNMENT within the SHARED box. Under `align(Center)`,
/// each child's intrinsic-sized rect is CENTERED within the SAME content box:
/// the two children's geometric CENTERS coincide (and equal the box center),
/// proving they share one box and the `Alignment::resolve` centering math is
/// applied. (Their ORIGINS differ by the intrinsic-size-centering offset — the
/// 40×40 child centers at origin (20, 20), the 20×20 at (30, 30) — but both are
/// centered in the one 80×80 box.)
#[test]
fn stack_center_alignment_centers_each_child_in_the_shared_box() {
    let rects = on_main(|| {
        let s = move || {
            stack()
                .align(Alignment::Center)
                .child(FixedLeaf::new(FIRST.width, FIRST.height, FIRST_FILL))
                .child(FixedLeaf::new(SECOND.width, SECOND.height, SECOND_FILL))
        };
        production_child_rects(s)
    });
    assert_eq!(
        rects.len(),
        2,
        "expected 2 child rects, got {}",
        rects.len()
    );

    let box_center = openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
        BOX.width / 2.0,
        BOX.height / 2.0,
    );
    for (i, r) in rects.iter().enumerate() {
        let center = openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
            r.origin.x + r.size.width / 2.0,
            r.origin.y + r.size.height / 2.0,
        );
        assert!(
            (center.x - box_center.x).abs() < 0.5 && (center.y - box_center.y).abs() < 0.5,
            "p61-01: under align(Center) child #{i} must be CENTERED in the shared \
             80×80 box (center == box center {:?}), got rect {:?} (center {:?}). The \
             children must share the SAME box and be positioned by Alignment::resolve.",
            box_center,
            r,
            center
        );
    }
}

/// Observable #2 — PAINT ORDER == DECLARATION ORDER (z-order: later child on
/// top). Drive the production `Runtime::tick` paint walk into a recording
/// `MockPainter`; assert the LATER-declared (second, green) child's body
/// `fill_rect` lands AFTER the earlier-declared (first, red) child's in the
/// recorded op sequence. A real ordered call-list — identified by each child's
/// distinct solid fill color, independent of geometry.
#[test]
fn stack_paint_order_is_declaration_order_later_child_on_top() {
    let (first_idx, second_idx) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = move || {
                stack()
                    // TopLeft so both fills land at the same box origin — overlap
                    // means the z-order (paint sequence), not geometry, decides
                    // which is on top; that sequence is exactly what we assert.
                    .align(Alignment::TopLeft)
                    .child(FixedLeaf::new(FIRST.width, FIRST.height, FIRST_FILL))
                    .child(FixedLeaf::new(SECOND.width, SECOND.height, SECOND_FILL))
            };

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(62).unwrap()));
            let s = runtime.scope_run(s);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(s));
            runtime.set_root(root_id);
            runtime.layout(BOX);

            // Drive a couple of production frames so first-frame registration
            // side-effects settle and the whole tree paints, recording the
            // ordered op stream.
            let mut painter = MockPainter::default();
            for _ in 0..2 {
                runtime.tick(&[], BOX, &mut painter);
            }
            let calls = &painter.calls;

            let first_idx = fill_index(calls, FIRST_FILL).unwrap_or_else(|| {
                panic!(
                    "the FIRST child's body fill (color {FIRST_FILL:#010x}) must be \
                     recorded — the production paint path must reach it. Calls: {calls:?}"
                )
            });
            let second_idx = fill_index(calls, SECOND_FILL).unwrap_or_else(|| {
                panic!(
                    "the SECOND child's body fill (color {SECOND_FILL:#010x}) must be \
                     recorded — the production paint path must reach it. Calls: {calls:?}"
                )
            });
            (first_idx, second_idx)
        })
    });

    assert!(
        first_idx < second_idx,
        "p61-01: paint order must equal declaration order (z-order: later child on \
         top). The first-declared child's fill was recorded at index {first_idx} and \
         the second-declared at {second_idx}; the second (later) child MUST paint \
         AFTER the first (its index must be larger) so it lands on top. An inverted \
         order means Stack::children() does not preserve declaration order through \
         the paint walk.",
    );
}

/// First index in `calls` of a `FillRect` whose solid color is `want`.
fn fill_index(calls: &[PaintCall], want: u32) -> Option<usize> {
    calls.iter().position(|c| match c {
        PaintCall::FillRect {
            paint: Paint::Solid(col),
            ..
        } => col.to_rgba_u32() == want,
        _ => false,
    })
}
