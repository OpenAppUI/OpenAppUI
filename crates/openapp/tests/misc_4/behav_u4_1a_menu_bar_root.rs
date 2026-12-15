//! U4-1 a: the application menu strip has one real arena paint recipient.
use openapp::{column, text, MenuDef, MenuItem, Signal, Size, Theme, WidgetApp};
use openapp_platform::query::Query;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_platform_services::menu::registry;
use openapp_test_worker::on_main;
use openapp_widgets_testkit::{dump, MountSpec};

fn definition() -> MenuDef {
    MenuDef::new(
        "Application",
        vec![
            MenuItem::submenu(MenuDef::new("File", vec![MenuItem::disabled("Save")])),
            MenuItem::submenu(MenuDef::new("Edit", vec![MenuItem::disabled("Copy")])),
        ],
    )
}
fn mounted(theme: Theme) -> HeadlessHarness<WidgetApp> {
    mounted_in(theme, None)
}
/// api-deref-removal: a window's direction is set at open (its config).
fn mounted_in(
    theme: Theme,
    direction: Option<openapp_geo::LayoutDirection>,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| WidgetApp::root(column().child(text("Document"))))
        .theme(Signal::new(theme))
        .with_menu_bar(definition());
    let spec = MountSpec::new(Size {
        width: 320.0,
        height: 120.0,
    })
    .unpainted();
    let spec = match direction {
        Some(d) => spec.window_config(openapp::WindowConfig::default().layout_direction(d)),
        None => spec,
    };
    let mut h = spec.install(app);
    h.tick_until_idle();
    h
}
#[test]
fn application_strip_is_one_owned_root_with_the_committed_inset() {
    on_main(|| {
        let mut h = mounted(Theme::light());
        let rt = h.app().inner().runtime(WindowId::MAIN).unwrap();
        let ids = rt.find(Query::type_name("MenuBar"));
        assert_eq!(
            ids.len(),
            1,
            "the real with_menu_bar path must mount exactly one MenuBar"
        );
        let id = ids[0];
        let bar = h
            .widget_bounds(id)
            .expect("the root has committed strip geometry");
        let body = h.widget_bounds(rt.root().unwrap()).unwrap();
        assert_eq!(bar.origin.x, 0.0);
        assert_eq!(bar.origin.y, 0.0);
        assert_eq!(bar.size.width, 320.0);
        assert_eq!(
            body.origin.y, bar.size.height,
            "paint root and viewport inset share the same strip metric"
        );
        assert!(
            matches!(rt.arena().state(id), openapp_widget::NodeState::Overlay { kind, active: true }
        if format!("{kind:?}") == "WindowChrome"),
            "the single recipient is live window chrome"
        );
        h.tick();
        assert_eq!(
            h.app()
                .inner()
                .runtime(WindowId::MAIN)
                .unwrap()
                .find(Query::type_name("MenuBar")),
            ids,
            "idle paint must retain the same arena recipient"
        );
        registry::clear_menu_bar(WindowId::MAIN);
        h.tick();
        let rt = h.app().inner().runtime(WindowId::MAIN).unwrap();
        assert!(rt.find(Query::type_name("MenuBar")).is_empty());
        assert!(
            rt.arena().get(id).is_none(),
            "clear retires the actual arena root"
        );
        assert_eq!(h.widget_bounds(rt.root().unwrap()).unwrap().origin.y, 0.0);
    });
}
#[test]
fn capture_menu_strip_light_dark_and_direction() {
    on_main(|| {
        let root = std::env::var_os("OPENAPP_REFERENCE_OUTPUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| dump::dump_dir("style-axes-evidence/heat2-a/u4-1a/frames"));
        for (name, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            for direction in [
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::LayoutDirection::Rtl,
            ] {
                let mut h = mounted_in(theme.clone(), Some(direction));
                h.tick_until_idle();
                dump::dump_with_traces(&mut h, &root.join(format!("{name}-{direction:?}")), None)
                    .unwrap();
                assert_ne!(
                    h.pixel_at_logical(319.0, 0.0),
                    h.pixel_at_logical(319.0, 80.0),
                    "{name}-{direction:?}: the chrome backdrop survives direction repaint"
                );
            }
        }
    });
}
fn paint_residue(source: &str) -> Vec<&'static str> {
    let lexed = xtask::walk::lex(source).expect("source-presence input must lex");
    let code = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    [
        "MENU_BAR_OVERLAY_PAINTER",
        "MenuBarOverlayPaintFn",
        "fn set_menu_bar_overlay_painter(",
        "fn menu_bar_overlay_painter(",
        "fn install_default_menu_bar_overlay_painter(",
        "fn paint_menu_bar_overlay(",
        "struct NativeMenuPainter",
        "OPENAPP_DISABLE_MENU_BAR_OVERLAY_PAINT",
    ]
    .into_iter()
    .filter(|needle| code.contains(needle))
    .collect()
}
#[test]
fn detector_controls_distinguish_code_from_historical_comments() {
    assert!(
        paint_residue("// MENU_BAR_OVERLAY_PAINTER\n//! fn paint_menu_bar_overlay(").is_empty()
    );
    assert_eq!(
        paint_residue("static MENU_BAR_OVERLAY_PAINTER: X = X;\nstruct NativeMenuPainter;"),
        vec!["MENU_BAR_OVERLAY_PAINTER", "struct NativeMenuPainter"]
    );
}
#[test]
fn production_has_one_arena_menu_paint_door() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let mut failures = Vec::new();
    for file in [
        "openapp-widget/src/paint.rs",
        "openapp-widget/src/runtime.rs",
        "openapp-widget/src/lib.rs",
        "openapp-widgets/src/menu_bar.rs",
        "openapp-widgets/src/lib.rs",
        "openapp/src/widget_app.rs",
        "openapp-env/src/lib.rs",
    ] {
        let source = std::fs::read_to_string(root.join(file)).unwrap();
        for needle in paint_residue(&source) {
            failures.push(format!("{file}: {needle}"));
        }
    }
    assert!(
        failures.is_empty(),
        "retired paint doors still ship:\n{}",
        failures.join("\n")
    );
}

