#![cfg(feature = "ui-testing")]
use openapp::ShortcutDisposition;
use openapp::{
    prelude::*,
    testing::{run, Ui},
};
use openapp_platform_services::{commands, menu::registry};
use openapp_signals::SignalRuntime;
use std::{cell::RefCell, rc::Rc};
fn chord() -> Shortcut {
    Shortcut::new(
        Modifiers::NONE.with_accelerator(true),
        Key::Character("j".into()),
    )
}
fn menu_row(title: &str) -> MenuItem {
    MenuItem::item(title, Some(chord()), title, Event::new())
}
#[test]
fn explicit_window_inspection_uses_that_windows_menu_command() {
    run(|| {
        let _context = commands::ActionWindowContext::enter(WindowId::MAIN);
        let other = WindowId::from_raw(std::num::NonZeroU64::new(98765).unwrap());
        let owner = SignalScope::new();
        owner.action(
            ActionDef::new("audit.shared", "Main command")
                .owner_window(WindowId::MAIN)
                .shortcut(chord()),
            || {},
        );
        owner.action(
            ActionDef::new("audit.shared", "Other command")
                .owner_window(other)
                .shortcut(chord()),
            || {},
        );
        registry::register_menu_bar(
            other,
            MenuDef::new("Menu", vec![MenuItem::command("audit.shared")]),
        );
        let actual = resolve_shortcut(other, &chord().key, chord().modifiers)
            .selected()
            .unwrap()
            .title
            .clone();
        registry::clear_menu_bar(other);
        assert_eq!(actual, "Other command");
    });
}
#[test]
fn reactive_inspection_observes_first_menu_installation() {
    run(|| {
        let window = WindowId::from_raw(std::num::NonZeroU64::new(98766).unwrap());
        let seen = Rc::new(RefCell::new(None));
        let output = seen.clone();
        let _effect = guarded_effect(move || {
            *output.borrow_mut() = resolve_shortcut(window, &chord().key, chord().modifiers)
                .selected()
                .map(|c| c.title.clone())
        });
        registry::register_menu_bar(window, MenuDef::new("Menu", vec![menu_row("New command")]));
        SignalRuntime::flush();
        let actual = seen.borrow().clone();
        registry::clear_menu_bar(window);
        assert_eq!(actual.as_deref(), Some("New command"));
    });
}
#[test]
fn reactive_inspection_observes_dynamic_submenu_replacement() {
    run(|| {
        let window = WindowId::from_raw(std::num::NonZeroU64::new(98767).unwrap());
        let rows = Signal::new_shared_payload(vec![menu_row("Before")]);
        registry::register_menu_bar(
            window,
            MenuDef::new(
                "Menu",
                vec![MenuItem::submenu_dynamic("Dynamic", rows.read_only())],
            ),
        );
        let seen = Rc::new(RefCell::new(None));
        let output = seen.clone();
        let _effect = guarded_effect(move || {
            *output.borrow_mut() = resolve_shortcut(window, &chord().key, chord().modifiers)
                .selected()
                .map(|c| c.title.clone())
        });
        rows.set(vec![menu_row("After")]);
        SignalRuntime::flush();
        let actual = seen.borrow().clone();
        registry::clear_menu_bar(window);
        assert_eq!(actual.as_deref(), Some("After"));
    });
}
#[test]
fn mounted_disabled_button_publishes_its_gate_to_action_registry() {
    run(|| {
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                button("Unavailable button")
                    .disabled(true)
                    .shortcut(chord()),
            )
        });
        let _ui = Ui::new(
            app,
            Size {
                width: 400.0,
                height: 200.0,
            },
        );
        let actions = commands::registered_actions_in(WindowId::MAIN);
        let action = actions
            .iter()
            .find(|a| a.title.get() == "Unavailable button")
            .unwrap();
        assert!(
            !action.is_enabled(),
            "registry must share the mounted button's effective gate"
        );
    });
}
#[test]
fn disabled_button_does_not_swallow_an_enabled_application_shortcut() {
    run(|| {
        let calls = Rc::new(std::cell::Cell::new(0));
        let output = calls.clone();
        let owner = SignalScope::new();
        owner.action(
            ActionDef::new("audit.fallback", "Application fallback").shortcut(chord()),
            move || output.set(output.get() + 1),
        );
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                button("Unavailable button")
                    .disabled(true)
                    .shortcut(chord()),
            )
        });
        let mut ui = Ui::new(
            app,
            Size {
                width: 400.0,
                height: 200.0,
            },
        );
        ui.chord(chord().modifiers, chord().key);
        assert_eq!(
            calls.get(),
            1,
            "disabled button must not consume the eligible fallback chord"
        );
    });
}
#[test]
fn retiring_palette_scope_removes_its_shortcut_registration() {
    run(|| {
        let before = commands::registered_actions().len();
        let owner = SignalScope::new();
        owner.run(|| {
            let palette = shortcut_palette::<String>(chord(), command_palette(Signal::new(false)));
            drop(palette);
        });
        drop(owner);
        SignalRuntime::flush();
        assert_eq!(
            commands::registered_actions().len(),
            before,
            "palette registration must not outlive its widget and scope"
        );
    });
}

