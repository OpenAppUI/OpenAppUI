//! Existing-API consumer originals after native C1 qualification, before C2.
use crate::common::on_main;
use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect};
use openapp_geo::{Point, Size};
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_text::{
    BlockLayoutKind, BytePos, CellParagraph, DocLayoutIndex, DocPageLayout, PageSetup,
    RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell, StyledString, TextStyle,
    TABLE_CELL_PADDING,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};
use std::any::Any;

type Harness = HeadlessHarness<WidgetApp>;
const MAGENTA: [u8; 3] = [190, 33, 155];
fn setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(140.0)
        .with_margin_top(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_margin_right(20.0)
        .with_column_count(1)
        .with_column_gap(0.0)
}
fn document(split: bool) -> RichDocModel {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    model.push_table(1, 2);
    assert!(model.set_page_setup(setup()));
    if !split {
        assert!(model.set_table_row_can_split(0, 0, false));
    }
    let left = StyledParagraphCell::default()
        .with_props(Default::default())
        .with_paras(
            (0..24)
                .map(|i| {
                    CellParagraph::default()
                        .with_text(StyledString::with_text(
                            format!("native{i:02}"),
                            RichStyle::plain(),
                        ))
                        .unwrap()
                })
                .collect(),
        );
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), left));
    assert!(model.set_table_cell(
        0,
        CellAddr::new(0, 1),
        StyledParagraphCell::with_text(
            "SHORT",
            RichStyle::plain().with_color(Some(Color::rgb(MAGENTA[0], MAGENTA[1], MAGENTA[2])))
        )
    ));
    model.push_paragraph("parked body", RichStyle::plain());
    model
}
fn mount(model: RichDocModel) -> (Harness, SharedRichDocModel, RichDocAreaHandle) {
    openapp_text::install_default_text_model_registry_factory();
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true);
    let handle = area.handle();
    handle.set_spellcheck(false);
    let h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height: 220.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    (h, model, handle)
}
fn read<R>(h: &Harness, f: impl FnOnce(&RichDocArea) -> R) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    f((arena.get(runtime.root().unwrap()).unwrap() as &dyn Any)
        .downcast_ref()
        .unwrap())
}
fn card(h: &Harness, page: usize) -> Rect<Committed> {
    read(h, |area| area.paged_page_card_rect_for_test(page).unwrap())
}
fn magenta_ink(h: &mut Harness, band: Rect<Committed>) -> usize {
    let frame = h.snapshot();
    let width = frame.width() as usize;
    frame
        .rgba()
        .chunks_exact(4)
        .enumerate()
        .filter(|(i, pixel)| {
            let x = (i % width) as f32;
            let y = (i / width) as f32;
            x >= band.origin.x
                && x < band.origin.x + band.size.width
                && y >= band.origin.y
                && y < band.origin.y + band.size.height
                && pixel[..3] == MAGENTA
                && pixel[3] == 255
        })
        .count()
}

#[test]
fn finished_short_neighbor_has_no_native_glyph_echo_on_a_continued_original_row() {
    on_main(|| {
        let (mut h, model, handle) = mount(document(true));
        let version = model.revision();
        assert!(
            handle.page_count().unwrap() > 2,
            "actual native C1 continuation must exist first"
        );
        let page = card(&h, 0);
        let right = Rect::new(page.origin.x + 200.0, page.origin.y + 20.0, 180.0, 100.0);
        assert!(
            magenta_ink(&mut h, right) > 20,
            "actual first piece paints original short-cell native ink"
        );
        handle.scroll_to_page(1);
        h.tick_until_idle();
        let page = card(&h, 1);
        let right = Rect::new(page.origin.x + 200.0, page.origin.y + 20.0, 180.0, 100.0);
        let ink = magenta_ink(&mut h, right);
        openapp_widgets_testkit::dump(&mut h, "f9c-finished-neighbor-continuation-original")
            .unwrap();
        assert_eq!(
            ink, 0,
            "a finished original cell must not replay its native glyphs on a later row piece"
        );
        assert_eq!(model.revision(), version);
        assert_eq!(model.borrow_untracked().block_flat_text(1), "parked body");
    });
}

#[test]
fn continuation_native_hit_seats_the_original_later_paragraph_and_undoes_one_cell_edit() {
    on_main(|| {
        let source = document(true);
        let mut index = DocLayoutIndex::new();
        index.set_block_gap(0.0);
        index.relayout(
            &source,
            &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            setup().column_width(),
        );
        let mut pages = DocPageLayout::new();
        pages.try_paginate(&index, setup()).unwrap();
        let slice = pages.pages()[1]
            .slices
            .iter()
            .find(|slice| slice.block == source.block(0).id())
            .unwrap();
        let piece = &slice.table_pieces.as_ref().expect("actual C1 native piece")[0];
        let window = &piece.cells[0].paragraphs[0];
        assert!(window.paragraph > 0);
        let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("native table")
        };
        let cell = &rows[0].cells[0];
        let paragraph = &cell.paras[window.paragraph];
        let caret = paragraph.shaped.caret_rect(BytePos(1));
        let local =
            SpacePoint::<Local>::new(caret.origin.x, caret.origin.y + caret.size.height * 0.5);
        let (native_byte, _) = openapp_text::hit_test_paragraph_placed(&paragraph.shaped, local);
        assert!(native_byte > 0 && native_byte < paragraph.shaped.text_byte_len());
        let flat = cell.paras[..window.paragraph]
            .iter()
            .map(|p| p.shaped.text_byte_len() + 1)
            .sum::<usize>()
            + native_byte;
        let x = cell.x + TABLE_CELL_PADDING + paragraph.indent + local.x;
        let y = piece.top + TABLE_CELL_PADDING + window.destination_y + local.y
            - paragraph.shaped.line_box(window.first_line).0;
        let (mut h, model, handle) = mount(source);
        let parked = handle.caret();
        let version = model.revision();
        handle.scroll_to_page(1);
        h.tick_until_idle();
        let page = card(&h, 1);
        let point = Point::new(page.origin.x + 20.0 + x, page.origin.y + 20.0 + y);
        let query = SpacePoint::<Committed>::new(point.x, point.y);
        let actual = read(&h, |area| {
            assert_eq!(
                area.cell_addr_at_point_for_test(0, query),
                Some(CellAddr::new(0, 0))
            );
            area.cell_offset_at_point_for_test(0, CellAddr::new(0, 0), query)
        });
        openapp_widgets_testkit::dump(&mut h, "f9c-original-continuation-byte-hit").unwrap();
        assert_eq!(
            actual, flat,
            "a continuation hit must invert its source-disjoint original paragraph window"
        );
        assert_eq!(model.revision(), version);
        h.click_at(point);
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        let before = model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text();
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Z".into() }.build());
        h.tick_until_idle();
        let after = model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text();
        let mut expected = before.clone();
        expected.insert(flat, 'Z');
        assert_eq!(after, expected);
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            before
        );
        assert!(!handle.undo());
        assert_eq!(handle.caret(), parked);
        assert_eq!(model.borrow_untracked().block_flat_text(1), "parked body");
    });
}

#[test]
fn authored_unsplittable_control_keeps_the_first_original_short_cell_ink() {
    on_main(|| {
        let (mut h, model, _) = mount(document(false));
        let version = model.revision();
        let page = card(&h, 0);
        let band = Rect::new(page.origin.x + 200.0, page.origin.y + 20.0, 180.0, 100.0);
        assert!(magenta_ink(&mut h, band) > 20);
        assert!(!model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .row_can_split(0));
        assert_eq!(model.revision(), version);
    });
}
