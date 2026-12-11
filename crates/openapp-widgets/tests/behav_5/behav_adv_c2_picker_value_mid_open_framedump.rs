//! **Card L (adversarial-conformance) — C2 · live framedump evidence for the
//! picker value-vs-open-popup witnesses.**
//!
//! The programmatic band-aid-immune oracles live in the sibling files
//! (`behav_adv_c2_picker_value_mid_open_{calendar,date_picker,datetime_picker,
//! font_picker}.rs`). This file is the owner-mandated VISUAL evidence: it mounts
//! a real `DatePicker` in a `HeadlessHarness`, opens the calendar popup, and
//! dumps a PNG at each load-bearing moment (before the external write / during
//! adversity — the calendar open with the externally-written selection / after
//! a fresh day-click) so the human reviewer can SEE the open calendar reflect
//! the mid-open external value write.
//!
//! One live `HeadlessHarness` per `#[test]` (nextest isolates each into its own
//! process — the "never two live harnesses in one process" rule holds). The
//! frames are written under the card-L framedump directory; the assertion is
//! only that the PNGs were produced (the real conformance assertions are the
//! sibling op-stream / signal / geometry witnesses).

#![forbid(unsafe_code)]
use std::path::PathBuf;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Popup, Runtime, WidgetApp};
use openapp_widgets::{date_picker, CalendarDate, CalendarView};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 360.0,
    height: 420.0,
};
const WARMUP_FRAMES: u64 = 3;
const PLACEHOLDER: &str = "Pick a date";

fn dump_dir() -> PathBuf {
    openapp_platform::headless::dump_dir("adversarial_framedumps/L")
}

fn nonempty(p: &std::path::Path) -> bool {
    std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false)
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
    (arena_ref.get(id)? as &dyn std::any::Any).downcast_ref::<Popup>()?;
    // w3-38 — the calendar sits inside the popup's panel, not as its child.
    let body = runtime
        .find(openapp_platform::query::Query::of::<CalendarView>().in_subtree(id))
        .first()
        .and_then(|id| arena_ref.get(*id))
        .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<CalendarView>())?;
    Some(f(body))
}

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

#[test]
fn framedump_date_picker_external_write_mid_open() {
    on_main(|| {
        let dir = dump_dir();
        let selected: Signal<Option<CalendarDate>> =
            Signal::new(Some(CalendarDate::from_ymd(2026, 4, 1)));

        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto the SAME cell the assertions drive.
        let selected_build = selected.clone();
        let dp =
            move || WidgetApp::root(date_picker(selected_build.clone()).placeholder(PLACEHOLDER));
        let app = WidgetApp::new(dp);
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

        // Open the calendar popup.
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
            "framedump: calendar popup mounted"
        );

        // BEFORE — the calendar open at the seed (April, no highlighted user pick).
        let p_before = dir.join("date_picker_01_open_seed_april/frame.png");
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/L/date_picker_01_open_seed_april",
        )
        .expect("scenario dump");

        // DURING ADVERSITY — external write to April 20 while the popup is open;
        // the open calendar re-paints with April 20 highlighted (shared signal).
        selected.set(Some(CalendarDate::from_ymd(2026, 4, 20)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let p_during = dir.join("date_picker_02_external_write_april20_highlighted/frame.png");
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/L/date_picker_02_external_write_april20_highlighted",
        )
        .expect("scenario dump");

        // AFTER — a fresh day-click on April 25 (production select path) commits +
        // closes; the trigger relabels.
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            with_calendar_popup(rt, |cal| {
                cal.select_for_test(CalendarDate::from_ymd(2026, 4, 25));
            });
        }
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let p_after = dir.join("date_picker_03_after_click_april25_closed/frame.png");
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/L/date_picker_03_after_click_april25_closed",
        )
        .expect("scenario dump");

        for p in [&p_before, &p_during, &p_after] {
            assert!(nonempty(p), "framedump not written: {}", p.display());
        }
    });
}
