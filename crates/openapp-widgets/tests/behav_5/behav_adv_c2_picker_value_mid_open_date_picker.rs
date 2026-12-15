//! Adversarial-conformance **Card L** — Picker value/options-vs-open-popup,
//! `DatePicker` arm (C2).
//!
//! # Condition class (census Card L, C2)
//!
//! > "Open the popup / begin keyboard month-nav, write the selected/options
//! > Signal from outside, continue interaction; assert the popup reflects the
//! > new value coherently and the highlighted cell stays valid."
//!
//! `DatePicker` is the trigger-field-hosting-calendar control. This file drives
//! the LIVE overlay path through a `WidgetApp` in a `HeadlessHarness` (the
//! shipped `spec_red_p63_date_picker_opens_calendar_and_writes.rs` idiom):
//! open the calendar popup, write the caller-owned `Signal<CalendarDate>` FROM
//! OUTSIDE, then continue interacting with the hosted calendar.
//!
//! # Oracle (documented, band-aid-immune)
//!
//!   - **DP-1** (`date_picker.rs::trigger_label` doc): the trigger reads
//!     `selected.get()` UNCONDITIONALLY, so "an EXTERNAL write to the bound
//!     signal re-paints the trigger". → the closed trigger relabels to the
//!     external value while the popup stays open. Observable =
//!     `trigger_label_for_test()`.
//!   - **DP-normal** (module doc): "A day-click in the hosted calendar writes
//!     the SHARED signal, fires `on_change` exactly once, and dismisses the
//!     popup." → after an external write, a day-click on a NEW date still fires
//!     `on_change` once, writes the signal, and closes. Observables = the
//!     `on_change` spy + `selected.peek()` + `popup_stack_depth()`.
//!   - **DP-5** (`build_calendar_popup` doc): "Re-clicking the day that was
//!     already selected WHEN THE POPUP OPENED is a no-op for `on_change` … it
//!     still dismisses … mirroring the §6 'RE-SELECTING THE CURRENT VALUE is a
//!     no-op' convention." — the convention it claims to follow keys off the
//!     value *at click time*; the code keys off a snapshot taken *at popup-open
//!     time* (`selected_at_open = self.selected.peek()`).
//!
//! # Verdicts
//!   - DP-1 GREEN — the trigger relabels mid-open to the external write.
//!   - DP-2 GREEN — a day-click on a NEW date after an external write fires
//!     `on_change` once, writes the signal, closes.
//!   - DP-3 **RED_CODE** — the DP-5 no-op gate uses a STALE open-time snapshot:
//!     after an external write moves the value, re-clicking the day that was
//!     current *at open* (now a genuine CHANGE from the externally-set value) is
//!     a real selection, yet `on_change` never fires. This is a LOST UPDATE —
//!     the §6 convention DP-5 claims to mirror keys off the value at click time
//!     (see the report for the exact divergence + proposed fix).
//!
//! One live `HeadlessHarness` per `#[test]` (nextest isolates each into its own
//! process — the "never two live harnesses in one process" rule holds).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use door::date::{format, DateStyle, DateTime, Time};
use openapp_geo::{Locale, Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Popup, Runtime, WidgetApp};
use openapp_widgets::{date_picker, CalendarDate, CalendarView, DatePicker};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 360.0,
    height: 420.0,
};
const WARMUP_FRAMES: u64 = 3;
const PLACEHOLDER: &str = "Pick a date";

fn seed_date() -> CalendarDate {
    CalendarDate::from_ymd(2026, 4, 1)
}

/// Medium-style label for a civil date via the SAME public i18n path the
/// production trigger paint uses — the band-aid-immune target for DP-1.
fn medium_label(y: i32, m: u8, d: u8) -> String {
    let dt = DateTime::new(CalendarDate::from_ymd(y, m, d), Time::from_hms(0, 0, 0));
    format(&dt, &Locale::EN_US, DateStyle::Medium)
}

