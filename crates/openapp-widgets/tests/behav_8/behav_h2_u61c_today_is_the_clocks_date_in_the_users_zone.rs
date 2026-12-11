//! **Heat 2 / U6-1 stage c — today is the clock's date in the user's zone.**
//!
//! `CalendarView` derived "today" from `std::time::SystemTime::now()` floored
//! to a UTC day: it ignored the clock door (a pinned test clock never reached
//! it) and the user's zone (a Los Angeles evening highlighted tomorrow). The
//! door: ONE `CalendarDate::today()` (the civil family's, `openapp-civil`) —
//! the wall time from
//! `openapp_clock::system_now`, resolved in the user's zone — and the
//! calendar's today mark paints on that date.
//!
//! The arm: a pinned clock at an instant whose UTC date differs from its
//! America/Los_Angeles date (control: the two dates differ), the user zone
//! pinned to Los Angeles. The today part wears a probe fill no role carries;
//! exactly one day cell carries it, and that cell's date is
//! `zoned_date_time(now, zone).date_time().date` — not the UTC date.
//!
//! COMPILE-GATED: this module names the family's fields (`.date`), the
//! `CalendarDate::today` door's __test-support zone pin
//! (`openapp_civil::user_zone_for_test`, on with openapp-widget's
//! __test-support) and a by-value `date_time()`, none of which exist before the
//! implementation commit, which registers it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::time::{Duration, UNIX_EPOCH};

use openapp_civil::user_zone_for_test;
use openapp_geo::{BoxConstraints, Size};
use openapp_i18n::format::date::zoned_date_time;
use openapp_paint::test_support::mock::PaintCall;
use openapp_paint::{Color, Paint};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::FillStyle;
use openapp_widgets::{calendar_view, CalendarDate};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, solved_size};

const ZONE: &str = "America/Los_Angeles";

/// The probe fill on the today part — no theme role carries it.
const PROBE: Color = Color::rgb(0x0E, 0x4C, 0xA3);

/// From the harness wall epoch (2026-01-01T00:00Z) to 2026-01-15T06:00Z — the
/// evening of January 14 in Los Angeles (UTC−8).
const ADVANCE: Duration = Duration::from_secs(14 * 86_400 + 6 * 3_600);

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=with the clock pinned at an instant whose UTC date differs from its Los Angeles date and the user zone pinned to Los Angeles, CalendarView's today part paints exactly one day cell, the one at zoned_date_time(now, zone).date_time().date
#[test]
fn today_is_the_clocks_date_in_the_users_zone() {
    on_main(|| {
        let clock = openapp_platform::clock_scope::ClockOwner::new();
        clock.advance(ADVANCE);
        let _zone = user_zone_for_test(ZONE);
        let now = openapp_platform::clock::system_now()
            .duration_since(UNIX_EPOCH)
            .expect("the harness wall clock is after the epoch")
            .as_secs() as i64;
        let local = zoned_date_time(now, ZONE)
            .expect("a known zone")
            .date_time()
            .date;
        let utc = zoned_date_time(now, "UTC").expect("UTC").date_time().date;
        assert_ne!(
            local, utc,
            "control: at {now} the UTC date and the {ZONE} date must differ"
        );

        let scope = SignalScope::new();
        scope.run(|| {
            // Select another day of the same month: the page shows `local`, and
            // the selection mark never lands on the cell under test.
            let other =
                CalendarDate::from_ymd(local.year, local.month, if local.day == 1 { 2 } else { 1 });
            let cal_build = || {
                calendar_view(Signal::new(other)).today_style(FillStyle::new().background(PROBE))
            };
            let mut cal = cal_build();
            let size = solved_size(
                BoxConstraints::loose(Size {
                    width: 320.0,
                    height: 360.0,
                }),
                cal_build,
            );
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size,
            };
            let mut geometry = crate::common::FixtureGeometry::default();
            geometry.prepare(&mut cal, bounds);
            let painted =
                crate::native_paint_recorder::NativePaintRecorder::fixture_mock(&geometry, &cal);

            let probes: Vec<_> = painted
                .calls
                .iter()
                .filter_map(|c| match c {
                    PaintCall::FillRect {
                        rect,
                        paint: Paint::Solid(c),
                    }
                    | PaintCall::FillRrect {
                        rect,
                        paint: Paint::Solid(c),
                        ..
                    } if *c == PROBE => Some(*rect),
                    _ => None,
                })
                .collect();
            let marked: Vec<CalendarDate> = probes
                .iter()
                .filter_map(|r| {
                    let (cx, cy) = (
                        r.origin.x + r.size.width * 0.5,
                        r.origin.y + r.size.height * 0.5,
                    );
                    (1..=31u8)
                        .map(|d| CalendarDate::from_ymd(local.year, local.month, d))
                        .filter(|d| d.month == local.month)
                        .find(|d| {
                            cal.day_cell_rect_for_test(*d).is_some_and(|c| {
                                cx >= c.origin.x
                                    && cx <= c.origin.x + c.size.width
                                    && cy >= c.origin.y
                                    && cy <= c.origin.y + c.size.height
                            })
                        })
                })
                .collect();
            assert_eq!(
                marked,
                vec![local],
                "[U6-1 c today] the today mark must paint exactly the {ZONE} date {local:?} \
                 (UTC says {utc:?}); probe fills at {probes:?}"
            );
        });
        drop(clock);
    });
}
