//! Shared policy signature and actual per-open host request.
use crate::live_context_menu;
use live_context_menu::{labels, snapshot, LiveDefaults};
use openapp_platform::{clipboard::with_mock_backend, Clipboard};
use openapp_widget::WidgetApp;
use openapp_widgets::{text, Menu, MenuDefaults, MenuRequest, WidgetContextMenu};
use openapp_widgets_testkit::on_main;
type OwnedPolicy = Box<dyn Fn(&MenuRequest, MenuDefaults) -> Option<Menu>>;
fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
}
#[test]
fn contextmenu_trait_signature_matches_doc() {
    on_main(|| {
        let policy = |_: &MenuRequest, defaults: MenuDefaults| -> Option<Menu> {
            Some(defaults.into_menu())
        };
        let _app = WidgetApp::new_once(move || {
            let host = WidgetContextMenu::context_menu(text("host"), policy);
            let _: openapp_signals::Event<openapp_widgets::ActionId> =
                WidgetContextMenu::context_menu_activated(&host);
            WidgetApp::root(host)
        });
    });
}
#[test]
fn contextmenu_trait_is_object_safe_and_static() {
    on_main(|| {
        // The installed policy itself is owned/static.
        let policy: OwnedPolicy = Box::new(|_, defaults| Some(defaults.into_menu()));
        let _app = WidgetApp::new_once(move || {
            let host: Box<dyn openapp_widget::Widget> = Box::new(text("host").context_menu(policy));
            WidgetApp::root(host)
        });
    });
}
#[test]
fn entries_reevaluated_on_every_open_no_cache() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            let mut host = LiveDefaults::new("alpha", false);
            let first = host.open();
            assert!(!first.0.has_selection);
            assert_eq!(labels(&first.1), ["Select All"]);
            host.handle.select_all();
            let second = host.open();
            assert!(second.0.has_selection);
            assert_eq!(labels(&second.1), ["Cut", "Copy", "Select All"]);
        })
    });
}
#[test]
fn ctx_exposes_three_public_fields() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            Clipboard::set_text("payload").unwrap();
            let (request, _) = snapshot("alpha", true, false);
            let selected: bool = request.has_selection;
            let clipboard: bool = request.clipboard_has_text;
            let empty: bool = request.content_empty;
            assert_eq!((selected, clipboard, empty), (true, true, false));
        })
    });
}
#[test]
fn ctx_constructor_arg_order_matches_doc() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            let first = snapshot("", false, false).0;
            assert_eq!(
                (
                    first.has_selection,
                    first.clipboard_has_text,
                    first.content_empty
                ),
                (false, false, true)
            );
            Clipboard::set_text("payload").unwrap();
            let second = snapshot("alpha", false, false).0;
            assert_eq!(
                (
                    second.has_selection,
                    second.clipboard_has_text,
                    second.content_empty
                ),
                (false, true, false)
            );
        })
    });
}
#[test]
fn ctx_constructed_only_via_constructor_non_exhaustive() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            let (request, _) = snapshot("alpha", true, false);
            let clone = request.clone();
            assert_eq!(
                (
                    clone.has_selection,
                    clone.clipboard_has_text,
                    clone.content_empty
                ),
                (true, false, false)
            );
            assert!(format!("{clone:?}").contains("MenuRequest"));
        })
    });
}
