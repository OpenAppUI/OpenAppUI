//! U4-2 a: three strips enter the same item pointer/paint/AX doors.
#![forbid(unsafe_code)]
// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-shape-arm; mechanism=SegmentedControl, RadioGroup and TabPanel use ItemHost/paint_item/ax_item/row_of_ax_key and retire private hover/hit and raw AX identities
#[test]
fn the_three_strips_use_the_shared_item_doors() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut findings = Vec::new();
    for file in [
        "segmented_control/mod.rs",
        "radio.rs",
        "tab_panel.rs",
        "item_choice.rs",
    ] {
        let source = std::fs::read_to_string(root.join(file)).unwrap();
        let lexed = xtask::walk::lex(&source).expect("source-presence input must lex");
        let code = lexed
            .without_comments()
            .lines()
            .collect::<Vec<_>>()
            .join("\n");
        for forbidden in [
            "hovered_segment:",
            "hovered_option:",
            "hovered_tab:",
            "UiEvent::MouseMove",
            "openapp_a11y::AxItem::new(",
            "key as usize",
        ] {
            if code.contains(forbidden) {
                findings.push(format!("{file}: private {forbidden}"));
            }
        }
        let doors: &[&str] = match file {
            "segmented_control/mod.rs" | "radio.rs" => &[
                "crate::item_choice::ItemChoice for",
                "crate::item_choice::mount(self, mount)",
                "crate::item_choice::actions(self, target)",
                "crate::item_choice::handle(self, ctx, event)",
                "crate::item_choice::accessibility_items(",
                "paint_item(",
            ],
            "item_choice.rs" => &["ItemHost::new(", "ax_item(", "row_of_ax_key("],
            _ => &[
                "ItemHost::new(",
                "paint_item(",
                "ax_item(",
                "row_of_ax_key(",
            ],
        };
        for &door in doors {
            if !code.contains(door) {
                findings.push(format!("{file}: missing {door}"));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[U4-2 a] strip item copies remain: {}",
        findings.join("; ")
    );
}
