//! ===========================================================================
//! **Card C5 — `CalendarView` graceful shrink + honest minimum.**
//! RED at HEAD -> GREEN with this card.
//! ===========================================================================
//!
//! Cadence-dogfood finding: dropped into a narrow ancestor (~232px — a sidebar
//! column / a popup panel) the month grid silently loses its LAST column
//! (Saturday) and the next-month arrow that shares it.
//!
//! Root cause (HEAD, `crates/openapp-widgets/src/calendar_view.rs`):
//!   - `Renderable::layout` (:592-602) returns a rigid `280x280` intrinsic
//!     passed through `c.constrain` with **no minimum floor** — a
//!     `max.width = 150` ancestor gets `150` back and the widget cheerfully
//!     agrees to a width at which nothing is readable;
//!   - `paint` (:628) divides `bounds.width` by `GRID_COLS = 7` (:577)
//!     unconditionally, so the columns (and the `next_rect` arrow at
//!     :651-662, which IS the last column) are crushed rather than the
//!     overflow being made honest;
//!   - the `Widget` impl (:810-1023) declares **no** connected-tree size hook
//!     at all (no `measure_context`, no `intrinsic_size`, no
//!     `taffy_style_contribution`), so it reaches the shadow reconciler's
//!     "no-hook custom leaf" fallback (`openapp-widget/src/shadow.rs:7580`+)
//!     which measures it ONCE at the **window viewport** constraints and
//!     freezes a `Length x Length` (`flex_shrink 0`) node. A leaf frozen at
//!     the wide window measure, then placed into a 232px ancestor box, paints
//!     its 280px grid past the ancestor's edge -> the silent clip.
//!
//! Band-aid-immune observables (AP#15) — all four are downstream EFFECTS, no
//! return-value/trace proxies:
//!   1. `Renderable::layout` under a crushing `max.width` reports the honest
//!      month minimum (overflow the caller can SEE) instead of the crushing
//!      width.
//!   2. The connected-tree measure closure (`Widget::measure_context`) exists
//!      and is WIDTH-DEPENDENT: it shrinks to FIT a narrow ancestor budget
//!      (no clip), floors at the honest minimum under the MinContent ask, and
//!      still reports the natural 280 max-content extent.
//!   3+4. After a real `layout` -> `paint` through `MockPainter`, the
//!      Saturday cell (2026-08-29, the LAST grid column) read back off the
//!      production paint cache (`day_cell_rect_for_test`) is fully inside the
//!      painted bounds and at least `MIN_COL_W` wide — at a mid width AND at
//!      the floor. The next-month arrow is exercised BEHAVIORALLY (a real
//!      `MouseUp` at the header row's last column must page the grid to
//!      September), so a fix that keeps the arrow rect but paints it off the
//!      surface cannot green it.
//!
//! AP#18 revert-replay (greens-on-mechanism): deleting the `.max(MIN_MONTH_W)`
//! floor in `layout` re-REDs arms 1 + 4; deleting the `measure_context`
//! override re-REDs arm 2.
//!
//! SELF-MANAGING (REACTIVE-SWAP P0): `CalendarView` reads its own signals in
//! its own `paint`/`layout` (the radio.rs idiom) — this witness drives the
//! PROD path directly, no reactive node.
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! ===========================================================================

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_platform::{Modifiers, MouseButton, UiEvent as PlatformUiEvent};
// Synthetic events here enter recipient Widget::handle directly.
type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
use openapp_signals::{Signal, SignalScope};
use openapp_style::ComputedStyle;
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::{calendar_view, CalendarDate, CalendarView};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, solved_size};

// ── The contract this card pins (mirrors the production constants). ────────
/// The readable floor for ONE day column. Below this the day numbers stop
/// being legible and the nav arrows stop being hittable.
const MIN_COL_W: f32 = 32.0;
/// Seven readable columns = the month grid's HONEST minimum width.
const MIN_MONTH_W: f32 = 7.0 * MIN_COL_W; // 224.0
/// The comfortable natural width the widget reports when nothing squeezes it.
const NATURAL_W: f32 = 280.0;

const EPS: f32 = 0.01;

/// 2026-08-29 is a **Saturday** (2026-08-01 is itself a Saturday, so the month
/// grid's leading blanks = 6 and the 29th lands in the LAST column) — the
/// column the narrow-ancestor clip eats first.
fn saturday() -> CalendarDate {
    CalendarDate::from_ymd(2026, 8, 29)
}

