//! **Card K4 — table visual overhaul: word-processor metrics.**
//!
//! The pre-K4 doc-tier table stacked its grid rows with a 4px `TABLE_ROW_GAP`
//! between rows, added NO cell padding, and floored no row — so a 3×3 rendered
//! as three detached ~14px strips with blank scanlines between them. K4 retires
//! the gap entirely and adopts the original CoWriter's word-processor metrics:
//!
//!   * `TABLE_CELL_PADDING = 6.0` — every cell insets its text by 6px on all
//!     sides (the row is `content + 2·PAD` tall; the paragraph shapes at
//!     `col_width − 2·PAD`).
//!   * `TABLE_BORDER = 1.0` — the block height reserves ONE border per interior
//!     row boundary PLUS the two outer edges: `Σ row heights + BORDER·(rows+1)`
//!     (NOT `Σ − gap·(rows−1)`).
//!   * `TABLE_ROW_MIN_HEIGHT = 20.0` — a row is never shorter than 20px even
//!     when its content + padding would be.
//!
//! These are BEHAVIORAL f32-geometry gates on the real
//! [`DocLayoutIndex::relayout`] surface. They assert the emitted
//! `BlockLayout.height` and `TableRowLayout.height` against the word-processor
//! formula using LITERAL metric constants (6.0 / 1.0 / 20.0), so they are
//! independent of the production symbol names and band-aid-immune: a hidden
//! residual gap, a dropped padding term, or a missing floor each re-REDs a
//! distinct arm.
//!
//! # AP#18 revert-replay
//! Restoring the pre-K4 `+ TABLE_ROW_GAP × (rows − 1)` block-height term (and
//! dropping the per-cell padding / floor) re-REDs
//! `k4_single_cell_block_height_is_row_plus_two_borders`,
//! `k4_three_by_three_block_height_sums_rows_plus_border_per_boundary_and_edges`,
//! `k4_cell_row_is_content_plus_two_paddings`, and `k4_row_never_below_floor`.
//!
//! # DO NOT delete / `#[ignore]` / weaken. Any future RED means the K4 table
//! metric SSOT regressed — fix the production geometry, not the test.

#![forbid(unsafe_code)]

use std::fs;

use openapp_model::CellAddr;
use openapp_paint::{Color, Paragraph};
use openapp_text::{
    BlockLayoutKind, BytePos, CellParagraph, DocCaret, DocLayoutIndex, ParagraphProps,
    RichDocModel, RichStyle, StyledParagraphCell, StyledString, TextStyle,
};

// The K4 word-processor metric constants, as LITERALS (not the production
// symbols): the witness pins the user-visible geometry, so a rename or a
// re-derivation of the production constants can never vacuously satisfy it.
const PAD: f32 = 6.0;
const BORDER: f32 = 1.0;
const FLOOR: f32 = 20.0;

fn base_style() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

fn doc_with_table(rows: u32, cols: u32) -> (RichDocModel, usize) {
    let mut doc = RichDocModel::new();
    doc.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        rows,
        cols,
    );
    (doc, 1)
}

fn set_cell(
    doc: &mut RichDocModel,
    table_idx: usize,
    row: u32,
    col: u32,
    cell: StyledParagraphCell,
) {
    assert!(doc.set_table_cell(table_idx, CellAddr::new(row, col), cell));
}

/// A cell whose one paragraph carries `text` at `font_size` pt.
fn sized_cell(text: &str, font_size: f32) -> StyledParagraphCell {
    let mut c = StyledParagraphCell::with_text(text, RichStyle::plain());
    c.paras[0].props.font_size = Some(font_size);
    c
}

fn multi_para_cell(texts: &[&str]) -> StyledParagraphCell {
    StyledParagraphCell::default()
        .with_props(Default::default())
        .with_paras(
            texts
                .iter()
                .map(|t| {
                    CellParagraph::default()
                        .with_props(ParagraphProps::default())
                        .with_text(StyledString::with_text(*t, RichStyle::plain()))
                        .unwrap()
                })
                .collect(),
        )
}

