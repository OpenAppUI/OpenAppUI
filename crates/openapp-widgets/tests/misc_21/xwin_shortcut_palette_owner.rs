//! Cross-window isolation (widget seam): `shortcut_palette` registers its
//! toggle command when the palette MOUNTS, owned by the mounting window.
//!
//! The dispatcher/registry semantics (per-window chord routing and close
//! eviction) are pinned in
//! `openapp-widget/tests/xwin_action_owner_window_dispatch.rs`; this file pins
//! the WIDGET seam that feeds them. An unmounted palette installs nothing (no
//! window is known), so no app-global binding can exist for two windows'
//! palettes to collide on; a mounted one registers a binding scoped to its
//! window, and the registration ends with the widget.

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use common::on_main;
use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, Shortcut, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::{command_palette, shortcut_palette, CommandPalette};

fn reset_actions() {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(
        registry,
        openapp_platform_services::__test_resets(),
    )
    .expect("register reset owners");
    registry
        .reset_selected(&["openapp_platform_services::commands::actions"])
        .expect("reset the action registry");
}

fn palette() -> CommandPalette<String> {
    shortcut_palette(
        Shortcut::new(Modifiers::CMD, Key::Character("k".to_string())),
        command_palette(Signal::new(false)).items(Signal::new(vec!["x".to_string()])),
    )
}

fn toggle_bindings() -> Vec<openapp_platform_services::ActionDef> {
    openapp_platform_services::registered_actions()
        .into_iter()
        .filter(|a| a.title.peek() == "Toggle Command Palette")
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=xwin-shortcut-palette-mount-registers-binding-for-its-window
#[test]
fn mounting_registers_the_binding_for_its_window() {
    on_main(|| {
        reset_actions();

        // Unmounted: the window is unknown, so nothing is installed.
        let scope = SignalScope::new();
        scope.run(|| {
            let unmounted = palette();
            assert!(
                toggle_bindings().is_empty(),
                "an unmounted shortcut_palette installs no binding"
            );
            drop(unmounted);
        });

        // Mounted: one binding, scoped to the mounting window.
        let harness = common::mount(
            Size {
                width: 320.0,
                height: 240.0,
            },
            palette,
        );
        let bindings = toggle_bindings();
        assert_eq!(bindings.len(), 1, "mounting registers exactly one binding");
        assert_eq!(
            bindings[0].owner_window,
            Some(WindowId::MAIN),
            "the binding is owned by the window the palette mounted in"
        );

        // The registration ends with the widget.
        drop(harness);
        assert!(
            toggle_bindings().is_empty(),
            "dropping the mounted palette unregisters its binding"
        );

        reset_actions();
    });
}
