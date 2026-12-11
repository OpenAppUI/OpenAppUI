//! `HeadlessHarness::open_popup_count` / `has_open_popup` / `mounted_popup_ids`
//! — programmatic "a popup/overlay is mounted" introspection, NO pixel-probing.
//!
//! ## The gap this closes
//!
//! After the Popup arena-content migration (9c3194af4) a popup TRIGGER
//! (MenuButton, Combobox/font-picker, ColorWell) mounts its content in the
//! OVERLAY tree, off the main focus path. So a `click_at` that successfully
//! OPENS a popup still returns [`EventResult::Ignored`] and leaves
//! `focused_widget()` `None` — neither is a reliable "did it open" signal. The
//! only robust programmatic check used to be counting non-background PIXELS in
//! the region where the dropdown renders (brittle + theme/coordinate-dependent;
//! cf. CoWriter-on-OpenApp's `tests/popup_open_shipgate.rs` workaround).
//!
//! `HeadlessHarness::open_popup_count()` reflects the arena's currently-mounted
//! popup subtrees directly (delegating through `App::open_popup_count` →
//! `Runtime::popup_stack_depth`), so a ship-gate asserts `0 -> 1` across the
//! opening click and `1 -> 0` across the dismiss, with zero pixels sampled.
//!
//! ## Why this is a real witness
//!
//! `open_popup_count` / `has_open_popup` / `mounted_popup_ids` did not exist
//! before this change — the file fails to COMPILE without them. Behaviorally:
//! revert the `App::open_popup_count` override on `WidgetApp` (or the
//! `HeadlessHarness` delegation) and every count assertion below goes RED while
//! the popup still visibly opens (the exact blindness the pixel-probe workaround
//! existed to route around).
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_headless_popup_introspection
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, menu_button};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SIZE: Size = Size {
    width: 360.0,
    height: 240.0,
};
/// The trigger control height (`menu_button.rs` `TRIGGER_HEIGHT`); the
/// `PopupAnchor::below()` dropdown's top edge sits at the trigger bottom.
const TRIGGER_HEIGHT: f32 = 28.0;
/// The menu row height (`menu_widget.rs` `MENU_ITEM_ROW_HEIGHT`).
const MENU_ROW_HEIGHT: f32 = 24.0;

/// Prime the process-global `AccessibilityPreferences::signal()` inside a
/// deliberately-leaked scope (the `behav_menu_button_widget` idiom) so the
/// MenuButton paint body reading the prefs signal has a live handle.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// A File-menu-shaped fixture: an enabled action (row 0, with a fired counter)
/// + a separator (row 1) + a disabled action (row 2).
fn fixture_def(fired: Rc<Cell<u32>>) -> MenuDef {
    MenuDef::new(
        "File",
        vec![
            {
                let __u48_label = "New";
                let __u48_shortcut = None;
                let __u48_callback = move || {
                    fired.set(fired.get() + 1);
                };
                let __u48_sink = openapp_signals::Event::new();
                __u48_sink.listen(move |_| __u48_callback());
                MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.behav_43.behav_headless_popup_introspection.rs:80", __u48_sink)
            },
            MenuItem::separator(),
            MenuItem::disabled("Nope"),
        ],
    )
}

/// The trigger centroid — the MenuButton is the first child of a column laid out
/// at the origin, so its trigger occupies the top-left (x=20 sits inside the
/// "File" trigger width; y is the trigger's vertical center).
fn trigger_center() -> Point {
    Point::new(20.0, TRIGGER_HEIGHT / 2.0)
}

/// The centroid of dropdown row `row`: the `PopupAnchor::below()` popup's top
/// edge sits at the trigger bottom, rows stack at `MENU_ROW_HEIGHT`.
fn menu_row_center(row: usize) -> Point {
    Point::new(20.0, TRIGGER_HEIGHT + (row as f32 + 0.5) * MENU_ROW_HEIGHT)
}

fn harness_with_menu(fired: Rc<Cell<u32>>) -> HeadlessHarness<WidgetApp> {
    // Warm-up frames (register + lay out the trigger so its bounds are cached for
    // the MouseDown hit-test) come from testkit `mount`'s tick-until-idle.
    common::mount(SIZE, move || {
        column().child(menu_button(fixture_def(fired.clone())))
    })
}

/// 0 -> 1 -> 0: a trigger click opens the popup (count 0 → 1), and clicking the
/// enabled action row fires it + dismisses on the self-managed reconcile (count
/// 1 → 0) — all asserted through `open_popup_count`, no pixels sampled.
#[test]
fn menu_button_click_toggles_open_popup_count() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fired = Rc::new(Cell::new(0u32));
                let mut harness = harness_with_menu(fired.clone());

                // Precondition: nothing is mounted.
                assert_eq!(
                    harness.open_popup_count(),
                    0,
                    "no popup should be mounted before the opening click"
                );
                assert!(!harness.has_open_popup());
                assert!(harness.mounted_popup_ids().is_empty());

                // Open: click the trigger. `click_at` reports `Ignored` here
                // (the popup content mounts in the overlay tree, off the focus
                // path) — the whole point is that the COUNT, not the click
                // return / focus, is the reliable "did it open" signal.
                let _ = harness.click_at(trigger_center());
                // The popup body needs one settled frame to lay out its rows
                // for the subsequent hit-test (click_at ticked once already;
                // one more guarantees a clean laid-out frame).
                harness.tick();

                assert_eq!(
                    harness.open_popup_count(),
                    1,
                    "a primary click on the closed MenuButton trigger must mount \
                     its Popup<Menu> on the overlay stack (count 0 → 1) — even \
                     though the click returns Ignored + leaves focus None"
                );
                assert!(harness.has_open_popup());
                assert_eq!(
                    harness.mounted_popup_ids().len(),
                    1,
                    "exactly one popup subtree is mounted; its id enumerates"
                );

                // Close: click the enabled "New" action (row 0). It fires the
                // callback and flags close-on-activate; the dismiss lands on the
                // next self-managed reconcile.
                let _ = harness.click_at(menu_row_center(0));
                harness.tick();

                assert_eq!(
                    fired.get(),
                    1,
                    "clicking the enabled action row must fire its callback once \
                     (proves the click reached the mounted popup content)"
                );
                assert_eq!(
                    harness.open_popup_count(),
                    0,
                    "close-on-activate must dismiss the popup on the reconcile \
                     (count 1 → 0)"
                );
                assert!(!harness.has_open_popup());
                assert!(harness.mounted_popup_ids().is_empty());
            });
        });
    });
}

/// The geometry-independent dismiss path: open via a trigger click, then Esc
/// dismisses — `open_popup_count` returns to 0 without touching row geometry.
#[test]
fn esc_dismiss_returns_open_popup_count_to_zero() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fired = Rc::new(Cell::new(0u32));
                let mut harness = harness_with_menu(fired);

                assert_eq!(harness.open_popup_count(), 0);
                let _ = harness.click_at(trigger_center());
                harness.tick();
                assert_eq!(
                    harness.open_popup_count(),
                    1,
                    "the trigger click opens the popup (0 → 1)"
                );

                // Esc dismisses the topmost popup (the substrate Esc arm); the
                // opening click auto-focused the trigger, so the key routes.
                let _ = harness.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Escape,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                harness.tick();

                assert_eq!(
                    harness.open_popup_count(),
                    0,
                    "Esc must dismiss the popup (1 → 0) — the geometry-free \
                     dismiss the introspection count observes directly"
                );
                assert!(!harness.has_open_popup());
            });
        });
    });
}
