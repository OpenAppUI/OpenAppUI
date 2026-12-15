//! Explicit detached editor authority retained across subsequent caret hits.
use openapp_geo::{
    space::{Committed, Rect},
    Size,
};
use openapp_widget::{GeometryCtx, PaintCtx, Widget};
use openapp_widgets_testkit::FixtureGeometry;

pub(crate) struct EditorFixture<W> {
    widget: W,
    // Drop with the editor, never at the end of its first paint helper.
    _geometry: FixtureGeometry,
}
impl<W> EditorFixture<W> {
    pub(crate) fn new(widget: W, geometry: FixtureGeometry) -> Self {
        Self {
            widget,
            _geometry: geometry,
        }
    }
}
impl<W> std::ops::Deref for EditorFixture<W> {
    type Target = W;
    fn deref(&self) -> &W {
        &self.widget
    }
}
impl<W> std::ops::DerefMut for EditorFixture<W> {
    fn deref_mut(&mut self) -> &mut W {
        &mut self.widget
    }
}

pub(crate) fn prepare_and_paint(
    widget: &dyn Widget,
    owner: &mut FixtureGeometry,
    ctx: &mut PaintCtx<'_>,
    bounds: Rect<Committed>,
    viewport: Size,
) {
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
}
