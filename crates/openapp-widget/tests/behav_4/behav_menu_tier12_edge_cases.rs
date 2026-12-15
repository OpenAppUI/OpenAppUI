// Keep physical modifier-discrimination controls physical; the portable
// Refresh action uses only the host accelerator.
//! **Menu buildout Tier 1+2 — edge-case regression suite.**
//!
//! Sharpens the happy-path witnesses in
//! `behav_menu_tier12_accelerators_roles_reactive.rs` along the axes a
//! regression would most plausibly creep in:
//!
//! - accelerator MODIFIER DISCRIMINATION (⌘Z vs ⇧⌘Z vs ⌃Z — a sloppy
//!   subset-match would cross-fire), uppercase-authored `Character`
//!   defs, VIRTUAL-`accelerator`-bit-authored portable shortcuts (a
//!   real bug found while writing this suite: the native translation
//!   resolved the virtual bit to Command but the in-canvas pre-pass
//!   compared concrete bits only, so the same def routed natively and
//!   silently dead-keyed in-canvas), nested-submenu recursion, non-
//!   Character keys, and statically-disabled items;
//! - role-drain FIFO ordering, focused-window routing AWAY from MAIN
//!   after a `FocusGained` on another window, and the window-role
//!   in-canvas trace-no-op contract;
//! - Tier-2 effect lifecycle: a SECOND `with_menu_bar` call must
//!   DISPOSE the first def's re-install effect (last-write-wins — a
//!   leaked effect would re-install the STALE def forever), `checked`
//!   writes re-fire like `enabled_when`, and signals nested in
//!   submenus are tracked.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::{App, EventResult, Key, Modifiers, Shortcut, UiEvent, WindowId};
use openapp_platform_services::menu::registry;
use openapp_platform_services::{dispatch_menu_role, MenuDef, MenuItem, MenuRole};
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

