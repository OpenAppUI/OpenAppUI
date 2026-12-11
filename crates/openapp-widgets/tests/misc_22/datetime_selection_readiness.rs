//! DateTime selection is a single cell even across hosted picker boundaries.
use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{derived, Signal, SignalRuntime};
use openapp_widget::{Popup, Runtime};
use openapp_widgets::{CalendarDate, CalendarView, DateTime, DateTimePicker, Time};
use openapp_widgets_testkit::on_main;
use openapp_widgets_testkit::TimePickerProbe as _;

fn initial() -> DateTime {
    DateTime::new(
        CalendarDate::from_ymd(2026, 9, 10),
        Time::from_hms(8, 15, 0),
    )
}

#[test]
fn external_combined_write_is_immediately_visible_to_both_halves() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::MAIN);
        runtime.scope_run(|| {
            let selected = Signal::new(initial());
            let picker = DateTimePicker::new(selected.clone());
            let next = DateTime::new(
                CalendarDate::from_ymd(2030, 12, 25),
                Time::from_hms(22, 40, 0),
            );
            selected.set(next);
            assert_eq!(picker.date_half_value_for_test(), next.date);
            assert_eq!(picker.time_half_value_for_test(), next.time);
        });
    });
}

#[test]
fn alternating_half_writes_preserve_latest_sibling_without_settlement() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::MAIN);
        runtime.scope_run(|| {
            let selected = Signal::new(initial());
            let picker = DateTimePicker::new(selected.clone());
            let external = DateTime::new(
                CalendarDate::from_ymd(2030, 12, 25),
                Time::from_hms(22, 40, 0),
            );
            selected.set(external);
            let next_time = Time::from_hms(4, 5, 6);
            picker.commit_time_for_test(next_time);
            assert_eq!(selected.peek(), DateTime::new(external.date, next_time));
            let next_date = CalendarDate::from_ymd(2040, 2, 3);
            picker.commit_date_for_test(next_date);
            assert_eq!(selected.peek(), DateTime::new(next_date, next_time));
        });
    });
}

#[test]
fn mounted_calendar_activation_writes_parent_before_event_delivery() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let (picker, selected) = runtime.scope_run(|| {
            let selected = Signal::new(initial());
            (DateTimePicker::new(selected.clone()), selected)
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(picker));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 420.0,
            height: 400.0,
        });
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(20.0, 15.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        // Receive popup mounting first; selection below still commits before
        // event delivery and without any subsequent trigger paint.
        runtime.flush_signals();
        runtime.layout(Size {
            width: 420.0,
            height: 400.0,
        });
        let popup_id = runtime
            .popup_stack_topmost_id()
            .expect("date popup opened")
            .widget_id();
        let fresh_time = Time::from_hms(23, 59, 10);
        selected.set(DateTime::new(initial().date, fresh_time));
        let next_date = CalendarDate::from_ymd(2026, 9, 11);
        {
            let arena = runtime.arena();
            assert!((arena.get(popup_id).unwrap() as &dyn std::any::Any).is::<Popup>());
            // w3-38 — the calendar sits inside the popup's panel, not as its child.
            let calendar = runtime
                .find(openapp_platform::query::Query::of::<CalendarView>().in_subtree(popup_id))
                .first()
                .and_then(|id| arena.get(*id))
                .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<CalendarView>())
                .expect("the popup hosts a CalendarView");
            calendar.select_for_test(next_date);
        }
        assert_eq!(
            selected.peek(),
            DateTime::new(next_date, fresh_time),
            "no flush or paint is needed to commit selection"
        );
        SignalRuntime::flush();
        assert_eq!(
            selected.peek(),
            DateTime::new(next_date, fresh_time),
            "deferred activation must not rewrite selection"
        );
    });
}

#[test]
fn retained_combined_observer_sees_final_half_transaction() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::MAIN);
        runtime.scope_run(|| {
            let selected = Signal::new(initial());
            let observer = derived({
                let selected = selected.clone();
                move || (selected.get().date.day, selected.get().time.hour)
            });
            let picker = DateTimePicker::new(selected.clone());
            let external = DateTime::new(
                CalendarDate::from_ymd(2030, 12, 25),
                Time::from_hms(22, 40, 0),
            );
            selected.set(external);
            picker.commit_time_for_test(Time::from_hms(4, 5, 6));
            SignalRuntime::settle_derived();
            assert_eq!(observer.get(), (25, 4));
        });
    });
}

#[test]
fn mounted_time_half_reads_fresh_parent_and_commits_before_settlement() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let (picker, selected) = runtime.scope_run(|| {
            let selected = Signal::new(initial());
            (DateTimePicker::new(selected.clone()), selected)
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(picker));
        runtime.set_root(root);
        let external = DateTime::new(
            CalendarDate::from_ymd(2040, 2, 3),
            Time::from_hms(21, 40, 0),
        );
        selected.set(external);
        {
            let arena = runtime.arena();
            let mut children = Vec::new();
            arena.get(root).unwrap().children(&mut children);
            let time = children
                .iter()
                .find_map(|id| {
                    (arena.get(*id).unwrap() as &dyn std::any::Any)
                        .downcast_ref::<openapp_widgets::TimePicker>()
                })
                .expect("mounted time half");
            assert_eq!(time.selection_signal().peek(), external.time);
            assert!(time.probe_hour_tick(1.0));
        }
        assert_eq!(
            selected.peek(),
            DateTime::new(external.date, Time::from_hms(22, 40, 0))
        );
        SignalRuntime::flush();
        assert_eq!(
            selected.peek(),
            DateTime::new(external.date, Time::from_hms(22, 40, 0)),
            "no deferred bridge rewrites the parent"
        );
    });
}
