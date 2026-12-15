//! Adversarial-conformance **Card L** — Picker value/options-vs-open-popup,
//! `DateTimePicker` arm (C2).
//!
//! # Condition class (census Card L, C2)
//!
//! > "Open the popup / begin keyboard month-nav, write the selected/options
//! > Signal from outside, continue interaction; assert the popup reflects the
//! > new value coherently."
//!
//! The shipped `behav_p63_datetime_picker_sync.rs` already pins the NON-popup
//! external-write reconcile + anti-clobber (DTP-2 / TP-1). This file extends to
//! the specific adversarial axis Card L owns: an external write to the COMBINED
//! `Signal<DateTime>` **while the date-half's `CalendarView` popup is OPEN**,
//! followed by a popup day-click — the popup path must recompose the WHOLE
//! `DateTime` from the FRESH externally-written other-half value, not a stale
//! projection (the DTP-1 bridge reads `selected.peek().time` at fire time).
//!
//! # Oracle (documented, band-aid-immune)
//!
//! `date_time_picker.rs` DTP-1 / `recompose_into` doc: "Each bridge reads its
//! OTHER half from the COMBINED source of truth (`selected.peek()`) at fire
//! time, so an external `selected.set(..)` in the same event burst is never
//! clobbered." → a popup day-click after an external TIME write recomposes to
//! `(clicked_date, EXTERNAL_time)` and fires `on_change` exactly once.
//!
//! Observables = the combined `Signal<DateTime>` (`peek()`) + the composite
//! `on_change` spy + `popup_stack_depth()` — real shared state, driven through
//! the LIVE overlay path (a `WidgetApp` in a `HeadlessHarness`).
//!
//! # Verdict
//!   - DTP-C2 GREEN: the external time survives the popup day-click recompose.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Popup, Runtime, WidgetApp};
use openapp_widgets::{CalendarDate, CalendarView, DateTime, DateTimePicker, Time};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 420.0,
    height: 420.0,
};
const WARMUP_FRAMES: u64 = 3;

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
    (arena_ref.get(id)? as &dyn std::any::Any).downcast_ref::<Popup>()?;
    // w3-38 — the calendar sits inside the popup's panel, not as its child.
    let body = runtime
        .find(openapp_platform::query::Query::of::<CalendarView>().in_subtree(id))
        .first()
        .and_then(|id| arena_ref.get(*id))
        .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<CalendarView>())?;
    Some(f(body))
}

/// A window-local point inside the DATE half's trigger.
fn date_trigger_point(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Point {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena_ref = runtime.arena();
    let dtp = (arena_ref.get(root).expect("root present") as &dyn std::any::Any)
        .downcast_ref::<DateTimePicker>()
        .expect("root is a DateTimePicker");
    let r = dtp.date_half_rect_for_test();
    assert!(
        r.size.width > 1.0 && r.size.height > 1.0,
        "date half rect must be populated after warmup (got {r:?})"
    );
    Point::new(r.origin.x + 8.0, r.origin.y + r.size.height.min(28.0) * 0.5)
}

// ─────────────────────────────────────────────────────────────────────────
// DTP-C2 (GREEN) — external COMBINED write (time-only) WHILE the date-half
// calendar popup is open; a subsequent popup day-click recomposes to (new_date,
// EXTERNAL_time). The external time is preserved, not clobbered by the stale
// projected time, and on_change fires exactly once.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn external_time_write_mid_open_survives_popup_day_click() {
    on_main(|| {
        let date0 = CalendarDate::from_ymd(2026, 4, 1);
        let time0 = Time::from_hms(9, 30, 0);
        let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));

        // Owner ruling #1: the combined value is STATE — observe the bound
        // Signal with the house effect spy (one entry per tick it was written).
        let (received, _watch) = common::watch_changes(&sig);
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto the SAME cell the assertions drive.
        let sig_build = sig.clone();
        let dtp = move || WidgetApp::root(DateTimePicker::new(sig_build.clone()));
        let app = WidgetApp::new(dtp);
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
            .expect("root set");

        // Open the DATE half's calendar popup.
        let pos = date_trigger_point(&harness, root);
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
            "DTP-C2: the date trigger mounts the calendar popup"
        );

        // ── ADVERSITY: external write to the COMBINED signal, changing ONLY the
        // TIME (date unchanged), while the popup is open. ──
        let ext_time = Time::from_hms(8, 0, 0);
        sig.set(DateTime::new(date0, ext_time));
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        // Owner ruling #1: the Signal spy also records the EXTERNAL write above —
        // baseline here so the oracle counts the popup day-click only.
        let baseline = received.borrow().len();

        // The popup is still open (a value write does not tear it down).
        assert_eq!(
            popup_depth(&harness),
            1,
            "DTP-C2: an external combined write does not dismiss the open popup"
        );

        // Continue interaction: click a NEW day (April 15) in the popup, via the
        // production calendar select path (writes the projected date_signal; the
        // combined value only moves via the date-half on_change recompose bridge).
        let new_date = CalendarDate::from_ymd(2026, 4, 15);
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            with_calendar_popup(rt, |cal| cal.select_for_test(new_date))
                .expect("DTP-C2 — a Popup<CalendarView> must be mounted to click a day");
        }
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // ORACLE: the recompose bridge read `selected.peek().time` at fire time,
        // so the combined value is (April 15, EXTERNAL 08:00) — the external time
        // is PRESERVED, not clobbered back to the seed 09:30.
        let after = sig.peek();
        assert_eq!(
            after.date, new_date,
            "DTP-C2: the popup day-click moves the combined date to April 15"
        );
        assert_eq!(
            after.time, ext_time,
            "DTP-C2 ORACLE (DTP-1: bridge reads `selected.peek().time` at fire time): the \
             EXTERNAL 08:00 written mid-open survives the popup day-click recompose. Got \
             {:?}, want {ext_time:?}. A stale projected-time read would clobber it back to \
             the seed 09:30.",
            after.time
        );

        // on_change fired exactly once with the recomposed whole value.
        assert_eq!(
            received.borrow().last().copied(),
            Some(DateTime::new(new_date, ext_time)),
            "DTP-C2: composite on_change fires with (April 15, external 08:00)"
        );
        assert_eq!(
            received.borrow().len() - baseline,
            1,
            "DTP-C2: the popup day-click writes the combined Signal EXACTLY once"
        );

        // The popup dismissed (the day-click closed it).
        assert_eq!(
            popup_depth(&harness),
            0,
            "DTP-C2: the day-click dismisses the popup"
        );
    });
}
