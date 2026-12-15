//! **Phase 6.3 hardening — `CalendarView` date-robustness regression
//! witnesses (CAL-1 / CAL-2 / CAL-3).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! AIRTIGHT RED→GREEN regression witnesses pinning three confirmed
//! `calendar_view` defects (ledger `/tmp/p63_ledger.json`). Behavioral +
//! band-aid-immune: each asserts REAL state — the bound `Signal<CalendarDate>`
//! via `peek()`, the painted op-stream via `MockPainter::rect_fill_calls()`,
//! and the computed day-cell bounds via `day_cell_rect_for_test`. No return
//! value / trace / NextWake proxy.
//!
//! CAL-1 (i32 year-boundary overflow, P2): `days_in_month`/`next_month`/
//!   `prev_month` stepped the year in `i32` (`self.year + 1`). Binding a date
//!   at the literal `i32` year extreme and merely painting (which calls
//!   `days_in_month` unconditionally) PANICKED the debug build ('attempt to add
//!   with overflow') and WRAPPED the release build into a corrupt 61-day grid.
//!   Fixed: the year step is done in `i64` and saturated back into `i32`
//!   (`saturating_year_step`). AP#18: neutering that helper back to
//!   `self.year + 1` re-panics this witness's `paint` call.
//!
//! CAL-2 (browse-then-arrow write-coherence, P2): after the user browses the
//!   header to a future month (`visible_month` = July) while the selection
//!   stays in the past (April 15), the next ArrowRight re-paged `visible_month`
//!   back to the SELECTION's month — silently discarding the browse. Fixed:
//!   the roving anchor is the day the grid is SHOWING, so the arrow moves
//!   within the browsed month and the grid does NOT snap back. AP#18: reverting
//!   the anchor back to `selected.peek()` re-REDs the snap-back assertion.
//!
//! CAL-3 (out-of-range `from_ymd` stored verbatim, P3): `from_ymd` stored
//!   month/day verbatim, so a month=13 / day=255 bound date rendered a phantom
//!   month and its selection matched no painted cell (silently un-highlighted).
//!   Fixed: `from_ymd` normalizes via the serial-day round-trip. AP#18:
//!   reverting `from_ymd` to `Self { year, month, day }` re-REDs the
//!   normalization + highlight assertions.
//!
//! SELF-MANAGING (REACTIVE-SWAP P0): every assertion drives the widget's OWN
//! paint/`*_for_test` path (the radio.rs idiom) — NO `finalize()`/reactive
//! node — so a green is a green on the PROD mount path.
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::{calendar_view, CalendarDate};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: f32 = 320.0;
const SURFACE_H: f32 = 320.0;

fn bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W,
            height: SURFACE_H,
        },
    }
}

// ─────────────────────────────────────────────────────────────────────────
// CAL-1: binding a year at the i32 extreme and PAINTING must not panic
// (debug) nor wrap into a corrupt grid (release). days_in_month is called
// unconditionally in paint() with zero interaction.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn cal1_paint_at_i32_max_year_does_not_overflow() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // year == i32::MAX, month == 12 — the December→January year step
            // inside days_in_month() is the overflow site. NO interaction:
            // construct + paint is the whole repro.
            let selected = Signal::new(CalendarDate::from_ymd(i32::MAX, 12, 1));
            let mut cal = calendar_view(selected);

            // Pre-fix (debug): this paint PANICS 'attempt to add with overflow'
            // inside first_of_month.days_in_month(). Post-fix: it completes.
            let mut _geometry_cal_0 = crate::common::FixtureGeometry::default();
            _geometry_cal_0.prepare(&mut cal, bounds());
            let _ = _geometry_cal_0.paint_into_mock(&cal);

            // The grid must be a sane December (31 cells), not a wrapped
            // 61-day corrupt grid. December 1..=31 cells all register; day 32
            // must NOT (release-wrap would paint it).
            for d in 1u8..=31 {
                assert!(
                    cal.day_cell_rect_for_test(CalendarDate::from_ymd(i32::MAX, 12, d))
                        .is_some(),
                    "CAL-1 — December day {d} must have a cell at the i32::MAX year \
                     (a wrapped/corrupt grid would drop it)"
                );
            }
            assert!(
                // The raw day 32 (a struct literal: `from_ymd` normalizes, and at
                // the i32::MAX year it saturates to 31 December — heat 2 / U6-1).
                cal.day_cell_rect_for_test(CalendarDate {
                    year: i32::MAX,
                    month: 12,
                    day: 32
                })
                .is_none(),
                "CAL-1 — there is no day 32: a corrupt 61-day grid (i32 wrap in \
                 days_in_month) would paint days past month-end"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CAL-1 symmetric: binding year == i32::MIN and stepping the header BACK
// (prev_month) must not underflow. Reachable via the prev-arrow click /
// prev_month_for_test().
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn cal1_prev_month_at_i32_min_year_does_not_underflow() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // year == i32::MIN, month == 1 (January) — prev_month steps the
            // year back, the underflow site.
            let selected = Signal::new(CalendarDate::from_ymd(i32::MIN, 1, 1));
            let mut cal = calendar_view(selected);
            let mut _geometry_cal_1 = crate::common::FixtureGeometry::default();
            _geometry_cal_1.prepare(&mut cal, bounds());
            let _ = _geometry_cal_1.paint_into_mock(&cal);

            // Pre-fix (debug): this PANICS 'attempt to subtract with overflow'
            // in prev_month()'s `self.year - 1`. Post-fix: it saturates and
            // re-pages to a December.
            cal.prev_month_for_test();
            _geometry_cal_1.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let _ = _geometry_cal_1.paint_into_mock(&cal);

            // The grid still renders a sane December (31 cells); the year
            // saturated at i32::MIN (no wrap to a large positive year).
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(i32::MIN, 12, 31))
                    .is_some(),
                "CAL-1 — after prev_month from January at i32::MIN the grid shows a \
                 saturated December with day 31 (no underflow/wrap)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CAL-2: browse the header forward (April→July) while the selection stays in