fn table_rows(idx: &DocLayoutIndex, block: usize) -> Vec<openapp_text::TableRowLayout> {
    match &idx.entries()[block].kind {
        BlockLayoutKind::Table(rows) => rows.clone(),
        _ => panic!("block {block} is not a laid-out table"),
    }
}

/// The tallest cell paragraph-stack height in a laid-out row (the CONTENT
/// height, before padding / floor).
fn row_content_stack(row: &openapp_text::TableRowLayout) -> f32 {
    row.cells
        .iter()
        .map(|c| c.paras.iter().map(|p| p.shaped.height()).sum::<f32>())
        .fold(0.0f32, f32::max)
}

#[test]
fn k4_single_cell_block_height_is_row_plus_two_borders() {
    // A 1×1 table: block height = row height + BORDER·(rows+1) = row + 2·BORDER.
    // (The pre-K4 formula gave exactly `row` — no border term — so this REDs on
    // HEAD.)
    let (mut doc, ti) = doc_with_table(1, 1);
    set_cell(&mut doc, ti, 0, 0, sized_cell("Hi", 14.0));
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base_style(), 400.0);

    let bl = &idx.entries()[ti];
    let rows = table_rows(&idx, ti);
    assert_eq!(rows.len(), 1);

    let expected = rows[0].height + 2.0 * BORDER;
    assert!(
        (bl.height - expected).abs() < 0.01,
        "K4: a 1×1 block height is the row height + two outer borders \
         (got {}, expected {} = {} + 2·{})",
        bl.height,
        expected,
        rows[0].height,
        BORDER
    );
}

#[test]
fn k4_three_by_three_block_height_sums_rows_plus_border_per_boundary_and_edges() {
    // A 3×3 table: block height = Σ row heights + BORDER·(rows+1). With three
    // rows that is Σ + 4·BORDER. The pre-K4 formula was Σ + GAP·2 (= Σ + 8),
    // never Σ + 4.
    let (mut doc, ti) = doc_with_table(3, 3);
    for r in 0..3u32 {
        for c in 0..3u32 {
            set_cell(&mut doc, ti, r, c, sized_cell("x", 14.0));
        }
    }
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base_style(), 400.0);

    let bl = &idx.entries()[ti];
    let rows = table_rows(&idx, ti);
    assert_eq!(rows.len(), 3);

    let sum: f32 = rows.iter().map(|r| r.height).sum();
    let expected = sum + BORDER * (rows.len() as f32 + 1.0);
    assert!(
        (bl.height - expected).abs() < 0.01,
        "K4: 3×3 block height is Σ row heights + one BORDER per boundary AND \
         both outer edges (got {}, expected {} = {} + {}·4)",
        bl.height,
        expected,
        sum,
        BORDER
    );

    // Contiguity budget: with padded rows (~14px line + 12px padding ≈ 26px)
    // over three rows plus four hairlines, a 3×3 comes out around ~82px — a
    // single contiguous block, an order of magnitude past the pre-K4 ~50px of
    // detached strips. Assert it is comfortably taller than three bare floors.
    assert!(
        bl.height > 3.0 * FLOOR,
        "K4: a padded 3×3 is a tall contiguous block, not three bare rows \
         (got {})",
        bl.height
    );
}

#[test]
fn k4_cell_row_is_content_plus_two_paddings() {
    // The row height carries the cell's shaped content PLUS one padding above
    // and one below (2·PAD). Pre-K4 the row equalled the bare content.
    let (mut doc, ti) = doc_with_table(1, 1);
    set_cell(&mut doc, ti, 0, 0, sized_cell("Padded", 14.0));
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base_style(), 400.0);

    let rows = table_rows(&idx, ti);
    let content = row_content_stack(&rows[0]);
    let expected = content + 2.0 * PAD;
    assert!(
        (rows[0].height - expected).abs() < 0.01,
        "K4: the row is the shaped content plus a top and a bottom padding \
         (got {}, expected {} = {} + 2·{})",
        rows[0].height,
        expected,
        content,
        PAD
    );
    // And the padding materially raised the row above bare content.
    assert!(
        rows[0].height > content + 1.0,
        "K4: padding makes the row strictly taller than bare content"
    );
}

