//! Live default rows retain label, shortcut, enabled-state and host activation.
use crate::live_context_menu;
use openapp_platform::{clipboard::with_mock_backend, Key, Modifiers, Shortcut};
use openapp_platform_services::MenuItem;
use openapp_widgets::ActionId;
use openapp_widgets_testkit::on_main;
fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
}
#[test]
fn entry_has_four_doc_typed_fields() {
    on_main(|| {
        setup();
        let menu = live_context_menu::full_menu();
        let MenuItem::Action {
            label,
            shortcut,
            enabled,
            ..
        } = &menu.items()[0]
        else {
            panic!("Cut is an action row")
        };
        let value: String = label.peek();
        assert_eq!(value, "Cut");
        let accelerator: &Option<Shortcut> = shortcut;
        assert!(accelerator.is_some());
        let shown: bool = *enabled;
        assert!(shown);
        assert!(format!("{:?}", menu.items()[0]).contains("Action"));
        let (ids, _) = live_context_menu::activate_default("Cut");
        assert_eq!(ids, [ActionId::from("edit.cut")]);
    });
}
#[test]
fn entry_action_fnonce_runs_on_select() {
    on_main(|| {
        setup();
        // Cut exercises the host-owned edit plus its activation.
        let (ids, text) = live_context_menu::activate_default("Cut");
        assert_eq!(ids, [ActionId::from("edit.cut")]);
        assert_eq!(text, "", "choosing Cut performs the native host operation");
    });
}
#[test]
fn entry_fires_its_id_once_per_select() {
    on_main(|| {
        setup();
        // A presented menu dismisses, so reopen for the second selection.
        let (ids, text) = live_context_menu::activate_default_repeated("Copy", 2);
        assert_eq!(
            ids,
            [ActionId::from("edit.copy"), ActionId::from("edit.copy")]
        );
        assert_eq!(text, "alpha beta");
    });
}
#[test]
fn accelerator_renders_labels_for_each_platform() {
    let shortcut = Shortcut::new(Modifiers::CMD, Key::Character("X".to_owned()));
    // Explicit platform formatting keeps the macOS glyph witness meaningful on every host.
    assert_eq!(shortcut.display_for(openapp_geo::Platform::MacOs), "⌘X");
    assert_eq!(
        shortcut.display_for(openapp_geo::Platform::Windows),
        "Win+X"
    );
    assert_eq!(
        shortcut.display_for(openapp_geo::Platform::Linux),
        "Super+X"
    );
    // Display follows the current host rather than always choosing macOS symbols.
    assert_eq!(
        shortcut.to_string(),
        shortcut.display_for(openapp_geo::Platform::current())
    );
}
#[test]
fn accelerator_is_same_shortcut_type_as_menuitem_shortcut() {
    on_main(|| {
        setup();
        let menu = live_context_menu::full_menu();
        let MenuItem::Action { shortcut, .. } = &menu.items()[0] else {
            panic!("Cut action")
        };
        let value: Option<Shortcut> = shortcut.clone();
        assert_eq!(
            value,
            Some(Shortcut::new(
                Modifiers::ACCELERATOR,
                Key::Character("X".into())
            ))
        );
    });
}
#[test]
fn unwanted_entries_are_hidden_not_disabled() {
    on_main(|| {
        setup();
        with_mock_backend(|| {
            assert!(live_context_menu::snapshot("", false, false)
                .1
                .items()
                .is_empty())
        });
        let menu = live_context_menu::full_menu();
        assert_eq!(menu.items().len(), 4);
        assert!(menu
            .items()
            .iter()
            .all(|row| matches!(row, MenuItem::Action { enabled: true, .. })));
    });
}
#[test]
fn entry_obtained_via_framework_non_exhaustive() {
    on_main(|| {
        setup();
        let menu = live_context_menu::full_menu();
        assert_eq!(live_context_menu::labels(&menu)[0], "Cut");
    });
}
#[test]
fn entry_field_set_matches_doc_via_trait_impl() {
    on_main(|| {
        setup();
        // Public defaults lower into the canonical row type.
        let menu = live_context_menu::full_menu();
        for row in menu.items() {
            let MenuItem::Action {
                label,
                shortcut,
                enabled,
                ..
            } = row
            else {
                panic!("default edit row")
            };
            let _: String = label.peek();
            let _: &Option<Shortcut> = shortcut;
            let _: bool = *enabled;
            assert!(!label.peek().is_empty());
        }
    });
}
