//! w5-186: a numeric merged cell aligns once over its union, without an interior rule.
use openapp_geo::space::{Committed, Rect};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_paint::test_support::mock::{MockPainter, ParagraphRecord};
const COLUMN: f32 = 80.0;
const ROW: f32 = 28.0;
fn paint(merged: bool) -> MockPainter {
    let model = SparseGridModel::new();
    model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(88)));
    model.set_cell(CellAddr::new(1, 1), CellContent::Empty);
    for i in 0..2 {
        model.set_col_width(i, COLUMN);
        model.set_row_height(i, ROW);
    }
    if merged {
        model
            .merge(openapp_model::CellRect {
                r0: 0,
                c0: 0,
                r1: Some(1),
                c1: Some(1),
            })
            .unwrap();
    }
    let mut sheet = openapp_widgets::sheet_view(model);
    let bounds = Rect::<Committed>::new(0.0, 0.0, 300.0, 160.0);
    let _geometry = crate::common::prepare_widget_geometry(&mut sheet, bounds);
    crate::common::paint_into_mock(&sheet, bounds)
}
fn value(mock: &MockPainter) -> &ParagraphRecord {
    // In this two-column / short viewport fixture every header is one glyph;
    // the numeric 88 is the sole two-glyph paragraph. Missing/extra value fails.
    let candidates: Vec<_> = mock
        .paragraph_records()
        .iter()
        .filter(|p| p.glyph_count == 2)
        .collect();
    assert_eq!(candidates.len(), 1, "one value run, got {candidates:?}");
    candidates[0]
}
#[test]
fn merged_value_uses_the_union_alignment_not_the_anchor_cell_box() {
    crate::common::on_main(|| {
        let ordinary = paint(false);
        let merged = paint(true);
        let a = value(&ordinary);
        let b = value(&merged);
        assert!((b.origin.x - a.origin.x - COLUMN).abs() < 0.001,
            "w5-186: merged numeric value stays at anchor x {}; union trailing alignment requires +{COLUMN}, got {}", a.origin.x, b.origin.x);
        assert!(
            (b.origin.y - a.origin.y - ROW / 2.0).abs() < 0.001,
            "w5-186: merged value must centre over the doubled row band"
        );
        assert_eq!(
            a.intrinsic_size, b.intrinsic_size,
            "merging changes allocation, not glyph metrics"
        );
    });
}
#[test]
fn merged_span_emits_no_cell_height_rule_at_its_interior_column_edge() {
    crate::common::on_main(|| {
        let ordinary = paint(false);
        let merged = paint(true);
        let a = value(&ordinary);
        let anchor = ordinary
            .rect_fill_calls()
            .map(|(r, _)| r)
            .find(|r| {
                (r.size.width - COLUMN).abs() < 0.001
                    && (r.size.height - ROW).abs() < 0.001
                    && a.origin.x >= r.origin.x
                    && a.origin.x < r.origin.x + r.size.width
                    && a.origin.y >= r.origin.y
                    && a.origin.y < r.origin.y + r.size.height
            })
            .expect("the ordinary value must have its declared cell allocation underneath it");
        let interior = anchor.origin.x + anchor.size.width - 1.0;
        let count = |mock: &MockPainter| {
            mock.rect_fill_calls()
                .filter(|(r, _)| {
                    (r.origin.x - interior).abs() < 0.001
                        && (r.size.width - 1.0).abs() < 0.001
                        && (r.size.height - ROW).abs() < 0.001
                })
                .count()
        };
        assert!(
            count(&ordinary) > 0,
            "ordinary cells must actually draw their shared edge"
        );
        assert_eq!(
            count(&merged),
            0,
            "w5-186: a merged span keeps the interior column rule"
        );
    });
}
