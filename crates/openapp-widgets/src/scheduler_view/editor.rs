use super::*;
use crate::{form_field, ButtonVariant, PropertyErrorKind, PropertyValueState};

fn draft_from_event(
    s: &State,
    event: ScheduleEvent,
    revision: u64,
) -> Result<ScheduleDraft, PropertyError> {
    let zone = s.zone.get();
    let (start, end) = match event.range {
        ScheduleRange::Timed(a, b) => (
            zone.at_instant(a).map_err(zone_error)?.date_time(),
            zone.at_instant(b).map_err(zone_error)?.date_time(),
        ),
        ScheduleRange::AllDay(a, b) => (
            DateTime::new(a, Time::default()),
            DateTime::new(b, Time::default()),
        ),
    };
    let mut draft = ScheduleDraft::new(event, start, end, revision);
    if let ScheduleRange::Timed(a, b) = draft.event.range {
        let choose = |civil, instant| {
            zone.resolve_local(civil)
                .ok()
                .map_or(ScheduleFold::RequireChoice, |r| match r {
                    openapp_civil::LocalResolution::Fold(first, _)
                        if first.unix_seconds() == instant =>
                    {
                        ScheduleFold::Earlier
                    }
                    openapp_civil::LocalResolution::Fold(_, _) => ScheduleFold::Later,
                    _ => ScheduleFold::RequireChoice,
                })
        };
        draft.start_fold = choose(start, a);
        draft.end_fold = choose(end, b);
    }
    Ok(draft)
}
fn read_draft(weak: &Weak<State>) -> PropertyValueState<ScheduleDraft> {
    let Some(s) = weak.upgrade() else {
        return PropertyValueState::Unavailable(crate::bundled_i18n::message("schedule-retired"));
    };
    let result = (|| {
        let doc = s.edit.source()?;
        if let Some(id) = s.creating.get() {
            let zone = s.zone.get();
            let day = zone.day(s.anchor.get()).map_err(zone_error)?;
            if day.is_skipped() {
                return Err(error(PropertyErrorKind::LocalTime, "schedule-skipped"));
            }
            let local = DateTime::new(s.anchor.get(), Time::from_hms(9, 0, 0));
            let start = resolve_schedule_local(&s.zone.get(), local, ScheduleFold::Earlier)
                .unwrap_or(day.start());
            let mut draft = draft_from_event(
                &s,
                ScheduleEvent::new(
                    id,
                    crate::bundled_i18n::message("schedule-new"),
                    ScheduleRange::Timed(start, start + 3600),
                ),
                doc.revision,
            )?;
            draft.start = local;
            draft.end = DateTime::new(local.date, Time::from_hms(10, 0, 0));
            Ok(draft)
        } else {
            let id = s
                .selected
                .get()
                .ok_or_else(|| error(PropertyErrorKind::NoTarget, "schedule-select"))?;
            let event = doc
                .events
                .iter()
                .find(|e| e.id == id)
                .cloned()
                .ok_or_else(|| error(PropertyErrorKind::Missing, "schedule-missing"))?;
            draft_from_event(&s, event, doc.revision)
        }
    })();
    match result {
        Ok(v) => PropertyValueState::Value(v),
        Err(e) => PropertyValueState::Unavailable(e.message().to_owned()),
    }
}
pub(super) fn build(handle: &SchedulerViewHandle) -> impl Widget {
    let weak = Rc::downgrade(&handle.st());
    let read = weak.clone();
    let apply = weak.clone();
    let seed = ScheduleDraft::new(
        ScheduleEvent::new(
            crate::ScheduleEventId::new(0),
            "",
            ScheduleRange::AllDay(
                handle.st().anchor.peek(),
                handle.st().anchor.peek().add_days(1),
            ),
        ),
        DateTime::new(handle.st().anchor.peek(), Time::default()),
        DateTime::new(handle.st().anchor.peek().add_days(1), Time::default()),
        0,
    );
    let session = Property::new(
        "schedule-event",
        crate::bundled_i18n::live_message("schedule-edit-event"),
        seed,
        move || read_draft(&read),
        move |expected, next| {
            let s = apply
                .upgrade()
                .ok_or_else(|| error(PropertyErrorKind::Retired, "schedule-retired"))?;
            if *expected != read_draft(&Rc::downgrade(&s)) {
                return Err(error(PropertyErrorKind::Stale, "schedule-conflict"));
            }
            let mut event = next.event.clone();
            event.range = if next.all_day {
                ScheduleRange::AllDay(next.start.date, next.end.date)
            } else {
                ScheduleRange::Timed(
                    resolve_schedule_local(&s.zone.peek(), next.start, next.start_fold)?,
                    resolve_schedule_local(&s.zone.peek(), next.end, next.end_fold)?,
                )
            };
            let edit = if s.creating.peek() == Some(event.id) {
                ScheduleEdit::Create(event.clone())
            } else {
                ScheduleEdit::Replace(event.clone())
            };
            s.command(edit, Some(next.revision))?;
            s.creating.set_if_changed(None);
            s.selected.set_if_changed(Some(event.id));
            Ok(())
        },
    );
    *handle.st().editor.borrow_mut() = Some(session.clone());
    let draft = session.draft_cell();
    let title =
        crate::text_field_bound(draft.project(|d| d.event.title.clone(), |d, v| d.event.title = v))
            .accessibility_label(crate::bundled_i18n::live_message("schedule-event-title"));
    let preparation = title.handle().preparation();
    let start_date = crate::date_picker(draft.project(
        |d| Some(d.start.date),
        |d, v| {
            if let Some(v) = v {
                d.start.date = v
            }
        },
    ))
    .accessibility_label(crate::bundled_i18n::live_message("schedule-start-date"));
    let start_time = crate::time_picker(draft.project(|d| d.start.time, |d, v| d.start.time = v))
        .seconds(true)
        .accessibility_label(crate::bundled_i18n::live_message("schedule-start-time"));
    let end_date = crate::date_picker(draft.project(
        |d| Some(d.end.date),
        |d, v| {
            if let Some(v) = v {
                d.end.date = v
            }
        },
    ))
    .accessibility_label(crate::bundled_i18n::live_message("schedule-end-date"));
    let end_time = crate::time_picker(draft.project(|d| d.end.time, |d, v| d.end.time = v))
        .seconds(true)
        .accessibility_label(crate::bundled_i18n::live_message("schedule-end-time"));
    let choices = || {
        vec![
            (
                ScheduleFold::RequireChoice,
                crate::bundled_i18n::live_message("schedule-require-choice"),
            ),
            (
                ScheduleFold::Earlier,
                crate::bundled_i18n::live_message("schedule-earlier"),
            ),
            (
                ScheduleFold::Later,
                crate::bundled_i18n::live_message("schedule-later"),
            ),
        ]
    };
    let fold_text = |start: bool| {
        MaybeSignal::computed({
            let weak = weak.clone();
            let draft = draft.clone();
            move || {
                let Some(s) = weak.upgrade() else {
                    return String::new();
                };
                let d = draft.get();
                let civil = if start { d.start } else { d.end };
                s.zone
                    .get()
                    .resolve_local(civil)
                    .ok()
                    .map_or_else(String::new, |r| match r {
                        openapp_civil::LocalResolution::Fold(a, b) => crate::bundled_i18n::tr!(
                            "schedule-fold-choice",
                            label = crate::bundled_i18n::message("schedule-fold"),
                            earlier = super::surface::instant_label(a, &s.label_locale()),
                            earlier_unix = openapp_i18n::format::value(
                                &openapp_i18n::format::Value::integer(
                                    i128::from(a.unix_seconds()),
                                    false,
                                ),
                                &s.label_locale(),
                            ),
                            later = super::surface::instant_label(b, &s.label_locale()),
                            later_unix = openapp_i18n::format::value(
                                &openapp_i18n::format::Value::integer(
                                    i128::from(b.unix_seconds()),
                                    false,
                                ),
                                &s.label_locale(),
                            )
                        )
                        .into_owned(),
                        openapp_civil::LocalResolution::Gap => {
                            crate::bundled_i18n::message("schedule-gap")
                        }
                        _ => String::new(),
                    })
            }
        })
    };
    let content = column()
        .gap(8.)
        .child(title.build())
        .child(crate::checkbox(
            crate::bundled_i18n::live_message("schedule-all-day"),
            draft.project(|d| d.all_day, |d, v| d.all_day = v),
        ))
        .child(form_field(
            crate::bundled_i18n::live_message("schedule-start"),
            None,
            Signal::new(String::new()).read_only(),
            crate::toolbar().child(start_date).child(start_time),
        ))
        .child(
            crate::dropdown(draft.project(|d| d.start_fold, |d, v| d.start_fold = v))
                .options(choices())
                .accessibility_label(crate::bundled_i18n::live_message("schedule-start-fold")),
        )
        .child(text(fold_text(true)).max_lines(3))
        .child(form_field(
            crate::bundled_i18n::live_message("schedule-end"),
            None,
            Signal::new(String::new()).read_only(),
            crate::toolbar().child(end_date).child(end_time),
        ))
        .child(
            crate::dropdown(draft.project(|d| d.end_fold, |d, v| d.end_fold = v))
                .options(choices())
                .accessibility_label(crate::bundled_i18n::live_message("schedule-end-fold")),
        )
        .child(text(fold_text(false)).max_lines(3));
    let editor = session
        .editor(content, Some(preparation))
        .disabled(MaybeSignal::computed({
            let weak = weak.clone();
            move || {
                weak.upgrade().is_none_or(|s| {
                    s.gate.is_read_only()
                        || !s.projection.get().is_ok_and(|p| p.complete)
                        || s.selected.get().is_some_and(|id| {
                            s.edit
                                .document()
                                .events
                                .iter()
                                .any(|e| e.id == id && e.locked)
                        })
                })
            }
        }));
    let delete = crate::button(crate::bundled_i18n::live_message("schedule-delete"))
        .variant(ButtonVariant::Destructive);
    delete.clicked().listen({
        let weak = weak.clone();
        move |_| {
            if let Some(s) = weak.upgrade() {
                if let Some(id) = s.selected.peek() {
                    match s.command(ScheduleEdit::Delete(id), None) {
                        Ok(_) => {
                            s.selected.set_if_changed(None);
                            if let Some(editor) = s.editor.borrow().as_ref() {
                                editor.cancel()
                            }
                        }
                        Err(e) => s.edit.property.report_error(e),
                    }
                }
            }
        }
    });
    crate::disclosure_group(
        crate::bundled_i18n::live_message("schedule-edit-event"),
        handle.st().editor_open.clone(),
    )
    .body(
        // Disclosure measures cap-free content with preferred size unpinned.
        // This viewport needs an intrinsic floor because its scroll child fills.
        crate::container()
            .min_height(340.)
            .height(340.)
            .body(crate::scroll_area(column().child(editor).child(delete)).fill()),
    )
    .animate(false)
    .flex_shrink(0.)
}
fn command(
    handle: SchedulerViewHandle,
    key: &'static str,
    action: impl Fn(&SchedulerViewHandle) -> Result<(), PropertyError> + 'static,
) -> crate::Button {
    let button =
        crate::button(crate::bundled_i18n::live_message(key)).variant(ButtonVariant::Toolbar);
    button.clicked().listen(move |_| {
        if let Err(e) = action(&handle) {
            handle.st().edit.property.report_error(e)
        }
    });
    button
}
pub(super) fn controls(handle: &SchedulerViewHandle) -> impl Widget {
    let start = handle.clone();
    let previous = command(handle.clone(), "schedule-previous", |h| {
        let delta = if h.st().mode.peek() == ScheduleMode::Day {
            -1
        } else {
            -7
        };
        h.set_anchor(h.st().anchor.peek().add_days(delta))
    });
    let next = command(handle.clone(), "schedule-next", |h| {
        let delta = if h.st().mode.peek() == ScheduleMode::Day {
            1
        } else {
            7
        };
        h.set_anchor(h.st().anchor.peek().add_days(delta))
    });
    // The native date selector writes a view setting, never occurrence data,
    // through the same checked command as Previous/Next: a date whose window
    // cannot be projected is refused and reported, and the picker keeps the
    // shown date.
    let shown = handle.st().anchor.clone();
    let pick = handle.clone();
    let date = crate::date_picker(openapp_signals::SignalBinding::with_writer(
        openapp_signals::derived(move || Some(shown.get())),
        move |date: Option<CalendarDate>| {
            let Some(date) = date else {
                return false;
            };
            match pick.set_anchor(date) {
                Ok(()) => true,
                Err(e) => {
                    pick.st().edit.property.report_error(e);
                    false
                }
            }
        },
    ))
    .accessibility_label(crate::bundled_i18n::live_message("schedule-date"));
    let mode = crate::dropdown(handle.st().mode.clone())
        .options(vec![
            (
                ScheduleMode::Agenda,
                crate::bundled_i18n::live_message("schedule-agenda"),
            ),
            (
                ScheduleMode::Day,
                crate::bundled_i18n::live_message("schedule-day"),
            ),
            (
                ScheduleMode::Week,
                crate::bundled_i18n::live_message("schedule-week"),
            ),
        ])
        .accessibility_label(crate::bundled_i18n::live_message("schedule-mode"));
    let read = handle.clone();
    let write = handle.clone();
    let zone = Property::new(
        "schedule-zone",
        crate::bundled_i18n::live_message("schedule-zone"),
        handle.st().zone.peek().name().to_owned(),
        move || PropertyValueState::Value(read.st().zone.get().name().to_owned()),
        move |_, zone: String| {
            write.set_display_zone(CivilTimeZone::named(&zone).map_err(zone_error)?)
        },
    );
    let create = command(handle.clone(), "schedule-create", |h| {
        h.begin_create().map(|_| ())
    });
    let previous_date = command(handle.clone(), "schedule-move-previous", |h| {
        move_date(h, -1)
    });
    let next_date = command(handle.clone(), "schedule-move-next", |h| move_date(h, 1));
    let increase = command(handle.clone(), "schedule-extend", |h| resize(h, 900));
    let decrease = command(handle.clone(), "schedule-shorten", |h| resize(h, -900));
    let toolbar = crate::toolbar()
        .width(openapp_style::Dimension::Percent(1.))
        .child(previous)
        .child(date)
        .child(next)
        .child(mode)
        .child(create)
        .child(previous_date)
        .child(next_date)
        .child(increase)
        .child(decrease);
    let zone_view = crate::disclosure_group(
        crate::bundled_i18n::live_message("schedule-zone"),
        Signal::new(false),
    )
    .body(zone.text());
    let caption = text(MaybeSignal::computed(move || {
        crate::bundled_i18n::tr!(
            "schedule-caption",
            date = super::surface::date_label(start.st().anchor.get(), &start.st().label_locale(),),
            zone = start.st().zone.get().name().to_owned()
        )
        .into_owned()
    }));
    column().child(toolbar).child(caption).child(zone_view)
}
fn move_date(h: &SchedulerViewHandle, days: i64) -> Result<(), PropertyError> {
    let doc = h.document()?;
    let id = h
        .st()
        .selected
        .peek()
        .ok_or_else(|| error(PropertyErrorKind::NoTarget, "schedule-select"))?;
    let event = doc
        .events
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| error(PropertyErrorKind::Missing, "schedule-missing"))?;
    let start = match event.range {
        ScheduleRange::Timed(a, _) => h
            .st()
            .zone
            .peek()
            .at_instant(a)
            .map_err(zone_error)?
            .date_time(),
        ScheduleRange::AllDay(a, _) => DateTime::new(a, Time::default()),
    };
    h.edit(ScheduleEdit::Move(
        id,
        DateTime::new(start.date.add_days(days), start.time),
        ScheduleFold::RequireChoice,
    ))
    .map(|_| ())
}
fn resize(h: &SchedulerViewHandle, seconds: i64) -> Result<(), PropertyError> {
    let doc = h.document()?;
    let id = h
        .st()
        .selected
        .peek()
        .ok_or_else(|| error(PropertyErrorKind::NoTarget, "schedule-select"))?;
    let event = doc
        .events
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| error(PropertyErrorKind::Missing, "schedule-missing"))?;
    let range = match event.range {
        ScheduleRange::Timed(a, b) => ScheduleRange::Timed(
            a,
            b.checked_add(seconds)
                .ok_or_else(|| error(PropertyErrorKind::Invalid, "schedule-invalid"))?,
        ),
        ScheduleRange::AllDay(a, b) => {
            ScheduleRange::AllDay(a, b.add_days(if seconds > 0 { 1 } else { -1 }))
        }
    };
    h.edit(ScheduleEdit::Resize(id, range)).map(|_| ())
}
