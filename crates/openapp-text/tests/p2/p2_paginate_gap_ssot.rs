//! **The pagination `block_gap` SSOT — the engine reads the index's own gap.**
//!
//! `DocPageLayout::paginate` used to take `block_gap: f32` as a THIRD
//! argument that the caller had to keep equal to the index's own
//! [`DocLayoutIndex::block_gap`]. Nothing enforced it: a disagreeing value
//! carved page geometry the measured index never had AND defeated the
//! incremental fast path (the `(setup, block_gap)` fingerprint mismatched
//! every call), both SILENTLY. The framework's own P2/P3 suites were
//! themselves passing `0.0` against default-gap (`8.0`) indices.
//!
//! The parameter is gone: `paginate(&index, setup)` sources the gap from the
//! index it is handed, so the two cannot disagree by construction.
//!
//! # Observables (band-aid immunity, AP#15)
//!
//! Real carve geometry, never a getter echo:
//!
//! 1. **The gap is charged from the index.** Two atomic blocks that fit one
//!    column with a `0.0` gap must NOT fit once the index stacks them with a
//!    gap wide enough to overflow — pagination reports 2 pages, and the
//!    engine was never told the gap directly.
//! 2. **A re-stacked index re-carves.** Changing the index's gap and
//!    relayouting changes the carve on the SAME engine instance — the
//!    incremental path sees the geometry change through the index.
//! 3. **`PageAssignment` gap arithmetic agrees with the index.** The second
//!    slice's `y_offset_for_block` equals `height + index.block_gap()`.
//! 4. **Source-presence guard.** `paginate`'s signature carries no
//!    `block_gap` parameter — the footgun cannot return by a later edit.
//!
//! # AP#18 revert-replay
//!
//! Restoring the `block_gap: f32` parameter (and the caller-supplied value)
//! re-REDs 1-3 the moment a caller passes a gap the index does not carry,
//! and re-REDs 4 immediately.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_text::{DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel, TextStyle};

/// A page tall enough for exactly two `RULE_BLOCK_HEIGHT` rules with no gap,
/// but only one once a wide gap is charged between them.
fn page(height: f32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(300.0)
        .with_page_height(height)
        .with_margin_top(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_margin_right(0.0)
        .with_column_count(1)
        .with_column_gap(0.0)
}

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// `RichDocModel::new` seeds one paragraph (block 0); two rules follow it.
/// The index stacks all three with `gap`.
fn two_rules(gap: f32) -> (RichDocModel, DocLayoutIndex) {
    let mut m = RichDocModel::new();
    m.push_rule();
    m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(gap);
    idx.relayout(&m, &base(), 300.0);
    (m, idx)
}

/// The summed height of every laid-out block — the content a gap-free column
/// must hold exactly.
fn stacked_height(idx: &DocLayoutIndex) -> f32 {
    idx.entries().iter().map(|e| e.height).sum()
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 1 — the charged gap comes from the index, not from the caller.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn carve_charges_the_index_block_gap() {
    // Gap-free: every block shares one column, with a hair to spare.
    let (_m, idx) = two_rules(0.0);
    let total = stacked_height(&idx);
    let setup = page(total + 1.0);

    let mut pl = DocPageLayout::new();
    pl.paginate(&idx, setup.clone());
    assert_eq!(
        pl.pages().len(),
        1,
        "gap-free: {total}pt of blocks fit a {}pt column",
        total + 1.0
    );

    // Same page, same blocks — but the index now stacks with a gap wide
    // enough that the last block no longer fits. The engine is told the
    // gap ONLY through the index.
    let (_m2, idx2) = two_rules(4.0);
    let mut pl2 = DocPageLayout::new();
    pl2.paginate(&idx2, setup.clone());
    assert!(
        pl2.pages().len() > 1,
        "the index's 4pt gaps must overflow the column — the engine reads the \
         gap from the index, so a caller cannot carve gap-blind geometry"
    );
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 2 — a re-stacked index re-carves on the SAME engine.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn restacking_the_index_recarves_the_live_engine() {
    let mut m = RichDocModel::new();
    m.push_rule();
    m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(0.0);
    idx.relayout(&m, &base(), 300.0);
    let setup = page(stacked_height(&idx) + 1.0);

    let mut pl = DocPageLayout::new();
    pl.paginate(&idx, setup.clone());
    assert_eq!(pl.pages().len(), 1, "gap-free baseline");

    // Widen the index's gap and relayout: the SAME engine must notice the
    // geometry change through the index and re-carve.
    idx.set_block_gap(4.0);
    idx.relayout(&m, &base(), 300.0);
    pl.paginate(&idx, setup.clone());
    assert!(
        pl.pages().len() > 1,
        "a gap change reaches the live engine through the index"
    );

    // ...and back again.
    idx.set_block_gap(0.0);
    idx.relayout(&m, &base(), 300.0);
    pl.paginate(&idx, setup.clone());
    assert_eq!(pl.pages().len(), 1, "the gap change is not sticky");
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 3 — PageAssignment y-arithmetic agrees with the index's gap.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn page_assignment_y_offsets_use_the_index_gap() {
    const GAP: f32 = 6.0;
    let (_m, idx) = two_rules(GAP);
    // One column tall enough to hold every block plus every gap.
    let mut pl = DocPageLayout::new();
    pl.paginate(&idx, page(stacked_height(&idx) + 4.0 * GAP + 10.0));

    let first = idx.entries()[0].id;
    let second_id = idx.entries()[1].id;
    let first_height = idx.entries()[0].height;
    let p0 = &pl.pages()[0];
    assert_eq!(
        p0.y_offset_for_block(first),
        Some(0.0),
        "first slice sits at the column top"
    );
    let second = p0
        .y_offset_for_block(second_id)
        .expect("the second block is placed on this page");
    assert!(
        (second - (first_height + idx.block_gap())).abs() < 0.001,
        "second slice y ({second}) == first height ({first_height}) + the \
         INDEX's gap ({}) — the assignment's gap arithmetic is the index's, \
         not a caller literal",
        idx.block_gap()
    );
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 4 — source-presence: the parameter is gone for good (AP#15).
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn paginate_signature_carries_no_block_gap_parameter() {
    let src = include_str!("../../src/doc_page_layout.rs");
    let sig_start = src
        .find("pub fn paginate(")
        .expect("`pub fn paginate(` must exist in doc_page_layout.rs");
    let sig_end = src[sig_start..]
        .find(')')
        .expect("the signature must close")
        + sig_start;
    let sig = &src[sig_start..=sig_end];

    assert!(
        !sig.contains("block_gap"),
        "`paginate` must NOT take a block_gap parameter — the gap is the \
         index's SSOT (`DocLayoutIndex::block_gap`). Found: {sig}"
    );
    assert!(
        sig.contains("index: &DocLayoutIndex"),
        "`paginate` must take the index it sources the gap from. Found: {sig}"
    );
}
