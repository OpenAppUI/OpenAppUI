//! Single-widget composition through SceneView's existing keyed native subtree.
use crate::{SceneNode, SceneNodeId, SceneNodeSemantics, SceneView};
use openapp_geo::space::{Committed, Local, Rect};
use openapp_signals::MaybeSignal;
use openapp_widget::{Renderable, Sizable, Widget};
use std::cell::RefCell;

/// Bounds-only semantic node used by [`scene_view`]. The actual widget remains
/// an ordinary arena subtree; no rendering or input proxy is implemented here.
pub struct WidgetSceneNode {
    bounds: MaybeSignal<Rect<Local>>,
}
impl Renderable for WidgetSceneNode {
    fn paint(&self, _: &mut openapp_widget::PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for WidgetSceneNode {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        // The node is exactly its scene bounds; it paints nothing itself.
        Some(openapp_widget::IntrinsicSize::new(self.bounds.peek().size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl SceneNode for WidgetSceneNode {
    fn scene_bounds(&self) -> Rect<Local> {
        self.bounds.get()
    }
    fn paint_scene(&self, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
    fn scene_semantics(&self) -> Option<SceneNodeSemantics> {
        Some(SceneNodeSemantics::new(
            SceneNodeId(1),
            openapp_i18n::tr!("scene-content-name").into_owned(),
        ))
    }
}
/// Host one ordinary widget at explicit scene bounds without implementing a
/// SceneNode. Bounds may be reactive; zero-sized bounds represent pending data.
/// The child stays mounted across zoom, pan, resize and bounds changes.
/// Starts in FitContent mode with 16 logical pixels of padding and viewing keys.
/// The adapter owns its single stable node; use the ordinary multi-node API for
/// mutable topology. Put clipping/chrome inside the supplied widget as needed.
pub fn scene_view<W: Widget + 'static>(
    widget: W,
    bounds: impl Into<MaybeSignal<Rect<Local>>>,
) -> SceneView<WidgetSceneNode> {
    let child = RefCell::new(Some(widget));
    let view = SceneView::with_nodes(vec![WidgetSceneNode {
        bounds: bounds.into(),
    }])
    .with_widget_nodes(move |_| {
        child
            .borrow_mut()
            .take()
            .expect("single-widget scene content is mounted once")
    })
    .viewing_keys(true)
    .fill();
    view.view_handle().fit_content(16.);
    view
}
