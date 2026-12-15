//! **Menu buildout Tier 3a — action-registry witnesses.**
//!
//! The ARCH §11.3 `ActionId` infrastructure: define an action once
//! (`register_action`), reference it from menus by id
//! (`MenuItem::Command` / `MenuSection::command`). This file pins:
//!
//! 1. registry semantics — register / run / REPLACE-by-id /
//!    unregister, and the fire-time `enabled_when` re-check (moved
//!    here from `commands.rs` in-module tests: signal thread-affinity
//!    needs the file-local worker pin);
//! 2. the menu projection — a `.command(id)` row's REGISTERED shortcut
//!    routes through the in-canvas accelerator pre-pass; a disabled
//!    action's chord passes through; an UNRESOLVED id neither fires
//!    nor consumes; LATE registration (after the menu installed)
//!    resolves without reinstalling the menu;
//! 3. Tier-2 composition — writing a registered action's
//!    `enabled_when` re-fires the menu install (the re-install
//!    effect's `touch_reactive_state` walks `Command` rows through the
//!    registry).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::{App, EventResult, Key, Modifiers, Shortcut, UiEvent, WindowId};
use openapp_platform_services::menu::registry;
use openapp_platform_services::{
    action, register_action, run_action, standard_menu_bar, unregister_action, ActionDef, MenuDef,
    MenuItem,
};
use openapp_signals::Signal;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp, WidgetHandle};

// ── Singleton-worker thread pin (signal thread-affinity) ──────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────

struct KeyProbe {
    seen: Rc<RefCell<Vec<Key>>>,
}
impl Renderable for KeyProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for KeyProbe {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::KeyDown { key, .. } = e {
            self.seen.borrow_mut().push(key.clone());
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

fn probe_app_with_menu(def: MenuDef) -> (WidgetApp, Rc<RefCell<Vec<Key>>>) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let probe = || {
        WidgetApp::root(KeyProbe {
            seen: Rc::clone(&seen),
        })
    };
    let mut app = WidgetApp::new_once(probe).with_menu_bar(def);
    let root = app
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime is eager")
        .root()
        .expect("probe is root");
    app.runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(root));
    (app, seen)
}