#[test]
fn k4_wrapped_two_line_cell_is_two_lines_plus_padding() {
    // A cell whose text wraps to two lines makes its row two-lines-plus-padding
    // tall — the content term is real (not a fixed constant) and padding still
    // adds on top. Compare a one-line cell in the SAME column geometry.
    let (mut one_doc, ti) = doc_with_table(1, 1);
    set_cell(&mut one_doc, ti, 0, 0, sized_cell("short", 14.0));
    let mut one_idx = DocLayoutIndex::new();
    one_idx.relayout(&one_doc, &base_style(), 120.0);
    let one_rows = table_rows(&one_idx, ti);
    let one_line = one_rows[0].cells[0].paras[0].shaped.height();

    let (mut two_doc, _) = doc_with_table(1, 1);
    // Long enough to wrap across the narrow 120px column (minus padding).
    set_cell(
        &mut two_doc,
        ti,
        0,
        0,
        sized_cell(
            "this is a considerably longer cell string that must wrap to two lines",
            14.0,
        ),
    );
    let mut two_idx = DocLayoutIndex::new();
    two_idx.relayout(&two_doc, &base_style(), 120.0);
    let two_rows = table_rows(&two_idx, ti);

    let stack = two_rows[0].cells[0]
        .paras
        .iter()
        .map(|p| p.shaped.height())
        .sum::<f32>();
    assert!(
        stack > one_line * 1.5,
        "K4: the long cell wrapped to (at least) two lines \
         (stack {stack}, one line {one_line})"
    );
    let expected = stack + 2.0 * PAD;
    assert!(
        (two_rows[0].height - expected).abs() < 0.01,
        "K4: a wrapped cell's row is its multi-line stack + 2·PAD \
         (got {}, expected {})",
        two_rows[0].height,
        expected
    );
}

#[test]
fn k4_row_never_below_floor() {
    // A cell whose content + padding is still under the 20px floor pins the
    // floor: the row clamps UP to TABLE_ROW_MIN_HEIGHT. A tiny 4pt font shapes a
    // line small enough that line + 2·PAD < 20, so the floor is what binds.
    let (mut doc, ti) = doc_with_table(1, 1);
    set_cell(&mut doc, ti, 0, 0, sized_cell("t", 4.0));
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base_style(), 400.0);

    let rows = table_rows(&idx, ti);
    let content = row_content_stack(&rows[0]);
    // Precondition — the content + padding is genuinely below the floor, so the
    // floor (not the content) is what the row height reports (else vacuous).
    assert!(
        content + 2.0 * PAD < FLOOR,
        "precondition: tiny content ({content}) + 2·PAD is under the {FLOOR}px \
         floor — the floor is the binding term"
    );
    assert!(
        (rows[0].height - FLOOR).abs() < 0.5,
        "K4: a sub-floor cell clamps its row UP to the {FLOOR}px minimum \
         (got {})",
        rows[0].height
    );
}

#[test]
fn k4_every_row_is_at_least_the_floor() {
    // The floor is a universal lower bound on every laid-out row, regardless of
    // content.
    let (mut doc, ti) = doc_with_table(3, 2);
    set_cell(&mut doc, ti, 0, 0, multi_para_cell(&["a", "b", "c"]));
    set_cell(&mut doc, ti, 1, 0, sized_cell("m", 14.0));
    set_cell(&mut doc, ti, 2, 1, sized_cell("t", 4.0));
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base_style(), 400.0);

    for (r, row) in table_rows(&idx, ti).iter().enumerate() {
        assert!(
            row.height + 0.01 >= FLOOR,
            "K4: row {r} is at least the {FLOOR}px floor (got {})",
            row.height
        );
    }
}

