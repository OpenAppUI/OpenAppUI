//! Actual paper admission stays finite while native Bottom origin remains MAX.
use super::*;
fn check_max_drag(composing: bool) {
    on_main(move || {
        let mut scene = matrix();
        assert!(scene
            .handle
            .resize_table_row(scene.handle.block_id_for_test(0), 1, f32::MAX));
        assert!(scene
            .handle
            .set_table_cell_properties(
                scene.handle.version_signal().peek(),
                scene.handle.block_id_for_test(0),
                &[(
                    CellAddr::new(1, 0),
                    openapp_text::DocCellProps::default()
                        .with_vertical_align(openapp_text::DocCellVerticalAlign::Bottom)
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        scene.h.tick_until_idle();
        let destination = scene
            .handle
            .with_page_layout(|layout| {
                layout
                    .pages()
                    .iter()
                    .enumerate()
                    .find_map(|(page, assignment)| {
                        assignment
                            .placed_slices()
                            .filter(|(slice, _)| slice.block == scene.table)
                            .find_map(|(slice, top)| {
                                let row = slice
                                    .table_pieces
                                    .as_ref()?
                                    .iter()
                                    .find(|row| row.row == 1)?;
                                let column = assignment.column_rect(slice.column)?;
                                Some((
                                    page,
                                    column.origin.x + TABLE_CELL_PADDING + 0.1,
                                    column.origin.y + top + row.top + TABLE_CELL_PADDING + 8.0,
                                ))
                            })
                    })
            })
            .unwrap()
            .unwrap();
        let paper = card(&scene, destination.0);
        let start = Point::new(
            paper.origin.x + destination.1,
            paper.origin.y + destination.2,
        );
        assert!(paper.contains(openapp_geo::space::Point::new(start.x, start.y)));
        let version = scene.model.revision();
        let parked = scene.handle.caret();
        scene.h.dispatch_event(
            &input_recipe::MouseDown {
                pos: start,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        scene.h.tick_until_idle();
        if composing {
            let committed = scene.handle.caret_rect_signal().peek().unwrap();
            scene.h.dispatch_event(&UiEvent::ImeComposition {
                preedit: "Q".into(),
                cursor: Some((1, 1)),
            });
            scene.h.tick_until_idle();
            let native = current(&scene);
            assert_eq!(native.text_byte_len(), scene.source.len() + 1);
            let marked = scene.handle.caret_rect_signal().peek().unwrap();
            assert!(marked.origin.x>committed.origin.x+1.0,
                    "actual current native MAX caret must move through its marked Q before testing its drag inverse");
        }
        let footer = scene
            .handle
            .with_page_layout(|layout| {
                layout
                    .pages()
                    .iter()
                    .enumerate()
                    .find_map(|(page, assignment)| {
                        assignment
                            .placed_slices()
                            .find(|(slice, _)| slice.block == scene.footer)
                            .map(|(slice, top)| {
                                let column = assignment.column_rect(slice.column).unwrap();
                                (page, column.origin.x + 30.0, column.origin.y + top + 8.0)
                            })
                    })
            })
            .unwrap()
            .unwrap();
        let paper = card(&scene, footer.0);
        let point = Point::new(paper.origin.x + footer.1, paper.origin.y + footer.2);
        assert!(point.y > start.y);
        assert!(openapp_geo::Rect::new(0.0, 0.0, 760.0, 2000.0).contains(point));
        scene.h.dispatch_event(
            &input_recipe::MouseMove {
                pos: point,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        scene.h.tick_until_idle();
        openapp_widgets_testkit::dump(
            &mut scene.h,
            &format!("f9e-max-captured-paper-band-current{composing}"),
        )
        .unwrap();
        assert!(matches!(scene.handle.edit_state().selection.caret,DocAddress::Cell {pos,..}if pos.0==scene.source.len()),
                "captured MAX Bottom drag beyond every actual paper band must retain the original cell and reach its source end; composing={composing},state={:?}",scene.handle.edit_state());
        assert_eq!(
            scene.model.revision(),
            version,
            "the actual captured current-text drag remains off-model"
        );
        assert_eq!(scene.handle.caret(), parked);
        if composing {
            // Runtime commits marked text on MouseUp. End this inverse-only
            // probe with the real native cancellation before release.
            scene.h.dispatch_event(&UiEvent::ImeComposition {
                preedit: String::new(),
                cursor: None,
            });
            scene.h.tick_until_idle();
            assert_eq!(scene.model.revision(), version);
            assert!(
                matches!(scene.handle.edit_state().selection.caret,DocAddress::Cell {pos,..}if pos.0==scene.source.len())
            );
        }
        scene.h.dispatch_event(
            &input_recipe::MouseUp {
                pos: point,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        scene.h.tick_until_idle();
        assert_eq!(
            scene.handle.active_cell(),
            Some((scene.handle.block_id_for_test(0), CellAddr::new(1, 0)))
        );
        assert_eq!(scene.model.revision(), version);
        assert_eq!(scene.handle.caret(), parked);
    });
}

#[test]
fn committed_max_bottom_drag_over_the_real_footer_ends_at_the_original_source_end() {
    check_max_drag(false);
}
#[test]
fn current_max_bottom_drag_over_the_real_footer_ends_at_the_original_source_end() {
    check_max_drag(true);
}
