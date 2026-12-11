//! U4-1 b: the painted application menu strip is an ordinary mounted input tree.
use openapp::{MenuDef, MenuItem, Signal, Size, Theme, WidgetApp};
use openapp_geo::{
    space::{Committed, Point},
    LayoutDirection,
};
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, UiEvent, WindowId};
use openapp_platform_services::menu::registry;
use openapp_test_worker::on_main;
use openapp_widgets_testkit::MountSpec;
use std::{cell::Cell, rc::Rc};
const VIEW: Size = Size {
    width: 360.0,
    height: 160.0,
};
struct Body(Rc<Cell<u32>>);
impl openapp::Renderable for Body {
    fn paint(&self, _: &mut openapp::PaintCtx<'_>, _: openapp_geo::space::Rect<Committed>) {}
}
impl openapp::Widget for Body {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(
        &self,
        _: &mut openapp::EventCtx<'_>,
        event: &UiEvent<Committed>,
    ) -> openapp::EventResult {
        if matches!(event, UiEvent::MouseDown { .. }) {
            self.0.set(self.0.get() + 1);
        }
        openapp::EventResult::Ignored
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
}
fn app(theme: Theme) -> (HeadlessHarness<WidgetApp>, Rc<Cell<u32>>) {
    app_in(theme, LayoutDirection::Auto)
}
/// api-deref-removal: the window opens with its direction (its config).
fn app_in(theme: Theme, direction: LayoutDirection) -> (HeadlessHarness<WidgetApp>, Rc<Cell<u32>>) {
    let presses = Rc::new(Cell::new(0));
    let body = presses.clone();
    let def = MenuDef::new(
        "Application",
        vec![
            MenuItem::submenu(MenuDef::new(
                "&File",
                vec![MenuItem::disabled("File contents")],
            )),
            MenuItem::disabled("Unavailable"),
            MenuItem::submenu(MenuDef::new(
                "&Edit",
                vec![MenuItem::disabled("Edit contents")],
            )),
        ],
    );
    let app = WidgetApp::new_once(move || WidgetApp::root(Body(body)))
        .theme(Signal::new(theme))
        .with_menu_bar(def);
    (
        MountSpec::new(VIEW)
            .unpainted()
            .window_config(openapp::WindowConfig::default().layout_direction(direction))
            .install(app),
        presses,
    )
}
fn point(h: &HeadlessHarness<WidgetApp>, label: &str) -> Point {
    let hit = h
        .find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .unwrap_or_else(|| panic!("missing mounted AX title {label}"));
    let bounds = hit.bounds.expect("mounted title has committed AX bounds");
    Point::new(
        bounds.origin.x + bounds.size.width * 0.5,
        bounds.origin.y + bounds.size.height * 0.5,
    )
}
fn escape(h: &mut HeadlessHarness<WidgetApp>) {
    {
        let u4_key = Key::Escape;
        let u4_modifiers = Modifiers::NONE;
        let u4_input = &mut *h;
        u4_input.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: u4_key,
                modifiers: u4_modifiers,
                repeat: false,
            }
            .build(),
        );
    };
    h.tick_until_idle();
}
#[test]
fn titles_have_real_bounds_and_open_before_the_first_paint_on_every_host() {
    on_main(|| {
        for theme in [Theme::light(), Theme::dark()] {
            for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let (mut h, presses) = app_in(theme.clone(), dir);
                h.app_mut()
                    .inner_mut()
                    .runtime_mut(WindowId::MAIN)
                    .unwrap()
                    .layout(VIEW);
                let ids = h
                    .app()
                    .inner()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .find(openapp_platform::query::Query::type_name("MenuBarLabel"));
                assert_eq!(
                    ids.len(),
                    3,
                    "every visible title is an arena recipient, including disabled titles"
                );
                let file = point(&h, "File");
                let edit = point(&h, "Edit");
                assert_eq!(
                    file.x < edit.x,
                    dir == LayoutDirection::Ltr,
                    "paint and hit order follow the window"
                );
                {
                    let u4_point = file;
                    let u4_input = &mut h;
                    u4_input.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown::new(u4_point).build(),
                    );
                    u4_input.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp::new(u4_point).build(),
                    );
                };
                h.tick_until_idle();
                assert_eq!(
                    h.open_popup_count(),
                    1,
                    "first layout is enough: input must not depend on paint-filled geometry"
                );
                assert!(h
                    .find(openapp_platform::query::Query::label("File contents"))
                    .unique_ax()
                    .is_some());
                assert_eq!(presses.get(), 0);
                registry::clear_menu_bar(WindowId::MAIN);
                h.tick_until_idle();
                assert_eq!(
                    h.open_popup_count(),
                    0,
                    "retiring chrome also ends its owned chain"
                );
                assert!(h
                    .find(openapp_platform::query::Query::label("File"))
                    .unique_ax()
                    .is_none());
                {
                    let u4_point = file;
                    let u4_input = &mut h;
                    u4_input.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown::new(u4_point).build(),
                    );
                    u4_input.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp::new(u4_point).build(),
                    );
                };
                h.tick();
                assert_eq!(
                    presses.get(),
                    1,
                    "the same point reaches the user tree after the strip is cleared"
                );
            }
        }
    });
}
#[test]
fn mounted_sibling_press_and_hover_take_over_one_session_without_click_leaks() {
    on_main(|| {
        let (mut h, presses) = app(Theme::light());
        h.tick_until_idle();
        let file = point(&h, "File");
        let edit = point(&h, "Edit");
        {
            let u4_point = file;
            let u4_input = &mut h;
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseDown::new(u4_point).build());
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseUp::new(u4_point).build());
        };
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 1);
        {
            let u4_point = edit;
            let u4_input = &mut h;
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseDown::new(u4_point).build());
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseUp::new(u4_point).build());
        };
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 1);
        assert!(h
            .find(openapp_platform::query::Query::label("Edit contents"))
            .unique_ax()
            .is_some());
        assert!(h
            .find(openapp_platform::query::Query::label("File contents"))
            .unique_ax()
            .is_none());
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: file,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 1);
        assert!(h
            .find(openapp_platform::query::Query::label("File contents"))
            .unique_ax()
            .is_some());
        let outside = Point::new(VIEW.width - 1.0, VIEW.height - 1.0);
        {
            let u4_point = outside;
            let u4_input = &mut h;
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseDown::new(u4_point).build());
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseUp::new(u4_point).build());
        };
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 0);
        assert_eq!(presses.get(), 0);
        {
            let u4_point = outside;
            let u4_input = &mut h;
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseDown::new(u4_point).build());
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseUp::new(u4_point).build());
        };
        h.tick();
        assert_eq!(presses.get(), 1);
    });
}
#[test]
fn accessibility_opens_and_collapses_the_actual_title() {
    on_main(|| {
        let (mut h, _) = app(Theme::light());
        h.tick_until_idle();
        h.ax_press("File")
            .expect("ordinary AX Press reaches the mounted title");
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 1);
        struct Backend;
        impl openapp_widget::AdapterBackendSeal for Backend {}
        impl openapp_widget::adapter_handle::AdapterBackend for Backend {
            fn update_if_active(&self, _: openapp_widget::AxTreeUpdate) {}
        }
        let router = std::sync::Arc::new(openapp_widget::register_action_handler(|_| {}));
        let rt = h.app_mut().inner_mut().runtime_mut(WindowId::MAIN).unwrap();
        rt.set_adapter_handle(openapp_widget::adapter_handle::AdapterHandle::new(
            Box::new(Backend),
            router.clone(),
        ));
        let tree = rt.publish_full_ax_tree().into_accesskit();
        let (target, node) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("File"))
            .unwrap();
        assert!(node.supports_action(accesskit::Action::Collapse));
        router.at_thread_send(accesskit::ActionRequest {
            action: accesskit::Action::Collapse,
            target_tree: tree.tree_id,
            target_node: *target,
            data: None,
        });
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 0);
        h.ax_press("Edit").unwrap();
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 1);
        escape(&mut h);
    });
}
#[test]
fn native_host_access_key_then_arrows_open_the_selected_title() {
    on_main(|| {
        let (mut h, _) = app(Theme::light());
        h.tick_until_idle();
        let (access, mods) = if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
            (Key::F2, Modifiers::CTRL)
        } else {
            (Key::F10, Modifiers::NONE)
        };
        {
            let u4_key = access;
            let u4_modifiers = mods;
            let u4_input = &mut h;
            u4_input.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: u4_key,
                    modifiers: u4_modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let u4_key = Key::ArrowRight;
            let u4_modifiers = Modifiers::NONE;
            let u4_input = &mut h;
            u4_input.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: u4_key,
                    modifiers: u4_modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let u4_key = Key::ArrowDown;
            let u4_modifiers = Modifiers::NONE;
            let u4_input = &mut h;
            u4_input.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: u4_key,
                    modifiers: u4_modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 1);
        assert!(h
            .find(openapp_platform::query::Query::label("Edit contents"))
            .unique_ax()
            .is_some());
        escape(&mut h);
    });
}
fn old_input_doors(source: &str) -> Vec<&'static str> {
    let lexed = xtask::walk::lex(source).expect("source-presence input must lex");
    let code = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    [
        "static BARS:",
        "static FACTORY:",
        "menu_access::record_label(",
        "menu_access::dispatch(",
        "menu_access::install_factory(",
    ]
    .into_iter()
    .filter(|needle| code.contains(needle))
    .collect()
}
#[test]
fn the_paint_side_table_and_global_submenu_factory_are_retired() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let mut hits = Vec::new();
    for file in [
        "openapp-widget/src/menu_access.rs",
        "openapp-widget/src/runtime.rs",
        "openapp-widgets/src/menu_bar.rs",
    ] {
        if let Ok(source) = std::fs::read_to_string(crates.join(file)) {
            for needle in old_input_doors(&source) {
                hits.push(format!("{file}: {needle}"));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "retired drawn-menu input doors still ship:\n{}",
        hits.join("\n")
    );
}
#[test]
fn input_source_detector_controls() {
    assert!(old_input_doors("// static BARS: old\n//! menu_access::dispatch(").is_empty());
    assert_eq!(
        old_input_doors("static BARS: X;\nmenu_access::dispatch(window,event);"),
        vec!["static BARS:", "menu_access::dispatch("]
    );
}

#[test]
fn replacing_the_registered_definition_reflows_and_rebinds_real_titles() {
    on_main(|| {
        let (mut h, _) = app(Theme::light());
        h.tick_until_idle();
        let original = h
            .find(openapp_platform::query::Query::label("File"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        registry::register_menu_bar(
            WindowId::MAIN,
            MenuDef::new(
                "Application",
                vec![
                    MenuItem::submenu(MenuDef::new(
                        "A substantially longer title",
                        vec![MenuItem::disabled("Replacement contents")],
                    )),
                    MenuItem::disabled("Unavailable"),
                    MenuItem::submenu(MenuDef::new(
                        "&Edit",
                        vec![MenuItem::disabled("Edit contents")],
                    )),
                ],
            ),
        );
        h.tick_until_idle();
        let hit = h
            .find(openapp_platform::query::Query::label(
                "A substantially longer title",
            ))
            .unique_ax()
            .unwrap();
        assert!(
            hit.bounds.unwrap().size.width > original.size.width,
            "registration replacement invalidates committed title geometry"
        );
        let title = point(&h, "A substantially longer title");
        {
            let u4_point = title;
            let u4_input = &mut h;
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseDown::new(u4_point).build());
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseUp::new(u4_point).build());
        };
        h.tick_until_idle();
        assert!(h
            .find(openapp_platform::query::Query::label(
                "Replacement contents"
            ))
            .unique_ax()
            .is_some());
        escape(&mut h);
        registry::register_menu_bar(
            WindowId::MAIN,
            MenuDef::new(
                "Application",
                vec![MenuItem::submenu(MenuDef::new(
                    "Added title",
                    vec![MenuItem::disabled("Added contents")],
                ))],
            ),
        );
        h.tick_until_idle();
        assert_eq!(
            h.app()
                .inner()
                .runtime(WindowId::MAIN)
                .unwrap()
                .find(openapp_platform::query::Query::type_name("MenuBarLabel"))
                .len(),
            1
        );
        assert!(h
            .find(openapp_platform::query::Query::label("Edit"))
            .unique_ax()
            .is_none());
        h.ax_press("Added title").unwrap();
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 1);
        assert!(h
            .find(openapp_platform::query::Query::label("Added contents"))
            .unique_ax()
            .is_some());
        escape(&mut h);
    });
}
#[test]
fn explicit_captured_menu_bar_uses_the_same_mounted_pointer_and_ax_path() {
    on_main(|| {
        registry::clear_menu_bar(WindowId::MAIN);
        let def = MenuDef::new(
            "Captured bar",
            vec![MenuItem::submenu(MenuDef::new(
                "Captured title",
                vec![MenuItem::disabled("Captured contents")],
            ))],
        );
        let app = WidgetApp::new_once(move || WidgetApp::root(openapp::MenuBar::new(def)));
        let mut h = MountSpec::new(VIEW).install(app);
        let title = point(&h, "Captured title");
        {
            let u4_point = title;
            let u4_input = &mut h;
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseDown::new(u4_point).build());
            u4_input
                .dispatch_event(&openapp_platform::input_recipe::MouseUp::new(u4_point).build());
        };
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 1);
        assert!(h
            .find(openapp_platform::query::Query::label("Captured contents"))
            .unique_ax()
            .is_some());
        escape(&mut h);
        h.ax_press("Captured title").unwrap();
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 1);
        escape(&mut h);
    });
}
#[test]
fn menu_mode_and_host_modifiers_preserve_the_previous_editor() {
    on_main(|| {
        let capture = Rc::new(std::cell::RefCell::new(None));
        let output = capture.clone();
        let app = WidgetApp::new_once(move || {
            let builder = openapp::text_field(openapp_text::EditHistory::new(
                openapp_text::GapBuffer::from("body"),
            ))
            .auto_focus(true);
            *output.borrow_mut() = Some(builder.handle());
            WidgetApp::root(builder.build())
        })
        .with_menu_bar(MenuDef::new(
            "Application",
            vec![MenuItem::submenu(MenuDef::new(
                "&Menu",
                vec![MenuItem::disabled("Menu contents")],
            ))],
        ));
        let mut h = MountSpec::new(VIEW).install(app);
        let handle = capture.borrow().clone().unwrap();
        let focused = h.focused_widget();
        assert!(focused.is_some());
        // Ctrl+Alt+F is the default Windows Find/Replace shortcut. Use the
        // actual unreserved Menu mnemonic so this probes menu modifier routing.
        {
            let u4_key = Key::Character("m".into());
            let u4_modifiers = Modifiers::CTRL | Modifiers::ALT;
            let u4_input = &mut h;
            u4_input.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: u4_key,
                    modifiers: u4_modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        h.dispatch_event(&openapp_platform::input_recipe::TextInput::new("ø".into()).build());
        h.tick_until_idle();
        assert_eq!(
            h.open_popup_count(),
            0,
            "AltGr is text entry, never a menu mnemonic"
        );
        assert!(handle.text_signal().peek().with(|text| text.contains('ø')));
        if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
            {
                let u4_key = Key::Alt;
                let u4_modifiers = Modifiers::ALT;
                let u4_input = &mut h;
                u4_input.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: u4_key,
                        modifiers: u4_modifiers,
                        repeat: false,
                    }
                    .build(),
                );
            };
            {
                let u4_key = Key::Character("m".into());
                let u4_modifiers = Modifiers::ALT;
                let u4_input = &mut h;
                u4_input.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: u4_key,
                        modifiers: u4_modifiers,
                        repeat: false,
                    }
                    .build(),
                );
            };
            h.dispatch_event(&openapp_platform::input_recipe::TextInput::new("ƒ".into()).build());
            h.tick_until_idle();
            assert_eq!(h.open_popup_count(), 0, "Option remains a text modifier");
            assert!(handle.text_signal().peek().with(|text| text.contains('ƒ')));
        }
        let before = handle.text_signal().peek().snapshot();
        let (access, mods) = if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
            (Key::F2, Modifiers::CTRL)
        } else {
            (Key::F10, Modifiers::NONE)
        };
        {
            let u4_key = access;
            let u4_modifiers = mods;
            let u4_input = &mut h;
            u4_input.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: u4_key,
                    modifiers: u4_modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let u4_key = Key::Character("z".into());
            let u4_modifiers = Modifiers::NONE;
            let u4_input = &mut h;
            u4_input.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: u4_key,
                    modifiers: u4_modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        h.dispatch_event(&openapp_platform::input_recipe::TextInput::new("z".into()).build());
        h.tick_until_idle();
        assert_eq!(
            handle.text_signal().peek().snapshot(),
            before,
            "menu mode must not edit the prior control"
        );
        escape(&mut h);
        assert_eq!(h.focused_widget(), focused);
        h.dispatch_event(&openapp_platform::input_recipe::TextInput::new("q".into()).build());
        h.tick_until_idle();
        assert!(handle.text_signal().peek().with(|text| text.contains('q')));
        if openapp_geo::Platform::current() != openapp_geo::Platform::MacOs {
            {
                let u4_key = Key::Character("m".into());
                let u4_modifiers = Modifiers::ALT;
                let u4_input = &mut h;
                u4_input.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: u4_key,
                        modifiers: u4_modifiers,
                        repeat: false,
                    }
                    .build(),
                );
            };
            h.tick_until_idle();
            assert_eq!(
                h.open_popup_count(),
                1,
                "the corresponding plain Alt mnemonic still opens its actual menu"
            );
            assert!(h
                .find(openapp_platform::query::Query::label("Menu contents"))
                .unique_ax()
                .is_some());
            escape(&mut h);
        }
    });
}
#[test]
fn keyboard_selection_moves_the_painted_and_accessible_title_together() {
    on_main(|| {
        for theme in [Theme::light(), Theme::dark()] {
            let (mut h, _) = app(theme);
            h.tick_until_idle();
            let (access, mods) = if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs
            {
                (Key::F2, Modifiers::CTRL)
            } else {
                (Key::F10, Modifiers::NONE)
            };
            {
                let u4_key = access;
                let u4_modifiers = mods;
                let u4_input = &mut h;
                u4_input.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: u4_key,
                        modifiers: u4_modifiers,
                        repeat: false,
                    }
                    .build(),
                );
            };
            h.tick_until_idle();
            let file = h
                .find(openapp_platform::query::Query::label("File"))
                .unique_ax()
                .unwrap();
            assert!(
                file.node.state.selected,
                "the title owned by menu navigation must be announced as selected"
            );
            let rect = file.bounds.unwrap();
            let probe =
                Point::<openapp_geo::space::Window>::new(rect.origin.x + 1.0, rect.origin.y + 1.0);
            let selected = h.pixel_at_logical(probe.x, probe.y);
            {
                let u4_key = Key::ArrowRight;
                let u4_modifiers = Modifiers::NONE;
                let u4_input = &mut h;
                u4_input.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: u4_key,
                        modifiers: u4_modifiers,
                        repeat: false,
                    }
                    .build(),
                );
            };
            h.tick_until_idle();
            assert!(
                !h.find(openapp_platform::query::Query::label("File"))
                    .unique_ax()
                    .unwrap()
                    .node
                    .state
                    .selected
            );
            assert!(
                h.find(openapp_platform::query::Query::label("Edit"))
                    .unique_ax()
                    .unwrap()
                    .node
                    .state
                    .selected
            );
            assert_ne!(
                h.pixel_at_logical(probe.x, probe.y),
                selected,
                "the visible selection moves with the keyboard, not just an invisible index"
            );
            escape(&mut h);
        }
    });
}
#[test]
fn each_mounted_title_paints_its_own_glyphs() {
    on_main(|| {
        let trace = openapp_trace::TestSubscriber::install();
        let (mut h, _) = app(Theme::light());
        h.tick_until_idle();
        let ids = h
            .app()
            .inner()
            .runtime(WindowId::MAIN)
            .unwrap()
            .find(openapp_platform::query::Query::type_name("MenuBarLabel"));
        assert_eq!(ids.len(), 3);
        let records = trace.subscriber().records();
        for id in ids {
            assert!(records.iter().any(|record| record.name=="widget::paint"
            && record.fields.iter().any(|(key,value)|key=="widget_id" && *value==openapp_trace::OwnedFieldValue::U64(id.raw().get()))
            && record.fields.iter().any(|(key,value)|key=="glyph_count" && matches!(value,openapp_trace::OwnedFieldValue::U64(count) if *count>0))),
            "title {id:?} must paint through its own mounted recipient, rather than borrowing its parent's ink");
        }
    });
}
#[test]
fn a_disabled_title_uses_the_same_runtime_opacity_as_other_controls() {
    on_main(|| {
        for theme in [Theme::light(), Theme::dark()] {
            let app = WidgetApp::new_once(|| WidgetApp::root(openapp::text("Document")))
                .theme(Signal::new(theme))
                .with_menu_bar(MenuDef::new(
                    "Application",
                    vec![
                        MenuItem::item(
                            "Echo",
                            None,
                            "u41b.fixture.enabled",
                            openapp_signals::Event::new(),
                        ),
                        MenuItem::disabled("Echo"),
                    ],
                ));
            let mut h = MountSpec::new(VIEW).install(app);
            let labels = h
                .find(openapp_platform::query::Query::label("Echo"))
                .into_ax();
            assert_eq!(labels.len(), 2);
            let mut contrast = Vec::new();
            for label in labels {
                let rect = label.bounds.unwrap();
                let ground = h.pixel_at_logical(rect.origin.x + 1.0, rect.origin.y + 1.0);
                let mut peak = 0;
                for y in 2..(rect.size.height as u32).saturating_sub(2) {
                    for x in 0..rect.size.width as u32 {
                        let pixel =
                            h.pixel_at_logical(rect.origin.x + x as f32, rect.origin.y + y as f32);
                        peak =
                            peak.max((0..3).map(|c| pixel[c].abs_diff(ground[c])).max().unwrap());
                    }
                }
                contrast.push((label.node.state.disabled, peak));
            }
            let enabled = contrast.iter().find(|(disabled, _)| !*disabled).unwrap().1;
            let disabled = contrast.iter().find(|(disabled, _)| *disabled).unwrap().1;
            assert!(disabled>0 && disabled<enabled,"actual disabled-title ink must be dimmer than its identical enabled peer: {contrast:?}");
        }
    });
}

