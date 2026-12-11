//! **Phase 6.3 (phase6.3-PickersVisualControls) — `CalendarView`
//! header / month-navigation / keyboard / a11y behavioral witness.**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! //! INTENTIONAL RED — EXPECTED TO FAIL until phase6.3-PickersVisualControls
//!     p63-02-calendar-header-keyboard-a11y.
//!
//! Gap (re-derived on HEAD b6253acc):
//!   - No CalendarView widget exists (`crates/openapp-widgets/src/lib.rs` has no
//!     `mod calendar_view;`); the symbols this file names do not resolve.
//!   - `openapp-i18n`'s PUBLIC date surface exposes ONLY formatting
//!     (`crates/openapp-i18n/src/format/date.rs:332` `pub fn format`,
//!     `:166 enum DateStyle`, `:184 struct DateTime`) — it exposes NO calendar
//!     FIELD API (weekday-of-first / days-in-month / day-of-week names /
//!     first-day-of-week). The civil helpers `weekday_from_days` (date.rs:480),
//!     `civil_from_days` (date.rs:461) are PRIVATE `fn`. So the month-grid math
//!     is owned by this widget (the substrate decision); the LOCALE-aware
//!     header / weekday-row strings come from the existing public
//!     `openapp_i18n::format::date::format(...)`.
//!   - `openapp-a11y` HAS `AxRole::ListBox` (lib.rs:148 → `accesskit::Role::ListBox`)
//!     and `ListBoxOption` (lib.rs:151) but NO `Grid` role — so the calendar
//!     publishes the existing `AxRole::ListBox` (no net-new a11y variant).
//!
//! Why RED right now: `openapp_widgets::{CalendarView, calendar_view}` do not
//! resolve — COMPILE failure (unresolved import) until the widget lands and is
//! re-exported from the widgets crate root. (The umbrella PRELUDE half of the
//! public surface — Doctrine rule 9, ~crates/openapp/src/lib.rs:1390 — is pinned
//! by the SEPARATE umbrella witness `crates/openapp/tests/
//! seam_umbrella_reachability_calendar_view.rs`; it cannot live here because
//! `openapp-widgets` is a DEPENDENCY of the `openapp` umbrella and naming
//! `openapp::prelude::*` from a widgets test would be a dependency cycle.)
//!
//! Band-aid-immune observable (AP#15):
//!   - month nav: `next_month_for_test()` advances `visible_month`, and the
//!     painted grid's day-1 cell moves to the new month's first-weekday column
//!     (computed bounds, op-stream — not a return value).
//!   - keyboard: `arrow_move_for_test(delta)` writes the bound
//!     `Signal<CalendarDate>` to the adjacent day (the radio.rs roving-focus
//!     idiom), observed off the signal.
//!   - a11y: `accessibility()` publishes `AxRole::ListBox` with
//!     `AxState.selected = true` and the selected day's formatted label as the
//!     AT name (observed node fields).
//!
//! AP#18 revert-replay: deleting the `visible_month.set(..)` write in
//! `next_month` re-REDs the nav test; deleting `selected.set(..)` in the
//! keyboard arm re-REDs the keyboard test; replacing `AxRole::ListBox` with
//! `AxRole::Generic` re-REDs the a11y test.
//!
//! SELF-MANAGING (REACTIVE-SWAP P0): all state (`selected`, `visible_month`)
//! is read in the widget's OWN paint/layout, NOT a reactive node — no
//! `finalize()` is called here, so a green is a green on the PROD mount path.
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{calendar_view, CalendarDate, CalendarView};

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
// Month navigation: next/prev advances the visible month, and the grid
// re-lays the new month (day 1 moves to its first-weekday column).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn next_month_advances_visible_grid() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 15));
            let mut cal = calendar_view(selected);

            // Paint April 2026: day 1 of April 2026 is a Wednesday.
            let mut _geometry_cal_0 = crate::common::FixtureGeometry::default();
            _geometry_cal_0.prepare(&mut cal, bounds());
            let _ = _geometry_cal_0.paint_into_mock(&cal);
            let apr_1 = cal
                .day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, 1))
                .expect("p63-02 — April 1 has a cell rect");

            // Advance to May 2026 through the production nav path.
            cal.next_month_for_test();

            // Paint May: day 1 of May 2026 is a Friday — its cell sits at a
            // different column (further right) than April 1's Wednesday column.
            _geometry_cal_0.publish(&cal, bounds());
            crate::common::refresh_widget_geometry(&cal, bounds());
            let _ = _geometry_cal_0.paint_into_mock(&cal);
            let may_1 = cal
                .day_cell_rect_for_test(CalendarDate::from_ymd(2026, 5, 1))
                .expect("p63-02 — after next_month, May 1 has a cell rect");
            // April 1 is no longer in the visible grid.
            assert!(
                cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 4, 1))
                    .is_none(),
                "p63-02 — after next_month the grid shows May, not April \
                 (April 1 has no cell). If still present, visible_month did not \
                 advance (AP#18)."
            );
            assert!(
                may_1.origin.x > apr_1.origin.x,
                "p63-02 — May 1 (Friday) sits in a later weekday column than \
                 April 1 (Wednesday): may_1.x={} apr_1.x={}",
                may_1.origin.x,
                apr_1.origin.x
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Keyboard arrow navigation writes the bound Signal<CalendarDate> to the
// adjacent day (the radio.rs roving-focus idiom).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn arrow_keys_move_selected_date() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 15));
            let cal = CalendarView::new(selected.clone());

            // ArrowRight (+1 day) → April 16.
            cal.arrow_move_for_test(1);
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 16),
                "p63-02 — ArrowRight advances the bound date one day (15→16). \
                 If unchanged, the keyboard signal write was reverted (AP#18)."
            );

            // ArrowDown (+7 days) → April 23.
            cal.arrow_move_for_test(7);
            assert_eq!(
                selected.peek(),
                CalendarDate::from_ymd(2026, 4, 23),
                "p63-02 — ArrowDown advances the bound date one week (16→23)."
            );

            // ArrowLeft across the month boundary: from April 1, -1 day → March 31.
            let selected2 = Signal::new(CalendarDate::from_ymd(2026, 4, 1));
            let cal2 = CalendarView::new(selected2.clone());
            cal2.arrow_move_for_test(-1);
            assert_eq!(
                selected2.peek(),
                CalendarDate::from_ymd(2026, 3, 31),
                "p63-02 — moving back from the 1st crosses the month boundary \
                 (2026-04-01 → 2026-03-31)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// a11y: the calendar publishes AxRole::ListBox with selected=true + the
// selected day's formatted label as the AT name.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn accessibility_publishes_listbox_with_selected_day() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 15));
            let cal = CalendarView::new(selected);

            let node = <CalendarView as Widget>::accessibility(&cal)
                .expect("p63-02 — CalendarView publishes an AccessibilityNode");
            assert_eq!(
                node.role,
                AxRole::ListBox,
                "p63-02 — CalendarView publishes AxRole::ListBox (the existing \
                 grid/listbox role; no net-new a11y variant). Got {:?}.",
                node.role
            );
            // Heat 1 / U6-4: the container is never selected and never named
            // by the choice; the selected day ITEM carries both.
            assert!(
                !node.state.selected,
                "the CalendarView container is never selected"
            );
            assert_eq!(
                node.name, None,
                "the CalendarView container carries no content name"
            );
            let day = crate::common::selected_item_name(&cal);
            assert!(
                day.as_deref().is_some_and(|n| !n.is_empty()),
                "p63-02 — the selected day item carries the formatted label. Got {day:?}."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// a11y-airtight (stale-AX class): moving the selection via keyboard nav must
// REPUBLISH the container node with the NEW selected day's label — a cached
// name would keep announcing the stale day.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn arrow_nav_republishes_the_new_selected_day_name() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 15));
            let cal = CalendarView::new(selected);

            let before = crate::common::selected_item_name(&cal);
            assert!(before.as_deref().is_some_and(|n| !n.is_empty()));

            // Move the selection forward one week (15 → 22). The a11y name must
            // change — proving the readout tracks the live Signal, not a cache.
            cal.arrow_move_for_test(7);
            let after = crate::common::selected_item_name(&cal);

            assert_ne!(
                before, after,
                "a11y-airtight — a keyboard selection move must republish the \
                 container node with the new day's label; an unchanged name means \
                 VoiceOver keeps announcing the stale day (stale-AX)"
            );
            // And the fresh name reflects the ACTUAL new selection (2026-04-22),
            // not an arbitrary different string.
            let expected = crate::common::selected_item_name(&CalendarView::new(Signal::new(
                CalendarDate::from_ymd(2026, 4, 22),
            )));
            assert_eq!(
                after, expected,
                "the republished name must be the newly-selected day's formatted label"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Widgets-crate-root reachability: `calendar_view` (free fn) + `CalendarView`
// (builder) construct a real widget (NOT a stub) from the crate root. The
// umbrella-prelude half is pinned in the sibling umbrella witness.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn calendar_view_free_fn_constructs_real_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 4, 1));
            let via_free_fn = calendar_view(selected.clone());
            let node = <CalendarView as Widget>::accessibility(&via_free_fn)
                .expect("p63-02 — calendar_view() builds a real CalendarView");
            assert_eq!(
                node.role,
                AxRole::ListBox,
                "p63-02 — the free fn constructs the same widget as CalendarView::new"
            );
            // The builder type also constructs.
            let _via_type: CalendarView = CalendarView::new(selected);
        });
    });
}
