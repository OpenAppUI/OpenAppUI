//! U4-2b: one mounted Breadcrumb item vocabulary, no raw position-keyed AX.
#![forbid(unsafe_code)]
#[test]
fn breadcrumb_uses_the_shared_item_doors() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/breadcrumb.rs"),
    )
    .unwrap();
    let lexed = xtask::walk::lex(&source).expect("source-presence input must lex");
    let code = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    let mut failures = Vec::new();
    for retired in [
        "hovered_segment:",
        "if let UiEvent::MouseMove",
        "key as usize",
        "openapp_a11y::AxItem::new(",
    ] {
        if code.contains(retired) {
            failures.push(format!("retains {retired}"));
        }
    }
    for shared in [
        "ItemHost::new(",
        "ItemGeometry::rects(",
        "openapp_widget::paint_item(",
        "openapp_widget::ax_item(",
        "openapp_widget::ax_items(",
        "openapp_widget::row_of_ax_key(",
    ] {
        if !code.contains(shared) {
            failures.push(format!("missing {shared}"));
        }
    }
    assert!(
        failures.is_empty(),
        "[U4-2b] Breadcrumb item migration incomplete: {}",
        failures.join("; ")
    );
}
