//! RDA-PP C3 — `DocLayoutIndex` honours `line_spacing` + `number_style`.
//!
//! Behavioural, band-aid-immune f32-geometry + marker-string gate for the
//! doc-tier wiring of the two paragraph properties C1 added to the model
//! (`ParagraphProps::line_spacing`, `ParagraphProps::number_style`) and C2
//! plumbed through the styled layout path (`ParagraphOptions::line_height`).
//!
//! C3 lands the doc-tier consumer in `crates/openapp-text/src/doc_layout.rs`:
//!   * `line_spacing` multiplies the NATURAL line advance (Word parity — 2.0 =
//!     truly double), routed as `Some(line_spacing * natural_ratio)` into the
//!     styled `ParagraphOptions::line_height`; `1.0` maps to "no override" so a
//!     default document is byte-identical (no golden moves).
//!   * `number_style` is honoured at EVERY list depth (Auto = the legacy
//!     depth-cycled decimal/lower-alpha/lower-roman convention).
//!
//! RED at HEAD (before the C3 production diff): `relayout*` threads
//! `ParagraphOptions::default()` into every styled shape (so `line_spacing` is
//! inert — heights never scale), and `numbered_marker` ignores `number_style`
//! (so a `Decimal`/`LowerRoman`/… item shapes the depth-cycled Auto marker).
//! Every arm below reaches its own `assert!` at HEAD (behavioural RED, not a
//! compile/setup error).

use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::{
    BlockLayoutKind, BytePos, DocCaret, DocLayoutIndex, ListStyle, NumberStyle, RichDocModel,
    RichStyle, StyledParagraphCell, TextStyle,
};

/// A plain 14px base style.
fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

fn caret(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}

/// A long single-paragraph body that wraps to several lines at a narrow wrap
/// width (pure ASCII, so its byte length equals its char length).
const WRAPPING: &str =
    "Lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor";

const NARROW: f32 = 120.0;

// ---------------------------------------------------------------------------
// (a) line advance scales with line_spacing
// ---------------------------------------------------------------------------

#[test]
fn line_advance_scales_with_line_spacing() {
    let mut m = RichDocModel::new();
    m.push_paragraph(WRAPPING, RichStyle::plain());
    m.push_paragraph("following block", RichStyle::plain());
    let len = WRAPPING.len();

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), NARROW);

    let shaped0 = idx.entries()[0].shaped().expect("paragraph row").clone();
    let line_count = shaped0.line_count();
    assert!(
        line_count >= 2,
        "precondition: the body must wrap to >= 2 lines at width {NARROW} (got {line_count})"
    );
    let h1 = idx.entries()[0].height;
    let last_top_1 = shaped0.caret_rect(BytePos(len)).origin.y;
    let next_y_1 = idx.entries()[1].y;
    assert!(
        last_top_1 > 1.0,
        "precondition: the last line sits below the first (got {last_top_1})"
    );

    // Double the spacing on the wrapping paragraph.
    m.set_line_spacing(caret(0, 0), caret(0, 0), 2.0);
    idx.relayout(&m, &base(), NARROW);

    let shaped0b = idx.entries()[0].shaped().expect("paragraph row").clone();
    assert_eq!(
        shaped0b.line_count(),
        line_count,
        "spacing changes vertical advance only — the horizontal wrap (line count) is unchanged"
    );
    let h2 = idx.entries()[0].height;
    let last_top_2 = shaped0b.caret_rect(BytePos(len)).origin.y;
    let next_y_2 = idx.entries()[1].y;

    // Block height scales ~2x (Word parity: 2.0 = truly double the natural
    // advance, applied uniformly to every line box).
    let h_ratio = h2 / h1;
    assert!(
        (1.8..=2.2).contains(&h_ratio),
        "block height must ~double at spacing 2.0 (h1 {h1}, h2 {h2}, ratio {h_ratio})"
    );
    // Within-paragraph line-top delta ~2x: the last line's top doubles.
    let top_ratio = last_top_2 / last_top_1;
    assert!(
        (1.8..=2.2).contains(&top_ratio),
        "within-paragraph line-top delta must ~double (top1 {last_top_1}, top2 {last_top_2}, \
         ratio {top_ratio})"
    );
    // Following blocks restack strictly lower (the taller block pushes them).
    assert!(
        next_y_2 > next_y_1 + 1.0,
        "the following block must restack lower under the taller paragraph \
         (before {next_y_1}, after {next_y_2})"
    );
}

