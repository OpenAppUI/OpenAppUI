//! §3.8 Context Menus — `Menu` mouse-click hit-test geometry
//! (property/breadth coverage, `prop_s3_*`).
//!
//! STAGE-2 robustness pass. `Menu::handle` maps a `MouseDown::Left` to a
//! row by walking the accumulated per-type row bands (row height = 24.0
//! logical px for a label-bearing row), then fires that row's action iff it
//! is an enabled `MenuItem::Action`. This file pins the hit-test contract
//! over random click-Y coordinates AND at every row-boundary edge case:
//!
//! **GAPS G83 re-pin.** The click `y` is PANEL-local, and the panel now
//! reserves a vertical content inset ([`PANEL_INSET_Y`]) above its first row
//! and below its last — so the band the walk searches starts at
//! `PANEL_INSET_Y`, not at `0`. Every case below keeps pinning the SAME
//! contract (band walk, boundary-belongs-to-the-lower-row, out-of-bounds is
//! `Ignored` and never panics) with the inset applied at the panel→content
//! conversion, and a NEW case pins that the inset band itself belongs to no
//! row — the paint↔hit-test agreement the inset must not break.
//!
//!   - a click inside an enabled-Action row's band fires THAT row's action
//!     and is `Handled`;
//!   - a click below the last row (out of bounds) is `Ignored` and fires
//!     nothing — and crucially does NOT PANIC (the `.get(row)` bounds check
//!     is the guard; a regression that indexes directly would panic here);
//!   - a click on a separator / disabled-label / disabled-Action row is
//!     `Ignored` and fires nothing;
//!   - right/middle-button clicks are `Ignored` (only Left selects);
//!   - the exact row boundaries y=0, y=23.999, y=24.0, y=N*24 map per the
//!     floor() formula.
//!
//! Each fired action increments a shared per-row counter so we can assert
//! WHICH row fired, not merely that something did.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::MouseButton;

use openapp_platform_services::MenuItem;
use openapp_widget::EventResult;
use openapp_widgets::Menu;
use proptest::prelude::*;

// Card `w6-05b1` RE-POINT (not a weakening): a Menu's rows are its ITEMS — the
// RUNTIME resolves the row under a press through the menu's one item geometry —
// so every arm presses a menu mounted as a popup on a runtime
// (`MenuOnARuntime`), with the pointer moved onto the point first. The click
// `y` stays PANEL-local (the panel's committed top-left is added). A point past
// the menu lands outside it (the popup's outside click): no row fires, and the
// menu never takes it.
#[path = "../support/menu_on_a_runtime.rs"]
mod menu_on_a_runtime;

use menu_on_a_runtime::MenuOnARuntime;
use openapp_widgets_testkit::runtime_input;

/// The stock Small row (the Small row type × the density).
fn row_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}

/// GAPS G83 — the panel's TOP content inset (`menu_chrome::MENU_PANEL_INSET_Y`).
/// Panel-local `y` in `[0, PANEL_INSET_Y)` is chrome, not a row.
const PANEL_INSET_Y: f32 = 4.0 + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH;

/// Panel-local `y` `offset` px into row `row`'s band (all label-bearing rows).
fn row_y(row: f32, offset: f32) -> f32 {
    PANEL_INSET_Y + row * row_h() + offset
}

/// `menu` mounted as a popup at the window origin, one frame run.
fn mounted(seed: u64, menu: Menu) -> MenuOnARuntime {
    MenuOnARuntime::mount(seed, menu, menu_on_a_runtime::Point::new(0.0, 0.0))
}

/// The window point at panel-local `(10, y)` (the press goes through the
/// testkit's `runtime_input` door).
fn point_at(m: &MenuOnARuntime, y: f32) -> menu_on_a_runtime::Point {
    let b = m.bounds();
    menu_on_a_runtime::Point::new(b.origin.x + 10.0, b.origin.y + y)
}

/// Whether panel-local `y` lies inside the mounted menu.
fn inside(m: &MenuOnARuntime, y: f32) -> bool {
    y < m.bounds().size.height
}

/// Build an N-row all-enabled-Action menu plus a shared `fired` counter
/// vec (index-aligned), where each row's `on_select` records its index.
fn enabled_menu_with_counters(n: usize) -> (Menu, Rc<RefCell<Vec<u32>>>) {
    let fired = Rc::new(RefCell::new(vec![0u32; n]));
    let items = (0..n)
        .map(|i| {
            let fired = Rc::clone(&fired);
            {
        let __u48_label = format!("row{i}");
        let __u48_shortcut = None;
        let __u48_callback = move || {
                fired.borrow_mut()[i] += 1;
            };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.prop.prop_s3_menu_hit_test_geometry.rs:101", __u48_sink)
    }
        })
        .collect();
    (Menu::new(items), fired)
}

// ─── Boundary edge cases (hand-written) ───────────────────────────────