#[test]
fn presentation_shares_routing_but_shadowing_does_not_disable_direct_activation() {
    run(|| {
        let scope = SignalScope::new();
        let calls = Rc::new(std::cell::Cell::new(0));
        let count = calls.clone();
        scope.action(
            ActionDef::new("projection.global", "Global")
                .shortcut(chord())
                .keywords(["save", "disk"]),
            move || count.set(count.get() + 1),
        );
        let count = calls.clone();
        scope.action(
            ActionDef::new("projection.local", "Local")
                .shortcut(chord())
                .owner_window(WindowId::MAIN),
            move || count.set(count.get() + 10),
        );
        let rows = command_entries_in(WindowId::MAIN);
        let global = rows.iter().find(|r| r.title == "Global").unwrap();
        assert!(global.can_invoke());
        let status = global.shortcut_status.as_ref().unwrap();
        assert_eq!(status.disposition, ShortcutDisposition::Shadowed);
        assert_eq!(status.winner_title.as_deref(), Some("Local"));
        assert!(global.to_string().contains("Local"));
        assert_eq!(global.keywords, vec!["save", "disk"]);
        assert!(global.invoke());
        SignalRuntime::flush();
        assert_eq!(calls.get(), 1);
        resolve_shortcut(WindowId::MAIN, &chord().key, chord().modifiers).invoke_selected();
        SignalRuntime::flush();
        assert_eq!(calls.get(), 11);
        // A menu alias raises the same command to menu precedence, not a second help row.
        registry::register_menu_bar(
            WindowId::MAIN,
            MenuDef::new("Menu", vec![MenuItem::command("projection.global")]),
        );
        let rows = command_entries_in(WindowId::MAIN);
        assert_eq!(rows.iter().filter(|r| r.title == "Global").count(), 1);
        assert_eq!(
            rows.iter()
                .find(|r| r.title == "Global")
                .unwrap()
                .shortcut_status
                .as_ref()
                .unwrap()
                .disposition,
            ShortcutDisposition::Selected
        );
        registry::clear_menu_bar(WindowId::MAIN);
        drop(scope);
        assert!(
            !global.invoke(),
            "retained rows do not retain registrations"
        );
    });
}

#[test]
fn menu_only_commands_and_editor_roles_have_explicit_activation_semantics() {
    run(|| {
        let calls = Rc::new(std::cell::Cell::new(0));
        let count = calls.clone();
        let sink = Event::new();
        let _subscription = sink.subscribe(move |_| count.set(count.get() + 1));
        registry::register_menu_bar(
            WindowId::MAIN,
            MenuDef::new(
                "Menu",
                vec![
                    MenuItem::item("Menu only", Some(chord()), "menu.only", sink),
                    MenuItem::Predefined(MenuRole::Copy),
                ],
            ),
        );
        let rows = command_entries_in(WindowId::MAIN);
        let menu = rows.iter().find(|r| r.title == "Menu only").unwrap();
        assert!(menu.invoke());
        SignalRuntime::flush();
        assert_eq!(calls.get(), 1);
        let copy = rows
            .iter()
            .find(|r| r.identity == CommandIdentity::MenuRole(MenuRole::Copy))
            .unwrap();
        assert!(!copy.can_invoke());
        assert!(!copy.invoke());
        assert_eq!(
            copy.shortcut_status.as_ref().unwrap().disposition,
            ShortcutDisposition::FocusedEditor
        );
        registry::register_menu_bar(
            WindowId::MAIN,
            MenuDef::new("Replacement", vec![menu_row("Different identity")]),
        );
        assert!(!menu.invoke());
        registry::clear_menu_bar(WindowId::MAIN);
    });
}

