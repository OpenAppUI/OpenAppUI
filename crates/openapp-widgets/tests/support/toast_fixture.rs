//! Private Toast fixture: real with_detached factory, keyed ordinary children,
//! runtime layout/input and node AX. There is no Overlay adapter or direct pill
//! painter. Raster/operation fixtures force a fresh paint, matching their former
//! explicit paint call; first-frame and idle-wake witnesses do not use this helper.
#![allow(dead_code)]

use openapp_geo::{Affine, LayoutDirection, Point, Rect, Size, WidgetId};
use openapp_paint::{
    test_support::MockPainter, Color, EffectParams, Image, ImageDecodeError, ImageHash, Paint,
    Painter, Paragraph, Path, Shadow, Stroke,
};
use openapp_platform::{App, EventResult, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{OverlayOrigin, PaintCtx, Renderable, Runtime, Sizable, Widget, WidgetApp};
use openapp_widgets::{container, ToastQueue};
use std::sync::Arc;

struct EmptyHost {
    focusable: bool,
}
impl Renderable for EmptyHost {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyHost {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn is_focusable(&self) -> bool {
        self.focusable
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Percent(1.0))
            .with_height(openapp_widget::Dimension::Percent(1.0))
    }
}

pub struct ToastFixture {
    pub queue: ToastQueue,
    pub app: WidgetApp,
    size: Size,
    host_focus_requested: bool,
}
impl ToastFixture {
    pub fn new(queue: ToastQueue, viewport: Rect, theme: &Theme) -> Self {
        Self::with_host_states(queue, viewport, theme, 0)
    }
    pub fn with_host_states(
        queue: ToastQueue,
        viewport: Rect,
        theme: &Theme,
        bits: openapp_widget::PseudoBits,
    ) -> Self {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        assert_eq!(
            viewport.origin,
            Point::ZERO,
            "mounted window fixtures have window-origin viewports"
        );
        let host_focus_requested = bits & openapp_widget::pseudo::FOCUS != 0;
        let app = WidgetApp::new(move || {
            WidgetApp::root(EmptyHost {
                focusable: host_focus_requested,
            })
        });
        let theme = app
            .runtime(WindowId::MAIN)
            .unwrap()
            .scope_run(|| Signal::new(theme.clone()));
        let presenter = queue.clone();
        let size = viewport.size;
        let mut app = {
            let detached_app = app.theme(theme);
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(
                receiving_window,
                OverlayOrigin::Window,
                move || -> Box<dyn Widget> {
                    if bits == 0 {
                        return Box::new(presenter);
                    }
                    // Disabled uses a real ancestor; host pointer/focus inputs use
                    // production dispatch and never become a pill's state.
                    // None of those host inputs is copied onto a pill.
                    Box::new(
                        container()
                            .width(size.width)
                            .height(size.height)
                            .disabled(bits & openapp_widget::pseudo::DISABLED != 0)
                            .body(presenter),
                    )
                },
            )
        };
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        runtime.layout(size); // Geometry only: no hidden paint or animation advance.
        let root = runtime.root().unwrap();
        let committed = runtime
            .bounds_snapshot_for_test()
            .into_iter()
            .find(|(id, _)| *id == root)
            .expect("full-window fixture root is committed")
            .1;
        assert_eq!(
            (committed.origin.x, committed.origin.y, committed.size),
            (viewport.origin.x, viewport.origin.y, viewport.size),
            "fixture root must be the requested full viewport"
        );
        // Route through the App so native pointer presence is published, and
        // observe the actual owner.
        let host_point = Point::new(5.0, 5.0);
        let pointer_owner = runtime.hit_chain(host_point).first().map(|hit| hit.widget);
        let window = app.primary_window();
        if bits & openapp_widget::pseudo::HOVER != 0 {
            let owner =
                pointer_owner.expect("unrelated host region must have a real hit recipient");
            app.on_event(
                window,
                &openapp_platform::input_recipe::MouseMove {
                    pos: host_point,
                    modifiers: openapp_platform::Modifiers::default(),
                }
                .build(),
            );
            assert_ne!(
                app.runtime(window)
                    .unwrap()
                    .arena()
                    .pseudo_state_bits(owner)
                    & openapp_widget::pseudo::HOVER,
                0,
                "the actual unobscured input recipient must receive hover"
            );
        }
        if bits & openapp_widget::pseudo::PRESSED != 0 {
            let owner =
                pointer_owner.expect("unrelated host region must have a real hit recipient");
            app.on_event(
                window,
                &openapp_platform::input_recipe::MouseDown {
                    pos: host_point,
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            assert_ne!(
                app.runtime(window)
                    .unwrap()
                    .arena()
                    .pseudo_state_bits(owner)
                    & openapp_widget::pseudo::ACTIVE,
                0,
                "a held pointer must activate its actual recipient"
            );
        }
        if host_focus_requested {
            app.runtime_mut(window).unwrap().set_focus(Some(root));
        }
        Self {
            queue,
            app,
            size,
            host_focus_requested,
        }
    }
    pub fn runtime(&self) -> &Runtime {
        self.app.runtime(WindowId::MAIN).unwrap()
    }
    pub fn runtime_mut(&mut self) -> &mut Runtime {
        self.app.runtime_mut(WindowId::MAIN).unwrap()
    }
    pub fn direction(&mut self, direction: LayoutDirection) {
        self.app.set_layout_direction(WindowId::MAIN, direction);
    }
    fn assert_requested_host_focus(&self) {
        if !self.host_focus_requested {
            return;
        }
        let runtime = self.runtime();
        let root = runtime.root().expect("focus fixture has its host root");
        assert_eq!(
            runtime.focus().focused().map(|handle| handle.id()),
            Some(root),
            "requested host focus must have a real FocusManager owner"
        );
        let arena = runtime.arena();
        assert_ne!(
            arena.pseudo_state_bits(root) & openapp_widget::pseudo::FOCUS,
            0,
            "focused host must carry FOCUS through the measured draw"
        );
        let pills = self.pill_ids();
        assert!(
            !pills.is_empty(),
            "focus comparison requires actual mounted Toast pills"
        );
        for pill in pills {
            assert_eq!(
                arena.pseudo_state_bits(pill) & openapp_widget::pseudo::FOCUS,
                0,
                "an unrelated host's focus must not become pill focus"
            );
        }
    }
    pub fn draw(&mut self, painter: &mut dyn Painter) {
        self.assert_requested_host_focus();
        self.app.draw(
            WindowId::MAIN,
            &mut FreshTarget { inner: painter },
            self.size,
        );
        self.assert_requested_host_focus();
    }
    pub fn frame(&mut self) {
        self.draw(&mut MockPainter::new());
    }
    pub fn dispatch(&mut self, event: &UiEvent) -> EventResult {
        self.app.on_event(self.app.primary_window(), event)
    }
    pub fn press(&mut self, pos: Point) -> bool {
        self.dispatch(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        ) != EventResult::Ignored
    }
    pub fn key(
        &mut self,
        key: openapp_platform::Key,
        modifiers: openapp_platform::Modifiers,
        repeat: bool,
    ) -> bool {
        self.dispatch(
            &openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat,
            }
            .build(),
        ) != EventResult::Ignored
    }
    pub fn hover(&mut self, pos: Point) {
        self.dispatch(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
    }
    pub fn advance_animation(&mut self, delta: std::time::Duration) {
        let _ = self.runtime_mut().advance_animations(delta);
    }
    pub fn pill_ids(&self) -> Vec<WidgetId> {
        let runtime = self.runtime();
        let arena = runtime.arena();
        let queue_id = runtime
            .bounds_snapshot_for_test()
            .into_iter()
            .map(|(id, _)| id)
            .find(|id| {
                arena
                    .get(*id)
                    .is_some_and(|widget| widget.type_name() == "ToastQueue")
            })
            .expect("ordinary queue root is mounted");
        let mut rows = Vec::new();
        arena.get(queue_id).unwrap().children(&mut rows);
        rows.into_iter()
            .flat_map(|row| {
                let mut children = Vec::new();
                arena
                    .get(row)
                    .expect("retained keyed row")
                    .children(&mut children);
                assert_eq!(children.len(), 1, "one ordinary pill per row");
                children
            })
            .collect()
    }
    pub fn nodes(&self) -> Vec<openapp_widget::AccessibilityNode> {
        let arena = self.runtime().arena();
        self.pill_ids()
            .into_iter()
            .map(|id| {
                arena
                    .get(id)
                    .unwrap()
                    .accessibility()
                    .expect("ordinary pill AX")
            })
            .collect()
    }
}

impl std::ops::Deref for ToastFixture {
    type Target = ToastQueue;
    fn deref(&self) -> &Self::Target {
        &self.queue
    }
}

// A new caller-cleared sampling raster retains no previous frame. Report that
// existing Painter capability so Runtime neither idle-skips nor clears its
// WHITE/GRAY fixture backdrop to a different window theme. Every actual draw,
// layer, transform, clip and backend escape hatch still reaches the real painter.
struct FreshTarget<'a> {
    inner: &'a mut dyn Painter,
}
impl openapp_paint::PainterSealForTest for FreshTarget<'_> {}
impl Painter for FreshTarget<'_> {
    fn save(&mut self) {
        self.inner.save();
    }
    fn restore(&mut self) {
        self.inner.restore();
    }
    fn translate(&mut self, x: f32, y: f32) {
        self.inner.translate(x, y);
    }
    fn scale(&mut self, x: f32, y: f32) {
        self.inner.scale(x, y);
    }
    fn rotate(&mut self, r: f32) {
        self.inner.rotate(r);
    }
    fn concat(&mut self, a: Affine) {
        self.inner.concat(a);
    }
    fn clip_rect(&mut self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        self.inner.clip_rect(r);
    }
    fn clip_rrect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
    ) {
        self.inner.clip_rrect(r, radius);
    }
    fn fill_rect(&mut self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>, p: &Paint) {
        self.inner.fill_rect(r, p);
    }
    fn fill_rrect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        p: &Paint,
    ) {
        self.inner.fill_rrect(r, radius, p);
    }
    fn stroke_rect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        p: &Paint,
        s: &Stroke,
    ) {
        self.inner.stroke_rect(r, p, s);
    }
    fn stroke_rrect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        p: &Paint,
        s: &Stroke,
    ) {
        self.inner.stroke_rrect(r, radius, p, s);
    }
    fn fill_path(&mut self, path: &Path, p: &Paint) {
        self.inner.fill_path(path, p);
    }
    fn stroke_path(&mut self, path: &Path, p: &Paint, s: &Stroke) {
        self.inner.stroke_path(path, p, s);
    }
    fn fill_circle(
        &mut self,
        c: openapp_geo::space::Point<openapp_geo::space::Committed>,
        r: f32,
        p: &Paint,
    ) {
        self.inner.fill_circle(c, r, p);
    }
    fn draw_paragraph(
        &mut self,
        p: &dyn Paragraph,
        at: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.inner.draw_paragraph(p, at);
    }
    fn draw_paragraph_cached(
        &mut self,
        p: Arc<dyn Paragraph>,
        at: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.inner.draw_paragraph_cached(p, at);
    }
    fn draw_image(
        &mut self,
        i: &Image,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.inner.draw_image(i, r);
    }
    fn draw_image_cached(
        &mut self,
        k: ImageHash,
        decode: &dyn Fn() -> Result<Image, ImageDecodeError>,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.inner.draw_image_cached(k, decode, r);
    }
    fn push_layer(&mut self, alpha: f32) {
        self.inner.push_layer(alpha);
    }
    fn pop_layer(&mut self) {
        self.inner.pop_layer();
    }
    fn draw_shadow(&mut self, p: &Path, s: &Shadow) {
        self.inner.draw_shadow(p, s);
    }

    fn fill_rect_effect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        p: &EffectParams,
    ) {
        self.inner.fill_rect_effect(r, p);
    }
    fn glyph_count_since_frame_start(&self) -> u32 {
        self.inner.glyph_count_since_frame_start()
    }
    fn fill_pixel_count_since_frame_start(&self) -> u64 {
        self.inner.fill_pixel_count_since_frame_start()
    }
    fn clear_active_clip(&mut self, c: Color) {
        self.inner.clear_active_clip(c);
    }
    fn clip_to_damage_rects(&mut self, r: &[Rect]) {
        self.inner.clip_to_damage_rects(r);
    }
    fn target_retains_content(&self) -> bool {
        false
    }
}

