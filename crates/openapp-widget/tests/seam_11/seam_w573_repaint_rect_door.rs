//! **w5-73 — `PaintCtx::repaint_rect` answers in the widget's OWN paint
//! space.**
//!
//! A virtualizing editor culls its paint walk to the band a frame repaints
//! and shows. The frame's damage and every scroll-viewport clip are
//! WINDOW-space, while a widget under a scrolled parent paints from
//! content-space committed bounds; CodeArea and RichDocArea compared the two
//! raw and painted NOTHING on a narrow damage frame (the editor leg:
//! openapp-widgets conf_7 `conf_w573_scrolled_editors_repaint`). The door
//! maps the window rects back through the same accumulators
//! `map_rect_to_window` maps forward with. Two legs, real `Runtime` paint:
//!
//! - **scrolled:** a leaf partly scrolled out of its viewport — the door's
//!   answer maps forward onto exactly the leaf's visible window part, and is
//!   a strict, non-empty part of its bounds (the clip was folded in);
//! - **scaled + scrolled:** under a scaling ancestor the window mapping is
//!   not exact (the documented v1 AABB limitation), so the door answers the
//!   WHOLE bounds — an over-approximation, never a cull.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::{Affine, Rect, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};
use std::{cell::RefCell, num::NonZeroU64, rc::Rc};

#[derive(Default, Clone, Copy, Debug)]
struct Seen {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    repaint: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    bounds_window: Rect,
    repaint_window: Rect,
}

struct Leaf(Rc<RefCell<Option<Seen>>>);
impl Renderable for Leaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let repaint = ctx.repaint_rect(bounds);
        *self.0.borrow_mut() = Some(Seen {
            bounds,
            repaint,
            bounds_window: ctx.map_rect_to_window(bounds),
            repaint_window: ctx.map_rect_to_window(repaint),
        });
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.,
            height: 60.,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

struct Placer {
    child: Option<Box<dyn Widget>>,
    id: Option<WidgetId>,
    rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    transform: Affine,
    scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
}
impl Renderable for Placer {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Placer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        let transform = self.transform;
        openapp_widget::Mapping::new().transform(openapp_widget::MappingValue::computed(
            move |_bounds| transform,
        ))
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(offset) = self.scroll {
            declare_scroll::<Self>(mount, offset);
        }
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.id);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.child.take() {
            self.id = Some(arena.insert_dyn(child).0);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.id
                .into_iter()
                .map(|id| StructuralChildPlacement::new(id, self.rect))
                .collect(),
        ))
    }
}

/// Paint a leaf 80×60 at (20, 25) inside a viewport at (40, 30) that scrolls
/// 40 px down under `transform`; what the leaf's paint saw.
fn paint_leaf(transform: Affine) -> Seen {
    let scope = SignalScope::new();
    scope.run(|| {
        let seen = Rc::new(RefCell::new(None));
        let viewport = Placer {
            child: Some(Box::new(Leaf(seen.clone()))),
            id: None,
            rect: openapp_geo::space::Rect::new(20., 25., 80., 60.),
            transform,
            scroll: Some(openapp_geo::space::Point::new(0., 40.)),
        };
        let root = Placer {
            child: Some(Box::new(viewport)),
            id: None,
            rect: openapp_geo::space::Rect::new(40., 30., 200., 160.),
            transform: Affine::IDENTITY,
            scroll: None,
        };
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(57373).unwrap()));
        let id = runtime.arena_mut().insert_dyn(Box::new(root)).0;
        runtime.set_root(id);
        runtime.layout(Size {
            width: 500.,
            height: 400.,
        });
        let mut painter = MockPainter::default();
        runtime.paint(&mut painter);
        let seen = *seen.borrow();
        seen.expect("the leaf painted")
    })
}

fn same<S>(a: openapp_geo::space::Rect<S>, b: openapp_geo::space::Rect<S>) -> bool {
    (a.origin.x - b.origin.x).abs() < 0.001
        && (a.origin.y - b.origin.y).abs() < 0.001
        && (a.size.width - b.size.width).abs() < 0.001
        && (a.size.height - b.size.height).abs() < 0.001
}

// SEAM-TEST-TAXONOMY: cell=D6 × L2; kind=geometry-invariant; mechanism=PaintCtx::repaint_rect maps the window-space viewport clip back into the painting widget's own (content) space: forward-mapped it is exactly the leaf's visible window part, and it is a strict non-empty part of the bounds
#[test]
fn the_door_answers_the_visible_part_in_the_widgets_own_space() {
    let seen = paint_leaf(Affine::IDENTITY);
    let strict =
        seen.repaint.size.height > 0.0 && seen.repaint.size.height < seen.bounds.size.height;
    assert!(
        same(seen.repaint_window, seen.bounds_window) && strict,
        "[w5-73] the door's answer, mapped to the window, must be the leaf's visible window \
         part, and a strict non-empty part of its bounds (the viewport clip folded in): {seen:?}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D6 × L2; kind=geometry-invariant; mechanism=under a scaling ancestor transform the paint→window mapping is inexact (v1 AABB), so PaintCtx::repaint_rect over-approximates to the whole bounds instead of culling
#[test]
fn under_a_scaling_ancestor_the_door_answers_the_whole_bounds() {
    let seen = paint_leaf(Affine::scale(2.0, 2.0));
    assert!(
        same(seen.repaint, seen.bounds),
        "[w5-73] under a scaling ancestor the door must answer the whole bounds, never an \
         inexact cull: {seen:?}"
    );
}

/// w5-14b — declare this fixture a `children` scroll viewport at `offset` (the
/// one door for a child scroll translation): the content extent is the bounds
/// plus the offset, so the runtime's clamp keeps the offset exactly. An
/// arena-only witness (no runtime, so no commit) starts from an unbounded
/// range, which the runtime's first commit replaces with the real extents.
fn declare_scroll<W: openapp_widget::Widget>(
    mount: &openapp_widget::MountCtx<'_>,
    offset: openapp_geo::space::Point<openapp_geo::space::Content>,
) {
    let controller = openapp_widget::ScrollController::new();
    controller.set_content_size_for_test(Size {
        width: 1.0e6,
        height: 1.0e6,
    });
    controller.scroll_to(offset);
    mount.scroll_viewport(
        openapp_widget::ScrollViewport::new(
            &controller,
            openapp_widget::ScrollAxes::Both,
            openapp_widget::EdgePolicy::Chain,
        )
        .children()
        .extent(move |_: &W, _ctx, bounds| Size {
            width: bounds.size.width + offset.x,
            height: bounds.size.height + offset.y,
        }),
    );
}