#[test]
fn click_at_the_top_of_the_row_band_hits_first_row() {
    on_main(|| {
        let (menu, fired) = enabled_menu_with_counters(3);
        let mut m = mounted(61001, menu);
        {
            let r = {
                let at = point_at(&m, row_y(0.0, 0.0));
                runtime_input::press_button(&mut m.rt, at, MouseButton::Left).down
            };
            assert_eq!(r, EventResult::Handled);
        }
        assert_eq!(
            fired.borrow().as_slice(),
            &[1, 0, 0],
            "the first pixel of the row band ⇒ row 0"
        );
    });
}

/// **GAPS G83.** The panel's top content inset is CHROME: a pointer there is
/// over no row. This is the hit-test half of the paint contract (the first
/// row is drawn `PANEL_INSET_Y` below the panel edge) — if the two ever
/// disagree, a click near the panel's top edge activates a row the user's
/// pointer is not on.
#[test]
fn click_in_the_top_inset_band_fires_nothing() {
    on_main(|| {
        let (menu, fired) = enabled_menu_with_counters(3);
        let mut m = mounted(61002, menu);
        {
            let r = {
                let at = point_at(&m, PANEL_INSET_Y - 0.001);
                runtime_input::press_button(&mut m.rt, at, MouseButton::Left).down
            };
            assert_eq!(
                r,
                EventResult::Ignored,
                "the panel's top inset band belongs to no row"
            );
        }
        assert_eq!(fired.borrow().as_slice(), &[0, 0, 0]);
    });
}

#[test]
fn click_just_below_first_boundary_still_row_zero() {
    on_main(|| {
        let (menu, fired) = enabled_menu_with_counters(3);
        let mut m = mounted(61003, menu);
        {
            // The last pixel of row 0's band still belongs to row 0.
            {
                let at = point_at(&m, row_y(0.0, row_h() - 0.001));
                runtime_input::press_button(&mut m.rt, at, MouseButton::Left).down
            };
        }
        assert_eq!(
            fired.borrow().as_slice(),
            &[1, 0, 0],
            "the band's last pixel ⇒ row 0"
        );
    });
}

#[test]
fn click_exactly_on_boundary_hits_next_row() {
    on_main(|| {
        let (menu, fired) = enabled_menu_with_counters(3);
        let mut m = mounted(61004, menu);
        {
            // The boundary belongs to the LOWER row.
            {
                let at = point_at(&m, row_y(1.0, 0.0));
                runtime_input::press_button(&mut m.rt, at, MouseButton::Left).down
            };
        }
        assert_eq!(
            fired.borrow().as_slice(),
            &[0, 1, 0],
            "the row-0/row-1 boundary ⇒ row 1"
        );
    });
}

#[test]
fn click_below_last_row_is_out_of_bounds_no_panic() {
    on_main(|| {
        let (menu, fired) = enabled_menu_with_counters(2);
        let mut m = mounted(61005, menu);
        {
            // 2 rows ⇒ the rows end well above y=100 ⇒ out of bounds.
            // Card `w6-05b1` RE-POINT: y=100 lies past the mounted 2-row
            // panel, so the press is the popup's OUTSIDE click (the runtime
            // dismisses — no row may fire).
            assert!(
                !inside(&m, 100.0),
                "precondition: y=100 is past the 2-row panel"
            );
            let _ = {
                let at = point_at(&m, 100.0);
                runtime_input::press_button(&mut m.rt, at, MouseButton::Left).down
            };
            assert_eq!(
                m.rt.popup_stack_depth(),
                0,
                "the outside press dismisses the menu"
            );
        }
        assert_eq!(
            fired.borrow().as_slice(),
            &[0, 0],
            "no row fires out of bounds"
        );
    });
}

#[test]
fn click_on_separator_row_fires_nothing() {
    on_main(|| {
        let fired = Rc::new(RefCell::new(0u32));
        let f = Rc::clone(&fired);
        // row0 = enabled action, row1 = separator, row2 = enabled action
        let mut m = mounted(61009, Menu::new(vec![
            MenuItem::item("a0", None, "u48.fixture.crates.openapp-widgets.tests.prop.prop_s3_menu_hit_test_geometry.rs:214", openapp_signals::Event::new()),
            MenuItem::separator(),
            {
        let __u48_label = "a2";
        let __u48_shortcut = None;
        let __u48_callback = move || *f.borrow_mut() += 1;
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.prop.prop_s3_menu_hit_test_geometry.rs:216", __u48_sink)
    },
        ]));
        {
            // Click squarely in row 1 (the compact separator band, 12px tall
            // per G65 — half an item row), measured from the row band's top.
            let r = {
                let at = point_at(&m, row_y(1.0, 5.0));
                runtime_input::press_button(&mut m.rt, at, MouseButton::Left).down
            };
            assert_eq!(r, EventResult::Ignored, "separator row click is Ignored");
        }
        assert_eq!(*fired.borrow(), 0);
    });
}