// ---------------------------------------------------------------------------
// (b) spacing 1.0 is byte-identical to the pre-change default
// ---------------------------------------------------------------------------

#[test]
fn spacing_one_maps_to_no_override_byte_identical() {
    let mut m = RichDocModel::new();
    m.push_paragraph(WRAPPING, RichStyle::plain());
    m.push_paragraph(
        "second paragraph body that also wraps a little here",
        RichStyle::plain(),
    );

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), NARROW);
    let default_heights: Vec<f32> = idx.entries().iter().map(|e| e.height).collect();
    let default_ys: Vec<f32> = idx.entries().iter().map(|e| e.y).collect();

    // Perturb to 2.0 then back to 1.0: the 1.0 path must recover the EXACT
    // default geometry — proving 1.0 maps to "no override" (None), not a
    // `Some(1.0 * ratio)` set_height that would redistribute leading and move
    // the shaped bytes.
    m.set_line_spacing(caret(0, 0), caret(1, 0), 2.0);
    idx.relayout(&m, &base(), NARROW);
    m.set_line_spacing(caret(0, 0), caret(1, 0), 1.0);
    idx.relayout(&m, &base(), NARROW);

    for (i, (&h0, e)) in default_heights.iter().zip(idx.entries()).enumerate() {
        assert!(
            (h0 - e.height).abs() < 1e-3,
            "block {i} height at spacing 1.0 must be byte-identical to the default \
             (default {h0}, got {})",
            e.height
        );
    }
    for (i, (&y0, e)) in default_ys.iter().zip(idx.entries()).enumerate() {
        assert!(
            (y0 - e.y).abs() < 1e-3,
            "block {i} y at spacing 1.0 must be byte-identical to the default \
             (default {y0}, got {})",
            e.y
        );
    }
}

// ---------------------------------------------------------------------------
// (c) caret / hit-test consistency under scaled spacing
// ---------------------------------------------------------------------------

#[test]
fn hit_test_resolves_scaled_lines() {
    let mut m = RichDocModel::new();
    m.push_paragraph(WRAPPING, RichStyle::plain());
    m.set_line_spacing(caret(0, 0), caret(0, 0), 2.0);
    let len = WRAPPING.len();

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), NARROW);
    let shaped = idx.entries()[0].shaped().expect("paragraph row").clone();
    assert!(shaped.line_count() >= 2, "precondition: multi-line body");

    // The caret rect of the after-last position sits on the LAST line, whose
    // top is scaled by the spacing. Hit-testing just left of it, at that
    // rect's vertical centre, must resolve to a position on the SAME line —
    // proving hit_test consumes the scaled line geometry (not natural metrics).
    let r = shaped.caret_rect(BytePos(len));
    let probe = openapp_geo::space::Point::new(
        (r.origin.x - 1.0).max(0.5),
        r.origin.y + r.size.height / 2.0,
    );
    let hit = shaped
        .hit_test(probe)
        .expect("a scaled-line probe must hit a byte");
    let hit_top = shaped.caret_rect(BytePos(hit)).origin.y;
    // A line advance under 2x spacing is well above 10px at 14px base; the hit
    // must land on the same (last) line, so its caret top matches r's within a
    // sub-advance tolerance.
    assert!(
        (hit_top - r.origin.y).abs() < 5.0,
        "hit-test at a scaled last-line probe must resolve to the SAME line \
         (probe line top {}, hit byte {hit} line top {hit_top})",
        r.origin.y
    );
}

// ---------------------------------------------------------------------------
// (d) marker text per number_style x depth + sequences
// ---------------------------------------------------------------------------

