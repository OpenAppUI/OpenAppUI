//! **Phase 6.3 hardening — `CalendarView` behavioral coverage closure.**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! Additive BAND-AID-IMMUNE behavioral coverage for `CalendarView`. The two
//! existing behavioral witnesses (`calendar_view_selection_behavior.rs`,
//! `calendar_view_header_keyboard_a11y.rs`) + the CAL-1/2/3 robustness suite
//! drive the `*_for_test` production helpers + paint, but they NEVER reach the
//! real `Widget::handle` event arms (the pointer hit-test, the header-nav
//! click arms, the keyboard `KeyDown` arms, the repeat/other-key fall-through),
//! the `today`-highlight paint pass, nor the `Widget::type_name` /
//! `activates_on_space_enter` contract. This file closes those regions through
//! the SAME production dispatch path the runtime uses — a bare `EventCtx`
//! driving `Widget::handle` (the established crate idiom,
//! `behav_p62_dropdown_disabled_and_keynav.rs::dispatch`) — and asserts REAL
//! observables only: the bound `Signal<CalendarDate>` via `peek()`, the
//! `EventResult` the handler returns, the painted op-stream via
//! `MockPainter::rect_fill_calls()`, the computed day-cell bounds via
//! `day_cell_rect_for_test`, and the a11y node fields. NEVER a source string,
//! a trace, or a `NextWake` proxy.
//!
//! AP#18 (representative): reverting `self.select(date)` in the MouseUp day-cell
//! arm re-REDs `pointer_click_on_day_cell_selects_it`; reverting
//! `self.next_month()` in the next-arrow arm re-REDs
//! `pointer_click_on_next_arrow_advances_month`; reverting the `KeyDown`
//! `ArrowRight` arm re-REDs `keydown_arrow_right_moves_selection_via_handle`;
//! dropping the `date == today` highlight branch re-REDs
//! `binding_today_paints_a_distinct_today_highlight`.
//!
//! SELF-MANAGING (REACTIVE-SWAP P0): every assertion drives the widget's OWN
//! paint + `Widget::handle` path (the radio.rs idiom) — NO
//! `finalize()`/reactive node — so a green is a green on the PROD mount path.
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{BoxConstraints, Size};
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{calendar_view, CalendarDate, CalendarView};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, solved_size};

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

