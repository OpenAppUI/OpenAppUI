//! Explicit own-node fixture authority. Keep this value for repeated paints;
//! mounted/input fixtures must use their retained Runtime instead.
use openapp_geo::space::{Committed, Rect, Window};
use openapp_widget::{GeometryCtx, PaintCtx, Widget};

#[derive(Default)]
pub struct PreparedPane {
    geometry: openapp_widgets_testkit::FixtureGeometry,
}
impl PreparedPane {
    pub fn paint(
        &mut self,
        widget: &dyn Widget,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect<Committed>,
        viewport: Rect<Window>,
    ) {
        let _inspector_scope = openapp_trace::DevToolsScopeGuard::new();
        // Publish the EXACT existing fixture cascade/state, not a light-theme
        // substitute. The geometry binding and body paint retain one owner key.
        self.geometry.publish_with_theme(
            widget,
            bounds,
            ctx.theme.clone(),
            ctx.app_theme_handle(),
            ctx.direction,
            ctx.arena.pseudo_state_bits(ctx.widget_id()),
        );
        openapp_signals::SignalRuntime::settle_derived();
        {
            let preparation = GeometryCtx::new_detached(
                &ctx.theme,
                ctx.app_theme(),
                ctx.arena,
                ctx.widget_id(),
                viewport,
                ctx.scale_factor,
                ctx.direction,
            );
            preparation.prepare_detached(widget, bounds);
        }
        self.geometry.paint_body(ctx, widget);
    }
}