/// A document of `n` numbered items at level 0 with `style` applied to all.
fn numbered_level0(n: usize, style: NumberStyle) -> (RichDocModel, DocLayoutIndex) {
    let mut m = RichDocModel::new();
    for i in 0..n {
        m.push_paragraph(&format!("item {i}"), RichStyle::plain());
    }
    m.toggle_list(caret(0, 0), caret(n - 1, 0), ListStyle::Numbered);
    m.set_number_style(caret(0, 0), caret(n - 1, 0), style);
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);
    (m, idx)
}

fn marker_of(idx: &DocLayoutIndex, i: usize) -> String {
    idx.entries()[i]
        .marker
        .as_ref()
        .map(|(t, _)| t.clone())
        .unwrap_or_else(|| panic!("block {i} must carry a marker"))
}

#[test]
fn number_style_sequences_at_a_fixed_level() {
    // Decimal: 1. 2. 3.
    let (_m, idx) = numbered_level0(3, NumberStyle::Decimal);
    assert_eq!(marker_of(&idx, 0), "1.");
    assert_eq!(marker_of(&idx, 1), "2.");
    assert_eq!(marker_of(&idx, 2), "3.");

    // LowerAlpha: a. b. c.
    let (_m, idx) = numbered_level0(3, NumberStyle::LowerAlpha);
    assert_eq!(marker_of(&idx, 0), "a.");
    assert_eq!(marker_of(&idx, 1), "b.");
    assert_eq!(marker_of(&idx, 2), "c.");

    // UpperAlpha: A. B. C.
    let (_m, idx) = numbered_level0(3, NumberStyle::UpperAlpha);
    assert_eq!(marker_of(&idx, 0), "A.");
    assert_eq!(marker_of(&idx, 1), "B.");
    assert_eq!(marker_of(&idx, 2), "C.");

    let (_m, idx) = numbered_level0(3, NumberStyle::UpperRoman);
    assert_eq!(marker_of(&idx, 0), "I.");
    assert_eq!(marker_of(&idx, 1), "II.");
    assert_eq!(marker_of(&idx, 2), "III.");

    // LowerRoman: i. ii. iii.
    let (_m, idx) = numbered_level0(3, NumberStyle::LowerRoman);
    assert_eq!(marker_of(&idx, 0), "i.");
    assert_eq!(marker_of(&idx, 1), "ii.");
    assert_eq!(marker_of(&idx, 2), "iii.");
}

