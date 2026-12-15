//! Pagination P1 — umbrella reachability / export smoke.
//!
//! An umbrella-only app (the CoWriter-on-OpenApp consumer) must be able to
//! NAME the whole P1 pagination vocabulary through `openapp::` paths alone:
//! the break ops + `DocBreakKind` tags, the `BlockLayoutKind::PageBreak` /
//! `ColumnBreak` layout kinds + `BREAK_BLOCK_HEIGHT`, and the model-carried
//! `PageSetup` geometry with its sanitizing setter. Reverting any re-export
//! leaves this file RED at compile time.

use openapp::{
    BlockLayoutKind, BytePos, Color, DocBreakKind, DocCaret, DocHistory, DocLayoutIndex, PageSetup,
    RichDocModel, SnapshotSource, TextStyle,
};
// `BREAK_BLOCK_HEIGHT` left the umbrella (card api-tuning-consts, policy P11);
// it is read off the sub-crate path as the value oracle for the break row.
use openapp_text::BREAK_BLOCK_HEIGHT;

#[test]
fn p1_pagination_surface_names_and_matches_through_umbrella() {
    // Break vocabulary — ops, predicates, kind tags.
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "page one");
    let c = m.insert_page_break_after(DocCaret {
        block: 0,
        pos: BytePos(8),
    });
    m.insert_text(c, "col a");
    m.insert_column_break_after(c);
    assert!(m.block(1).is_page_break());
    assert_eq!(m.block(1).break_kind(), Some(DocBreakKind::Page));
    assert_eq!(m.block(3).break_kind(), Some(DocBreakKind::Column));

    // Clipboard carrier: the slice names breaks through the umbrella too.
    let slice = m.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 4,
            pos: BytePos(0),
        },
    );
    assert!(slice.has_breaks());
    assert_eq!(slice.breaks().next(), Some((9, DocBreakKind::Page)));

    // Layout rows: kinds matchable + the exported height constant.
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &TextStyle::plain(14.0, Color::rgb(0, 0, 0)), 400.0);
    let kinds: Vec<bool> = idx
        .entries()
        .iter()
        .map(|e| {
            matches!(
                e.kind,
                BlockLayoutKind::PageBreak | BlockLayoutKind::ColumnBreak
            )
        })
        .collect();
    assert_eq!(kinds, [false, true, false, true, false]);
    assert_eq!(idx.entries()[1].height, BREAK_BLOCK_HEIGHT);

    // Page geometry: model-carried, sanitizing setter, content helpers.
    let ps = PageSetup::default().with_column_count(2);
    assert!(m.set_page_setup(ps.clone()));
    assert_eq!(m.page_setup().column_count, 2);
    assert!(m.page_setup().content_width() > 0.0);
    assert!(!m.set_page_setup(ps.with_page_width(f32::NAN)));
}

/// The history tier is nameable umbrella-only, and the snapshot protocol the
/// model `set_*` rustdocs prescribe ("record a `SnapshotSource::Structural`
/// [`DocHistory`] snapshot BEFORE calling") actually round-trips a
/// `set_page_setup` edit through undo — the CoWriter G27 gap.
#[test]
fn p1_doc_history_snapshot_protocol_through_umbrella() {
    let mut m = RichDocModel::new();
    let at = DocCaret::start();
    let mut h = DocHistory::new();

    h.snapshot(&m, at, SnapshotSource::Structural);
    let wide = PageSetup::default()
        .with_page_width(842.0)
        .with_page_height(595.0);
    assert!(m.set_page_setup(wide.clone()));
    assert_eq!(m.page_setup().page_width, 842.0);
    assert_eq!(h.undo_len(), 1);

    assert_eq!(h.undo(&mut m, at), Some(at));
    assert_eq!(m.page_setup(), PageSetup::default());
    assert_eq!(h.redo_len(), 1);

    assert_eq!(h.redo(&mut m, at), Some(at));
    assert_eq!(m.page_setup(), wide);
}
