//! **Phase 6.3 (phase6.3-PickersVisualControls) — `DatePicker` opens a real
//! `CalendarView` popup, a day-click writes the bound `Signal<CalendarDate>` +
//! fires `on_change` + closes the popup, and the trigger re-renders the chosen
//! date's formatted label.**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! //! INTENTIONAL RED — EXPECTED TO FAIL until phase6.3-PickersVisualControls
//!     p63-03 (date-picker).
//!
//! # Gap (file:line — re-derived on HEAD b6253acc)
//!
//!   - There is NO `crates/openapp-widgets/src/date_picker.rs` module and NO
//!     `DatePicker` / `date_picker` symbol anywhere
//!     (`crates/openapp-widgets/src/lib.rs` declares the picker neighborhood —
//!     `pub use combobox::{combobox, Combobox};` etc. — but no `mod date_picker;`
//!     and no `date_picker` / `DatePicker` re-export). So
//!     `openapp_widgets::{date_picker, DatePicker}` do not resolve.
//!   - The popup CONTENT type — `CalendarView` + its civil-date value
//!     `CalendarDate` — is owned by the sibling **calendar-view** entry and does
//!     not exist yet either (no `mod calendar_view;`; the only `crates/` "date"
//!     hits are `openapp-i18n` date *formatting*:
//!     `crates/openapp-i18n/src/format/date.rs:332 pub fn format`,
//!     `:166 enum DateStyle`, `:184 struct DateTime`). The DatePicker's popup is
//!     a `Popup<CalendarView>` over a `Signal<CalendarDate>` shared by value into
//!     the calendar at popup-build time.
//!   - The live overlay seam this card wires through already exists:
//!     `EventCtx::mount_popup` (`crates/openapp-widget/src/event.rs:207`),
//!     `Runtime::popup_stack_depth` (`runtime.rs:2358`),
//!     `Runtime::popup_stack_topmost_id` (`runtime.rs:2365`),
//!     `Runtime::arena` (`runtime.rs:1959`), `Popup::new` /
//!     `PopupAnchor::below()` (`popup.rs:440` / `:125`). The Combobox is the
//!     direct precedent for the whole open-popup-on-MouseDown idiom
//!     (`crates/openapp-widgets/src/combobox.rs:580` `build_dropdown_popup`,
//!     `:970` the `Widget::handle` MouseDown arm that calls
//!     `ctx.mount_popup(...)`, `:855-964` the trigger-chrome + label paint).
//!
//! # Type alignment (design note — band-aid-immune, NOT a weakening)
//!
//! The card brief names the bound value `Date`; the SIBLING calendar-view entry
//! (whose RED witnesses already exist on this branch —
//! `tests/calendar_view_selection_behavior.rs`,
//! `tests/calendar_view_header_keyboard_a11y.rs`,
//! `crates/openapp/tests/misc_5/seam_umbrella_reachability_calendar_view.rs`) names the
//! civil-date value **`CalendarDate`** (`CalendarDate::from_ymd(y, m, d)`), and
//! the DatePicker's popup content `CalendarView` binds `Signal<CalendarDate>`.
//! For the day-click to write back through the SHARED signal (observable c), the
//! DatePicker MUST bind the SAME type its popup content binds. This witness
//! therefore binds `Signal<CalendarDate>` so its green is a green on the real
//! shared-signal path; binding a distinct `Date` would make the day-click write
//! a DIFFERENT signal and could never green observable (c).
//!
//! # Band-aid immunity (AP#15)
//!
//! Every observable is REAL runtime / signal / paint state, NEVER a return value
//! / trace / `NextWake` proxy. The whole thing drives the LIVE overlay path
//! through a `WidgetApp` in a `HeadlessHarness` (the same mechanism + observable
//! as the shipped `spec_red_p6_correction_menu_mounts.rs`).
//!
//! (a) **PRE** — `runtime.popup_stack_depth() == 0` before any click.
//! (b) **Trigger click mounts a REAL CalendarView popup** — a
//!     `MouseDown::Left` at the trigger rect + one tick →
//!     `popup_stack_depth() == 1`, AND the topmost popup downcasts to
//!     `Popup<CalendarView>` (via `popup_stack_topmost_id()` + `arena().get()` +
//!     `downcast_ref`). Catches a "mount an empty / other popup" band-aid.
//! (c) **A day-click writes the bound signal, fires `on_change` once, closes** —
//!     driving the production select path on the hosted `CalendarView`
//!     (`CalendarView::select_for_test`, the same `select` the calendar's
//!     pointer/keyboard arms call — the `fire_menu_row` direct-`handle`-into-the-
//!     downcast-popup-content pattern) →
//!       - `selected.peek()` equals the clicked civil `CalendarDate` (SIGNAL
//!         WRITE — the real shared-state effect),
//!       - an `on_change` spy `Cell<Option<CalendarDate>>` recorded EXACTLY that
//!         date EXACTLY once,
//!       - `popup_stack_depth()` is back to 0 (the popup dismissed).
//! (d) **The trigger re-renders the chosen date's label** — the trigger's cached
//!     label accessor equals
//!     `openapp_i18n::format::date::format(&CivilDateTime::from_ymd_hms(2026, 4, 15,
//!     0, 0, 0), &Locale::EN_US, DateStyle::Medium)` (the SAME format the
//!     production trigger paint calls), and is DISTINCT from the placeholder.
//!     Catches a "wrote the signal but the trigger is frozen on the placeholder"
//!     band-aid.
//!
//! # AP#18 revert-replay (greens-on-mechanism)
//!
//!   - Reverting the `ctx.mount_popup(self.build_calendar_popup())` call in
//!     `DatePicker::handle`'s MouseDown arm → the trigger click mounts nothing →
//!     `popup_stack_depth()` stays 0 → observable (b) re-REDs (and c/d cannot run
//!     — no popup to drive).
//!   - Reverting the day-click selection callback's `selected.set(date)` →
//!     `selected.peek()` stays the seed → observable (c) re-REDs.
//!   - Reverting the trigger's `selected.get()` → label read (freezing it on the
//!     placeholder) → observable (d) re-REDs.
//!
//! # SELF-MANAGING (REACTIVE-SWAP P0)
//!
//! The DatePicker reads its `selected` / `is_open` signals in its OWN
//! `paint`/`handle` (the Combobox idiom) and mounts its calendar via the LIVE
//! `ctx.mount_popup` overlay path — NOT a `dynamic()`/`show` reactive node. The
//! prod subtree-swap queue is dead on the real mount path, so a reactive-node
//! picker would freeze on its initial arm. This witness deliberately exercises
//! the self-managed overlay path (it never calls `finalize()`), so a green here
//! is a green on the PROD mount path.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions. RED on `main` is the acceptance gate — read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point".
//! Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use door::date::{format, DateStyle, DateTime, Time};
use openapp_geo::{Locale, Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Popup, Runtime, WidgetApp};

