//! Pagination P2 — umbrella reachability / export smoke.
//!
//! An umbrella-only app (the CoWriter-on-OpenApp consumer) must be able to run
//! the whole P2 pagination ENGINE through `openapp::` paths alone: build a
//! document + page geometry, relayout a `DocLayoutIndex`, paginate it into
//! `PageAssignment`s, and NAME every contract type + field —
//! `DocPageLayout` / `PageAssignment` / `BlockSlice` and their query helpers.
//! Reverting any re-export leaves this file RED at compile time.

use openapp::{
    BlockSlice, BytePos, Color, DocCaret, DocLayoutIndex, DocPageLayout, PageAssignment, PageSetup,
    RichDocModel, TextStyle,
};

#[test]
fn p2_pagination_engine_names_and_matches_through_umbrella() {
    // Two paragraphs split by a hard page break.
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "page one body");
    let c = m.insert_page_break_after(DocCaret {
        block: 0,
        pos: BytePos(13),
    });
    m.insert_text(c, "page two body");

    let first = m.block(0).id();
    let third = m.block(2).id();

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &TextStyle::plain(14.0, Color::rgb(0, 0, 0)), 400.0);

    // The engine, named through the umbrella, with geometry echoes.
    let setup = PageSetup::default();
    let mut layout = DocPageLayout::new();
    // The gap is the INDEX's own (default 8.0) — `paginate` takes no gap
    // argument, so engine and index cannot disagree.
    layout.paginate(&idx, setup.clone());
    assert_eq!(layout.setup().column_count, setup.column_count);
    assert!(layout.column_width() > 0.0);

    // The hard break forced a second page.
    let pages: &[PageAssignment] = layout.pages();
    assert_eq!(pages.len(), 2);

    // Name the PageAssignment helpers + the BlockSlice fields through the
    // umbrella.
    assert_eq!(pages[0].first_block(), Some(first));
    assert_eq!(pages[0].last_block(), Some(first));
    assert!(pages[0].contains_block(first));
    assert!(!pages[0].contains_block(third));
    assert_eq!(pages[1].first_block(), Some(third));
    assert!((pages[0].y_offset_for_block(first).unwrap() - 0.0).abs() < 0.05);
    assert_eq!(pages[0].column_for_block(first), Some(0));

    let slice: &BlockSlice = pages[0].slice_for_block(first).expect("slice present");
    assert_eq!(slice.block, first);
    assert_eq!(slice.first_line, 0);
    assert_eq!(slice.column, 0);
    assert!(slice.height >= 0.0);
    assert!(!slice.is_continuation());
    assert!(pages[0].total_height() >= 0.0);

    assert_eq!(layout.page_for_block(third), Some(1));
    assert_eq!(layout.page_for_block_line(first, 0), Some(0));
}