/// A calendar seeded on the August-2026 page (the bound signal IS the page
/// seed — the widget pages `visible_month` from the selection).
fn august_calendar() -> (CalendarView, Signal<CalendarDate>) {
    let selected = Signal::new(saturday());
    let cal = calendar_view(selected.clone());
    (cal, selected)
}

/// Loose constraints with the given max width and a generous height.
fn loose_w(max_width: f32) -> BoxConstraints {
    BoxConstraints::loose(Size {
        width: max_width,
        height: 600.0,
    })
}

/// `r` lies entirely inside `outer` (inclusive edges — a cell may touch the
/// trailing edge exactly).
fn contained<S>(outer: openapp_geo::space::Rect<S>, r: openapp_geo::space::Rect<S>) -> bool {
    r.origin.x >= outer.origin.x - EPS
        && r.origin.y >= outer.origin.y - EPS
        && r.origin.x + r.size.width <= outer.origin.x + outer.size.width + EPS
        && r.origin.y + r.size.height <= outer.origin.y + outer.size.height + EPS
}

/// Drive one `UiEvent` through the widget's real `handle` (the established
/// direct-drive idiom — a fresh transient `EventCtx`).
fn dispatch(w: &dyn Widget, event: &UiEvent) {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus);
    let _ = w.handle(&mut ctx, event);
}

// ─────────────────────────────────────────────────────────────────────────
// 1. PRIMARY — a crushing `max.width` gets the HONEST minimum back, not the
//    crushing width. HEAD returns 150 (silently accepts a width at which a
//    day column is 21px wide).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn narrow_constraint_reports_the_honest_month_minimum() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let size = solved_size(loose_w(150.0), || august_calendar().0);
            assert!(
                size.width >= MIN_MONTH_W - EPS,
                "CalendarView::layout under a crushing max.width=150 must report the \
                 HONEST month minimum ({MIN_MONTH_W}px = 7 x {MIN_COL_W}px readable \
                 columns) so the overflow is VISIBLE, not silently accept the \
                 crushing width; got width = {}",
                size.width
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 2. The connected-tree size hook — the seam the cadence clip actually came
//    through. A width-DEPENDENT measure closure must exist so the shadow
//    reconciler stops treating the calendar as a no-hook leaf frozen at the
//    WINDOW measure (280) and instead measures it at the ANCESTOR's resolved
//    width (232) — the difference between "fits" and "Saturday is clipped".
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn connected_tree_measure_shrinks_to_fit_and_floors_at_the_minimum() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (cal, _sel) = august_calendar();
            let theme = ComputedStyle::root_default();
            let measure = Widget::measure_context(
                &cal,
                &openapp_widget::MeasureCtx::new(&theme, openapp_geo::LayoutDirection::Ltr, 1.0),
            )
            .expect(
                "CalendarView must carry a connected-tree size hook: without one the \
                 shadow reconciler's no-hook-leaf fallback freezes it at the WINDOW \
                 measure and a narrow ancestor clips the last column",
            );

            // (a) A 232px ancestor budget — the cadence width. The leaf must
            //     SHRINK TO FIT it, never report the 280 that overflows/clips.
            let fitted = measure(openapp_widget::MeasureInput::new(Some(232.0), None)).size;
            assert!(
                fitted.width <= 232.0 + EPS,
                "at a 232px ancestor budget the calendar must shrink to FIT (no \
                 clipped Saturday column / next arrow); got width = {}",
                fitted.width
            );

            // (b) The MinContent ask (taffy maps MinContent -> Some(0.0)) must
            //     report the honest floor — this is what makes flex/scroll
            //     ancestors see the true minimum instead of collapsing it.
            let min_content = measure(openapp_widget::MeasureInput::new(Some(0.0), None)).size;
            assert!(
                min_content.width >= MIN_MONTH_W - EPS,
                "the min-content ask must report the honest month minimum \
                 ({MIN_MONTH_W}px), so a flex/scroll ancestor cannot squeeze the \
                 grid below a readable column; got width = {}",
                min_content.width
            );

            // (c) The MaxContent ask (taffy maps MaxContent -> None) still
            //     reports the comfortable natural extent — the floor must not
            //     have become the widget's new size.
            let max_content = measure(openapp_widget::MeasureInput::new(None, None)).size;
            assert!(
                (max_content.width - NATURAL_W).abs() <= EPS,
                "the max-content ask must still report the natural {NATURAL_W}px \
                 month width; got {}",
                max_content.width
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 3. Mid width (240 — between the floor and the natural extent): the grid
//    shrinks its columns GRACEFULLY. Saturday's cell stays inside the painted
//    bounds at a readable width, and the next-month arrow that shares that
//    column is still hittable (a real MouseUp pages the grid to September).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn mid_width_shrinks_columns_without_clipping_saturday_or_the_next_arrow() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut cal, _sel) = august_calendar();
            let size = solved_size(loose_w(240.0), || august_calendar().0);
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(12.0, 8.0),
                size,
            };
            let mut _geometry_cal_0 = crate::common::FixtureGeometry::default();
            _geometry_cal_0.prepare(&mut cal, bounds);
            let _ = crate::native_paint_recorder::NativePaintRecorder::fixture_mock(
                &_geometry_cal_0,
                &cal,
            );

            let sat = cal
                .day_cell_rect_for_test(saturday())
                .expect("2026-08-29 is on the shown August page — it must have a cell");
            assert!(
                contained(
                    bounds,
                    openapp_geo::space::Rect::new(
                        bounds.origin.x + sat.origin.x,
                        bounds.origin.y + sat.origin.y,
                        sat.size.width,
                        sat.size.height
                    )
                ),
                "the Saturday (last-column) cell must be FULLY inside the painted \
                 bounds {bounds:?}; got {sat:?}"
            );
            assert!(
                sat.size.width >= MIN_COL_W - EPS,
                "a day column must never paint narrower than the readable floor \
                 {MIN_COL_W}px; got {}",
                sat.size.width
            );

            // The next-month arrow shares the last header column. Click its
            // centre: the grid must page to September (a September day now has
            // a cell) — proof the arrow is BOTH inside the surface and live.
            let header_row_h = size.height / 8.0; // 2 header rows + 6 grid rows
            dispatch(
                &cal,
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(
                        bounds.origin.x + size.width - MIN_COL_W * 0.5,
                        bounds.origin.y + header_row_h * 0.5,
                    ),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            _geometry_cal_0.publish(&cal, bounds);
            crate::common::refresh_widget_geometry(&cal, bounds);
            let _ = crate::native_paint_recorder::NativePaintRecorder::fixture_mock(
                &_geometry_cal_0,
                &cal,
            );
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 9, 15))
                    .is_some(),
                "clicking inside the last header column must hit the next-month \
                 arrow and page the grid to September — the arrow must be inside \
                 the painted bounds, not clipped off the trailing edge"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 4. At the FLOOR — the crushing constraint. The end-to-end pipeline