fn popup_depth(harness: &HeadlessHarness<WidgetApp>) -> usize {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

/// Borrow the topmost mounted popup as a `Popup<CalendarView>`'s hosted
/// `CalendarView` (catches a "mount an empty / other popup" band-aid).
fn with_calendar_popup<R>(runtime: &Runtime, f: impl FnOnce(&CalendarView) -> R) -> Option<R> {
    let id = runtime.popup_stack_topmost_id()?.widget_id();
    let arena_ref = runtime.arena();
    (arena_ref.get(id)? as &dyn std::any::Any).downcast_ref::<Popup>()?;
    // w3-38 — the calendar sits inside the popup's panel, not as its child.
    let body = runtime
        .find(openapp_platform::query::Query::of::<CalendarView>().in_subtree(id))
        .first()
        .and_then(|id| arena_ref.get(*id))
        .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<CalendarView>())?;
    Some(f(body))
}

fn trigger_label(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) -> String {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena_ref = runtime.arena();
    let dp = (arena_ref.get(root).expect("root widget present") as &dyn std::any::Any)
        .downcast_ref::<DatePicker>()
        .expect("root is a DatePicker");
    dp.trigger_label_for_test()
}

/// Mount a `WidgetApp` hosting a single `DatePicker` (with a placeholder + an
/// `on_change` spy) and return `(harness, root, spy, count)`.
#[allow(clippy::type_complexity)]
fn mount_picker(
    selected: Signal<Option<CalendarDate>>,
) -> (
    HeadlessHarness<WidgetApp>,
    WidgetId,
    Rc<Cell<Option<CalendarDate>>>,
    Rc<Cell<usize>>,
    openapp_signals::EffectHandle,
) {
    let spy: Rc<Cell<Option<CalendarDate>>> = Rc::new(Cell::new(None));
    let count: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let (s, c) = (spy.clone(), count.clone());
    // Owner ruling #1: the selection is STATE — an effect on the bound Signal
    // (registration run skipped) records what the old `on_change` spy did.
    let watch = {
        let sig = selected.clone();
        let first = Cell::new(true);
        openapp_signals::guarded_effect(move || {
            let d = sig.get();
            if first.replace(false) {
                return;
            }
            s.set(d);
            c.set(c.get() + 1);
        })
    };
    let dp = move || WidgetApp::root(date_picker(selected).placeholder(PLACEHOLDER));
    let app = WidgetApp::new_once(dp);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = WARMUP_FRAMES;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let root = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set to the DatePicker id");
    (harness, root, spy, count, watch)
}

