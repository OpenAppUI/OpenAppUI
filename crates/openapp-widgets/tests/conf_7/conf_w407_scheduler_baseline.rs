//! w4-07 scheduler policy after the measured old-path boundaries in
//! reports/w4-07-scheduler-boundary.md. Ordinary presenters now use the same
//! mount-owned timer registry; absolute supplied clocks remain authoritative.
#![forbid(unsafe_code)]
use crate::common::{on_main, MockPainter};
use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, WindowId};
use openapp_widget::{timeout, PaintCtx, Renderable, Runtime, Widget, WidgetApp};
use openapp_widgets::{Toast, ToastQueue, TooltipOverlay};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};
const VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};
const TTL: Duration = Duration::from_secs(4);
struct ClockOverride(openapp_platform::clock_scope::ClockOwner);
impl ClockOverride {
    fn at(now: Instant) -> Self {
        let owner = openapp_platform::clock_scope::ClockOwner::new();
        owner.set(now);
        Self(owner)
    }
    fn set(&self, now: Instant) {
        self.0.set(now);
    }
}

struct Host;
impl Renderable for Host {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Host {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(VIEW))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "SchedulerBaselineHost"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.tooltip(openapp_widget::MaybeSignal::value(
            "deadline control".to_owned(),
        ));
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Percent(1.0))
            .with_height(openapp_widget::Dimension::Percent(1.0))
    }
}
fn mounted(tooltip_delay: Option<Duration>) -> (WidgetApp, ToastQueue) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_widget::animation::set_reduce_motion_for_test(false);
    let queue = ToastQueue::new();
    let presenter = queue.clone();
    let mut app = {
        let detached_app = WidgetApp::new(|| WidgetApp::root(Host));
        let receiving_window = detached_app.primary_window();
        detached_app.with_detached(
            receiving_window,
            openapp_widget::OverlayOrigin::Window,
            move || presenter,
        )
    };
    if let Some(delay) = tooltip_delay {
        app = {
            let detached_app = app;
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(
                receiving_window,
                openapp_widget::OverlayOrigin::Window,
                move || {
                    let mut tooltip = TooltipOverlay::new();
                    tooltip.set_delay(delay);
                    tooltip
                },
            )
        };
    }
    app.runtime_mut(WindowId::MAIN)
        .unwrap()
        .tick(&[], VIEW, &mut MockPainter::new());
    (app, queue)
}
fn hover(runtime: &mut Runtime) {
    runtime.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(10.0, 10.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    runtime.flush_signals();
}
fn tooltip_count(runtime: &Runtime) -> usize {
    let arena = runtime.arena();
    runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .filter(|(id, _)| {
            arena
                .get(*id)
                .and_then(|widget| widget.accessibility())
                .is_some_and(|node| node.name.as_deref() == Some("deadline control"))
        })
        .count()
}

#[test]
fn mounted_toast_expiry_uses_idle_timer_deadline_without_a_frame() {
    on_main(|| {
        let start = Instant::now();
        let _clock = ClockOverride::at(start);
        let (mut app, queue) = mounted(None);
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        queue.push_at(Toast::info("expires").duration(TTL), start);
        runtime.flush_signals();
        assert_eq!(queue.visible_count(), 1);
        assert_eq!(
            runtime.advance_intervals_at(start),
            (false, Some(start + TTL)),
            "real mount-owned expiry arm"
        );
        assert_eq!(runtime.advance_intervals_at(start + TTL), (true, None));
        assert_eq!(
            queue.visible_count(),
            0,
            "idle timer drive expires the toast without layout or paint"
        );
        assert_eq!(
            runtime.advance_intervals_at(start + TTL),
            (false, None),
            "one-shot consumed exactly once"
        );
    });
}

#[test]
fn paused_explicit_frames_preserve_toast_and_tooltip_deadlines_until_resume() {
    on_main(|| {
        for power in [false, true] {
            let axis = if power { "power" } else { "occlusion" };
            let start = Instant::now();
            let clock = ClockOverride::at(start);
            let (mut app, queue) = mounted(Some(TTL));
            let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
            queue.push_at(Toast::info("paused expiry").duration(TTL), start);
            let fired = Rc::new(Cell::new(0));
            let output = fired.clone();
            let _timer = runtime.scope_run(|| timeout(TTL, move || output.set(output.get() + 1)));
            hover(runtime);
            let due = start + TTL;
            assert_eq!(
                runtime.advance_intervals_at(start),
                (false, Some(due)),
                "{axis}: live deadline premise"
            );
            if power {
                runtime.set_power_paused(true);
            } else {
                runtime.set_occluded(true);
            }
            assert_eq!(runtime.advance_intervals_at(due), (false, None), "{axis}");
            assert_eq!(fired.get(), 0, "{axis}: paused timer callback");
            clock.set(due);
            runtime.tick(&[], VIEW, &mut MockPainter::new());
            assert_eq!(
                queue.visible_count(),
                1,
                "{axis}: explicit frame must not bypass the paused timer registry"
            );
            assert_eq!(
                tooltip_count(runtime),
                0,
                "{axis}: dwell remains unconsumed"
            );
            assert_eq!(fired.get(), 0);
            if power {
                runtime.set_power_paused(false);
            } else {
                runtime.set_occluded(false);
            }
            let tooltip_due = if power {
                // Power pause preserves the physical target and its original arm.
                due
            } else {
                // An explicit occluded frame withdraws physical hover authority.
                // Re-entry is a NEW target lifetime: its dwell starts now, while
                // Toast and the ordinary timeout retain their original arms.
                hover(runtime);
                assert_eq!(
                    tooltip_count(runtime),
                    0,
                    "occlusion: old dwell cannot revive a re-entered target"
                );
                due + TTL
            };
            let remaining = (!power).then_some(tooltip_due);
            assert_eq!(
                runtime.advance_intervals_at(due),
                (true, remaining),
                "{axis}: original independent arms fire on resume"
            );
            assert_eq!(
                queue.visible_count(),
                0,
                "{axis}: overdue toast expires once"
            );
            assert_eq!(
                fired.get(),
                1,
                "{axis}: public relative timeout remains armed"
            );
            runtime.tick(&[], VIEW, &mut MockPainter::new());
            if !power {
                assert_eq!(
                    tooltip_count(runtime),
                    0,
                    "occlusion: new dwell is not yet due"
                );
                assert_eq!(
                    runtime.advance_intervals_at(tooltip_due - Duration::from_nanos(1)),
                    (false, Some(tooltip_due)),
                    "occlusion: re-entry keeps its exact new deadline"
                );
                clock.set(tooltip_due);
                assert_eq!(runtime.advance_intervals_at(tooltip_due), (true, None));
                runtime.tick(&[], VIEW, &mut MockPainter::new());
            }
            assert_eq!(
                tooltip_count(runtime),
                1,
                "{axis}: ordinary tooltip node appears after its due arm"
            );
            assert_eq!(
                runtime.advance_intervals_at(tooltip_due),
                (false, None),
                "{axis}: no duplicate delivery"
            );
            assert_eq!(
                fired.get(),
                1,
                "{axis}: tooltip re-entry must not refire the independent timeout"
            );
        }
    });
}

#[test]
fn supplied_toast_start_and_ambient_relative_timeout_are_different_clock_origins() {
    on_main(|| {
        let ambient = Instant::now();
        let _clock = ClockOverride::at(ambient);
        let (mut app, queue) = mounted(None);
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        let supplied = ambient + Duration::from_secs(3600);
        queue.push_at(Toast::info("supplied start").duration(TTL), supplied);
        runtime.flush_signals();
        let fired = Rc::new(Cell::new(false));
        let output = fired.clone();
        let _timer = runtime.scope_run(|| timeout(TTL, move || output.set(true)));
        assert_eq!(
            runtime.advance_intervals_at(ambient),
            (false, Some(ambient + TTL))
        );
        assert_eq!(
            runtime.advance_intervals_at(ambient + TTL),
            (true, Some(supplied + TTL))
        );
        assert!(fired.get(), "relative timeout uses the ambient clock");
        assert_eq!(
            queue.visible_count(),
            1,
            "earlier ambient instant cannot expire a supplied future start"
        );
        assert_eq!(
            runtime.advance_intervals_at(supplied + TTL - Duration::from_nanos(1)),
            (false, Some(supplied + TTL))
        );
        assert_eq!(
            queue.visible_count(),
            1,
            "absolute deadline is neither rounded nor restarted"
        );
        assert_eq!(runtime.advance_intervals_at(supplied + TTL), (true, None));
        assert_eq!(queue.visible_count(), 0);
    });
}

#[test]
fn overflow_timeout_and_tooltip_dwell_have_no_representable_deadline() {
    on_main(|| {
        let now = Instant::now();
        let _clock = ClockOverride::at(now);
        assert!(
            now.checked_add(Duration::MAX).is_none(),
            "overflow premise for this platform"
        );
        let (mut app, _) = mounted(Some(Duration::MAX));
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        hover(runtime);
        assert_eq!(runtime.advance_intervals_at(now), (false, None));
        assert_eq!(tooltip_count(runtime), 0);
        let fired = Rc::new(Cell::new(false));
        let output = fired.clone();
        let _timer = runtime.scope_run(|| timeout(Duration::MAX, move || output.set(true)));
        assert_eq!(runtime.advance_intervals_at(now), (false, None));
        assert!(
            !fired.get(),
            "unrepresentable timeout stays dormant, like its documented clock owner"
        );
        assert_eq!(
            runtime.advance_intervals_at(now + Duration::from_secs(86400)),
            (false, None)
        );
        assert!(
            !fired.get(),
            "one day cannot satisfy an unrepresentable timeout"
        );
        runtime.tick(&[], VIEW, &mut MockPainter::new());
        assert_eq!(
            tooltip_count(runtime),
            0,
            "one day cannot satisfy Duration::MAX dwell"
        );
    });
}
