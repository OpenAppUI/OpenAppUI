//! The scheduler's edit routes: a pointer move of a timed appointment is a
//! `ScheduleEdit::Move`, the toolbar date picker navigates through the checked
//! anchor command, a command refused by an unavailable source reports the
//! source's own reason, and Up/Down walk every appointment of the window once.
#![cfg(feature = "__test-support")]

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::*;
use std::{cell::RefCell, rc::Rc};

type Harness = HeadlessHarness<WidgetApp>;

fn zone() -> CivilTimeZone {
    CivilTimeZone::named("America/Los_Angeles").unwrap()
}
fn date(y: i32, m: u8, d: u8) -> CalendarDate {
    CalendarDate::from_ymd(y, m, d)
}
fn instant(day: CalendarDate, h: u8, m: u8) -> i64 {
    resolve_schedule_local(
        &zone(),
        DateTime::new(day, Time::from_hms(h, m, 0)),
        ScheduleFold::Earlier,
    )
    .unwrap()
}
/// Longer than any transition the scheduler runs after an edit or a
/// navigation.
const TRANSITION: std::time::Duration = std::time::Duration::from_millis(220);
fn mount(
    anchor: CalendarDate,
    build: impl FnOnce(CalendarDate, CivilTimeZone) -> SchedulerView + 'static,
) -> (Harness, SchedulerViewHandle) {
    openapp_text::install_default_text_model_registry_factory();
    let capture = Rc::new(RefCell::new(None));
    let output = capture.clone();
    let app = WidgetApp::new_once(move || {
        let view = build(anchor, zone());
        *output.borrow_mut() = Some(view.handle());
        WidgetApp::root(view)
    });
    let mut h = Harness::new(
        app,
        Size {
            width: 1100.,
            height: 820.,
        },
    );
    // The first frames mount the view and its visible window.
    h.tick();
    h.tick();
    h.tick();
    h.advance(TRANSITION);
    h.tick_until_presented();
    let handle = capture.borrow_mut().take().unwrap();
    (h, handle)
}
fn tile(h: &Harness, view: &SchedulerViewHandle, id: u64) -> openapp_geo::Rect {
    let root = view
        .mounted_events_for_test()
        .into_iter()
        .find(|(event, _, _)| event.get() == id)
        .unwrap_or_else(|| panic!("appointment {id} is mounted"))
        .2;
    h.app()
        .runtime(h.window_id())
        .unwrap()
        .native_allocation_for_test(root)
        .unwrap()
}

#[test]
fn a_pointer_move_of_a_timed_appointment_is_a_move_edit() {
    openapp_widgets_testkit::on_main(|| {
        let day = date(2026, 11, 2);
        let source = Signal::new(ScheduleDocument::new(vec![ScheduleEvent::new(
            ScheduleEventId::new(1),
            "Design review",
            ScheduleRange::Timed(instant(day, 9, 0), instant(day, 10, 0)),
        )]));
        let seen = Rc::new(RefCell::new(Vec::<ScheduleEdit>::new()));
        let record = seen.clone();
        let bound = source.clone();
        let (mut h, view) = mount(day, move |anchor, zone| {
            SchedulerView::new(bound, anchor, zone)
                .unwrap()
                .edit_policy(move |_, edit| {
                    record.borrow_mut().push(edit.clone());
                    Ok(())
                })
        });
        view.set_mode(ScheduleMode::Day);
        h.advance(TRANSITION);
        h.tick_until_presented();
        view.controller()
            .scroll_to(openapp_geo::space::Point::new(0., 600.));
        h.advance(TRANSITION);
        h.tick_until_presented();
        let bounds = tile(&h, &view, 1);
        let from = Point::new(bounds.origin.x + 12., bounds.origin.y + 15.);
        let to = Point::new(from.x, from.y + 72.);
        seen.borrow_mut().clear();
        h.drag(from, to, 12);
        h.advance(TRANSITION);
        h.tick_until_presented();
        let ScheduleRange::Timed(start, end) = source.peek().events[0].range else {
            panic!("the appointment stays timed")
        };
        assert_eq!(
            (start, end),
            (instant(day, 10, 0), instant(day, 11, 0)),
            "the move keeps the duration and lands one hour later"
        );
        let seen = seen.borrow();
        assert!(
            !seen.is_empty(),
            "the edit policy is consulted for the move"
        );
        for edit in seen.iter() {
            assert!(
                matches!(
                    edit,
                    ScheduleEdit::Move(id, local, _)
                        if id.get() == 1 && local.date == day
                ),
                "a pointer move reaches the policy as ScheduleEdit::Move, got {edit:?}"
            );
        }
    })
}