// `date_picker` (free fn) + `DatePicker` (builder) are the gap — they do not
// resolve until card p63-03 (date-picker) lands `src/date_picker.rs` + the dual
// re-export. `CalendarDate` / `CalendarView` are the sibling calendar-view
// entry's popup-content type + civil-date value (also a gap).
use openapp_widgets::{date_picker, CalendarDate, CalendarView, DatePicker};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A window comfortably hosting the trigger field + the dropped calendar popup.
const WINDOW: Size = Size {
    width: 360.0,
    height: 420.0,
};
const WARMUP_FRAMES: u64 = 3;

// The seed + the day the witness clicks (April 2026 — same month the sibling
// calendar witnesses use).
fn seed_date() -> CalendarDate {
    CalendarDate::from_ymd(2026, 4, 1)
}
fn clicked_date() -> CalendarDate {
    CalendarDate::from_ymd(2026, 4, 15)
}

/// The expected Medium-style label for the clicked date — computed via the SAME
/// public `openapp_i18n::format::date::format` the production trigger paint
/// calls (over a `DateTime` built from the clicked date's civil fields). This is
/// the band-aid-immune target for observable (d): the trigger must render
/// EXACTLY this, distinct from the placeholder.
fn expected_clicked_label() -> String {
    let dt = DateTime::new(CalendarDate::from_ymd(2026, 4, 15), Time::from_hms(0, 0, 0));
    format(&dt, &Locale::EN_US, DateStyle::Medium)
}

const PLACEHOLDER: &str = "Pick a date";

fn popup_depth(harness: &HeadlessHarness<WidgetApp>) -> usize {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

/// Borrow the topmost mounted popup as a `Popup<CalendarView>`, or `None` if no
/// popup is mounted / the topmost widget is not a `Popup<CalendarView>` (catches
/// a "mount an empty / other popup" band-aid).
fn with_calendar_popup<R>(runtime: &Runtime, f: impl FnOnce(&CalendarView) -> R) -> Option<R> {
    let id = runtime.popup_stack_topmost_id()?.widget_id();
    let arena_ref = runtime.arena();
    // phase7.3-popup-arena-migration — resolve the drained content arena node.
    (arena_ref.get(id)? as &dyn std::any::Any).downcast_ref::<Popup>()?;
    // w3-38 — the calendar sits inside the popup's panel, not as its child.
    let body = runtime
        .find(openapp_platform::query::Query::of::<CalendarView>().in_subtree(id))
        .first()
        .and_then(|id| arena_ref.get(*id))
        .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<CalendarView>())?;
    Some(f(body))
}

