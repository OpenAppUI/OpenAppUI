//! RED-first default parent anchor and programmatic session ownership.
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::Sizable;
use openapp_widget::{Popup, PopupAnchor, PopupWhen, WidgetApp};
#[test]
fn directional_host_defaults_to_its_live_parent_bottom() {
    openapp_test_worker::on_main(|| {
        let open = Signal::new(true);
        let app =
            WidgetApp::new_once(|| {
                WidgetApp::root(
                    openapp_widgets::column()
                        .child(openapp_widgets::spacer().height(100.0))
                        .child(openapp_widgets::column().height(30.0).child(
                            PopupWhen::from_popup(open, || {
                                Popup::new(openapp_widgets::button("Parent anchored"))
                                    .anchor(PopupAnchor::below())
                            }),
                        )),
                )
            });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 400.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let host = rt.find(openapp_platform::query::Query::type_name("PopupWhen"));
        assert_eq!(host.len(), 1);
        let parents: Vec<_> = rt
            .find(openapp_platform::query::Query::type_name("Column"))
            .into_iter()
            .filter(|id| {
                rt.bounds_for_test_support()
                    .get(*id)
                    .is_some_and(|b| (b.size.height - 30.0).abs() < 0.01)
            })
            .collect();
        assert_eq!(parents.len(), 1, "one declared 30px owner");
        let parent = parents[0];
        let parent_bounds = rt.bounds_for_test_support().get(parent).unwrap();
        assert_eq!(
            parent_bounds.size.height, 30.0,
            "fixture is a nonzero owner above empty host"
        );
        let popup = rt.popup_stack_topmost_id().expect("one popup").widget_id();
        let rect = rt.bounds_for_test_support().get(popup).unwrap();
        assert!((rect.origin.y - parent_bounds.origin.y - parent_bounds.size.height).abs() < 1.0,
            "default directional target must be the live parent bottom: parent={parent_bounds:?}, popup={rect:?}");
    });
}
#[test]
fn programmatic_menu_open_takes_over_before_replacement_push() {
    openapp_test_worker::on_main(|| {
        let first = openapp_widgets::menu_button(openapp_platform_services::MenuDef::new(
            "First",
            vec![openapp_platform_services::MenuItem::item(
                "First item",
                None,
                "test.u46.first",
                openapp_signals::Event::new(),
            )],
        ));
        let second = openapp_widgets::menu_button(openapp_platform_services::MenuDef::new(
            "Second",
            vec![openapp_platform_services::MenuItem::item(
                "Second item",
                None,
                "test.u46.second",
                openapp_signals::Event::new(),
            )],
        ));
        let open_first = first.open_writer_for_test();
        let open_second = second.open_writer_for_test();
        let first_state = first.open_signal_for_test();
        let second_state = second.open_signal_for_test();
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(openapp_widgets::row().child(first).child(second))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..2 {
            h.tick();
        }
        open_first(true);
        for _ in 0..2 {
            h.tick();
        }
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
            1,
            "a programmatic owner Signal open must mount through PopupWhen"
        );
        open_second(true);
        for _ in 0..2 {
            h.tick();
        }
        assert!(
            !first_state.peek(),
            "prior chain is synchronously reset before replacement"
        );
        assert!(second_state.peek());
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
            1,
            "takeover must precede replacement push so it cannot dismiss the new popup"
        );
        open_second(false);
        for _ in 0..2 {
            h.tick();
        }
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
            0
        );
    });
}

