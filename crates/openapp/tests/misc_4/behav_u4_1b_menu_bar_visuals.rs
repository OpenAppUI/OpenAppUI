//! Observer-only three-reference scene. G0 records an unavailable title target
//! explicitly; behavior witnesses separately require that recipient to exist.
use openapp::{MenuDef, MenuItem, Signal, Size, Theme, WidgetApp};
use openapp_platform::{Key, Modifiers};
use openapp_test_worker::on_main;
use openapp_widgets_testkit::{dump, MountSpec};
#[test]
fn capture_mounted_application_menu_states() {
    on_main(|| {
        let output = std::env::var_os("OPENAPP_REFERENCE_OUTPUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| dump::dump_dir("style-axes-evidence/heat2-a/u4-1b/frames"));
        for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            for direction in [
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::LayoutDirection::Rtl,
            ] {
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
                let app = WidgetApp::new(|| WidgetApp::root(openapp::text("Document")))
                    .theme(Signal::new(theme.clone()))
                    .with_menu_bar(def);
                let mut h = MountSpec::new(Size {
                    width: 360.0,
                    height: 160.0,
                })
                .unpainted()
                .window_config(openapp::WindowConfig::default().layout_direction(direction))
                .install(app);
                h.tick_until_idle();
                let case = output.join(format!("{mode}-{direction:?}"));
                dump::dump_with_traces(&mut h, &case.join("idle"), None).unwrap();
                let target = h
                    .find(openapp_platform::query::Query::label("File"))
                    .unique_ax();
                let available = target.is_some();
                if let Some(target) = target {
                    h.click_hit(&target);
                    h.tick_until_idle();
                    assert_eq!(h.open_popup_count(), 1);
                }
                dump::dump_with_traces(&mut h, &case.join("opened"), None).unwrap();
                std::fs::write(
                    case.join("operation.txt"),
                    format!(
                        "mounted File AX target available: {available}\nopened popup count: {}\n",
                        h.open_popup_count()
                    ),
                )
                .unwrap();
                let key = |key, modifiers| {
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers,
                        repeat: false,
                    }
                    .build()
                };
                h.dispatch_event(&key(Key::Escape, Modifiers::NONE));
                h.tick_until_idle();
                let (access, modifiers) =
                    if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
                        (Key::F2, Modifiers::CTRL)
                    } else {
                        (Key::F10, Modifiers::NONE)
                    };
                h.dispatch_event(&key(access, modifiers));
                h.tick_until_idle();
                dump::dump_with_traces(&mut h, &case.join("keyboard-first"), None).unwrap();
                h.dispatch_event(&key(Key::ArrowRight, Modifiers::NONE));
                h.tick_until_idle();
                dump::dump_with_traces(&mut h, &case.join("keyboard-next"), None).unwrap();
                h.dispatch_event(&key(Key::Escape, Modifiers::NONE));
                h.tick_until_idle();
                assert_eq!(h.open_popup_count(), 0);
            }
        }
    });
}
