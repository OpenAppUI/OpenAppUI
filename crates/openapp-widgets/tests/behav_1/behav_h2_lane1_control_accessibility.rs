//! **The controls' accessibility: every public builder reaches the published
//! node, one name order, honest roles.**
//!
//! Each arm mounts the control alone and reads the nodes the window publishes
//! (`published_tree`, the folded `AccessibilityNode`s the production publish
//! path produces):
//!
//! - a progress spinner is an indeterminate busy indicator: named (by its
//!   declaration, else the catalogue's word), no numeric value, and silent when
//!   hidden;
//! - Button, Chip and ToggleButton name themselves in ONE order: an explicit
//!   label, else the visible label, else an in-house icon's name (the spoken
//!   name contains the visible text — WCAG 2.5.3 "label in name");
//! - a titled group box publishes the Group role, named by its title.
//!
//! The arms for the doors this module's later arms exercise (SplitButton,
//! Icon and CustomPaint declarations) are in the same file below the
//! "declared doors" rule.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, published_tree};
use openapp_a11y::AxRole;
use openapp_icons::{owned_icon, OpenIcon};
use openapp_signals::Signal;
use openapp_widget::AccessibilityNode;
use openapp_widgets::Accessible as _;
use openapp_widgets::{
    button, chip, custom_paint, group_box, icon, progress_spinner, split_button, text,
    toggle_button,
};

fn with_role(nodes: &[AccessibilityNode], role: AxRole) -> Vec<&AccessibilityNode> {
    nodes.iter().filter(|n| n.role == role).collect()
}

#[test]
fn a_labelled_spinner_publishes_a_named_busy_indicator_without_a_value() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let nodes = published_tree(|| progress_spinner().accessibility_label("Fetching mail"));
        let spinners = with_role(&nodes, AxRole::ProgressIndicator);
        assert_eq!(
            spinners.len(),
            1,
            "a labelled spinner publishes one ProgressIndicator node; published {nodes:#?}"
        );
        assert_eq!(spinners[0].name.as_deref(), Some("Fetching mail"));
        assert!(
            spinners[0].state.numeric.is_none(),
            "a spinner is indeterminate: no numeric value, got {:?}",
            spinners[0].state.numeric
        );
    });
}

#[test]
fn an_unlabelled_spinner_is_still_announced() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let nodes = published_tree(progress_spinner);
        let spinners = with_role(&nodes, AxRole::ProgressIndicator);
        assert_eq!(
            spinners.len(),
            1,
            "an unlabelled spinner still publishes its busy indicator; published {nodes:#?}"
        );
        let name = spinners[0].name.clone().unwrap_or_default();
        assert!(
            !name.is_empty(),
            "the unlabelled spinner is named from the catalogue, got {:?}",
            spinners[0].name
        );
    });
}

#[test]
fn a_hidden_spinner_publishes_nothing_and_a_shown_one_publishes() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let shown = published_tree(|| openapp_widgets::Column::new().child(progress_spinner()));
        assert_eq!(
            with_role(&shown, AxRole::ProgressIndicator).len(),
            1,
            "vacuity guard: a shown spinner publishes its busy indicator; published {shown:#?}"
        );
        let hidden = published_tree(|| {
            openapp_widgets::Column::new()
                .child(text("Status").accessibility_role(AxRole::Heading))
                .child(progress_spinner().accessibility_hidden())
        });
        assert!(
            with_role(&hidden, AxRole::Heading).len() == 1,
            "vacuity guard: the sibling heading publishes; published {hidden:#?}"
        );
        assert!(
            with_role(&hidden, AxRole::ProgressIndicator).is_empty(),
            "accessibility_hidden() silences the spinner; published {hidden:#?}"
        );
    });
}

