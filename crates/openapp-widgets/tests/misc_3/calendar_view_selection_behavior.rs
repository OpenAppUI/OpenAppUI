//! **Phase 6.3 (phase6.3-PickersVisualControls) — `CalendarView` grid +
//! selection behavioral witness.**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! //! INTENTIONAL RED — EXPECTED TO FAIL until phase6.3-PickersVisualControls
//!     p63-01-calendar-grid-selection.
//!
//! Gap (re-derived on HEAD b6253acc):
//!   - `crates/openapp-widgets/src/lib.rs:151` declares `mod radio;` etc. — there
//!     is NO `mod calendar_view;` (no CalendarView widget exists anywhere; the
//!     only "calendar"/"date" hits in `crates/` are `openapp-i18n` date
//!     *formatting* — `crates/openapp-i18n/src/format/date.rs:332`
//!     `pub fn format(...)` — and i18n test scenarios, NOT a widget).
//!   - `crates/openapp-widgets/src/lib.rs:420` re-exports `radio::{radio_group,
//!     RadioGroup}`; there is no `calendar_view` / `CalendarView` re-export.
//!
//! Why RED right now: `openapp_widgets::{CalendarView, calendar_view,
//! CalendarDate}` do not resolve — the crate does not export the symbols this
//! file names, so it fails at COMPILE (unresolved import) until the widget
//! lands. That is the genuine downstream gap, not a proxy.
//!
//! Band-aid-immune observable (AP#15): the test drives the PRODUCTION select
//! path (`CalendarView::select_for_test`, the same `select` the pointer/keyboard
//! arms call) and asserts (1) the caller-owned `Signal<CalendarDate>` is
//! written to the chosen day, AND (2) the painted grid marks that day's cell
//! selected — read off the recorded `MockPainter` op-stream
//! (`rect_fill_calls()`), the real downstream paint effect, never a return
//! value / trace / NextWake proxy. The selected cell is identified by its
//! computed bounds (`day_cell_rects_for_test`), so a band-aid that fakes the
//! signal without painting the selection cannot green it.
//!
//! AP#18 revert-replay (greens-on-mechanism): once landed, deleting the
//! `self.selected.set(date)` write in `CalendarView::select` re-REDs
//! `selecting_a_day_writes_signal_and_marks_cell`; switching the paint-side
//! selection read from `selected.get()` to a stale literal re-REDs the
//! painted-selection assertion.
//!
//! SELF-MANAGING (REACTIVE-SWAP P0): CalendarView reads its `selected` /
//! `visible_month` signals in its OWN `paint`/`layout` (the radio.rs idiom),
//! NOT via a `dynamic()`/`show` reactive node — the prod subtree-swap queue is
//! dead on the real mount path, so a reactive-node calendar would freeze on its
//! initial arm. This witness deliberately exercises the self-managed path (no
//! `finalize()` call) so a green here is a green on the PROD path.
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_signals::{Signal, SignalScope};

// `CalendarDate` = the small framework date value (year/month/day) the widget
// binds — NOT chrono / NOT a leaked `icu_calendar::Date<Iso>` (its fields are
// private). `calendar_view` is the documented free-fn constructor; `CalendarView`
// the builder type. None of these resolve yet (the gap).
use openapp_widgets::{calendar_view, CalendarDate, CalendarView};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A surface comfortably fitting a 6-week × 7-day month grid + header.
const SURFACE_W: f32 = 320.0;
const SURFACE_H: f32 = 320.0;

