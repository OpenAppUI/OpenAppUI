//! Shared composition for document editors; Property remains the edit-session owner.
pub(crate) use crate::document_session::{DocumentSession, RevisionedDocument};
use openapp_geo::space::{Committed, Rect};
use openapp_scene::{SceneNode, SceneView};
use openapp_signals::MaybeSignal;
use openapp_widget::{EventCtx, EventResult, Renderable, Widget};
use std::rc::Rc;
/// The canvas's key handler.
type KeyHandler =
    Rc<dyn Fn(&mut EventCtx<'_>, &openapp_platform::UiEvent<Committed>) -> EventResult>;

/// One forwarding adapter for canvas-only SceneViews used by these editors.
/// SceneView remains the pointer capture, geometry, focus and AX owner.
pub(crate) struct EditorCanvas<N: SceneNode> {
    pub view: Rc<SceneView<N>>,
    pub bounds: Rc<openapp_widget::GeometryBounds>,
    pub label: MaybeSignal<String>,
    pub key: KeyHandler,
    pub cancel: Rc<dyn Fn()>,
    pub edge: Rc<EdgePan<N>>,
    pub sizing: openapp_widget::LayoutStyle,
}
impl<N: SceneNode> openapp_widget::Sizable for EditorCanvas<N> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl<N: SceneNode> Renderable for EditorCanvas<N> {
    fn paint(&self, ctx: &mut openapp_widget::PaintCtx<'_>, bounds: Rect<Committed>) {
        self.view.paint(ctx, bounds)
    }
}
impl<N: SceneNode> Widget for EditorCanvas<N> {
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, bounds: Rect<Committed>) {
        self.view.prepare_geometry(ctx, bounds)
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.view.geometry().map(|g| g.also_bounds(&self.bounds))
    }
    fn mount(&self, m: &openapp_widget::MountCtx<'_>) {
        self.view.mount(m)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.view.taffy_style_contribution()
    }
    fn is_focusable(&self) -> bool {
        self.view.is_focusable()
    }
    fn content_direction(&self) -> Option<openapp_geo::LayoutDirection> {
        self.view.content_direction()
    }
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        // The shared view registers nothing through `register_children` (its
        // canvas nodes never drain); its mounted children are reported here.
        self.view.children(out)
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &openapp_platform::UiEvent<Committed>,
    ) -> EventResult {
        if (self.key)(ctx, event) == EventResult::Handled {
            if !(self.edge.active)() {
                self.edge.stop();
            }
            return EventResult::Handled;
        }
        let result = self.view.handle(ctx, event);
        self.edge.observe(event);
        result
    }
    fn capture(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &openapp_platform::UiEvent<Committed>,
    ) -> EventResult {
        self.view.capture(ctx, event)
    }
    fn cancel_pointer_gesture(&self) {
        self.edge.stop();
        self.view.cancel_pointer_gesture();
        (self.cancel)();
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        self.view
            .accessibility()
            .map(|n| n.with_name(Some(self.label.get())))
    }
    fn accessibility_items(&self) -> Option<openapp_widget::AxItemCollection> {
        self.view.accessibility_items()
    }
    fn accessibility_actions(
        &self,
        t: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        self.view.accessibility_actions(t)
    }
}

pub(crate) fn label(
    ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
    value: &str,
    x: f32,
    y: f32,
    color: openapp_paint::Color,
    zoom: (f32, f32),
    clip: Option<openapp_geo::space::Rect<openapp_geo::space::Local>>,
) {
    let size = crate::typography::font_size(ctx.theme, ctx.theme.type_scale.small, None);
    let text = crate::typography::paragraph(ctx.theme, ctx.direction, value, size, color);
    ctx.painter.with_save(|p| {
        if let Some(clip) = clip {
            p.clip_rect(clip);
        }
        p.translate(x, y);
        p.scale(1. / zoom.0, 1. / zoom.1);
        // not-a-boxed-label: a canvas annotation anchored at a scene point and
        // counter-scaled against the zoom; it has no box to centre in.
        p.draw_paragraph(&text.recorded(), openapp_geo::space::Point::new(0., 0.));
    });
}

/// Existing runtime timer + SheetView rate policy, with SceneView as the pan owner.
pub(crate) struct EdgePan<N: SceneNode> {
    view: Rc<SceneView<N>>,
    bounds: Rc<openapp_widget::GeometryBounds>,
    active: Rc<dyn Fn() -> bool>,
    update: Rc<dyn Fn(openapp_geo::space::Point<openapp_geo::space::Local>)>,
    pointer: std::cell::Cell<openapp_geo::space::Point<openapp_geo::space::Local>>,
    timer: std::cell::RefCell<Option<Rc<crate::edge_scroll::EdgeScrollTicker>>>,
}
impl<N: SceneNode + 'static> EdgePan<N> {
    pub(crate) fn new(
        view: Rc<SceneView<N>>,
        bounds: Rc<openapp_widget::GeometryBounds>,
        active: impl Fn() -> bool + 'static,
        update: impl Fn(openapp_geo::space::Point<openapp_geo::space::Local>) + 'static,
    ) -> Rc<Self> {
        Rc::new(Self {
            view,
            bounds,
            active: Rc::new(active),
            update: Rc::new(update),
            pointer: std::cell::Cell::new(openapp_geo::space::Point::new(0., 0.)),
            timer: Default::default(),
        })
    }
    fn overshoot(&self) -> openapp_geo::Point {
        self.bounds
            .peek()
            .map(|b| crate::edge_scroll::autoscroll_overshoot(b.size, self.pointer.get()))
            .unwrap_or_default()
    }
    fn step(&self) -> bool {
        if !(self.active)() {
            return false;
        }
        let over = self.overshoot();
        if over.x == 0. && over.y == 0. {
            return false;
        }
        self.view.pan_by(
            -crate::edge_scroll::autoscroll_axis_step(over.x),
            -crate::edge_scroll::autoscroll_axis_step(over.y),
        );
        (self.update)(
            self.view
                .viewport_peek()
                .screen_to_scene(self.pointer.get()),
        );
        true
    }
    pub fn stop(&self) {
        if let Some(t) = self.timer.borrow().as_ref() {
            t.stop();
        }
    }
    fn observe(self: &Rc<Self>, event: &openapp_platform::UiEvent<Committed>) {
        use openapp_platform::UiEvent;
        if !(self.active)() {
            self.stop();
        }
        match event {
            UiEvent::MouseDown { pos, .. } | UiEvent::MouseMove { pos, .. } => {
                self.pointer.set(self.bounds.to_local(*pos))
            }
            UiEvent::MouseUp { .. } => {
                self.stop();
                return;
            }
            _ => return,
        }
        let over = self.overshoot();
        if !(self.active)() || (over.x == 0. && over.y == 0.) {
            self.stop();
            return;
        }
        let mut slot = self.timer.borrow_mut();
        if let Some(timer) = slot.as_ref() {
            timer.start();
            return;
        }
        let weak = Rc::downgrade(self);
        let timer = crate::edge_scroll::EdgeScrollTicker::new(move || {
            weak.upgrade().is_some_and(|s| s.step())
        });
        timer.start();
        *slot = Some(timer);
    }
}
pub(crate) use crate::bundled_i18n::message as tr;
