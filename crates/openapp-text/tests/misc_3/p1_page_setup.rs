//! Pagination P1 — `PageSetup` page-geometry witnesses.
//!
//! `PageSetup` is MODEL-CARRIED document state on [`RichDocModel`] (page
//! extent, margins, column count/gap — typographic points): serialized
//! with the document by consumers, mutated as an undoable edit (an app's
//! AI `set_margins` tool), snapshot for free by `DocHistory`'s
//! `model.clone()` and carried back by `restore`. This file pins:
//!
//!   * the US-Letter/1in/single-column default + the content-extent
//!     helpers;
//!   * `set_page_setup`'s sanitizing contract — garbage (non-finite
//!     fields, non-positive page extents, margins consuming a whole page
//!     axis) REJECTS the write whole; recoverable slop (negative margins
//!     / gap, `column_count == 0`) is repaired; a same-value write is
//!     version-silent;
//!   * the undo/redo round-trip through `DocHistory` — the exact leg a
//!     naive `restore` (blocks-only) would silently drop.

use openapp_text::{
    DocCaret, DocHistory, PageSetup, RichDocModel, SnapshotSource, MAX_COLUMN_COUNT,
};

#[test]
fn default_is_us_letter_one_inch_margins_single_column() {
    let ps = PageSetup::default();
    assert_eq!(ps.page_width, 612.0);
    assert_eq!(ps.page_height, 792.0);
    assert_eq!(
        (
            ps.margin_top,
            ps.margin_right,
            ps.margin_bottom,
            ps.margin_left
        ),
        (72.0, 72.0, 72.0, 72.0)
    );
    assert_eq!(ps.column_count, 1);
    assert_eq!(ps.column_gap, 24.0);
    // Content extents: 8.5in − 2in = 6.5in = 468pt; 11in − 2in = 9in = 648pt.
    assert_eq!(ps.content_width(), 468.0);
    assert_eq!(ps.content_height(), 648.0);
    // A fresh model carries the default.
    assert_eq!(RichDocModel::new().page_setup(), ps);
}

#[test]
fn set_page_setup_stores_and_bumps_version_once() {
    let mut m = RichDocModel::new();
    let v0 = m.version();
    let ps = PageSetup::default()
        .with_margin_top(36.0)
        .with_column_count(2);
    assert!(m.set_page_setup(ps.clone()));
    assert_eq!(m.page_setup(), ps);
    assert_eq!(m.version(), v0 + 1);

    // Same-value write: version-silent (no phantom damage).
    assert!(m.set_page_setup(ps.clone()));
    assert_eq!(m.version(), v0 + 1);
}

#[test]
fn garbage_rejects_the_write_whole() {
    let mut m = RichDocModel::new();
    let v0 = m.version();
    let good = m.page_setup();

    for bad in [
        // Non-finite fields.
        good.clone().with_margin_top(f32::NAN),
        good.clone().with_page_width(f32::INFINITY),
        good.clone().with_column_gap(f32::NAN),
        // Non-positive page extents.
        good.clone().with_page_width(0.0),
        good.clone().with_page_height(-10.0),
        // Margins consuming an entire page axis.
        good.clone()
            .with_margin_left(400.0)
            .with_margin_right(400.0),
        good.clone().with_margin_top(792.0),
    ] {
        assert!(!m.set_page_setup(bad.clone()), "must reject {bad:?}");
    }
    assert_eq!(m.page_setup(), good, "rejected writes leave no trace");
    assert_eq!(m.version(), v0);
}

#[test]
fn recoverable_slop_is_repaired() {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(
        PageSetup::default()
            .with_margin_top(-5.0)
            .with_column_gap(-1.0)
            .with_column_count(0)
    ));
    let stored = m.page_setup();
    assert_eq!(stored.margin_top, 0.0);
    assert_eq!(stored.column_gap, 0.0);
    assert_eq!(stored.column_count, 1);
}

