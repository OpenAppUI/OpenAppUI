//! Existing-API source-progress controls before the within-row producer.
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::{
    BlockLayoutKind, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel, RichStyle,
    StyledParagraphCell, TextStyle,
};
fn setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(300.0)
        .with_page_height(100.0)
        .with_margin_top(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_margin_right(0.0)
        .with_column_count(2)
        .with_column_gap(12.0)
}
fn prepare(minimum: f32) -> (RichDocModel, DocLayoutIndex, DocPageLayout) {
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup(setup()));
    model.push_table(1, 1);
    assert!(model.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("", RichStyle::plain())
    ));
    assert!(model.resize_row(0, 0, minimum));
    assert!(model.block(0).as_table().unwrap().row_can_split(0));
    model.push_paragraph("after original row", RichStyle::plain());
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        &model,
        &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        setup().column_width(),
    );
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, setup());
    (model, index, pages)
}
#[test]
fn representable_original_row_minimum_white_space_continues_without_resetting_its_debt() {
    let (model, index, pages) = prepare(550.0);
    let id = model.block(0).id();
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("actual table")
    };
    assert_eq!(
        rows[0].height, 550.0,
        "authored minimum dominates actual empty native line"
    );
    let pieces: Vec<_> = pages
        .pages()
        .iter()
        .flat_map(|p| &p.slices)
        .filter(|s| s.block == id)
        .collect();
    assert!(
        pieces.len() > 1,
        "authored splittable minimum white space must continue within its original row"
    );
    assert!(pieces.iter().all(|s| s.height > 0.0 && s.height <= 100.0));
    assert!(
        pieces.iter().map(|s| f64::from(s.height)).sum::<f64>() >= 550.0,
        "physical pieces cannot discard original minimum-height white space"
    );
    assert_eq!(
        model
            .block(0)
            .as_table()
            .unwrap()
            .row_min_height(0)
            .to_bits(),
        550.0_f32.to_bits()
    );
    assert_eq!(model.block_flat_text(1), "after original row");
}
#[test]
fn maximum_authored_minimum_uses_one_bounded_overflow_fallback_and_preserves_the_model() {
    let (model, index, pages) = prepare(f32::MAX);
    assert_eq!(
        model
            .block(0)
            .as_table()
            .unwrap()
            .row_min_height(0)
            .to_bits(),
        f32::MAX.to_bits()
    );
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("actual table")
    };
    assert!(rows[0].height.is_finite());
    assert!(pages.pages().len()<=3,"unrepresentable/practically unbounded white-space debt must use the selected overflow-once fallback");
    let overflow: Vec<_> = pages
        .pages()
        .iter()
        .flat_map(|p| &p.slices)
        .filter(|s| s.block == model.block(0).id() && s.height > setup().page_height)
        .collect();
    assert_eq!(overflow.len(),1,"original extreme minimum must overflow exactly once rather than be discarded or repeatedly emitted");
    assert_eq!(
        overflow[0].height.to_bits(),
        f32::MAX.to_bits(),
        "the selected fallback preserves the original representable minimum extent"
    );
    assert!(
        pages
            .pages()
            .iter()
            .flat_map(|p| &p.slices)
            .any(|s| s.block == model.block(1).id()),
        "the next original body story must remain reachable"
    );
    assert_eq!(model.block_flat_text(1), "after original row");
}
#[test]
fn shaped_empty_cell_keeps_one_actual_semantic_native_line() {
    let (model, index, pages) = prepare(0.0);
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("actual table")
    };
    let shape = &rows[0].cells[0].paras[0].shaped;
    assert_eq!(
        shape.line_count(),
        1,
        "shaped empty native text is not an unshaped zero-line placeholder"
    );
    assert!(shape.height() > 0.0 && shape.line_box(0).1 > 0.0);
    assert_eq!(shape.line_range(0), 0..0);
    assert_eq!(model.block(0).as_table().unwrap().rows(), 1);
    assert_eq!(
        pages
            .pages()
            .iter()
            .flat_map(|p| &p.slices)
            .filter(|s| s.block == model.block(0).id())
            .count(),
        1
    );
}