/// Dispatch a synthetic event into a widget's `Widget::handle` via a bare
/// `EventCtx` — the established crate idiom
/// (`behav_p62_dropdown_disabled_and_keynav.rs::dispatch`). Drives the SAME
/// production handler the runtime calls, so the asserted state mutations
/// (`selected.set` / `visible_month.set`) are the genuine event mechanism.
fn dispatch<W: Widget>(
    scope: &SignalScope,
    w: &W,
    e: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

/// Center point of a cell rect.
fn center(
    source: &crate::common::FixtureGeometry,
    r: openapp_geo::space::Rect<openapp_geo::space::Local>,
) -> Point {
    let bounds = source.bounds().expect("fixture allocation is published");
    Point::new(
        bounds.origin.x + r.origin.x + r.size.width * 0.5,
        bounds.origin.y + r.origin.y + r.size.height * 0.5,
    )
}

// ═════════════════════════════════════════════════════════════════════════
// Pointer hit-test — the `Widget::handle` MouseUp day-cell arm. A click
// inside a painted day cell writes the bound signal to that day (the real
// production hit-test the runtime drives) and returns `Handled`.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn pointer_click_on_day_cell_selects_it() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 1));
            let mut cal = calendar_view(selected.clone());

            // Paint to cache the per-day cell rects + the widget bounds the
            // hit-test reads.
            let mut _geometry_cal_0 = crate::common::FixtureGeometry::default();
            _geometry_cal_0.prepare(&mut cal, bounds());
            let _ = _geometry_cal_0.paint_into_mock(&cal);
            let cell_18 = cal
                .day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, 18))
                .expect("April 18 has a painted cell");

            // Click the center of April 18's cell through the production handler.
            let r = dispatch(&scope, &cal, &{
                let __w606_input_0 = center(&_geometry_cal_0, cell_18);
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Handled,
                "a click inside a day cell is Handled by the MouseUp arm"
            );
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 18),
                "the pointer hit-test writes the bound Signal<CalendarDate> to \
                 the clicked day (April 18). If still the seed, the day-cell \
                 select arm was reverted (AP#18)."
            );

            // The newly-selected cell is now painted with its distinct fill.
            _geometry_cal_0.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let painter = _geometry_cal_0.paint_into_mock(&cal);
            let c = center(&_geometry_cal_0, cell_18);
            let marked = painter.rect_fill_calls().any(|(rect, _p)| {
                c.x >= rect.origin.x
                    && c.x <= rect.origin.x + rect.size.width
                    && c.y >= rect.origin.y
                    && c.y <= rect.origin.y + rect.size.height
                    && rect.size.width <= cell_18.size.width * 1.5
                    && rect.size.height <= cell_18.size.height * 1.5
            });
            assert!(
                marked,
                "after the pointer select, the grid marks April 18's cell \
                 (op-stream at {cell_18:?})"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Pointer reject — a MouseUp OUTSIDE the cached widget bounds is Ignored and
// leaves the selection untouched (the early-reject arm of handle()).
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn pointer_click_outside_bounds_is_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let seed = CalendarDate::from_ymd(2026, 4, 10);
            let selected = Signal::new(seed);
            let mut cal = calendar_view(selected.clone());
            let mut _geometry_cal_1 = crate::common::FixtureGeometry::default();
            _geometry_cal_1.prepare(&mut cal, bounds());
            let _ = _geometry_cal_1.paint_into_mock(&cal);

            // Far below/right of the 320×320 surface — outside the cached bounds.
            let r = dispatch(&scope, &cal, &{
                let __w606_input_0 =
                    openapp_geo::space::Point::new(SURFACE_W + 50.0, SURFACE_H + 50.0);
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Ignored,
                "a MouseUp outside the cached widget bounds is early-rejected \
                 (Ignored), not routed to the day cells"
            );
            assert_eq!(
                selected.peek(),
                seed,
                "an out-of-bounds click leaves the bound selection untouched"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Pointer in-bounds-but-no-cell — a MouseUp inside the widget bounds but in a
// blank pad slot (and not on a nav arrow) is Ignored with no selection change.
// Drives the day-cell loop's fall-through to `EventResult::Ignored`.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn pointer_click_in_blank_header_gap_is_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let seed = CalendarDate::from_ymd(2026, 4, 10);
            let selected = Signal::new(seed);
            let mut cal = calendar_view(selected.clone());
            let mut _geometry_cal_2 = crate::common::FixtureGeometry::default();
            _geometry_cal_2.prepare(&mut cal, bounds());
            let _ = _geometry_cal_2.paint_into_mock(&cal);

            // The weekday-name row sits in the header band (row 1), inside the
            // widget bounds but it is NOT a day cell and NOT a nav arrow. With
            // 8 total rows on a 320px surface each row is 40px; the weekday row
            // spans y∈[40,80). Pick a central column to dodge the prev/next
            // arrows (which sit in the FIRST header row, y∈[0,40)).
            let blank = openapp_geo::space::Point::new(SURFACE_W * 0.5, 60.0);
            // Confirm no day cell actually contains this point (robustness: the
            // assertion below is only meaningful if the point is genuinely
            // off every registered cell).
            let on_a_cell = (1u8..=30).any(|d| {
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, d))
                    .is_some_and(|cell| {
                        blank.x >= cell.origin.x
                            && blank.x < cell.origin.x + cell.size.width
                            && blank.y >= cell.origin.y
                            && blank.y < cell.origin.y + cell.size.height
                    })
            });
            assert!(
                !on_a_cell,
                "precondition: the probe point is off every day cell"
            );

            let r = dispatch(&scope, &cal, &{
                let __w606_input_0 = blank;
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Ignored,
                "an in-bounds MouseUp that lands on no day cell and no nav arrow \
                 falls through the cell loop to Ignored"
            );
            assert_eq!(
                selected.peek(),
                seed,
                "a click on a blank gap leaves the selection untouched"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Pointer header nav — a click on the NEXT arrow rect (header row, last
// column) advances the visible month through the production `next_month` path
// (the `rect_contains` hit-test arm), re-laying the grid.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn pointer_click_on_next_arrow_advances_month() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 15));
            let mut cal = calendar_view(selected.clone());
            let mut _geometry_cal_3 = crate::common::FixtureGeometry::default();
            _geometry_cal_3.prepare(&mut cal, bounds());
            let _ = _geometry_cal_3.paint_into_mock(&cal);
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, 1))
                    .is_some(),
                "precondition: April is shown"
            );

            // The next arrow occupies the last column of the FIRST header row:
            // x ∈ [(cols-1)*cell_w, cols*cell_w), y ∈ [0, cell_h). cell_w =
            // 320/7, cell_h = 320/8 = 40. Aim at the center of that rect.
            let cell_w = SURFACE_W / 7.0;
            let next_arrow = openapp_geo::space::Point::new(6.0 * cell_w + cell_w * 0.5, 20.0);
            let r = dispatch(&scope, &cal, &{
                let __w606_input_0 = next_arrow;
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Handled,
                "a click on the next-arrow rect is Handled (the header nav arm)"
            );

            // Re-paint: the grid now shows May (April 1 is gone, May 1 present).
            _geometry_cal_3.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let _ = _geometry_cal_3.paint_into_mock(&cal);
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 5, 1))
                    .is_some(),
                "after the next-arrow click the grid advanced to May. If May is \
                 absent, the next_month nav write was reverted (AP#18)."
            );
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, 1))
                    .is_none(),
                "April is no longer on the grid after the next-arrow click"
            );
            // The bound SELECTION is untouched by header browsing.
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 15),
                "header navigation does not move the bound selection"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Pointer header nav — a click on the PREV arrow rect (header row, first
// column) steps the visible month back through the production `prev_month`
// path, crossing the year boundary January→previous December.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn pointer_click_on_prev_arrow_steps_back_across_year() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // January 2026 — prev steps to December 2025 (the year rolls back).
            let selected = Signal::new(CalendarDate::from_ymd(2026, 1, 15));
            let mut cal = calendar_view(selected);
            let mut _geometry_cal_4 = crate::common::FixtureGeometry::default();
            _geometry_cal_4.prepare(&mut cal, bounds());
            let _ = _geometry_cal_4.paint_into_mock(&cal);
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 1, 1))
                    .is_some(),
                "precondition: January 2026 is shown"
            );

            // The prev arrow occupies the first column of the first header row.
            let cell_w = SURFACE_W / 7.0;
            let prev_arrow = openapp_geo::space::Point::new(cell_w * 0.5, 20.0);
            let r = dispatch(&scope, &cal, &{
                let __w606_input_0 = prev_arrow;
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Handled,
                "a click on the prev-arrow rect is Handled (the header nav arm)"
            );

            _geometry_cal_4.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let _ = _geometry_cal_4.paint_into_mock(&cal);
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2025, 12, 31))
                    .is_some(),
                "the prev-arrow click rolled the grid back to December 2025 \
                 (the year crossed January→December). If absent, the prev_month \
                 nav write was reverted (AP#18)."
            );
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 1, 1))
                    .is_none(),
                "January 2026 is no longer on the grid after the prev-arrow click"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Keyboard arm — each Arrow key reaches `Widget::handle`'s `KeyDown` arm
