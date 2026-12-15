//! Native original-cell property command uses one existing history bracket.
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_text::{
    Affinity, AnchorGravity, BytePos, CellCaret, DocCellBorder, DocCellBorders, DocCellProps,
    DocCellVerticalAlign, ResolvedDocAddress, RichDocModel, RichStyle, SharedRichDocModel,
    StyledParagraphCell,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::rich_doc_area_shared;
#[test]
fn native_cell_properties_preserve_active_story_anchors_and_parked_body_with_one_undo_and_silent_refusals(
) {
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
            let address = m
                .address_of(ResolvedDocAddress::Cell {
                    caret: CellCaret::new(0, 1, 0, BytePos(2)),
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            let anchor = m.create_anchor(address, AnchorGravity::After).unwrap();
            let anchor_before = m.anchor(anchor);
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
            let value = DocCellProps::default()
                .with_fill(Some(Color::rgb(12, 180, 60)))
                .with_vertical_align(DocCellVerticalAlign::Bottom)
                .with_borders(DocCellBorders::default().with_top(DocCellBorder::Solid {
                    color: Color::rgb(210, 0, 0),
                    width: 40.0,
                }));
            let target = CellAddr::new(1, 0);
            let state = handle.edit_state();
            let parked = handle.caret();
            let row = model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .row_id(1);
            let before = model.revision();
            assert!(!handle
                .set_table_cell_properties(
                    handle.version_signal().peek(),
                    handle.block_id_for_test(usize::MAX),
                    &[(target, value)]
                )
                .is_ok_and(|outcome| outcome.changed));
            assert!(!handle
                .set_table_cell_properties(
                    handle.version_signal().peek(),
                    handle.block_id_for_test(1),
                    &[(target, value)]
                )
                .is_ok_and(|outcome| outcome.changed));
            assert!(!handle
                .set_table_cell_properties(
                    handle.version_signal().peek(),
                    handle.block_id_for_test(0),
                    &[(CellAddr::new(2, 0), value)]
                )
                .is_ok_and(|outcome| outcome.changed));
            assert!(!handle
                .set_table_cell_properties(
                    handle.version_signal().peek(),
                    handle.block_id_for_test(0),
                    &[(target, DocCellProps::default())]
                )
                .is_ok_and(|outcome| outcome.changed));
            let mut invalid = value;
            invalid.borders.left = DocCellBorder::Solid {
                color: Color::rgb(0, 0, 0),
                width: f32::NAN,
            };
            assert!(!handle
                .set_table_cell_properties(
                    handle.version_signal().peek(),
                    handle.block_id_for_test(0),
                    &[(target, invalid)]
                )
                .is_ok_and(|outcome| outcome.changed));
            assert_eq!(model.revision(), before);
            if read_only {
                assert!(!handle
                    .set_table_cell_properties(
                        handle.version_signal().peek(),
                        handle.block_id_for_test(0),
                        &[(target, value)]
                    )
                    .is_ok_and(|outcome| outcome.changed));
                assert!(!handle.undo());
                assert_eq!(model.revision(), before);
                assert_eq!(model.borrow_untracked().anchor(anchor), anchor_before);
                continue;
            }
            assert!(handle
                .set_table_cell_properties(
                    handle.version_signal().peek(),
                    handle.block_id_for_test(0),
                    &[(target, value)]
                )
                .is_ok_and(|outcome| outcome.changed));
            h.tick_until_idle();
            let changed = model.revision();
            assert!(changed > before);
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .cell_or_default(1, 0)
                    .props,
                value.normalized().unwrap()
            );
            assert!(!handle
                .set_table_cell_properties(
                    handle.version_signal().peek(),
                    handle.block_id_for_test(0),
                    &[(target, value)]
                )
                .is_ok_and(|outcome| outcome.changed));
            h.tick_until_idle();
            assert_eq!(model.revision(), changed);
            assert_eq!(handle.edit_state(), state);
            assert_eq!(handle.caret(), parked);
            assert_eq!(model.borrow_untracked().anchor(anchor), anchor_before);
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
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .cell_or_default(1, 0)
                    .props,
                DocCellProps::default()
            );
            assert!(!handle.undo());
            assert_eq!(model.borrow_untracked().anchor(anchor), anchor_before);
            assert!(handle.redo());
            h.tick_until_idle();
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .cell_or_default(1, 0)
                    .props,
                value.normalized().unwrap()
            );
            assert!(!handle.redo());
            assert_eq!(handle.edit_state(), state);
            assert_eq!(handle.caret(), parked);
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), target))
            );
            assert_eq!(model.borrow_untracked().anchor(anchor), anchor_before);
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