#[test]
fn installing_a_menu_in_an_idle_window_wakes_its_first_mounted_frame() {
    on_main(|| {
        use openapp_platform::App;
        registry::clear_menu_bar(WindowId::MAIN);
        let app = WidgetApp::new_once(|| WidgetApp::root(openapp::text("Idle body")));
        let mut h = MountSpec::new(VIEW).install(app);
        h.tick_until_idle();
        assert!(
            !h.app().window_needs_redraw(WindowId::MAIN),
            "precondition: the receiving window is idle"
        );
        registry::register_menu_bar(
            WindowId::MAIN,
            MenuDef::new(
                "Application",
                vec![MenuItem::submenu(MenuDef::new(
                    "Late title",
                    vec![MenuItem::disabled("Late contents")],
                ))],
            ),
        );
        assert!(
            h.app().window_needs_redraw(WindowId::MAIN),
            "first registration must wake an idle window before it has any title subscribers"
        );
        h.tick_until_idle();
        assert!(h
            .find(openapp_platform::query::Query::label("Late title"))
            .unique_ax()
            .is_some());
        registry::clear_menu_bar(WindowId::MAIN);
        assert!(
            h.app().window_needs_redraw(WindowId::MAIN),
            "clearing the live root wakes its retirement"
        );
        h.tick_until_idle();
        assert!(h
            .find(openapp_platform::query::Query::label("Late title"))
            .unique_ax()
            .is_none());
    });
}

