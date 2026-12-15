//! Native fixed-column/header composition and captured original-cell drag.
use super::*;
use openapp_paint::Color;
use openapp_platform::{input_recipe, Modifiers, MouseButton};
use openapp_text::{BlockLayoutKind, DocLayoutIndex, TextStyle};

struct Matrix {
    h: Harness,
    model: SharedRichDocModel,
    handle: RichDocAreaHandle,
    controller: ScrollController,
    table: BlockId,
    footer: BlockId,
    source: String,
}
#[derive(Clone, Debug, PartialEq)]
struct Fixed {
    page: usize,
    column: u32,
    x: f32,
    y: f32,
    height: f32,
    first: usize,
    count: usize,
    repeated: bool,
}
fn setup() -> openapp_text::PageSetup {
    (openapp_text::PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(540.0)
        .with_page_height(160.0)
        .with_margin_top(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_margin_right(20.0)
        .with_column_count(2)
        .with_column_gap(20.0)
}
fn matrix() -> Matrix {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    let table = model.push_table(3, 1);
    assert!(model.set_table_header_rows(0, 1));
    assert!(model.set_page_setup(setup()));
    assert!(model.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("header", RichStyle::plain())
    ));
    let source = "MMMM ".repeat(90);
    assert!(model.set_table_cell(
        0,
        CellAddr::new(1, 0),
        StyledParagraphCell::with_text(source.clone(), RichStyle::plain())
    ));
    assert!(model.set_table_cell(
        0,
        CellAddr::new(2, 0),
        StyledParagraphCell::with_text("last row", RichStyle::plain())
    ));
    let footer = model.push_paragraph("parked body", RichStyle::plain());
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true);
    let controller = area.controller().clone();
    let handle = area.handle();
    handle.set_spellcheck(false);
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 760.0,
        height: 2000.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    let cell = {
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        let tree = runtime.publish_full_ax_tree();
        tree.nodes
            .iter()
            .find(|(_, node)| {
                node.role() == accesskit::Role::Cell
                    && node.row_index() == Some(1)
                    && node.column_index() == Some(0)
            })
            .unwrap()
            .1
            .bounds()
            .unwrap()
    };
    h.click_at(Point::new(
        cell.x0 as f32 + TABLE_CELL_PADDING + 0.1,
        cell.y0 as f32 + TABLE_CELL_PADDING + 8.0,
    ));
    h.tick_until_idle();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(1, 0)))
    );
    let mut matrix = Matrix {
        h,
        model,
        handle,
        controller,
        table,
        footer,
        source,
    };
    seat(&mut matrix, 0);
    let fixed = fixed_destinations(&matrix);
    assert!(fixed.len() > 4 && fixed.iter().any(|place| place.column == 1));
    assert_eq!(matrix.controller.offset_signal().peek().y, 0.0);
    matrix
}
fn read<R>(matrix: &Matrix, f: impl FnOnce(&RichDocArea) -> R) -> R {
    let runtime = matrix.h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    f((arena.get(runtime.root().unwrap()).unwrap() as &dyn Any)
        .downcast_ref()
        .unwrap())
}
fn card(matrix: &Matrix, page: usize) -> Rect<Committed> {
    read(matrix, |area| {
        area.paged_page_card_rect_for_test(page).unwrap()
    })
}
fn text(matrix: &Matrix) -> openapp_a11y::AxTextContent {
    let runtime = matrix.h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    arena
        .get(runtime.root().unwrap())
        .unwrap()
        .accessibility_text()
        .unwrap()
}
fn seat(matrix: &mut Matrix, byte: usize) {
    let content = text(matrix);
    let mut left = byte;
    let mut target = None;
    for (run, source) in content.runs.iter().enumerate() {
        assert!(source.character_lengths.iter().all(|length| *length == 1));
        if left <= source.text.len() {
            target = Some(openapp_a11y::AxTextPosition::new(run, left));
            break;
        }
        left -= source.text.len();
    }
    let target = target.unwrap();
    let runtime = matrix.h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    let root = runtime.root().unwrap();
    queue_ax_selection(runtime, root, target, target);
    matrix.h.tick_until_idle();
    assert!(
        matches!(matrix.handle.edit_state().selection.caret,DocAddress::Cell {pos,..}if pos.0==byte)
    );
}
fn fixed_destinations(matrix: &Matrix) -> Vec<Fixed> {
    matrix
        .handle
        .with_page_layout(|layout| {
            let mut result = Vec::new();
            for (page, assignment) in layout.pages().iter().enumerate() {
                for (slice, top) in assignment
                    .placed_slices()
                    .filter(|(slice, _)| slice.block == matrix.table)
                {
                    let column = assignment.column_rect(slice.column).unwrap();
                    for row in slice
                        .table_pieces
                        .as_ref()
                        .into_iter()
                        .flatten()
                        .filter(|row| row.row == 1)
                    {
                        let cell = row
                            .cells
                            .iter()
                            .find(|cell| cell.cell == CellAddr::new(1, 0))
                            .unwrap();
                        assert_eq!(cell.paragraphs.len(), 1);
                        let window = &cell.paragraphs[0];
                        assert_eq!(window.paragraph, 0);
                        assert_eq!(window.destination_y, 0.0);
                        result.push(Fixed {
                            page,
                            column: slice.column,
                            x: column.origin.x + TABLE_CELL_PADDING,
                            y: column.origin.y + top + row.top + TABLE_CELL_PADDING,
                            height: row.height,
                            first: window.first_line,
                            count: window.line_count,
                            repeated: slice
                                .repeated_table_rows
                                .as_ref()
                                .is_some_and(|rows| rows.contains(&0)),
                        });
                    }
                }
            }
            result
        })
        .unwrap()
}
fn current(matrix: &Matrix) -> Rc<LaidOutParagraph> {
    read(matrix, |area| area.preedit_paragraph_for_test().unwrap())
}
#[test]
fn current_native_line_crosses_to_the_second_column_below_its_repeated_original_header() {
    on_main(|| {
        let mut matrix = matrix();
        let fixed = fixed_destinations(&matrix);
        let version = matrix.model.revision();
        let parked = matrix.handle.caret();
        assert_eq!((fixed[0].page, fixed[0].column), (0, 0));
        assert_eq!((fixed[1].page, fixed[1].column), (0, 1));
        assert!(fixed[1].repeated);
        let marked = "WWWW ".repeat(140);
        matrix.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.clone(),
            cursor: Some((0, 0)),
        });
        matrix.h.tick_until_idle();
        let native = current(&matrix);
        let height = native.line_box(0).1;
        assert!(height > 0.0);
        assert!(
            (0..native.line_count()).all(|line| (native.line_box(line).1 - height).abs() < 0.01)
        );
        let capacity = ((fixed[0].height - 2.0 * TABLE_CELL_PADDING) / height).floor() as usize;
        assert!(capacity > 0 && native.line_count() > capacity + 2);
        assert!(
            (fixed[0].height - 2.0 * TABLE_CELL_PADDING - capacity as f32 * height).abs() < 0.01,
            "independent oracle uses actual uniform native lines and complete fixed row bands"
        );
        let line = capacity + 1;
        let byte = native.line_range(line).start;
        assert!(byte > 0 && byte < marked.len() && marked.is_char_boundary(byte));
        matrix.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked,
            cursor: Some((byte, byte)),
        });
        matrix.h.tick_until_idle();
        assert!(Rc::ptr_eq(&native, &current(&matrix)));
        let caret = native.caret_rect_at(BytePos(byte), Affinity::Downstream);
        let paper = card(&matrix, fixed[1].page);
        let expected = (
            paper.origin.x + fixed[1].x + caret.origin.x,
            paper.origin.y + fixed[1].y + native.line_box(line).0 - native.line_box(capacity).0,
        );
        let actual = matrix
            .handle
            .caret_rect_signal()
            .peek()
            .expect("actual native composing caret exists");
        let y = actual.origin.y - matrix.controller.offset_signal().peek().y;
        eprintln!("CURRENT_FIXED_COLUMN_NATIVE actual={actual:?},expected={expected:?}");
        openapp_widgets_testkit::dump(&mut matrix.h, "f9c-current-native-column-header-original")
            .unwrap();
        assert!((actual.origin.x-expected.0).abs()<0.5&&(y-expected.1).abs()<0.5,
            "current cell native line must move to the real second column below its repeated header");
        assert_eq!(fixed_destinations(&matrix), fixed);
        assert_eq!(matrix.model.revision(), version);
        assert_eq!(matrix.handle.caret(), parked);
        assert_eq!(
            matrix.handle.active_cell(),
            Some((matrix.handle.block_id_for_test(0), CellAddr::new(1, 0)))
        );
        let model = matrix.model.borrow_untracked();
        let table = model.block(0).as_table().unwrap();
        assert_eq!(table.header_rows(), 1);
        assert_eq!(table.rows(), 3);
        assert_eq!(table.cell_or_default(0, 0).flat_text(), "header");
        assert_eq!(table.cell_or_default(1, 0).flat_text(), matrix.source);
    });
}
#[test]
fn captured_cell_drag_in_a_page_gap_uses_the_nearest_original_column_window_and_keeps_its_cell() {
    on_main(|| {
        let mut matrix = matrix();
        let fixed = fixed_destinations(&matrix);
        let target = &fixed[1];
        assert_eq!((target.page, target.column), (0, 1));
        let source = matrix.model.borrow_untracked().clone();
        let mut index = DocLayoutIndex::new();
        index.set_block_gap(0.0);
        index.relayout(
            &source,
            &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            setup().column_width(),
        );
        let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("real native original table")
        };
        let native = &rows[1].cells[0].paras[0].shaped;
        let lines: Vec<_> = fixed
            .iter()
            .flat_map(|piece| piece.first..piece.first + piece.count)
            .collect();
        assert_eq!(
            lines,
            (0..native.line_count()).collect::<Vec<_>>(),
            "independent native source owns the exact published original line sequence"
        );
        let expected = native.line_range(target.first + target.count - 1).end;
        assert!(expected > 0 && expected < matrix.source.len());
        let first_card = card(&matrix, 0);
        let next_card = card(&matrix, 1);
        let last_card = card(&matrix, fixed.last().unwrap().page);
        assert!(
            last_card.origin.y + last_card.size.height < 1000.0,
            "all real destinations are visible without drag autoscroll"
        );
        let start = Point::new(
            first_card.origin.x + fixed[0].x + 0.1,
            first_card.origin.y + fixed[0].y + 8.0,
        );
        let gap = Point::new(
            first_card.origin.x + target.x + 240.0,
            first_card.origin.y + first_card.size.height + 1.0,
        );
        assert!(gap.y > first_card.origin.y + first_card.size.height && gap.y < next_card.origin.y);
        let previous_bottom = first_card.origin.y + target.y - TABLE_CELL_PADDING + target.height;
        let next_top = card(&matrix, fixed[2].page).origin.y + fixed[2].y - TABLE_CELL_PADDING;
        assert!(gap.y-previous_bottom<next_top-gap.y,
            "the real gap point is closer to the preceding original row piece than the next card's row");
        let version = matrix.model.revision();
        let parked = matrix.handle.caret();
        matrix.h.dispatch_event(
            &input_recipe::MouseDown {
                pos: start,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        matrix.h.tick_until_idle();
        matrix.h.dispatch_event(
            &input_recipe::MouseMove {
                pos: gap,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        matrix.h.tick_until_idle();
        let selection = matrix.handle.edit_state().selection;
        openapp_widgets_testkit::dump(&mut matrix.h, "f9c-captured-column-gap-original").unwrap();
        assert!(
            matches!(selection.caret,DocAddress::Cell {pos,..}if pos.0==expected),
            "captured drag in a page gap must choose its nearest original cell continuation"
        );
        assert!(selection.anchor.is_some());
        assert_eq!(
            matrix.handle.active_cell(),
            Some((matrix.handle.block_id_for_test(0), CellAddr::new(1, 0)))
        );
        let footer = matrix
            .handle
            .with_page_layout(|layout| {
                layout
                    .pages()
                    .iter()
                    .enumerate()
                    .find_map(|(page, assignment)| {
                        assignment
                            .placed_slices()
                            .find(|(slice, _)| slice.block == matrix.footer)
                            .map(|(slice, top)| {
                                let column = assignment.column_rect(slice.column).unwrap();
                                (page, column.origin.x + 30.0, column.origin.y + top + 8.0)
                            })
                    })
            })
            .unwrap()
            .unwrap();
        let paper = card(&matrix, footer.0);
        let over_footer = Point::new(paper.origin.x + footer.1, paper.origin.y + footer.2);
        assert!(openapp_geo::Rect::new(0.0, 0.0, 760.0, 2000.0).contains(over_footer));
        matrix.h.dispatch_event(
            &input_recipe::MouseMove {
                pos: over_footer,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        matrix.h.tick_until_idle();
        assert!(
            matches!(matrix.handle.edit_state().selection.caret,DocAddress::Cell {pos,..}if pos.0==matrix.source.len()),
            "captured cell drag over another block retains its original cell and total end inverse"
        );
        matrix.h.dispatch_event(
            &input_recipe::MouseUp {
                pos: over_footer,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        matrix.h.tick_until_idle();
        assert_eq!(matrix.model.revision(), version);
        assert_eq!(matrix.handle.caret(), parked);
        assert_eq!(
            matrix.model.borrow_untracked().block_flat_text(1),
            "parked body"
        );
    });
}

#[path = "f9e_max_paper_drag_original.rs"]
mod max_paper_drag;
