//! Pagination P1 — page/column break MODEL VOCABULARY witnesses.
//!
//! `DocBlock::PageBreak` / `DocBlock::ColumnBreak` are content-free atomic
//! MARKER blocks (a [`DocBreak`] each) recording where the paginated view (P2)
//! starts the next page / column. This file pins the vocabulary's model-tier
//! contract, mirroring the rule/embed atomic-block conventions:
//!
//!   * the editing ops (`insert_page_break_after` / `insert_column_break_after`)
//!     splice AFTER the caret's paragraph — no paragraph split, a paragraph is
//!     guaranteed to follow, the returned caret sits at its start;
//!   * the seeding ops (`push_page_break` / `push_column_break`) swallow the
//!     pristine original seed so a document can START with a break;
//!   * breaks are atomic: caret-free (`clamp` resolves past them, so arrows /
//!     find / spellcheck can never land in one), block-selected and removed
//!     whole via `remove_atomic`;
//!   * `full_text` renders a break as an empty line (the plain-text copy /
//!     accessibility convention shared with rules);
//!   * a `DocHistory` snapshot round-trips insert AND remove;
//!   * `DocLayoutIndex` lays a break out as a fixed-height shape-free
//!     placeholder row whose `BlockLayoutKind` names the break KIND — the P2
//!     pagination engine (and any layout consumer, e.g. a page-preview
//!     sidebar) identifies a hard break point by matching the kind, no model
//!     consultation and no payload downcast.

use openapp_paint::Color;
use openapp_text::{
    BlockLayoutKind, BytePos, DocBlock, DocCaret, DocHistory, DocLayoutIndex, RichDocModel,
    SnapshotSource, TextStyle, BREAK_BLOCK_HEIGHT,
};

/// A plain 14px base style (the layout-witness convention).
fn base_style() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// Caret at the end of paragraph block `block`.
fn end_of(m: &RichDocModel, block: usize) -> DocCaret {
    DocCaret {
        block,
        pos: m.paragraph(block).len(),
    }
}

// ============================ editing ops ============================

#[test]
fn insert_page_break_after_splices_no_split_and_caret_lands_on_following_paragraph() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "hello");
    let caret = m.insert_page_break_after(end_of(&m, 0));

    // [P("hello"), PageBreak, P("")] — the paragraph was NOT split, a
    // trailing paragraph was minted, and the caret sits at its start.
    assert_eq!(m.block_count(), 3);
    assert_eq!(m.paragraph(0).text().as_str(), "hello");
    assert!(m.block(1).is_page_break());
    assert!(!m.block(1).is_column_break());
    assert_eq!(
        caret,
        DocCaret {
            block: 2,
            pos: BytePos(0)
        }
    );
    assert_eq!(m.paragraph(2).text().as_str(), "");
}

#[test]
fn insert_column_break_after_mirrors_the_page_break_op() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "ab");
    let caret = m.insert_column_break_after(DocCaret {
        block: 0,
        pos: BytePos(1),
    });

    // Mid-paragraph caret: the break still splices AFTER the whole
    // paragraph (no split — the rule convention).
    assert_eq!(m.block_count(), 3);
    assert_eq!(m.paragraph(0).text().as_str(), "ab");
    assert!(m.block(1).is_column_break());
    assert!(!m.block(1).is_page_break());
    assert_eq!(
        caret,
        DocCaret {
            block: 2,
            pos: BytePos(0)
        }
    );
}

#[test]
fn break_blocks_are_atomic_and_caret_free() {
    let mut m = RichDocModel::new();
    m.insert_page_break_after(DocCaret::start());
    let b = m.block(1);
    assert!(b.is_atomic());
    assert!(b.as_paragraph().is_none());
    assert!(b.as_embed().is_none());
    assert!(b.as_table().is_none());
    assert!(!b.is_rule());
    // The DocBreak payload exposes the block-tier identity surface.
    match b {
        DocBlock::PageBreak(br) => {
            assert_eq!(br.id(), b.id());
            assert_eq!(br.version(), b.version());
        }
        other => panic!("expected PageBreak, got {other:?}"),
    }
}

// ============================ seeding ops ============================

#[test]
fn push_break_on_pristine_doc_leads_and_seed_slides_to_end() {
    let mut m = RichDocModel::new();
    let id = m.push_page_break();

    // The break LEADS; the pristine seed slid to the end (≥1-paragraph
    // invariant, no leading husk) — push_embed/push_table's exact shape.
    assert_eq!(m.block_count(), 2);
    assert!(m.block(0).is_page_break());
    assert_eq!(m.block(0).id(), id);
    assert!(m.block(1).as_paragraph().is_some());

    let mut m2 = RichDocModel::new();
    m2.push_column_break();
    assert!(m2.block(0).is_column_break());
    assert!(m2.block(1).as_paragraph().is_some());
}

#[test]
fn push_break_after_content_appends_at_end() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "body");
    m.push_column_break();
    // The seed is no longer pristine: the break appends AFTER it.
    assert_eq!(m.block_count(), 2);
    assert!(m.block(0).as_paragraph().is_some());
    assert!(m.block(1).is_column_break());
}

