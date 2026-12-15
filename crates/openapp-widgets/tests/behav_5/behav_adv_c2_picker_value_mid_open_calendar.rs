//! Adversarial-conformance **Card L** — Picker value/options-vs-open-popup,
//! `CalendarView` arm (C2).
//!
//! # Condition class (census Card L, C2)
//!
//! > "Open the popup / begin keyboard month-nav, write the selected/options
//! > Signal from outside, continue interaction; assert the popup reflects the
//! > new value coherently and the highlighted cell stays valid."
//!
//! `CalendarView` is the leaf the whole picker family hosts. Its "open popup"
//! analogue is **header/keyboard month-nav**: the widget-local `visible_month`
//! Signal is browsed away from the bound `selected` month (via the production
//! `next_month`/`prev_month` path). This file drives that browse, then writes
//! the caller-owned `selected` Signal FROM OUTSIDE, and asserts the painted grid
//! reflects the new value coherently — the highlighted cell is either the
//! externally-written day (when it is on the browsed page) or NOTHING (when it
//! is not), never a phantom / wrong / OOB cell.
//!
//! # Oracle (documented, band-aid-immune)
//!
//! `calendar_view.rs` module doc §"State model" / §3.2 read-tracking:
//!   - "Each day-cell paints its selection fill iff its derived
//!     `CalendarDate == selected.get()`." — so the painted highlight tracks the
//!     LIVE `selected`, and only a day ON the currently-shown month grid can be
//!     highlighted.
//!   - `paint()` reads `visible_month.get()` (the grid) AND `selected.get()`
//!     (the highlight) via the SUBSCRIBING `get()`, "so an external write to
//!     either signal re-paints the grid with the new selection next frame."
//!   - CAL-2 (`move_selection` doc): keyboard roving after a header browse
//!     anchors INTO the displayed month, "so the arrow moves within the browsed
//!     page and re-pages to follow it".
//!
//! Observable = the **`MockPainter` op-stream** (`rect_fill_calls()`) at the
//! cell bounds `day_cell_rect_for_test` computes — the real downstream paint
//! effect, never a return value / trace proxy (the shipped
//! `calendar_view_selection_behavior.rs` idiom). A band-aid that fakes the
//! signal without painting the selection cannot satisfy it.
//!
//! # Verdicts
//!   - CV-1 GREEN: a browse + external same-page write highlights the new cell.
//!   - CV-2 GREEN: a browse + external OFF-page write highlights NOTHING (no
//!     phantom), the grid stays the browsed month, and a subsequent arrow rove
//!     lands a valid civil day on the (re-paged) grid (CAL-2 coherence).

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_signals::{Signal, SignalScope};

use openapp_widgets::{calendar_view, CalendarDate};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

// A surface comfortably fitting a 6-week × 7-day month grid + header.
const SURFACE_W: f32 = 320.0;
const SURFACE_H: f32 = 320.0;

fn bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W,
            height: SURFACE_H,
        },
    }
}

/// Is a distinct, roughly-one-cell selection fill painted whose rect contains
/// the center of `cell`? (The shipped selection-behavior idiom: bound the fill
/// to ~1 cell so the full-grid background does not count.)
// Every arm prepares this calendar at origin (0, 0), without a transform.
// Compare independently recorded Committed paint against its Local cell numbers.
fn cell_is_marked(
    painter: &MockPainter,
    cell: openapp_geo::space::Rect<openapp_geo::space::Local>,
) -> bool {
    let center = openapp_geo::space::Point::<openapp_geo::space::Local>::new(
        cell.origin.x + cell.size.width * 0.5,
        cell.origin.y + cell.size.height * 0.5,
    );
    painter.rect_fill_calls().any(|(r, _paint)| {
        center.x >= r.origin.x
            && center.x <= r.origin.x + r.size.width
            && center.y >= r.origin.y
            && center.y <= r.origin.y + r.size.height
            && r.size.width <= cell.size.width * 1.5
            && r.size.height <= cell.size.height * 1.5
    })
}

