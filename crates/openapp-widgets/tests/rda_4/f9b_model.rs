//! Semantic F9b controls after the real metadata/command producer.
use openapp_text::{RichDocModel, RichStyle};
fn model() -> RichDocModel {
    let mut model = RichDocModel::new();
    model.push_table(4, 2);
    model.push_paragraph("sibling", RichStyle::plain());
    model
}
#[test]
fn header_count_is_normalized_and_invalid_or_unchanged_writes_are_revision_silent() {
    let mut m = model();
    assert_eq!(m.block(0).as_table().unwrap().header_rows(), 0);
    let sibling = m.block(1).version();
    let before = m.version();
    assert!(m.set_table_header_rows(0, 2));
    assert!(m.version() > before);
    assert_eq!(m.block(0).as_table().unwrap().header_rows(), 2);
    assert_eq!(m.block(1).version(), sibling);
    assert!(m.set_table_header_rows(0, u32::MAX));
    assert_eq!(m.block(0).as_table().unwrap().header_rows(), 4);
    let version = m.version();
    let table = m.block(0).version();
    assert!(m.set_table_header_rows(0, 99));
    assert!(!m.set_table_header_rows(1, 2));
    assert!(!m.set_table_header_rows(999, 2));
    assert_eq!(m.version(), version);
    assert_eq!(m.block(0).version(), table);
    assert_eq!(m.block(1).version(), sibling);
}
#[test]
fn insert_inside_prefix_joins_it_boundary_insert_is_body_and_delete_shrinks_only_overlap() {
    let mut m = model();
    let header = m.block(0).as_table().unwrap().row_id(1).unwrap();
    assert!(m.set_table_header_rows(0, 2));
    assert!(m.insert_row(0, 1));
    assert_eq!(m.block(0).as_table().unwrap().header_rows(), 3);
    assert_eq!(m.block(0).as_table().unwrap().row_index(header), Some(2));
    assert!(m.insert_row(0, 3));
    assert_eq!(
        m.block(0).as_table().unwrap().header_rows(),
        3,
        "prefix-end insert is body"
    );
    assert!(m.delete_row(0, 3));
    assert_eq!(
        m.block(0).as_table().unwrap().header_rows(),
        3,
        "delete body leaves prefix intact"
    );
    assert!(m.delete_row(0, 1));
    assert_eq!(m.block(0).as_table().unwrap().header_rows(), 2);
    assert_eq!(m.block(0).as_table().unwrap().row_index(header), Some(1));
    assert!(m.set_table_header_rows(0, 0));
    assert!(m.insert_row(0, 0));
    assert_eq!(
        m.block(0).as_table().unwrap().header_rows(),
        0,
        "default0 stays0"
    );
}
#[test]
fn native_deep_snapshot_preserves_original_header_metadata_and_row_identity() {
    let mut m = model();
    assert!(m.set_table_header_rows(0, 2));
    let snapshot = m.clone();
    let original = snapshot.block(0).as_table().unwrap().row_id(0);
    assert!(m.set_table_header_rows(0, 0));
    assert!(m.delete_row(0, 0));
    assert_eq!(snapshot.block(0).as_table().unwrap().header_rows(), 2);
    assert_eq!(snapshot.block(0).as_table().unwrap().row_id(0), original);
    assert_eq!(snapshot.block(0).as_table().unwrap().rows(), 4);
    assert_eq!(m.block(0).as_table().unwrap().header_rows(), 0);
}
