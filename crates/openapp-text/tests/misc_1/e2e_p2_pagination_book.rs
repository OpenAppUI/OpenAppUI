//! **P2 pagination e2e — book-scale document, full invariant audit.**
//!
//! Builds a deterministic ~30-chapter "book" (hundreds of blocks: multi-line
//! multi-script paragraphs, rules, embeds incl. a guaranteed OVERSIZED one,
//! multi-row tables, empty paragraphs, scattered forced page/column breaks)
//! and drives it through the real stack — model ops → [`DocLayoutIndex`]
//! relayout at the geometry's [`PageSetup::column_width`] → [`DocPageLayout`]
//! — then audits the ENTIRE carve against the contract invariants
//! (`e2e_p2_common::audit`): every block surfaces, paragraph slices partition
//! their lines, document order + column-major fill, fill legality with the
//! sanctioned singleton overflow, break advancement, and query coherence.
//!
//! A geometry matrix re-carves the same book under US-Letter/A4/pocket pages ×
//! 1–3 columns × gutter and block-gap variants — the invariants must hold for
//! every cell, and the page counts must react sanely (more content height ⇒
//! not more pages).

#[allow(unused_imports)]
use crate::e2e_p2_common;

use e2e_p2_common::{assert_pages_eq, audit, base, build_book, Rng};
use openapp_text::{DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel};

/// The geometry matrix: (label, setup, block_gap).
fn geometries() -> Vec<(&'static str, PageSetup, f32)> {
    let letter = PageSetup::default();
    let letter2 = (letter.clone()).with_column_count(2).with_column_gap(24.0);
    let a4_2col = (letter.clone())
        .with_page_width(595.0)
        .with_page_height(842.0)
        .with_column_count(2)
        .with_column_gap(18.0);
    let pocket = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(240.0)
        .with_page_height(320.0)
        .with_margin_top(16.0)
        .with_margin_right(16.0)
        .with_margin_bottom(16.0)
        .with_margin_left(16.0)
        .with_column_count(1)
        .with_column_gap(0.0);
    let broadsheet3 = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(900.0)
        .with_page_height(600.0)
        .with_margin_top(24.0)
        .with_margin_right(24.0)
        .with_margin_bottom(24.0)
        .with_margin_left(24.0)
        .with_column_count(3)
        .with_column_gap(30.0);
    vec![
        ("letter-1col-gap0", letter, 0.0),
        ("letter-2col-gap8", letter2, 8.0),
        ("a4-2col-gap8", a4_2col, 8.0),
        ("pocket-1col-gap4", pocket, 4.0),
        ("broadsheet-3col-gap8", broadsheet3, 8.0),
    ]
}

#[test]
fn book_paginates_legally_across_the_geometry_matrix() {
    let mut m = RichDocModel::new();
    let mut rng = Rng(0xB00C);
    let anchor = build_book(&mut m, 30, &mut rng);
    assert!(
        m.block_count() > 120,
        "book is book-sized ({} blocks)",
        m.block_count()
    );

    let mut page_counts = Vec::new();
    for (label, setup, gap) in geometries() {
        assert!(
            m.set_page_setup(setup.clone()) || m.page_setup() == setup,
            "{label}: setup accepted"
        );
        let mut idx = DocLayoutIndex::new();
        idx.set_block_gap(gap);
        // The wrap-width seam: paragraphs wrap at COLUMN width.
        idx.relayout(&m, &base(), setup.column_width());
        assert_eq!(
            idx.layout_width(),
            setup.column_width(),
            "{label}: wrap seam"
        );

        let mut pl = DocPageLayout::new();
        idx.set_block_gap(gap);
        pl.paginate(&idx, setup.clone());

        audit(&idx, &pl, setup, gap, label);
        assert!(
            pl.pages().len() >= 4,
            "{label}: a 30-chapter book must span several pages (got {})",
            pl.pages().len()
        );
        assert!(
            pl.page_for_block(anchor).is_some(),
            "{label}: the chapter-0 anchor is findable by id"
        );
        page_counts.push((label, pl.pages().len()));
    }

    // Sanity across the matrix: the pocket page (smallest content box, single
    // column) needs the most pages of the single-column geometries.
    let letter1 = page_counts
        .iter()
        .find(|(l, _)| *l == "letter-1col-gap0")
        .unwrap()
        .1;
    let pocket = page_counts
        .iter()
        .find(|(l, _)| *l == "pocket-1col-gap4")
        .unwrap()
        .1;
    assert!(
        pocket > letter1,
        "pocket pages ({pocket}) must outnumber letter pages ({letter1})"
    );
}

#[test]
fn book_carve_is_deterministic_and_incremental_noop_is_free() {
    let mut m = RichDocModel::new();
    let mut rng = Rng(0xB0_0C02);
    build_book(&mut m, 18, &mut rng);

    let setup = PageSetup::default()
        .with_column_count(2)
        .with_column_gap(24.0);
    assert!(m.set_page_setup(setup.clone()));
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(8.0);
    idx.relayout(&m, &base(), setup.column_width());

    // Two independent engines agree slice-for-slice…
    let mut a = DocPageLayout::new();
    let mut b = DocPageLayout::new();
    idx.set_block_gap(8.0);
    a.paginate(&idx, setup.clone());
    idx.set_block_gap(8.0);
    b.paginate(&idx, setup.clone());
    assert_pages_eq(&a, &b, "independent scratch carves");

    // …and an unchanged repaginate (the fingerprint fast path) is identical.
    idx.set_block_gap(8.0);
    a.paginate(&idx, setup.clone());
    assert_pages_eq(&a, &b, "no-edit repaginate");
    audit(&idx, &a, setup, 8.0, "deterministic-carve");
}
