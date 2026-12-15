//! Windows-port Wave 2 (svc-07): a predefined WINDOW role's chord fires the
//! role from the in-canvas accelerator pre-pass (the way a native bar's key
//! equivalent would), and the umbrella's role drain turns the window roles
//! into platform window requests instead of `menu::role::unhandled`. Edit
//! roles keep flowing to the focused widget.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 2, svc-07).

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::window::{
    drain_close_queue_for_test_support, take_pending_window_ops_for_test_support,
};
use openapp_platform::{App, EventResult, Key, Modifiers, UiEvent, WindowId, WindowOp};
use openapp_platform_services::{
    dispatch_menu_role, standard_menu_bar, take_pending_menu_roles, MenuRole,
};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp, WidgetHandle};

use openapp_test_worker::on_main;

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

fn probe_app() -> (WidgetApp, Rc<RefCell<Vec<Key>>>) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let probe = || {
        WidgetApp::root(KeyProbe {
            seen: Rc::clone(&seen),
        })
    };
    let mut app = WidgetApp::new_once(probe).with_menu_bar(standard_menu_bar().build());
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

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=behavioral-witness; mechanism=svc-07 — the standard bar's Predefined(CloseWindow) row fires CloseWindow from the host accelerator chord via the in-canvas pre-pass; an edit-role chord passes through to the focused widget
#[test]
fn close_window_chord_dispatches_the_role_and_edit_chords_pass_through() {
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
        let _ = take_pending_menu_roles();
        let (mut app, seen) = probe_app();

        let r = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "w";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(cfg!(target_os = "macos"))
                    .with_ctrl(!cfg!(target_os = "macos"))
                    .with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert_eq!(r, EventResult::Handled, "the CloseWindow chord is consumed");
        assert_eq!(
            take_pending_menu_roles(),
            vec![MenuRole::CloseWindow],
            "the chord dispatches the Predefined role (was: skipped, unhandled)"
        );
        assert!(
            seen.borrow().is_empty(),
            "a consumed window-role chord never reaches the widget"
        );

        // Edit roles stay the widget's business: ⌘C / Ctrl+C is NOT intercepted.
        let _ = app.on_event(WindowId::MAIN, &{
            let __w606_input_0 = "c";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(cfg!(target_os = "macos"))
                    .with_ctrl(!cfg!(target_os = "macos"))
                    .with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            take_pending_menu_roles().is_empty(),
            "an edit-role chord must not dispatch a role"
        );
        assert_eq!(
            seen.borrow().as_slice(),
            &[Key::Character("c".into())],
            "the edit chord flows to the focused widget"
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

// SEAM-TEST-TAXONOMY: cell=linux-menu; kind=behavioral-witness; mechanism=standard-bar Ctrl+Q enters the existing Quit role drain
#[cfg(not(target_os = "macos"))]
#[test]
fn standard_quit_chord_dispatches_the_quit_role() {
    on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owner");
        registry
            .reset_selected(&["openapp_platform_services::menu::registry"])
            .expect("cold menu registry");
        let _ = take_pending_menu_roles();
        let (mut app, seen) = probe_app();
        assert_eq!(
            app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("q".into()),
                    modifiers: Modifiers::NONE.with_ctrl(true).with_accelerator(true),
                    repeat: false,
                }
                .build()
            ),
            EventResult::Handled
        );
        assert_eq!(take_pending_menu_roles(), vec![MenuRole::Quit]);
        assert!(seen.borrow().is_empty());
        drop(app);
        registry
            .reset_selected(&["openapp_platform_services::menu::registry"])
            .expect("reset after teardown");
    });
}

// SEAM-TEST-TAXONOMY: cell=D5×L4; kind=behavioral-witness; mechanism=svc-07 — the role drain maps Minimize/Zoom to platform WindowOps and CloseWindow to a close request on the menu-focused window
#[test]
fn window_roles_drain_into_platform_window_requests() {
    on_main(|| {
        let _ = take_pending_window_ops_for_test_support();
        let _ = drain_close_queue_for_test_support();
        let (mut app, _seen) = probe_app();

        dispatch_menu_role(MenuRole::Minimize);
        dispatch_menu_role(MenuRole::Zoom);
        let _ = app.about_to_wait();
        assert_eq!(
            take_pending_window_ops_for_test_support(),
            vec![
                (WindowId::MAIN, WindowOp::Minimize),
                (WindowId::MAIN, WindowOp::ToggleZoom)
            ],
            "Minimize / Zoom become window ops on the menu-focused window"
        );

        dispatch_menu_role(MenuRole::CloseWindow);
        let _ = app.about_to_wait();
        assert_eq!(
            drain_close_queue_for_test_support(),
            vec![WindowId::MAIN],
            "CloseWindow becomes a close request on the menu-focused window"
        );
    });
}