#[test]
fn k4_cell_text_shapes_inside_the_padded_content_width() {
    // A cell shapes its text at `col_width − 2 × TABLE_CELL_PADDING`, not the
    // bare column width. Decisive, self-calibrating: measure the text's natural
    // (single-line) width, then set the column exactly PAD wider than natural.
    //   * WITHOUT padding the content box (= col_width) is `natural + PAD` — the
    //     text stays ONE line (the plain-paragraph control proves this).
    //   * WITH padding the content box (= col_width − 2·PAD = natural − PAD) is
    //     narrower than natural — the text MUST wrap to two lines.
    // So the cell wrapping while a plain paragraph at the SAME column width does
    // not can ONLY be the 2·PAD inset.
    const T: &str = "alpha beta gamma";

    // Natural single-line geometry, from a huge-wrap cell (no wrapping).
    let (mut wide, ti) = doc_with_table(1, 1);
    set_cell(&mut wide, ti, 0, 0, sized_cell(T, 14.0));
    let mut wide_idx = DocLayoutIndex::new();
    wide_idx.relayout(&wide, &base_style(), 10_000.0);
    let wide_rows = table_rows(&wide_idx, ti);
    let w_nat = wide_rows[0].cells[0].paras[0].shaped.intrinsic_size().width;
    let single_h = wide_rows[0].cells[0].paras[0].shaped.height();
    assert!(
        w_nat > 2.0 * PAD,
        "the sample text is wider than the padding"
    );

    // A column exactly PAD wider than the natural width.
    let wrap = w_nat + PAD;
    let (mut doc, _) = doc_with_table(1, 1);
    set_cell(&mut doc, ti, 0, 0, sized_cell(T, 14.0));
    // A plain paragraph carrying the SAME text — the no-padding control, laid
    // out at the SAME doc wrap (= the 1-column table's column width).
    let plain_block = doc.push_paragraph(T, RichStyle::plain());
    let plain_idx = plain_block_index(&doc, plain_block);
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base_style(), wrap);

    let rows = table_rows(&idx, ti);
    let cell_stack = rows[0].cells[0]
        .paras
        .iter()
        .map(|p| p.shaped.height())
        .sum::<f32>();
    let plain_h = idx.entries()[plain_idx]
        .shaped()
        .expect("the pushed block is a paragraph")
        .height();

    // Control: the plain paragraph at the column width is still ONE line.
    assert!(
        (plain_h - single_h).abs() < 0.5,
        "control: a plain paragraph at col_width ({wrap}) stays one line \
         (plain {plain_h}, single {single_h})"
    );
    // The cell wrapped — proving its content box is `col_width − 2·PAD`.
    assert!(
        cell_stack > single_h + 1.0,
        "K4: the cell shaped inside the PADDED content width and wrapped to a \
         second line, while the plain paragraph at the same column width did \
         not (cell stack {cell_stack}, one line {single_h})"
    );
}

/// The entry index of `block` (a `BlockId`) in the laid-out order — the pushed
/// paragraph lands after the seed paragraph and the table.
fn plain_block_index(doc: &RichDocModel, block: openapp_text::BlockId) -> usize {
    doc.blocks()
        .position(|b| b.id() == block)
        .expect("pushed block is in the document")
}

#[test]
fn k4_row_gap_constant_is_retired_from_the_layout_ssot() {
    // Full removal (unreleased framework): the layout SSOT carries NO
    // `TABLE_ROW_GAP` remnant, and DOES carry the three word-processor
    // constants. Source-presence over the real production file (comments
    // stripped) so a doc mention cannot satisfy it and a hidden gap cannot hide.
    let path = format!("{}/src/doc_layout.rs", env!("CARGO_MANIFEST_DIR"));
    let src = fs::read_to_string(&path).expect("doc_layout.rs readable");
    let code: String = openapp_test_source::walk::lex(&src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned();

    assert!(
        !code.contains("TABLE_ROW_GAP"),
        "K4: TABLE_ROW_GAP is fully retired from the doc_layout SSOT — no \
         deprecated remnant"
    );
    for c in [
        "TABLE_CELL_PADDING",
        "DEFAULT_TABLE_RULE_WIDTH",
        "TABLE_ROW_MIN_HEIGHT",
    ] {
        assert!(
            code.contains(c),
            "K4: the doc_layout SSOT declares the word-processor constant {c}"
        );
    }
}
