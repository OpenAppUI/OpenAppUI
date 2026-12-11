//! Heat 1 lane D — hunt U6-3 (RED-first, compile-gated until the door lands).
//!
//! The three app-bound pickers (DatePicker, TimePicker, CalendarView) hand
//! their selection out READ-ONLY (`ReadSignal`, rule w7-18a), like Dropdown,
//! RadioGroup, DateTimePicker and FontPicker. A user commit still lands in the
//! app's source signal, and the source signal is the only observable truth:
//! the getter is a view of it, never a second writer.
//!
//! RED at base: `selection_signal()` returns a writable `SignalBinding`, so the
//! `ReadSignal` annotations below do not compile.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{ReadSignal, Signal, SignalRuntime};
use openapp_widget::Runtime;
use openapp_widgets::{CalendarDate, CalendarView, DatePicker, Time, TimePicker};
use openapp_widgets_testkit::on_main;
use openapp_widgets_testkit::TimePickerProbe as _;

#[test]
fn calendar_view_commit_lands_in_the_app_signal_and_the_getter_only_reads_it() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::MAIN);
        runtime.scope_run(|| {
            let app = Signal::new(CalendarDate::from_ymd(2026, 9, 10));
            let calendar = CalendarView::new(app.clone());
            let view: ReadSignal<CalendarDate> = calendar.selection_signal();
            let next = CalendarDate::from_ymd(2026, 9, 17);
            calendar.select_for_test(next);
            assert_eq!(
                app.peek(),
                next,
                "the user commit writes the app's source signal"
            );
            SignalRuntime::flush();
            assert_eq!(view.peek(), next, "the read-only view follows the source");
            let external = CalendarDate::from_ymd(2027, 1, 2);
            app.set(external);
            SignalRuntime::flush();
            assert_eq!(
                view.peek(),
                external,
                "an app write is the one truth the view shows"
            );
        });
    });
}

#[test]
fn time_picker_commit_lands_in_the_app_signal_and_the_getter_only_reads_it() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::MAIN);
        runtime.scope_run(|| {
            let app = Signal::new(Time::from_hms(8, 15, 0));
            let picker = TimePicker::new(app.clone());
            let view: ReadSignal<Time> = picker.selection_signal();
            assert!(picker.probe_hour_tick(1.0), "an hour tick is a user commit");
            assert_eq!(
                app.peek(),
                Time::from_hms(9, 15, 0),
                "the commit writes the app's source signal"
            );
            SignalRuntime::flush();
            assert_eq!(
                view.peek(),
                app.peek(),
                "the read-only view follows the source"
            );
            app.set(Time::from_hms(22, 40, 0));
            SignalRuntime::flush();
            assert_eq!(view.peek(), Time::from_hms(22, 40, 0));
        });
    });
}

#[test]
fn date_picker_commit_lands_in_the_app_signal_and_the_getter_only_reads_it() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let (picker, app) = runtime.scope_run(|| {
            let app: Signal<Option<CalendarDate>> = Signal::new(None);
            (DatePicker::new(app.clone()).placeholder("Choose"), app)
        });
        let view: ReadSignal<Option<CalendarDate>> =
            runtime.scope_run(|| picker.selection_signal());
        let (root, _) = runtime.insert_dyn_scoped(Box::new(picker));
        runtime.set_root(root);
        let size = Size {
            width: 360.0,
            height: 420.0,
        };
        runtime.layout(size);
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        runtime.flush_signals();
        runtime.layout(size);
        let popup = runtime
            .popup_stack_topmost_id()
            .expect("calendar opened")
            .widget_id();
        let day = {
            let arena = runtime.arena();
            let calendar = runtime
                .find(openapp_platform::query::Query::of::<CalendarView>().in_subtree(popup))
                .first()
                .and_then(|id| arena.get(*id))
                .and_then(|w| (w as &dyn std::any::Any).downcast_ref::<CalendarView>())
                .expect("the popup hosts a CalendarView");
            let day = CalendarDate::from_ymd(2026, 9, 21);
            calendar.select_for_test(day);
            day
        };
        SignalRuntime::flush();
        assert_eq!(
            app.peek(),
            Some(day),
            "the user commit writes the app's source signal"
        );
        assert_eq!(
            view.peek(),
            Some(day),
            "the read-only view follows the source"
        );
    });
}
