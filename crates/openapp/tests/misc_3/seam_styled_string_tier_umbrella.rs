//! K1 — Styled-string tier umbrella reachability + round-trip (behavioural).
//!
//! Band-aid-immune companion to `apih_styled_string_tier_umbrella_gate.rs`.
//! Every path here is `openapp::` (NEVER `openapp_text::`), so the file only
//! COMPILES once the eight styled-string-tier symbols are re-exported through
//! the umbrella — and it drives the REAL production surface a `Document <->
//! RichDocModel` converter uses:
//!
//! - `runs_in` O(runs) read-back — the consumer reads a styled paragraph's run
//!   partition in ONE call, not a per-character loop;
//! - `replace_styled` into a table cell through the K4 write door — the
//!   `DocTable::cell -> cell.text.replace_styled -> RichDocModel::set_table_cell`
//!   middle link the umbrella previously could not name;
//! - `span_run_color` returning a nameable `SpanValue`.
//!
//! At HEAD (before the re-exports land) this file is a COMPILE failure — the
//! umbrella has no `openapp::StyledTextModel` / `StyledParagraphCell` / … to
//! resolve. That is its RED. The AP#18 revert-replay (drop the export lines)
//! reproduces exactly that RED for the right reason.

use openapp::{
    BoundaryInsertionStyle, BytePos, CellAddr, CellCaret, Color, DocCaret, DocTable,
    DynStyledTextModel, RichDocModel, RichStyle, RunFormat, SpanValue, StyledParagraphCell,
    StyledString, StyledTextModel,
};

/// Pure type-position reachability: naming each of the eight tier symbols
/// through the umbrella must resolve, or this test file would not compile. This
/// is the compile-time strengthening of the source-scan gate — it proves the
/// re-exports actually RESOLVE (not merely appear in source), including the
/// three (`CellCaret`, `DynStyledTextModel`, `BoundaryInsertionStyle`) the
/// round-trip witnesses below do not otherwise exercise.
#[test]
fn umbrella_paths_resolve_for_every_styled_tier_symbol() {
    fn _needs_styled_model<T: StyledTextModel>() {}

    let _boundary = BoundaryInsertionStyle::Active;
    let _cell_caret: Option<CellCaret> = None;
    let _cell: Option<StyledParagraphCell> = None;
    let _string: Option<StyledString> = None;
    let _table: Option<&DocTable> = None;
    let _span: SpanValue<Option<Color>> = SpanValue::Empty;
    // `DynStyledTextModel` is the object-safe escape hatch — naming the
    // trait object through the umbrella must resolve.
    let _dyn: Option<&dyn DynStyledTextModel> = None;

    // StyledString is the shipped impl of the styled-run trait.
    _needs_styled_model::<StyledString>();
}

/// A styled `RichStyle` helper — bold + a foreground color — so a run written
/// through the umbrella carries distinguishable attributes on read-back.
fn styled(color: Color) -> RichStyle {
    RichStyle::plain().with_bold(true).with_color(Some(color))
}

#[test]
fn runs_in_reads_back_a_styled_paragraph_o_of_runs() {
    // Consumer story: build a doc, apply a couple of DISJOINT run styles, then
    // read the whole paragraph's run partition in ONE `runs_in` call — the
    // O(runs) read-back a Document exporter walks, NOT a per-character scan.
    let red = Color::rgb(200, 20, 20);
    let mut model = RichDocModel::new();
    model.push_paragraph("Hello World", RichStyle::plain()); // 11 bytes, seeds block 0

    let b = |pos: usize| DocCaret {
        block: 0,
        pos: BytePos(pos),
    };
    model.set_run_color(b(0), b(5), Some(red)); // "Hello" -> red
    model.toggle_run_format(b(6), b(11), RunFormat::Bold); // "World" -> bold

    // ── ONE read-back call — collect the whole partition, no per-char loop ──
    let text: &StyledString = model.paragraph(0).text();
    let runs: Vec<(std::ops::Range<BytePos>, RichStyle)> = text
        .runs_in(BytePos(0)..BytePos(11))
        .map(|(r, s)| (r, s.clone()))
        .collect();

    // Three runs: [0,5) red, [5,6) the plain space, [6,11) bold.
    assert_eq!(runs.len(), 3, "expected a 3-run partition, got {runs:?}");

    assert_eq!(runs[0].0, BytePos(0)..BytePos(5));
    assert_eq!(runs[0].1.color, Some(red));
    assert!(!runs[0].1.bold, "the colored run is not bold");

    assert_eq!(runs[1].0, BytePos(5)..BytePos(6));
    assert_eq!(runs[1].1.color, None);
    assert!(!runs[1].1.bold, "the middle space is plain");

    assert_eq!(runs[2].0, BytePos(6)..BytePos(11));
    assert!(runs[2].1.bold, "the trailing run is bold");
    assert_eq!(runs[2].1.color, None, "bold did not bleed the color");
}