#[test]
fn fixed_number_style_honoured_at_every_depth() {
    // Three items nested 0 / 1 / 2 (each level's FIRST item), so a fixed style
    // must render its "1"-equivalent at every depth — overriding the Auto
    // depth cycle entirely.
    let build = |style: NumberStyle| -> DocLayoutIndex {
        let mut m = RichDocModel::new();
        for t in ["a", "b", "c"] {
            m.push_paragraph(t, RichStyle::plain());
        }
        m.toggle_list(caret(0, 0), caret(2, 0), ListStyle::Numbered);
        m.indent_list(caret(1, 0), caret(2, 0)); // b, c -> level 1
        m.indent_list(caret(2, 0), caret(2, 0)); // c -> level 2
        m.set_number_style(caret(0, 0), caret(2, 0), style);
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        idx
    };

    for (style, want) in [
        (NumberStyle::Decimal, "1."),
        (NumberStyle::LowerAlpha, "a."),
        (NumberStyle::UpperAlpha, "A."),
        (NumberStyle::LowerRoman, "i."),
        (NumberStyle::UpperRoman, "I."),
    ] {
        let idx = build(style);
        for depth in 0..3 {
            assert_eq!(
                marker_of(&idx, depth),
                want,
                "{style:?} must render {want} at level {depth} (honoured at every depth)"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// (e) Auto pins the legacy depth cycle
// ---------------------------------------------------------------------------

#[test]
fn auto_pins_legacy_depth_cycle() {
    let mut m = RichDocModel::new();
    for t in ["a", "b", "c"] {
        m.push_paragraph(t, RichStyle::plain());
    }
    m.toggle_list(caret(0, 0), caret(2, 0), ListStyle::Numbered);
    m.indent_list(caret(1, 0), caret(2, 0)); // b, c -> level 1
    m.indent_list(caret(2, 0), caret(2, 0)); // c -> level 2
                                             // number_style stays Auto (the default).
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);
    assert_eq!(marker_of(&idx, 0), "1.", "Auto level 0 = decimal");
    assert_eq!(marker_of(&idx, 1), "a.", "Auto level 1 = lower-alpha");
    assert_eq!(marker_of(&idx, 2), "i.", "Auto level 2 = lower-roman");
}

// ---------------------------------------------------------------------------
// (f) mixed styles each honoured
// ---------------------------------------------------------------------------

#[test]
fn consecutive_items_honour_their_own_number_style() {
    let mut m = RichDocModel::new();
    for t in ["one", "two", "three"] {
        m.push_paragraph(t, RichStyle::plain());
    }
    m.toggle_list(caret(0, 0), caret(2, 0), ListStyle::Numbered);
    // Each item a different fixed style; all at level 0.
    m.set_number_style(caret(0, 0), caret(0, 0), NumberStyle::Decimal);
    m.set_number_style(caret(1, 0), caret(1, 0), NumberStyle::UpperAlpha);
    m.set_number_style(caret(2, 0), caret(2, 0), NumberStyle::LowerRoman);
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);
    // The per-level counter still counts consecutive items (1,2,3) — each item
    // just renders that count in its OWN style.
    assert_eq!(marker_of(&idx, 0), "1.", "decimal item = count 1");
    assert_eq!(marker_of(&idx, 1), "B.", "upper-alpha item = count 2 -> B");
    assert_eq!(
        marker_of(&idx, 2),
        "iii.",
        "lower-roman item = count 3 -> iii"
    );
}

// ---------------------------------------------------------------------------
// (g) damage granularity — one paragraph's spacing reshapes only that block
// ---------------------------------------------------------------------------

#[test]
fn spacing_change_reshapes_only_that_block() {
    let mut m = RichDocModel::new();
    m.push_paragraph("alpha", RichStyle::plain());
    m.push_paragraph("beta", RichStyle::plain());
    m.push_paragraph("gamma", RichStyle::plain());

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);
    let before: Vec<_> = idx
        .entries()
        .iter()
        .map(|e| e.shaped().expect("paragraph row").clone())
        .collect();

    m.set_line_spacing(caret(1, 0), caret(1, 0), 2.0);
    idx.relayout(&m, &base(), 400.0);
    let after = idx.entries();

    assert!(
        std::rc::Rc::ptr_eq(&before[0], after[0].shaped().unwrap()),
        "block 0 shape reused (version-keyed, spacing untouched)"
    );
    assert!(
        !std::rc::Rc::ptr_eq(&before[1], after[1].shaped().unwrap()),
        "block 1 reshaped (its spacing bumped the version)"
    );
    assert!(
        std::rc::Rc::ptr_eq(&before[2], after[2].shaped().unwrap()),
        "block 2 shape reused (version-keyed, spacing untouched)"
    );
}

// ---------------------------------------------------------------------------
// (j) a numbered marker scales its own line box with the paragraph's spacing
// ---------------------------------------------------------------------------

/// The marker is shaped with the SAME `ParagraphOptions` as its owning
/// paragraph, so a spacing-only change (marker text unchanged, "1." before
/// and after) scales the marker's own line box along with the paragraph and
/// the numeral stays flush with the first text line. Every other test in
/// this file leaves the two axes apart (marker arms run at default spacing,
/// spacing arms carry no markers) — a marker shaped with default opts passes
/// all of them; this arm is the pin.
#[test]
fn numbered_marker_line_box_scales_with_line_spacing() {
    let mut m = RichDocModel::new();
    m.push_paragraph("item", RichStyle::plain());
    m.toggle_list(caret(0, 0), caret(0, 0), ListStyle::Numbered);
    m.set_number_style(caret(0, 0), caret(0, 0), NumberStyle::Decimal);

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);
    let (text1, shaped1) = idx.entries()[0]
        .marker
        .clone()
        .expect("numbered item carries a marker");
    assert_eq!(text1, "1.");
    let h1 = shaped1.height();

    // Spacing-only change: the marker text stays "1.".
    m.set_line_spacing(caret(0, 0), caret(0, 0), 2.0);
    idx.relayout(&m, &base(), 400.0);
    let (text2, shaped2) = idx.entries()[0]
        .marker
        .clone()
        .expect("marker survives the spacing change");
    assert_eq!(
        text2, "1.",
        "marker text is unchanged by a spacing-only change"
    );
    let ratio = shaped2.height() / h1;
    assert!(
        (1.8..=2.2).contains(&ratio),
        "the marker line box must ~double with its paragraph at spacing 2.0 \
         (h1 {h1}, h2 {}, ratio {ratio})",
        shaped2.height()
    );
}

