//! **a11y-airtight (container per-item AX nodes, part B) — the `Menu`
//! container node's accessible NAME.**
//!
//! Unlike the virtualized collections, a `Menu` DOES publish per-row `MenuItem`
//! child nodes (the rows-as-arena-children idiom). But its `AxRole::Menu`
//! container node published `name: None` unconditionally — so an AT user
//! entering an open menu heard an anonymous "menu" with no identity. The fix
//! gives the container an OPTIONAL honest name path (the g14 default-name
//! ladder): explicit via `Menu::accessibility_label`, or trigger-derived by
//! `Menu::from_def` (the `MenuDef` label — the SAME string the `MenuButton` /
//! `MenuBar` trigger announces). A raw `Menu::new` with no name stays `None`
//! (the historic structural shape — the rows still carry the item names).
//!
//! # Observables (band-aid-immune)
//!
//! Asserts the REAL translated `accesskit::Node.label()` via
//! `openapp_a11y::ax_node_to_accesskit` for the named arms, and the absent-name
//! arms via the node's `name`. The role stays `AxRole::Menu` throughout.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_widgets::Accessible as _;

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::AxRole;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_widget::Widget;
use openapp_widgets::Menu;

fn items() -> Vec<MenuItem> {
    vec![
        MenuItem::item(
            "Copy",
            None,
            "u48.fixture.crates.openapp-widgets.tests.behav_2.behav_a11y_menu_container_name.rs:35",
            openapp_signals::Event::new(),
        ),
        MenuItem::item(
            "Paste",
            None,
            "u48.fixture.crates.openapp-widgets.tests.behav_2.behav_a11y_menu_container_name.rs:36",
            openapp_signals::Event::new(),
        ),
    ]
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=Menu::from_def carries the MenuDef label as the AxRole::Menu container node's accesskit label (trigger-derived name path)
#[test]
fn menu_from_def_carries_the_def_label_as_container_name() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // `from_def` DECLARES the menu's name (its label, live — w5-160),
            // so the name is read off the published node.
            let node = crate::common::published_root_node(|| {
                Menu::from_def(MenuDef::new("File", items()))
            })
            .expect("Menu publishes a container node");
            assert_eq!(node.role, AxRole::Menu);
            let ak = ax_node_to_accesskit(&node);
            assert_eq!(
                ak.label(),
                Some("File"),
                "the open menu's container node must be identified with the same \
                 label the trigger announces — an anonymous menu is inaudible identity"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=Menu::accessibility_label overrides the container node name (explicit wins the g14 ladder)
#[test]
fn explicit_accessibility_label_wins() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Explicit label on a raw Menu.
            let menu = Menu::new(items()).accessibility_label("Formatting");
            let ak = ax_node_to_accesskit(
                &crate::common::published_root_node(|| menu)
                    .expect("Menu publishes a container node"),
            );
            assert_eq!(ak.label(), Some("Formatting"));

            // Explicit label ALSO overrides a from_def trigger-derived default.
            let menu2 =
                Menu::from_def(MenuDef::new("File", items())).accessibility_label("Custom Name");
            let ak2 = ax_node_to_accesskit(
                &crate::common::published_root_node(|| menu2)
                    .expect("Menu publishes a container node"),
            );
            assert_eq!(
                ak2.label(),
                Some("Custom Name"),
                "an explicit .accessibility_label must override the from_def default"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=edge-case; mechanism=a raw Menu (no builder) and an empty-label MenuDef both keep the historic unnamed structural container (name None) — the rows carry the names
#[test]
fn unnamed_menu_keeps_none_container_name() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Raw Menu, no name builder → None (unchanged structural shape).
            let raw = Menu::new(items());
            let raw_node =
                <Menu as Widget>::accessibility(&raw).expect("Menu still publishes its container");
            assert_eq!(raw_node.role, AxRole::Menu);
            assert_eq!(
                raw_node.name, None,
                "a raw unnamed Menu keeps the historic None container name"
            );

            // Empty-label def → also None (no phantom empty name).
            let empty = Menu::from_def(MenuDef::new("", items()));
            let empty_node = <Menu as Widget>::accessibility(&empty).expect("publishes container");
            assert_eq!(
                empty_node.name, None,
                "an empty MenuDef label must not install a blank container name"
            );
        });
    });
}