fn cmd_shortcut(c: &str) -> Shortcut {
    Shortcut::new(
        Modifiers::NONE.with_accelerator(true),
        Key::Character(c.to_string()),
    )
}

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=mechanism-witness; mechanism=action registry register/run/replace-by-id/unregister roundtrip + fire-time enabled_when re-check
#[test]
fn registry_roundtrip_replace_and_fire_time_gate() {
    on_main(|| {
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
        let hits = Signal::new(0_i32);
        register_action(ActionDef::new("t.a", "A")).listen({
            let hits = hits.clone();
            move |_| hits.update(|n| *n += 1)
        });
        assert!(run_action(&"t.a".into()));
        openapp_signals::SignalRuntime::flush();
        assert_eq!(hits.peek(), 1);

        // Replace-by-id: the NEW registration wins entirely.
        register_action(ActionDef::new("t.a", "A2")).listen({
            let hits = hits.clone();
            move |_| hits.update(|n| *n += 100)
        });
        assert!(run_action(&"t.a".into()));
        openapp_signals::SignalRuntime::flush();
        assert_eq!(hits.peek(), 101);
        assert_eq!(
            action(&"t.a".into()).expect("registered").title.peek(),
            "A2"
        );

        // Unregister: gone, and running it is a traced no-op.
        unregister_action(&"t.a".into());
        assert!(!run_action(&"t.a".into()));
        openapp_signals::SignalRuntime::flush();
        assert_eq!(hits.peek(), 101);

        // Fire-time gate: a disabled action refuses even a direct run.
        let gate = Signal::new(true);
        register_action(ActionDef::new("t.gated", "Gated").enabled_when(gate.clone())).listen({
            let hits = hits.clone();
            move |_| hits.update(|n| *n += 1)
        });
        assert!(run_action(&"t.gated".into()));
        openapp_signals::SignalRuntime::flush();
        gate.set(false);
        assert!(
            !run_action(&"t.gated".into()),
            "run_action must re-check enabled_when at fire time"
        );
        assert_eq!(hits.peek(), 102);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_signals::SignalRuntime::flush();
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=behavioral-witness; mechanism=a .command(id) row's REGISTERED shortcut routes through the in-canvas accelerator pre-pass; disabled/unresolved ids pass the chord through; late registration resolves without reinstalling
#[test]
fn command_row_shortcut_routes_and_late_registration_resolves() {
    on_main(|| {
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
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };
        let hits = Signal::new(0_i32);
        let gate = Signal::new(true);
        register_action(
            ActionDef::new("t.ping", "Ping")
                .shortcut(cmd_shortcut("p"))
                .enabled_when(gate.clone()),
        )
        .listen({
            let hits = hits.clone();
            move |_| hits.update(|n| *n += 1)
        });
        // The menu references t.ping AND a not-yet-registered t.late.
        let def = standard_menu_bar()
            .file(|f| f.command("t.ping").command("t.late"))
            .build();
        let (mut app, seen) = probe_app_with_menu(def);

        // ⌘P fires the registered action through the pre-pass.
        let r = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "p";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(r, EventResult::Handled);
        assert_eq!(
            hits.peek(),
            1,
            "the command row's registered ⌘P must fire the action"
        );
        assert!(
            seen.borrow().is_empty(),
            "the consumed chord must not reach the widget"
        );

        // Gate off → the chord passes through to the focused widget.
        gate.set(false);
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "p";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(hits.peek(), 1, "a gated-off command must not fire");
        assert_eq!(seen.borrow().len(), 1, "the gated-off chord passes through");
        seen.borrow_mut().clear();
        gate.set(true);

        // t.late is unresolved: its (future) chord passes through.
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "l";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            seen.borrow().len(),
            1,
            "an unresolved command consumes nothing"
        );
        seen.borrow_mut().clear();

        // LATE registration: register t.late AFTER the menu installed —
        // the same def (no reinstall) now routes its chord.
        register_action(ActionDef::new("t.late", "Late").shortcut(cmd_shortcut("l"))).listen({
            let hits = hits.clone();
            move |_| hits.update(|n| *n += 10)
        });
        let r = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "l";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(r, EventResult::Handled);
        assert_eq!(
            hits.peek(),
            11,
            "an id registered AFTER the menu installed must resolve (late binding)"
        );
        drop(app);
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
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };
    });
}

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=behavioral-witness; mechanism=writing a registered action's enabled_when re-fires the menu install (touch_reactive_state resolves Command rows through the registry)
#[test]
fn command_enabled_when_write_refires_the_menu_install() {
    on_main(|| {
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
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };
        let gate = Signal::new(true);
        register_action(ActionDef::new("t.g", "G").enabled_when(gate.clone()));
        let def = standard_menu_bar().file(|f| f.command("t.g")).build();
        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(KeyProbe {
                seen: Rc::new(RefCell::new(Vec::new())),
            })
        })
        .with_menu_bar(def);

        let before = registry::install_count_for_test();
        gate.set(false);
        let _ = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .flush_signals();
        assert!(
            registry::install_count_for_test() > before,
            "writing a registered action's enabled_when must re-fire the menu install \
             (the re-install effect walks Command rows through the registry); on the \
             native path this rebuilds NSApp.mainMenu with the fresh enabled state"
        );
        // And the resolved row now reads disabled.
        let installed = registry::get_menu_bar(WindowId::MAIN).expect("installed");
        let MenuItem::Submenu(file) = &installed.items[0] else {
            panic!()
        };
        assert!(
            !file.items[0].is_enabled(),
            "the Command row must resolve to DISABLED after the gate flip"
        );
        drop(app);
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
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };
    });
}

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=mechanism-witness; mechanism=G63 — a Command row resolves a reactive checked_when through the registry, exactly as is_enabled resolves enabled_when (true/false flips; unresolved & unattached read false)
#[test]
fn command_row_is_checked_resolves_registry_checked_when() {
    on_main(|| {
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
        let on = Signal::new(true);
        register_action(ActionDef::new("t.chk", "Checked").checked_when(on.clone()));

        let row = MenuItem::command("t.chk");
        assert!(
            row.is_checked(),
            "a Command row must resolve checked=true from the registered action's \
             checked_when signal (mirroring how is_enabled resolves enabled_when)"
        );
        on.set(false);
        assert!(
            !row.is_checked(),
            "flipping the registered checked_when signal flips the Command row's checked state"
        );

        // An action with NO checked_when attached reads unchecked.
        register_action(ActionDef::new("t.plain", "Plain"));
        assert!(
            !MenuItem::command("t.plain").is_checked(),
            "a Command whose action carries no checked_when reads unchecked"
        );

        // An UNRESOLVED id reads unchecked (never panics), like is_enabled.
        assert!(
            !MenuItem::command("t.ghost").is_checked(),
            "an unresolved Command id reads unchecked"
        );

        // enabled/checked independence: a checked action can be disabled and
        // vice-versa — the two gates never bleed into one another.
        let gate = Signal::new(false);
        let mark = Signal::new(true);
        register_action(
            ActionDef::new("t.indep", "Indep")
                .enabled_when(gate.clone())
                .checked_when(mark.clone()),
        );
        let indep = MenuItem::command("t.indep");
        assert!(
            indep.is_checked(),
            "checked reads true independent of enabled"
        );
        assert!(
            !indep.is_enabled(),
            "enabled reads false independent of checked"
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=behavioral-witness; mechanism=G63 — writing a registered action's checked_when re-fires the menu install (touch_reactive_state walks Command rows' checked state through the registry), so native menus re-install on a checkmark flip
#[test]
fn command_checked_when_write_refires_the_menu_install() {
    on_main(|| {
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
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };
        let mark = Signal::new(false);
        register_action(ActionDef::new("t.m", "M").checked_when(mark.clone()));
        let def = standard_menu_bar().file(|f| f.command("t.m")).build();
        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(KeyProbe {
                seen: Rc::new(RefCell::new(Vec::new())),
            })
        })
        .with_menu_bar(def);

        let before = registry::install_count_for_test();
        mark.set(true);
        let _ = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .flush_signals();
        assert!(
            registry::install_count_for_test() > before,
            "writing a registered action's checked_when must re-fire the menu install \
             (the re-install effect walks Command rows' checked state through the \
             registry); on the native path this rebuilds NSApp.mainMenu with the fresh \
             NSControlState"
        );
        // And the resolved row now reads checked.
        let installed = registry::get_menu_bar(WindowId::MAIN).expect("installed");
        let MenuItem::Submenu(file) = &installed.items[0] else {
            panic!()
        };
        assert!(
            file.items[0].is_checked(),
            "the Command row must resolve to CHECKED after the checked_when flip"
        );
        drop(app);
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
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };
    });
}
