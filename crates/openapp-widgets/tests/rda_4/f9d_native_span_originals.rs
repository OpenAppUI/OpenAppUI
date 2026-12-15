//! Actual native span pixels, semantic indices and original-cell editing.
use crate::common::on_main;
use openapp_geo::{LayoutDirection, Point, Size};
use openapp_model::{CellAddr, CellRect};
use openapp_paint::Color;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_text::{
    DocCellProps, RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};
type Harness = HeadlessHarness<WidgetApp>;
fn scene(rtl: bool, vertical: bool) -> (Harness, SharedRichDocModel, RichDocAreaHandle) {
    openapp_text::install_default_text_model_registry_factory();
    let mut source = RichDocModel::new();
    source.push_table(3, 2);
    assert!(source.set_table_header_rows(0, 1));
    assert!(source.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("header", RichStyle::plain())
    ));
    for row in 1..3 {
        assert!(source.resize_row(0, row, 60.0));
        for col in 0..2 {
            assert!(source.set_table_cell(
                0,
                CellAddr::new(row, col),
                StyledParagraphCell::with_text(
                    if (row, col) == (1, 0) {
                        "anchor"
                    } else {
                        "hidden or neighbor"
                    },
                    RichStyle::plain()
                )
            ));
        }
    }
    assert!(source.set_table_cell_props(
        0,
        CellAddr::new(1, 0),
        DocCellProps::default().with_fill(Some(Color::rgb(61, 129, 207)))
    ));
    assert!(source.merge_table_cells(
        0,
        if vertical {
            CellRect::new(1, 0, 2, 0)
        } else {
            CellRect::new(1, 0, 1, 1)
        }
    ));
    assert!(source.set_page_setup(
        (openapp_text::PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(540.0)
            .with_page_height(160.0)
            .with_margin_top(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_margin_right(20.0)
            .with_column_count(1)
            .with_column_gap(0.0)
    ));
    source.push_paragraph("parked body", RichStyle::plain());
    let model = SharedRichDocModel::new(source);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true);
    let handle = area.handle();
    handle.set_spellcheck(false);
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 760.0,
        height: 2000.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    h.app_mut().set_layout_direction(
        WindowId::MAIN,
        if rtl {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        },
    );
    h.tick_until_idle();
    (h, model, handle)
}
fn check_ax(vertical: bool) {
    on_main(move || {
        let (mut h, model, _handle) = scene(false, vertical);
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let cell = &tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(1)
                    && n.column_index() == Some(0)
            })
            .unwrap()
            .1;
        crate::common::dump(
            &mut h,
            if vertical {
                "f9d-native-row-span-ax-original"
            } else {
                "f9d-native-column-span-ax-original"
            },
        )
        .unwrap();
        assert_eq!(
            cell.row_span(),
            Some(if vertical { 2 } else { 1 }),
            "native anchor must publish its actual original row span"
        );
        assert_eq!(
            cell.column_span(),
            Some(if vertical { 1 } else { 2 }),
            "native anchor must publish its actual original column span"
        );
        let covered = if vertical { (2, 0) } else { (1, 1) };
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, n)| n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(covered.0)
                    && n.column_index() == Some(covered.1)),
            "a covered original story has no duplicate native semantic cell"
        );
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(covered.0 as u32, covered.1 as u32)
                .flat_text(),
            "hidden or neighbor"
        );
    });
}
#[test]
fn native_row_span_semantics_publish_one_original_anchor_and_retire_the_covered_cell() {
    check_ax(true);
}
#[test]
fn native_column_span_semantics_publish_one_original_anchor_and_retire_the_covered_cell() {
    check_ax(false);
}
fn check_fill(rtl: bool) {
    on_main(move || {
        let (mut h, model, handle) = scene(rtl, true);
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let bounds = tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(1)
                    && n.column_index() == Some(0)
            })
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let frame = h.snapshot();
        let pixels: Vec<_> = frame
            .rgba()
            .chunks_exact(4)
            .enumerate()
            .filter(|(_, p)| *p == [61, 129, 207, 255])
            .map(|(i, _)| (i % frame.width() as usize, i / frame.width() as usize))
            .collect();
        crate::common::dump(&mut h, &format!("f9d-native-row-span-fill-rtl{rtl}")).unwrap();
        assert!(pixels.len()as f64>(bounds.x1-bounds.x0)*100.0,
            "actual native anchor fill must cover both original row bands through physical continuation; rtl={rtl},colored_pixels={}",pixels.len());
        let y = pixels.iter().map(|(_, y)| *y).max().unwrap() - 10;
        let mut xs: Vec<_> = pixels
            .iter()
            .filter_map(|(x, at)| (*at == y).then_some(*x))
            .collect();
        xs.sort_unstable();
        assert!(!xs.is_empty());
        let point = Point::new(xs[xs.len() / 2] as f32, y as f32);
        h.click_at(point);
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(1, 0))),
            "actual later merged fill press must address the canonical original anchor"
        );
        let parked = handle.caret();
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Z".into() }.build());
        h.tick_until_idle();
        assert!(model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(1, 0)
            .flat_text()
            .contains('Z'));
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(2, 0)
                .flat_text(),
            "hidden or neighbor"
        );
        assert!(handle.undo());
        h.tick_until_idle();
        assert!(!handle.undo());
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(1, 0)
                .flat_text(),
            "anchor"
        );
        assert_eq!(handle.caret(), parked);
        assert_eq!(model.borrow_untracked().block_flat_text(1), "parked body");
    });
}
#[test]
fn ltr_native_merged_fill_and_later_band_press_keep_the_original_edit_and_one_undo() {
    check_fill(false);
}
#[test]
fn rtl_native_merged_fill_and_later_band_press_keep_the_original_edit_and_one_undo() {
    check_fill(true);
}
