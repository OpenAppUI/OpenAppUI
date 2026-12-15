//! U4-10: the shared key table and borrowed authoritative selection binding.
#![forbid(unsafe_code)]

// SEAM-TEST-TAXONOMY: cell=KEYBOARD × L2; kind=source-shape-arm; mechanism=RowStep owns the declared-axis key table, existing vertical navigation delegates after its searchable prelude, and a scoped cursor can publish through a host's ordinary selection writer
#[test]
fn the_axis_table_and_scoped_cursor_are_shared() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source =
        std::fs::read_to_string(root.join("crates/openapp-widgets/src/row_cursor.rs")).unwrap();
    let lexed = xtask::walk::lex(&source).expect("source-presence input must lex");
    let code = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    for required in [
        "fn for_axis_key(",
        "Self::for_axis_key(",
        "RowCursor<'a",
        "Fn(Option<K>) + 'a",
    ] {
        assert!(
            code.contains(required),
            "[U4-10] missing shared cursor foundation: {required}"
        );
    }
}