// ─────────────────────────────────────────────────────────────────────────
// CV-1 — browse the grid forward one month (header/keyboard month-nav active),
// then write `selected` FROM OUTSIDE to a day IN the browsed month. The painted
// grid must highlight that new day's cell (the open, browsed grid reflects the
// external write coherently).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn browse_then_external_same_page_write_highlights_new_cell() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed April 2026. visible_month seeds to April.
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 10));
            let mut cal = calendar_view(selected.clone());

            // Paint once so the header nav rects + day cells are cached.
            let mut _geometry_cal_0 = crate::common::FixtureGeometry::default();
            _geometry_cal_0.prepare(&mut cal, bounds());
            let _ = crate::native_paint_recorder::NativePaintRecorder::fixture_mock(
                &_geometry_cal_0,
                &cal,
            );

            // ── OPEN-analogue: browse the header forward to May (month-nav
            // active — the grid now shows a month DIFFERENT from `selected`). ──
            cal.next_month_for_test();
            _geometry_cal_0.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let _ = crate::native_paint_recorder::NativePaintRecorder::fixture_mock(
                &_geometry_cal_0,
                &cal,
            );

            // ── ADVERSITY: external write of `selected` to a day IN the browsed
            // (May) month, NOT through the widget. ──
            let new_day = CalendarDate::from_ymd(2026, 5, 20);
            selected.set(new_day);

            // A frame renders: the grid subscribes `selected.get()`, so the new
            // day's May cell is now the highlighted one.
            _geometry_cal_0.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let painter = crate::native_paint_recorder::NativePaintRecorder::fixture_mock(
                &_geometry_cal_0,
                &cal,
            );
            let cell = cal
                .day_cell_rect_for_test(new_day)
                .expect("CV-1 — May 20 is on the browsed grid, so it has a cell rect");
            assert!(
                cell_is_marked(&painter, cell),
                "CV-1 ORACLE (§3.2 subscribing paint): a header browse + an EXTERNAL \
                 `selected.set(2026-05-20)` re-paints the browsed grid with the new \
                 day highlighted (selection fill at {cell:?}, read off the MockPainter \
                 op-stream). If absent, paint did not honor `selected.get()`."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CV-2 — browse forward, then write `selected` FROM OUTSIDE to a day in a
// DIFFERENT month than the browsed page. The browsed grid must highlight
// NOTHING (no phantom cell), every painted day cell must belong to the browsed
// month, AND a subsequent arrow rove must land a VALID civil day on the
// (re-paged) grid — the highlighted cell stays valid (CAL-2 coherence).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn browse_then_external_offpage_write_no_phantom_then_rove_valid() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 15));
            let mut cal = calendar_view(selected.clone());
            let mut _geometry_cal_1 = crate::common::FixtureGeometry::default();
            _geometry_cal_1.prepare(&mut cal, bounds());
            let _ = crate::native_paint_recorder::NativePaintRecorder::fixture_mock(
                &_geometry_cal_1,
                &cal,
            );

            // Browse forward to May (visible_month == May 1).
            cal.next_month_for_test();
            _geometry_cal_1.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let _ = crate::native_paint_recorder::NativePaintRecorder::fixture_mock(
                &_geometry_cal_1,
                &cal,
            );

            // ── ADVERSITY: external write to a day in a DIFFERENT month (March),
            // which is NOT on the browsed May page. ──
            let off_page = CalendarDate::from_ymd(2026, 3, 3);
            selected.set(off_page);
            _geometry_cal_1.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let painter = crate::native_paint_recorder::NativePaintRecorder::fixture_mock(
                &_geometry_cal_1,
                &cal,
            );

            // (a) The off-page day has NO cell on the browsed grid, so it cannot
            //     be — and is not — highlighted (no phantom highlight).
            assert!(
                cal.day_cell_rect_for_test(off_page).is_none(),
                "CV-2 — an off-page (March) day is not on the browsed May grid, so it \
                 has no cell rect"
            );
            // (b) Every painted day cell belongs to the browsed month (May): the
            //     grid did not corrupt under the off-page write. Probe the whole
            //     1..=31 May range — each present cell must be a real May day, and
            //     May 1 / May 31 must be present (a well-formed 31-day grid).
            for day in 1u8..=31 {
                let d = CalendarDate::from_ymd(2026, 5, day);
                assert!(
                    cal.day_cell_rect_for_test(d).is_some(),
                    "CV-2 — the browsed grid shows every May day (May {day} missing)"
                );
            }
            // No selection fill lands on ANY May cell (the selected day is March).
            let any_may_marked = (1u8..=31).any(|day| {
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 5, day))
                    .is_some_and(|cell| cell_is_marked(&painter, cell))
            });
            assert!(
                !any_may_marked,
                "CV-2 ORACLE: with `selected` externally set to an OFF-page March day, \
                 NO May cell is highlighted — the highlight tracks `selected.get()` and \
                 only a day on the shown grid can be marked (no phantom/wrong cell)."
            );

            // (c) Continue interaction: an arrow rove. CAL-2 anchors into the
            //     DISPLAYED (May) month (projecting the selection's day-of-month)
            //     and re-pages to follow the moved day — the result must be a
            //     VALID civil day that is now on the visible grid (a valid,
            //     highlightable cell).
            cal.arrow_move_for_test(1); // ArrowRight +1 day
            _geometry_cal_1.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let painter2 = crate::native_paint_recorder::NativePaintRecorder::fixture_mock(
                &_geometry_cal_1,
                &cal,
            );
            let moved = selected.peek();
            // The moved day is a real civil date — month 1..=12, day 1..=31 (the
            // authoritative "valid highlightable cell" check is the cell lookup
            // below).
            assert!(
                (1..=31).contains(&moved.day) && (1..=12).contains(&moved.month),
                "CV-2 — after the rove the selection is a valid civil date, got {moved:?}"
            );
            // And it is on the currently-shown grid, so its cell exists and is
            // highlighted — the highlighted cell stays valid.
            let moved_cell = cal.day_cell_rect_for_test(moved).unwrap_or_else(|| {
                panic!(
                    "CV-2 ORACLE (CAL-2 re-page): the roved selection {moved:?} must be on \
                     the re-paged visible grid (a valid highlightable cell)"
                )
            });
            assert!(
                cell_is_marked(&painter2, moved_cell),
                "CV-2 ORACLE: after the arrow rove the moved day is painted highlighted \
                 on the visible grid (selection fill at {moved_cell:?}). The highlighted \
                 cell stays valid across the browse + external write + rove."
            );
        });
    });
}
