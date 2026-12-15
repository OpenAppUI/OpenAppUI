//! Semantic F9b controls after the real metadata/command producer.
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_model::CellAddr;
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, WindowId};
use openapp_text::{BlockId, RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};
fn fixture(
    read_only: bool,
) -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    BlockId,
) {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    let table = model.push_table(4, 2);
    for row in 0..4 {
        assert!(model.resize_row(0, row, 40.0));
        assert!(model.set_table_row_can_split(0, row, false));
        assert!(model.set_table_cell(
            0,
            CellAddr::new(row, 0),
            StyledParagraphCell::with_text(format!("row{row}"), RichStyle::plain())
        ));
    }
    model.push_paragraph("parked body", RichStyle::plain());
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .read_only(read_only);
    let handle = area.handle();
    let h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height: 400.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    (h, model, handle, table)
}
fn press_row(h: &mut HeadlessHarness<WidgetApp>, row: usize) {
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    let (_, cell) = tree
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == accesskit::Role::Cell
                && n.row_index() == Some(row)
                && n.column_index() == Some(0)
        })
        .unwrap();
    let r = cell.bounds().unwrap();
    h.click_at(Point::new((r.x0 + 30.0) as f32, (r.y0 + 18.0) as f32));
    h.tick_until_idle();
}
fn headers(model: &SharedRichDocModel) -> u32 {
    model
        .borrow_untracked()
        .block(0)
        .as_table()
        .unwrap()
        .header_rows()
}
#[test]
fn active_cell_header_command_is_one_structural_undo_and_noop_adds_no_history() {
    on_main(|| {
        let (mut h, m, handle, id) = fixture(false);
        press_row(&mut h, 1);
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(1, 0)))
        );
        let parked = handle.caret();
        let row = m.borrow_untracked().block(0).as_table().unwrap().row_id(1);
        let body = m.borrow_untracked().block_flat_text(1);
        assert!(handle.set_table_header_rows(id, 99));
        h.tick_until_idle();
        assert_eq!(headers(&m), 4);
        let v = m.borrow_untracked().version();
        assert!(!handle.set_table_header_rows(id, u32::MAX));
        h.tick_until_idle();
        assert_eq!(m.borrow_untracked().version(), v);
        assert_eq!(handle.caret(), parked);
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(1, 0)))
        );
        assert_eq!(m.borrow_untracked().block(0).id(), id);
        assert_eq!(
            m.borrow_untracked().block(0).as_table().unwrap().row_id(1),
            row
        );
        assert_eq!(m.borrow_untracked().block_flat_text(1), body);
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(headers(&m), 0);
        assert!(!handle.undo());
        assert!(handle.redo());
        h.tick_until_idle();
        assert_eq!(headers(&m), 4);
        assert_eq!(handle.caret(), parked);
    });
}
#[test]
fn grid_mode_and_selected_atomic_table_resolve_the_original_table_without_touching_parked_body() {
    on_main(|| {
        for selected in [false, true] {
            let (mut h, m, handle, table) = fixture(false);
            if selected {
                assert!(handle.select_block(handle.block_id_for_test(0)));
                h.tick_until_idle();
            } else {
                press_row(&mut h, 1);
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Escape,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick_until_idle();
            }
            let parked = handle.caret();
            let body = m.borrow_untracked().block_flat_text(1);
            assert!(handle.set_table_header_rows(table, 1));
            h.tick_until_idle();
            assert_eq!(headers(&m), 1);
            assert_eq!(handle.caret(), parked);
            assert_eq!(m.borrow_untracked().block_flat_text(1), body);
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(headers(&m), 0);
            assert!(!handle.undo());
        }
    });
}
#[test]
fn read_only_and_body_only_header_commands_are_version_and_history_silent() {
    on_main(|| {
        for read_only in [false, true] {
            let (mut h, m, handle, table) = fixture(read_only);
            if read_only {
                let _ = handle.select_block(handle.block_id_for_test(0));
                h.tick_until_idle();
            }
            let v = m.borrow_untracked().version();
            let caret = handle.caret();
            // A read-only area refuses the table itself; an editable one
            // refuses an id that names the body paragraph, not a table.
            let target = if read_only {
                table
            } else {
                handle.block_id_for_test(1)
            };
            assert!(!handle.set_table_header_rows(target, 1));
            h.tick_until_idle();
            assert_eq!(headers(&m), 0);
            assert_eq!(m.borrow_untracked().version(), v);
            assert_eq!(handle.caret(), caret);
            assert!(!handle.undo());
        }
    });
}