// and writes the bound signal by its day delta (Right +1, Left -1, Down +7,
// Up -7). Drives the FOUR match arms through the real handler (not the
// `arrow_move_for_test` side door).
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn keydown_arrow_right_moves_selection_via_handle() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 15));
            let mut cal = CalendarView::new(selected.clone());
            let mut geometry = common::FixtureGeometry::default();
            geometry.prepare(&mut cal, bounds());

            assert_eq!(
                dispatch(&scope, &cal, &{
                    let __w606_input_0 = Key::ArrowRight;
                    let key: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled,
                "ArrowRight is Handled by the KeyDown arm"
            );
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 16),
                "ArrowRight (+1) via handle() advances the bound date 15→16"
            );

            assert_eq!(
                dispatch(&scope, &cal, &{
                    let __w606_input_0 = Key::ArrowLeft;
                    let key: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled,
                "ArrowLeft is Handled"
            );
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 15),
                "ArrowLeft (-1) via handle() steps the bound date 16→15"
            );

            assert_eq!(
                dispatch(&scope, &cal, &{
                    let __w606_input_0 = Key::ArrowDown;
                    let key: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled,
                "ArrowDown is Handled"
            );
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 22),
                "ArrowDown (+7) via handle() advances one week 15→22"
            );

            assert_eq!(
                dispatch(&scope, &cal, &{
                    let __w606_input_0 = Key::ArrowUp;
                    let key: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled,
                "ArrowUp is Handled"
            );
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 15),
                "ArrowUp (-7) via handle() steps back one week 22→15"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Keyboard fall-through — a non-arrow KeyDown is Ignored (the `_ =>` arm), and
// a REPEAT arrow is Ignored (the `if !*repeat` guard) — neither moves the
// selection.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn keydown_non_arrow_and_repeat_are_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let seed = CalendarDate::from_ymd(2026, 4, 15);
            let selected = Signal::new(seed);
            let cal = CalendarView::new(selected.clone());

            // A non-arrow key (Enter) hits the `_ => Ignored` arm.
            assert_eq!(
                dispatch(&scope, &cal, &{
                    let __w606_input_0 = Key::Enter;
                    let key: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Ignored,
                "a non-arrow KeyDown (Enter) is Ignored by the roving match"
            );
            assert_eq!(
                selected.peek(),
                seed,
                "a non-arrow key leaves the selection untouched"
            );

            // A REPEAT ArrowRight is gated out by `if !*repeat` → Ignored.
            let repeat_right = openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowRight,
                modifiers: Modifiers::default(),
                repeat: true,
            }
            .build();
            assert_eq!(
                dispatch(&scope, &cal, &repeat_right),
                EventResult::Ignored,
                "a REPEAT arrow KeyDown is gated out (`if !*repeat`) → Ignored"
            );
            assert_eq!(
                selected.peek(),
                seed,
                "a repeat arrow does not move the selection"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Non-Left mouse + unrelated event — the MouseUp arm only matches
// `MouseButton::Left`; a right-button MouseUp and a MouseMove both fall to the
// outer `_ => Ignored` arm without touching the selection.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn non_left_mouse_and_other_events_are_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let seed = CalendarDate::from_ymd(2026, 4, 15);
            let selected = Signal::new(seed);
            let mut cal = calendar_view(selected.clone());
            let mut _geometry_cal_5 = crate::common::FixtureGeometry::default();
            _geometry_cal_5.prepare(&mut cal, bounds());
            let _ = _geometry_cal_5.paint_into_mock(&cal);

            // A right-button MouseUp over a real day cell is NOT the Left arm.
            let cell_18 = cal
                .day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, 18))
                .expect("April 18 cell");
            let right_up = openapp_platform::input_recipe::MouseUp {
                pos: center(&_geometry_cal_5, cell_18),
                button: MouseButton::Right,
                modifiers: Modifiers::default(),
            }
            .build();
            assert_eq!(
                dispatch(&scope, &cal, &right_up),
                EventResult::Ignored,
                "a non-Left MouseUp does not match the day-select arm → Ignored"
            );

            // A MouseMove falls to the outer `_ => Ignored` arm.
            let mv = openapp_platform::input_recipe::MouseMove {
                pos: center(&_geometry_cal_5, cell_18),
                modifiers: Modifiers::default(),
            }
            .build();
            assert_eq!(
                dispatch(&scope, &cal, &mv),
                EventResult::Ignored,
                "an unrelated event (MouseMove) is Ignored"
            );

            assert_eq!(
                selected.peek(),
                seed,
                "neither a right-click nor a move changes the selection"
            );
        });
    });
}