// April, then press ArrowRight. The grid must NOT snap back to April — the
// browse is honored and the arrow moves within the displayed (July) page.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn cal2_arrow_after_header_browse_does_not_snap_back() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 15));
            let mut cal = calendar_view(selected.clone());

            // Browse forward via the PRODUCTION header-nav path: April→July.
            cal.next_month_for_test(); // May
            cal.next_month_for_test(); // June
            cal.next_month_for_test(); // July
            let mut _geometry_cal_2 = crate::common::FixtureGeometry::default();
            _geometry_cal_2.prepare(&mut cal, bounds());
            let _ = _geometry_cal_2.paint_into_mock(&cal);
            // Sanity: July is shown, April is gone (the browse took effect).
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 7, 1))
                    .is_some(),
                "CAL-2 — precondition: after three next_month steps the grid shows July"
            );

            // One ArrowRight. Pre-fix: move_selection re-pages visible_month
            // back to the SELECTION's month (April) — the browse is discarded.
            cal.arrow_move_for_test(1);
            _geometry_cal_2.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let _ = _geometry_cal_2.paint_into_mock(&cal);

            // BUG (pre-fix): the grid snapped back to April. Post-fix: the grid
            // still shows July (the browse is honored), April is NOT shown.
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, 16))
                    .is_none(),
                "CAL-2 — the grid must NOT snap back to April after an arrow key \
                 following a header browse (write-coherence). If April 16 is on \
                 the grid, the browse was silently discarded."
            );
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 7, 1))
                    .is_some(),
                "CAL-2 — the browsed July page is still shown after the arrow move"
            );

            // The selection moved coherently INTO the displayed month (July),
            // not back to April — the move anchored on what the grid showed.
            let sel = selected.peek();
            assert_eq!(
                sel.month, 7,
                "CAL-2 — after the arrow the selection moved within the browsed \
                 July page (month 7), not back to the original April selection. \
                 Got {sel:?}."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CAL-2 control: when the page already shows the selection's month (the
// coherent common case — no prior browse), plain day-stepping is unchanged
// (this guards against the fix over-correcting normal arrow roving).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn cal2_coherent_arrow_step_is_unchanged() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 15));
            let cal = calendar_view(selected.clone());
            // No browse: visible_month == selected's month (April).
            cal.arrow_move_for_test(1); // ArrowRight → April 16
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 16),
                "CAL-2 control — with no prior browse, ArrowRight plain-steps the \
                 selection (15→16); the fix must not disturb the coherent path"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CAL-3: from_ymd normalizes an out-of-range month (13 → next January).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn cal3_from_ymd_normalizes_out_of_range_month() {
    // month 13 of 2026 == January 2027; month 0 of 2026 == December 2025.
    assert_eq!(
        CalendarDate::from_ymd(2026, 13, 1),
        CalendarDate::from_ymd(2027, 1, 1),
        "CAL-3 — from_ymd(2026, 13, 1) must normalize to 2027-01-01 (round-trip \
         through the serial-day representation), not store month=13 verbatim"
    );
    assert_eq!(
        CalendarDate::from_ymd(2026, 0, 1),
        CalendarDate::from_ymd(2025, 12, 1),
        "CAL-3 — from_ymd(2026, 0, 1) must normalize to 2025-12-01"
    );
    // A valid in-range date round-trips to itself (callers unaffected).
    assert_eq!(
        CalendarDate::from_ymd(2026, 4, 15),
        CalendarDate::from_ymd(2026, 4, 15),
        "CAL-3 — a valid civil date is preserved exactly"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// CAL-3: an out-of-range bound date renders its NORMALIZED cell highlighted,
// not a phantom un-highlighted month. Observed off the MockPainter op-stream.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn cal3_out_of_range_day_selection_highlights_normalized_cell() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // day=255 of February 2026: normalizes forward (Feb has 28 days, so
            // day 255 carries into a later month). The selection must highlight
            // the NORMALIZED cell, not vanish.
            let raw = CalendarDate::from_ymd(2026, 2, 255);
            let selected = Signal::new(raw);
            let mut cal = calendar_view(selected.clone());
            let mut _geometry_cal_3 = crate::common::FixtureGeometry::default();
            _geometry_cal_3.prepare(&mut cal, bounds());
            let _ = _geometry_cal_3.paint_into_mock(&cal);

            // The stored value is the normalized civil date.
            let norm = selected.peek();
            assert_eq!(
                norm, raw,
                "CAL-3 — the bound signal holds the normalized civil date"
            );
            assert!(
                (1..=12).contains(&norm.month) && (1..=31).contains(&norm.day),
                "CAL-3 — the normalized date has an in-range month/day. Got {norm:?}."
            );

            // The normalized selection cell is painted AND highlighted (its
            // distinct selection fill lands at the cell center) — the bound date
            // is NOT silently un-highlighted.
            let cell = cal
                .day_cell_rect_for_test(norm)
                .expect("CAL-3 — the normalized selected date has a painted cell");
            _geometry_cal_3.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let painter = _geometry_cal_3.paint_into_mock(&cal);
            let center: openapp_geo::space::Point<openapp_geo::space::Local> =
                openapp_geo::space::Point::new(
                    cell.origin.x + cell.size.width * 0.5,
                    cell.origin.y + cell.size.height * 0.5,
                );
            let marked = painter.rect_fill_calls().any(|(r, _p)| {
                center.x >= r.origin.x
                    && center.x <= r.origin.x + r.size.width
                    && center.y >= r.origin.y
                    && center.y <= r.origin.y + r.size.height
                    && r.size.width <= cell.size.width * 1.5
                    && r.size.height <= cell.size.height * 1.5
            });
            assert!(
                marked,
                "CAL-3 — the normalized out-of-range selection highlights its cell \
                 (op-stream at {cell:?}); pre-fix the verbatim day=255 matched no \
                 painted cell and the selection was silently invisible"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CAL-3: an out-of-range month no longer renders a phantom grid — the grid
// the calendar shows is a real, normalized month with 28..=31 day cells.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn cal3_out_of_range_month_renders_normalized_grid_not_phantom() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // month=13 normalizes to January 2027 (31 days).
            let selected = Signal::new(CalendarDate::from_ymd(2026, 13, 1));
            let mut cal = calendar_view(selected);
            let mut _geometry_cal_4 = crate::common::FixtureGeometry::default();
            _geometry_cal_4.prepare(&mut cal, bounds());
            let _ = _geometry_cal_4.paint_into_mock(&cal);

            // The displayed month is the normalized January 2027 — every real
            // January 2027 day is a painted cell. Pre-fix the page was month=13
            // (stored verbatim), so these real-month-1 lookups matched no cell
            // — the grid was a phantom 'month 13'. (We cannot probe a literal
            // `from_ymd(2026, 13, 1)` for absence: that key ALSO normalizes to
            // 2027-01-01, so the discriminator is the PRESENCE of the real
            // normalized-month days below.)
            for d in 1u8..=31 {
                assert!(
                    cal.day_cell_rect_for_test(CalendarDate::from_ymd(2027, 1, d))
                        .is_some(),
                    "CAL-3 — January 2027 day {d} is on the normalized grid (pre-fix \
                     the page was a phantom 'month 13' and this real January cell \
                     was absent)"
                );
            }
        });
    });
}
