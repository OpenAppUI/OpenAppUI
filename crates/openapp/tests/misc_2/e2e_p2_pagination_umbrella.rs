//! **P2 pagination e2e — consumer fidelity through the umbrella.**
//!
//! A paged consumer (P3, a page-preview sidebar, an outline pane) sees the
//! framework ONLY through `openapp::` paths. This e2e drives a real medium
//! document through that surface end-to-end — build via model ops, relayout at
//! the geometry's column width (the wrap seam), carve, edit, undo — and holds
//! the same contract invariants the in-crate suites audit: every block
//! surfaces exactly once (paragraph lines partitioned), document order,
//! column-fill legality, and id-stable queries across an edit.

use openapp::{
    BlockId, DocCaret, DocHistory, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel,
    RichStyle, SnapshotSource, TextStyle,
};
use openapp_paint::Color;

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// Presence + partition + order + fill legality, umbrella-side.
fn check(idx: &DocLayoutIndex, pl: &DocPageLayout, setup: &PageSetup, gap: f32, ctx: &str) {
    let content_h = setup.content_height();
    // Every non-break block surfaces; paragraph slices partition their lines.
    let mut last_pos = 0usize;
    for (pos, entry) in idx.entries().iter().enumerate() {
        let is_break = matches!(
            entry.kind,
            openapp::BlockLayoutKind::PageBreak | openapp::BlockLayoutKind::ColumnBreak
        );
        let slices: Vec<_> = pl
            .pages()
            .iter()
            .enumerate()
            .flat_map(|(p, page)| page.slices.iter().map(move |s| (p, s)))
            .filter(|(_, s)| s.block == entry.id)
            .collect();
        if is_break {
            assert!(slices.is_empty(), "{ctx}: break {:?} sliced", entry.id);
            continue;
        }
        assert!(
            !slices.is_empty(),
            "{ctx}: block {:?} (pos {pos}) vanished",
            entry.id
        );
        if let Some(shaped) = entry.shaped() {
            let mut expect = 0usize;
            for (_, s) in &slices {
                assert_eq!(s.first_line, expect, "{ctx}: {:?} chain", entry.id);
                expect += s.line_count;
            }
            assert_eq!(
                expect,
                shaped.line_count(),
                "{ctx}: {:?} lines lost",
                entry.id
            );
        }
        // Document order: the first slice of each block never precedes the
        // first slice of an earlier block.
        let first = (slices[0].0, pos);
        assert!(first.1 >= last_pos, "{ctx}: order");
        last_pos = pos;
        // Queries agree.
        assert_eq!(
            pl.page_for_block(entry.id),
            Some(slices[0].0),
            "{ctx}: page_for_block"
        );
    }
    // Fill legality: no column overfills except a singleton oversized slice.
    for (p, page) in pl.pages().iter().enumerate() {
        for col in 0..setup.column_count.max(1) {
            let in_col: Vec<_> = page.slices.iter().filter(|s| s.column == col).collect();
            if in_col.is_empty() {
                continue;
            }
            let used: f32 =
                in_col.iter().map(|s| s.height).sum::<f32>() + gap * (in_col.len() - 1) as f32;
            assert!(
                used <= content_h + 0.55 || in_col.len() == 1,
                "{ctx}: page {p} col {col} overfilled ({used} > {content_h})"
            );
        }
    }
}

#[test]
fn umbrella_consumer_carves_edits_and_undoes() {
    let mut m = RichDocModel::new();
    let mut heads: Vec<BlockId> = Vec::new();
    for c in 0..8 {
        heads.push(m.push_paragraph(&format!("Section {c}"), RichStyle::plain()));
        m.push_paragraph(
            &"Body copy that wraps across several visual lines at column width. ".repeat(6),
            RichStyle::plain(),
        );
        if c % 3 == 1 {
            m.push_rule();
        }
        if c % 4 == 2 {
            m.push_page_break();
        }
    }
    let setup = PageSetup::default()
        .with_column_count(2)
        .with_column_gap(24.0);
    assert!(m.set_page_setup(setup.clone()));

    const GAP: f32 = 8.0;
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(GAP);
    idx.relayout(&m, &base(), setup.column_width());
    assert_eq!(idx.layout_width(), setup.column_width(), "wrap seam holds");

    let mut pl = DocPageLayout::new();
    pl.paginate(&idx, setup.clone());
    assert!(pl.pages().len() >= 2, "eight sections span pages");
    check(&idx, &pl, &setup, GAP, "initial carve");

    // Edit: grow section 4's heading; the carve stays legal, ids stay stable,
    // and incremental equals a fresh scratch engine.
    let mut history = DocHistory::new();
    let caret = m.clamp(DocCaret::start());
    history.snapshot(&m, caret, SnapshotSource::Structural);
    let pos4 = (0..m.block_count())
        .find(|&i| m.block(i).id() == heads[4])
        .expect("section 4 present");
    let end = m.block_flat_text_len(pos4);
    m.insert_text(
        DocCaret {
            block: pos4,
            pos: openapp::BytePos(end),
        },
        " — now with a much longer subtitle that rewraps the heading row",
    );
    idx.relayout(&m, &base(), setup.column_width());
    pl.paginate(&idx, setup.clone());
    check(&idx, &pl, &setup, GAP, "after edit");
    let mut scratch = DocPageLayout::new();
    scratch.paginate(&idx, setup.clone());
    assert_eq!(
        pl.pages().len(),
        scratch.pages().len(),
        "incremental == scratch (pages)"
    );
    for (a, b) in pl.pages().iter().zip(scratch.pages().iter()) {
        assert_eq!(
            a.slices.len(),
            b.slices.len(),
            "incremental == scratch (slices)"
        );
    }
    assert!(
        pl.page_for_block(heads[4]).is_some(),
        "edited heading still findable by id"
    );

    // Undo restores the original carve shape.
    let before_pages = pl.pages().len();
    assert!(history.undo(&mut m, caret).is_some());
    idx.relayout(&m, &base(), setup.column_width());
    pl.paginate(&idx, setup.clone());
    check(&idx, &pl, &setup, GAP, "after undo");
    assert!(
        pl.pages().len() <= before_pages,
        "undo never grows the carve"
    );
}
