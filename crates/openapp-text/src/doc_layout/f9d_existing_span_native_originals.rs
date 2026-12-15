//! Existing sparse-span source originals; no new document mutation API.
//! Outside only: register after checked whole F9c, before F9d producers.
use super::*;
use crate::{BytePos, RichStyle, StyledString};
use openapp_model::CellRect;
use openapp_paint::Color;
use std::cell::Cell;
fn style() -> TextStyle {
    TextStyle::plain(16.0, Color::rgb(0, 0, 0))
}
fn native_cell(index: &DocLayoutIndex, column: usize) -> &TableCellLayout {
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("real native original table")
    };
    &rows[0].cells[column]
}
#[cfg(feature = "skia")]
#[test]
fn existing_original_column_span_shapes_anchor_at_its_full_native_span_width() {
    let mut model = RichDocModel::new();
    model.push_table(1, 2);
    let source = StyledParagraphCell::with_text("MMMM ".repeat(20), RichStyle::plain());
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), source.clone()));
    // Existing in-crate read seam exposes the already canonical sparse span
    // owner. Build valid merged source BEFORE any native preparation; do not
    // introduce a public raw mutable grid or bypass a managed edit transaction.
    model
        .block(0)
        .as_table()
        .unwrap()
        .grid()
        .merge(CellRect::new(0, 0, 0, 1))
        .unwrap();
    let span = model
        .block(0)
        .as_table()
        .unwrap()
        .grid()
        .span_at(CellAddr::new(0, 1))
        .unwrap();
    assert_eq!(span.anchor, CellAddr::new(0, 0));
    assert_eq!((span.rows, span.cols), (1, 2));
    let mut reference = RichDocModel::new();
    reference.push_table(1, 1);
    assert!(reference.set_table_cell(0, CellAddr::new(0, 0), source));
    let mut actual = DocLayoutIndex::new();
    actual.relayout(&model, &style(), 400.0);
    let mut expected = DocLayoutIndex::new();
    expected.relayout(&reference, &style(), 400.0);
    let original = &native_cell(&actual, 0).paras[0].shaped;
    let full = &native_cell(&expected, 0).paras[0].shaped;
    assert!(full.line_count() > 1 && original.text_byte_len() == full.text_byte_len());
    eprintln!(
        "MERGED_NATIVE_SOURCE actual_lines={},full_width_lines={}",
        original.line_count(),
        full.line_count()
    );
    assert_eq!(original.line_count(),full.line_count(),
        "an existing original column span must shape its anchor at the complete merged native width");
    for line in 0..full.line_count() {
        assert_eq!(original.line_range(line), full.line_range(line));
        assert_eq!(original.line_box(line), full.line_box(line));
    }
    // Existing original slot geometry remains the columns' width SSOT.
    assert_eq!(
        (native_cell(&actual, 0).x, native_cell(&actual, 0).width),
        (0.0, 200.0)
    );
    assert_eq!(
        (native_cell(&actual, 1).x, native_cell(&actual, 1).width),
        (200.0, 200.0)
    );
}
struct Objects {
    measures: Cell<usize>,
}
impl DocObjectRenderer for Objects {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), 0)
    }
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        Size {
            width: 40.0,
            height: 27.0,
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
#[test]
fn existing_covered_source_keeps_its_data_without_native_object_measure_or_geometry_ownership() {
    let mut model = RichDocModel::new();
    model.push_table(1, 2);
    assert!(model.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("anchor", RichStyle::plain())
    ));
    let payload = Rc::new(7_u64);
    let weak = Rc::downgrade(&payload);
    let mut text = StyledString::with_text("hidden ", RichStyle::plain());
    text.insert_object(BytePos(text.as_str().len()), payload.clone());
    drop(payload);
    let mut covered = StyledParagraphCell::default();
    covered.paras[0].text = text;
    assert!(model.set_table_cell(0, CellAddr::new(0, 1), covered));
    model
        .block(0)
        .as_table()
        .unwrap()
        .grid()
        .merge(CellRect::new(0, 0, 0, 1))
        .unwrap();
    assert_eq!(
        model
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 1)
            .paras[0]
            .text
            .objects()
            .count(),
        1,
        "merge retains original covered payload for later unmerge/history"
    );
    let objects = Objects {
        measures: Cell::new(0),
    };
    let mut index = DocLayoutIndex::new();
    index.relayout_with_renderers(&model, &style(), 400.0, None, Some(&objects));
    eprintln!("MERGED_HIDDEN_NATIVE_MEASURES={}", objects.measures.get());
    assert_eq!(
        objects.measures.get(),
        0,
        "a covered original cell object must not enter native measurement or painted resources"
    );
    assert!(
        native_cell(&index, 1).paras.is_empty(),
        "covered slot has no duplicate native paragraph owner"
    );
    drop(model);
    assert!(
        weak.upgrade().is_none(),
        "native geometry cannot retain the hidden original payload"
    );
}
