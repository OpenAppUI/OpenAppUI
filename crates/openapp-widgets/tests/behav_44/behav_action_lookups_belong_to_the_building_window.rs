//! **A window-less action lookup belongs to the window whose body builds it.**
//!
//! `action_palette(..)`, `action_palette_items_keyed(..)` and
//! `shortcut_help(..)` name no window: they bind to the window that is building
//! when they are constructed. An app built as a window other than `MAIN`
//! therefore lists its own window's commands, whichever window has the focus,
//! and the same call made outside every window falls back to `MAIN`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_platform::WindowId;
use openapp_platform_services::commands::{ActionDef, ActionScopeExt};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::WidgetApp;
use openapp_widgets::{action_palette_items_keyed, text, ActionPaletteItems};

use openapp_widgets_testkit::on_main;

fn window(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).expect("non-zero"))
}

/// One command owned by `second` and one owned by `MAIN`.
fn register_one_command_per_window(owner: &SignalScope, second: WindowId) {
    owner.action(
        ActionDef::new("lookup.second", "Second only").owner_window(second),
        || {},
    );
    owner.action(
        ActionDef::new("lookup.main", "Main only").owner_window(WindowId::MAIN),
        || {},
    );
}

fn titles(rows: &ActionPaletteItems) -> Vec<String> {
    rows.get().iter().map(|entry| entry.title.clone()).collect()
}

#[test]
fn rows_built_in_a_secondary_windows_body_are_that_windows_commands() {
    on_main(|| {
        let second = window(4401);
        let owner = SignalScope::new();
        register_one_command_per_window(&owner, second);
        let rows: Rc<RefCell<Option<ActionPaletteItems>>> = Rc::new(RefCell::new(None));
        let built = rows.clone();
        // No window has the focus here, so the focused-window fallback is MAIN:
        // only the build session can say that these rows belong to `second`.
        let _app = WidgetApp::new_as(second, move || {
            *built.borrow_mut() = Some(action_palette_items_keyed(Signal::new(true)));
            WidgetApp::root(text("second window"))
        });
        SignalRuntime::flush();
        let rows = rows.borrow();
        assert_eq!(
            titles(rows.as_ref().expect("the body built its rows")),
            ["Second only"]
        );
    });
}

#[test]
fn rows_built_outside_every_window_fall_back_to_the_main_window() {
    on_main(|| {
        let second = window(4402);
        let owner = SignalScope::new();
        register_one_command_per_window(&owner, second);
        let rows = action_palette_items_keyed(Signal::new(true));
        SignalRuntime::flush();
        assert_eq!(titles(&rows), ["Main only"]);
    });
}
