//! Composition properties share normal paint subscriptions and traversal ordering.
pub(super) fn begin(
    widget: &dyn crate::Widget,
    ctx: &mut crate::PaintCtx<'_>,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    opacity: f32,
) -> bool {
    let props = widget.style_properties();
    let isolate = props
        .and_then(|p| p.composition_isolation.as_ref())
        .is_some_and(|v| v.get() == openapp_paint::CompositionIsolation::Isolate);
    let material = props
        .and_then(|p| p.backdrop_material.as_ref())
        .map_or(openapp_paint::BackdropMaterial::NONE, |v| v.get());
    let radius = props
        .and_then(|p| p.corner_radius.as_ref())
        .map_or(0., |v| v.get().resolve(&ctx.theme.radius));
    let group = opacity < 1. || isolate;
    let opaque = material.is_enabled()
        && openapp_style::AccessibilityPreferences::signal()
            .get()
            .reduce_transparency;
    openapp_paint::__private::begin_composition(
        ctx.painter,
        bounds,
        radius,
        material,
        group.then_some(opacity),
        opaque,
    );
    group
}
