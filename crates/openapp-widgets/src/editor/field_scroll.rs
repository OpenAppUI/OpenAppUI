//! Single-line editor viewport policy; geometry preparation remains host-owned.
use super::PreparedEditor;
use openapp_geo::{LayoutDirection, Size};
use openapp_widget::{EdgePolicy, GeometryCtx, ScrollAxes, ScrollViewport, Widget};

pub(crate) fn viewport<W: Widget>(
    scroll: &crate::ScrollController,
    prepare: impl Fn(&W, &GeometryCtx<'_>, openapp_geo::space::Rect<openapp_geo::space::Committed>)
        + 'static,
    prepared: fn(&W) -> Option<PreparedEditor>,
    follow: impl Fn(&W, &GeometryCtx<'_>) -> Option<openapp_geo::space::Rect<openapp_geo::space::Content>>
        + 'static,
) -> ScrollViewport {
    ScrollViewport::new(scroll, ScrollAxes::Horizontal, EdgePolicy::Chain)
        .viewport(move |field: &W, ctx, bounds| {
            prepare(field, ctx, bounds);
            prepared(field).map_or(bounds, |p| p.insets.content_rect(bounds))
        })
        .extent(move |field: &W, _ctx, bounds| {
            use openapp_paint::Paragraph as _;
            prepared(field).map_or(bounds.size, |p| Size {
                width: p.para.intrinsic_size().width + p.caret_width,
                height: p.insets.deflate(bounds.size).height,
            })
        })
        .horizontal_content_direction(LayoutDirection::Ltr)
        .follow(move |field: &W, ctx, _| follow(field, ctx))
        .follow_outward_when(|_: &W, ctx, _| {
            crate::pseudo_state_paint::read_pseudo_state_geometry(ctx).focused()
        })
        .scrollbar(
            openapp_widget::ScrollbarKind::Indicator,
            openapp_widget::ScrollbarMode::Never,
        )
}
