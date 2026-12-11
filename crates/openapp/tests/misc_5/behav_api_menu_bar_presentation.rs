//! api-deref-removal step 5: ONE menu-bar presentation builder.
//!
//! `with_menu_bar(def)` is the model; `menu_bar_presentation(..)` chooses how it
//! is presented, and the framework sets the process-global menu policy and the
//! drawn-bar slot together from it. One headless dump per presentation:
//! `Drawn` shows the framework strip, `Custom` shows the app's own widget built
//! from the same model, `Native` commits the app-global policy — on macOS no
//! strip is drawn; on a host with no native bar (this headless Linux run) the
//! drawn bar stands in (svc-06), which the dump records.
//!
//! api-frame-key-menu-closure: `Custom` takes a [`MenuBarFactory`] closure
//! handle, so a custom bar can capture app state; the last witness paints a
//! captured `Signal` and counts one factory call per window opened.
#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp::{
    App, MenuBarFactory, MenuBarPresentation, MenuDef, MenuItem, Size, WidgetApp, WindowConfig,
    WindowId,
};
use openapp_paint::test_support::MockPainter;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::MenuPolicy;
use openapp_test_worker::on_main;
use openapp_widgets_testkit::{dump, MountSpec};

fn reset() {
    let mut resets = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(
        &mut resets,
        openapp_platform_services::__test_resets(),
    )
    .expect("register reset owners");
    resets
        .reset_selected(&[
            "openapp_platform_services::menu::policy",
            "openapp_platform_services::menu::registry",
        ])
        .expect("reset menu state");
}

fn model() -> MenuDef {
    MenuDef::new(
        "Application",
        vec![
            MenuItem::submenu(MenuDef::new("File", vec![MenuItem::disabled("Save")])),
            MenuItem::submenu(MenuDef::new("Edit", vec![MenuItem::disabled("Copy")])),
        ],
    )
}

/// The app's own bar: one label naming the model it was handed.
fn custom_bar(def: &MenuDef, window: WindowId) -> Box<dyn openapp::Widget> {
    let label = format!(
        "Custom bar: {} ({} menus) in {window:?}",
        def.label.peek(),
        def.items.len()
    );
    Box::new(openapp::text(label))
}

fn mounted(presentation: Option<MenuBarPresentation>) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| WidgetApp::root(openapp::text("Document"))).with_menu_bar(model());
    let app = match presentation {
        Some(p) => app.menu_bar_presentation(p),
        None => app,
    };
    let mut h = MountSpec::new(Size {
        width: 360.0,
        height: 120.0,
    })
    .unpainted()
    .install(app);
    h.tick_until_idle();
    h
}

fn strips(h: &HeadlessHarness<WidgetApp>) -> usize {
    h.find(Query::type_name("MenuBar")).len()
}

fn policy_is(policy: MenuPolicy) -> bool {
    // The write-once cell accepts the same policy and refuses any other.
    let other = if policy == MenuPolicy::Native {
        MenuPolicy::Drawn
    } else {
        MenuPolicy::Native
    };
    openapp_platform_services::set_menu_policy(policy).is_ok()
        && matches!(
            openapp_platform_services::set_menu_policy(other),
            Err(openapp_platform_services::MenuPolicyConflict { .. })
        )
}

// SEAM-TEST-TAXONOMY: cell=api-deref-removal step 5 × L6; kind=painted-witness; mechanism=Drawn mounts the framework MenuBar strip from the model and commits the drawn policy; nothing chosen is Drawn without touching the policy
#[test]
fn drawn_presents_the_framework_strip() {
    on_main(|| {
        reset();
        let mut h = mounted(Some(MenuBarPresentation::Drawn));
        assert_eq!(strips(&h), 1, "Drawn mounts the framework strip");
        assert!(
            h.find(Query::label("File")).unique_ax().is_some(),
            "the strip renders the model's titles"
        );
        dump::dump(&mut h, "api-deref-removal/menu-bar-presentation/drawn").expect("drawn dump");
        assert!(policy_is(MenuPolicy::Drawn), "Drawn commits the drawn mode");
        drop(h);
        reset();
        let h = mounted(None);
        assert_eq!(strips(&h), 1, "choosing nothing is the drawn strip");
        drop(h);
        reset();
    });
}

