//! One native table history door, with silent refusals and live source safety.
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_model::{CellAddr, CellRect};
use openapp_platform::WindowId;
use openapp_text::{RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::rich_doc_area_shared;
#[test]
fn native_merge_and_unmerge_each_use_one_existing_undo_and_preserve_hidden_original_source() {
    on_main(|| {
        for (read_only, unmerge) in [(false, false), (true, false), (false, true)] {
            openapp_text::install_default_text_model_registry_factory();
            let mut m = RichDocModel::new();
            let id = m.push_table(2, 2);
            assert!(m.set_table_cell(
                0,
                CellAddr::new(0, 0),
                StyledParagraphCell::with_text("anchor", RichStyle::plain())
            ));
            assert!(m.set_table_cell(
                0,
                CellAddr::new(0, 1),
                StyledParagraphCell::with_text("hidden", RichStyle::plain())
            ));
            if unmerge {
                assert!(m.merge_table_cells(0, CellRect::new(0, 0, 0, 1)));
            }
            m.push_paragraph("parked", RichStyle::plain());
            let model = SharedRichDocModel::new(m);
            let area = rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .read_only(read_only);
            let handle = area.handle();
            handle.set_spellcheck(false);
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 700.0,
                height: 400.0,
            })
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            let before = model.revision();
            let parked = handle.caret();
            assert!(!handle.merge_table_cells(
                handle.block_id_for_test(usize::MAX),
                CellRect::new(0, 0, 0, 1)
            ));
            assert!(!handle.unmerge_table_cell(handle.block_id_for_test(1), CellAddr::new(0, 0)));
            let changed = if unmerge {
                handle.unmerge_table_cell(handle.block_id_for_test(0), CellAddr::new(0, 1))
            } else {
                handle.merge_table_cells(handle.block_id_for_test(0), CellRect::new(0, 0, 0, 1))
            };
            h.tick_until_idle();
            if read_only {
                assert!(!changed);
                assert_eq!(model.revision(), before);
                assert!(!handle.undo());
                continue;
            }
            assert!(changed);
            let revision = model.revision();
            assert!(revision > before);
            let repeated = if unmerge {
                handle.unmerge_table_cell(handle.block_id_for_test(0), CellAddr::new(0, 1))
            } else {
                handle.merge_table_cells(handle.block_id_for_test(0), CellRect::new(0, 0, 0, 1))
            };
            assert!(!repeated);
            assert_eq!(model.revision(), revision);
            assert_eq!(handle.caret(), parked);
            assert!(handle.undo());
            h.tick_until_idle();
            assert!(!handle.undo());
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .span_at(CellAddr::new(0, 1))
                    .is_some(),
                unmerge
            );
            assert!(handle.redo());
            h.tick_until_idle();
            assert!(!handle.redo());
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .span_at(CellAddr::new(0, 1))
                    .is_some(),
                !unmerge
            );
            assert_eq!(model.borrow_untracked().block(0).id(), id);
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .cell_or_default(0, 1)
                    .flat_text(),
                "hidden"
            );
            assert_eq!(model.borrow_untracked().block_flat_text(1), "parked");
            crate::common::dump(&mut h, &format!("f9d-native-command-unmerge{unmerge}")).unwrap();
        }
    });
}
#[test]
fn native_merge_preserves_an_active_anchor_and_refuses_to_hide_another_live_source() {
    on_main(|| {
        for col in [0, 1] {
            openapp_text::install_default_text_model_registry_factory();
            let mut m = RichDocModel::new();
            m.push_table(1, 2);
            for c in 0..2 {
                assert!(m.set_table_cell(
                    0,
                    CellAddr::new(0, c),
                    StyledParagraphCell::with_text("source", RichStyle::plain())
                ));
            }
            m.push_paragraph("parked", RichStyle::plain());
            let model = SharedRichDocModel::new(m);
            let area = rich_doc_area_shared(model.clone()).font_size(16.0);
            let handle = area.handle();
            handle.set_spellcheck(false);
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 700.0,
                height: 300.0,
            })
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            let tree = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree();
            let bounds = tree
                .nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::Cell && n.column_index() == Some(col))
                .unwrap()
                .1
                .bounds()
                .unwrap();
            h.click_at(Point::new(bounds.x0 as f32 + 15.0, bounds.y0 as f32 + 12.0));
            h.tick_until_idle();
            let active = handle.active_cell();
            let parked = handle.caret();
            let revision = model.revision();
            assert_eq!(
                handle.merge_table_cells(handle.block_id_for_test(0), CellRect::new(0, 0, 0, 1)),
                col == 0
            );
            h.tick_until_idle();
            assert_eq!(handle.active_cell(), active);
            assert_eq!(handle.caret(), parked);
            if col == 1 {
                assert_eq!(model.revision(), revision);
                assert!(!handle.undo());
            } else {
                assert!(handle.undo());
                h.tick_until_idle();
                assert_eq!(handle.active_cell(), active);
                assert!(!handle.undo());
            }
        }
    });
}
