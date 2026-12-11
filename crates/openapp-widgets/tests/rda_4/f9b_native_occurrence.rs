//! Actual native repeated-header originals before pagination/view changes.
use crate::common::on_main;
use openapp_geo::{LayoutDirection, Point, Size};
use openapp_model::CellAddr;
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, WindowId};
use openapp_text::{
    BlockId, PageSetup, RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};
use std::any::Any;

/// The stock table grid-line width: the doc layout index's input default
/// (hunt U5-19 — no public `TABLE_BORDER` constant).
fn table_rule() -> f32 {
    openapp_text::DocLayoutIndex::new().table_rule_width()
}
const ROW: f32 = 40.0;
fn setup(columns: u32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(300.0)
        .with_page_height(165.0)
        .with_margin_top(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(10.0)
        .with_margin_right(10.0)
        .with_column_count(columns)
        .with_column_gap(10.0)
}
fn fixture(
    columns: u32,
    zoom: f32,
    rtl: bool,
) -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    BlockId,
) {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    let table = model.push_table(6, 1);
    for row in 0..6 {
        assert!(model.resize_row(0, row, ROW));
        assert!(model.set_table_row_can_split(0, row, false));
        assert!(model.set_table_cell(
            0,
            CellAddr::new(row, 0),
            StyledParagraphCell::with_text(format!("row{row}"), RichStyle::plain())
        ));
    }
    model.push_paragraph("parked body", RichStyle::plain());
    assert!(model.set_table_header_rows(0, 1));
    assert!(model.set_page_setup(setup(columns)));
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true)
        .page_zoom(zoom);
    let handle = area.handle();
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height: 150.0 * zoom,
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
    (h, model, handle, table)
}
fn page_window(
    h: &HeadlessHarness<WidgetApp>,
    page: usize,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = rt.arena();
    let area = (arena.get(rt.root().unwrap()).unwrap() as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .unwrap();
    area.paged_page_card_rect_for_test(page).unwrap()
}
fn continuation(
    h: &mut HeadlessHarness<WidgetApp>,
    handle: &RichDocAreaHandle,
    columns: u32,
    zoom: f32,
    rtl: bool,
) -> (Point, f32) {
    let page = usize::from(columns == 1);
    let column = u32::from(columns == 2);
    assert!(
        handle.page_count().unwrap() > page,
        "continuation physically exists even before repeated-header carving"
    );
    if page > 0 {
        let before = page_window(h, page).origin.y;
        handle.scroll_to_page(page);
        h.tick_until_idle();
        assert!(page_window(h, page).origin.y < before);
    }
    let page = page_window(h, page);
    let col = setup(columns).column_rect(column).unwrap();
    let left = page.origin.x + col.origin.x * zoom;
    let right = left + col.size.width * zoom;
    let top = page.origin.y + (col.origin.y + table_rule()) * zoom;
    let p = Point::new(
        if rtl {
            right - 30.0 * zoom
        } else {
            left + 30.0 * zoom
        },
        top + ROW * 0.5 * zoom,
    );
    assert!(
        p.x >= 0.0 && p.x < 700.0 && p.y >= 0.0 && p.y < 150.0 * zoom,
        "actual target lies inside visible continuation"
    );
    (p, top)
}
#[test]
fn repeated_header_press_addresses_original_row_and_keeps_one_semantic_cell_on_the_clicked_occurrence(
) {
    on_main(|| {
        let mut failures = Vec::new();
        for columns in [1, 2] {
            for zoom in [1.0, 2.0] {
                for rtl in [false, true] {
                    let (mut h, m, handle, table) = fixture(columns, zoom, rtl);
                    let (point, top) = continuation(&mut h, &handle, columns, zoom, rtl);
                    let before = m.borrow_untracked().version();
                    let row = m.borrow_untracked().block(0).as_table().unwrap().row_id(0);
                    let before_tree = h
                        .app()
                        .runtime(WindowId::MAIN)
                        .unwrap()
                        .publish_full_ax_tree();
                    let original_node = before_tree
                        .nodes
                        .iter()
                        .find(|(_, n)| {
                            n.role() == accesskit::Role::Cell
                                && n.row_index() == Some(0)
                                && n.column_index() == Some(0)
                        })
                        .map(|(id, _)| *id)
                        .expect("original header semantic node exists before press");
                    h.click_at(point);
                    h.tick_until_idle();
                    openapp_widgets_testkit::dump(
                        &mut h,
                        &format!("f9b-header-press-c{columns}-z{zoom}-rtl{rtl}"),
                    )
                    .unwrap();
                    if handle.active_cell()
                        != Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
                    {
                        failures.push(format!("c{columns}/z{zoom}/rtl{rtl}: actual continuation header press owner {:?}, expected original row0",handle.active_cell()));
                    }
                    let tree = h
                        .app()
                        .runtime(WindowId::MAIN)
                        .unwrap()
                        .publish_full_ax_tree();
                    let nodes: Vec<_> = tree
                        .nodes
                        .iter()
                        .filter(|(_, n)| {
                            n.role() == accesskit::Role::Cell
                                && n.row_index() == Some(0)
                                && n.column_index() == Some(0)
                        })
                        .collect();
                    assert_eq!(
                        nodes.len(),
                        1,
                        "view repeats must not duplicate the original semantic node"
                    );
                    assert_eq!(
                        nodes[0].0, original_node,
                        "the original semantic key survives physical occurrence changes"
                    );
                    let bounds = nodes[0].1.bounds().unwrap();
                    if (bounds.y0 - f64::from(top)).abs() > 1.0
                        || f64::from(point.x) < bounds.x0
                        || f64::from(point.x) > bounds.x1
                        || f64::from(point.y) < bounds.y0
                        || f64::from(point.y) > bounds.y1
                    {
                        failures.push(format!("c{columns}/z{zoom}/rtl{rtl}: original header AX bounds{bounds:?} do not occupy clicked physical point{point:?}/top{top}"));
                    }
                    assert!(
                        (bounds.height() - f64::from(ROW * zoom)).abs() <= 1.0,
                        "original row retains its actual zoomed cell height"
                    );
                    assert_eq!(m.borrow_untracked().version(), before);
                    assert_eq!(m.borrow_untracked().block(0).id(), table);
                    assert_eq!(
                        m.borrow_untracked().block(0).as_table().unwrap().row_id(0),
                        row
                    );
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}
#[test]
fn typing_in_the_repeated_header_changes_one_original_story_with_one_native_undo_and_parked_body() {
    on_main(|| {
        let mut failures = Vec::new();
        for columns in [1, 2] {
            let (mut h, m, handle, _) = fixture(columns, 1.0, false);
            let parked = handle.caret();
            let body = m.borrow_untracked().block_flat_text(1);
            let (point, _) = continuation(&mut h, &handle, columns, 1.0, false);
            h.click_at(point);
            h.tick_until_idle();
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::End,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick_until_idle();
            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
            );
            h.tick_until_idle();
            openapp_widgets_testkit::dump(&mut h, &format!("f9b-header-typed-c{columns}")).unwrap();
            if m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text()
                != "row0Z"
            {
                failures.push(format!(
                    "c{columns}: typing did not change the original header story"
                ));
            }
            if m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(3, 0)
                .flat_text()
                != "row3"
            {
                failures.push(format!(
                    "c{columns}: continuation body row3 changed instead of original header"
                ));
            }
            assert_eq!(handle.caret(), parked);
            assert_eq!(m.borrow_untracked().block_flat_text(1), body);
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(
                m.borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .cell_or_default(0, 0)
                    .flat_text(),
                "row0"
            );
            assert_eq!(
                m.borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .cell_or_default(3, 0)
                    .flat_text(),
                "row3"
            );
            assert!(!handle.undo());
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

mod consumers;