/// Capture the production frame publisher through its real adapter boundary.
/// No synthetic overlay nodes, allocator, manual dirty replay or post-tick drain.
pub struct AxDriver {
    pub app: WidgetApp,
    adapter: openapp_widget::test_support::MockAccessKitAdapter,
    size: Size,
}
impl AxDriver {
    pub fn new(mut app: WidgetApp, size: Size) -> Self {
        let adapter = openapp_widget::test_support::MockAccessKitAdapter::new();
        app.runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_adapter_handle(adapter.clone().into_adapter_handle());
        Self { app, adapter, size }
    }
    fn publish_frame(
        &mut self,
        demand: openapp_widget::adapter_handle::AdapterDemand,
    ) -> accesskit::TreeUpdate {
        self.adapter.set_demand(demand);
        self.adapter.clear_recorded_updates();
        self.app
            .draw(WindowId::MAIN, &mut MockPainter::new(), self.size);
        let runtime = self.app.runtime(WindowId::MAIN).unwrap();
        let root = runtime.root().expect("real main root");
        let root_bounds = runtime
            .bounds_snapshot_for_test()
            .into_iter()
            .find(|(id, _)| *id == root)
            .expect("committed main root")
            .1;
        assert_eq!(
            root_bounds,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::ZERO,
                size: self.size
            },
            "AX fixture viewport premise"
        );
        let mut updates = self.adapter.recorded_updates();
        assert_eq!(
            updates.len(),
            1,
            "exactly one production adapter update per requested frame"
        );
        updates.pop().unwrap()
    }
    pub fn activate(&mut self) -> accesskit::TreeUpdate {
        self.publish_frame(openapp_widget::adapter_handle::AdapterDemand::FullTree)
    }
    pub fn incremental(&mut self) -> accesskit::TreeUpdate {
        self.publish_frame(openapp_widget::adapter_handle::AdapterDemand::Incremental)
    }
    pub fn snapshot(&self) -> accesskit::TreeUpdate {
        self.app
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit()
    }
    pub fn widget_id(&self, label: &str) -> WidgetId {
        self.app
            .runtime(WindowId::MAIN)
            .unwrap()
            .ax_hits()
            .into_iter()
            .find(|hit| hit.announced_label.as_deref() == Some(label))
            .and_then(|hit| hit.widget_id())
            .expect("label belongs to a real arena widget")
    }
}

/// Compare an accumulated live consumer with an independently rebuilt full tree.
pub fn assert_consumer_parity(
    consumer: &openapp_widgets_testkit::consumer_apply::ConsumerHarness,
    snapshot: accesskit::TreeUpdate,
) {
    let ids: Vec<_> = snapshot.nodes.iter().map(|(id, _)| *id).collect();
    assert!(
        !ids.is_empty(),
        "full reference must include the actual window tree"
    );
    let fresh = openapp_widgets_testkit::consumer_apply::ConsumerHarness::seed(snapshot);
    for id in ids {
        assert!(
            consumer.has_node(id),
            "current node {id:?} must be resident"
        );
        assert_eq!(
            consumer.label_of(id),
            fresh.label_of(id),
            "label parity for {id:?}"
        );
        assert_eq!(
            consumer.child_ids_of(id),
            fresh.child_ids_of(id),
            "children parity for {id:?}"
        );
        assert_eq!(
            consumer.bounding_box_of(id),
            fresh.bounding_box_of(id),
            "bounds parity for {id:?}"
        );
    }
}
