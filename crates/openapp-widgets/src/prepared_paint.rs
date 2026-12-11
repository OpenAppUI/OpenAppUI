//! Short-borrow selection of the existing mounted or explicit transient door.
//! The PreparedGeometry owner selects the mode; this module owns no geometry,
//! state, signals, snapshots, conversion arithmetic or unbound fallback.
use openapp_geo::{
    space::{Committed, Local, Point, Rect, Visual},
    LayoutDirection,
};
use openapp_widget::{GeometryBounds, PaintCtx, UNPREPARED_GEOMETRY_MSG};

pub(crate) fn local(ctx: &PaintCtx<'_>, bounds: &GeometryBounds, is_reactive: bool) -> Rect<Local> {
    if is_reactive {
        bounds.local().expect(UNPREPARED_GEOMETRY_MSG)
    } else {
        ctx.detached_frame().expect(UNPREPARED_GEOMETRY_MSG).local()
    }
}
pub(crate) fn direction(
    ctx: &PaintCtx<'_>,
    bounds: &GeometryBounds,
    is_reactive: bool,
) -> LayoutDirection {
    if is_reactive {
        bounds.direction().expect(UNPREPARED_GEOMETRY_MSG)
    } else {
        ctx.detached_frame().expect(UNPREPARED_GEOMETRY_MSG);
        ctx.direction
    }
}
pub(crate) fn point(
    ctx: &PaintCtx<'_>,
    bounds: &GeometryBounds,
    is_reactive: bool,
    point: Point<Local>,
) -> Point<Committed> {
    if is_reactive {
        bounds.to_committed(point)
    } else {
        ctx.detached_frame()
            .expect(UNPREPARED_GEOMETRY_MSG)
            .to_committed(point)
    }
}
pub(crate) fn rect(
    ctx: &PaintCtx<'_>,
    bounds: &GeometryBounds,
    is_reactive: bool,
    rect: Rect<Local>,
) -> Rect<Committed> {
    if is_reactive {
        bounds.to_committed_rect_with_offset(rect, 0.0, 0.0)
    } else {
        ctx.detached_frame()
            .expect(UNPREPARED_GEOMETRY_MSG)
            .to_committed_rect(rect)
    }
}
pub(crate) fn visual_rect(
    ctx: &PaintCtx<'_>,
    bounds: &GeometryBounds,
    is_reactive: bool,
    rect: Rect<Visual>,
) -> Rect<Committed> {
    if is_reactive {
        bounds.to_committed_visual_rect(rect)
    } else {
        ctx.detached_frame()
            .expect(UNPREPARED_GEOMETRY_MSG)
            .to_committed_visual_rect(rect)
    }
}
pub(crate) fn rect_with_offset(
    ctx: &PaintCtx<'_>,
    bounds: &GeometryBounds,
    is_reactive: bool,
    rect: Rect<Local>,
    dx: f32,
    dy: f32,
) -> Rect<Committed> {
    if is_reactive {
        bounds.to_committed_rect_with_offset(rect, dx, dy)
    } else {
        ctx.detached_frame()
            .expect(UNPREPARED_GEOMETRY_MSG)
            .to_committed_rect_with_offset(rect, dx, dy)
    }
}
pub(crate) fn to_local_rect(
    ctx: &PaintCtx<'_>,
    bounds: &GeometryBounds,
    is_reactive: bool,
    rect: Rect<Committed>,
) -> Rect<Local> {
    if is_reactive {
        bounds.to_local_rect(rect)
    } else {
        ctx.detached_frame()
            .expect(UNPREPARED_GEOMETRY_MSG)
            .to_local_rect(rect)
    }
}
pub(crate) fn visual(
    ctx: &PaintCtx<'_>,
    bounds: &GeometryBounds,
    is_reactive: bool,
    region: Rect<Local>,
    rect: Rect<Local>,
) -> Rect<Visual> {
    if is_reactive {
        bounds.visual(region, rect)
    } else {
        ctx.detached_frame().expect(UNPREPARED_GEOMETRY_MSG);
        ctx.direction.visual(region, rect)
    }
}

/// Reflect a committed paint subregion through its actual owner or explicitly
/// active transient allocation. Only composes the existing typed doors.
pub(crate) fn place_committed(
    ctx: &PaintCtx<'_>,
    bounds: &GeometryBounds,
    is_reactive: bool,
    region: Rect<Committed>,
    rect: Rect<Committed>,
) -> Rect<Committed> {
    let region = to_local_rect(ctx, bounds, is_reactive, region);
    let rect = to_local_rect(ctx, bounds, is_reactive, rect);
    let rect = visual(ctx, bounds, is_reactive, region, rect);
    visual_rect(ctx, bounds, is_reactive, rect)
}

#[cfg(test)]
mod explicit_owner_controls {
    use super::*;
    struct Project(GeometryBounds);
    impl openapp_widget::Renderable for Project {
        fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
            let _ = place_committed(ctx, &self.0, self.0.is_bound(), bounds, bounds);
        }
    }
    impl openapp_widget::Widget for Project {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
    }
    #[test]
    fn unpublished_bound_owner_never_uses_available_transient_allocation() {
        crate::test_worker::on_main(|| {
            use openapp_signals::Signal;
            let missing = GeometryBounds::default();
            missing.bind(Signal::new(None).read_only());
            let rect = Rect::new(40.0, 60.0, 100.0, 30.0);
            let fixture = openapp_widget::DetachedPaintFixture::new(
                openapp_widget::GeometryBinding::detached(
                    Signal::new(Some(rect)).read_only(),
                    Signal::new(LayoutDirection::Ltr).read_only(),
                ),
            );
            let arena = openapp_widget::WidgetArena::new();
            // Fixture id: explicit detached negative-control identity.
            let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
            let mut painter = openapp_paint::test_support::MockPainter::new();
            let mut ctx = PaintCtx::new(
                &mut painter,
                openapp_style::ComputedStyle::root_default(),
                1.0,
                id,
                &arena,
            );
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || fixture.paint(&mut ctx, &Project(missing))
            ))
            .is_err());
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| place_committed(
                    &ctx,
                    &GeometryBounds::default(),
                    false,
                    rect,
                    rect
                )))
                .is_err(),
                "an unbound handle outside explicit allocation is still unprepared"
            );
        });
    }
}
