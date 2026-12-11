//! Mounted merged current text, actual object hover and fixed native destinations.
use super::preedit_cache::PreparedPreeditScope;
use super::*;
use openapp_platform::{headless::HeadlessHarness, input_recipe, Modifiers, UiEvent, WindowId};
use openapp_text::{
    DocCellProps, DocCellVerticalAlign, DocObjectRenderer, ObjectMeasureCtx, SharedRichDocModel,
    StyledParagraphCell,
};
use openapp_widget::{Styled as _, WidgetApp};
#[derive(Clone)]
struct Object {
    measures: Rc<Cell<usize>>,
}
impl DocObjectRenderer for Object {
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        Size {
            width: 20.0,
            height: 18.0,
        }
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(170, 31, 223)));
    }
    fn describe(&self, _: &dyn Any) -> String {
        "merged native object".into()
    }
}
type Harness = HeadlessHarness<WidgetApp>;
fn read<R>(h: &Harness, f: impl FnOnce(&RichDocArea) -> R) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    f((arena.get(runtime.root().unwrap()).unwrap() as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .unwrap())
}
type FixedPlacement = (
    usize,
    BlockId,
    u32,
    u32,
    Option<std::ops::Range<usize>>,
    Option<Vec<openapp_text::doc_page_layout::TableRowPiece>>,
);
fn fixed(handle: &RichDocAreaHandle) -> Vec<FixedPlacement> {
    handle
        .with_page_layout(|pages| {
            pages
                .pages()
                .iter()
                .enumerate()
                .flat_map(|(page, assignment)| {
                    assignment.slices.iter().map(move |slice| {
                        (
                            page,
                            slice.block,
                            slice.column,
                            slice.height.to_bits(),
                            slice.table_rows.clone(),
                            slice.table_pieces.clone(),
                        )
                    })
                })
                .collect()
        })
        .unwrap()
}
type Fixture = (
    Harness,
    SharedRichDocModel,
    RichDocAreaHandle,
    ObjectId,
    String,
    Object,
    DocHoverReporter,
);
fn fixture(rtl: bool, zoom: f32) -> Fixture {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    model.push_table(3, 3);
    assert!(model.set_page_setup(
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(160.0)
            .with_margin_top(10.0)
            .with_margin_bottom(10.0)
            .with_margin_left(10.0)
            .with_margin_right(10.0)
            .with_column_count(2)
            .with_column_gap(10.0)
    ));
    assert!(model.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("H", RichStyle::plain())
    ));
    assert!(model.merge_table_cells(0, openapp_model::CellRect::new(0, 0, 0, 2)));
    assert!(model.set_table_header_rows(0, 1));
    for row in 1..3 {
        assert!(model.resize_row(0, row, 88.0));
    }
    let mut anchor = StyledParagraphCell::with_text("M ".repeat(12), RichStyle::plain());
    let byte = anchor.paras[0].text.as_str().len();
    let id = anchor.paras[0]
        .text
        .insert_object(BytePos(byte), Rc::new(42_u64));
    anchor.props = DocCellProps::default()
        .with_fill(Some(Color::rgb(229, 239, 247)))
        .with_vertical_align(DocCellVerticalAlign::Bottom);
    let original = anchor.flat_text();
    assert!(model.set_table_cell(0, CellAddr::new(1, 0), anchor));
    assert!(model.set_table_cell(
        0,
        CellAddr::new(2, 1),
        StyledParagraphCell::with_text("covered story", RichStyle::plain())
    ));
    assert!(model.merge_table_cells(0, openapp_model::CellRect::new(1, 0, 2, 1)));
    model.push_paragraph("parked body", RichStyle::plain());
    let model = SharedRichDocModel::new(model);
    let object = Object {
        measures: Rc::new(Cell::new(0)),
    };
    let hover = DocHoverReporter::default();
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true)
        .object_renderer(object.clone())
        .with_hover_reporter(hover.clone());
    let handle = area.handle();
    handle.set_spellcheck(false);
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 760.0,
        height: 1800.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    h.app_mut().set_layout_direction(
        WindowId::MAIN,
        if rtl {
            openapp_geo::LayoutDirection::Rtl
        } else {
            openapp_geo::LayoutDirection::Ltr
        },
    );
    handle.set_page_zoom(zoom);
    h.tick_until_idle();
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    let rect = tree
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == accesskit::Role::Cell
                && node.row_index() == Some(1)
                && node.column_index() == Some(0)
        })
        .unwrap()
        .1
        .bounds()
        .unwrap();
    h.click_at(Point::new(
        rect.x0 as f32 + TABLE_CELL_PADDING * zoom + 0.1,
        rect.y0 as f32 + TABLE_CELL_PADDING * zoom + 8.0 * zoom,
    ));
    h.tick_until_idle();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(1, 0)))
    );
    h.dispatch_event(
        &input_recipe::KeyDown {
            key: openapp_platform::Key::Home,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    h.tick_until_idle();
    assert!(
        matches!(handle.edit_state().selection.caret,openapp_text::DocAddress::Cell {pos,..}if pos.0==0)
    );
    (h, model, handle, id, original, object, hover)
}
fn check_current(rtl: bool, zoom: f32) {
    openapp_widgets_testkit::on_main(move || {
        let (mut h, model, handle, id, original, object, hover) = fixture(rtl, zoom);
        let placements = fixed(&handle);
        let version = model.revision();
        let parked = handle.caret();
        let marked = "N\n";
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.into(),
            cursor: Some((marked.len(), marked.len())),
        });
        h.tick_until_idle();
        let (prepared, caret) = read(&h, |area| {
            area.handle()
                .cached_preedit_prepared(
                    area.preedit_wrap_width(area.layout_bounds.get().unwrap().size.width),
                )
                .unwrap()
        });
        let PreparedPreeditScope::Cell(current) = &prepared.scope else {
            panic!("real accepted merged current source")
        };
        assert_eq!(current.addr, CellAddr::new(1, 0));
        assert_eq!(current.cell.span.unwrap().rows, 2);
        assert_eq!(current.cell.span.unwrap().cols, 2);
        assert!(Rc::ptr_eq(&prepared.shaped, &current.cell.paras[0].shaped));
        assert_eq!(
            prepared.shaped.text_byte_len(),
            original.len() + marked.len()
        );
        let lines: Vec<_> = current
            .placements
            .iter()
            .filter(|place| !place.repeated_prefix)
            .flat_map(|place| &place.paragraphs)
            .flat_map(|window| window.first_line..window.first_line + window.line_count)
            .collect();
        assert_eq!(lines, (0..prepared.shaped.line_count()).collect::<Vec<_>>());
        assert_eq!(fixed(&handle), placements);
        assert_eq!(model.revision(), version);
        assert_eq!(handle.caret(), parked);
        let before = object.measures.get();
        let point = read(&h, |area| {
            let bounds = area.layout_bounds.get().unwrap();
            let tx = area
                .query_core()
                .view_tx_for_preedit(bounds, &prepared)
                .unwrap();
            let DocViewTransform::Paged(geometry) = &tx else {
                panic!("real paged native view")
            };
            let index = area.index.borrow();
            let entry = &index.entries()[0];
            let native = prepared.shaped.placeholder_rects()[0];
            let byte = current.cell.paras[0].object_bytes[0];
            let mut visible = None;
            let mut owners = 0;
            for place in current
                .placements
                .iter()
                .filter(|place| !place.repeated_prefix)
            {
                for window in &place.paragraphs {
                    let projection = super::cell_piece_projection::CellParagraphProjection::piece(
                        &current.cell,
                        place.row_top,
                        place.row_height,
                        window,
                    )
                    .unwrap();
                    if !projection.owns_object_byte(byte) {
                        continue;
                    }
                    owners += 1;
                    let column = geometry
                        .column_window_origin(place.page, place.column)
                        .unwrap();
                    let slice = geometry.pages[place.page]
                        .slices
                        .iter()
                        .find(|slice| slice.block_index == 0 && slice.column == place.column)
                        .unwrap();
                    let paper = geometry.column_rect(place.page, place.column).unwrap();
                    let clip = Rect::new(column.x, column.y, paper.size.width, paper.size.height);
                    let table = Point::new(
                        column.x + entry.indent * geometry.zoom,
                        column.y + slice.col_top,
                    );
                    let full = projection.to_view(
                        column,
                        slice.col_top,
                        entry.indent,
                        native,
                        geometry.zoom,
                    );
                    if let Some(rect) = projection
                        .physical_clip(clip, table, geometry.zoom)
                        .and_then(|clip| full.intersection(clip))
                        .and_then(|rect| rect.intersection(bounds))
                    {
                        visible = Some(Point::new(
                            rect.origin.x + rect.size.width * 0.5,
                            rect.origin.y + rect.size.height * 0.5,
                        ));
                    }
                }
            }
            assert_eq!(
                owners, 1,
                "actual current object has one original source-window owner"
            );
            let expected = area
                .handle()
                .prepared_cell_caret_local(bounds, &prepared, caret)
                .unwrap()
                .0;
            let actual = handle.caret_rect_signal().peek().unwrap();
            assert!((actual.origin.x - expected.origin.x).abs() < 0.01);
            assert!(
                (actual.origin.y - (expected.origin.y + area.query_core().scroll_offset_y())).abs()
                    < 0.01
            );
            let text = area
                .accessibility_text()
                .unwrap()
                .runs
                .into_iter()
                .map(|run| run.text)
                .collect::<String>();
            assert!(text.contains("merged native object"));
            assert!(text.starts_with(marked));
            visible
                .expect("real current object remains on one of the fixed later merged paper bands")
        });
        h.dispatch_event(&input_recipe::MouseMove::new(point).build());
        h.tick_until_idle();
        let hit = hover.target().unwrap();
        assert_eq!(hit.cell, Some(CellAddr::new(1, 0)));
        assert_eq!(hit.object, Some(id));
        assert_eq!(
            object.measures.get(),
            before,
            "current hover/caret/AX reuse the same prepared native object and windows"
        );
        assert_eq!(model.revision(), version);
        assert_eq!(handle.caret(), parked);
        assert_eq!(fixed(&handle), placements);
        openapp_widgets_testkit::dump(&mut h, &format!("f9d-current-merged-rtl{rtl}-zoom{zoom}"))
            .unwrap();
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        h.tick_until_idle();
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(1, 0)
                .flat_text(),
            original
        );
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(2, 1)
                .flat_text(),
            "covered story"
        );
        assert_eq!(model.revision(), version);
        assert_eq!(fixed(&handle), placements);
        assert_eq!(handle.caret(), parked);
    });
}
#[test]
fn ltr_current_merged_object_multiline_ime_uses_one_native_source_and_fixed_bands() {
    check_current(false, 1.0);
}
#[test]
fn rtl_current_merged_object_multiline_ime_uses_one_native_source_and_fixed_bands() {
    check_current(true, 1.0);
}
#[test]
fn ltr_zoom2_current_merged_object_multiline_ime_uses_one_native_source_and_fixed_bands() {
    check_current(false, 2.0);
}
#[test]
fn rtl_zoom2_current_merged_object_multiline_ime_uses_one_native_source_and_fixed_bands() {
    check_current(true, 2.0);
}

