//! Private mounted viewport leaf; all input/AX semantics remain ordinary widgets.
use openapp_geo::space::{Committed, Rect};
use openapp_paint::__private::compositor::{draw_viewport, Viewport};
use openapp_widget::{
    Accessible, AxDecl, EventCtx, EventResult, LayoutStyle, PaintCtx, Renderable, Sizable,
    StyleProps, UiEvent, Widget,
};
/// Workspace-private GPU leaf with declared fallback on legacy/software/PDF painters.
pub struct GpuViewport {
    viewport: Viewport,
    sizing: LayoutStyle,
    ax: AxDecl,
    animated: bool,
    pressed: openapp_signals::Event<()>,
}
impl GpuViewport {
    /// Mount a private producer; output ownership stays in the compositor.
    pub fn new(viewport: Viewport) -> Self {
        Self {
            viewport,
            sizing: LayoutStyle::default(),
            ax: AxDecl::default(),
            animated: false,
            pressed: openapp_signals::Event::new(),
        }
    }
    /// Opt into decorative animation; system reduced motion is respected.
    pub fn animated(mut self, enabled: bool) -> Self {
        self.animated = enabled;
        self
    }
    /// Ordinary routed pointer presses; subscriptions belong to their signal scope.
    pub fn pressed(&self) -> openapp_signals::Event<()> {
        self.pressed.clone()
    }
}
impl Renderable for GpuViewport {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        let preferences = openapp_style::AccessibilityPreferences::signal().get();
        self.viewport
            .set_animated(self.animated && !preferences.reduce_motion);
        draw_viewport(ctx.painter, &self.viewport, bounds);
    }
}
impl Sizable for GpuViewport {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}
impl Accessible for GpuViewport {
    fn ax_decl_mut(&mut self) -> &mut AxDecl {
        &mut self.ax
    }
}
impl Widget for GpuViewport {
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn layout_style(&self) -> LayoutStyle {
        Sizable::into_layout_style(self)
    }
    fn ax_decl(&self) -> AxDecl {
        self.ax.clone()
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(openapp_widget::AccessibilityNode::new(
            openapp_a11y::AxRole::Image,
        ))
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(openapp_geo::Size {
            width: 320.,
            height: 180.,
        }))
    }
    fn handle(&self, _ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        if matches!(event, UiEvent::MouseDown { .. }) {
            self.pressed.fire(());
            self.viewport.request_frame();
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }
    fn type_name(&self) -> &'static str {
        "GpuViewport"
    }
}