//    (layout -> paint at the reported size) must still produce seven readable
//    columns. HEAD paints 150/7 = 21.4px columns.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn crushing_constraint_still_paints_seven_readable_columns() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut cal, _sel) = august_calendar();
            let size = solved_size(loose_w(150.0), || august_calendar().0);
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size,
            };
            let mut _geometry_cal_1 = crate::common::FixtureGeometry::default();
            _geometry_cal_1.prepare(&mut cal, bounds);
            let _ = crate::native_paint_recorder::NativePaintRecorder::fixture_mock(
                &_geometry_cal_1,
                &cal,
            );

            let sat = cal
                .day_cell_rect_for_test(saturday())
                .expect("2026-08-29 is on the shown August page — it must have a cell");
            assert!(
                sat.size.width >= MIN_COL_W - EPS,
                "under a crushing max.width=150 the calendar must report an HONEST \
                 overflow ({MIN_MONTH_W}px) and paint readable {MIN_COL_W}px \
                 columns, not crush the grid to fit; got column width = {} \
                 (painted bounds width = {})",
                sat.size.width,
                size.width
            );
            assert!(
                contained(
                    bounds,
                    openapp_geo::space::Rect::new(
                        bounds.origin.x + sat.origin.x,
                        bounds.origin.y + sat.origin.y,
                        sat.size.width,
                        sat.size.height
                    )
                ),
                "the Saturday (last-column) cell must be fully inside the painted \
                 bounds {bounds:?}; got {sat:?}"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 5. Regression pin — the honest floor must NOT turn into a stretch: with
//    room to spare the calendar still reports its natural 280px extent.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn ample_width_keeps_the_natural_month_extent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let size = solved_size(loose_w(600.0), || august_calendar().0);
            assert!(
                (size.width - NATURAL_W).abs() <= EPS,
                "with ample room the calendar must keep its natural {NATURAL_W}px \
                 month width (the floor is a MINIMUM, not a new size); got {}",
                size.width
            );
        });
    });
}
