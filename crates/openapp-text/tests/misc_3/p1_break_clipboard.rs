//! Pagination P1 — page/column breaks in the clipboard carrier.
//!
//! A [`DocClipSlice`] captures forced breaks strictly inside the copied
//! range as `(byte_offset, DocBreakKind)` pairs (the offset names the `\n`
//! join FOLLOWING the break's empty plain-text contribution), and
//! [`RichDocModel::insert_slice`] re-materializes a real break block at
//! that join instead of a second paragraph split. Plain text keeps the
//! blank-line convention verbatim (`"a\n\nb"` — external apps see exactly
//! what they saw before), and `has_breaks()` is the widget's rich-path
//! trigger so a break-only unstyled selection does not degrade to a blank
//! line on internal paste.
//!
//! Rules / embeds / tables keep the recorded v1 stance (degrade to their
//! blank line) — breaks are payload-free, hence the first atomic blocks
//! cheap enough to round-trip; `rule_between_still_degrades_to_blank_line`
//! pins that the new capture arm did not silently widen it.

use openapp_text::{BytePos, DocBreakKind, DocCaret, RichDocModel};

/// Caret at the end of paragraph block `block`.
fn end_of(m: &RichDocModel, block: usize) -> DocCaret {
    DocCaret {
        block,
        pos: m.paragraph(block).len(),
    }
}

/// `[P("a"), PageBreak, P("b")]`, returning `(model, start_of_a, end_of_b)`.
fn doc_with_page_break() -> (RichDocModel, DocCaret, DocCaret) {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "a");
    m.insert_page_break_after(end_of(&m, 0));
    m.insert_text(
        DocCaret {
            block: 2,
            pos: BytePos(0),
        },
        "b",
    );
    (
        m,
        DocCaret::start(),
        DocCaret {
            block: 2,
            pos: BytePos(1),
        },
    )
}

#[test]
fn slice_captures_break_and_keeps_the_blank_line_plain_text() {
    let (m, a, b) = doc_with_page_break();
    let slice = m.slice_in_range(a, b);

    // Plain text is byte-identical to the pre-P1 convention…
    assert_eq!(slice.text(), "a\n\nb");
    // …and the break rides alongside: offset 2 is the `\n` join following
    // the break's empty contribution.
    assert!(slice.has_breaks());
    assert_eq!(
        slice.breaks().collect::<Vec<_>>(),
        vec![(2, DocBreakKind::Page)]
    );
    assert!(!slice.has_objects());
}

#[test]
fn break_free_slice_reports_no_breaks() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "plain");
    let slice = m.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 0,
            pos: BytePos(5),
        },
    );
    assert!(!slice.has_breaks());
    assert_eq!(slice.breaks().count(), 0);
}

#[test]
fn insert_slice_round_trips_a_page_break_into_a_fresh_document() {
    let (src, a, b) = doc_with_page_break();
    let slice = src.slice_in_range(a, b);

    let mut dst = RichDocModel::new();
    let caret = dst.insert_slice(DocCaret::start(), &slice);

    // [P("a"), PageBreak, P("b")] — the break re-materialized as a REAL
    // block, not a blank paragraph; the caret sits after the pasted "b".
    assert_eq!(dst.block_count(), 3);
    assert_eq!(dst.paragraph(0).text().as_str(), "a");
    assert!(dst.block(1).is_page_break());
    assert_eq!(dst.paragraph(2).text().as_str(), "b");
    assert_eq!(
        caret,
        DocCaret {
            block: 2,
            pos: BytePos(1)
        }
    );
    assert_eq!(dst.full_text(), "a\n\nb");
}