/// Today's civil `(year, month, day)` — the ONE `CalendarDate::today()` the
/// widget paints its today mark on (heat 2 / U6-1 c: the shared clock's date in
/// the user's zone).
fn today_ymd() -> (i32, u8, u8) {
    let today = CalendarDate::today();
    (today.year, today.month, today.day)
}

// ═════════════════════════════════════════════════════════════════════════
// today-highlight — binding the system `today` paints a DISTINCT today-fill
// (a faint rrect, alpha 0x1A) on today's cell, a separate paint pass from the
// selection fill. Drives the `date == today` branch in paint().
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn binding_today_paints_a_distinct_today_highlight() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed the visible month to today's month so today's cell is on the
            // grid. We bind a DIFFERENT day (the 1st of today's month, unless
            // today IS the 1st) as the selection so the today-fill is a
            // separate paint pass from the selection fill.
            let (ty, tm, td) = today_ymd();
            let today = CalendarDate::from_ymd(ty, tm, td);
            // Pick a selection that is NOT today: the 1st, or the 2nd if today
            // happens to be the 1st.
            let sel_day = if today.day == 1 { 2 } else { 1 };
            let selected = Signal::new(CalendarDate::from_ymd(today.year, today.month, sel_day));
            let mut cal = calendar_view(selected);

            let mut _geometry_cal_6 = crate::common::FixtureGeometry::default();
            _geometry_cal_6.prepare(&mut cal, bounds());
            let painter = _geometry_cal_6.paint_into_mock(&cal);
            let today_cell = cal
                .day_cell_rect_for_test(today)
                .expect("today's cell is on the visible (today's-month) grid");
            let c = center(&_geometry_cal_6, today_cell);

            // A fill lands at today's cell center bounded to roughly one cell —
            // the today-highlight rrect. (The selection fill is on a DIFFERENT
            // cell, so any fill at today's center is the today-highlight.)
            let highlighted = painter.rect_fill_calls().any(|(rect, _p)| {
                c.x >= rect.origin.x
                    && c.x <= rect.origin.x + rect.size.width
                    && c.y >= rect.origin.y
                    && c.y <= rect.origin.y + rect.size.height
                    && rect.size.width <= today_cell.size.width * 1.5
                    && rect.size.height <= today_cell.size.height * 1.5
            });
            assert!(
                highlighted,
                "today's cell carries a distinct today-highlight fill (op-stream \
                 at {today_cell:?}). If absent, the `date == today` highlight \
                 branch was reverted (AP#18)."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Widget contract — `type_name` + `activates_on_space_enter` (the keyboard
// activation-consent contract, mirroring RadioGroup) + `is_focusable`.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn widget_contract_type_name_focus_and_activation_consent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 1));
            let cal = CalendarView::new(selected);

            assert_eq!(
                <CalendarView as Widget>::type_name(&cal),
                "CalendarView",
                "type_name is the stable widget identifier"
            );
            assert!(
                <CalendarView as Widget>::activates_on_space_enter(&cal),
                "CalendarView consents to keyboard activation (Arrow roving \
                 reaches handle()'s KeyDown arm), mirroring RadioGroup"
            );
            assert!(
                <CalendarView as Widget>::is_focusable(&cal),
                "CalendarView is focusable (it owns keyboard roving)"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Month-wrap branches — `next_month` December→January (year rolls forward) and
// `prev_month` January→December (year rolls back), driven through the
// production `*_for_test` nav helpers + observed off the re-laid grid.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn next_month_across_december_rolls_year_forward() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // December 2026 — next_month crosses into January 2027.
            let selected = Signal::new(CalendarDate::from_ymd(2026, 12, 10));
            let mut cal = calendar_view(selected);
            let mut _geometry_cal_7 = crate::common::FixtureGeometry::default();
            _geometry_cal_7.prepare(&mut cal, bounds());
            let _ = _geometry_cal_7.paint_into_mock(&cal);
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 12, 1))
                    .is_some(),
                "precondition: December 2026 is shown"
            );

            cal.next_month_for_test();
            _geometry_cal_7.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let _ = _geometry_cal_7.paint_into_mock(&cal);
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2027, 1, 1))
                    .is_some(),
                "next_month from December rolls the year forward to January 2027"
            );
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 12, 1))
                    .is_none(),
                "December 2026 is no longer shown after the year-forward wrap"
            );
        });
    });
}