#[test]
fn click_on_disabled_action_fires_nothing() {
    on_main(|| {
        let mut m = mounted(
            61010,
            Menu::new(vec![MenuItem::item("d", None, "test.disabled", {
                let event = openapp_signals::Event::new();
                event.listen(|_| panic!("disabled action must not fire on click"));
                event
            })
            .enabled(false)]),
        );
        {
            let r = {
                let at = point_at(&m, row_y(0.0, 5.0));
                runtime_input::press_button(&mut m.rt, at, MouseButton::Left).down
            };
            assert_eq!(r, EventResult::Ignored, "disabled-Action click is Ignored");
        }
    });
}

#[test]
fn click_on_disabled_label_fires_nothing() {
    on_main(|| {
        let mut m = mounted(61011, Menu::new(vec![MenuItem::disabled("header")]));
        {
            let r = {
                let at = point_at(&m, row_y(0.0, 5.0));
                runtime_input::press_button(&mut m.rt, at, MouseButton::Left).down
            };
            assert_eq!(r, EventResult::Ignored, "disabled-label click is Ignored");
        }
    });
}

#[test]
fn right_and_middle_clicks_do_not_select() {
    on_main(|| {
        let (menu, fired) = enabled_menu_with_counters(2);
        let mut m = mounted(61006, menu);
        {
            let r_right = {
                let at = point_at(&m, row_y(0.0, 5.0));
                runtime_input::press_button(&mut m.rt, at, MouseButton::Right).down
            };
            let r_mid = {
                let at = point_at(&m, row_y(0.0, 5.0));
                runtime_input::press_button(&mut m.rt, at, MouseButton::Middle).down
            };
            assert_eq!(r_right, EventResult::Ignored, "Right click does not select");
            assert_eq!(r_mid, EventResult::Ignored, "Middle click does not select");
        }
        assert_eq!(
            fired.borrow().as_slice(),
            &[0, 0],
            "non-Left buttons fire nothing"
        );
    });
}

#[test]
fn empty_menu_click_no_panic() {
    on_main(|| {
        let mut m = mounted(61012, Menu::new(vec![]));
        {
            let r = {
                let at = point_at(&m, row_y(0.0, 5.0));
                runtime_input::press_button(&mut m.rt, at, MouseButton::Left).down
            };
            assert_eq!(
                r,
                EventResult::Ignored,
                "empty-menu click is inert, no panic"
            );
        }
    });
}

// ─── Property: random click-Y maps to the floor() row ─────────────────

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// For an N-row all-enabled menu and a non-negative click-Y, the row
    /// that fires is EXACTLY `((y - PANEL_INSET_Y) / 24).floor()` when in
    /// bounds, and NOTHING fires (Ignored) when out of bounds — including
    /// when `y` lands in the panel's top inset band. Never panics.
    #[test]
    fn prop_left_click_fires_floor_row(
        n in 1usize..=8,
        // Sweep a band that exceeds the menu's height to exercise OOB, and
        // starts ABOVE the row band to exercise the chrome inset.
        y in 0.0f32..=260.0f32,
    ) {
        let content_y = y - PANEL_INSET_Y;
        let expected_row = if content_y < 0.0 {
            usize::MAX
        } else {
            (content_y / row_h()).floor() as usize
        };
        let in_bounds = expected_row < n;

        let (result, counters, in_panel) = on_main(move || {
            let (menu, fired) = enabled_menu_with_counters(n);
            let mut m = mounted(61007, menu);
            let in_panel = inside(&m, y);
            let result = { let at = point_at(&m, y); runtime_input::press_button(&mut m.rt, at, MouseButton::Left).down };
            let counters = fired.borrow().clone();
            (result, counters, in_panel)
        });

        if in_bounds {
            prop_assert_eq!(result, EventResult::Handled);
            for (i, c) in counters.iter().enumerate() {
                let want = if i == expected_row { 1 } else { 0 };
                prop_assert_eq!(*c, want, "row {} fire-count mismatch (clicked y={})", i, y);
            }
        } else {
            // Card `w6-05b1` RE-POINT: an OOB `y` INSIDE the panel (its inset
            // chrome) is Ignored; one PAST the panel is the popup's outside
            // click (the runtime dismisses), where only "nothing fires" is the
            // menu's contract.
            if in_panel {
                prop_assert_eq!(result, EventResult::Ignored, "in-panel OOB click ignored at y={}", y);
            }
            prop_assert!(counters.iter().all(|&c| c == 0), "OOB fires nothing");
        }
    }

    /// Exactly ONE action fires per in-bounds left-click (no double-fire,
    /// no cross-row leakage), for any N and any in-bounds Y.
    #[test]
    fn prop_exactly_one_row_fires_in_bounds(
        n in 1usize..=8,
        row in 0usize..8,
    ) {
        prop_assume!(row < n);
        // Click the vertical CENTER of `row`.
        let y = row_y(row as f32, row_h() / 2.0);
        let total: u32 = on_main(move || {
            let (menu, fired) = enabled_menu_with_counters(n);
            let mut m = mounted(61008, menu);
            { let at = point_at(&m, y); runtime_input::press_button(&mut m.rt, at, MouseButton::Left).down };
            let s: u32 = fired.borrow().iter().sum();
            s
        });
        prop_assert_eq!(total, 1, "exactly one action fires per in-bounds left click");
    }
}