fn first_factory(_: &MenuDef, _: WindowId) -> Box<dyn openapp_widget::Widget> {
    Box::new(openapp::MenuBar::new(MenuDef::new("First factory", vec![])))
}
fn second_factory(_: &MenuDef, _: WindowId) -> Box<dyn openapp_widget::Widget> {
    Box::new(openapp::MenuBar::new(MenuDef::new(
        "Second factory",
        vec![],
    )))
}
fn factory_label(rt: &openapp_widget::Runtime) -> (openapp_widget::WidgetId, String) {
    let ids = rt.find(Query::type_name("MenuBar"));
    assert_eq!(ids.len(), 1);
    let arena = rt.arena();
    let bar = (arena.get(ids[0]).unwrap() as &dyn std::any::Any)
        .downcast_ref::<openapp::MenuBar>()
        .unwrap();
    (ids[0], bar.def().unwrap().label.peek())
}
#[test]
fn factories_are_window_local_replaceable_and_reach_future_windows() {
    on_main(|| {
        use openapp_platform::App;
        openapp::install_default_factories();
        let mut app =
            openapp_widget::WidgetApp::new(
                || openapp_widget::WidgetApp::root(openapp::container()),
            )
            .menu_bar_presentation(openapp_widget::MenuBarPresentation::Custom(
                openapp_widget::MenuBarFactory::new(first_factory),
            ))
            .with_menu_bar(definition())
            .with_per_window_body(|_| Box::new(openapp::container()));
        let second = app.create_window(openapp_platform::WindowConfig::default());
        let size = Size {
            width: 320.0,
            height: 120.0,
        };
        let handle = openapp_platform::window::empty_window_handle_for_test_support(second);
        app.window_created(second, &openapp_platform::WindowConfig::default(), &handle);
        let mut h = MountSpec::new(size).unpainted().install(app);
        // The single-surface harness draws MAIN. Serve the secondary's actual
        // App frame too, including its newly owed registration paint.
        h.app_mut().draw(
            second,
            &mut openapp_paint::test_support::MockPainter::new(),
            size,
        );
        h.tick_until_idle();
        let main = factory_label(h.app().runtime(WindowId::MAIN).unwrap());
        let secondary = factory_label(h.app().runtime(second).unwrap());
        assert_eq!(main.1, "First factory");
        assert_eq!(
            secondary.1, "First factory",
            "future Runtime receives the app factory"
        );
        h.app_mut()
            .runtime_mut(second)
            .unwrap()
            .set_menu_bar_factory(openapp_widget::MenuBarFactory::new(second_factory));
        h.app_mut().runtime_mut(second).unwrap().layout(size);
        let replaced = factory_label(h.app().runtime(second).unwrap());
        assert_ne!(
            replaced.0, secondary.0,
            "replacement is a fresh arena recipient"
        );
        assert_eq!(replaced.1, "Second factory");
        assert!(
            h.app()
                .runtime(second)
                .unwrap()
                .arena()
                .get(secondary.0)
                .is_none(),
            "old root actually retired"
        );
        assert_eq!(
            factory_label(h.app().runtime(WindowId::MAIN).unwrap()),
            main,
            "another window retains its factory and root"
        );
        registry::clear_menu_bar(second);
        h.app_mut().runtime_mut(second).unwrap().layout(size);
        assert!(h
            .app()
            .runtime(second)
            .unwrap()
            .find(Query::type_name("MenuBar"))
            .is_empty());
        assert_eq!(
            factory_label(h.app().runtime(WindowId::MAIN).unwrap()),
            main
        );
    });
}