// ---------------------------------------------------------------------------
// (h) table cell row height scales with cell line_spacing
// ---------------------------------------------------------------------------

/// A cell carrying `text` and an explicit `line_spacing` in its sole
/// paragraph's (pub) props (the K1 multi-paragraph cell: `with_text` seeds
/// exactly one paragraph).
fn spaced_cell(text: &str, spacing: f32) -> StyledParagraphCell {
    let mut c = StyledParagraphCell::with_text(text, RichStyle::plain());
    c.paras[0].props.line_spacing = spacing;
    c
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

#[test]
fn table_cell_row_height_scales_with_cell_line_spacing() {
    // 2 rows x 1 col: row 0 cell spacing 1.0, row 1 cell spacing 2.0, SAME
    // wrapping body. The doubled-spacing row must measure ~2x taller.
    let mut doc = RichDocModel::new();
    doc.insert_table_block(caret(0, 0), 2, 1);
    let table_idx = 1;
    set_cell(&mut doc, table_idx, 0, 0, spaced_cell(WRAPPING, 1.0));
    set_cell(&mut doc, table_idx, 1, 0, spaced_cell(WRAPPING, 2.0));

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base(), NARROW);
    let rows = match &idx.entries()[table_idx].kind {
        BlockLayoutKind::Table(rows) => rows,
        _ => panic!("table block must lay out as BlockLayoutKind::Table"),
    };
    assert!(
        rows[0].cells[0].paras[0].shaped.line_count() >= 2
            && rows[1].cells[0].paras[0].shaped.line_count() >= 2,
        "precondition: both cells wrap to multiple lines"
    );
    let ratio = rows[1].height / rows[0].height;
    assert!(
        (1.8..=2.2).contains(&ratio),
        "the doubled-spacing cell row must measure ~2x taller \
         (row0 {}, row1 {}, ratio {ratio})",
        rows[0].height,
        rows[1].height
    );
}

// ---------------------------------------------------------------------------
// (i) garbage line_spacing written directly into the pub field lays out as 1.0
// ---------------------------------------------------------------------------

#[test]
fn garbage_cell_line_spacing_lays_out_as_one() {
    // Row 0 cell carries a NaN spacing planted DIRECTLY into the pub props
    // field (never through the normalizing model op); row 1 is the honest 1.0
    // baseline. The layout side must defensively route NaN -> 1.0 (no override),
    // so the two rows measure identically and the height stays finite.
    let mut doc = RichDocModel::new();
    doc.insert_table_block(caret(0, 0), 2, 1);
    let table_idx = 1;
    set_cell(&mut doc, table_idx, 0, 0, spaced_cell(WRAPPING, f32::NAN));
    set_cell(&mut doc, table_idx, 1, 0, spaced_cell(WRAPPING, 1.0));

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base(), NARROW);
    let rows = match &idx.entries()[table_idx].kind {
        BlockLayoutKind::Table(rows) => rows,
        _ => panic!("table block must lay out as BlockLayoutKind::Table"),
    };
    assert!(
        rows[0].height.is_finite() && rows[0].height > 0.0,
        "a NaN cell spacing must not poison the row height (got {})",
        rows[0].height
    );
    assert!(
        (rows[0].height - rows[1].height).abs() < 0.01,
        "a NaN cell spacing must lay out identically to spacing 1.0 \
         (NaN row {}, 1.0 row {})",
        rows[0].height,
        rows[1].height
    );
}