#[test]
fn insert_slice_mid_paragraph_splits_around_the_break() {
    let (src, a, b) = doc_with_page_break();
    let slice = src.slice_in_range(a, b);

    let mut dst = RichDocModel::new();
    dst.insert_text(DocCaret::start(), "xyz");
    // Paste between "xy" and "z".
    dst.insert_slice(
        DocCaret {
            block: 0,
            pos: BytePos(2),
        },
        &slice,
    );

    // [P("xya"), PageBreak, P("bz")] — the word-processor mid-paragraph
    // break-paste shape: head merges left, tail merges right, the break
    // sits between the split halves.
    assert_eq!(dst.block_count(), 3);
    assert_eq!(dst.paragraph(0).text().as_str(), "xya");
    assert!(dst.block(1).is_page_break());
    assert_eq!(dst.paragraph(2).text().as_str(), "bz");
}

#[test]
fn column_break_kind_round_trips_distinctly() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "a");
    m.insert_column_break_after(end_of(&m, 0));
    m.insert_text(
        DocCaret {
            block: 2,
            pos: BytePos(0),
        },
        "b",
    );
    let slice = m.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 2,
            pos: BytePos(1),
        },
    );
    assert_eq!(
        slice.breaks().collect::<Vec<_>>(),
        vec![(2, DocBreakKind::Column)]
    );

    let mut dst = RichDocModel::new();
    dst.insert_slice(DocCaret::start(), &slice);
    assert!(dst.block(1).is_column_break());
    assert!(!dst.block(1).is_page_break());
}

#[test]
fn multiple_breaks_round_trip_in_order() {
    // [P("a"), PageBreak, P(""), ColumnBreak, P("b")] — two breaks of
    // different kinds (with the op-guaranteed paragraph between) each ride
    // their own join and re-materialize in document order with their kinds
    // intact.
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "a");
    m.insert_page_break_after(end_of(&m, 0));
    m.insert_column_break_after(DocCaret {
        block: 2,
        pos: BytePos(0),
    });
    m.insert_text(
        DocCaret {
            block: 4,
            pos: BytePos(0),
        },
        "b",
    );
    // [P("a"), PB, P(""), CB, P("b")]
    let slice = m.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 4,
            pos: BytePos(1),
        },
    );
    assert_eq!(slice.text(), "a\n\n\n\nb");
    assert_eq!(
        slice.breaks().collect::<Vec<_>>(),
        vec![(2, DocBreakKind::Page), (4, DocBreakKind::Column)]
    );

    let mut dst = RichDocModel::new();
    dst.insert_slice(DocCaret::start(), &slice);
    assert_eq!(dst.block_count(), 5);
    assert!(dst.block(1).is_page_break());
    assert_eq!(dst.paragraph(2).text().as_str(), "");
    assert!(dst.block(3).is_column_break());
    assert_eq!(dst.full_text(), m.full_text());
}

#[test]
fn rule_between_still_degrades_to_blank_line() {
    // Internal paste preserves the native atomic carrier; external plain text
    // has the blank line.
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "a");
    m.insert_rule_after(end_of(&m, 0));
    m.insert_text(
        DocCaret {
            block: 2,
            pos: BytePos(0),
        },
        "b",
    );
    let slice = m.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 2,
            pos: BytePos(1),
        },
    );
    assert_eq!(slice.text(), "a\n\nb");
    assert!(!slice.has_breaks());

    let mut dst = RichDocModel::new();
    dst.insert_slice(DocCaret::start(), &slice);
    assert_eq!(dst.block_count(), 3);
    assert!(
        dst.block(1).is_rule(),
        "native rich clipboard preserves the rule block"
    );
    assert_eq!(slice.to_plain_text(|_| unreachable!()), "a\n\nb");
    assert_eq!(dst.full_text(), "a\n\nb");
}

#[test]
fn to_plain_text_renders_breaks_as_newlines() {
    let (m, a, b) = doc_with_page_break();
    let slice = m.slice_in_range(a, b);
    // No objects → the describe closure is never called; the plain text IS
    // the blank-line convention external apps get.
    assert_eq!(slice.to_plain_text(|_| unreachable!()), "a\n\nb");
}