#[test]
fn shared_projection_tracks_checked_gates_keywords_and_membership() {
    run(|| {
        let scope = SignalScope::new();
        let enabled = Signal::new(true);
        let checked = Signal::new(false);
        let title = Signal::new("Before".to_owned());
        scope.action(
            ActionDef::new("projection.live", title.clone())
                .enabled_when(enabled.clone())
                .checked_when(checked.clone()),
            || {},
        );
        let seen = Rc::new(RefCell::new(Vec::new()));
        let output = seen.clone();
        let _effect =
            guarded_effect(move || *output.borrow_mut() = command_entries_in(WindowId::MAIN));
        checked.set(true);
        title.set("After".into());
        enabled.set(false);
        SignalRuntime::flush();
        let rows = seen.borrow();
        let row = rows.iter().find(|r| r.title == "After").unwrap();
        assert!(row.checked);
        assert!(!row.enabled);
        assert!(!row.invoke());
        drop(rows);
        drop(scope);
        SignalRuntime::flush();
        assert!(seen.borrow().is_empty());
    });
}

#[test]
fn duplicate_menu_identity_uses_an_enabled_alias_and_rechecks_on_activation() {
    run(|| {
        let sink = Event::new();
        let calls = Rc::new(std::cell::Cell::new(0));
        let count = calls.clone();
        let _sub = sink.subscribe(move |_| count.set(count.get() + 1));
        let disabled = Signal::new(false);
        let enabled = Signal::new(true);
        registry::register_menu_bar(
            WindowId::MAIN,
            MenuDef::new(
                "Menu",
                vec![
                    MenuItem::item("Disabled alias", Some(chord()), "alias", sink.clone())
                        .enabled_when(disabled),
                    MenuItem::item("Enabled alias", Some(chord()), "alias", sink)
                        .enabled_when(enabled.clone()),
                ],
            ),
        );
        let rows = command_entries_in(WindowId::MAIN);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Enabled alias");
        assert!(rows[0].can_invoke());
        assert_eq!(
            rows[0].shortcut_status.as_ref().unwrap().disposition,
            ShortcutDisposition::Selected
        );
        assert!(rows[0].invoke());
        SignalRuntime::flush();
        assert_eq!(calls.get(), 1);
        enabled.set(false);
        assert!(!rows[0].invoke());
        registry::clear_menu_bar(WindowId::MAIN);
    });
}

#[test]
fn shortcut_palette_registers_in_its_mounted_window_and_retires_with_view() {
    run(|| {
        let visible = Signal::new(false);
        let value = visible.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(shortcut_palette::<String>(
                chord(),
                command_palette(value.clone()),
            ))
        });
        let mut ui = Ui::new(
            app,
            Size {
                width: 400.0,
                height: 300.0,
            },
        );
        let entries = command_entries_in(WindowId::MAIN);
        let entry = entries
            .iter()
            .find(|e| {
                e.identity
                    .to_string()
                    .starts_with("openapp.shortcut_palette.")
            })
            .unwrap()
            .clone();
        assert!(
            resolve_shortcut(WindowId::MAIN, &chord().key, chord().modifiers)
                .selected()
                .is_some()
        );
        ui.chord(chord().modifiers, chord().key);
        assert!(visible.peek());
        drop(ui);
        assert!(!entry.invoke());
        assert!(commands::registered_actions()
            .iter()
            .all(|a| !a.id.as_str().starts_with("openapp.shortcut_palette.")));
    });
}