#[test]
fn menu_title_anchor_reach_tracks_the_receiving_theme_without_a_frame_lag() {
    on_main(|| {
        use openapp_platform::App as _;
        for base in [Theme::light(), Theme::dark()] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let theme = Signal::new(base.clone());
                let source = theme.clone();
                let app = WidgetApp::new_once(|| {
                    WidgetApp::root(openapp::MenuBar::new(MenuDef::new(
                        "Application",
                        vec![MenuItem::submenu(MenuDef::new(
                            "File",
                            vec![MenuItem::disabled("Contents")],
                        ))],
                    )))
                })
                .theme(source);
                let mut h = MountSpec::new(VIEW)
                    .unpainted()
                    .window_config(openapp::WindowConfig::default().layout_direction(direction))
                    .install(app);
                h.app_mut()
                    .inner_mut()
                    .runtime_mut(WindowId::MAIN)
                    .unwrap()
                    .layout(VIEW);
                h.ax_press("File").unwrap();
                for offset in [base.focus_ring.offset, 14.0, 1.0] {
                    let mut next = base.clone();
                    next.focus_ring.offset = offset;
                    let expected = openapp_style::defaults::focus_outline(&next)
                        .resolve(&next)
                        .reach()
                        .bottom;
                    theme.set(next);
                    let _ = h.app_mut().about_to_wait();
                    let _ = h.tick();
                    let rt = h.app().inner().runtime(WindowId::MAIN).unwrap();
                    let title = rt.find(openapp_platform::query::Query::type_name("MenuBarLabel"));
                    assert_eq!(title.len(), 1);
                    let title = rt.native_bounds_for_test(title[0]).unwrap();
                    let popup = rt
                        .popup_stack_topmost_id()
                        .expect("actual AX action opens the owned popup")
                        .widget_id();
                    let popup = rt.native_bounds_for_test(popup).unwrap();
                    assert!((popup.origin.y-title.origin.y-title.size.height-expected).abs()<0.01,
                "in the receiving frame, title's popup must clear this theme's ring: title={title:?}, popup={popup:?}, expected reach={expected}");
                    h.tick_until_idle();
                    let rt = h.app().inner().runtime(WindowId::MAIN).unwrap();
                    let id = rt.popup_stack_topmost_id().unwrap().widget_id();
                    assert_eq!(
                        rt.native_bounds_for_test(id).unwrap(),
                        popup,
                        "placement must not catch up in a later frame"
                    );
                }
            }
        }
    });
}
