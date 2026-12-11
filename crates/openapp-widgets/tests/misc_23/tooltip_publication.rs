//! Tooltip publication through the real detached-widget mount, physical hover
//! selection, the ordinary timer registry and the ordinary node AX projection.
use openapp_geo::{Insets, Point, Size, WidgetId};
use openapp_platform::{App, Modifiers, PointerFacts, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{OverlayOrigin, Runtime, Styled, Widget, WidgetApp};
use openapp_widgets::{Button, TooltipOverlay};
use openapp_widgets_testkit::on_main;
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

const VIEW: Size = Size {
    width: 240.,
    height: 100.,
};
struct Clock(openapp_platform::clock_scope::ClockOwner);
impl Clock {
    fn at(now: Instant) -> Self {
        let owner = openapp_platform::clock_scope::ClockOwner::new();
        owner.set(now);
        Self(owner)
    }
    fn set(&self, now: Instant) {
        self.0.set(now);
    }
}

fn app_with(
    build: impl FnOnce() -> openapp_widget::build_arena::Child,
    delay: Duration,
) -> WidgetApp {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut app = {
        let detached_app = WidgetApp::new_once(build);
        let receiving_window = detached_app.primary_window();
        detached_app.with_detached(receiving_window, OverlayOrigin::Window, move || {
            let mut tooltip = TooltipOverlay::new();
            tooltip.set_delay(delay);
            tooltip
        })
    };
    runtime(&mut app).layout(VIEW); // Geometry only; no widget paint or warmup frame.
    app
}
fn fixture() -> WidgetApp {
    app_with(
        || WidgetApp::root(Button::new("Save").tooltip("Save changes")),
        Duration::ZERO,
    )
}
fn presenter() -> (WidgetApp, Instant, Clock) {
    let now = Instant::now();
    let clock = Clock::at(now);
    let mut app = app_with(
        || WidgetApp::root(Button::new("First").tooltip("first")),
        Duration::from_millis(500),
    );
    hover(runtime(&mut app));
    (app, now, clock)
}
fn runtime(app: &mut WidgetApp) -> &mut Runtime {
    app.runtime_mut(WindowId::MAIN).unwrap()
}
fn read_runtime(app: &WidgetApp) -> &Runtime {
    app.runtime(WindowId::MAIN).unwrap()
}
fn hover(runtime: &mut Runtime) {
    {
        let __w606_input_0 = &mut *runtime;
        let __w606_input_1 = Point::new(10., 10.);
        let runtime: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;

        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        runtime.flush_signals();
    };
}

fn nodes(app: &mut WidgetApp) -> Vec<openapp_widget::AccessibilityNode> {
    runtime(app).layout(VIEW); // Settle HIDDEN/geometry through the ordinary layout path, without paint.
    read_runtime(app)
        .ax_hits()
        .into_iter()
        .map(|hit| hit.node)
        .filter(|node| {
            node.role == openapp_a11y::AxRole::Generic
                && node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite)
        })
        .collect()
}
fn deadline(app: &WidgetApp, now: Instant) -> Option<Instant> {
    let (fired, next) = read_runtime(app).advance_intervals_at(now);
    assert!(!fired, "deadline observation must precede the due tick");
    next
}
fn replace_button(app: &mut WidgetApp, text: Option<&str>) -> WidgetId {
    let rt = runtime(app);
    let button = rt.scope_run(|| {
        let button = Button::new("Replacement");
        if let Some(text) = text {
            button.tooltip(text)
        } else {
            button
        }
    });
    let root = rt.insert_dyn_scoped(Box::new(button)).0;
    rt.set_root(root);
    rt.layout(VIEW);
    root
}
#[test]
fn tooltip_is_published_without_button_paint() {
    on_main(|| {
        let mut app = fixture();
        hover(runtime(&mut app));
        assert_eq!(nodes(&mut app)[0].name.as_deref(), Some("Save changes"));
    });
}
#[test]
fn pointer_leave_clears_published_tooltip_without_paint() {
    on_main(|| {
        let mut app = fixture();
        hover(runtime(&mut app));
        assert_eq!(nodes(&mut app).len(), 1);
        runtime(&mut app).dispatch_event(&UiEvent::MouseLeave);
        assert!(nodes(&mut app).is_empty());
    });
}
#[test]
fn resolved_target_arms_one_exact_deadline() {
    on_main(|| {
        let (app, t, _clock) = presenter();
        assert_eq!(deadline(&app, t), Some(t + Duration::from_millis(500)));
        assert_eq!(read_runtime(&app).interval_registry_len_for_test(), 1);
    });
}
#[test]
fn deadline_expires_once() {
    on_main(|| {
        let (mut app, t, _clock) = presenter();
        assert!(
            read_runtime(&app)
                .advance_intervals_at(t + Duration::from_millis(500))
                .0
        );
        assert!(deadline(&app, t + Duration::from_millis(500)).is_none());
        assert_eq!(nodes(&mut app).len(), 1);
    });
}
#[test]
fn same_target_refresh_keeps_deadline() {
    on_main(|| {
        let (mut app, t, clock) = presenter();
        clock.set(t + Duration::from_millis(200));
        hover(runtime(&mut app));
        assert_eq!(
            deadline(&app, t + Duration::from_millis(200)),
            Some(t + Duration::from_millis(500))
        );
    });
}
#[test]
fn moving_same_target_keeps_dwell() {
    on_main(|| {
        let t = Instant::now();
        let clock = Clock::at(t);
        let padding = Signal::new(Insets::ZERO);
        let bind = padding.clone();
        let mut app = app_with(
            move || {
                WidgetApp::root(
                    openapp_widgets::container()
                        .padding(bind)
                        .body(Button::new("First").tooltip("first")),
                )
            },
            Duration::from_millis(500),
        );
        hover(runtime(&mut app));
        let owner = read_runtime(&app)
            .ax_hits()
            .into_iter()
            .find(|hit| hit.node.name.as_deref() == Some("First"))
            .unwrap()
            .widget_id()
            .unwrap();
        let before = read_runtime(&app)
            .bounds_snapshot_for_test()
            .into_iter()
            .find(|(id, _)| *id == owner)
            .unwrap()
            .1;
        clock.set(t + Duration::from_millis(200));
        // Retain the pointer inside the owner throughout the geometry move;
        // leaving and reentering would correctly start a fresh dwell.
        padding.set(Insets {
            left: 5.,
            ..Insets::ZERO
        });
        runtime(&mut app).flush_signals();
        runtime(&mut app).layout(VIEW);
        let after = read_runtime(&app)
            .bounds_snapshot_for_test()
            .into_iter()
            .find(|(id, _)| *id == owner)
            .unwrap()
            .1;
        assert!(
            after.origin.x > before.origin.x,
            "same mounted owner must actually move"
        );
        {
            let __w606_input_0 = runtime(&mut app);
            let __w606_input_1 = Point::new(after.origin.x + 10., after.origin.y + 10.);
            let runtime: &mut Runtime = __w606_input_0;
            let pos: Point = __w606_input_1;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            runtime.flush_signals();
        };
        assert_eq!(
            deadline(&app, t + Duration::from_millis(200)),
            Some(t + Duration::from_millis(500))
        );
        read_runtime(&app).advance_intervals_at(t + Duration::from_millis(500));
        assert_eq!(nodes(&mut app).len(), 1);
    });
}
#[test]
fn new_owner_restarts_dwell() {
    on_main(|| {
        let (mut app, t, clock) = presenter();
        let first = read_runtime(&app).root().unwrap();
        clock.set(t + Duration::from_millis(200));
        let second = replace_button(&mut app, Some("first"));
        assert_ne!(first, second);
        hover(runtime(&mut app));
        assert_eq!(
            deadline(&app, t + Duration::from_millis(200)),
            Some(t + Duration::from_millis(700))
        );
        read_runtime(&app).advance_intervals_at(t + Duration::from_millis(500));
        assert!(nodes(&mut app).is_empty());
    });
}
// w4-07: changed_text_restarts_dwell and
// colliding_owner_in_another_window_restarts_dwell moved to the private
// Tooltip identity tests: public tooltip metadata is immutable after mount,
// and an ordinary mounted presenter follows exactly one receiving runtime.
#[test]
fn removal_cancels_deadline_and_visible_state() {
    on_main(|| {
        let (mut app, t, clock) = presenter();
        read_runtime(&app).advance_intervals_at(t + Duration::from_secs(1));
        clock.set(t + Duration::from_secs(1));
        runtime(&mut app).dispatch_event(&UiEvent::MouseLeave);
        runtime(&mut app).flush_signals();
        assert!(deadline(&app, t + Duration::from_secs(1)).is_none());
        assert!(nodes(&mut app).is_empty());
    });
}
#[test]
fn reentry_after_removal_gets_a_fresh_dwell() {
    on_main(|| {
        let (mut app, t, clock) = presenter();
        clock.set(t + Duration::from_millis(200));
        runtime(&mut app).dispatch_event(&UiEvent::MouseLeave);
        clock.set(t + Duration::from_millis(300));
        hover(runtime(&mut app));
        assert_eq!(
            deadline(&app, t + Duration::from_millis(300)),
            Some(t + Duration::from_millis(800))
        );
    });
}
#[test]
fn empty_text_cancels_a_previous_target() {
    on_main(|| {
        let (mut app, t, _clock) = presenter();
        replace_button(&mut app, Some(""));
        hover(runtime(&mut app));
        assert!(deadline(&app, t).is_none());
        read_runtime(&app).advance_intervals_at(t + Duration::from_secs(1));
        assert!(nodes(&mut app).is_empty());
    });
}
#[test]
fn no_target_never_schedules_a_deadline() {
    on_main(|| {
        let mut app = app_with(
            || WidgetApp::root(Button::new("Plain")),
            Duration::from_millis(500),
        );
        assert!(deadline(&app, Instant::now()).is_none());
        assert!(nodes(&mut app).is_empty());
    });
}
#[test]
fn zero_delay_is_visible_without_an_extra_tick() {
    on_main(|| {
        let mut app = fixture();
        hover(runtime(&mut app));
        assert_eq!(nodes(&mut app).len(), 1);
        assert!(deadline(&app, Instant::now()).is_none());
    });
}
#[test]
fn raw_hover_cannot_override_the_framework_target() {
    on_main(|| {
        let mut app = fixture();
        app.pointer_facts_changed(
            WindowId::MAIN,
            PointerFacts::default()
                .with_position(Some(Point::new(10., 10.)))
                .with_present(true)
                .with_authority(true)
                .with_generation(1),
        );
        hover(runtime(&mut app));
        assert_eq!(nodes(&mut app)[0].name.as_deref(), Some("Save changes"));
        // The removed Overlay::set_hover hook has no replacement. A synthetic
        // move at a different coordinate cannot replace native physical facts.
        {
            let __w606_input_0 = runtime(&mut app);
            let __w606_input_1 = Point::new(1000., 1000.);
            let runtime: &mut Runtime = __w606_input_0;
            let pos: Point = __w606_input_1;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            runtime.flush_signals();
        };
        assert_eq!(nodes(&mut app).len(), 1);
        assert_eq!(nodes(&mut app)[0].name.as_deref(), Some("Save changes"));
    });
}
#[test]
fn repeatedly_publishing_one_owner_never_multiplies_visible_nodes() {
    on_main(|| {
        let (mut app, t, _clock) = presenter();
        for i in 0..1000 {
            {
                let __w606_input_0 = runtime(&mut app);
                let __w606_input_1 = Point::new(5. + (i % 5) as f32, 10.);
                let runtime: &mut Runtime = __w606_input_0;
                let pos: Point = __w606_input_1;

                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                runtime.flush_signals();
            };
        }
        read_runtime(&app).advance_intervals_at(t + Duration::from_secs(1));
        assert_eq!(nodes(&mut app).len(), 1);
    });
}
#[test]
fn empty_button_has_no_published_tooltip() {
    on_main(|| {
        let mut app = app_with(
            || WidgetApp::root(Button::new("Empty").tooltip("")),
            Duration::ZERO,
        );
        hover(runtime(&mut app));
        assert!(nodes(&mut app).is_empty());
    });
}
#[test]
fn removed_mounted_owner_cannot_publish_from_stale_bounds() {
    on_main(|| {
        let mut app = fixture();
        hover(runtime(&mut app));
        assert_eq!(nodes(&mut app).len(), 1);
        let owner = read_runtime(&app).root().unwrap();
        drop(runtime(&mut app).arena_mut().remove(owner));
        hover(runtime(&mut app));
        assert!(nodes(&mut app).is_empty());
    });
}
#[test]
fn replacing_root_cannot_keep_the_previous_tooltip() {
    on_main(|| {
        let mut app = fixture();
        hover(runtime(&mut app));
        replace_button(&mut app, None);
        hover(runtime(&mut app));
        assert!(nodes(&mut app).is_empty());
    });
}
struct Tagged {
    inner: openapp_widgets::Container,
    text: &'static str,
    reads: std::rc::Rc<std::cell::Cell<usize>>,
}
impl openapp_widget::Renderable for Tagged {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Tagged {
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.reads.set(self.reads.get() + 1);
        mount.tooltip(self.text);
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        self.inner.children(out);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.inner.register_children(arena);
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.inner.forget_child(id);
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.inner.layout_style()
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.inner.taffy_style_contribution()
    }
}
fn nested(child_text: Option<&str>) -> (WidgetApp, Rc<Cell<usize>>) {
    let reads = Rc::new(Cell::new(0));
    let parent_reads = reads.clone();
    let app = app_with(
        move || {
            let child = Button::new("Child");
            let child = if let Some(text) = child_text {
                child.tooltip(text)
            } else {
                child
            };
            WidgetApp::root(Tagged {
                inner: openapp_widgets::container().body(child),
                text: "parent",
                reads: parent_reads,
            })
        },
        Duration::ZERO,
    );
    (app, reads)
}
#[test]
fn child_tooltip_wins_over_ancestor_metadata() {
    on_main(|| {
        let (mut app, _) = nested(Some("child"));
        hover(runtime(&mut app));
        assert_eq!(nodes(&mut app)[0].name.as_deref(), Some("child"));
    });
}
#[test]
fn ancestor_tooltip_applies_over_child_without_metadata() {
    on_main(|| {
        let (mut app, _) = nested(None);
        hover(runtime(&mut app));
        assert_eq!(nodes(&mut app)[0].name.as_deref(), Some("parent"));
    });
}
#[test]
fn empty_child_tooltip_does_not_mask_ancestor_metadata() {
    on_main(|| {
        let (mut app, _) = nested(Some(""));
        hover(runtime(&mut app));
        assert_eq!(nodes(&mut app)[0].name.as_deref(), Some("parent"));
    });
}
#[test]
fn custom_widget_metadata_is_read_once_at_mount() {
    on_main(|| {
        let (mut app, reads) = nested(None);
        assert_eq!(reads.get(), 1);
        for _ in 0..20 {
            hover(runtime(&mut app));
        }
        assert_eq!(reads.get(), 1);
    });
}
#[test]
fn an_overlapping_plain_widget_blocks_tooltip_below_it() {
    on_main(|| {
        let mut app = app_with(
            || {
                WidgetApp::root(
                    openapp_widgets::stack()
                        .child(Button::new("Back").tooltip("hidden"))
                        .child(Button::new("Front")),
                )
            },
            Duration::ZERO,
        );
        hover(runtime(&mut app));
        assert!(nodes(&mut app).is_empty());
    });
}
#[test]
fn pending_drop_owner_stops_publishing_before_arena_teardown() {
    on_main(|| {
        let mut app = fixture();
        hover(runtime(&mut app));
        let root = read_runtime(&app).root().unwrap();
        runtime(&mut app).remove_widget(root);
        hover(runtime(&mut app));
        assert!(nodes(&mut app).is_empty());
    });
}
struct Blocker;
impl openapp_widget::Renderable for Blocker {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Blocker {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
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
#[test]
fn topmost_overlay_blocks_the_widget_tooltip() {
    on_main(|| {
        let mut app = fixture();
        hover(runtime(&mut app));
        assert_eq!(nodes(&mut app).len(), 1);
        app = {
            let detached_app = app;
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, || Blocker)
        };
        runtime(&mut app).layout(VIEW);
        hover(runtime(&mut app));
        assert!(nodes(&mut app).is_empty());
    });
}
