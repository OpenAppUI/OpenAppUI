//! Existing source/native geometry originals before prepared alignment origin.
use super::*;
use openapp_text::{BlockLayoutKind, DocLayoutIndex, DocPageLayout, TextStyle};
fn debt_source(after: f32) -> (RichDocModel, DocLayoutIndex, DocPageLayout) {
    openapp_text::install_default_text_model_registry_factory();
    let mut source = RichDocModel::new();
    source.push_table(1, 2);
    let mut tall = StyledParagraphCell::with_text("neighbor", RichStyle::plain());
    tall.paras[0].props.spacing.after = after;
    assert!(source.set_table_cell(0, CellAddr::new(0, 0), tall));
    let mut short = StyledParagraphCell::with_text("short", RichStyle::plain());
    short.props.vertical_align = DocCellVerticalAlign::Bottom;
    assert!(source.set_table_cell(0, CellAddr::new(0, 1), short));
    assert!(source.set_page_setup(
        (openapp_text::PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(160.0)
            .with_margin_top(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_margin_right(20.0)
            .with_column_count(1)
            .with_column_gap(0.0)
    ));
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        &source,
        &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        source.page_setup().column_width(),
    );
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, source.page_setup());
    (source, index, pages)
}
#[test]
fn actual_native_bottom_alignment_consumes_its_original_lead_across_real_row_windows() {
    on_main(|| {
        let (source, index, pages) = debt_source(420.0);
        let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("native table")
        };
        let short = &rows[0].cells[1];
        let native = &short.paras[0].shaped;
        assert_eq!(native.line_count(), 1);
        let free = (rows[0].height - 2.0 * TABLE_CELL_PADDING - short.content_height).max(0.0);
        assert!(free > 400.0);
        assert!(pages.preparation_error().is_none());
        let mut consumed = 0.0;
        let mut positions = Vec::new();
        let mut native_lines = 0;
        for page in pages.pages() {
            for slice in &page.slices {
                for row in slice
                    .table_pieces
                    .as_ref()
                    .into_iter()
                    .flatten()
                    .filter(|row| row.row == 0)
                {
                    let cell = row
                        .cells
                        .iter()
                        .find(|cell| cell.cell == CellAddr::new(0, 1))
                        .unwrap();
                    for window in &cell.paragraphs {
                        positions.push(consumed + window.destination_y);
                        native_lines += window.line_count;
                    }
                    consumed += (row.height - 2.0 * TABLE_CELL_PADDING).max(0.0);
                }
            }
        }
        assert_eq!(
            native_lines, 1,
            "native short source belongs to one physical window"
        );
        assert_eq!(
            source
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .props
                .spacing
                .after,
            420.0
        );
        assert!(positions.iter().all(|top|(*top-free).abs()<0.5),
            "actual native fixed windows must consume the complete original alignment origin independently of collapsed paragraph spacing; positions={positions:?},free={free}");
    });
}
#[test]
fn actual_finite_max_neighbor_keeps_short_bottom_origin_and_native_tail_once_with_bounded_progress()
{
    on_main(|| {
        let (source, index, pages) = debt_source(f32::MAX);
        let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("native table")
        };
        assert_eq!(rows[0].height, f32::MAX);
        assert!(rows[0].cells[1].content_height < 100.0);
        assert!(pages.preparation_error().is_none());
        assert!(pages.pages().len()<16,
            "nondecrementing derived alignment must terminate in a bounded native destination sequence");
        let windows: Vec<_> = pages
            .pages()
            .iter()
            .flat_map(|page| &page.slices)
            .flat_map(|slice| slice.table_pieces.as_ref().into_iter().flatten())
            .flat_map(|row| {
                row.cells
                    .iter()
                    .filter(|cell| cell.cell == CellAddr::new(0, 1))
            })
            .flat_map(|cell| &cell.paragraphs)
            .collect();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].first_line, 0);
        assert_eq!(windows[0].line_count, 1);
        assert_eq!(
            source
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .props
                .spacing
                .after,
            f32::MAX
        );
        assert!(windows[0].destination_y.is_finite()&&windows[0].destination_y>f32::MAX*0.25,
            "finite MAX derived alignment origin must survive with its actual native tail once; actual={}",windows[0].destination_y);
    });
}
