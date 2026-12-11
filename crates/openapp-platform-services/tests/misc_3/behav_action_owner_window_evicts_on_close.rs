//! An action scoped to a window with the `ActionDef::owner_window` builder is
//! evicted when that window closes — the eviction its rustdoc promises.
//!
//! Only `set_action_owner_window` used to subscribe the registry to the
//! window-close fan-out; `register_action` did not. An action scoped with the
//! builder alone therefore stayed registered after its window closed (unless
//! some other code had happened to register the hook first), so the palette and
//! `run_action` could still reach a closed window's disposed state.
//!
//! The witness registers the builder-scoped action in a fresh process (no
//! other call has registered the close hook), drives the platform's canonical
//! close fan-out for its window, and asserts the action is gone while an
//! app-global action and an action owned by another window stay.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::num::NonZeroU64;

use openapp_platform::window::notify_window_close_observers_for_test_support;
use openapp_platform::WindowId;
use openapp_platform_services::{
    action, action_in, register_action, unregister_action, unregister_action_in, ActionDef,
    ActionId,
};

#[test]
fn a_builder_scoped_action_is_evicted_when_its_window_closes() {
    openapp_test_worker::on_main(|| {
        let closing = WindowId::from_raw(NonZeroU64::new(7_001).unwrap());
        let other = WindowId::from_raw(NonZeroU64::new(7_002).unwrap());
        let scoped = ActionId::from("witness.owner_window.scoped");
        let elsewhere = ActionId::from("witness.owner_window.elsewhere");
        let global = ActionId::from("witness.owner_window.global");

        register_action(ActionDef::new(scoped.clone(), "Scoped").owner_window(closing));
        register_action(ActionDef::new(elsewhere.clone(), "Elsewhere").owner_window(other));
        register_action(ActionDef::new(global.clone(), "Global"));

        notify_window_close_observers_for_test_support(closing);

        // A window's action is read in that window; the app-global one anywhere.
        let survivors = [
            action_in(&scoped, closing).is_some(),
            action_in(&elsewhere, other).is_some(),
            action(&global).is_some(),
        ];
        unregister_action_in(&scoped, closing);
        unregister_action_in(&elsewhere, other);
        unregister_action(&global);
        assert_eq!(
            survivors,
            [false, true, true],
            "closing a window evicts exactly the actions it owns (scoped, elsewhere, global)"
        );
    });
}
