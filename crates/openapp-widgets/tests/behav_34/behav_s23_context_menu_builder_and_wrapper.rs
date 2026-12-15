//! Menu composition retains shortcuts, nested rows, host activation and right-click presentation.
use crate::live_context_menu;
use openapp_geo::Size;
use openapp_platform::{ContextMenuPolicy, Key, Modifiers, Shortcut, WindowId};
use openapp_platform_services::{set_context_menu_policy, MenuDef, MenuItem};
use openapp_widget::{EventResult, Popup, WidgetApp};
use openapp_widgets::{text, ActionId, Menu, WidgetContextMenu};
use openapp_widgets_testkit::{on_main, runtime_input, MountSpec};
use std::cell::RefCell;
use std::rc::Rc;
#[path = "../support/menu_on_a_runtime.rs"]
mod menu_on_a_runtime;
#[test]
fn builder_lowers_item_shortcut_separator_and_submenu_into_menu_rows() {
    on_main(|| {
        let accel = Shortcut::new(Modifiers::CMD, Key::Character("V".into()));
        let expected = accel.clone();
        let mut host =
            live_context_menu::LiveDefaults::with_rows("alpha", false, move |_, defaults| {
                let mut paste = defaults.item("Paste", "test.paste");
                let MenuItem::Action { shortcut, .. } = &mut paste else {
                    panic!("keyed row")
                };
                *shortcut = Some(accel.clone());
                Menu::new(vec![
                    defaults.item("Copy", "test.copy"),
                    paste,
                    MenuItem::separator(),
                    MenuItem::submenu(MenuDef::new(
                        "Share",
                        vec![
                            defaults.item("Email", "test.email"),
                            defaults.item("Message", "test.message"),
                        ],
                    )),
                ])
            });
        let body = host.open().1;
        let items = body.items();
        assert_eq!(items.len(), 4);
        let MenuItem::Action {
            label, shortcut, ..
        } = &items[0]
        else {
            panic!("plain row")
        };
        assert_eq!(label.peek(), "Copy");
        assert!(shortcut.is_none());
        let MenuItem::Action {
            label, shortcut, ..
        } = &items[1]
        else {
            panic!("shortcut row")
        };
        assert_eq!(label.peek(), "Paste");
        assert_eq!(shortcut, &Some(expected));
        assert!(matches!(items[2], MenuItem::Separator));
        let MenuItem::Submenu(def) = &items[3] else {
            panic!("submenu")
        };
        assert_eq!(def.label.peek(), "Share");
        assert_eq!(def.items.len(), 2);
        let labels: Vec<_> = def
            .items
            .iter()
            .map(|row| match row {
                MenuItem::Action { label, .. } => label.peek(),
                _ => panic!("nested keyed row"),
            })
            .collect();
        assert_eq!(labels, ["Email", "Message"]);
    });
}
#[test]
fn selecting_builder_item_row_fires_its_action() {
    on_main(|| {
        let (body, activated) =
            live_context_menu::keyed_menu(vec![("Go".into(), ActionId::from("test.go"))]);
        let fired = Rc::new(RefCell::new(Vec::new()));
        let capture = fired.clone();
        let _sub = activated.subscribe(move |id| capture.borrow_mut().push(id.clone()));
        let mut m = menu_on_a_runtime::MenuOnARuntime::mount_popup(3_4231, Popup::new(body));
        let at = m.row_center(0);
        assert_eq!(
            runtime_input::press(&mut m.rt, at).down,
            EventResult::Handled
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(&*fired.borrow(), &[ActionId::from("test.go")]);
    });
}
#[test]
fn wrapper_opens_menu_on_right_click_through_dispatcher() {
    on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut registry,
            openapp_platform_services::__test_resets(),
        )
        .unwrap();
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
        set_context_menu_policy(ContextMenuPolicy::InCanvas).unwrap();
        let app = WidgetApp::new(|| {
            WidgetApp::root(text("Right-click me").context_menu(|_, defaults| {
                Some(Menu::new(vec![
                    defaults.item("Copy", "test.copy"),
                    MenuItem::separator(),
                    MenuItem::submenu(MenuDef::new(
                        "Share",
                        vec![defaults.item("Email", "test.email")],
                    )),
                ]))
            }))
        });
        let mut h = MountSpec::new(Size {
            width: 300.0,
            height: 120.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
            0
        );
        h.right_click_at(openapp_geo::Point::new(40.0, 20.0));
        h.tick();
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
            1
        );
        drop(h);
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
    });
}