#[test]
fn button_chip_and_toggle_button_name_themselves_in_one_order() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let label = "Save file";
        let cases: [(&str, Vec<AccessibilityNode>); 3] = [
            (
                "Button",
                published_tree(|| button(label).icon(owned_icon(OpenIcon::Save))),
            ),
            (
                "Chip",
                published_tree(|| chip(label).icon(owned_icon(OpenIcon::Save))),
            ),
            (
                "ToggleButton",
                published_tree(|| {
                    toggle_button(label, Signal::new(false)).icon(owned_icon(OpenIcon::Save))
                }),
            ),
        ];
        let mut findings = Vec::new();
        for (what, nodes) in &cases {
            let names: Vec<_> = nodes.iter().map(|n| n.name.clone()).collect();
            if !nodes.iter().any(|n| n.name.as_deref() == Some(label)) {
                findings.push(format!(
                    "{what}: visible label {label:?} + icon Save published names {names:?}, want {label:?}"
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "one name order: explicit label > visible label > icon name\n{}",
            findings.join("\n")
        );
    });
}

#[test]
fn a_titled_group_box_publishes_the_group_role() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let nodes = published_tree(|| group_box("Network").body(text("Proxy")));
        let named: Vec<_> = nodes
            .iter()
            .filter(|n| n.name.as_deref() == Some("Network"))
            .collect();
        assert_eq!(
            named.len(),
            1,
            "the titled box publishes one node named by its title; published {nodes:#?}"
        );
        assert_eq!(
            named[0].role,
            AxRole::Group,
            "a group box IS a group: role Group, not {:?}",
            named[0].role
        );
    });
}

// ── declared doors: SplitButton, Icon, CustomPaint ──────────────────────────

const RAW_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M2 2h12v12H2z"/></svg>"#;

fn list_menu() -> openapp_platform_services::MenuDef {
    openapp_platform_services::MenuDef::new("List style", vec![])
}

#[test]
fn a_split_button_names_its_primary_through_the_shared_label_and_hides_whole() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let named = published_tree(|| {
            split_button(Signal::new(false), list_menu()).accessibility_label("List")
        });
        let buttons: Vec<_> = with_role(&named, AxRole::Button);
        assert!(
            buttons.iter().any(|n| n.name.as_deref() == Some("List")),
            "the declared label names the primary half; published {named:#?}"
        );
        assert_eq!(
            buttons.len(),
            2,
            "vacuity guard: both halves publish; published {named:#?}"
        );
        let hidden = published_tree(|| {
            openapp_widgets::Column::new()
                .child(text("Format").accessibility_role(AxRole::Heading))
                .child(split_button(Signal::new(false), list_menu()).accessibility_hidden())
        });
        assert_eq!(
            with_role(&hidden, AxRole::Heading).len(),
            1,
            "vacuity guard: the sibling heading publishes; published {hidden:#?}"
        );
        assert!(
            with_role(&hidden, AxRole::Button).is_empty(),
            "accessibility_hidden() silences both halves; published {hidden:#?}"
        );
    });
}

#[test]
fn icons_and_custom_paint_publish_an_image_when_meaningful() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let raw = || openapp_paint::Icon::template(RAW_SVG).expect("raw svg parses");
        let labelled = published_tree(move || icon(raw()).accessibility_label("Warning"));
        assert!(
            with_role(&labelled, AxRole::Image)
                .iter()
                .any(|n| n.name.as_deref() == Some("Warning")),
            "a labelled icon publishes an Image named by its label; published {labelled:#?}"
        );
        let decorative = published_tree(move || icon(raw()));
        assert!(
            with_role(&decorative, AxRole::Image).is_empty(),
            "an undeclared raw-SVG icon is decorative and publishes nothing; published {decorative:#?}"
        );
        let glyph = published_tree(|| icon(owned_icon(OpenIcon::Save)));
        assert!(
            with_role(&glyph, AxRole::Image)
                .iter()
                .any(|n| n.name.as_deref() == Some("Save")),
            "an in-house glyph is named by its glyph; published {glyph:#?}"
        );
        let size = openapp_geo::Size {
            width: 40.0,
            height: 20.0,
        };
        let plot = published_tree(move || {
            custom_paint(size, |_, _| {})
                .accessibility_role(AxRole::Image)
                .accessibility_label("Plot")
        });
        assert!(
            with_role(&plot, AxRole::Image)
                .iter()
                .any(|n| n.name.as_deref() == Some("Plot")),
            "a declared custom-painted figure publishes; published {plot:#?}"
        );
        let silent = published_tree(move || custom_paint(size, |_, _| {}));
        assert!(
            with_role(&silent, AxRole::Image).is_empty(),
            "an undeclared custom paint publishes nothing; published {silent:#?}"
        );
    });
}