#[test]
fn prev_month_across_january_rolls_year_back() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // January 2026 — prev_month crosses back into December 2025.
            let selected = Signal::new(CalendarDate::from_ymd(2026, 1, 10));
            let mut cal = calendar_view(selected);
            let mut _geometry_cal_8 = crate::common::FixtureGeometry::default();
            _geometry_cal_8.prepare(&mut cal, bounds());
            let _ = _geometry_cal_8.paint_into_mock(&cal);
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 1, 1))
                    .is_some(),
                "precondition: January 2026 is shown"
            );

            cal.prev_month_for_test();
            _geometry_cal_8.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let _ = _geometry_cal_8.paint_into_mock(&cal);
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2025, 12, 1))
                    .is_some(),
                "prev_month from January rolls the year back to December 2025"
            );
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 1, 1))
                    .is_none(),
                "January 2026 is no longer shown after the year-back wrap"
            );
        });
    });
}

#[test]
fn prev_month_within_year_steps_back_one_month() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // April 2026 — prev_month steps to March 2026 WITHIN the same year
            // (the `month > 1` non-wrap branch).
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 10));
            let mut cal = calendar_view(selected);
            let mut _geometry_cal_9 = crate::common::FixtureGeometry::default();
            _geometry_cal_9.prepare(&mut cal, bounds());
            let _ = _geometry_cal_9.paint_into_mock(&cal);
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, 1))
                    .is_some(),
                "precondition: April 2026 is shown"
            );

            cal.prev_month_for_test();
            _geometry_cal_9.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let _ = _geometry_cal_9.paint_into_mock(&cal);
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 3, 1))
                    .is_some(),
                "prev_month from April steps back to March 2026 (same year, the \
                 non-wrap branch)"
            );
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, 1))
                    .is_none(),
                "April 2026 is no longer shown after stepping back to March"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// `day_activated()` one-shot — a user-initiated selection (pointer / keyboard,
