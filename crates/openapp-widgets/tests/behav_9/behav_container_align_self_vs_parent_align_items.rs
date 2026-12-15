//! BEHAVIORAL witness for the **non-root `Container` cross-fill law** — an
//! AUTO-cross-size `Container` does NOT respond to its flex parent's
//! `align_items`, because the reconciler stamps it `align_self: Stretch`
//! (`shadow.rs` `C::FillContainer` arm, P4.15.18-d / ruling #22(a)). The
//! DECLARED `.align_self(..)` is the escape hatch (it wins via
//! `apply_declared_flex_overrides`).
//!
//! Scope note (sizing-ssot-43): the law holds for the AUTO cross size these
//! fixtures use — where stretch does real work. A Container that DECLARES a
//! definite cross extent has the inert family stamp dropped and follows the
//! parent's `align_items`; that refinement is pinned by
//! `behav_inert_family_stretch_defers_to_parent_align`.
//!
//! This pins the THREE-WAY asymmetry a builder actually trips over: under ONE
//! `Center`-aligned `Column`, an intrinsic leaf centers and shrink-wraps while a
//! sibling `Container` spans the full width — invisible until the container has
//! a background, at which point it reads as a layout bug in user code.
//!
//! The band-aid-immune downstream observable is each child's COMMITTED absolute
//! `Rect`, read from the runtime's `bounds_for_test_support()` sidecar AFTER the
//! genuine production connected solve (`Runtime::layout` → `ShadowTree::solve` →
//! the `FillContainer` `align_self` stamp → committed `WidgetBounds`) — the very
//! rects the runtime PAINTS from and hit-tests against. NOT a return value, NOT
//! a config getter, NOT source text.
//!
//! # Fixture
//!
//! A definite `column().width(Px(600)).align(AlignItems::Center)` mounted as the
//! `Runtime` root, carrying three children — each a probe of one placement law:
//!
//! | child                                            | committed x | committed w |
//! |--------------------------------------------------|-------------|-------------|
//! | `FixedLeaf` (20×20 `IntrinsicLeaf`)              | 290         | 20          |
//! | `container().flex_grow(0)`                       | **0**       | **600**     |
//! | `container().flex_grow(0).align_self(Center)`     | 290         | 20          |
//!
//! Row 1 is the CONTROL: the parent's `align_items: Center` genuinely centers a
//! node that carries no `align_self`. Row 2 is the LAW under test — the arm's
//! `Stretch` beats the parent's `Center`, so the container spans 100% and its
//! origin pins to 0. Row 3 is the documented ESCAPE HATCH — a declared
//! `align_self` overrides the arm's default, restoring the centered,
//! shrink-wrapped placement row 1 gets for free.
//!
//! `flex_grow(0.0)` on the containers pins them at their content HEIGHT (the
//! `FillContainer` arm's `flex_grow: 1` would otherwise split the Column's free
//! main-axis extent between them); it does not touch the CROSS axis this file
//! asserts on.
//!
//! # Why this is not a tautology
//!
//! Rows 2 and 3 differ ONLY by the `.align_self(Center)` call, and row 1 proves
//! the parent's `align_items` is live on this very Column — so row 2's full-span
//! result cannot be dismissed as "the parent never centered anything". Deleting
//! the `align_self: Stretch` stamp flips row 2 to (290, 20) and re-REDs it;
//! dropping `align_self` from `apply_declared_flex_overrides` flips row 3 to
//! (0, 600) and re-REDs it. The two directions pin the law and its escape hatch
//! independently.
//!
//! Run (single named target only — never the whole-crate suite, which carries an
//! intentional RED-spec backlog):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_container_align_self_vs_parent_align_items
//! ```

#![forbid(unsafe_code)]
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_layout::AlignItems;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{PaintCtx, Renderable, Runtime, SelfAlign, Sizable, Widget};
use openapp_widgets::{column, container};

// ── `on_main` single-worker serializer (canonical crate template). The
//    `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
//    single-worker serializer runs every test body on ONE worker thread so the
//    thread-affinity flake (task_7cb0d392) cannot fire. ───────────────────────

use openapp_widgets_testkit::on_main;

// ── A FIXED-size colored leaf. Declares its intrinsic size as `IntrinsicLeaf`,
//    so it carries NO `align_self` of its own and is placed purely by its
//    parent's `align_items` — the control probe. ────────────────────────────────

const CHILD_W: f32 = 20.0;
const CHILD_H: f32 = 20.0;
const CHILD_FILL: u32 = 0x00_C0_40_FF;

struct FixedLeaf;
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(CHILD_FILL)));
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
            width: CHILD_W,
            height: CHILD_H,
        }))
    }
}

// ── Fixture geometry. ────────────────────────────────────────────────────────

const COL_W: f32 = 600.0;
const VIEW: Size = Size {
    width: 600.0,
    height: 200.0,
};
/// A node the parent's `Center` genuinely centers: the 600/20 slack, halved.
const CENTER_X: f32 = (COL_W - CHILD_W) / 2.0; // 290
/// Every fixture value is even-integral, so a 0.5 px window admits no real
/// regression: the law under test diverges by 290 px / 580 px on these fixtures.
const EPS: f32 = 0.5;

