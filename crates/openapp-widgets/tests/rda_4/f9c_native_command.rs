//! Native row-policy command uses one existing structural history owner.
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_model::CellAddr;
use openapp_platform::WindowId;
use openapp_text::{RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::rich_doc_area_shared;
#[test]
fn native_row_policy_keeps_active_original_cell_and_is_exactly_one_undo_with_silent_refusals() {
    on_main(|| {
        for read_only in [false, true] {
            openapp_text::install_default_text_model_registry_factory();
            let mut m = RichDocModel::new();
            let table = m.push_table(2, 1);
            assert!(m.set_table_cell(
                0,
                CellAddr::new(1, 0),
                StyledParagraphCell::with_text("active cell", RichStyle::plain())
            ));
            m.push_paragraph("parked body", RichStyle::plain());
            let model = SharedRichDocModel::new(m);
            let area = rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .read_only(read_only);
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 700.0,
                height: 400.0,
            })
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            if !read_only {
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
                            && n.row_index() == Some(1)
                            && n.column_index() == Some(0)
                    })
                    .unwrap();
                let b = cell.bounds().unwrap();
                h.click_at(Point::new((b.x0 + 20.0) as f32, (b.y0 + 12.0) as f32));
                h.tick_until_idle();
                assert_eq!(
                    handle.active_cell(),
                    Some((handle.block_id_for_test(0), CellAddr::new(1, 0)))
                );
            }
            let row = model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .row_id(1);
            let parked = handle.caret();
            let before = model.borrow_untracked().version();
            assert!(!handle.set_table_row_can_split(
                handle.block_id_for_test(usize::MAX),
                1,
                false
            ));
            assert!(!handle.set_table_row_can_split(handle.block_id_for_test(1), 1, false));
            assert!(!handle.set_table_row_can_split(handle.block_id_for_test(0), u32::MAX, false));
            assert!(!handle.set_table_row_can_split(handle.block_id_for_test(0), 1, true));
            assert_eq!(model.borrow_untracked().version(), before);
            if read_only {
                assert!(!handle.set_table_row_can_split(handle.block_id_for_test(0), 1, false));
                assert!(!handle.undo());
                assert_eq!(model.borrow_untracked().version(), before);
                continue;
            }
            assert!(handle.set_table_row_can_split(handle.block_id_for_test(0), 1, false));
            h.tick_until_idle();
            let changed = model.borrow_untracked().version();
            assert!(changed > before);
            assert!(!model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .row_can_split(1));
            assert!(!handle.set_table_row_can_split(handle.block_id_for_test(0), 1, false));
            h.tick_until_idle();
            assert_eq!(model.borrow_untracked().version(), changed);
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(1, 0)))
            );
            assert_eq!(handle.caret(), parked);
            assert_eq!(model.borrow_untracked().block(0).id(), table);
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .row_id(1),
                row
            );
            assert_eq!(model.borrow_untracked().block_flat_text(1), "parked body");
            assert!(handle.undo());
            h.tick_until_idle();
            assert!(model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .row_can_split(1));
            assert!(!handle.undo());
            assert!(handle.redo());
            h.tick_until_idle();
            assert!(!model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .row_can_split(1));
            assert!(!handle.redo());
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(1, 0)))
            );
            assert_eq!(handle.caret(), parked);
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .cell_or_default(1, 0)
                    .flat_text(),
                "active cell"
            );
        }
    });
}