// ─────────────────────────────────────────────────────────────────────────
// Selecting a day writes the bound Signal<CalendarDate> AND the painted grid
// marks that day's cell selected (op-stream + computed-bounds observable).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn selecting_a_day_writes_signal_and_marks_cell() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // April 2026 — the bound date is the single source of truth.
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 1));
            let mut cal = calendar_view(selected.clone());

            // Pre-select: the bound signal is the seed.
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 1),
                "p63-01 — pre-select: bound date must be the seed (2026-04-01)"
            );

            // Drive a paint so the per-day cell rects are cached (the hit-test +
            // the test accessor read them). Self-managed: NO finalize/reactive
            // node — the widget reads `selected.get()` in its own paint.
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                },
            };
            let mut _geometry_cal_0 = crate::common::FixtureGeometry::default();
            _geometry_cal_0.prepare(&mut cal, bounds);
            let _ = _geometry_cal_0.paint_into_mock(&cal);

            // Select April 15 through the PRODUCTION select path.
            cal.select_for_test(CalendarDate::from_ymd(2026, 4, 15));

            // (1) The bound signal moved to the chosen day — the real state
            // write (`self.selected.set(date)` in CalendarView::select).
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 15),
                "p63-01 — selecting day 15 writes the bound `Signal<CalendarDate>`. \
                 If still the seed, the state-write was reverted (AP#18)."
            );

            // (2) The painted grid marks day 15's cell selected. Re-paint to
            // capture the updated op-stream, locate day 15's cell by its cached
            // bounds, and assert a distinct selection fill lands inside it.
            _geometry_cal_0.publish(&cal, bounds);
            crate::common::refresh_widget_geometry(&cal, bounds);
            let painter = _geometry_cal_0.paint_into_mock(&cal);
            let cell_15 = cal
                .day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, 15))
                .expect("p63-01 — day 15 has a computed cell rect after paint");

            // The selected cell carries a distinct selection fill whose rect
            // overlaps day 15's cell center (the op-stream is the band-aid-immune
            // observable; a faked signal with no paint cannot satisfy this).
            let center = openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                cell_15.origin.x + cell_15.size.width * 0.5,
                cell_15.origin.y + cell_15.size.height * 0.5,
            );
            let marked = painter.rect_fill_calls().any(|(r, _paint)| {
                center.x >= r.origin.x
                    && center.x <= r.origin.x + r.size.width
                    && center.y >= r.origin.y
                    && center.y <= r.origin.y + r.size.height
                    // The selection fill is the day-cell-sized fill, not the
                    // full-grid background — bound it to roughly one cell.
                    && r.size.width <= cell_15.size.width * 1.5
                    && r.size.height <= cell_15.size.height * 1.5
            });
            assert!(
                marked,
                "p63-01 — the painted grid marks the selected day's cell with a \
                 distinct fill (read from the MockPainter op-stream at day 15's \
                 computed cell bounds {cell_15:?}). If absent, paint did not honor \
                 `selected.get()` (AP#18)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// External signal write round-trips to the painted grid (the widget owns NO
// private copy — the signal is the single source of truth, radio.rs idiom).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn external_signal_write_round_trips_to_painted_selection() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 10));
            let mut cal = CalendarView::new(selected.clone());

            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                },
            };

            // Externally write the signal (NOT through the widget) to April 20.
            selected.set(CalendarDate::from_ymd(2026, 4, 20));
            let mut _geometry_cal_1 = crate::common::FixtureGeometry::default();
            _geometry_cal_1.prepare(&mut cal, bounds);
            let painter = _geometry_cal_1.paint_into_mock(&cal);
            let cell_20 = cal
                .day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, 20))
                .expect("p63-01 — day 20 has a computed cell rect");
            let center = openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                cell_20.origin.x + cell_20.size.width * 0.5,
                cell_20.origin.y + cell_20.size.height * 0.5,
            );
            let marked = painter.rect_fill_calls().any(|(r, _p)| {
                center.x >= r.origin.x
                    && center.x <= r.origin.x + r.size.width
                    && center.y >= r.origin.y
                    && center.y <= r.origin.y + r.size.height
                    && r.size.width <= cell_20.size.width * 1.5
                    && r.size.height <= cell_20.size.height * 1.5
            });
            assert!(
                marked,
                "p63-01 — an EXTERNAL `selected.set(2026-04-20)` round-trips to the \
                 painted selection (the widget reads the signal in paint and owns no \
                 private copy)."
            );
        });
    });
}
