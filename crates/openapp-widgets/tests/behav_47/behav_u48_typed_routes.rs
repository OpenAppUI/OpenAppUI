//! U4-8: a local keyed event and a registered gate across the drawn menu surfaces.
use openapp_geo::Size;
use openapp_platform::{headless::HeadlessHarness, query::Query, Key, Modifiers, Shortcut};
use openapp_platform_services::{register_action, ActionDef, ActionId, MenuDef, MenuItem};
use openapp_signals::{Event, Signal};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, menu_button, split_button};
use openapp_widgets_testkit::{on_main, MountSpec};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug)]
enum Surface {
    Bar,
    Button,
    Split,
}
fn exercise(surface: Surface) {
    on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let sink = Event::<ActionId>::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let recorded = seen.clone();
        let _subscription = sink.subscribe(move |id| recorded.borrow_mut().push(id.clone()));
        let gate = Signal::new(true);
        let id = ActionId::from(format!("test.u48.{surface:?}"));
        register_action(ActionDef::new(id.clone(), "Run keyed").enabled_when(gate.clone()))
            .listen(|_| panic!("local rows must use their event, not run the registry callback"));
        let row = MenuItem::item(
            "Run keyed",
            Some(Shortcut::new(
                Modifiers::ACCELERATOR,
                Key::Character("K".into()),
            )),
            id.clone(),
            sink,
        );
        let def = MenuDef::new("Actions", vec![row]);
        let app = match surface {
            Surface::Bar => WidgetApp::new_once(|| WidgetApp::root(column()))
                .with_menu_bar(MenuDef::new("", vec![MenuItem::submenu(def)])),
            Surface::Button => {
                WidgetApp::new_once(move || WidgetApp::root(column().child(menu_button(def))))
            }
            Surface::Split => WidgetApp::new_once(move || {
                WidgetApp::root(column().child(
                    split_button(Signal::new(false), def).menu_accessibility_label("Open actions"),
                ))
            }),
        };
        let mut h: HeadlessHarness<WidgetApp> = MountSpec::new(Size {
            width: 600.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            let _ = h.tick();
        }
        let open = |h: &mut HeadlessHarness<WidgetApp>| {
            h.click_label(if matches!(surface, Surface::Split) {
                "Open actions"
            } else {
                "Actions"
            });
            for _ in 0..3 {
                let _ = h.tick();
            }
            assert!(
                h.find(Query::label("Run keyed")).unique_ax().is_some(),
                "{surface:?} row must be mounted"
            );
        };
        let activate_bar = |h: &mut HeadlessHarness<WidgetApp>| {
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("K".into()),
                    modifiers: if cfg!(target_os = "macos") {
                        Modifiers::CMD
                    } else {
                        Modifiers::CTRL
                    },
                    repeat: false,
                }
                .build(),
            );
        };
        // The drawn registry bar currently exposes accelerators rather than AX header actions.
        if matches!(surface, Surface::Bar) {
            activate_bar(&mut h);
        } else {
            open(&mut h);
            assert_eq!(h.ax_press("Run keyed"), Ok(()));
        }
        for _ in 0..3 {
            let _ = h.tick();
        }
        assert_eq!(
            seen.borrow().as_slice(),
            [id],
            "{surface:?}: one selection must emit the exact identity once"
        );
        if !matches!(surface, Surface::Bar) {
            open(&mut h);
        }
        gate.set(false);
        for _ in 0..3 {
            let _ = h.tick();
        }
        if matches!(surface, Surface::Bar) {
            activate_bar(&mut h);
        } else {
            let _ = h.ax_press("Run keyed");
        }
        for _ in 0..3 {
            let _ = h.tick();
        }
        assert_eq!(
            seen.borrow().len(),
            1,
            "{surface:?}: registered gate must suppress a stale open row"
        );
    });
}
#[test]
fn u48_drawn_bar_fires_once_and_rechecks_the_registered_gate() {
    exercise(Surface::Bar);
}
#[test]
fn u48_menu_button_fires_once_and_rechecks_the_registered_gate() {
    exercise(Surface::Button);
}
#[test]
fn u48_split_button_fires_once_and_rechecks_the_registered_gate() {
    exercise(Surface::Split);
}

#[test]
fn u45_generic_capability_consumers_can_attach_and_observe_the_configured_host() {
    fn configure<T: openapp_widgets::WidgetContextMenu>(host: T) -> T::MenuHost {
        host.context_menu(|_, defaults| {
            Some(openapp_widgets::Menu::new(vec![
                defaults.item("Generic action", "test.generic.action")
            ]))
        })
    }
    fn observe<T: openapp_widgets::WidgetContextMenu>(host: &T) -> Event<ActionId> {
        host.context_menu_activated()
    }
    on_main(|| {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let recorded = seen.clone();
        let app = WidgetApp::new_once(move || {
            let host = configure(openapp_widgets::text("Generic host"));
            observe(&host).listen(move |id| recorded.borrow_mut().push(id.clone()));
            WidgetApp::root(column().child(host))
        });
        let mut h = MountSpec::new(Size {
            width: 600.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            let _ = h.tick();
        }
        let bounds = h
            .find(Query::label("Generic host"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        h.right_click_at(openapp_geo::Point::new(
            bounds.origin.x + 8.0,
            bounds.origin.y + 8.0,
        ));
        for _ in 0..3 {
            let _ = h.tick();
        }
        assert_eq!(h.ax_press("Generic action"), Ok(()));
        for _ in 0..3 {
            let _ = h.tick();
        }
        assert_eq!(
            seen.borrow().as_slice(),
            [ActionId::from("test.generic.action")]
        );
    });
}
