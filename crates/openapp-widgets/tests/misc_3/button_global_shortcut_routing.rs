//! **Regression pin — `Button::shortcut()` fires while the button is
//! UNFOCUSED (menus Tier 3a/3c global routing, 2026-07-07).**
//!
//! A `KeyDown` is only *routed* to a widget when it is focused (or on
//! the focused ancestor chain). So a button's stored `Shortcut` used to
//! fire ONLY when the button happened to be focused — in a real tree an
//! unfocused `.shortcut(⌘S)` button was decorative (its p64-16 witnesses
//! dispatched the KeyDown straight to the widget, masking the gap; same
//! class as the CommandPalette keyboard-dead bug fixed in 0b947baca).
//!
//! Fix: a cmd/ctrl-class button shortcut registers as a Tier-3a app
//! action at arena-insert time (`Widget::register_children`), so the
//! runtime's global shortcut dispatcher fires `on_click` for the chord
//! dispatched ANYWHERE — re-checking the disabled/loading gate at fire
//! time — and unregisters on drop. Plain-key shortcuts stay local.
//!
//! These tests drive a real `Runtime` with the button UNFOCUSED and
//! dispatch the chord through `Runtime::dispatch_event`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, Shortcut, WindowId};
use openapp_platform_services::registered_actions;
use openapp_signals::Signal;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{button, column, Button};

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn cmd(ch: &str) -> Shortcut {
    Shortcut::new(Modifiers::CMD, Key::Character(ch.to_string()))
}

// SEAM-TEST-TAXONOMY: cell=D5 × L8; kind=mechanism-witness; mechanism=Button cmd/ctrl shortcut registers a Tier-3a action at register_children → the global dispatcher fires on_click for the chord dispatched to an UNFOCUSED button through Runtime::dispatch_event. Revert (no registration) → the unfocused button never fires RED.
#[test]
fn cmd_shortcut_fires_on_click_while_button_unfocused() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        let fired: Rc<Cell<u32>> = Rc::new(Cell::new(0));
        let fired_cb = fired.clone();
        let btn = button("Save").shortcut(cmd("s"));
        let _sub_btn_clicked = btn
            .clicked()
            .subscribe(move |_| fired_cb.set(fired_cb.get() + 1));

        // Nest under a column so the connected solve drives the button's
        // Renderable path (a leaf root is sized without it) AND so
        // insert_dyn recurses into the child, firing the button's
        // `register_children` (the registration site).
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let root = runtime.scope_run(|| column().child(btn));
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);

        // The button is NOT focused (a freshly-laid-out tree focuses
        // nothing). Dispatch ⌘S at the runtime level — the only path
        // that reaches an unfocused button is the global dispatcher.
        let r = runtime.dispatch_event(&{
            let __w606_input_0 = Key::Character("s".to_string());
            let __w606_input_1 = Modifiers::CMD;
            let key: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            r,
            openapp_widget::EventResult::Handled,
            "the global shortcut dispatcher consumed ⌘S"
        );
        assert_eq!(
            fired.get(),
            1,
            "an UNFOCUSED button's cmd/ctrl shortcut must fire on_click via \
             the global dispatcher (Tier 3a/3c). Without the registration \
             the routed KeyDown never reaches the unfocused button and this \
             stays 0."
        );
        drop(runtime);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L8; kind=mechanism-witness; mechanism=a PLAIN-KEY (non-cmd/ctrl) Button shortcut is NOT registered globally — register_children skips it, registered_actions stays empty, and a plain 'a' dispatched to an unfocused button does not fire.
#[test]
fn plain_key_shortcut_is_not_registered_globally() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        let fired: Rc<Cell<u32>> = Rc::new(Cell::new(0));
        let fired_cb = fired.clone();
        let btn = button("Mnemonic").shortcut(Shortcut::new(
            Modifiers::default(),
            Key::Character("a".to_string()),
        ));
        let _sub_btn_clicked = btn
            .clicked()
            .subscribe(move |_| fired_cb.set(fired_cb.get() + 1));

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(2).unwrap()));
        let root = runtime.scope_run(|| column().child(btn));
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);

        assert!(
            registered_actions().is_empty(),
            "a plain-key (non-cmd/ctrl) shortcut must NOT register a global \
             action — it stays a local focused-KeyDown mnemonic"
        );
        // A plain 'a' at the runtime level does not fire the unfocused
        // button (no global registration, not focused).
        runtime.dispatch_event(&{
            let __w606_input_0 = Key::Character("a".to_string());
            let __w606_input_1 = Modifiers::default();
            let key: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.get(),
            0,
            "a plain-key shortcut on an unfocused button must not fire globally"
        );
        drop(runtime);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L8; kind=mechanism-witness; mechanism=disabled gate re-checked at fire time — the global dispatcher bypasses handle(), so the registered action must no-op when is_disabled is true.
#[test]
fn disabled_button_does_not_fire_global_shortcut() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        let fired: Rc<Cell<u32>> = Rc::new(Cell::new(0));
        let fired_cb = fired.clone();
        let disabled = Signal::new(true);
        let btn = button("Save").shortcut(cmd("s")).disabled(disabled.clone());
        let _sub_btn_clicked = btn
            .clicked()
            .subscribe(move |_| fired_cb.set(fired_cb.get() + 1));

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(3).unwrap()));
        let root = runtime.scope_run(|| column().child(btn));
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);

        runtime.dispatch_event(&{
            let __w606_input_0 = Key::Character("s".to_string());
            let __w606_input_1 = Modifiers::CMD;
            let key: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.get(),
            0,
            "a disabled button's global shortcut must no-op (fire-time gate)"
        );

        // Re-enable + dispatch again: now it fires (the gate is reactive).
        disabled.set(false);
        openapp_signals::SignalRuntime::flush();
        runtime.dispatch_event(&{
            let __w606_input_0 = Key::Character("s".to_string());
            let __w606_input_1 = Modifiers::CMD;
            let key: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.get(),
            1,
            "re-enabling the button lets the global shortcut fire (reactive gate)"
        );
        drop(runtime);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L8; kind=mechanism-witness; mechanism=Drop unregisters — a button dropped (arena removed / never mounted) tears down its global action so a stale on_click never fires and no dead palette row leaks.
#[test]
fn dropping_button_unregisters_its_global_action() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(4).unwrap()));
            let btn = button("Save").shortcut(cmd("s"));
            let root = runtime.scope_run(|| column().child(btn));
            let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);
            runtime.layout(VIEWPORT);
            assert_eq!(
                registered_actions().len(),
                1,
                "the mounted button registered exactly one global action"
            );
            // runtime (and the button it owns) drops here.
        }
        assert!(
            registered_actions().is_empty(),
            "dropping the button (arena teardown) must unregister its global \
             action — no leaked stale-fire, no dead action-palette row"
        );
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
    });
}

// A built-but-never-inserted button must not have registered anything
// (register happens at arena insert, not at `.shortcut()`).
// SEAM-TEST-TAXONOMY: cell=D5 × L8; kind=mechanism-witness; mechanism=registration is at register_children (arena insert), not at .shortcut() build time — a built-but-dropped button leaves the registry clean.
#[test]
fn built_but_uninserted_button_registers_nothing() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        let _btn: Button = button("Save").shortcut(cmd("s"));
        let _sub_btn_clicked = _btn.clicked().subscribe(|_| {});
        assert!(
            registered_actions().is_empty(),
            "a button that was built but never inserted into an arena must \
             not have registered a global action"
        );
        drop(_btn);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
    });
}