/// Read the DatePicker trigger out of the arena and return its cached label (the
/// string the closed trigger paints). `root` is the DatePicker widget id.
fn trigger_label(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) -> String {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena_ref = runtime.arena();
    let dp = (arena_ref.get(root).expect("root widget present") as &dyn std::any::Any)
        .downcast_ref::<DatePicker>()
        .expect("root is a DatePicker");
    dp.trigger_label_for_test()
}

/// Build a `WidgetApp` hosting a single `DatePicker` bound to `selected`, with a
/// Signal-observer spy (owner ruling #1: the selection is STATE — an effect on
/// the bound Signal, registration run skipped, records what the old
/// `on_change` spy recorded) + the fixed placeholder, run `WARMUP_FRAMES` ticks
/// so it lays out + paints (populating its `trigger_bounds`), and return
/// `(harness, root, watch)` — keep `watch` alive for the spy's lifetime.
fn mount_picker_app(
    selected: Signal<Option<CalendarDate>>,
    on_change_spy: Rc<Cell<Option<CalendarDate>>>,
    on_change_count: Rc<Cell<usize>>,
) -> (
    HeadlessHarness<WidgetApp>,
    WidgetId,
    openapp_signals::EffectHandle,
) {
    let watch = {
        let sig = selected.clone();
        let first = Cell::new(true);
        openapp_signals::guarded_effect(move || {
            let d = sig.get();
            if first.replace(false) {
                return;
            }
            on_change_spy.set(d);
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

/// A window-local point inside the trigger field. The DatePicker is the root and
/// fills the top of the window; the largest painted rect (the trigger chrome /
/// the root) gives a safe interior point.
fn trigger_point(harness: &HeadlessHarness<WidgetApp>) -> Point {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let snapshot = runtime.bounds_snapshot_for_test();
    let (id, _) = snapshot
        .iter()
        .filter(|(_, r)| r.size.width > 1.0 && r.size.height > 1.0)
        // The trigger is a short input field at the top; pick the SMALLEST
        // non-trivial rect so we land in the trigger chrome, not the full-window
        // root fill whose vertical center is well below the field.
        .min_by(|(_, a), (_, b)| {
            let aa = a.size.width * a.size.height;
            let bb = b.size.width * b.size.height;
            aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("trigger rect present after warmup");
    let rect = harness.widget_bounds(*id).expect("native trigger bounds");
    openapp_geo::space::Point::new(rect.origin.x + 8.0, rect.origin.y + rect.size.height * 0.5)
}

// ─────────────────────────────────────────────────────────────────────────
// (a)+(b) — PRE: no popup; trigger click mounts exactly one REAL
// `Popup<CalendarView>`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn trigger_click_mounts_real_calendar_popup() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let spy: Rc<Cell<Option<CalendarDate>>> = Rc::new(Cell::new(None));
        let count: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        let (mut harness, _root, _watch) = mount_picker_app(selected, spy, count);

        // (a) PRE: no popups.
        assert_eq!(
            popup_depth(&harness),
            0,
            "p63-03 (date-picker) — no popup before the trigger click"
        );

        // (b) Click the trigger.
        let pos = trigger_point(&harness);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
            }
            .build(),
        );
        // The mount queue drains inside dispatch_event; one extra tick confirms
        // survival through the paint pass (mirrors the correction-menu precedent).
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert_eq!(
            popup_depth(&harness),
            1,
            "p63-03 (date-picker) — a trigger click MUST mount exactly one popup \
             (popup_stack_depth 0 -> 1). If 0, the handler still mounts nothing \
             (the pre-date-picker gap / a reverted ctx.mount_popup, AP#18)."
        );

        // The topmost popup is a REAL `Popup<CalendarView>`, not an empty/other
        // popup (band-aid-immune downcast).
        let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
        let is_calendar = with_calendar_popup(rt, |_p| true).unwrap_or(false);
        assert!(
            is_calendar,
            "p63-03 (date-picker) — the mounted popup MUST downcast to `Popup<CalendarView>` \
             (a real calendar, not an empty/other popup band-aid)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (c) — a day-click writes the bound signal, fires on_change exactly once, and
// closes the popup.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn day_click_writes_signal_fires_on_change_once_and_closes() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let spy: Rc<Cell<Option<CalendarDate>>> = Rc::new(Cell::new(None));
        let count: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        let (mut harness, _root, _watch) =
            mount_picker_app(selected.clone(), spy.clone(), count.clone());

        // Pre: the bound signal is the seed; no on_change yet.
        assert_eq!(
            selected.peek(),
            Some(seed_date()),
            "p63-03 (date-picker) — pre: bound date is the seed (2026-04-01)"
        );
        assert_eq!(
            count.get(),
            0,
            "p63-03 (date-picker) — pre: no on_change fired"
        );

        // Open the popup.
        let pos = trigger_point(&harness);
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
            popup_depth(&harness),
            1,
            "p63-03 (date-picker) — popup mounted"
        );

        // Drive the production select path on the hosted CalendarView (the same
        // `select` the calendar's pointer/keyboard arms call — the
        // direct-`handle`-into-the-downcast-popup-content pattern).
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            with_calendar_popup(rt, |cal| {
                cal.select_for_test(clicked_date());
            })
            .expect("p63-03 (date-picker) — a Popup<CalendarView> must be mounted to click a day");
        }
        // Let the selection callback's dismiss + signal write settle.
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // (c.1) The bound signal moved to the clicked day (SIGNAL WRITE).
        assert_eq!(
            selected.peek(),
            Some(clicked_date()),
            "p63-03 (date-picker) — clicking April 15 writes the bound `Signal<CalendarDate>`. \
             If still the seed, the selection-callback `selected.set` was reverted (AP#18)."
        );

        // (c.2) on_change recorded EXACTLY that date EXACTLY once.
        assert_eq!(
            count.get(),
            1,
            "p63-03 (date-picker) — the day-click fires `on_change` EXACTLY once"
        );
        assert_eq!(
            spy.get(),
            Some(clicked_date()),
            "p63-03 (date-picker) — `on_change` is handed the clicked civil date"
        );

        // (c.3) The popup closed (the selection callback dismissed it).
        assert_eq!(
            popup_depth(&harness),
            0,
            "p63-03 (date-picker) — selecting a day CLOSES the calendar popup \
             (popup_stack_depth 1 -> 0)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (d) — after a day-click, the trigger re-renders the chosen date's Medium
// label (distinct from the placeholder).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn trigger_relabels_to_chosen_date_after_selection() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let spy: Rc<Cell<Option<CalendarDate>>> = Rc::new(Cell::new(None));
        let count: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        let (mut harness, root, _watch) = mount_picker_app(selected, spy, count);

        // Pre: with no selection committed, the trigger shows the placeholder.
        // (The seed is 2026-04-01; this card's contract is that BEFORE a user
        // selection the trigger shows the placeholder — the label observable is
        // about the trigger RE-RENDERING the user's chosen date, so the pre-state
        // we pin is "not yet the clicked label".)
        let pre = trigger_label(&harness, root);
        assert_ne!(
            pre,
            expected_clicked_label(),
            "p63-03 (date-picker) — pre: the trigger does not yet show the clicked-date label"
        );

        // Open + click April 15.
        let pos = trigger_point(&harness);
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
            popup_depth(&harness),
            1,
            "p63-03 (date-picker) — popup mounted"
        );
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            with_calendar_popup(rt, |cal| {
                cal.select_for_test(clicked_date());
            })
            .expect("p63-03 (date-picker) — a Popup<CalendarView> must be mounted");
        }
        // Re-tick so the trigger repaints from the updated `selected` signal.
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // (d) The trigger now renders EXACTLY the Medium-formatted chosen date —
        // the SAME `openapp_i18n::format::date::format` the production trigger
        // paint calls — and it is DISTINCT from the placeholder (proving the
        // trigger re-rendered, not "wrote signal but trigger frozen").
        let post = trigger_label(&harness, root);
        assert_eq!(
            post,
            expected_clicked_label(),
            "p63-03 (date-picker) — after selecting April 15 the trigger re-renders the \
             chosen date's Medium label \
             (door::date::format(.., EN_US, Medium)). \
             Got {post:?}; expected {:?}. If frozen on the placeholder, the trigger \
             does not read `selected.get()` (AP#18).",
            expected_clicked_label()
        );
        assert_ne!(
            post, PLACEHOLDER,
            "p63-03 (date-picker) — the relabeled trigger is no longer the placeholder"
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
