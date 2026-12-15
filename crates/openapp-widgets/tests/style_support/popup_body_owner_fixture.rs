//! An explicit, retained owner for a borrowed pending popup body.
use openapp_geo::{
    space::{Committed, Rect},
    LayoutDirection,
};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{GeometryCtx, Widget};
use openapp_widgets_testkit::FixtureGeometry;

pub fn prepare(body: &dyn Widget, bounds: Rect<Committed>, theme: &Theme) -> FixtureGeometry {
    let style = ComputedStyle::from_theme(theme);
    let theme = std::rc::Rc::new(theme.clone());
    let mut owner = FixtureGeometry::default();
    owner.publish_with_theme(
        body,
        bounds,
        style.clone(),
        theme.clone(),
        LayoutDirection::Ltr,
        openapp_widgets_testkit::produced_pseudo_state(body),
    );
    openapp_signals::SignalRuntime::settle_derived();
    let (arena, id) = openapp_widgets_testkit::detached_arena(body);
    // The test owns this isolated identity canvas; native viewport is declared
    // separately, not derived by casting a mounted coordinate space.
    let viewport = openapp_geo::Rect::new(
        bounds.origin.x,
        bounds.origin.y,
        bounds.size.width,
        bounds.size.height,
    );
    GeometryCtx::new_detached(
        &style,
        &theme,
        &arena,
        id,
        viewport,
        1.0,
        LayoutDirection::Ltr,
    )
    .prepare_detached(body, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    owner
}