fn file_menu(items: Vec<MenuItem>) -> MenuDef {
    MenuDef::new("Main", vec![MenuItem::submenu(MenuDef::new("File", items))])
}

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=regression-suite; mechanism=accelerator pre-pass discriminates cmd/ctrl/alt/shift exactly — no subset cross-fire between ⌘Z / ⇧⌘Z / ⌃Z
#[test]
fn accelerator_discriminates_modifiers_exactly() {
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
        let hits = Signal::new(String::new());
        let mk = |tag: &'static str, mods: Modifiers| {
            let hits = hits.clone();
            {
                let __u48_label = tag;
                let __u48_shortcut = Some(Shortcut::new(mods, Key::Character("z".to_string())));
                let __u48_callback = move || hits.update(|s| s.push_str(tag));
                let __u48_sink = openapp_signals::Event::new();
                __u48_sink.listen(move |_| __u48_callback());
                MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widget.tests.behav_4.behav_menu_tier12_edge_cases.rs:103", __u48_sink)
            }
        };
        let cmd = Modifiers::NONE.with_cmd(true);
        let cmd_shift = Modifiers::NONE.with_cmd(true).with_shift(true);
        let ctrl = Modifiers::NONE.with_ctrl(true);
        let (mut app, _seen) = probe_app_with_menu(file_menu(vec![
            mk("A", cmd),
            mk("B", cmd_shift),
            mk("C", ctrl),
        ]));

        // ⌘Z → exactly item A.
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "z";
            let __w606_input_1 = true;
            let __w606_input_2 = false;
            let __w606_input_3 = false;
            let __w606_input_4 = false;
            let c: &str = __w606_input_0;
            let cmd: bool = __w606_input_1;
            let ctrl: bool = __w606_input_2;
            let alt: bool = __w606_input_3;
            let shift: bool = __w606_input_4;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(cmd)
                    .with_ctrl(ctrl)
                    .with_alt(alt)
                    .with_shift(shift)
                    // Match the native platform decoder: only its primary twin.
                    .with_accelerator(
                        if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
                            cmd
                        } else {
                            ctrl
                        },
                    ),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(hits.peek(), "A", "⌘Z must fire only the ⌘Z item");
        // ⇧⌘Z → exactly item B (a subset-match bug would fire A).
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "z";
            let __w606_input_1 = true;
            let __w606_input_2 = false;
            let __w606_input_3 = false;
            let __w606_input_4 = true;
            let c: &str = __w606_input_0;
            let cmd: bool = __w606_input_1;
            let ctrl: bool = __w606_input_2;
            let alt: bool = __w606_input_3;
            let shift: bool = __w606_input_4;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(cmd)
                    .with_ctrl(ctrl)
                    .with_alt(alt)
                    .with_shift(shift)
                    // Match the native platform decoder: only its primary twin.
                    .with_accelerator(
                        if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
                            cmd
                        } else {
                            ctrl
                        },
                    ),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(hits.peek(), "AB", "⇧⌘Z must fire only the ⇧⌘Z item");
        // ⌃Z → exactly item C (cmd/ctrl are distinct primaries).
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "z";
            let __w606_input_1 = false;
            let __w606_input_2 = true;
            let __w606_input_3 = false;
            let __w606_input_4 = false;
            let c: &str = __w606_input_0;
            let cmd: bool = __w606_input_1;
            let ctrl: bool = __w606_input_2;
            let alt: bool = __w606_input_3;
            let shift: bool = __w606_input_4;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(cmd)
                    .with_ctrl(ctrl)
                    .with_alt(alt)
                    .with_shift(shift)
                    // Match the native platform decoder: only its primary twin.
                    .with_accelerator(
                        if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
                            cmd
                        } else {
                            ctrl
                        },
                    ),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(hits.peek(), "ABC", "⌃Z must fire only the ⌃Z item");
        // ⌥⌘Z matches nothing (no alt item registered).
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "z";
            let __w606_input_1 = true;
            let __w606_input_2 = false;
            let __w606_input_3 = true;
            let __w606_input_4 = false;
            let c: &str = __w606_input_0;
            let cmd: bool = __w606_input_1;
            let ctrl: bool = __w606_input_2;
            let alt: bool = __w606_input_3;
            let shift: bool = __w606_input_4;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(cmd)
                    .with_ctrl(ctrl)
                    .with_alt(alt)
                    .with_shift(shift)
                    // Match the native platform decoder: only its primary twin.
                    .with_accelerator(
                        if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
                            cmd
                        } else {
                            ctrl
                        },
                    ),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(hits.peek(), "ABC", "⌥⌘Z must fire nothing");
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=bug-regression; mechanism=an UPPERCASE-authored Character def matches the lowercase event, and a VIRTUAL-accelerator-bit-authored portable Shortcut routes in-canvas exactly as the native translation resolves it
#[test]
fn accelerator_matches_uppercase_and_virtual_accelerator_authored_defs() {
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
        let upper = {
            let __u48_label = "Upper";
            let __u48_shortcut = Some(Shortcut::new(
                Modifiers::NONE.with_cmd(true),
                Key::Character("K".to_string()), // authored uppercase
            ));
            let __u48_callback = {
                let fired = fired.clone();
                move || fired.update(|n| *n += 1)
            };
            let __u48_sink = openapp_signals::Event::new();
            __u48_sink.listen(move |_| __u48_callback());
            MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widget.tests.behav_4.behav_menu_tier12_edge_cases.rs:172", __u48_sink)
        };
        // Portable authoring: ONLY the virtual accelerator bit. The
        // native NSMenu translation resolves this to Command; the
        // in-canvas pre-pass must resolve identically (the bug this
        // suite caught: concrete-bit-only comparison dead-keyed it).
        let portable = {
            let __u48_label = "Portable";
            let __u48_shortcut = Some(Shortcut::new(
                Modifiers::NONE.with_accelerator(true),
                Key::Character("j".to_string()),
            ));
            let __u48_callback = {
                let fired = fired.clone();
                move || fired.update(|n| *n += 10)
            };
            let __u48_sink = openapp_signals::Event::new();
            __u48_sink.listen(move |_| __u48_callback());
            MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widget.tests.behav_4.behav_menu_tier12_edge_cases.rs:190", __u48_sink)
        };
        let (mut app, _seen) = probe_app_with_menu(file_menu(vec![upper, portable]));

        let r = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "k";
            let __w606_input_1 = true;
            let __w606_input_2 = false;
            let __w606_input_3 = false;
            let __w606_input_4 = false;
            let c: &str = __w606_input_0;
            let cmd: bool = __w606_input_1;
            let ctrl: bool = __w606_input_2;
            let alt: bool = __w606_input_3;
            let shift: bool = __w606_input_4;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(cmd)
                    .with_ctrl(ctrl)
                    .with_alt(alt)
                    .with_shift(shift)
                    // Match the native platform decoder: only its primary twin.
                    .with_accelerator(
                        if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
                            cmd
                        } else {
                            ctrl
                        },
                    ),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(r, EventResult::Handled);
        assert_eq!(
            fired.peek(),
            1,
            "uppercase-authored ⌘K def must match the lowercase event"
        );

        // The chord a real keyboard produces for the accelerator: ⌘J on macOS,
        // Ctrl+J elsewhere (the translation layer sets the host's concrete bit
        // plus the virtual one). A ⌘ chord off macOS is Super+J, not the
        // accelerator (`Modifiers::is_accelerator_chord`).
        let primary = Modifiers::accelerator_concrete(openapp_geo::Platform::current());
        let r = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "j";
            let __w606_input_1 = primary.cmd;
            let __w606_input_2 = primary.ctrl;
            let __w606_input_3 = false;
            let __w606_input_4 = false;
            let c: &str = __w606_input_0;
            let cmd: bool = __w606_input_1;
            let ctrl: bool = __w606_input_2;
            let alt: bool = __w606_input_3;
            let shift: bool = __w606_input_4;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(cmd)
                    .with_ctrl(ctrl)
                    .with_alt(alt)
                    .with_shift(shift)
                    // Match the native platform decoder: only its primary twin.
                    .with_accelerator(
                        if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
                            cmd
                        } else {
                            ctrl
                        },
                    ),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            r,
            EventResult::Handled,
            "virtual-accelerator-authored def must be consumed"
        );
        assert_eq!(
            fired.peek(),
            11,
            "a Shortcut authored with only Modifiers::accelerator must route in-canvas \
             (it already routes natively — divergence is the bug)"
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=regression-suite; mechanism=statically-disabled items never accelerator-fire; nested-submenu and non-Character (F-key) shortcuts do
#[test]
fn accelerator_static_disabled_nested_submenu_and_fkey() {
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
        let disabled = MenuItem::item(
            "Disabled",
            Some(Shortcut::new(
                Modifiers::NONE.with_accelerator(true),
                Key::Character("d".to_string()),
            )),
            "u48.literal.crates.openapp-widget.tests.behav_4.behav_menu_tier12_edge_cases.rs:274",
            {
                let __u48_callback = Rc::new({
                    let fired = fired.clone();
                    move || fired.update(|n| *n += 100)
                });
                let event = openapp_signals::Event::new();
                event.listen(move |_| __u48_callback());
                event
            },
        )
        .enabled(false);
        let nested = MenuItem::submenu(MenuDef::new(
            "Deep",
            vec![{
                let __u48_label = "Refresh";
                let __u48_shortcut = Some(Shortcut::new(
                    Modifiers::NONE.with_accelerator(true),
                    Key::F5,
                ));
                let __u48_callback = {
                    let fired = fired.clone();
                    move || fired.update(|n| *n += 1)
                };
                let __u48_sink = openapp_signals::Event::new();
                __u48_sink.listen(move |_| __u48_callback());
                MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widget.tests.behav_4.behav_menu_tier12_edge_cases.rs:276", __u48_sink)
            }],
        ));
        let (mut app, seen) = probe_app_with_menu(file_menu(vec![disabled, nested]));

        // ⌘D on the statically-disabled item: not fired by the menu —
        // the chord PASSES THROUGH to the focused widget (the probe
        // records it; the probe itself returns Handled, so the return
        // value alone cannot discriminate).
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "d";
            let __w606_input_1 = true;
            let __w606_input_2 = false;
            let __w606_input_3 = false;
            let __w606_input_4 = false;
            let c: &str = __w606_input_0;
            let cmd: bool = __w606_input_1;
            let ctrl: bool = __w606_input_2;
            let alt: bool = __w606_input_3;
            let shift: bool = __w606_input_4;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(cmd)
                    .with_ctrl(ctrl)
                    .with_alt(alt)
                    .with_shift(shift)
                    // Match the native platform decoder: only its primary twin.
                    .with_accelerator(
                        if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
                            cmd
                        } else {
                            ctrl
                        },
                    ),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(fired.peek(), 0, "a disabled item must not fire");
        assert_eq!(
            *seen.borrow(),
            vec![Key::Character("d".to_string())],
            "the disabled item's chord must pass through to the focused widget"
        );

        // ⌘F5 inside a nested submenu fires.
        let ev = openapp_platform::input_recipe::KeyDown {
            key: Key::F5,
            modifiers: Modifiers::NONE.with_accelerator(true),
            repeat: false,
        }
        .build();
        let r = app.on_event(WindowId::MAIN, &ev);
        openapp_signals::SignalRuntime::flush();
        assert_eq!(r, EventResult::Handled);
        assert_eq!(fired.peek(), 1, "nested-submenu F-key shortcut must fire");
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=regression-suite; mechanism=role drain is FIFO; window roles are trace-no-ops in-canvas; a FocusGained on another window routes synthesis AWAY from MAIN
#[test]
fn role_drain_fifo_window_roles_and_focused_window_routing() {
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
        let (mut app, seen) = probe_app_with_menu(file_menu(vec![]));

        // FIFO: Copy then Paste drain in order.
        dispatch_menu_role(MenuRole::Copy);
        dispatch_menu_role(MenuRole::Paste);
        let _ = app.about_to_wait();
        assert_eq!(
            *seen.borrow(),
            vec![
                Key::Character("c".to_string()),
                Key::Character("v".to_string())
            ],
            "queued roles must drain FIFO"
        );
        seen.borrow_mut().clear();

        // Window roles never synthesize a keystroke in-canvas.
        dispatch_menu_role(MenuRole::Minimize);
        dispatch_menu_role(MenuRole::Zoom);
        dispatch_menu_role(MenuRole::CloseWindow);
        let _ = app.about_to_wait();
        assert!(
            seen.borrow().is_empty(),
            "window roles are trace-no-ops in-canvas (no WindowHandle surface yet)"
        );

        // Focus moves to a second window → the drain routes THERE
        // (i.e., away from MAIN — MAIN's probe must stay silent).
        let second = WindowId::from_raw(std::num::NonZeroU64::new(77).expect("nz"));
        app.on_event(second, &UiEvent::FocusGained);
        openapp_signals::SignalRuntime::flush();
        dispatch_menu_role(MenuRole::Copy);
        let _ = app.about_to_wait();
        assert!(
            seen.borrow().is_empty(),
            "after FocusGained on another window, role synthesis must not land on MAIN"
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=app-role-witness; mechanism=a queued MenuRole::Quit is drained by WidgetApp::about_to_wait into openapp_platform::request_quit() (the graceful-shutdown latch), NOT synthesized as a keystroke
#[test]
fn quit_role_drain_requests_graceful_quit_not_a_keystroke() {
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
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::app::quit"])
                .expect("reset after fixture teardown")
        };
        // A realistic File menu carrying the predefined Quit item; the
        // drain behavior is driven by the queued role, not the def.
        let (mut app, seen) =
            probe_app_with_menu(file_menu(vec![MenuItem::predefined(MenuRole::Quit)]));
        assert!(
            !openapp_platform::quit_requested(),
            "no quit requested before the drain"
        );

        // A File → Quit selection (native NSMenu item OR in-canvas
        // dropdown) converges on the shared predefined-role queue.
        dispatch_menu_role(MenuRole::Quit);
        let _ = app.about_to_wait();

        assert!(
            openapp_platform::quit_requested(),
            "draining a queued Quit role must request the framework's graceful quit"
        );
        assert!(
            seen.borrow().is_empty(),
            "Quit is an APP role — it must NOT synthesize a keystroke into the focused widget"
        );

        drop(app);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::app::quit"])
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=lifecycle-regression; mechanism=a second with_menu_bar call DISPOSES the first def's re-install effect (last-write-wins), and checked/nested-submenu signals re-fire the install like enabled_when
#[test]
fn reactive_effect_last_write_wins_and_checked_nested_tracking() {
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
        let sig_a = Signal::new(true);
        let sig_b = Signal::new(true);
        let def_a = file_menu(vec![MenuItem::item(
            "A",
            None,
            "u48.fixture.crates.openapp-widget.tests.behav_4.behav_menu_tier12_edge_cases.rs:419",
            openapp_signals::Event::new(),
        )
        .enabled_when(sig_a.clone())]);
        // def B nests its CHECKED signal inside a sub-submenu — the
        // touch walk must recurse to find it.
        let def_b = MenuDef::new(
            "Main",
            vec![MenuItem::submenu(MenuDef::new(
                "File",
                vec![MenuItem::submenu(MenuDef::new(
                    "Deep",
                    vec![MenuItem::item("B", None, "u48.fixture.crates.openapp-widget.tests.behav_4.behav_menu_tier12_edge_cases.rs:428", openapp_signals::Event::new()).checked(sig_b.clone())],
                ))],
            ))],
        );

        let app = WidgetApp::new_once(|| {
            WidgetApp::root(KeyProbe {
                seen: Rc::new(RefCell::new(Vec::new())),
            })
        })
        .with_menu_bar(def_a)
        .with_menu_bar(def_b);
        let mut app = app;

        // Writing def A's signal must NOT re-install: its effect was
        // replaced (dropped ⇒ disposed) by the second with_menu_bar.
        let before = registry::install_count_for_test();
        sig_a.set(false);
        let _ = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .flush_signals();
        assert_eq!(
            registry::install_count_for_test(),
            before,
            "the FIRST def's reactive effect must be disposed by the second with_menu_bar \
             (a leaked effect would re-install the stale def forever)"
        );

        // Writing def B's nested CHECKED signal re-fires the install.
        sig_b.set(false);
        let _ = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .flush_signals();
        assert!(
            registry::install_count_for_test() > before,
            "a checked signal nested two submenus deep must be tracked by the re-install effect"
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