#[test]
fn mounted_help_keeps_shadowed_commands_actionable_and_restores_focus() {
    run(|| {
        use openapp::testing::role;
        let scope = SignalScope::new();
        let calls = Rc::new(std::cell::Cell::new(0));
        let count = calls.clone();
        scope.action(
            ActionDef::new("help.global", "Global command").shortcut(chord()),
            move || count.set(count.get() + 1),
        );
        scope.action(
            ActionDef::new("help.local", "Local command")
                .owner_window(WindowId::MAIN)
                .shortcut(chord()),
            || {},
        );
        let visible = Signal::new(false);
        let showing = visible.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .child(button("Editor"))
                    .child(shortcut_help_in(showing.clone(), WindowId::MAIN)),
            )
        });
        let mut ui = Ui::new(
            app,
            Size {
                width: 600.0,
                height: 400.0,
            },
        );
        ui.focus(role(AxRole::Button).named("Editor"));
        visible.set(true);
        ui.settle();
        let label = command_entries_in(WindowId::MAIN)
            .iter()
            .find(|e| e.title == "Global command")
            .unwrap()
            .to_string();
        assert!(label.contains("Local command"));
        ui.expect(role(AxRole::ListBoxOption).named(&label))
            .enabled();
        ui.click(role(AxRole::ListBoxOption).named(&label));
        assert_eq!(calls.get(), 1);
        ui.expect(role(AxRole::Button).named("Editor")).focused();
        visible.set(true);
        ui.settle();
        drop(scope);
        ui.settle();
        ui.expect(role(AxRole::ListBoxOption).named(&label))
            .absent();
    });
}

/// `shortcut_help` is `shortcut_help_in` for the current receiving window: it
/// lists that window's commands.
#[test]
fn help_for_the_current_window_lists_its_commands() {
    run(|| {
        use openapp::testing::role;
        let scope = SignalScope::new();
        scope.action(
            ActionDef::new("help.current", "Current window command").owner_window(WindowId::MAIN),
            || {},
        );
        let visible = Signal::new(false);
        let showing = visible.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .child(button("Editor"))
                    .child(openapp::shortcut_help(showing.clone())),
            )
        });
        let mut ui = Ui::new(
            app,
            Size {
                width: 600.0,
                height: 400.0,
            },
        );
        ui.focus(role(AxRole::Button).named("Editor"));
        visible.set(true);
        ui.settle();
        ui.expect(role(AxRole::ListBoxOption).named("Current window command"))
            .enabled();
        drop(scope);
    });
}

#[test]
fn loading_button_gate_tracks_changes_and_allows_registry_fallback() {
    run(|| {
        let loading = Signal::new(false);
        let blocked = loading.clone();
        let scope = SignalScope::new();
        let calls = Rc::new(std::cell::Cell::new(0));
        let count = calls.clone();
        scope.action(
            ActionDef::new("fallback", "Fallback").shortcut(chord()),
            move || count.set(count.get() + 1),
        );
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                button("Busy button")
                    .loading(blocked.clone())
                    .shortcut(chord()),
            )
        });
        let mut ui = Ui::new(
            app,
            Size {
                width: 400.0,
                height: 200.0,
            },
        );
        assert!(commands::registered_actions_in(WindowId::MAIN)
            .iter()
            .find(|a| a.title.get() == "Busy button")
            .unwrap()
            .is_enabled());
        loading.set(true);
        ui.chord(chord().modifiers, chord().key);
        assert_eq!(calls.get(), 1);
        assert!(!commands::registered_actions_in(WindowId::MAIN)
            .iter()
            .find(|a| a.title.get() == "Busy button")
            .unwrap()
            .is_enabled());
    });
}

#[test]
fn a_known_edit_chord_names_its_edit_command_and_another_chord_names_none() {
    run(|| {
        // The chord the platform delivers for Copy: acceptance is the focused
        // editor's, the resolution only names the command.
        let UiEvent::KeyDown { key, modifiers, .. } =
            openapp_platform::EditCommand::Copy.key_down(openapp::Platform::current())
        else {
            unreachable!("an edit command's canonical event is a key press")
        };
        let copy = resolve_shortcut(WindowId::MAIN, &key, modifiers);
        let command = copy.focused_edit_command();
        assert_eq!(command, Some(openapp_platform::EditCommand::Copy));
        let other = resolve_shortcut(WindowId::MAIN, &chord().key, chord().modifiers);
        let none = other.focused_edit_command();
        assert_eq!(none, None);
    });
}
