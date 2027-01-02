//! A timer or an animation made outside every window (in `main`, before the
//! app) lives as long as its handle. The first window to open runs it; when
//! that window closes, a window that stays open takes it over, or the next
//! one to open. A timer made in a window still ends with that window.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp_platform::{App, WindowConfig, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_test_worker::on_main;
use openapp_widget::{
    animated, interval, timeout, Easing, PaintCtx, Renderable, Widget, WidgetApp,
};

struct InertBody;
impl Renderable for InertBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

const PERIOD: Duration = Duration::from_millis(100);

fn counted(count: &Signal<u32>) -> impl FnMut() + 'static {
    let count = count.clone();
    move || count.update(|n| *n += 1)
}

fn run_timers(app: &mut WidgetApp, window: WindowId, now: Instant) {
    let _ = app
        .runtime_mut(window)
        .expect("an open window")
        .advance_intervals_at(now);
    SignalRuntime::flush();
}

#[test]
fn a_timer_from_main_goes_on_when_the_window_that_ran_it_closes() {
    on_main(|| {
        let ticks = Signal::new(0);
        let fired = Signal::new(0);
        let in_window = Signal::new(0);
        let _ticker = interval(PERIOD, counted(&ticks));
        let _once = timeout(PERIOD * 5, counted(&fired));
        let mut app = WidgetApp::new(|| WidgetApp::root(InertBody));
        let _own = app
            .runtime_mut(WindowId::MAIN)
            .expect("the main window")
            .scope_run(|| interval(PERIOD, counted(&in_window)));
        let second = App::create_window(&mut app, WindowConfig::default());
        let start = Instant::now();
        run_timers(&mut app, WindowId::MAIN, start + PERIOD * 2);
        assert_eq!((ticks.peek(), in_window.peek()), (1, 1));

        assert!(App::on_window_close(&mut app, WindowId::MAIN));
        run_timers(&mut app, second, start + PERIOD * 4);
        assert_eq!(ticks.peek(), 2, "the open window runs the app's timer now");
        run_timers(&mut app, second, start + PERIOD * 9);
        assert_eq!((ticks.peek(), fired.peek()), (3, 1));
        assert_eq!(in_window.peek(), 1, "a window's own timer ends with it");
    });
}

#[test]
fn a_timer_from_main_waits_for_the_next_window_when_none_is_open() {
    on_main(|| {
        let ticks = Signal::new(0);
        let ticker = interval(PERIOD, counted(&ticks));
        let gone = interval(PERIOD, counted(&ticks));
        let mut app = WidgetApp::new(|| WidgetApp::root(InertBody));
        assert!(App::on_window_close(&mut app, WindowId::MAIN));
        drop(gone);
        let next = App::create_window(&mut app, WindowConfig::default());
        let start = Instant::now();
        app.runtime_mut(next)
            .expect("the new window")
            .scope_run(|| ());
        run_timers(&mut app, next, start + PERIOD * 2);
        assert_eq!(ticks.peek(), 1, "only the timer whose handle is kept runs");
        drop(ticker);
        run_timers(&mut app, next, start + PERIOD * 4);
        assert_eq!(ticks.peek(), 1, "a dropped handle still cancels its timer");
    });
}

#[test]
fn an_animation_from_main_still_moves_after_the_first_window_closes() {
    on_main(|| {
        let slide = animated(0.0_f32, PERIOD, Easing::Linear);
        let mut app = WidgetApp::new(|| WidgetApp::root(InertBody));
        let second = App::create_window(&mut app, WindowConfig::default());
        assert!(App::on_window_close(&mut app, WindowId::MAIN));
        slide.animate_to(10.0);
        let runtime = app.runtime_mut(second).expect("the open window");
        for _ in 0..4 {
            let _ = runtime.advance_animations(PERIOD / 2);
            SignalRuntime::flush();
        }
        assert_eq!(slide.value_signal().peek(), 10.0);
    });
}
