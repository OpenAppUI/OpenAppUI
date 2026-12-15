//! **Phase 6.3 hardening — `DatePicker` reactive / locale / idempotency
//! regressions (DP-1, DP-2, DP-5).**
//!
//! Band-aid-immune behavioral witnesses for the three confirmed `date_picker`
//! defects. Every observable is REAL runtime / signal state (the bound
//! `Signal<CalendarDate>` via `peek`, the closed-trigger label via the
//! `trigger_label_for_test` seam, an `on_change` spy count), driven through the
//! LIVE overlay path in a `WidgetApp` / `HeadlessHarness` (the same mechanism
//! the `spec_red_p63_date_picker_opens_calendar_and_writes` umbrella uses).
//!
//! ─────────────────────────────────────────────────────────────────────────
//! ## DP-1 — an EXTERNAL/programmatic write to the bound `selected` signal
//!          re-labels the closed trigger (no popup day-click).
//!
//! Before the fix, `trigger_label()` returned `String::new()` (→ placeholder)
//! whenever the write-once `has_selection` Cell was false, RETURNING BEFORE it
//! ever read `self.selected.get()` — so the trigger paint never subscribed to
//! the bound signal AND discarded its value. An app writing the caller-owned
//! signal programmatically (a "Today" button, a model load, a form reset,
//! two-way binding) was silently frozen on the placeholder. The fix reads
//! `selected.get()` UNCONDITIONALLY (subscribing) and surfaces any value that
//! has moved off the construction seed.
//!
//! **AP#18:** re-gating the read behind the `has_selection` early return (the
//! pre-fix code) re-freezes the trigger on the placeholder → RED.
//!
//! ## DP-2 — the closed-trigger label honors the app locale (it was hard-locked
//!          to en-US) and re-paints on a runtime locale switch.
//!
//! `trigger_label()` formatted with a private `locale` field hard-seeded to
//! `Locale::default()` (en-US) with no builder and no signal subscription, so a
//! French app rendered a French calendar header but an en-US trigger. The fix
//! resolves the locale from `openapp_i18n::format_locale_signal()` (the same
//! reactive source the `CalendarView` header uses).
//!
//! **AP#18:** reverting to the frozen `Locale::default()` renders the en-US
//! label under a French locale → RED.
//!
//! ## DP-5 — re-selecting the ALREADY-selected day is a no-op for `on_change`
//!          (no spurious re-fire), mirroring the §6 convention the sibling
//!          `DropdownBody::select` / `RadioGroup::select` follow.
//!
//! The popup selection callback fired `on_change` on EVERY day-click with no
//! equality guard. Re-opening and clicking the day that was already selected
//! re-fired the app's `on_change` (a redundant network save / validation /
//! navigation). The fix snapshots the selection at popup-build time and skips
//! the `on_change` re-fire when the clicked day equals it (still dismissing).
//!
//! **AP#18:** removing the `if date == selected_at_open { .. return; }` gate
//! re-fires `on_change` (count 1 → 2) → RED.
//!
//! # DO NOT weaken / `#[ignore]` / delete these assertions.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Locale, Point, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use door::date::{format, DateStyle, DateTime, Time};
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

/// The Medium-style label for `date` in `locale`, via the SAME public
/// `openapp_i18n::format::date::format` the production trigger paint calls.
fn medium_label(date: CalendarDate, locale: &Locale) -> String {
    let dt = DateTime::new(
        CalendarDate::from_ymd(date.year, date.month, date.day),
        Time::from_hms(0, 0, 0),
    );
    format(&dt, locale, DateStyle::Medium)
}