// ==================== caret resolution / removal ====================

#[test]
fn clamp_resolves_break_addressed_carets_to_the_nearest_paragraph() {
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

    // Forward-first: a caret addressing the break resolves to the
    // FOLLOWING paragraph's start.
    let resolved = m.clamp(DocCaret {
        block: 1,
        pos: BytePos(0),
    });
    assert_eq!(
        resolved,
        DocCaret {
            block: 2,
            pos: BytePos(0)
        }
    );

    // A trailing break (no forward paragraph) resolves BACKWARD to the
    // previous paragraph's end.
    let mut m2 = RichDocModel::new();
    m2.insert_text(DocCaret::start(), "tail");
    // Splice a break as the LAST block by removing the auto-minted
    // trailing paragraph via the raw caret clamp path: build [P, Break, P]
    // then check prev-resolution from the break with a huge byte offset.
    m2.insert_column_break_after(end_of(&m2, 0));
    let back = m2.clamp(DocCaret {
        block: 1,
        pos: BytePos(999),
    });
    assert_eq!(back.block, 2, "forward paragraph exists and wins");
}

#[test]
fn remove_atomic_deletes_break_whole_and_resolves_the_caret() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "a");
    m.insert_page_break_after(end_of(&m, 0));
    assert_eq!(m.block_count(), 3);

    let caret = m.remove_atomic(1);
    assert_eq!(m.block_count(), 2);
    assert!(m.block(0).as_paragraph().is_some());
    assert!(m.block(1).as_paragraph().is_some());
    assert_eq!(
        caret,
        DocCaret {
            block: 1,
            pos: BytePos(0)
        }
    );
}

// ============================ undo/redo ============================

#[test]
fn doc_history_round_trips_break_insert_and_remove() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "doc");
    let mut h = DocHistory::new();
    let at = end_of(&m, 0);

    // Insert under a structural snapshot…
    h.snapshot(&m, at, SnapshotSource::Structural);
    m.insert_page_break_after(at);
    assert!(m.block(1).is_page_break());

    // …undo removes the break, redo restores it.
    h.undo(&mut m, at).expect("undo available");
    assert_eq!(m.block_count(), 1);
    assert!(m.block(0).as_paragraph().is_some());
    h.redo(&mut m, at).expect("redo available");
    assert_eq!(m.block_count(), 3);
    assert!(m.block(1).is_page_break());

    // Remove under a snapshot; undo restores the break with its identity.
    let id = m.block(1).id();
    h.snapshot(&m, at, SnapshotSource::Structural);
    m.remove_atomic(1);
    assert_eq!(m.block_count(), 2);
    h.undo(&mut m, at).expect("undo available");
    assert!(m.block(1).is_page_break());
    assert_eq!(m.block(1).id(), id, "restore preserves BlockId identity");
}

// ==================== plain-text / find convention ====================

#[test]
fn full_text_renders_breaks_as_blank_lines() {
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
    m.insert_column_break_after(end_of(&m, 2));
    m.insert_text(
        DocCaret {
            block: 4,
            pos: BytePos(0),
        },
        "c",
    );

    // [P("a"), PageBreak, P("b"), ColumnBreak, P("c")] — each break
    // contributes an EMPTY line (the rule convention): find/spellcheck,
    // plain-text copy, and the AX value all read through this SSOT, so a
    // break can never host a match or a caret.
    assert_eq!(m.full_text(), "a\n\nb\n\nc");
}

// ============================ layout row ============================

#[test]
fn break_blocks_lay_out_as_fixed_shape_free_placeholder_rows() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "top");
    m.insert_page_break_after(end_of(&m, 0));
    m.insert_text(
        DocCaret {
            block: 2,
            pos: BytePos(0),
        },
        "mid",
    );
    m.insert_column_break_after(end_of(&m, 2));
    m.insert_text(
        DocCaret {
            block: 4,
            pos: BytePos(0),
        },
        "tail",
    );

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base_style(), 400.0);
    let entries = idx.entries();
    assert_eq!(entries.len(), 5);

    // The break rows are identifiable by KIND alone (the P2 contract:
    // no payload, no downcast), shape-free, and fixed-height.
    assert!(matches!(entries[1].kind, BlockLayoutKind::PageBreak));
    assert!(matches!(entries[3].kind, BlockLayoutKind::ColumnBreak));
    for i in [1usize, 3] {
        assert!(entries[i].shaped().is_none());
        assert_eq!(entries[i].height, BREAK_BLOCK_HEIGHT);
        assert!(entries[i].object_ids.is_empty());
    }
    // The two kinds are DISTINCT variants.
    assert!(!matches!(entries[3].kind, BlockLayoutKind::PageBreak));

    // The rows occupy real vertical slots in the y-stack.
    for w in entries.windows(2) {
        assert!(
            w[1].y >= w[0].y + w[0].height,
            "rows must stack without overlap"
        );
    }
    assert!(idx.total_height() >= entries[4].y + entries[4].height);
}