// both routed through `select`) fires the Event with the chosen day (owner
// ruling #1: the selection itself is state on the bound Signal; the gesture is
// an `Event<CalendarDate>` a subscriber observes at the flush). Drives the
// lazy event slot + its fire in `select`.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn day_activated_event_fires_with_chosen_day() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 1));
            let fired: Rc<Cell<Option<CalendarDate>>> = Rc::new(Cell::new(None));
            let sink = fired.clone();
            let mut cal = calendar_view(selected.clone());
            let mut geometry = common::FixtureGeometry::default();
            geometry.prepare(&mut cal, bounds());
            let _sub = cal
                .day_activated()
                .subscribe(move |d: &CalendarDate| sink.set(Some(*d)));

            // A keyboard ArrowRight is a user-initiated selection → select() →
            // `day_activated` fires with the moved day (April 2), delivered at
            // the flush.
            assert_eq!(
                dispatch(&scope, &cal, &{
                    let __w606_input_0 = Key::ArrowRight;
                    let key: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled,
                "ArrowRight selects via the production handler"
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fired.get(),
                Some(CalendarDate::from_ymd(2026, 4, 2)),
                "day_activated fired with the chosen day (April 2). If None, the \
                 event was not fired by select()."
            );
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 2),
                "the same select() write moved the bound signal"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// `Renderable::layout` — the widget reports its intrinsic 280×280 constrained
// by the incoming constraints. Drives the layout body + `c.constrain`.
//
// **Card C5 (graceful shrink + honest minimum) SUPERSEDES the width half of
// the old pin.** The tight-max arm used to assert `clamped.width <= 120` —
// i.e. that the calendar silently agreed to a width at which its seven
// columns are 17px wide and the header nav arrows are unhittable, which is
// the cadence-dogfood clip this card fixes. The CURRENT contract: above the
// honest floor (`7 × 32px = 224px`) the width FOLLOWS the constraints so the
// columns shrink gracefully; below it the calendar reports the floor — an
// HONEST overflow the surface can see. Height is unchanged (still clamped).
// The width floor is pinned end-to-end by
// `tests/behav_calendar_view_narrow_no_clip.rs`.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn layout_reports_constrained_intrinsic_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 1));
            let cal = || CalendarView::new(selected.clone());

            // Loose, generous constraints → the intrinsic 280×280 passes through.
            let loose = BoxConstraints::loose(Size {
                width: 1000.0,
                height: 1000.0,
            });
            let size = solved_size(loose, cal);
            assert_eq!(
                size,
                Size {
                    width: 280.0,
                    height: 280.0
                },
                "under loose constraints the calendar reports its intrinsic 280×280"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// a11y name tracks an EXTERNAL selection write — proving the published node
// reads the caller-owned signal (no private copy). Drives accessibility()
// after a direct signal write, asserting the AT name changes with it.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn accessibility_name_tracks_external_selection_change() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 1));
            let cal = CalendarView::new(selected.clone());

            let name_before = crate::common::selected_item_name(&cal).expect(
                "the selected day item carries a name (heat 1 / U6-4: the container is unnamed)",
            );

            // External write to a clearly different day of the shown month
            // (heat 1 / U6-4: the name is read on the selected day ITEM, and
            // an unmounted calendar's page stays on April).
            selected.set(CalendarDate::from_ymd(2026, 4, 25));
            let name_after = crate::common::selected_item_name(&cal).expect(
                "the selected day item carries a name (heat 1 / U6-4: the container is unnamed)",
            );

            assert_ne!(
                name_before, name_after,
                "the published a11y name re-reads the caller-owned selection \
                 (April 1 → April 25), proving no private copy"
            );
        });
    });
}

#[test]
fn g199_confirmation_is_separate_from_legacy_arrow_activation() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 12, 31));
            let cal = calendar_view(selected.clone()).keyboard_confirmation(true);
            let activated = Rc::new(Cell::new(0));
            let confirmed = Rc::new(Cell::new(0));
            let a = activated.clone();
            let c = confirmed.clone();
            let _a = cal.day_activated().subscribe(move |_| a.set(a.get() + 1));
            let _c = cal.day_confirmed().subscribe(move |_| c.set(c.get() + 1));
            // Keyboard dispatch below uses the same explicit fixture bounds as the other controls.
            for key in [Key::ArrowDown, Key::Enter, Key::Space] {
                assert_eq!(
                    dispatch(
                        &scope,
                        &cal,
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false
                        }
                        .build()
                    ),
                    EventResult::Handled
                );
                openapp_signals::SignalRuntime::flush();
                if activated.get() == 1 {
                    assert_eq!(confirmed.get(), 0);
                }
            }
            assert_eq!(selected.peek(), CalendarDate::from_ymd(2027, 1, 7));
            assert_eq!(activated.get(), 3);
            assert_eq!(confirmed.get(), 2);
        });
    });
}