#[test]
fn the_toolbar_date_picker_navigates_through_the_checked_anchor_command() {
    openapp_widgets_testkit::on_main(|| {
        let day = date(2026, 11, 2);
        let source = Signal::new(ScheduleDocument::new(vec![ScheduleEvent::new(
            ScheduleEventId::new(1),
            "Design review",
            ScheduleRange::Timed(instant(day, 9, 0), instant(day, 10, 0)),
        )]));
        let (mut h, view) = mount(day, move |anchor, zone| {
            SchedulerView::new(source, anchor, zone).unwrap()
        });
        view.set_mode(ScheduleMode::Day);
        h.advance(TRANSITION);
        h.tick_until_presented();
        view.controller()
            .scroll_to(openapp_geo::space::Point::new(0., 600.));
        h.advance(TRANSITION);
        h.tick_until_presented();
        assert!(
            view.controller().offset_signal().peek().y > 0.,
            "control: the day grid is scrolled down"
        );
        let picker = h
            .ax_hits()
            .into_iter()
            .find(|hit| hit.announced_label.as_deref() == Some("Visible date"))
            .expect("the toolbar publishes its date picker");
        h.click_hit(&picker);
        h.advance(TRANSITION);
        h.tick_until_presented();
        let next = day.add_days(1);
        {
            let rt = h.app().runtime(h.window_id()).unwrap();
            let popup = rt
                .popup_stack_topmost_id()
                .expect("the date picker opened its calendar")
                .widget_id();
            let arena = rt.arena();
            let calendar = rt
                .find(openapp_platform::query::Query::of::<CalendarView>().in_subtree(popup))
                .first()
                .and_then(|id| arena.get(*id))
                .and_then(|w| (w as &dyn std::any::Any).downcast_ref::<CalendarView>())
                .expect("the popup hosts a calendar");
            calendar.select_for_test(next);
        }
        h.advance(TRANSITION);
        h.tick_until_presented();
        assert_eq!(
            view.anchor_signal().peek(),
            next,
            "the picked date is shown"
        );
        assert_eq!(
            view.controller().offset_signal().peek().y,
            0.,
            "picking a date scrolls to the top, like Previous/Next and set_anchor"
        );
    })
}

#[test]
fn a_command_on_an_unavailable_source_reports_the_source_reason() {
    openapp_widgets_testkit::on_main(|| {
        let day = date(2026, 11, 2);
        let doc = ScheduleDocument::new(vec![ScheduleEvent::new(
            ScheduleEventId::new(1),
            "Design review",
            ScheduleRange::Timed(instant(day, 9, 0), instant(day, 10, 0)),
        )]);
        let source = Signal::new(Some(doc.clone()));
        let read = source.clone();
        let write = source.clone();
        let property = Property::new(
            "schedule",
            "Appointments",
            doc,
            move || {
                read.get().map_or_else(
                    || PropertyValueState::Unavailable("Calendar offline".into()),
                    PropertyValueState::Value,
                )
            },
            move |_, next| {
                write.set(Some(next));
                Ok(())
            },
        );
        let (mut h, view) = mount(day, move |anchor, zone| {
            SchedulerView::from_property(property, anchor, zone).unwrap()
        });
        source.set(None);
        h.advance(TRANSITION);
        h.tick_until_presented();
        let refused = view
            .edit(ScheduleEdit::Delete(ScheduleEventId::new(1)))
            .expect_err("an unavailable source refuses the command");
        assert_eq!(refused.kind(), PropertyErrorKind::Unavailable);
        assert_eq!(
            refused.message(),
            "Calendar offline",
            "the refusal carries the source's own reason"
        );
        assert_eq!(
            view.document()
                .expect_err("no document while unavailable")
                .message(),
            "Calendar offline"
        );
    })
}

#[test]
fn down_and_up_walk_every_appointment_of_the_window_once() {
    openapp_widgets_testkit::on_main(|| {
        let monday = date(2026, 11, 2);
        let tuesday = monday.add_days(1);
        let source = Signal::new(ScheduleDocument::new(vec![
            ScheduleEvent::new(
                ScheduleEventId::new(1),
                "Conference",
                ScheduleRange::AllDay(monday, monday.add_days(2)),
            ),
            ScheduleEvent::new(
                ScheduleEventId::new(2),
                "Standup",
                ScheduleRange::Timed(instant(monday, 9, 0), instant(monday, 10, 0)),
            ),
            ScheduleEvent::new(
                ScheduleEventId::new(3),
                "Retrospective",
                ScheduleRange::Timed(instant(tuesday, 9, 0), instant(tuesday, 10, 0)),
            ),
        ]));
        let (mut h, view) = mount(monday, move |anchor, zone| {
            SchedulerView::new(source, anchor, zone).unwrap()
        });
        view.controller()
            .scroll_to(openapp_geo::space::Point::new(0., 600.));
        h.advance(TRANSITION);
        h.tick_until_presented();
        let standup = h
            .ax_hits()
            .into_iter()
            .find(|hit| {
                hit.node.role == openapp_a11y::AxRole::Button
                    && hit
                        .announced_label
                        .as_deref()
                        .is_some_and(|label| label.contains("Standup"))
            })
            .unwrap_or_else(|| {
                panic!(
                    "the Standup tile publishes its title button; published: {:?}",
                    h.ax_hits()
                        .iter()
                        .map(|hit| (hit.node.role, hit.announced_label.clone()))
                        .collect::<Vec<_>>()
                )
            });
        h.click_hit(&standup);
        h.advance(TRANSITION);
        h.tick_until_presented();
        let selected =
            |view: &SchedulerViewHandle| view.selection_signal().peek().map(|id| id.get());
        assert_eq!(
            selected(&view),
            Some(2),
            "control: the click selects Standup"
        );
        h.press_key(openapp_platform::Key::ArrowDown);
        h.advance(TRANSITION);
        h.tick_until_presented();
        assert_eq!(
            selected(&view),
            Some(3),
            "Down from Standup reaches Retrospective, the next appointment not yet visited"
        );
        h.press_key(openapp_platform::Key::ArrowUp);
        h.advance(TRANSITION);
        h.tick_until_presented();
        assert_eq!(selected(&view), Some(2), "Up returns to Standup");
        h.press_key(openapp_platform::Key::ArrowUp);
        h.advance(TRANSITION);
        h.tick_until_presented();
        assert_eq!(
            selected(&view),
            Some(1),
            "Up from Standup reaches Conference"
        );
        h.press_key(openapp_platform::Key::ArrowUp);
        h.advance(TRANSITION);
        h.tick_until_presented();
        assert_eq!(
            selected(&view),
            Some(1),
            "the walk stops at the first appointment"
        );
    })
}
