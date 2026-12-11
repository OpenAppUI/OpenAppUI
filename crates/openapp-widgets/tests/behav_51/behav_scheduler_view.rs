use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::WidgetApp;
use openapp_widgets::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
type Harness = HeadlessHarness<WidgetApp>;
fn date(y: i32, m: u8, d: u8) -> CalendarDate {
    CalendarDate::from_ymd(y, m, d)
}
fn clock(day: CalendarDate, h: u8, m: u8) -> DateTime {
    DateTime::new(day, Time::from_hms(h, m, 0))
}
fn instant(day: CalendarDate, h: u8, m: u8) -> i64 {
    resolve_schedule_local(
        &CivilTimeZone::named("America/Los_Angeles").unwrap(),
        clock(day, h, m),
        ScheduleFold::Earlier,
    )
    .unwrap()
}
fn doc() -> ScheduleDocument {
    let day = date(2026, 11, 1);
    ScheduleDocument::new(vec![
        ScheduleEvent::new(
            ScheduleEventId::new(1),
            "Design review",
            ScheduleRange::Timed(instant(day, 9, 0), instant(day, 10, 0)),
        ),
        ScheduleEvent::new(
            ScheduleEventId::new(2),
            "Planning",
            ScheduleRange::Timed(instant(day, 9, 30), instant(day, 10, 30)),
        ),
        ScheduleEvent::new(
            ScheduleEventId::new(3),
            "All-day review",
            ScheduleRange::AllDay(day, day.add_days(2)),
        ),
    ])
}
fn mount(
    source: Signal<ScheduleDocument>,
    readonly: Signal<bool>,
) -> (Harness, SchedulerViewHandle) {
    openapp_text::install_default_text_model_registry_factory();
    let capture = Rc::new(RefCell::new(None));
    let output = capture.clone();
    let app = WidgetApp::new_once(move || {
        let view = SchedulerView::new(
            source,
            date(2026, 11, 1),
            CivilTimeZone::named("America/Los_Angeles").unwrap(),
        )
        .unwrap()
        .read_only(readonly);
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
    h.tick();
    h.tick();
    h.tick();
    h.advance(std::time::Duration::from_millis(220));
    h.tick_until_presented();
    let handle = capture.borrow_mut().take().unwrap();
    (h, handle)
}
#[test]
fn folds_overlap_ties_all_day_and_cross_midnight_projection_are_exact() {
    openapp_widgets_testkit::on_main(|| {
        let day = date(2026, 11, 1);
        let early = resolve_schedule_local(
            &CivilTimeZone::named("America/Los_Angeles").unwrap(),
            clock(day, 1, 15),
            ScheduleFold::Earlier,
        )
        .unwrap();
        let late = resolve_schedule_local(
            &CivilTimeZone::named("America/Los_Angeles").unwrap(),
            clock(day, 1, 15),
            ScheduleFold::Later,
        )
        .unwrap();
        let source = ScheduleDocument::new(vec![
            ScheduleEvent::new(
                ScheduleEventId::new(1),
                "Same title",
                ScheduleRange::Timed(early, early + 1800),
            ),
            ScheduleEvent::new(
                ScheduleEventId::new(2),
                "Same title",
                ScheduleRange::Timed(late, late + 1800),
            ),
            ScheduleEvent::new(
                ScheduleEventId::new(3),
                "Across midnight",
                ScheduleRange::Timed(instant(day, 23, 30), instant(day.add_days(1), 0, 30)),
            ),
        ]);
        let p = project_schedule(
            &source,
            day,
            ScheduleMode::Week,
            &CivilTimeZone::named("America/Los_Angeles").unwrap(),
        )
        .unwrap();
        assert_eq!(p.days[0].duration_seconds(), 90000);
        let a = p.segments.iter().find(|s| s.event.get() == 1).unwrap();
        let b = p.segments.iter().find(|s| s.event.get() == 2).unwrap();
        assert_eq!(b.elapsed_start - a.elapsed_start, 3600);
        assert_eq!(a.lanes, 1);
        assert_eq!(b.lanes, 1);
        assert_eq!(p.segments.iter().filter(|s| s.event.get() == 3).count(), 2);
        let mut overlap = doc();
        overlap.events.push(ScheduleEvent::new(
            ScheduleEventId::new(4),
            "Chain",
            ScheduleRange::Timed(instant(day, 10, 0), instant(day, 11, 0)),
        ));
        overlap.events.push(ScheduleEvent::new(
            ScheduleEventId::new(5),
            "Touching",
            ScheduleRange::Timed(instant(day, 11, 0), instant(day, 12, 0)),
        ));
        let p = project_schedule(
            &overlap,
            day,
            ScheduleMode::Day,
            &CivilTimeZone::named("America/Los_Angeles").unwrap(),
        )
        .unwrap();
        for id in [1, 2, 4] {
            assert_eq!(
                p.segments
                    .iter()
                    .find(|s| s.event.get() == id)
                    .unwrap()
                    .lanes,
                2
            );
        }
        assert_eq!(
            p.segments
                .iter()
                .find(|s| s.event.get() == 5)
                .unwrap()
                .lanes,
            1
        );
        let all = ScheduleDocument::new(vec![
            ScheduleEvent::new(
                ScheduleEventId::new(1),
                "A",
                ScheduleRange::AllDay(day, day.add_days(2)),
            ),
            ScheduleEvent::new(
                ScheduleEventId::new(2),
                "B",
                ScheduleRange::AllDay(day.add_days(1), day.add_days(3)),
            ),
            ScheduleEvent::new(
                ScheduleEventId::new(3),
                "C",
                ScheduleRange::AllDay(day.add_days(2), day.add_days(4)),
            ),
        ]);
        let p = project_schedule(
            &all,
            day,
            ScheduleMode::Week,
            &CivilTimeZone::named("UTC").unwrap(),
        )
        .unwrap();
        for id in [1, 2, 3] {
            let lanes = p
                .segments
                .iter()
                .filter(|s| s.event.get() == id)
                .map(|s| s.lane)
                .collect::<std::collections::HashSet<_>>();
            assert_eq!(lanes.len(), 1);
        }
    })
}
#[test]
fn commands_preview_noop_stale_permissions_and_duration_share_one_commit() {
    openapp_widgets_testkit::on_main(|| {
        let source = Signal::new(doc());
        let readonly = Signal::new(false);
        let (mut h, view) = mount(source.clone(), readonly.clone());
        let applied = Rc::new(Cell::new(0));
        let count = applied.clone();
        let _sub = view
            .applied()
            .subscribe(move |_| count.set(count.get() + 1));
        let original = source.peek();
        assert!(!view
            .edit(ScheduleEdit::Replace(original.events[0].clone()))
            .unwrap());
        let end = instant(date(2026, 11, 1), 11, 0);
        view.preview(ScheduleEdit::Resize(
            ScheduleEventId::new(1),
            ScheduleRange::Timed(instant(date(2026, 11, 1), 9, 0), end),
        ))
        .unwrap();
        assert_eq!(source.peek(), original);
        view.preview(ScheduleEdit::Resize(
            ScheduleEventId::new(1),
            ScheduleRange::Timed(instant(date(2026, 11, 1), 9, 0), end + 900),
        ))
        .unwrap();
        assert!(view.commit_preview().unwrap());
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        assert_eq!(applied.get(), 1);
        assert_eq!(source.peek().revision, 1);
        assert!(view
            .edit_at_revision(ScheduleEdit::Delete(ScheduleEventId::new(1)), 0)
            .is_err());
        view.preview(ScheduleEdit::Delete(ScheduleEventId::new(1)))
            .unwrap();
        readonly.set(true);
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        assert!(view.commit_preview().is_err());
        assert!(source.peek().events.iter().any(|e| e.id.get() == 1));
        readonly.set(false);
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        let range = source.peek().events[2].range.clone();
        view.edit(ScheduleEdit::Move(
            ScheduleEventId::new(3),
            clock(date(2026, 3, 8), 0, 0),
            ScheduleFold::RequireChoice,
        ))
        .unwrap();
        assert_eq!(
            source.peek().events[2].range,
            ScheduleRange::AllDay(date(2026, 3, 8), date(2026, 3, 10))
        );
        assert_ne!(range, source.peek().events[2].range);
    })
}
#[test]
fn raw_native_editor_retains_gap_and_fold_drafts_until_checked_apply() {
    openapp_widgets_testkit::on_main(|| {
        let source = Signal::new(doc());
        let (mut h, view) = mount(source.clone(), Signal::new(false));
        view.select(ScheduleEventId::new(1)).unwrap();
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        let editor = view.editor().unwrap();
        let before = source.peek();
        editor.update_draft(|d| {
            d.start = clock(date(2026, 3, 8), 2, 30);
            d.end = clock(date(2026, 3, 8), 4, 0);
        });
        assert!(editor.apply().is_err());
        assert_eq!(source.peek(), before);
        assert_eq!(editor.draft_signal().peek().start.time.hour, 2);
        editor.update_draft(|d| {
            d.start = clock(date(2026, 11, 1), 1, 30);
            d.end = clock(date(2026, 11, 1), 2, 30);
            d.start_fold = ScheduleFold::RequireChoice;
        });
        assert!(editor.apply().is_err());
        editor.update_draft(|d| d.start_fold = ScheduleFold::Later);
        assert!(editor.apply().unwrap());
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        let ScheduleRange::Timed(a, b) = source.peek().events[0].range else {
            panic!()
        };
        assert_eq!(b - a, 3600);
        if !h
            .ax_hits()
            .iter()
            .any(|hit| hit.announced_label.as_deref() == Some("Appointment title"))
        {
            let rt = h.app().runtime(h.window_id()).unwrap();
            let arena = rt.arena();
            fn walk(
                rt: &openapp_widget::Runtime,
                arena: &openapp_widget::WidgetArena,
                id: openapp_geo::WidgetId,
                depth: usize,
            ) {
                let Some(w) = arena.get(id) else { return };
                eprintln!(
                    "{}{:?} {} {:?}",
                    " ".repeat(depth),
                    id,
                    w.type_name(),
                    rt.native_allocation_for_test(id)
                );
                let mut children = Vec::new();
                arena.structural_children(id, &mut children);
                for child in children {
                    walk(rt, arena, child, depth + 1)
                }
            }
            if let Some(hit) = h
                .ax_hits()
                .iter()
                .find(|hit| hit.announced_label.as_deref() == Some("Edit appointment"))
            {
                if let openapp_platform::AxTarget::Widget(id) = hit.target {
                    walk(rt, &arena, id, 0)
                }
            }
        }
        let title = h
            .ax_hits()
            .into_iter()
            .find(|hit| {
                hit.announced_label.as_deref() == Some("Appointment title")
                    && hit.node.role == openapp_a11y::AxRole::TextField
            })
            .unwrap();
        h.click_hit(&title);
        h.compose("あ", None);
        editor.update_draft(|d| d.end.date = d.end.date.add_days(1));
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        assert!(
            editor.apply().is_err(),
            "sibling projections must not cancel title composition"
        );
        editor.cancel();
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        assert_eq!(source.peek().events[0].title, "Design review");
    })
}
#[test]
fn source_coverage_window_identity_and_zone_changes_do_not_rewrite_events() {
    openapp_widgets_testkit::on_main(|| {
        let source = Signal::new(doc());
        let (mut h, view) = mount(source.clone(), Signal::new(false));
        let before = source.peek();
        let window = view.window_signal().peek().unwrap();
        assert!(view.accepts_window(&window, 0));
        view.set_display_zone(CivilTimeZone::named("Europe/Berlin").unwrap())
            .unwrap();
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        assert_eq!(source.peek(), before);
        assert!(!view.accepts_window(&window, 0));
        view.set_display_zone(CivilTimeZone::named("America/Los_Angeles").unwrap())
            .unwrap();
        source.update(|d| {
            d.coverage = ScheduleCoverage::Loading;
            d.revision += 1;
        });
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        assert!(!view.projection_signal().peek().unwrap().complete);
        assert!(view.begin_create().is_err());
        assert!(!view.accepts_window(&window, 0));
        source.update(|d| {
            d.coverage = ScheduleCoverage::Complete;
            d.revision += 1;
        });
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        let id = view.begin_create().unwrap();
        let editor = view.editor().unwrap();
        editor.update_draft(|d| d.event.title = "New booking".into());
        assert!(editor.apply().unwrap());
        assert!(source
            .peek()
            .events
            .iter()
            .any(|e| e.id == id && e.title == "New booking"));
    })
}
#[test]
fn graphical_pointer_move_and_mode_switch_retain_native_occurrence_identity() {
    openapp_widgets_testkit::on_main(|| {
        let source = Signal::new(doc());
        let (mut h, view) = mount(source.clone(), Signal::new(false));
        view.set_mode(ScheduleMode::Day);
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        view.select(ScheduleEventId::new(1)).unwrap();
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        let header = h
            .ax_hits()
            .into_iter()
            .find(|hit| {
                hit.node.role == openapp_a11y::AxRole::Button
                    && hit.announced_label.as_deref() == Some("Edit appointment")
            })
            .unwrap()
            .bounds
            .unwrap();
        h.click_at(Point::new(header.origin.x + 20., header.origin.y + 15.));
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        view.controller()
            .scroll_to(openapp_geo::space::Point::new(0., 600.));
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        let root = view
            .mounted_events_for_test()
            .into_iter()
            .find(|(id, _, _)| id.get() == 1)
            .unwrap()
            .2;
        let bounds = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .native_allocation_for_test(root)
            .unwrap();
        let from = Point::new(bounds.origin.x + 12., bounds.origin.y + 15.);
        let to = Point::new(from.x, from.y + 72.);
        let before = source.peek();
        h.drag(from, to, 12);
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        let ScheduleRange::Timed(a, b) = source.peek().events[0].range else {
            panic!()
        };
        let ScheduleRange::Timed(old, old_end) = before.events[0].range else {
            panic!()
        };
        assert_eq!(a - old, 3600);
        assert_eq!(b - a, old_end - old);
        let retained = view
            .mounted_events_for_test()
            .into_iter()
            .find(|(id, _, _)| id.get() == 1)
            .unwrap()
            .2;
        assert_eq!(retained, root);
        view.set_mode(ScheduleMode::Agenda);
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        assert_eq!(
            view.mounted_events_for_test()
                .into_iter()
                .find(|(id, _, _)| id.get() == 1)
                .unwrap()
                .2,
            root
        );
    })
}
#[test]
fn bounded_agenda_mounts_and_teardown_release_owned_graph() {
    openapp_widgets_testkit::on_main(|| {
        {
            let source = Signal::new(doc());
            drop(mount(source, Signal::new(false)));
        }
        SignalRuntime::flush();
        let before = (SignalRuntime::signal_count(), SignalRuntime::effect_count());
        for _ in 0..2 {
            let source = Signal::new(doc());
            let readonly = Signal::new(false);
            let (mut h, view) = mount(source.clone(), readonly.clone());
            view.set_mode(ScheduleMode::Agenda);
            h.tick();
            h.tick();
            h.tick();
            h.advance(std::time::Duration::from_millis(220));
            h.tick_until_presented();
            drop(h);
            assert!(view
                .edit(ScheduleEdit::Delete(ScheduleEventId::new(1)))
                .is_err());
            drop(view);
            drop(source);
            drop(readonly);
            SignalRuntime::flush();
            assert_eq!(
                (SignalRuntime::signal_count(), SignalRuntime::effect_count()),
                before
            );
        }
        let day = date(2026, 11, 1);
        let source = Signal::new(ScheduleDocument::new(
            (1..=1000)
                .map(|id| {
                    ScheduleEvent::new(
                        ScheduleEventId::new(id),
                        format!("Event {id}"),
                        ScheduleRange::Timed(instant(day, 9, 0), instant(day, 10, 0)),
                    )
                })
                .collect(),
        ));
        let (mut h, view) = mount(source, Signal::new(false));
        view.set_mode(ScheduleMode::Agenda);
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        assert!(view.mounted_events_for_test().len() < 20);
    })
}

#[test]
fn unavailable_host_source_and_rejected_preview_do_not_leave_editable_stale_data() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let source = Signal::new(Some(doc()));
        let read = source.clone();
        let write = source.clone();
        let property = Property::new(
            "schedule",
            "Appointments",
            doc(),
            move || {
                read.get().map_or_else(
                    || PropertyValueState::Unavailable("Source disconnected".into()),
                    PropertyValueState::Value,
                )
            },
            move |expected, next| {
                if *expected
                    != write.peek().map_or_else(
                        || PropertyValueState::Unavailable("Source disconnected".into()),
                        PropertyValueState::Value,
                    )
                {
                    return Err(PropertyError::new(PropertyErrorKind::Stale, "Conflict"));
                }
                write.set(Some(next));
                Ok(())
            },
        );
        let capture = Rc::new(RefCell::new(None));
        let output = capture.clone();
        let app = WidgetApp::new_once(move || {
            let view = SchedulerView::from_property(
                property,
                date(2026, 11, 1),
                CivilTimeZone::named("America/Los_Angeles").unwrap(),
            )
            .unwrap()
            .edit_policy(|_, edit| {
                if matches!(edit, ScheduleEdit::Delete(_)) {
                    Err(PropertyError::new(
                        PropertyErrorKind::Rejected,
                        "Policy refusal",
                    ))
                } else {
                    Ok(())
                }
            });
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
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        let view = capture.borrow_mut().take().unwrap();
        assert!(view
            .preview(ScheduleEdit::Delete(ScheduleEventId::new(1)))
            .is_err());
        let event = source.peek().unwrap().events[0].clone();
        assert!(
            !view.edit(ScheduleEdit::Replace(event)).unwrap(),
            "refused preview cannot strand a gesture"
        );
        source.set(None);
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        assert!(view.projection_signal().peek().is_err());
        assert!(view.begin_create().is_err());
        assert!(h
            .ax_hits()
            .iter()
            .any(|hit| hit.announced_label.as_deref() == Some("Source disconnected")));
    })
}
#[test]
fn ten_thousand_overlaps_use_bounded_partition_and_original_ids() {
    openapp_widgets_testkit::on_main(|| {
        let day = date(2026, 11, 1);
        let start = instant(day, 9, 0);
        let source = ScheduleDocument::new(
            (1..=10_000)
                .map(|id| {
                    ScheduleEvent::new(
                        ScheduleEventId::new(id),
                        format!("Appointment {id}"),
                        ScheduleRange::Timed(start, start + 3600),
                    )
                })
                .collect(),
        );
        let now = std::time::Instant::now();
        let p = project_schedule(
            &source,
            day,
            ScheduleMode::Week,
            &CivilTimeZone::named("America/Los_Angeles").unwrap(),
        )
        .unwrap();
        assert_eq!(p.segments.len(), 10_000);
        assert_eq!(
            p.segments
                .iter()
                .map(|s| s.lane)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            10_000
        );
        assert!(p.segments.iter().all(|s| s.lanes == 10_000));
        eprintln!(
            "scheduler 10,000 overlapping occurrences: {:?}",
            now.elapsed()
        );
    })
}

#[test]
fn adjacent_short_appointments_have_separate_reachable_native_controls() {
    openapp_widgets_testkit::on_main(|| {
        let day = date(2026, 11, 1);
        let start = instant(day, 9, 0);
        let doc = ScheduleDocument::new(vec![
            ScheduleEvent::new(
                ScheduleEventId::new(1),
                "Quarter hour A",
                ScheduleRange::Timed(start, start + 900),
            ),
            ScheduleEvent::new(
                ScheduleEventId::new(2),
                "Quarter hour B",
                ScheduleRange::Timed(start + 900, start + 1800),
            ),
        ]);
        let projection = project_schedule(
            &doc,
            day,
            ScheduleMode::Day,
            &CivilTimeZone::named("America/Los_Angeles").unwrap(),
        )
        .unwrap();
        assert!(projection.segments.iter().all(|s| s.lanes == 1));
        let (mut h, view) = mount(Signal::new(doc), Signal::new(false));
        view.set_mode(ScheduleMode::Day);
        view.controller()
            .scroll_to(openapp_geo::space::Point::new(0., 600.));
        h.tick();
        h.tick();
        h.tick();
        h.advance(std::time::Duration::from_millis(220));
        h.tick_until_presented();
        let mounted = view.mounted_events_for_test();
        let rt = h.app().runtime(h.window_id()).unwrap();
        let rect = |id: u64| {
            rt.native_allocation_for_test(
                mounted
                    .iter()
                    .find(|(key, _, _)| key.get() == id)
                    .unwrap()
                    .2,
            )
            .unwrap()
        };
        let a = rect(1);
        let b = rect(2);
        assert!(
            a.origin.x + a.size.width <= b.origin.x
                || b.origin.x + b.size.width <= a.origin.x
                || a.origin.y + a.size.height <= b.origin.y
                || b.origin.y + b.size.height <= a.origin.y,
            "short-event minimum controls must not occlude each other"
        );
    })
}