// Added with the foundation API; included in the one combined AP#18 replay.
#[test]
fn within_rejects_a_closed_parent_and_closes_the_child_with_the_parent() {
    openapp_test_worker::on_main(|| {
        let parent_open = Signal::new(false);
        let child_open = Signal::new(true);
        let parent = PopupWhen::from_popup(parent_open.clone(), || {
            Popup::new(openapp_widgets::button("Parent"))
        });
        let child = PopupWhen::from_popup(child_open.clone(), || {
            Popup::new(openapp_widgets::button("Child"))
        })
        .within(&parent);
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(openapp_widgets::column().child(parent).child(child))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        assert!(
            !child_open.peek(),
            "closed parent rejects and resets child open"
        );
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
            0
        );
        parent_open.set(true);
        child_open.set(true);
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
            2
        );
        parent_open.set(false);
        for _ in 0..3 {
            h.tick();
        }
        assert!(!child_open.peek(), "parent close resets the child binding");
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
            0
        );
    });
}
#[derive(Clone, Copy, Debug)]
enum Owner {
    Dropdown,
    Date,
    Color,
    Menu,
}
impl Owner {
    fn name(self) -> &'static str {
        match self {
            Self::Dropdown => "Dropdown",
            Self::Date => "DatePicker",
            Self::Color => "ColorWell",
            Self::Menu => "MenuButton",
        }
    }
    fn directory(self) -> &'static str {
        match self {
            Self::Dropdown => "dropdown",
            Self::Date => "date",
            Self::Color => "color",
            Self::Menu => "menu",
        }
    }
}
fn owner_visuals(owner: Owner) {
    openapp_test_worker::on_main(move || {
        use openapp_geo::LayoutDirection;
        use openapp_platform::{Modifiers, MouseButton};
        for dark in [false, true] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let theme = if dark {
                    openapp_style::Theme::dark()
                } else {
                    openapp_style::Theme::light()
                };
                let mut app = WidgetApp::new_once(move || {
                    let root =
                        openapp_widgets::column().child(openapp_widgets::spacer().height(60.0));
                    match owner {
                        Owner::Dropdown => WidgetApp::root(
                            root.child(
                                openapp_widgets::dropdown(Signal::new(1u32))
                                    .option(1, "First")
                                    .option(2, "Second"),
                            ),
                        ),
                        Owner::Date => WidgetApp::root(
                            root.child(
                                openapp_widgets::date_picker(Signal::new(None))
                                    .placeholder("Choose date"),
                            ),
                        ),
                        Owner::Color => WidgetApp::root(root.child(openapp_widgets::color_well(
                            Signal::new(Some(openapp_style::Theme::light().primary)),
                        ))),
                        Owner::Menu => WidgetApp::root(root.child(openapp_widgets::menu_button(
                            openapp_platform_services::MenuDef::new(
                                "Actions",
                                vec![openapp_platform_services::MenuItem::item(
                                    "First",
                                    None,
                                    "test.u46.actions.first",
                                    openapp_signals::Event::new(),
                                )],
                            ),
                        ))),
                    }
                })
                .theme(Signal::new(theme));
                app.set_layout_direction(WindowId::MAIN, direction);
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 640.0,
                    height: 540.0,
                })
                .unpainted()
                .install(app);
                for _ in 0..2 {
                    h.tick();
                }
                let id = h
                    .app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .find(openapp_platform::query::Query::type_name(owner.name()));
                assert_eq!(id.len(), 1);
                let bounds = h
                    .app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .native_bounds_for_test(id[0])
                    .unwrap();
                let pos = openapp_geo::space::Point::new(
                    bounds.origin.x + bounds.size.width / 2.0,
                    bounds.origin.y + bounds.size.height / 2.0,
                );
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                for _ in 0..3 {
                    h.tick();
                }
                assert_eq!(
                    h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
                    1,
                    "{owner:?} real press mounts one popup"
                );
                let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/style-axes-evidence/u4-6a")
                    .join(format!(
                        "{}-{}-{}",
                        owner.directory(),
                        if dark { "dark" } else { "light" },
                        if direction == LayoutDirection::Ltr {
                            "ltr"
                        } else {
                            "rtl"
                        }
                    ));
                openapp_widgets_testkit::dump::dump_with_traces(&mut h, &dir, None)
                    .expect("real popup frame and publications");
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: openapp_platform::Key::Escape,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                for _ in 0..2 {
                    h.tick();
                }
                assert_eq!(
                    h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
                    0,
                    "Escape closes actual owner popup"
                );
            }
        }
    });
}
#[test]
fn dropdown_real_press_light_dark_ltr_rtl_and_escape() {
    owner_visuals(Owner::Dropdown);
}
#[test]
fn date_real_press_light_dark_ltr_rtl_and_escape() {
    owner_visuals(Owner::Date);
}
#[test]
fn color_real_press_light_dark_ltr_rtl_and_escape() {
    owner_visuals(Owner::Color);
}
#[test]
fn menu_real_press_light_dark_ltr_rtl_and_escape() {
    owner_visuals(Owner::Menu);
}