#[test]
fn styled_table_cell_write_round_trips_through_the_grid() {
    // Consumer story: reach a table block, write a STYLED cell through the
    // `cell -> replace_styled -> set_table_cell` middle link (the K4 sanctioned
    // write door), read it back run-granular. Every symbol on this path is
    // umbrella-only.
    let blue = Color::rgb(30, 60, 200);
    let mut model = RichDocModel::new();
    model.insert_table_block(DocCaret::start(), 2, 2);

    // Find the table block (insert_atomic_after places it after block 0).
    let table_idx = (0..model.block_count())
        .find(|&i| model.block(i).as_table().is_some())
        .expect("a Table block was inserted");

    let addr = CellAddr::new(0, 0);

    // The exact widget middle link — but reached umbrella-only. A cell is a
    // multi-paragraph mini-document; its first paragraph's `text` is the
    // `StyledString` the styled write runs on.
    let mut cell: StyledParagraphCell = model
        .block(table_idx)
        .as_table()
        .unwrap()
        .cell(addr)
        .unwrap_or_default();
    cell.paras[0]
        .text
        .replace_styled(BytePos(0)..BytePos(0), "Bold", styled(blue));
    assert!(
        model.set_table_cell(table_idx, addr, cell),
        "the K4 write door placed the styled cell"
    );

    // Read the styled cell back through the model.
    let stored: StyledParagraphCell = model
        .block(table_idx)
        .as_table()
        .unwrap()
        .cell(addr)
        .expect("cell was written");
    let runs: Vec<(std::ops::Range<BytePos>, RichStyle)> = stored.paras[0]
        .text
        .runs_in(BytePos(0)..BytePos(4))
        .map(|(r, s)| (r, s.clone()))
        .collect();

    assert_eq!(runs.len(), 1, "one uniform run for 'Bold', got {runs:?}");
    assert_eq!(runs[0].0, BytePos(0)..BytePos(4));
    assert!(runs[0].1.bold, "cell run kept bold");
    assert_eq!(runs[0].1.color, Some(blue), "cell run kept the color");
}

#[test]
fn push_table_seeds_a_table_first_document_umbrella_only() {
    // K4 consumer story, umbrella-only: a `Document -> RichDocModel` converter
    // can seed a document that STARTS with a table — `push_table` slides the
    // pristine seed to the end, so block 0 IS the table (no leading empty-
    // paragraph husk the old `push_rule` append-only path forced). Every symbol
    // on this path is `openapp::`-rooted.
    let mut model = RichDocModel::new();
    let id = model.push_table(2, 3);

    assert_eq!(
        model.block_count(),
        2,
        "[Table, seed] — no leading paragraph"
    );
    let table: &DocTable = model
        .block(0)
        .as_table()
        .expect("block 0 is the table, reachable umbrella-only via as_table");
    assert_eq!(
        model.block(0).id(),
        id,
        "the returned BlockId names the leading table"
    );
    assert_eq!(
        (table.rows(), table.cols()),
        (2, 3),
        "the table carries its dimensions"
    );
    // Residual convention: exactly one trailing empty paragraph (the swallowed
    // seed slid to the end — the ≥1-paragraph invariant).
    assert!(
        model.block(1).as_paragraph().is_some_and(|p| p.is_empty()),
        "the seed slid to the end as the trailing empty paragraph"
    );
}

#[test]
fn span_run_color_reads_back_as_a_nameable_span_value() {
    // Consumer story: a converter reads a span's uniform color as an
    // umbrella-nameable `SpanValue`, matching each arm by name.
    let green = Color::rgb(20, 180, 60);
    let mut model = RichDocModel::new();
    model.push_paragraph("Red", RichStyle::plain());
    let span = |pos: usize| DocCaret {
        block: 0,
        pos: BytePos(pos),
    };
    model.set_run_color(span(0), span(3), Some(green));

    match model.span_run_color(span(0), span(3)) {
        SpanValue::Uniform(c) => assert_eq!(c, Some(green)),
        other => panic!("expected a Uniform span color, got {other:?}"),
    }
}

#[test]
fn object_run_style_is_reachable_umbrella_only_via_runs_in() {
    // K2 asymmetry, umbrella-only: an inline object's run style is INVISIBLE
    // through the `span_run_*` vote engine (an object-only run casts no vote)
    // but READABLE via `runs_in` — a `Document` exporter reads it straight off
    // the paragraph buffer. Every path here is `openapp::`-rooted.
    use std::any::Any;
    use std::rc::Rc;

    let teal = Color::rgb(0, 150, 140);
    let mut model = RichDocModel::new();
    model.push_paragraph("XY", RichStyle::plain());
    let start = DocCaret {
        block: 0,
        pos: BytePos(0),
    };
    // Colour "XY" red FIRST, then insert the object BETWEEN them so it inherits
    // the coloured run (a later `set_run_color` would skip the object's bytes;
    // the object takes its style at insertion, left-biased).
    model.set_run_color(
        start,
        DocCaret {
            block: 0,
            pos: BytePos(2),
        },
        Some(teal),
    );
    model.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Rc::new(1u8) as Rc<dyn Any>,
    );
    let obj = '\u{FFFC}'.len_utf8();
    let oa = DocCaret {
        block: 0,
        pos: BytePos(1),
    };
    let ob = DocCaret {
        block: 0,
        pos: BytePos(1 + obj),
    };

    // The style comes back through `runs_in` (StyledString keeps object runs).
    let text: &StyledString = model.paragraph(0).text();
    let runs: Vec<(std::ops::Range<BytePos>, RichStyle)> = text
        .runs_in(BytePos(1)..BytePos(1 + obj))
        .map(|(r, s)| (r, s.clone()))
        .collect();
    assert!(
        !runs.is_empty(),
        "a run covers the object char, got {runs:?}"
    );
    assert_eq!(
        runs[0].1.color,
        Some(teal),
        "the object run's colour is readable umbrella-only via runs_in"
    );
    // Contrast: the vote engine still hides it (deliberate asymmetry).
    assert!(
        model.span_run_color(oa, ob).is_empty(),
        "span_run_color hides the object-only run's style (casts no vote)"
    );
}
