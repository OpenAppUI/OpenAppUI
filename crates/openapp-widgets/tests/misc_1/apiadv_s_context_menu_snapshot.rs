//! At-open defaults stay stable; the same host samples live state again on the next open.
use crate::live_context_menu;
use live_context_menu::{labels, LiveDefaults};
use openapp_platform::{clipboard::with_mock_backend, Clipboard};
use openapp_widgets_testkit::on_main;

#[test]
fn clipboard_change_after_open_does_not_alter_the_at_open_snapshot() {
    on_main(|| {
        with_mock_backend(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            let mut fixture = LiveDefaults::new("alpha beta", false);
            fixture.handle.select_all();
            let (request, at_open) = fixture.open();
            assert!(!request.clipboard_has_text);
            assert_eq!(labels(&at_open), ["Cut", "Copy", "Select All"]);
            Clipboard::set_text("payload after open").unwrap();
            assert!(Clipboard::has_text());
            assert_eq!(
                labels(&at_open),
                ["Cut", "Copy", "Select All"],
                "the existing menu honors its open snapshot"
            );
            let (request, fresh) = fixture.open();
            assert!(request.clipboard_has_text);
            assert_eq!(
                labels(&fresh),
                ["Cut", "Copy", "Paste", "Select All"],
                "the same host samples the live clipboard on the next open"
            );
        })
    });
}
#[test]
fn selection_snapshot_governs_cut_copy_independent_of_later_state() {
    on_main(|| {
        with_mock_backend(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            let mut fixture = LiveDefaults::new("alpha beta", false);
            let (request, no_selection) = fixture.open();
            assert!(!request.has_selection);
            assert_eq!(labels(&no_selection), ["Select All"]);
            fixture.handle.select_all();
            assert_eq!(
                labels(&no_selection),
                ["Select All"],
                "a later selection does not rewrite the existing menu"
            );
            let (request, fresh) = fixture.open();
            assert!(request.has_selection);
            assert_eq!(labels(&fresh), ["Cut", "Copy", "Select All"]);
        })
    });
}
