//! Actual-frame preparation and explicit body owner for one paint observation.
use openapp_geo::{
    space::{Committed, Rect},
    Size,
};
use openapp_widget::{GeometryCtx, PaintCtx, Widget};
use openapp_widgets_testkit::FixtureGeometry;

// Return authority for callers whose later assertions read the same geometry.
pub(crate) fn paint(
    widget: &dyn Widget,
    ctx: &mut PaintCtx<'_>,
    bounds: Rect<Committed>,
    viewport: Size,
) -> FixtureGeometry {
    let mut owner = FixtureGeometry::default();
    owner.publish_with_theme(
        widget,
        bounds,
        ctx.theme.clone(),
        ctx.app_theme_handle(),
        ctx.direction,
        ctx.arena.pseudo_state_bits(ctx.widget_id()),
    );
    openapp_signals::SignalRuntime::settle_derived();
    let geometry = GeometryCtx::new_detached(
        &ctx.theme,
        ctx.app_theme(),
        ctx.arena,
        ctx.widget_id(),
        openapp_geo::Rect::new(0.0, 0.0, viewport.width, viewport.height),
        ctx.scale_factor,
        ctx.direction,
    );
    geometry.prepare_detached(widget, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    owner.paint_body(ctx, widget);
    owner
}
