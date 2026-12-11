//! **Menu buildout Tier 1+2 behavioral witnesses** — the three new
//! mechanisms, driven through the production `WidgetApp` entry points
//! (`on_event` / `about_to_wait`), headless:
//!
//! 1. **In-canvas accelerator routing** — a cmd-modified KeyDown
//!    matching an ENABLED custom `Action`'s shortcut fires `on_select`
//!    and is consumed; the same chord without cmd is not; a
//!    Tier-2-disabled (`enabled_when == false`) item does not fire
//!    until its signal flips.
//! 2. **Predefined-role dispatch** — a queued [`MenuRole`] edit role is
//!    drained by `about_to_wait` into a SYNTHESIZED canonical keystroke
//!    delivered to the FOCUSED widget, and the role's chord is NOT
//!    consumed by the accelerator pre-pass (it must keep flowing to the
//!    widget's own keyboard handling).
//! 3. **Tier-2 reactive re-install** — writing an `enabled_when` signal
//!    re-fires the menu install (the `root_effect` created by
//!    `with_menu_bar`), observed via the registry's __test-support
//!    install counter.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::{App, EventResult, Key, Modifiers, Shortcut, UiEvent, WindowId};
use openapp_platform_services::menu::registry;
use openapp_platform_services::{
    dispatch_menu_role, standard_menu_bar, MenuDef, MenuItem, MenuRole,
};
use openapp_signals::Signal;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp, WidgetHandle};

// ── Singleton-worker thread pin (signal thread-affinity) ──────────────

use openapp_test_worker::on_main;

// ── Fixture: a focusable leaf that records every KeyDown it receives ──

#[derive(Clone, Debug, PartialEq)]
struct SeenKey {
    key: Key,
    cmd: bool,
    ctrl: bool,
    accelerator: bool,
    shift: bool,
}

