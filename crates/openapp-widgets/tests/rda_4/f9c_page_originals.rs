//! F9c existing-API semantic originals, registered before any split producer.
//! No new split receipt field name or private source pattern is asserted.
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::{
    BlockId, CellParagraph, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel, RichStyle,
    StyledParagraphCell, StyledString, TextStyle,
};
fn setup(columns: u32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(100.0)
        .with_margin_top(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_margin_right(0.0)
        .with_column_count(columns)
        .with_column_gap(12.0)
}
fn model() -> (RichDocModel, BlockId) {
    let mut m = RichDocModel::new();
    let id = m.push_table(1, 2);
    let cell = StyledParagraphCell::default()
        .with_props(Default::default())
        .with_paras(
            (0..30)
                .map(|i| {
                    CellParagraph::default()
                        .with_text(StyledString::with_text(
                            format!("line {i}"),
                            RichStyle::plain(),
                        ))
                        .unwrap()
                })
                .collect(),
        );
    assert!(m.set_table_cell(0, CellAddr::new(0, 0), cell));
    assert!(m.set_table_cell(
        0,
        CellAddr::new(0, 1),
        StyledParagraphCell::with_text("short neighbor", RichStyle::plain())
    ));
    m.push_paragraph("untouched body", RichStyle::plain());
    (m, id)
}
fn index(m: &RichDocModel, setup: PageSetup) -> DocLayoutIndex {
    let mut i = DocLayoutIndex::new();
    i.set_block_gap(0.0);
    i.relayout(
        m,
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        setup.column_width(),
    );
    i
}
fn table_pieces(p: &DocPageLayout, id: BlockId) -> Vec<&openapp_text::BlockSlice> {
    p.pages()
        .iter()
        .flat_map(|page| &page.slices)
        .filter(|s| s.block == id)
        .collect()
}
#[test]
fn long_cell_paragraph_stack_continues_within_one_original_row_across_actual_pages() {
    let (m, id) = model();
    let i = index(&m, setup(1));
    let mut p = DocPageLayout::new();
    p.paginate(&i, setup(1));
    assert!(
        i.entries()[0].height > setup(1).page_height * 2.0,
        "actual prepared text stack must exceed two physical pages"
    );
    let pieces = table_pieces(&p, id);
    assert!(
        pieces.len() > 1,
        "splittable text must continue within its one original row"
    );
    assert!(
        pieces.iter().all(|s| s.height > 0.0 && s.height <= 100.0),
        "ordinary text fragments fit the actual column"
    );
    assert_eq!(m.block(0).as_table().unwrap().rows(), 1);
    assert_eq!(m.block_flat_text(1), "untouched body");
}
#[test]
fn a_long_row_uses_later_columns_without_reminting_its_original_cell_owner() {
    let (m, id) = model();
    let i = index(&m, setup(2));
    let mut p = DocPageLayout::new();
    p.paginate(&i, setup(2));
    let row = m.block(0).as_table().unwrap().row_id(0);
    let col = m.block(0).as_table().unwrap().col_id(0);
    assert!(
        p.pages()[0]
            .slices
            .iter()
            .any(|s| s.block == id && s.column == 1),
        "within-row progress must use the second actual column"
    );
    assert!(table_pieces(&p, id).len() > 2);
    assert_eq!(m.block(0).id(), id);
    assert_eq!(m.block(0).as_table().unwrap().row_id(0), row);
    assert_eq!(m.block(0).as_table().unwrap().col_id(0), col);
}
#[test]
fn short_row_control_stays_one_original_fragment_without_mutating_neighbor_content() {
    let (mut m, id) = model();
    assert!(m.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("short", RichStyle::plain())
    ));
    let before = m.version();
    let i = index(&m, setup(1));
    let mut p = DocPageLayout::new();
    p.paginate(&i, setup(1));
    assert_eq!(table_pieces(&p, id).len(), 1);
    assert!(table_pieces(&p, id)[0].height <= 100.0);
    assert_eq!(m.version(), before);
    assert_eq!(
        m.block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 1)
            .flat_text(),
        "short neighbor"
    );
}

#[path = "f9c_progress_originals.rs"]
mod progress;

#[path = "f9c_piece_engine.rs"]
mod piece_engine;

#[path = "f9c_piece_consumer_originals.rs"]
mod piece_consumers;

#[path = "f9c_current_native_originals.rs"]
mod current_native;
