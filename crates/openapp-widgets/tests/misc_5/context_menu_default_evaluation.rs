//! Default text-menu visibility and refresh through real per-open host policies.
use crate::live_context_menu;
use openapp_platform::{clipboard::with_mock_backend, Clipboard};
use openapp_platform_services::MenuItem;
use openapp_widgets_testkit::on_main;
fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
}
#[test]
fn empty_textfield_with_empty_clipboard_shows_nothing() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            assert!(!Clipboard::has_text());
            assert!(live_context_menu::snapshot("", false, false)
                .1
                .items()
                .is_empty());
        })
    });
}
#[test]
fn empty_textfield_with_clipboard_text_shows_paste_only() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            Clipboard::set_text("hello").unwrap();
            let menu = live_context_menu::snapshot("", false, false).1;
            assert_eq!(live_context_menu::labels(&menu), ["Paste"]);
            assert!(matches!(
                menu.items()[0],
                MenuItem::Action { enabled: true, .. }
            ));
        })
    });
}
#[test]
fn nonempty_textfield_with_selection_shows_cut_copy_paste_select_all() {
    on_main(|| {
        setup();
        let menu = live_context_menu::full_menu();
        assert_eq!(
            live_context_menu::labels(&menu),
            ["Cut", "Copy", "Paste", "Select All"]
        );
        for row in menu.items() {
            assert!(matches!(
                row,
                MenuItem::Action {
                    enabled: true,
                    shortcut: Some(_),
                    ..
                }
            ));
        }
    });
}
#[test]
fn menu_refreshes_on_state_change() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            let mut fixture = live_context_menu::LiveDefaults::new("", false);
            assert!(fixture.open().1.items().is_empty());
            Clipboard::set_text("hello").unwrap();
            assert_eq!(live_context_menu::labels(&fixture.open().1), ["Paste"]);
            fixture.handle.set_text("alpha");
            fixture.handle.select_all();
            assert_eq!(
                live_context_menu::labels(&fixture.open().1),
                ["Cut", "Copy", "Paste", "Select All"]
            );
            fixture.handle.clear();
            fixture.handle.caret_to_end();
            assert_eq!(
                live_context_menu::labels(&fixture.open().1),
                ["Paste"],
                "same host resamples after clearing its model"
            );
        })
    });
}