struct KeyProbe {
    seen: Rc<RefCell<Vec<SeenKey>>>,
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
        if let UiEvent::KeyDown { key, modifiers, .. } = e {
            self.seen.borrow_mut().push(SeenKey {
                key: key.clone(),
                cmd: modifiers.cmd,
                ctrl: modifiers.ctrl,
                accelerator: modifiers.accelerator,
                shift: modifiers.shift,
            });
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

fn cmd_mods() -> Modifiers {
    Modifiers::NONE.with_accelerator(true)
}

/// Build a WidgetApp whose root is a `KeyProbe`, focus the probe, and
/// return the app + the probe's seen-keys log.
fn probe_app_with_menu(def: MenuDef) -> (WidgetApp, Rc<RefCell<Vec<SeenKey>>>) {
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
        .expect("WidgetApp::new pinned the probe as root");
    let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
    rt.focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(root));
    (app, seen)
}

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=behavioral-witness; mechanism=in-canvas cmd-chord KeyDown matching an enabled custom Action shortcut fires on_select and is consumed; non-chord and Tier-2-disabled items pass through
#[test]
fn in_canvas_accelerator_fires_enabled_custom_action() {
    on_main(|| {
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
        let fired = Signal::new(0_i32);
        let gate = Signal::new(false);
        let def = MenuDef::new(
            "Main",
            vec![MenuItem::submenu(MenuDef::new(
                "File",
                vec![
                    {
        let __u48_label = "Ping";
        let __u48_shortcut = Some(Shortcut::new(
                            Modifiers::ACCELERATOR,
                            Key::Character("p".to_string()),
                        ));
        let __u48_callback = {
                            let fired = fired.clone();
                            move || fired.update(|n| *n += 1)
                        };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widget.tests.behav_4.behav_menu_tier12_accelerators_roles_reactive.rs:126", __u48_sink)
    },
                    {
        let __u48_label = "Gated";
        let __u48_shortcut = Some(Shortcut::new(
                            Modifiers::ACCELERATOR,
                            Key::Character("r".to_string()),
                        ));
        let __u48_callback = {
                            let fired = fired.clone();
                            move || fired.update(|n| *n += 100)
                        };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widget.tests.behav_4.behav_menu_tier12_accelerators_roles_reactive.rs:137", __u48_sink)
    }
                    .enabled_when(gate.clone()),
                ],
            ))],
        );
        let (mut app, seen) = probe_app_with_menu(def);

        // ⌘P fires the action and is CONSUMED (never reaches the probe).
        let r = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "p";
            let __w606_input_1 = cmd_mods();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(r, EventResult::Handled);
        assert_eq!(fired.peek(), 1, "⌘P must fire the Ping on_select");
        assert!(
            seen.borrow().is_empty(),
            "a consumed accelerator must not also reach the focused widget"
        );

        // Bare "p" (no cmd) is NOT an accelerator — flows to the probe.
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "p";
            let __w606_input_1 = Modifiers::default();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(fired.peek(), 1, "bare p must not fire the menu action");
        assert_eq!(seen.borrow().len(), 1, "bare p reaches the focused widget");

        // Tier-2 gate: ⌘R is disabled (enabled_when == false) → not fired.
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "r";
            let __w606_input_1 = cmd_mods();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.peek(),
            1,
            "a Tier-2-disabled accelerator must not fire"
        );
        // Flip the gate → the same chord now fires.
        gate.set(true);
        let r = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "r";
            let __w606_input_1 = cmd_mods();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(r, EventResult::Handled);
        assert_eq!(fired.peek(), 101, "the gate flip re-arms the accelerator");
        drop(app);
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=behavioral-witness; mechanism=queued Predefined edit role drains in about_to_wait as the canonical keystroke synthesized into the focused widget; the role's chord is not pre-pass-consumed
#[test]
fn predefined_role_drains_as_synthesized_keystroke_to_focused_widget() {
    on_main(|| {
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
        // The standard menu bar carries Copy ⌘C as a Predefined role.
        let (mut app, seen) = probe_app_with_menu(standard_menu_bar().build());

        // A physical ⌘C must NOT be consumed by the accelerator
        // pre-pass (Predefined roles are skipped) — it reaches the
        // focused widget's own keyboard handling.
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "c";
            let __w606_input_1 = cmd_mods();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            seen.borrow().len(),
            1,
            "a Predefined role's chord must flow to the focused widget, not be eaten \
             by the accelerator pre-pass"
        );
        seen.borrow_mut().clear();

        // Selecting the role (native target-action or in-canvas click
        // both call dispatch_menu_role) queues it; the about_to_wait
        // drain synthesizes the canonical ⌘C into the FOCUSED widget.
        dispatch_menu_role(MenuRole::Copy);
        let _ = app.about_to_wait();
        let got = seen.borrow();
        assert_eq!(
            got.len(),
            1,
            "the drained Copy role must synthesize exactly one keystroke"
        );
        assert_eq!(got[0].key, Key::Character("c".to_string()));
        // svc-07: the concrete bit is the HOST's accelerator key (⌘ on
        // macOS, Ctrl elsewhere) — what the platform translation produces.
        if cfg!(target_os = "macos") {
            assert!(got[0].cmd, "the synthesized chord carries cmd on macOS");
        } else {
            assert!(got[0].ctrl, "the synthesized chord carries ctrl off macOS");
        }
        assert!(
            got[0].accelerator,
            "the synthesized chord mirrors the platform translation layer's virtual \
             accelerator bit — text widgets key their shortcut checks off it"
        );
        drop(got);

        // Redo synthesizes ⇧⌘Z on macOS, Ctrl+Shift+Z elsewhere (same svc-07
        // host-concrete rule as the Copy chord above).
        dispatch_menu_role(MenuRole::Redo);
        let _ = app.about_to_wait();
        let got = seen.borrow();
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].key, Key::Character("z".to_string()));
        assert!(got[1].shift, "Redo is the shifted Undo chord");
        if cfg!(target_os = "macos") {
            assert!(got[1].cmd, "the synthesized Redo carries cmd on macOS");
        } else {
            assert!(got[1].ctrl, "the synthesized Redo carries ctrl off macOS");
        }
        drop(app);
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=behavioral-witness; mechanism=with_menu_bar's root_effect re-fires the menu install when an enabled_when signal is written (the Tier-2 native re-install path), observed via the registry install counter
#[test]
fn enabled_when_write_refires_the_menu_install() {
    on_main(|| {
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
        let def = MenuDef::new(
            "Main",
            vec![MenuItem::submenu(MenuDef::new(
                "File",
                vec![MenuItem::item("Gated", None, "u48.fixture.crates.openapp-widget.tests.behav_4.behav_menu_tier12_accelerators_roles_reactive.rs:276", openapp_signals::Event::new()).enabled_when(gate.clone())],
            ))],
        );
        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(KeyProbe {
                seen: Rc::new(RefCell::new(Vec::new())),
            })
        })
        .with_menu_bar(def);

        let installs_before = registry::install_count_for_test();
        gate.set(false);
        // Effects run on the signal flush — drive it through the
        // production per-window flush the frame loop uses.
        let _ = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .flush_signals();
        let installs_after = registry::install_count_for_test();
        assert!(
            installs_after > installs_before,
            "writing an enabled_when signal must re-fire the menu install (the Tier-2 \
             root_effect): installs {installs_before} -> {installs_after}. On the native \
             path this same effect rebuilds NSApp.mainMenu with fresh enabled state."
        );
        // And the re-installed def reflects the new state.
        let def = registry::get_menu_bar(WindowId::MAIN).expect("installed");
        let MenuItem::Submenu(file) = &def.items[0] else {
            panic!()
        };
        assert!(
            !file.items[0].is_enabled(),
            "the re-installed item reads disabled"
        );
        drop(app);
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