// ── Card B4 hardening: `column_count` has a documented upper ceiling ─────────
//
// Before B4, `set_page_setup` clamped only the FLOOR (`column_count.max(1)`) and
// left the ceiling open: a pathological `column_count` (1e6) was stored verbatim
// and every per-column frame/hit-test walk in the paged widget + the P2 carve's
// `advance_column` chain then ran O(column_count). B4 clamps to
// [`MAX_COLUMN_COUNT`], mirroring the `column_count == 0 -> 1` REPAIR convention
// (recoverable slop is repaired, not rejected) and the `list_level.min(
// MAX_LIST_LEVEL)` ceiling idiom.
//
// # DO NOT
// DO NOT delete these tests, `#[ignore]` them, or weaken / invert them.

#[test]
fn column_count_ceiling_is_a_sane_documented_bound() {
    // The ceiling exists, is > any real multi-column layout, and still BOUNDS the
    // per-column walk. Read through `black_box` so the comparisons are not a
    // constant expression (a bare `assert!(CONST >= n)` is a clippy
    // `assertions_on_constants` error).
    let ceiling = std::hint::black_box(MAX_COLUMN_COUNT);
    assert!(ceiling >= 8, "the ceiling admits real multi-column layouts");
    assert!(
        ceiling <= 1024,
        "the ceiling actually BOUNDS the per-column walk (not a rubber stamp)"
    );
}

#[test]
fn pathological_column_count_is_repaired_to_the_ceiling() {
    let mut m = RichDocModel::new();
    // A DoS-shaped write: a million columns. Accepted (recoverable slop, like
    // `column_count == 0`) but CLAMPED to the ceiling — never stored verbatim.
    assert!(
        m.set_page_setup(PageSetup::default().with_column_count(1_000_000)),
        "an over-count write is repaired (like the 0 -> 1 clamp), not rejected"
    );
    assert_eq!(
        m.page_setup().column_count,
        MAX_COLUMN_COUNT,
        "column_count is clamped to the documented ceiling — RED at HEAD (stored 1_000_000)"
    );
}

#[test]
fn column_count_at_the_ceiling_is_stored_verbatim() {
    let mut m = RichDocModel::new();
    // A wide-but-legal broadsheet page so MAX columns keep a positive content
    // extent (each column floors at >= 1pt regardless, but keep the setup sane).
    assert!(m.set_page_setup(
        PageSetup::default()
            .with_page_width(5000.0)
            .with_column_count(MAX_COLUMN_COUNT)
            .with_column_gap(4.0)
    ));
    assert_eq!(
        m.page_setup().column_count,
        MAX_COLUMN_COUNT,
        "a count exactly at the ceiling is untouched (the clamp is inclusive)"
    );
}

#[test]
fn column_count_just_below_the_ceiling_is_untouched() {
    let mut m = RichDocModel::new();
    let n = MAX_COLUMN_COUNT - 1;
    assert!(m.set_page_setup(
        PageSetup::default()
            .with_page_width(5000.0)
            .with_column_count(n)
            .with_column_gap(4.0)
    ));
    assert_eq!(
        m.page_setup().column_count,
        n,
        "a legal count is stored verbatim"
    );
}

#[test]
fn doc_history_round_trips_a_geometry_edit() {
    let mut m = RichDocModel::new();
    let mut h = DocHistory::new();
    let at = DocCaret::start();
    let before = m.page_setup();

    // The protocol: snapshot the PRE-edit state, then mutate.
    h.snapshot(&m, at, SnapshotSource::Structural);
    let narrow = before
        .clone()
        .with_margin_left(144.0)
        .with_margin_right(144.0);
    assert!(m.set_page_setup(narrow.clone()));
    assert_eq!(m.page_setup(), narrow);

    // Undo restores the OLD geometry (the leg a blocks-only restore
    // would drop); redo re-applies the new one.
    h.undo(&mut m, at).expect("undo available");
    assert_eq!(m.page_setup(), before);
    h.redo(&mut m, at).expect("redo available");
    assert_eq!(m.page_setup(), narrow);
}
