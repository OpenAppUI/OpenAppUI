//! Ordinary mounted widget fixture for tooltip output contracts. The scene owns
//! only declared target geometry/metadata; Runtime owns target selection,
//! timers, detached mounting, rendering and accessibility.
#![allow(dead_code)]
use openapp_geo::{Point, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_platform::{Modifiers, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{ChildList, OverlayOrigin, PaintCtx, Renderable, Runtime, Widget, WidgetApp};
use openapp_widgets::TooltipOverlay;
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

struct Target {
    rect: Rect,
    text: String,
}
impl Renderable for Target {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Target {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.rect.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "TooltipFixtureTarget"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.tooltip(openapp_widget::MaybeSignal::value(self.text.to_string()));
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(self.rect.size.width))
            .with_height(openapp_widget::Dimension::Px(self.rect.size.height))
    }
}
struct Scene {
    children: ChildList,
    rects: Signal<Vec<Rect>>,
}
impl Renderable for Scene {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Scene {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.children.realize(arena);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend_from_slice(self.children.ids());
    }
    fn forget_child(&mut self, id: WidgetId) {
        if let Some(index) = self.children.forget(id) {
            self.rects.update(|rects| {
                rects.remove(index);
            });
        }
    }
    fn layout_style_resolved(
        &self,
        _: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        let _ = self.rects.get();
        self.layout_style()
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().hit_self(false)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let rects = self.rects.get();
        Some(
            openapp_widget::StructuralPlacement::new(
                self.children
                    .ids()
                    .iter()
                    .copied()
                    .zip(&rects)
                    .map(|(id, rect)| openapp_widget::StructuralChildPlacement::new(id, *rect))
                    .collect(),
            )
            .with_own_size(size),
        )
    }
}

pub struct MountedTooltipFixture {
    pub app: WidgetApp,
    pub handle: TooltipOverlay,
    viewport: Size,
    clock: openapp_platform::clock_scope::ClockOwner,
    rects: Signal<Vec<Rect>>,
    presence: Vec<Option<Signal<bool>>>,
}
impl MountedTooltipFixture {
    pub fn new(viewport: Size, delay: Duration, targets: Vec<(Rect, &str)>) -> Self {
        Self::build(
            viewport,
            delay,
            targets
                .into_iter()
                .map(|(r, text)| (r, text, None))
                .collect(),
        )
    }
    /// Real `show` children for lifecycle fixtures. The bool controls whether
    /// the ordinary target widget is mounted; it never publishes a hover target.
    pub fn with_presence(
        viewport: Size,
        delay: Duration,
        targets: Vec<(Rect, &str, bool)>,
    ) -> Self {
        Self::build(
            viewport,
            delay,
            targets
                .into_iter()
                .map(|(r, text, live)| (r, text, Some(live)))
                .collect(),
        )
    }
    fn build(viewport: Size, delay: Duration, targets: Vec<(Rect, &str, Option<bool>)>) -> Self {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let clock = openapp_platform::clock_scope::ClockOwner::new();
        let targets: Vec<_> = targets
            .into_iter()
            .map(|(rect, text, live)| (rect, text.to_owned(), live))
            .collect();
        let expected: Vec<_> = targets.iter().map(|(rect, _, _)| *rect).collect();
        let initial_rects = expected.clone();
        let observer = Rc::new(RefCell::new(None));
        let output = observer.clone();
        let scene_controls = Rc::new(RefCell::new(None));
        let controls = scene_controls.clone();
        let mut app = {
            let detached_app = WidgetApp::new_once(move || {
                let rects = Signal::new(initial_rects);
                let mut presence = Vec::new();
                let mut children = ChildList::new();
                for (rect, text, live) in targets {
                    if let Some(live) = live {
                        let present = Signal::new(live);
                        let tracked = present.clone();
                        children.push(openapp_widget::show(
                            move || tracked.get(),
                            move || Target {
                                rect,
                                text: text.clone(),
                            },
                        ));
                        presence.push(Some(present));
                    } else {
                        children.push(Target { rect, text });
                        presence.push(None);
                    }
                }
                *controls.borrow_mut() = Some((rects.clone(), presence));
                WidgetApp::root(Scene { children, rects })
            });
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, move || {
                let mut tooltip = TooltipOverlay::new();
                tooltip.set_delay(delay);
                *output.borrow_mut() = Some(tooltip.clone());
                tooltip
            })
        };
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        runtime.layout(viewport); // No hidden paint or settling frame.
        let actual: Vec<_> = {
            let arena = runtime.arena();
            let root = runtime.root().unwrap();
            let mut ids = Vec::new();
            arena.get(root).unwrap().children(&mut ids);
            let bounds = runtime.bounds_snapshot_for_test();
            ids.into_iter()
                .map(|id| bounds.iter().find(|(key, _)| *key == id).unwrap().1)
                .collect()
        };
        // This fixture root is at the native origin and has identity mapping.
        let actual: Vec<_> = actual
            .iter()
            .map(|r| (r.origin.x, r.origin.y, r.size))
            .collect();
        let expected: Vec<_> = expected
            .iter()
            .map(|r| (r.origin.x, r.origin.y, r.size))
            .collect();
        assert_eq!(
            actual, expected,
            "real committed target rectangles must match the declared fixture"
        );
        let handle = observer.borrow_mut().take().unwrap();
        let (rects, presence) = scene_controls.borrow_mut().take().unwrap();
        Self {
            app,
            handle,
            viewport,
            clock,
            rects,
            presence,
        }
    }
    pub fn runtime(&mut self) -> &mut Runtime {
        self.app.runtime_mut(WindowId::MAIN).unwrap()
    }
    pub fn move_target(
        &mut self,
        index: usize,
        origin: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) {
        self.rects.update(|rects| rects[index].origin = origin);
        let viewport = self.viewport;
        self.runtime().flush_signals();
        self.runtime().layout(viewport);
    }
    pub fn set_target_present(&mut self, index: usize, present: bool) {
        self.presence[index]
            .as_ref()
            .expect("presence-enabled fixture target")
            .set(present);
        let viewport = self.viewport;
        // Drive the normal reactive-child mount/removal commit. These lifecycle
        // mutations occur before dwell expiry, never as appearance warmup.
        self.runtime().tick(&[], viewport, &mut MockPainter::new());
    }
    pub fn target_ids(&self) -> Vec<WidgetId> {
        self.app
            .runtime(openapp_platform::App::primary_window(&self.app))
            .unwrap()
            .find(openapp_platform::query::Query::type_name(
                "TooltipFixtureTarget",
            ))
    }
    pub fn advance(&mut self, at: Instant) {
        self.clock.set(at);
        self.runtime().advance_intervals_at(at);
    }
    pub fn hover(&mut self, point: Option<Point>) {
        let event = point.map_or(UiEvent::MouseLeave, |pos| {
            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        self.runtime().dispatch_event(&event);
        self.runtime().flush_signals();
    }
    pub fn paint_ops(&mut self) -> Vec<PaintCall> {
        let viewport = self.viewport;
        self.runtime().layout(viewport); // Current geometry before this measured paint; no paint warmup.
        let mut painter = MockPainter::new();
        self.runtime().paint(&mut painter);
        painter.calls
    }
    pub fn native_paragraph_origins(
        &mut self,
    ) -> Vec<openapp_geo::space::Point<openapp_geo::space::Window>> {
        let viewport = self.viewport;
        self.runtime().layout(viewport);
        let mut painter = native_paint_recorder::NativePaintRecorder::new();
        self.runtime().paint(&mut painter);
        painter.paragraphs
    }
    pub fn nodes(&mut self) -> Vec<openapp_widget::AccessibilityNode> {
        let viewport = self.viewport;
        self.runtime().layout(viewport);
        self.runtime()
            .ax_hits()
            .into_iter()
            .map(|hit| hit.node)
            .filter(|node| {
                node.role == openapp_widget::AxRole::Generic
                    && node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite)
            })
            .collect()
    }
}

#[path = "native_paint_recorder.rs"]
pub(crate) mod native_paint_recorder;
