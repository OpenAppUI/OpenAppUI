//! Framework defaults are obtained through a live host's shared menu capability.
use crate::live_context_menu;
use live_context_menu::{labels, snapshot, LiveDefaults};
use openapp_platform::{clipboard::with_mock_backend, Clipboard};
use openapp_widgets_testkit::on_main;
fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
}
#[test]
fn default_menu_exists_and_impls_contextmenu() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            let (request, menu) = snapshot("", false, false);
            assert!(request.content_empty);
            assert!(menu.items().is_empty());
        })
    });
}
#[test]
fn constructor_gives_each_entry_its_own_action_id() {
    on_main(|| {
        setup();
        for (label, id) in [
            ("Cut", "edit.cut"),
            ("Copy", "edit.copy"),
            ("Paste", "edit.paste"),
            ("Select All", "edit.select-all"),
        ] {
            let (ids, _) = live_context_menu::activate_default(label);
            assert_eq!(
                ids,
                [openapp_widgets::ActionId::from(id)],
                "{label} fires its own id exactly once"
            );
        }
    });
}
#[test]
fn cut_copy_shown_only_with_selection() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            assert_eq!(labels(&snapshot("alpha", false, false).1), ["Select All"]);
            // A live selection keeps Select All.
            assert_eq!(
                labels(&snapshot("alpha", true, false).1),
                ["Cut", "Copy", "Select All"]
            );
        })
    });
}
#[test]
fn paste_shown_only_with_clipboard_text() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            assert!(labels(&snapshot("", false, false).1).is_empty());
            Clipboard::set_text("payload").unwrap();
            assert_eq!(labels(&snapshot("", false, false).1), ["Paste"]);
        })
    });
}
#[test]
fn select_all_shown_only_when_content_nonempty() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            assert!(labels(&snapshot("", false, false).1).is_empty());
            assert_eq!(labels(&snapshot("alpha", false, false).1), ["Select All"]);
        })
    });
}
#[test]
fn full_state_matrix_matches_doc_filtering() {
    on_main(|| {
        setup();
        for empty in [false, true] {
            for selected in [false, true] {
                for clip in [false, true] {
                    if empty && selected {
                        continue;
                    }
                    with_mock_backend(|| {
                        if clip {
                            Clipboard::set_text("payload").unwrap();
                        }
                        let (request, menu) =
                            snapshot(if empty { "" } else { "alpha" }, selected, false);
                        assert_eq!(
                            (
                                request.has_selection,
                                request.clipboard_has_text,
                                request.content_empty
                            ),
                            (selected, clip, empty)
                        );
                        let mut expected = Vec::new();
                        if selected {
                            expected.extend(["Cut", "Copy"]);
                        }
                        if clip {
                            expected.push("Paste");
                        }
                        if !empty {
                            expected.push("Select All");
                        }
                        assert_eq!(labels(&menu), expected);
                    });
                }
            }
        }
    });
}
#[test]
fn default_menu_refreshes_across_opens() {
    on_main(|| {
        with_mock_backend(|| {
            setup();
            let mut fixture = LiveDefaults::new("alpha", false);
            assert_eq!(labels(&fixture.open().1), ["Select All"]);
            fixture.handle.select_all();
            Clipboard::set_text("payload").unwrap();
            assert_eq!(
                labels(&fixture.open().1),
                ["Cut", "Copy", "Paste", "Select All"]
            );
            fixture.handle.clear();
            fixture.handle.caret_to_end();
            assert_eq!(labels(&fixture.open().1), ["Paste"]);
        })
    });
}