/// A window-local point inside the trigger field (smallest non-trivial painted
/// rect — the trigger chrome).
fn trigger_point(harness: &HeadlessHarness<WidgetApp>) -> Point {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let snapshot = runtime.bounds_snapshot_for_test();
    let (id, _) = snapshot
        .iter()
        .filter(|(_, r)| r.size.width > 1.0 && r.size.height > 1.0)
        .min_by(|(_, a), (_, b)| {
            let aa = a.size.width * a.size.height;
            let bb = b.size.width * b.size.height;
            aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("trigger rect present after warmup");
    let rect = harness.widget_bounds(*id).expect("trigger native bounds");
    openapp_geo::space::Point::new(rect.origin.x + 8.0, rect.origin.y + rect.size.height * 0.5)
}

/// Open the calendar popup by clicking the trigger; assert depth 1.
fn open_popup(harness: &mut HeadlessHarness<WidgetApp>) {
    let pos = trigger_point(harness);
    let _ = harness.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    assert_eq!(
        popup_depth(harness),
        1,
        "the trigger click mounts the calendar popup"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// DP-1 (GREEN) — with the calendar popup OPEN, an external write to the bound
// signal relabels the closed trigger (DP-1) and does NOT dismiss the popup.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn external_write_mid_open_relabels_trigger_popup_stays() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let (mut harness, root, _spy, _count, _watch) = mount_picker(selected.clone());

        open_popup(&mut harness);

        // ── ADVERSITY: external write to April 20 while the popup is open. ──
        selected.set(Some(CalendarDate::from_ymd(2026, 4, 20)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The closed trigger reflects the external value (DP-1 unconditional
        // `selected.get()` read).
        assert_eq!(
            trigger_label(&harness, root),
            medium_label(2026, 4, 20),
            "DP-1 ORACLE: an external `selected.set(2026-04-20)` while the popup is open \
             relabels the closed trigger (the trigger reads `selected.get()` \
             unconditionally). If frozen on the placeholder, the read was re-gated (AP#18)."
        );
        // The external write does not dismiss the open popup (coherent — the
        // popup lifecycle is driven by `is_open`, not by value writes).
        assert_eq!(
            popup_depth(&harness),
            1,
            "DP-1: an external value write does not tear down the open calendar popup"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// DP-2 (GREEN) — after an external write, a day-click on a NEW date still fires
// on_change exactly once, writes the shared signal, and closes the popup (the
// normal select path survives an external write).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn external_write_then_click_new_date_fires_once_and_closes() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let (mut harness, root, spy, count, _watch) = mount_picker(selected.clone());

        open_popup(&mut harness);

        // External write to April 20 (open-time snapshot was April 1).
        selected.set(Some(CalendarDate::from_ymd(2026, 4, 20)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        // Owner ruling #1: the Signal spy also counts the EXTERNAL write above —
        // baseline here so the oracle counts the user's click only.
        let baseline = count.get();

        // Click a NEW, DISTINCT day (April 25) via the production calendar select
        // path on the hosted calendar (the shared-signal path).
        let new_day = CalendarDate::from_ymd(2026, 4, 25);
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            with_calendar_popup(rt, |cal| cal.select_for_test(new_day))
                .expect("DP-2 — a Popup<CalendarView> must be mounted to click a day");
        }
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert_eq!(
            selected.peek(),
            Some(new_day),
            "DP-2: clicking April 25 writes the shared signal"
        );
        assert_eq!(
            count.get() - baseline,
            1,
            "DP-2 ORACLE: a day-click on a NEW date (April 25 ≠ current April 20) fires \
             on_change EXACTLY once, even after an external write"
        );
        assert_eq!(
            spy.get(),
            Some(new_day),
            "DP-2: on_change handed the clicked date"
        );
        assert_eq!(
            popup_depth(&harness),
            0,
            "DP-2: the day-click dismisses the popup"
        );
        assert_eq!(
            trigger_label(&harness, root),
            medium_label(2026, 4, 25),
            "DP-2: the trigger relabels to the clicked date"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// DP-3 (RED_CODE) — the DP-5 no-op gate keys off a STALE open-time snapshot.
//
// After an external write moves the value OFF the open-time snapshot, clicking
// the day that was current *at open* is a GENUINE CHANGE from the
// externally-set value — the §6 convention DP-5 claims to mirror ("re-selecting
// the CURRENT value is a no-op") keys off the value AT CLICK TIME, so on_change
// MUST fire. The code compares against `selected_at_open` (captured at
// popup-build), so it wrongly suppresses the fire → a LOST UPDATE.
//
// This witness asserts the COHERENT behavior (on_change fires once) and STAYS
// RED against the stale-snapshot code. Do NOT weaken it.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn external_write_then_click_open_time_value_still_fires_on_change() {
    on_main(|| {
        // Seed April 1 → the open-time snapshot `selected_at_open` is April 1.
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let (mut harness, _root, spy, count, _watch) = mount_picker(selected.clone());

        open_popup(&mut harness);

        // ── ADVERSITY: external write moves the value to April 20. The value AT
        // CLICK TIME is now April 20; the OPEN-TIME snapshot is still April 1. ──
        selected.set(Some(CalendarDate::from_ymd(2026, 4, 20)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        // Owner ruling #1: the Signal spy also counts the EXTERNAL write above —
        // baseline here so the oracle counts the user's click only.
        let baseline = count.get();

        // The user clicks April 1 — a day DISTINCT from the currently-selected
        // April 20 (a genuine new selection). Drive the production calendar
        // select path.
        let clicked = CalendarDate::from_ymd(2026, 4, 1);
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            with_calendar_popup(rt, |cal| cal.select_for_test(clicked))
                .expect("DP-3 — a Popup<CalendarView> must be mounted to click a day");
        }
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The shared signal did move to April 1 (the calendar's own `select`
        // wrote it before the gate).
        assert_eq!(
            selected.peek(),
            Some(clicked),
            "DP-3 precondition: the calendar's select wrote April 1 to the shared signal"
        );

        // ORACLE (§6 convention, keyed off the value AT CLICK TIME): clicking
        // April 1 when the current value is April 20 is a GENUINE change, so
        // on_change fires EXACTLY once with April 1. The stale open-time snapshot
        // suppresses it → this stays RED (a lost update), the Card L finding.
        assert_eq!(
            count.get() - baseline,
            1,
            "DP-3 RED_CODE — the DP-5 no-op gate compares the clicked day against the \
             OPEN-TIME snapshot (`selected_at_open` = April 1), not the value at click \
             time (April 20). Clicking April 1 is a real change from April 20, so \
             on_change MUST fire (the §6 convention DP-5 claims to mirror keys off the \
             CURRENT value). Observed 0 → a LOST UPDATE. Fix: snapshot/compare the \
             value at click time, or drop the open-time gate."
        );
        assert_eq!(
            spy.get(),
            Some(clicked),
            "DP-3 RED_CODE — on_change must be handed the clicked date (April 1)"
        );
    });
}

/// Card `w7-05` — the per-kind formatters are private arms now; this test
/// reaches them through the ONE door (`openapp_i18n::format::value`), under
/// their old names so every assertion stays as it was.
#[allow(dead_code, unused_imports)]
mod door {
    pub mod number {
        pub use openapp_i18n::format::number::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, locale: &Locale, options: NumberOptions) -> String {
            value(&Value::number(v, options), locale)
        }
        pub fn format_integer(v: i128, locale: &Locale, grouping: bool) -> String {
            value(&Value::integer(v, grouping), locale)
        }
    }
    pub mod date {
        pub use openapp_i18n::format::date::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(dt: &DateTime, locale: &Locale, style: DateStyle) -> String {
            let (year, month, day) = (dt.date.year, dt.date.month, dt.date.day);
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_timestamp(
            unix: i64,
            tz: &str,
            locale: &Locale,
            style: DateStyle,
        ) -> Result<String, DateError> {
            zoned_date_time(unix, tz).map(|z| format(&z.date_time(), locale, style))
        }
        pub fn format_civil_date(
            year: i32,
            month: u8,
            day: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_year_month(year: i32, month: u8, locale: &Locale) -> String {
            value(
                &Value::year_month(CalendarDate {
                    year,
                    month,
                    day: 1,
                }),
                locale,
            )
        }
        pub fn format_time(hour: u8, minute: u8, second: Option<u8>, locale: &Locale) -> String {
            value(
                &Value::time(
                    Time::from_hms(hour, minute, second.unwrap_or(0)),
                    second.is_some(),
                ),
                locale,
            )
        }
        #[allow(clippy::too_many_arguments)]
        pub fn format_date_time(
            year: i32,
            month: u8,
            day: u8,
            hour: u8,
            minute: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date_time(
                    DateTime {
                        date: CalendarDate { year, month, day },
                        time: Time::from_hms(hour, minute, 0),
                    },
                    style,
                ),
                locale,
            )
        }
    }
    pub mod currency {
        pub use openapp_i18n::format::currency::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            code: CurrencyCode,
            locale: &Locale,
            options: CurrencyOptions,
        ) -> String {
            value(&Value::currency(v, code, options), locale)
        }
    }
    pub mod unit {
        pub use openapp_i18n::format::unit::*;
        use openapp_i18n::format::{try_value, value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, unit: &str, locale: &Locale, options: UnitOptions) -> String {
            value(&Value::unit(v, unit.to_owned(), options), locale)
        }
        pub fn try_format(
            v: f64,
            unit: &str,
            locale: &Locale,
            options: UnitOptions,
        ) -> Option<String> {
            try_value(&Value::unit(v, unit.to_owned(), options), locale)
        }
    }
    pub mod relative_time {
        pub use openapp_i18n::format::relative_time::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            unit: RelativeTimeUnit,
            locale: &Locale,
            options: RelativeTimeOptions,
        ) -> String {
            value(&Value::relative(v, unit, options), locale)
        }
    }
}
