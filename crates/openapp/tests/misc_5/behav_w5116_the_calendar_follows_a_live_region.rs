//! **The calendar follows a live region change** (card `w5-116`, pair 1).
//!
//! An English app's CalendarView starts its week on Sunday for a U.S. user;
//! when the OS region setting becomes Germany, the week starts on Monday — the
//! day cells move (their AX item frames, the same cells the pointer hit-test
//! reads) and the live redraw gate paints the change. Driven through the `App`
//! seam (no tick), with an idle control: with nothing changed, no frame.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp::{calendar_view, column, CalendarDate, WidgetApp};
use openapp_geo::{Locale, Size};
use openapp_platform::app::{App, AxTarget};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;

use openapp_test_worker::on_main;

/// The AX item key of a day cell — the calendar keys each day by its date
/// (`ax_key(&date)`, heat 2 / U6-1).
fn day_key(day: u8) -> u64 {
    openapp_widget::ax_key(&CalendarDate::from_ymd(2026, 3, day))
}

/// The x of each day cell's AX frame, by day serial.
fn day_x(h: &HeadlessHarness<WidgetApp>, key: u64) -> Option<f32> {
    h.find(openapp_platform::query::Query::role(
        openapp_a11y::AxRole::ListBoxOption,
        None,
    ))
    .into_ax()
    .into_iter()
    .find(|hit| matches!(hit.target, AxTarget::Item { key: k, .. } if k == key))
    .and_then(|hit| hit.bounds)
    .map(|b| b.origin.x)
}

fn leftmost(h: &HeadlessHarness<WidgetApp>) -> f32 {
    h.find(openapp_platform::query::Query::role(
        openapp_a11y::AxRole::ListBoxOption,
        None,
    ))
    .into_ax()
    .into_iter()
    .filter_map(|hit| hit.bounds.map(|b| b.origin.x))
    .fold(f32::INFINITY, f32::min)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a live OS region change (U.S. → Germany) moves an English app's week start from Sunday to Monday: the day cells move and the live gate paints; an idle frame paints nothing
#[test]
fn a_new_region_moves_the_week_start_live() {
    on_main(|| {
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                column().child(calendar_view(Signal::new(CalendarDate::from_ymd(
                    2026, 3, 4,
                )))),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 360.0,
                height: 360.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.env()
            .set_system_locales(vec!["en-US".parse::<Locale>().expect("tag")]);
        for _ in 0..4 {
            let _ = h.advance_live(Duration::from_millis(16));
        }
        let mut failures = Vec::new();
        if day_x(&h, day_key(1)) != Some(leftmost(&h)) {
            failures.push(format!(
                "U.S.: 1 March (Sunday) is at x {:?}, want the first column {}",
                day_x(&h, day_key(1)),
                leftmost(&h)
            ));
        }
        if h.advance_live(Duration::from_millis(16)).painted {
            failures.push(
                "the live gate paints with nothing changed — the leg cannot see a missed frame"
                    .to_owned(),
            );
        }
        App::set_headless_system_region(h.app_mut(), Some("DE".to_owned()));
        let frame = h.advance_live(Duration::from_millis(16));
        if !frame.painted {
            failures.push("the live gate painted nothing after the region changed".to_owned());
        }
        if day_x(&h, day_key(2)) != Some(leftmost(&h)) {
            failures.push(format!(
                "Germany: 2 March (Monday) is at x {:?}, want the first column {} (1 March at {:?})",
                day_x(&h, day_key(2)),
                leftmost(&h),
                day_x(&h, day_key(1))
            ));
        }
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            failures.is_empty(),
            "[w5-116 live week start]\n{}",
            failures.join("\n")
        );
    });
}
