//! Three-reference observer of actual menu, overflow, ellipsis and point-context frames.
use openapp::{MenuDef, MenuItem, Signal, Size, Theme, WidgetApp};
use openapp_platform::ContextMenuPolicy;
use openapp_test_worker::on_main;
use openapp_widget::{Accessible as _, Sizable as _};
use openapp_widgets::WidgetContextMenu as _;
use openapp_widgets_testkit::{dump, MountSpec};
#[test]
fn capture_remaining_popup_owner_frames() {
    on_main(|| {
        let output = std::env::var_os("OPENAPP_REFERENCE_OUTPUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("CARGO_TARGET_DIR")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(std::env::temp_dir)
                    .join("style-axes-evidence/heat2-a/u4-6b/frames")
            });
        struct Restore(openapp_test_worker::reset_registry::Registry);
        impl Drop for Restore {
            fn drop(&mut self) {
                self.0
                    .reset_selected(&["openapp_platform_services::context_menu::policy"])
                    .unwrap();
            }
        }
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut registry,
            openapp_platform_services::__test_resets(),
        )
        .unwrap();
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
        let _restore = Restore(registry);
        openapp_platform_services::set_context_menu_policy(ContextMenuPolicy::InCanvas).unwrap();
        for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            for direction in [
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::LayoutDirection::Rtl,
            ] {
                for owner in [
                    "cascade",
                    "toolbar",
                    "breadcrumb",
                    "context",
                    "menubar-tab",
                    "menubar-open",
                ] {
                    let app = WidgetApp::new(move || {
                        let body: Box<dyn openapp_widget::Widget> = match owner {
                            "menubar-tab" | "menubar-open" => {
                                Box::new(openapp::MenuBar::new(MenuDef::new(
                                    "Application",
                                    vec![MenuItem::submenu(MenuDef::new(
                                        "File",
                                        vec![MenuItem::disabled("Open document")],
                                    ))],
                                )))
                            }
                            "cascade" => Box::new(openapp::menu_button(MenuDef::new(
                                "Open",
                                vec![
                                    MenuItem::submenu(MenuDef::new(
                                        "Branch",
                                        vec![MenuItem::submenu(MenuDef::new(
                                            "Deep",
                                            vec![MenuItem::disabled("Leaf contents")],
                                        ))],
                                    )),
                                    MenuItem::disabled("Sibling"),
                                ],
                            ))),
                            "toolbar" => {
                                let mut bar = openapp::toolbar().width(160.0);
                                for label in ["A", "B", "C", "D", "E", "F", "G"] {
                                    bar = bar.child_with_popup_builder(
                                        openapp::button(label)
                                            .variant(openapp::ButtonVariant::Toolbar),
                                        move || {
                                            Box::new(
                                                openapp::button(label)
                                                    .variant(openapp::ButtonVariant::Toolbar),
                                            )
                                        },
                                    );
                                }
                                Box::new(bar)
                            }
                            "breadcrumb" => Box::new(
                                openapp::breadcrumb(
                                    Signal::new(vec![
                                        "Home".to_string(),
                                        "One".into(),
                                        "Two".into(),
                                        "Parent".into(),
                                        "Current".into(),
                                    ]),
                                    |part| part.clone(),
                                )
                                .collapse_threshold(2)
                                .accessibility_label("Path"),
                            ),
                            _ => Box::new(openapp::button("Context target").context_menu(
                                |_, defaults| {
                                    Some(openapp::Menu::new(vec![
                                        defaults.item("Context row", "u46.visual.row"),
                                        MenuItem::disabled("Unavailable"),
                                    ]))
                                },
                            )),
                        };
                        WidgetApp::root(openapp::column().child(openapp::row().child(body)))
                    })
                    .theme(Signal::new(theme.clone()));
                    let mut h = MountSpec::new(Size {
                        width: 640.0,
                        height: 360.0,
                    })
                    .unpainted()
                    .window_config(openapp::WindowConfig::default().layout_direction(direction))
                    .install(app);
                    h.tick_until_idle();
                    match owner {
                        "menubar-tab" => {
                            h.press_key(openapp_platform::Key::Tab);
                            h.tick_until_idle();
                        }
                        "menubar-open" => {
                            h.ax_press("File").unwrap();
                            h.tick_until_idle();
                        }
                        "cascade" => {
                            for label in ["Open", "Branch", "Deep"] {
                                h.ax_press(label).unwrap();
                                h.tick_until_idle();
                            }
                        }
                        "toolbar" => {
                            h.ax_press("More").unwrap();
                            h.tick_until_idle();
                        }
                        "breadcrumb" => {
                            h.ax_press("…").unwrap();
                            h.tick_until_idle();
                        }
                        _ => {
                            let hit = h
                                .find(openapp_platform::query::Query::label("Context target"))
                                .unique_ax()
                                .unwrap();
                            let bounds = hit.bounds.unwrap();
                            h.right_click_at(openapp_geo::Point::new(
                                bounds.origin.x + bounds.size.width * 0.5,
                                bounds.origin.y + bounds.size.height * 0.5,
                            ));
                            h.tick_until_idle();
                        }
                    }
                    assert_eq!(
                        h.open_popup_count(),
                        if owner == "cascade" {
                            3
                        } else if owner == "menubar-tab" {
                            0
                        } else {
                            1
                        }
                    );
                    dump::dump_with_traces(
                        &mut h,
                        &output.join(format!("{owner}-{mode}-{direction:?}")),
                        None,
                    )
                    .unwrap();
                }
            }
        }
    });
}
