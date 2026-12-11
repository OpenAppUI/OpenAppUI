//! **Menu buildout Tier 3c — global action-shortcut dispatcher.**
//!
//! A registered [`ActionDef`] with a shortcut routes on its chord EVEN
//! WITH NO MENU ROW — and even with NO in-canvas menu installed at all
//! (the shape a native-policy or palette-only app presents: menu-claimed
//! chords are intercepted by AppKit before winit, so everything reaching
//! the dispatcher is menu-independent). This file pins:
//!
//! 1. a registry-only chord fires with NO menu def installed;
//! 2. the fire respects the enabled gate and passes disabled /
//!    unmatched chords through to the focused widget;
//! 3. a MENU-DEF match takes precedence over the global scan (menu
//!    items are the more specific declaration).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::{App, EventResult, Key, Modifiers, Shortcut, UiEvent, WindowId};
use openapp_platform_services::{register_action, ActionDef, MenuDef, MenuItem};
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

/// Build a WidgetApp with NO menu bar at all — the palette-only /
/// native-policy shape the global dispatcher must serve.
fn probe_app_menuless() -> (WidgetApp, Rc<RefCell<Vec<Key>>>) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let probe = || {
        WidgetApp::root(KeyProbe {
            seen: Rc::clone(&seen),
        })
    };
    let mut app = WidgetApp::new_once(probe);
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=behavioral-witness; mechanism=a registered action's shortcut fires with NO menu installed; disabled/unmatched chords pass through to the focused widget
#[test]
fn global_shortcut_fires_without_any_menu() {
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
            ActionDef::new("g.toggle", "Toggle")
                .shortcut(cmd_shortcut("k"))
                .enabled_when(gate.clone()),
        )
        .listen({
            let hits = hits.clone();
            move |_| hits.update(|n| *n += 1)
        });
        let (mut app, seen) = probe_app_menuless();

        // ⌘K fires the registered action — no menu def exists anywhere.
        let r = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "k";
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
            "a menuless registered shortcut must fire globally"
        );
        assert!(
            seen.borrow().is_empty(),
            "the consumed chord must not reach the widget"
        );

        // Disabled → the chord passes through.
        gate.set(false);
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "k";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(hits.peek(), 1, "a gated-off action must not fire");
        assert_eq!(seen.borrow().len(), 1, "the gated-off chord passes through");

        // Unmatched chord passes through.
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "q";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(seen.borrow().len(), 2, "an unmatched chord passes through");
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
    });
}

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=behavioral-witness; mechanism=a menu-def shortcut match takes precedence over the global registry scan on the same chord
#[test]
fn menu_def_match_takes_precedence_over_global_scan() {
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
        let winner = Signal::new(String::new());
        // A registered action AND a menu Action literal share ⌘T.
        let w1 = winner.clone();
        register_action(ActionDef::new("g.reg", "Registered").shortcut(cmd_shortcut("t")))
            .listen(move |_| w1.update(|s| s.push_str("registry")));
        let w2 = winner.clone();
        let def = MenuDef::new(
            "Main",
            vec![MenuItem::submenu(MenuDef::new(
                "File",
                vec![{
                    let __u48_label = "Menu Item";
                    let __u48_shortcut = Some(cmd_shortcut("t"));
                    let __u48_callback = move || w2.update(|s| s.push_str("menu"));
                    let __u48_sink = openapp_signals::Event::new();
                    __u48_sink.listen(move |_| __u48_callback());
                    MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widget.tests.behav_4.behav_menu_tier3c_global_shortcuts.rs:170", __u48_sink)
                }],
            ))],
        );
        let seen = Rc::new(RefCell::new(Vec::new()));
        let probe = || {
            WidgetApp::root(KeyProbe {
                seen: Rc::clone(&seen),
            })
        };
        let mut app = WidgetApp::new_once(probe).with_menu_bar(def);

        let r = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "t";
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
            winner.peek(),
            "menu",
            "on a chord collision the MENU-DEF declaration wins (more specific); the \
             global registry scan is the fallback, not a second fire"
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=behavioral-witness; mechanism=matched accelerator repeats are consumed without firing or leaking to focused widgets; unrelated repeats still route
#[test]
fn held_accelerator_fires_once_for_menu_and_global_actions() {
    on_main(|| {
        for menu_backed in [false, true] {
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
                ActionDef::new("repeat.save", "Save")
                    .shortcut(cmd_shortcut("s"))
                    .enabled_when(gate.clone()),
            )
            .listen({
                let hits = hits.clone();
                move |_| hits.update(|n| *n += 1)
            });
            let (mut app, seen) = probe_app_menuless();
            if menu_backed {
                app =
                    app.with_menu_bar(MenuDef::new("Main", vec![MenuItem::command("repeat.save")]));
            }
            for repeat in [false, true, true] {
                let mut event = {
                    let __w606_input_0 = "s";
                    let c: &str = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(c.to_string()),
                        modifiers: Modifiers::NONE.with_accelerator(true),
                        repeat: false,
                    }
                    .build()
                };
                if let UiEvent::KeyDown { repeat: r, .. } = &mut event {
                    *r = repeat;
                }
                assert_eq!(app.on_event(WindowId::MAIN, &event), EventResult::Handled);
                openapp_signals::SignalRuntime::flush();
            }
            assert_eq!(
                hits.peek(),
                1,
                "held accelerator must fire once; menu={menu_backed}"
            );
            assert!(
                seen.borrow().is_empty(),
                "matched repeats must not leak to focus"
            );
            app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyUp {
                    key: Key::Character("s".into()),
                    modifiers: Modifiers::ACCELERATOR,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
            app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = "s";
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(hits.peek(), 2, "a fresh press still fires");
            gate.set(false);
            for (key, modifiers) in [
                (Key::Character("s".into()), Modifiers::ACCELERATOR),
                (Key::Character("q".into()), Modifiers::ACCELERATOR),
                (Key::ArrowRight, Modifiers::NONE),
            ] {
                app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers,
                        repeat: true,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
            }
            assert_eq!(hits.peek(), 2);
            assert_eq!(
                seen.borrow().len(),
                3,
                "disabled, unmatched, and ordinary key repeats still route"
            );
            drop(app);
        }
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

#[test]
fn function_row_shortcuts_support_exact_modifiers_gates_repeats_and_preserve_typing() {
    on_main(|| {
        for menu_backed in [false, true] {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&[
                        "openapp_platform_services::commands::actions",
                        "openapp_platform_services::menu::registry",
                    ])
                    .expect("reset after fixture teardown")
            };
            let hits = Signal::new(0);
            let gate = Signal::new(true);
            for (id, key, mods, increment) in [
                ("fn.base", Key::F9, Modifiers::NONE, 1),
                ("fn.shift", Key::F9, Modifiers::SHIFT, 10),
                ("fn.last", Key::F24, Modifiers::NONE, 100),
                ("fn.bare", Key::Character("p".into()), Modifiers::NONE, 1000),
                ("fn.arrow", Key::ArrowDown, Modifiers::NONE, 10000),
            ] {
                let counter = hits.clone();
                register_action(
                    ActionDef::new(id, id)
                        .shortcut(Shortcut::new(mods, key))
                        .enabled_when(gate.clone()),
                )
                .listen(move |_| counter.update(|n| *n += increment));
            }
            let (mut app, seen) = probe_app_menuless();
            if menu_backed {
                app = app.with_menu_bar(MenuDef::new(
                    "Main",
                    ["fn.base", "fn.shift", "fn.last", "fn.bare", "fn.arrow"]
                        .into_iter()
                        .map(MenuItem::command)
                        .collect(),
                ));
            }
            for repeat in [false, true, true] {
                app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::F9,
                        modifiers: Modifiers::NONE,
                        repeat,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
            }
            assert_eq!(hits.peek(), 1, "F9 repeat suppressed; menu={menu_backed}");
            assert!(seen.borrow().is_empty());
            app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::F9,
                    modifiers: Modifiers::SHIFT,
                    repeat: false,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
            app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::F24,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(hits.peek(), 111);
            for (key, modifiers) in [
                (Key::F9, Modifiers::ALT),
                (Key::F10, Modifiers::NONE),
                (Key::Character("p".into()), Modifiers::NONE),
                (Key::ArrowDown, Modifiers::NONE),
            ] {
                app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers,
                        repeat: false,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
            }
            assert_eq!(
                hits.peek(),
                111,
                "ordinary input and unmatched modifiers stay local"
            );
            assert_eq!(seen.borrow().len(), 4);
            gate.set(false);
            app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::F9,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(hits.peek(), 111);
            assert_eq!(seen.borrow().len(), 5);
            drop(app);
        }
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&[
                    "openapp_platform_services::commands::actions",
                    "openapp_platform_services::menu::registry",
                ])
                .expect("reset after fixture teardown")
        };
    });
}
