//! Row policy stays with original model rows and the existing managed owner.
use openapp_text::{RichDocModel, RichStyle, SharedRichDocModel};
fn model() -> RichDocModel {
    let mut m = RichDocModel::new();
    m.push_table(3, 2);
    m.push_paragraph("sibling", RichStyle::plain());
    m
}
#[test]
fn valid_rows_default_to_split_and_invalid_or_same_policy_writes_are_revision_silent() {
    let mut m = model();
    let t = m.block(0).as_table().unwrap();
    assert!((0..3).all(|r| t.row_can_split(r)));
    assert!(!t.row_can_split(3));
    assert!(!t.row_can_split(u32::MAX));
    let sibling = m.block(1).version();
    let before = m.version();
    assert!(m.set_table_row_can_split(0, 1, false));
    assert!(m.version() > before);
    let t = m.block(0).as_table().unwrap();
    assert!(!t.row_can_split(1));
    assert!(t.row_can_split(0));
    assert!(t.row_can_split(2));
    assert_eq!(t.row_version(1), m.block(0).version());
    assert_eq!(m.block(1).version(), sibling);
    let v = m.version();
    assert!(m.set_table_row_can_split(0, 1, false));
    for table in [1, 2, usize::MAX] {
        assert!(!m.set_table_row_can_split(table, 1, false));
    }
    for row in [3, u32::MAX] {
        assert!(!m.set_table_row_can_split(0, row, false));
    }
    assert_eq!(m.version(), v);
    assert_eq!(m.block(1).version(), sibling);
    assert!(m.set_table_row_can_split(0, 1, true));
    assert!(m.version() > v);
}
#[test]
fn original_row_policy_survives_clone_insert_delete_and_new_rows_start_splittable() {
    let mut m = model();
    let id = m.block(0).as_table().unwrap().row_id(1).unwrap();
    assert!(m.set_table_row_can_split(0, 1, false));
    let snapshot = m.clone();
    assert!(m.insert_row(0, 1));
    let t = m.block(0).as_table().unwrap();
    assert_eq!(t.row_index(id), Some(2));
    assert!(t.row_can_split(1));
    assert!(!t.row_can_split(2));
    assert!(m.delete_row(0, 0));
    let t = m.block(0).as_table().unwrap();
    assert_eq!(t.row_index(id), Some(1));
    assert!(!t.row_can_split(1));
    assert!(m.insert_col(0, 0));
    assert!(m.delete_col(0, 1));
    assert!(!m.block(0).as_table().unwrap().row_can_split(1));
    assert!(m.set_table_row_can_split(0, 1, true));
    let t = snapshot.block(0).as_table().unwrap();
    assert_eq!(t.row_id(1), Some(id));
    assert!(!t.row_can_split(1));
    assert_eq!(t.rows(), 3);
    assert!(m.delete_row(0, 1));
    assert!(m.insert_row(0, 1));
    let t = m.block(0).as_table().unwrap();
    assert!(t.row_index(id).is_none());
    assert!(t.row_can_split(1));
}
#[test]
fn managed_edit_publishes_only_real_original_row_policy_changes() {
    let m = SharedRichDocModel::new(model());
    let before = m.borrow_untracked().version();
    {
        let mut edit = m.borrow_mut();
        assert!(edit.set_table_row_can_split(0, 2, false));
    }
    let changed = m.borrow_untracked().version();
    assert!(changed > before);
    {
        let mut edit = m.borrow_mut();
        assert!(edit.set_table_row_can_split(0, 2, false));
        assert!(!edit.set_table_row_can_split(0, 3, false));
    }
    assert_eq!(m.borrow_untracked().version(), changed);
    assert!(!m
        .borrow_untracked()
        .block(0)
        .as_table()
        .unwrap()
        .row_can_split(2));
}