/// Mount the three-child `Center`-aligned Column as the connected-tree ROOT,
/// drive it through the production `Runtime::layout` path, and read back each
/// child's committed absolute rect from the runtime's `WidgetBounds` sidecar.
///
/// Returns the rects in declaration order: `[leaf, bare_container,
/// align_self_container]`.
fn child_rects() -> [openapp_geo::space::Rect<openapp_geo::space::Committed>; 3] {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut rt = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(0xA1_01_01).expect("non-zero window seed"),
        ));
        let col = rt.scope_run(|| {
            column()
                .width(Dimension::Px(COL_W))
                .align(AlignItems::Center)
                // (1) CONTROL — no `align_self`; the parent's `Center` places it.
                .child(FixedLeaf)
                // (2) THE LAW — the arm's `align_self: Stretch` beats `Center`.
                .child(container().flex_grow(0.0).body(FixedLeaf))
                // (3) THE ESCAPE HATCH — a DECLARED `align_self` beats the arm.
                .child(
                    container()
                        .flex_grow(0.0)
                        .align_self(SelfAlign::Center)
                        .body(FixedLeaf),
                )
        });

        let (root_id, _h) = rt.insert_dyn_scoped(Box::new(col));
        rt.set_root(root_id);
        rt.layout(VIEW);

        let mut child_ids: Vec<WidgetId> = Vec::new();
        rt.arena()
            .get(root_id)
            .expect("column root present in arena")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            3,
            "the fixture Column must register exactly THREE children, got {}",
            child_ids.len()
        );

        let bounds = rt.bounds_for_test_support();
        let rect_of = |id: WidgetId| {
            bounds
                .get(id)
                .expect("every child must have a committed bounds entry after Runtime::layout")
        };
        [
            rect_of(child_ids[0]),
            rect_of(child_ids[1]),
            rect_of(child_ids[2]),
        ]
    })
}

/// Solve once, share across the three arms — the fixture is deterministic and
/// the arms read disjoint rows.
fn rects() -> [openapp_geo::space::Rect<openapp_geo::space::Committed>; 3] {
    on_main(child_rects)
}

// ── (1) CONTROL — the parent's `align_items: Center` IS live on this Column. ──

#[test]
fn intrinsic_leaf_child_honours_parent_align_items() {
    let r = rects()[0];
    assert!(
        (r.origin.x - CENTER_X).abs() <= EPS && (r.size.width - CHILD_W).abs() <= EPS,
        "CONTROL: a node carrying NO `align_self` must be CENTERED and \
         shrink-wrapped by the parent Column's `align_items: Center` — expected \
         x={CENTER_X} w={CHILD_W}, got x={} w={}. If this arm fails the fixture \
         is broken (the parent never centers anything), and the sibling arms \
         below prove nothing.",
        r.origin.x,
        r.size.width
    );
}

// ── (2) THE LAW — a non-root Container IGNORES the parent's `align_items`. ────

#[test]
fn container_child_ignores_parent_align_items_and_cross_fills() {
    let r = rects()[1];
    assert!(
        r.origin.x.abs() <= EPS && (r.size.width - COL_W).abs() <= EPS,
        "LAW (shadow.rs `C::FillContainer`, P4.15.18-d / ruling #22(a)): a \
         NON-ROOT Container is stamped `align_self: Stretch`, which BEATS its \
         flex parent's `align_items: Center` — so it must span the full \
         {COL_W}px and pin its origin to x=0, NOT center like its `FixedLeaf` \
         sibling. Expected x=0 w={COL_W}, got x={} w={}. A centered/shrink-wrapped \
         result means the `Stretch` stamp was dropped — which would re-break \
         `seam_input_scroll_inside_container` (the cross-axis collapse the stamp \
         fixes). This asymmetry is DELIBERATE; the doc note on `Container` and \
         `Container::align` describes it, and arm (3) is the sanctioned escape \
         hatch.",
        r.origin.x,
        r.size.width
    );
}

// ── (3) THE ESCAPE HATCH — a DECLARED `align_self` beats the arm's default. ───

#[test]
fn container_child_with_declared_align_self_centres() {
    let r = rects()[2];
    assert!(
        (r.origin.x - CENTER_X).abs() <= EPS && (r.size.width - CHILD_W).abs() <= EPS,
        "ESCAPE HATCH: `.align_self(SelfAlign::Center)` is DECLARED, so \
         `apply_declared_flex_overrides` (shadow.rs) overwrites the \
         `FillContainer` arm's default `Stretch` — the Container must center and \
         shrink-wrap to its child exactly like the `FixedLeaf` in arm (1). \
         Expected x={CENTER_X} w={CHILD_W}, got x={} w={}. A full-span result \
         means the declared override stopped reaching the node, and the ONLY \
         documented way to place a Container within its parent is gone.",
        r.origin.x,
        r.size.width
    );
}
