//! Portable observations use the same planner as native bars, tray and popups.
use openapp_geo::Platform;
use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_platform_services::hmenu_plan::windows_menu_rows_for_test;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Event, Signal};
#[test]
fn seam_hmenu_plan_preserves_tree_state_mnemonics_and_platform_accelerators() {
    openapp_test_worker::on_main(|| {
        let enabled = Signal::new(false);
        let checked = Signal::new(true);
        let def = MenuDef::new(
            "ignored",
            vec![MenuItem::Submenu(MenuDef::new(
                "&File && Tools",
                vec![
                    MenuItem::item(
                        "&空 && open",
                        Some(Shortcut::new(
                            Modifiers::ACCELERATOR | Modifiers::SHIFT,
                            Key::Character("n".into()),
                        )),
                        "plan.open",
                        Event::new(),
                    )
                    .enabled_when(enabled.clone())
                    .checked(checked.clone()),
                    MenuItem::Separator,
                    MenuItem::disabled("header"),
                ],
            ))],
        );
        let rows = windows_menu_rows_for_test(&def, Platform::Windows).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label, "&File && Tools");
        let children = rows[0].children.as_ref().unwrap();
        assert_eq!(children[0].label, "&空 && open\tCtrl+Shift+N");
        assert!(!children[0].enabled);
        assert!(children[0].checked);
        assert!(children[1].separator);
        assert!(!children[2].enabled);
        enabled.set(true);
        checked.set(false);
        let changed = windows_menu_rows_for_test(&def, Platform::Windows).unwrap();
        let row = &changed[0].children.as_ref().unwrap()[0];
        assert!(row.enabled);
        assert!(!row.checked);
        assert!(
            windows_menu_rows_for_test(&def, Platform::MacOs).unwrap()[0]
                .children
                .as_ref()
                .unwrap()[0]
                .label
                .ends_with("\t⇧⌘N")
        );
    });
}
#[test]
fn seam_hmenu_plan_tracks_dynamic_rows_and_rejects_unrepresentable_trees() {
    openapp_test_worker::on_main(|| {
        let rows = Signal::new_shared_payload(Vec::<MenuItem>::new());
        let def = MenuDef::new(
            "root",
            vec![MenuItem::submenu_dynamic("recent", rows.clone())],
        );
        assert_eq!(
            windows_menu_rows_for_test(&def, Platform::Windows).unwrap()[0]
                .children
                .as_ref()
                .unwrap()
                .len(),
            0
        );
        rows.set(vec![MenuItem::disabled("one"), MenuItem::disabled("two")]);
        assert_eq!(
            windows_menu_rows_for_test(&def, Platform::Windows).unwrap()[0]
                .children
                .as_ref()
                .unwrap()
                .len(),
            2
        );
        assert!(windows_menu_rows_for_test(
            &MenuDef::new("root", vec![MenuItem::disabled("bad\0label")]),
            Platform::Windows
        )
        .is_err());
        assert!(windows_menu_rows_for_test(
            &MenuDef::new("root", vec![MenuItem::disabled("row"); 513]),
            Platform::Windows
        )
        .is_err());
        let mut nested = MenuDef::new("leaf", vec![MenuItem::disabled("leaf")]);
        for _ in 0..34 {
            nested = MenuDef::new("parent", vec![MenuItem::Submenu(nested)]);
        }
        assert!(windows_menu_rows_for_test(&nested, Platform::Windows).is_err());
    });
}
