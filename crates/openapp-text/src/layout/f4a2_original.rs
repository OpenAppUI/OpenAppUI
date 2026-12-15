//! Prepared original feature RED: existing typed first_line is stored but unrendered.
//! Registered existing-API native witnesses; no outcome is claimed until the actual controller runs.
#![forbid(unsafe_code)]
use crate::{
    BlockLayoutKind, BytePos, Direction, DocCaret, DocLayoutIndex, LayoutDirection,
    ParagraphIndents, ParagraphOptions, ParagraphProps, RichDocModel, RichStyle,
    StyledParagraphCell, TextLayoutEngine, TextStyle,
};
use openapp_paint::Color;
const TEXT: &str =
    "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma";
fn style(rtl: bool) -> TextStyle {
    let mut s = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    s.direction = if rtl {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    };
    s
}
fn props(first_line: f32) -> ParagraphProps {
    ParagraphProps {
        indents: ParagraphIndents {
            left: 24.0,
            right: 36.0,
            first_line,
        },
        ..Default::default()
    }
}
fn first_row(delta: f32, rtl: bool, text: &str) {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), text);
    model.set_paragraph_props(0, props(delta));
    let base = style(rtl);
    let fallback = if rtl { Direction::Rtl } else { Direction::Ltr };
    let mut index = DocLayoutIndex::new();
    index.set_window_direction(fallback.into());
    index.relayout(&model, &base, 240.0);
    let engine = TextLayoutEngine::new();
    let ordinary = engine.layout_styled_with_options(
        model.paragraph(0).text(),
        &base,
        180.0,
        ParagraphOptions::default(),
        fallback.into(),
    );
    let oracle = engine.layout_styled_with_options(
        model.paragraph(0).text(),
        &base,
        180.0 - delta,
        ParagraphOptions::default(),
        fallback.into(),
    );
    assert!(
        ordinary.line_count() > 1 && oracle.line_count() > 1,
        "real native wrapping required"
    );
    assert_ne!(
        ordinary.line_range(0),
        oracle.line_range(0),
        "independent native corpus must distinguish first-row width"
    );
    let actual = index.entries()[0].shaped().unwrap();
    assert_eq!(
        actual.line_range(0),
        oracle.line_range(0),
        "authored first-line delta must change the actual first visual break"
    );
    let expected_x = oracle.caret_rect(BytePos(0)).origin.x + if rtl { 0.0 } else { delta };
    assert!(
        (actual.caret_rect(BytePos(0)).origin.x - expected_x).abs() < 0.01,
        "first native caret follows logical inline-start delta"
    );
    assert_eq!(
        index.entries()[0].indent,
        24.0,
        "physical paragraph inset stays separate from first-row offset"
    );
}
#[test]
fn positive_first_line_changes_the_actual_native_break_and_start_caret() {
    first_row(40.0, false, TEXT);
}
#[test]
fn hanging_first_line_really_widens_the_first_native_row() {
    first_row(-40.0, false, TEXT);
}
#[test]
fn rtl_first_line_uses_the_resolved_inline_start() {
    first_row(60.0,true,"مرحبا بالعالم هذا نص عربي مع كلمات كثيرة وأرقام 123 وبعض الكلمات الأخرى لاختبار السطر الأول والسطور التالية");
}
#[test]
fn cell_and_provisional_first_line_use_the_same_real_first_row_budget() {
    let mut model = RichDocModel::new();
    let table = model.push_table(1, 1);
    let mut cell = StyledParagraphCell::with_text(TEXT, RichStyle::plain());
    cell.paras[0].props = props(80.0);
    assert!(model.set_table_cell(0, openapp_model::CellAddr::new(0, 0), cell.clone()));
    let base = style(false);
    let mut index = DocLayoutIndex::new();
    index.relayout(&model, &base, 300.0);
    assert_eq!(index.entries()[0].id, table);
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("native table required")
    };
    let layout = &rows[0].cells[0];
    let width = layout.width - 2.0 * crate::TABLE_CELL_PADDING;
    let engine = TextLayoutEngine::new();
    let oracle = engine.layout_styled_with_options(
        &cell.paras[0].text,
        &base,
        width - 140.0,
        ParagraphOptions::default(),
        crate::LayoutDirection::Ltr,
    );
    let ordinary = engine.layout_styled_with_options(
        &cell.paras[0].text,
        &base,
        width - 60.0,
        ParagraphOptions::default(),
        crate::LayoutDirection::Ltr,
    );
    assert_ne!(
        ordinary.line_range(0),
        oracle.line_range(0),
        "cell corpus distinguishes actual first-row wrap"
    );
    assert_eq!(
        layout.paras[0].shaped.line_range(0),
        oracle.line_range(0),
        "native cell must consume authored first-line width"
    );
    let provisional =
        index.layout_provisional_paragraph(&cell.paras[0].text, cell.paras[0].props, &base, width);
    assert_eq!(
        provisional.line_range(0),
        oracle.line_range(0),
        "off-model provisional shape must use the same first-row policy"
    );
}
#[test]
fn zero_first_line_remains_the_existing_native_shape_control() {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), TEXT);
    model.set_paragraph_props(0, props(0.0));
    let base = style(false);
    let mut index = DocLayoutIndex::new();
    index.relayout(&model, &base, 240.0);
    let expected = TextLayoutEngine::new().layout_styled_with_options(
        model.paragraph(0).text(),
        &base,
        180.0,
        ParagraphOptions::default(),
        crate::LayoutDirection::Ltr,
    );
    let actual = index.entries()[0].shaped().unwrap();
    assert_eq!(actual.line_count(), expected.line_count());
    for row in 0..expected.line_count() {
        assert_eq!(actual.line_range(row), expected.line_range(row));
        assert_eq!(
            actual.caret_rect(BytePos(expected.line_range(row).start)),
            expected.caret_rect(BytePos(expected.line_range(row).start))
        );
    }
}
