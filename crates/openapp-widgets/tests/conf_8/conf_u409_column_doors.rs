//! U4-9 — ColumnView's remaining private item plumbing retires.
#![forbid(unsafe_code)]

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-shape-arm; mechanism=ColumnView uses child vertical viewports and per-column AX sets rather than a private offset vector and flattened positions
#[test]
fn no_private_column_offsets_or_flattened_ax_positions() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = "crates/openapp-widgets/src/column_view.rs";
    let src = std::fs::read_to_string(root.join(path)).expect("ColumnView source");
    let lexed = xtask::walk::lex(&src).expect("source-presence input must lex");
    let code = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    let findings: Vec<_> = [
        "scroll_y: Signal<Vec",
        "position: items.len(),",
        "fn fill_row_band(",
    ]
    .into_iter()
    .filter(|needle| code.contains(needle))
    .collect();
    assert!(
        findings.is_empty(),
        "[U4-9] {path} keeps private column plumbing: {findings:?}"
    );
}