fn check_continuous_native_origin(first_column: u32) {
    openapp_widgets_testkit::on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        let mut source = RichDocModel::new();
        source.push_table(2, 3);
        for row in 0..2 {
            assert!(source.resize_row(0, row, 70.0));
        }
        let mut cell = StyledParagraphCell::default();
        let id = cell.paras[0]
            .text
            .insert_object(BytePos(0), Rc::new(42_u64));
        cell.props = DocCellProps::default()
            .with_fill(Some(Color::rgb(229, 239, 247)))
            .with_vertical_align(DocCellVerticalAlign::Bottom);
        assert!(source.set_table_cell(0, CellAddr::new(0, first_column), cell));
        assert!(source.merge_table_cells(
            0,
            openapp_model::CellRect::new(0, first_column, 1, first_column + 1)
        ));
        let model = SharedRichDocModel::new(source);
        let version = model.revision();
        let object = Object {
            measures: Rc::new(Cell::new(0)),
        };
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .object_renderer(object.clone());
        let handle = area.handle();
        handle.set_spellcheck(false);
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 400.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.app_mut()
            .set_layout_direction(WindowId::MAIN, openapp_geo::LayoutDirection::Rtl);
        h.tick_until_idle();
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let slot = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == accesskit::Role::Cell
                    && node.row_index() == Some(0)
                    && node.column_index() == Some(first_column as usize)
            })
            .unwrap()
            .1
            .bounds()
            .unwrap();
        h.click_at(Point::new(
            slot.x0 as f32 + TABLE_CELL_PADDING + 1.0,
            slot.y0 as f32 + TABLE_CELL_PADDING + 8.0,
        ));
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, first_column)))
        );
        h.dispatch_event(
            &input_recipe::KeyDown {
                key: openapp_platform::Key::Home,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        assert!(
            matches!(handle.edit_state().selection.caret,openapp_text::DocAddress::Cell {pos,..}if pos.0==0)
        );
        let marked = "א";
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.into(),
            cursor: Some((marked.len(), marked.len())),
        });
        h.tick_until_idle();
        let native = read(&h, |area| area.preedit_paragraph_for_test().unwrap());
        let object_rect = native.placeholder_rects()[0];
        let native_caret =
            native.caret_rect_at(BytePos(marked.len()), openapp_text::Affinity::Downstream);
        let frame = h.snapshot();
        let left = frame
            .rgba()
            .chunks_exact(4)
            .enumerate()
            .filter(|(_, pixel)| *pixel == [170, 31, 223, 255])
            .map(|(index, _)| (index % frame.width() as usize) as f32)
            .reduce(f32::min)
            .expect("actual current merged object purple pixels");
        let actual = handle.caret_rect_signal().peek().unwrap();
        let expected = left + native_caret.origin.x - object_rect.origin.x;
        openapp_widgets_testkit::dump(
            &mut h,
            &format!("f9d-continuous-rtl-current-span-col{first_column}"),
        )
        .unwrap();
        assert!((actual.origin.x-expected).abs()<1.01,
            "actual current native caret must share the painted merged inline object's origin; column={first_column},actual={actual:?},paint_native_expected_x={expected}");
        assert_eq!(model.revision(), version);
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, first_column)
                .paras[0]
                .text
                .objects()
                .next()
                .unwrap()
                .0,
            id
        );
    });
}
#[test]
fn continuous_rtl_first_merged_column_current_caret_uses_the_actual_painted_span_origin() {
    check_continuous_native_origin(0);
}
#[test]
fn continuous_rtl_second_merged_column_current_caret_uses_the_actual_painted_span_origin() {
    check_continuous_native_origin(1);
}

#[path = "f9f_merged_spill_matrix.rs"]
mod spill;

#[path = "f9d_partial_header_caret_originals.rs"]
mod header_copies;
