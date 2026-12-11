//! F4a1 behavioral witnesses: new APIs require the shared adapter and one AP18.
#![forbid(unsafe_code)]
use openapp_geo::LayoutDirection;
use openapp_geo::MemoEq;
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::{
    Affinity, BlockLayoutKind, BytePos, CellCaret, DocAddress, DocCaret, DocLayoutIndex,
    DocParagraphEdit, DocSelection, DocTextEdit, LaidOutParagraph, ListStyle, ParagraphIndents,
    ParagraphOptions, ParagraphProps, ResolvedDocAddress, RichDocModel, RichStyle,
    StyledParagraphCell, TextLayoutEngine, TextStyle,
};
use std::rc::Rc;
const TEXT: &str =
    "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma";
fn insets() -> ParagraphIndents {
    ParagraphIndents::default()
        .with_left(24.0)
        .with_right(36.0)
        .with_first_line(-12.0)
}
fn base() -> TextStyle {
    TextStyle::plain(16.0, Color::rgb(0, 0, 0))
}
fn seed() -> RichDocModel {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), TEXT);
    m.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(TEXT.len()),
        },
        2,
        1,
    );
    assert!(m.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text(TEXT, RichStyle::plain())
    ));
    m
}
fn address(m: &RichDocModel, in_cell: bool, byte: usize) -> DocAddress {
    let target = if in_cell {
        ResolvedDocAddress::Cell {
            caret: CellCaret::new(1, 0, 0, BytePos(byte)),
            affinity: Affinity::Downstream,
        }
    } else {
        ResolvedDocAddress::Document {
            caret: DocCaret {
                block: 0,
                pos: BytePos(byte),
            },
            affinity: Affinity::Downstream,
        }
    };
    m.address_of(target).unwrap()
}
fn point(caret: DocAddress) -> DocSelection {
    DocSelection::new(caret)
}
fn props(m: &RichDocModel, in_cell: bool) -> ParagraphProps {
    if in_cell {
        m.block(1).as_table().unwrap().cell_or_default(0, 0).paras[0].props
    } else {
        m.paragraph(0).props()
    }
}
fn set_cell_props(m: &mut RichDocModel, value: ParagraphProps) {
    let mut cell = m.block(1).as_table().unwrap().cell_or_default(0, 0);
    cell.paras[0].props = value;
    assert!(m.set_table_cell(1, CellAddr::new(0, 0), cell));
}
fn same_shape(actual: &LaidOutParagraph, expected: &LaidOutParagraph) {
    assert!(
        actual.height().is_finite() && actual.height() > 0.0,
        "real native fonts must shape"
    );
    assert_eq!(
        actual.line_count(),
        expected.line_count(),
        "independent width changes actual wrap count"
    );
    for row in 0..expected.line_count() {
        assert_eq!(
            actual.line_range(row),
            expected.line_range(row),
            "row {row} uses the independently shaped source range"
        );
        assert_eq!(actual.line_box(row), expected.line_box(row));
        let byte = BytePos(expected.line_range(row).start);
        assert_eq!(actual.caret_rect(byte), expected.caret_rect(byte));
    }
}
fn oracle(
    m: &RichDocModel,
    width: f32,
    style: &TextStyle,
    fallback: LayoutDirection,
) -> LaidOutParagraph {
    oracle_with_first_line(m, width, style, fallback, 0.0)
}
fn oracle_with_first_line(
    m: &RichDocModel,
    width: f32,
    style: &TextStyle,
    fallback: LayoutDirection,
    first_line: f32,
) -> LaidOutParagraph {
    TextLayoutEngine::new().layout_styled_with_options(
        m.paragraph(0).text(),
        style,
        width,
        ParagraphOptions::default().with_first_line(first_line),
        fallback,
    )
}
#[test]
fn body_and_cell_share_finite_normalization_and_owned_field_noop() {
    let mut m = seed();
    let raw = ParagraphProps::default().with_font_size(Some(f32::NAN));
    let before = m.version();
    m.set_paragraph_props(0, raw);
    assert_eq!(
        m.version(),
        before,
        "invalid body font size refuses without a write"
    );
    set_cell_props(&mut m, raw);
    let invalid = ParagraphIndents::default()
        .with_left(f32::NAN)
        .with_right(f32::INFINITY)
        .with_first_line(f32::NEG_INFINITY);
    for in_cell in [false, true] {
        let selection = point(address(&m, in_cell, 0));
        let version = m.version();
        assert!(
            !m.edit_paragraphs(selection, DocParagraphEdit::Indents(invalid)),
            "normalized zero remains a no-op despite unrelated NaN size"
        );
        assert_eq!(m.version(), version);
        assert!(m.edit_paragraphs(selection, DocParagraphEdit::Indents(insets())));
        assert_eq!(
            props(&m, in_cell).indents,
            insets(),
            "signed first-line carrier is retained for F4a2"
        );
        if in_cell {
            assert!(props(&m, in_cell).font_size.unwrap().is_nan());
        } else {
            assert_eq!(
                props(&m, in_cell).font_size,
                None,
                "body admission refuses malformed font size"
            );
        }
        let version = m.version();
        assert!(!m.edit_paragraphs(selection, DocParagraphEdit::Indents(insets())));
        assert_eq!(m.version(), version);
        assert!(m.edit_paragraphs(selection, DocParagraphEdit::Indents(invalid)));
        assert_eq!(props(&m, in_cell).indents, ParagraphIndents::default());
    }
}
#[test]
fn import_normalizes_each_component_and_memo_equality_observes_indents() {
    let mut m = seed();
    m.set_paragraph_props(
        0,
        ParagraphProps::default().with_indents(
            ParagraphIndents::default()
                .with_left(-18.0)
                .with_right(f32::NAN)
                .with_first_line(f32::INFINITY),
        ),
    );
    let got = m.paragraph(0).props();
    assert_eq!(
        got.indents,
        ParagraphIndents::default()
            .with_left(-18.0)
            .with_right(0.0)
            .with_first_line(0.0)
    );
    assert!(
        !got.memo_eq(&ParagraphProps::default()),
        "reactive total equality includes the new owned group"
    );
    let raw = ParagraphIndents::default()
        .with_left(f32::NAN)
        .with_right(1.0)
        .with_first_line(-2.0);
    assert!(
        raw.memo_eq(&raw),
        "new float carrier has total reflexive equality"
    );
}
#[test]
fn cross_story_selection_refuses_indents_without_any_write() {
    let mut m = seed();
    let before = m.version();
    let selection =
        DocSelection::new(address(&m, true, 0)).with_anchor(Some(address(&m, false, 0)));
    assert!(!m.edit_paragraphs(selection, DocParagraphEdit::Indents(insets())));
    assert_eq!(m.version(), before);
    assert_eq!(props(&m, false), ParagraphProps::default());
    assert_eq!(props(&m, true), ParagraphProps::default());
}
#[test]
fn native_split_merge_and_paste_preserve_each_storys_owned_indents() {
    for in_cell in [false, true] {
        let mut m = seed();
        let at = point(address(&m, in_cell, 2));
        assert!(m.edit_paragraphs(at, DocParagraphEdit::Indents(insets())));
        let after = m.edit_text(at, DocTextEdit::Split).unwrap();
        if in_cell {
            let c = m.block(1).as_table().unwrap().cell_or_default(0, 0);
            assert_eq!(c.paras.len(), 2);
            assert!(c.paras.iter().all(|p| p.props.indents == insets()));
        } else {
            assert_eq!(m.paragraph(1).props().indents, insets());
        }
        let after = m.edit_text(after, DocTextEdit::DeleteBackward).unwrap();
        assert_eq!(props(&m, in_cell).indents, insets());
        let selection = DocSelection::new(address(&m, in_cell, TEXT.len()))
            .with_anchor(Some(address(&m, in_cell, 0)));
        let slice = m.slice_selection(selection).unwrap();
        let target = point(address(&m, !in_cell, 0));
        let receiving = ParagraphIndents::default()
            .with_left(7.0)
            .with_right(11.0)
            .with_first_line(-3.0);
        assert!(m.edit_paragraphs(target, DocParagraphEdit::Indents(receiving)));
        m.paste_selection(target, &slice).unwrap();
        assert_eq!(
            props(&m, !in_cell).indents,
            receiving,
            "existing text-fragment paste preserves receiving paragraph props"
        );
        assert_eq!(
            props(&m, in_cell).indents,
            insets(),
            "copying native text never mutates source paragraph props"
        );
        assert!(m.resolve_address(after.caret).is_some());
    }
}
#[test]
fn body_left_and_right_insets_change_actual_lines_and_leave_sibling_shape_cached() {
    let mut m = seed();
    let mut index = DocLayoutIndex::new();
    let style = base();
    index.relayout(&m, &style, 240.0);
    let untouched = Rc::clone(index.entries()[2].shaped().unwrap());
    let zero = oracle(&m, 240.0, &style, LayoutDirection::Ltr);
    same_shape(index.entries()[0].shaped().unwrap(), &zero);
    m.set_paragraph_props(0, ParagraphProps::default().with_indents(insets()));
    index.relayout(&m, &style, 240.0);
    let expected =
        oracle_with_first_line(&m, 180.0, &style, LayoutDirection::Ltr, insets().first_line);
    assert_ne!(
        (0..zero.line_count())
            .map(|row| zero.line_range(row))
            .collect::<Vec<_>>(),
        (0..expected.line_count())
            .map(|row| expected.line_range(row))
            .collect::<Vec<_>>(),
        "the complete native wrap sequence distinguishes layout from an origin-only translation"
    );
    assert_eq!(index.entries()[0].indent, 24.0);
    same_shape(index.entries()[0].shaped().unwrap(), &expected);
    assert!(
        Rc::ptr_eq(&untouched, index.entries()[2].shaped().unwrap()),
        "unaffected sibling keeps its native shape"
    );
}
#[test]
fn right_only_inset_rewraps_without_changing_physical_left() {
    let mut m = seed();
    let style = base();
    let mut index = DocLayoutIndex::new();
    m.set_paragraph_props(
        0,
        ParagraphProps::default().with_indents(ParagraphIndents::default().with_right(60.0)),
    );
    index.relayout(&m, &style, 240.0);
    assert_eq!(index.entries()[0].indent, 0.0);
    same_shape(
        index.entries()[0].shaped().unwrap(),
        &oracle(&m, 180.0, &style, LayoutDirection::Ltr),
    );
}
#[test]
fn list_inset_is_added_once_and_physical_insets_are_direction_independent() {
    for rtl in [false, true] {
        let mut m = seed();
        let mut style = base();
        style.direction = if rtl {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        };
        m.set_paragraph_props(
            0,
            ParagraphProps::default()
                .with_indents(insets())
                .with_list(ListStyle::Bullet)
                .with_list_level(1),
        );
        let mut index = DocLayoutIndex::new();
        index.set_window_direction(if rtl {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        });
        index.relayout(&m, &style, 240.0);
        assert_eq!(
            index.entries()[0].indent,
            80.0,
            "physical left24 plus exactly two list levels56"
        );
        assert!(index.entries()[0].marker.is_some());
        same_shape(
            index.entries()[0].shaped().unwrap(),
            &oracle_with_first_line(
                &m,
                124.0,
                &style,
                if rtl {
                    LayoutDirection::Rtl
                } else {
                    LayoutDirection::Ltr
                },
                insets().first_line,
            ),
        );
    }
}
#[test]
fn cell_padded_width_and_provisional_shape_share_the_committed_inset_policy() {
    let mut m = seed();
    set_cell_props(&mut m, ParagraphProps::default().with_indents(insets()));
    let mut index = DocLayoutIndex::new();
    let style = base();
    index.relayout(&m, &style, 240.0);
    let (shaped, width) = {
        let BlockLayoutKind::Table(rows) = &index.entries()[1].kind else {
            panic!("actual table layout required")
        };
        let c = &rows[0].cells[0];
        assert_eq!(c.paras[0].indent, 24.0);
        (
            Rc::clone(&c.paras[0].shaped),
            c.width - 2.0 * openapp_text::TABLE_CELL_PADDING,
        )
    };
    let expected = oracle_with_first_line(
        &m,
        width - 60.0,
        &style,
        LayoutDirection::Ltr,
        insets().first_line,
    );
    same_shape(&shaped, &expected);
    let cell = m.block(1).as_table().unwrap().cell_or_default(0, 0);
    let provisional =
        index.layout_provisional_paragraph(&cell.paras[0].text, cell.paras[0].props, &style, width);
    same_shape(&provisional, &expected);
    let BlockLayoutKind::Table(rows) = &index.entries()[1].kind else {
        unreachable!()
    };
    assert!(
        Rc::ptr_eq(&shaped, &rows[0].cells[0].paras[0].shaped),
        "provisional shape never replaces committed layout"
    );
}
#[test]
fn exhausted_width_and_raw_nonfinite_cell_props_keep_real_geometry_finite() {
    let mut m = seed();
    let style = base();
    let mut index = DocLayoutIndex::new();
    m.set_paragraph_props(
        0,
        ParagraphProps::default().with_indents(
            ParagraphIndents::default()
                .with_left(500.0)
                .with_right(500.0)
                .with_first_line(0.0),
        ),
    );
    index.relayout(&m, &style, 240.0);
    same_shape(
        index.entries()[0].shaped().unwrap(),
        &oracle(&m, 1.0, &style, LayoutDirection::Ltr),
    );
    set_cell_props(
        &mut m,
        ParagraphProps::default().with_indents(
            ParagraphIndents::default()
                .with_left(f32::NAN)
                .with_right(f32::NEG_INFINITY)
                .with_first_line(f32::INFINITY),
        ),
    );
    index.relayout(&m, &style, 240.0);
    let BlockLayoutKind::Table(rows) = &index.entries()[1].kind else {
        unreachable!()
    };
    let c = &rows[0].cells[0];
    assert_eq!(c.paras[0].indent, 0.0);
    same_shape(
        &c.paras[0].shaped,
        &oracle(
            &m,
            c.width - 2.0 * openapp_text::TABLE_CELL_PADDING,
            &style,
            LayoutDirection::Ltr,
        ),
    );
}
#[test]
fn inline_object_body_uses_the_same_narrowed_wrap_as_plain_text() {
    let mut m = seed();
    m.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(6),
        },
        Rc::new(()),
    );
    let mut reference = m.clone();
    m.set_paragraph_props(0, ParagraphProps::default().with_indents(insets()));
    reference.set_paragraph_props(
        0,
        ParagraphProps::default()
            .with_indents(ParagraphIndents::default().with_first_line(insets().first_line)),
    );
    let mut actual = DocLayoutIndex::new();
    let mut expected = DocLayoutIndex::new();
    actual.relayout(&m, &base(), 240.0);
    expected.relayout(&reference, &base(), 180.0);
    assert_eq!(actual.entries()[0].indent, 24.0);
    assert_eq!(actual.entries()[0].object_ids.len(), 1);
    same_shape(
        actual.entries()[0].shaped().unwrap(),
        expected.entries()[0].shaped().unwrap(),
    );
}

#[test]
fn derived_paragraph_props_publish_each_indent_component_without_model_or_layout() {
    openapp_widgets_testkit::on_main(|| {
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            let source = openapp_signals::Signal::new(ParagraphProps::default());
            let input = source.clone();
            let memo = openapp_signals::derived(move || input.get());
            openapp_signals::SignalRuntime::flush();
            for indents in [
                ParagraphIndents::default().with_left(12.0),
                ParagraphIndents::default().with_right(-3.0),
                ParagraphIndents::default().with_first_line(-4.0),
            ] {
                source.set(ParagraphProps::default().with_indents(indents));
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    memo.peek().indents,
                    indents,
                    "native derived consumers must observe each indent-only change"
                );
            }
        });
    });
}