fn popup_depth(harness: &HeadlessHarness<WidgetApp>) -> usize {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

fn with_calendar_popup<R>(runtime: &Runtime, f: impl FnOnce(&CalendarView) -> R) -> Option<R> {
    let id = runtime.popup_stack_topmost_id()?.widget_id();
    let arena_ref = runtime.arena();
    // phase7.3-popup-arena-migration — a MOUNTED `Popup` has drained its
    // content into the arena, so the calendar body is a first-class arena node
    // reached via the popup's child id, NOT a typed `Popup.content` field.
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

/// Mount a `WidgetApp` hosting a single `DatePicker` bound to `selected`, with an
/// `on_change` spy, the fixed placeholder, run `WARMUP_FRAMES` ticks, return
/// `(harness, root)`.
fn mount_picker_app(
    selected: Signal<Option<CalendarDate>>,
    on_change_count: Rc<Cell<usize>>,
) -> (
    HeadlessHarness<WidgetApp>,
    WidgetId,
    openapp_signals::EffectHandle,
) {
    // Owner ruling #1: the selection is STATE — an effect on the bound Signal
    // (registration run skipped) counts what the old `on_change` spy counted.
    // The handle is returned so the caller keeps the spy alive.
    let watch = {
        let sig = selected.clone();
        let first = Cell::new(true);
        openapp_signals::guarded_effect(move || {
            let _ = sig.get();
            if first.replace(false) {
                return;
            }
            on_change_count.set(on_change_count.get() + 1);
        })
    };
    let dp = || WidgetApp::root(date_picker(selected).placeholder(PLACEHOLDER));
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
        .expect("MAIN runtime after WidgetApp::new")
        .root()
        .expect("root set to the DatePicker id");
    (harness, root, watch)
}

/// A window-local point inside the trigger field (the smallest non-trivial rect
/// is the trigger chrome — mirrors the umbrella witness's `trigger_point`).
fn trigger_point(harness: &HeadlessHarness<WidgetApp>) -> Point {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let snapshot = runtime.bounds_snapshot_for_test();
    let rect: Rect = snapshot
        .iter()
        .map(|(_, r)| *r)
        .filter(|r| r.size.width > 1.0 && r.size.height > 1.0)
        .min_by(|a, b| {
            let aa = a.size.width * a.size.height;
            let bb = b.size.width * b.size.height;
            aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("trigger rect present after warmup");
    openapp_geo::space::Point::new(rect.origin.x + 8.0, rect.origin.y + rect.size.height * 0.5)
}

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
}

/// Click `date` in the currently-mounted `Popup<CalendarView>` via the
/// production `select` path the pointer arm calls.
fn click_day(harness: &mut HeadlessHarness<WidgetApp>, date: CalendarDate) {
    {
        let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
        with_calendar_popup(rt, |cal| cal.select_for_test(date))
            .expect("a Popup<CalendarView> must be mounted to click a day");
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
}

// ─────────────────────────────────────────────────────────────────────────
// DP-1 — external write relabels the closed trigger (no popup day-click).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dp1_external_write_relabels_closed_trigger() {
    on_main(|| {
        // w7-11: "no date" is `None`.
        let selected: Signal<Option<CalendarDate>> = Signal::new(None);
        let count: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        let (mut harness, root, _watch) = mount_picker_app(selected.clone(), count);

        // Pre: no date, popup never opened → the trigger shows the placeholder.
        assert_eq!(
            trigger_label(&harness, root),
            String::new(),
            "DP-1 pre: with no bound date, the closed trigger shows the \
             placeholder (empty label)"
        );

        // EXTERNAL/programmatic write — NO popup, NO day-click. This is the
        // ordinary use of a caller-owned signal (a 'Today' button / model load).
        let external = CalendarDate::from_ymd(2026, 12, 25);
        selected.set(Some(external));
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The trigger MUST now render the externally-set date's Medium label.
        // Pre-fix: frozen on the placeholder (has_selection==false early return,
        // and paint never subscribed to `selected` so no repaint scheduled).
        assert_eq!(
            trigger_label(&harness, root),
            medium_label(external, &Locale::EN_US),
            "DP-1: an external `selected.set(Dec 25 2026)` (no popup) MUST re-label \
             the closed trigger — the bound signal is the single source of truth. \
             If still empty/placeholder, the trigger does not read `selected.get()` \
             unconditionally (AP#18: re-gated behind has_selection)."
        );
        assert_ne!(
            trigger_label(&harness, root),
            PLACEHOLDER,
            "DP-1: the relabeled trigger is no longer the placeholder"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// DP-2 — the closed-trigger label honors a NON-en-US installed locale.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dp2_trigger_label_honors_installed_locale() {
    on_main(|| {
        // Install a French locale service BEFORE the picker formats its label.
        let _svc = openapp_i18n::install_locale_service(Locale::FR);

        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let count: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        let (mut harness, root, _watch) = mount_picker_app(selected.clone(), count);

        // Drive a real selection so the trigger renders a date label.
        let picked = CalendarDate::from_ymd(2026, 4, 15);
        selected.set(Some(picked));
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let got = trigger_label(&harness, root);
        let fr = medium_label(picked, &Locale::FR);
        let en = medium_label(picked, &Locale::EN_US);
        // Guard the test itself: FR and EN Medium must actually differ, else the
        // assertion would be vacuous.
        assert_ne!(
            fr, en,
            "DP-2 test guard: FR and EN-US Medium labels must differ (got fr={fr:?})"
        );
        assert_eq!(
            got, fr,
            "DP-2: under an installed French locale the closed trigger MUST render \
             the FRENCH Medium label ({fr:?}), coherent with the calendar header. \
             Got {got:?}. If it equals the en-US {en:?}, the trigger formats with a \
             frozen Locale::default() instead of the reactive locale signal (AP#18)."
        );

        drop(harness);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
    });
}

// ─────────────────────────────────────────────────────────────────────────
// DP-2 — a RUNTIME locale switch re-paints the trigger label.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dp2_runtime_locale_switch_repaints_trigger() {
    on_main(|| {
        let svc = openapp_i18n::install_locale_service(Locale::EN_US);

        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let count: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        let (mut harness, root, _watch) = mount_picker_app(selected.clone(), count);

        let picked = CalendarDate::from_ymd(2026, 4, 15);
        selected.set(Some(picked));
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert_eq!(
            trigger_label(&harness, root),
            medium_label(picked, &Locale::EN_US),
            "DP-2 pre: en-US label before the locale switch"
        );

        // Switch the live locale. The trigger subscribes to the locale signal
        // (via `active_locale().get()` inside trigger_label), so the next tick
        // re-paints into French.
        svc.set_locale(Locale::FR);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert_eq!(
            trigger_label(&harness, root),
            medium_label(picked, &Locale::FR),
            "DP-2: a runtime `set_locale(FR)` MUST re-paint the trigger into the \
             French Medium label (the trigger reads `.get()` on the locale signal). \
             If still en-US, the trigger captured a frozen locale (AP#18)."
        );

        drop(harness);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
    });
}

// ─────────────────────────────────────────────────────────────────────────
// DP-5 — re-clicking the already-selected day is a no-op for on_change.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dp5_reselecting_same_day_is_a_noop_for_on_change() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let count: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        let (mut harness, _root, _watch) = mount_picker_app(selected.clone(), count.clone());

        let day = CalendarDate::from_ymd(2026, 4, 15);

        // First selection: DIFFERENT from the seed → fires on_change once.
        open_popup(&mut harness);
        assert_eq!(popup_depth(&harness), 1, "DP-5: popup mounted (1st open)");
        click_day(&mut harness, day);
        assert_eq!(
            count.get(),
            1,
            "DP-5: the first (distinct-from-seed) selection fires on_change once"
        );
        assert_eq!(
            selected.peek(),
            Some(day),
            "DP-5: the signal holds the selected day"
        );
        assert_eq!(popup_depth(&harness), 0, "DP-5: the popup dismissed");

        // Re-open and RE-CLICK the SAME day that is already selected. This must
        // NOT re-fire on_change (the §6 no-op convention) but MUST still dismiss.
        open_popup(&mut harness);
        assert_eq!(popup_depth(&harness), 1, "DP-5: popup mounted (re-open)");
        click_day(&mut harness, day);

        assert_eq!(
            count.get(),
            1,
            "DP-5: re-clicking the ALREADY-selected day MUST NOT re-fire on_change \
             (count stays 1). If it is 2, the no-op equality gate is missing \
             (AP#18: removing `if date == selected_at_open {{ return; }}`)."
        );
        assert_eq!(
            popup_depth(&harness),
            0,
            "DP-5: a same-day re-click still dismisses the popup (responsive)"
        );
        assert_eq!(
            selected.peek(),
            Some(day),
            "DP-5: the bound value is unchanged"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// DP-5 fence — a re-open that selects a DIFFERENT day still fires on_change
// (the guard must not over-suppress real changes).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dp5_reselecting_a_different_day_still_fires_on_change() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let count: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        let (mut harness, _root, _watch) = mount_picker_app(selected.clone(), count.clone());

        let first = CalendarDate::from_ymd(2026, 4, 15);
        let second = CalendarDate::from_ymd(2026, 4, 20);

        open_popup(&mut harness);
        click_day(&mut harness, first);
        assert_eq!(count.get(), 1, "DP-5 fence: first selection fires once");

        open_popup(&mut harness);
        click_day(&mut harness, second);
        assert_eq!(
            count.get(),
            2,
            "DP-5 fence: selecting a DIFFERENT day on re-open fires on_change again \
             (the no-op gate must not over-suppress genuine changes)"
        );
        assert_eq!(
            selected.peek(),
            Some(second),
            "DP-5 fence: the signal moved to the new day"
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
