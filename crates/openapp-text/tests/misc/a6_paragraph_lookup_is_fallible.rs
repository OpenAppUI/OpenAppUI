//! A document's paragraphs and blocks can be looked up without a panic.
//!
//! The defect this pins: `RichDocModel::paragraph(idx)` panics on any
//! structural block (a table, a rule, a page break, an embed) and `block(idx)`
//! panics out of range, so an app walking `0..block_count()` had no fallible
//! door except `block(idx).as_paragraph()`, which still panics past the end.
//!
//! Invariant: `get_block(i)` is `Some` exactly for `i < block_count()`, and
//! `get_paragraph(i)` is `Some` exactly where that block is a paragraph — the
//! same answer the panicking accessors give wherever they do not panic.

#![forbid(unsafe_code)]

use openapp_text::{BytePos, DocCaret, RichDocModel};

/// paragraph, table, paragraph, rule, paragraph.
fn mixed_doc() -> RichDocModel {
    let mut doc = RichDocModel::new();
    let after_table = doc.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        1,
        2,
    );
    doc.insert_rule_after(after_table);
    doc
}

#[test]
fn walking_every_block_never_panics() {
    let doc = mixed_doc();
    let count = doc.block_count();
    assert!(
        count >= 5,
        "the fixture mixes paragraphs and structural blocks ({count} blocks)"
    );
    let mut structural = 0;
    for i in 0..count {
        let block = doc
            .get_block(i)
            .expect("every index below block_count has a block");
        match doc.get_paragraph(i) {
            Some(paragraph) => {
                assert!(block.as_paragraph().is_some(), "block {i} is a paragraph");
                assert_eq!(paragraph.id(), doc.paragraph(i).id());
            }
            None => {
                assert!(block.as_paragraph().is_none(), "block {i} is structural");
                structural += 1;
            }
        }
    }
    assert_eq!(
        structural, 2,
        "the table and the rule answer None, not a panic"
    );
}

#[test]
fn out_of_range_answers_none() {
    let doc = mixed_doc();
    let end = doc.block_count();
    assert!(doc.get_block(end).is_none());
    assert!(doc.get_paragraph(end).is_none());
    assert!(doc.get_block(usize::MAX).is_none());
    assert!(doc.get_paragraph(usize::MAX).is_none());
}
