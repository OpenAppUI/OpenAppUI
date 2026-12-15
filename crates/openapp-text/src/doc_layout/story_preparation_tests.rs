//! Native public-consumer controls for the shared story preparation adapter.
use super::*;
use crate::{BytePos, DocCaret, ParagraphIndents, RichStyle};
use openapp_paint::Color;
use std::cell::RefCell;
const TAIL: &str = " alpha beta gamma delta epsilon zeta eta theta iota kappa lambda";
#[derive(Clone, Default)]
struct Probe(Rc<RefCell<Vec<(f32, f32)>>>);
impl DocObjectRenderer for Probe {
    fn measure(&self, _: &dyn Any, ctx: &ObjectMeasureCtx) -> Size {
        self.0
            .borrow_mut()
            .push((ctx.avail_width, ctx.style.font_size));
        Size {
            width: 80.0,
            height: 64.0,
        }
    }
    fn paint(
        &self,
        _: &dyn Any,
        _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
}
fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}
fn cell_model(props: ParagraphProps) -> (RichDocModel, StyledParagraphCell) {
    let mut model = RichDocModel::new();
    model.push_table(1, 1);
    let mut cell = StyledParagraphCell::with_text(TAIL, RichStyle::plain());
    cell.paras[0].props = props;
    cell.paras[0].text.insert_object(BytePos(0), Rc::new(7_u32));
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell.clone()));
    (model, cell)
}
fn body_model(props: ParagraphProps) -> RichDocModel {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), TAIL);
    model.insert_object(DocCaret::start(), Rc::new(7_u32));
    model.set_paragraph_props(0, props);
    model
}
fn same_geometry(a: &LaidOutParagraph, b: &LaidOutParagraph, text: &str) {
    assert_eq!(a.height(), b.height());
    assert_eq!(a.line_count(), b.line_count());
    assert_eq!(a.placeholder_rects(), b.placeholder_rects());
    for row in 0..a.line_count() {
        assert_eq!(a.line_range(row), b.line_range(row));
    }
    for byte in (0..=text.len()).filter(|&byte| text.is_char_boundary(byte)) {
        assert_eq!(
            a.caret_rect(BytePos(byte)),
            b.caret_rect(BytePos(byte)),
            "native caret at source byte {byte}"
        );
    }
}
#[test]
fn body_cell_and_provisional_keep_actual_style_wrap_marker_and_object_context() {
    let props = ParagraphProps {
        font_size: Some(26.0),
        line_spacing: 1.5,
        list: ListStyle::Bullet,
        indents: ParagraphIndents {
            left: 24.0,
            right: 36.0,
            first_line: 0.0,
        },
        ..Default::default()
    };
    let (model, cell) = cell_model(props);
    let probe = Probe::default();
    let mut index = DocLayoutIndex::new();
    index.relayout_with_renderers(&model, &base(), 300.0, None, Some(&probe));
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("actual table required")
    };
    let prepared = rows[0].cells[0].paras[0].clone();
    assert_eq!(
        prepared.object_ids,
        cell.paras[0]
            .text
            .objects()
            .map(|(id, _, _)| id)
            .collect::<Vec<_>>()
    );
    assert_eq!(prepared.indent, 24.0 + LIST_INDENT);
    assert_eq!(
        prepared.shaped.placeholder_rects()[0].size,
        Size {
            width: 80.0,
            height: 64.0
        }
    );
    assert_eq!(
        *probe.0.borrow(),
        vec![(
            300.0 - 2.0 * TABLE_CELL_PADDING - 24.0 - LIST_INDENT - 36.0,
            26.0
        )]
    );
    let provisional = index.layout_provisional_paragraph_with_objects(
        &cell.paras[0].text,
        props,
        &base(),
        300.0 - 2.0 * TABLE_CELL_PADDING,
        Some(&probe),
    );
    same_geometry(&prepared.shaped, &provisional, cell.paras[0].text.as_str());
    assert_eq!(
        probe.0.borrow().len(),
        1,
        "provisional uses the existing actual cell measure cache"
    );
    let body = body_model(props);
    let mut body_index = DocLayoutIndex::new();
    body_index.relayout_with_renderers(
        &body,
        &base(),
        300.0 - 2.0 * TABLE_CELL_PADDING,
        None,
        Some(&probe),
    );
    same_geometry(
        &prepared.shaped,
        body_index.entries()[0].shaped().unwrap(),
        body.paragraph(0).text().as_str(),
    );
    let marker = prepared.marker.as_ref().unwrap();
    let body_marker = body_index.entries()[0].marker.as_ref().unwrap();
    assert_eq!(marker.0, body_marker.0);
    assert_eq!(marker.1.height(), body_marker.1.height());
}
#[test]
fn unrelated_cell_edit_keeps_the_original_body_shape_rc_but_base_change_does_not() {
    let (mut model, _) = cell_model(ParagraphProps::default());
    model.insert_text(
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        "stable body",
    );
    let mut index = DocLayoutIndex::new();
    index.relayout(&model, &base(), 300.0);
    let carried = Rc::clone(index.entries()[1].shaped().unwrap());
    assert!(model.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("changed cell", RichStyle::plain())
    ));
    index.relayout(&model, &base(), 300.0);
    assert!(
        Rc::ptr_eq(&carried, index.entries()[1].shaped().unwrap()),
        "fresh table work preserves actual unchanged body Rc reuse"
    );
    index.relayout(&model, &TextStyle::plain(28.0, Color::rgb(0, 0, 0)), 300.0);
    assert!(!Rc::ptr_eq(&carried, index.entries()[1].shaped().unwrap()));
}
#[test]
fn duplicate_live_cell_occurrences_do_not_keep_retired_body_measure_slots() {
    let (mut model, shared) = cell_model(ParagraphProps::default());
    for _ in 1..8 {
        assert!(model.insert_col(0, model.block(0).as_table().unwrap().cols()));
    }
    for col in 1..8 {
        assert!(model.set_table_cell(0, CellAddr::new(0, col), shared.clone()));
    }
    for _ in 0..4 {
        model.insert_object(
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            Rc::new(7_u32),
        );
    }
    let mut index = DocLayoutIndex::new();
    let probe = Probe::default();
    index.relayout_with_renderers(&model, &base(), 800.0, None, Some(&probe));
    assert_eq!(index.object_measure_count(), 5);
    assert_eq!(probe.0.borrow().len(), 5);
    model.delete_range(
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        DocCaret {
            block: 1,
            pos: BytePos(12),
        },
    );
    index.relayout_with_renderers(&model, &base(), 800.0, None, Some(&probe));
    assert_eq!(index.object_measure_count(), 1);
    assert_eq!(
        probe.0.borrow().len(),
        5,
        "retained shared cell object remains a real cache hit"
    );
}
#[test]
fn missing_renderer_uses_the_same_real_fallback_placeholder_in_all_three_consumers() {
    let props = ParagraphProps {
        font_size: Some(26.0),
        ..Default::default()
    };
    let (model, cell) = cell_model(props);
    let mut index = DocLayoutIndex::new();
    index.relayout(&model, &base(), 300.0);
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("table")
    };
    let cell_shape = Rc::clone(&rows[0].cells[0].paras[0].shaped);
    let rects = cell_shape.placeholder_rects();
    assert_eq!(rects.len(), 1);
    assert!(rects[0].size.width > 0.0 && rects[0].size.height > 0.0);
    let provisional = index.layout_provisional_paragraph(
        &cell.paras[0].text,
        props,
        &base(),
        300.0 - 2.0 * TABLE_CELL_PADDING,
    );
    same_geometry(&cell_shape, &provisional, cell.paras[0].text.as_str());
    let body = body_model(props);
    let mut body_index = DocLayoutIndex::new();
    body_index.relayout(&body, &base(), 300.0 - 2.0 * TABLE_CELL_PADDING);
    same_geometry(
        &cell_shape,
        body_index.entries()[0].shaped().unwrap(),
        body.paragraph(0).text().as_str(),
    );
}
#[test]
fn rtl_source_boundaries_spacing_and_signed_insets_match_body_cell_and_provisional() {
    let text = "مرحبا بالعالم كلمات عربية 123 שלום עוד מילים לסדרת שורות";
    let props = ParagraphProps {
        font_size: Some(26.0),
        line_spacing: 2.0,
        indents: ParagraphIndents {
            left: -6.0,
            right: 36.0,
            first_line: 0.0,
        },
        ..Default::default()
    };
    let style = TextStyle {
        direction: LayoutDirection::Rtl,
        ..base()
    };
    let mut model = RichDocModel::new();
    model.push_table(1, 1);
    let mut cell = StyledParagraphCell::with_text(text, RichStyle::plain());
    cell.paras[0].props = props;
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell.clone()));
    let mut index = DocLayoutIndex::new();
    index.set_window_direction(crate::LayoutDirection::Rtl);
    index.relayout(&model, &style, 300.0);
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("table")
    };
    let cell_shape = Rc::clone(&rows[0].cells[0].paras[0].shaped);
    assert!(cell_shape.line_count() > 1);
    let provisional = index.layout_provisional_paragraph(
        &cell.paras[0].text,
        props,
        &style,
        300.0 - 2.0 * TABLE_CELL_PADDING,
    );
    same_geometry(&cell_shape, &provisional, text);
    let mut body = RichDocModel::new();
    body.insert_text(DocCaret::start(), text);
    body.set_paragraph_props(0, props);
    let mut body_index = DocLayoutIndex::new();
    body_index.set_window_direction(crate::LayoutDirection::Rtl);
    body_index.relayout(&body, &style, 300.0 - 2.0 * TABLE_CELL_PADDING);
    same_geometry(&cell_shape, body_index.entries()[0].shaped().unwrap(), text);
    assert_eq!(body_index.entries()[0].indent, -6.0);
}