// SEAM-TEST-TAXONOMY: cell=api-deref-removal step 5 × L6; kind=painted-witness; mechanism=Custom(factory) mounts the app's widget, built from the installed MenuDef, instead of the framework strip
#[test]
fn custom_presents_the_apps_widget_built_from_the_same_model() {
    on_main(|| {
        reset();
        let mut h = mounted(Some(MenuBarPresentation::Custom(MenuBarFactory::new(
            custom_bar,
        ))));
        assert_eq!(strips(&h), 0, "a custom bar replaces the framework strip");
        let label = format!("Custom bar: Application (2 menus) in {:?}", WindowId::MAIN);
        assert!(
            h.find(Query::label(&label)).unique_ax().is_some(),
            "the custom bar renders the installed model"
        );
        dump::dump(&mut h, "api-deref-removal/menu-bar-presentation/custom").expect("custom dump");
        assert!(
            policy_is(MenuPolicy::Drawn),
            "Custom commits the drawn mode"
        );
        drop(h);
        reset();
    });
}

// SEAM-TEST-TAXONOMY: cell=api-deref-removal step 5 × L6; kind=painted-witness; mechanism=Native commits Native from the one builder, in the owner's order (model first); macOS draws no strip, a host without a native bar keeps the drawn stand-in
#[test]
fn native_commits_the_app_global_policy() {
    on_main(|| {
        reset();
        let mut h = mounted(Some(MenuBarPresentation::Native));
        assert!(policy_is(MenuPolicy::Native), "Native commits Native");
        dump::dump(&mut h, "api-deref-removal/menu-bar-presentation/native").expect("native dump");
        if cfg!(target_os = "macos") {
            assert_eq!(strips(&h), 0, "macOS: the native NSMenu replaces the strip");
        } else {
            assert_eq!(
                strips(&h),
                1,
                "no native bar on this host: the drawn bar stands in (svc-06)"
            );
        }
        drop(h);
        reset();
    });
}

// SEAM-TEST-TAXONOMY: cell=api-frame-key-menu-closure × L6; kind=painted-witness; mechanism=Custom takes a closure: a factory capturing an app-owned Signal and a call counter paints the captured state in every window and is called once per window opened
#[test]
fn a_custom_factory_captures_app_state_and_builds_once_per_window() {
    on_main(|| {
        reset();
        let unread = openapp::Signal::new(3usize);
        let calls = Rc::new(Cell::new(0usize));
        let factory = {
            let (unread, calls) = (unread.clone(), calls.clone());
            MenuBarFactory::new(move |def, window| {
                calls.set(calls.get() + 1);
                Box::new(openapp::text(format!(
                    "{}: {} unread in {window:?}",
                    def.label.peek(),
                    unread.get()
                )))
            })
        };
        let size = Size {
            width: 360.0,
            height: 120.0,
        };
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("Document")))
            .with_menu_bar(model())
            .menu_bar_presentation(MenuBarPresentation::Custom(factory))
            .with_per_window_body(|_| Box::new(openapp::text("Second window")));
        let mut h = MountSpec::new(size).unpainted().install(app);
        h.tick_until_idle();
        assert_eq!(calls.get(), 1, "one window open: the factory built one bar");
        let main_label = format!("Application: 3 unread in {:?}", WindowId::MAIN);
        assert!(
            h.find(Query::label(&main_label)).unique_ax().is_some(),
            "the bar paints the value of the captured signal"
        );
        assert_eq!(
            strips(&h),
            0,
            "the captured-state bar replaces the framework strip"
        );
        dump::dump(&mut h, "api-frame-key-menu-closure/custom-captures-state")
            .expect("custom-captures-state dump");

        // A second window: the same factory, called once more, reads the app
        // state as it is at that build.
        unread.set(4);
        let second = App::create_window(h.app_mut(), WindowConfig::default());
        let handle = empty_window_handle_for_test_support(second);
        h.app_mut()
            .window_created(second, &WindowConfig::default(), &handle);
        h.app_mut().draw(second, &mut MockPainter::new(), size);
        h.tick_until_idle();
        assert_eq!(
            calls.get(),
            2,
            "two windows opened: the factory was called once per window"
        );
        let second_label = format!("Application: 4 unread in {second:?}");
        let runtime = h
            .app()
            .inner()
            .runtime(second)
            .expect("the second window's runtime");
        assert_eq!(
            runtime.find(Query::label(&second_label)).len(),
            1,
            "the second window's bar reads the captured state at its build"
        );
        drop(h);
        reset();
    });
}
