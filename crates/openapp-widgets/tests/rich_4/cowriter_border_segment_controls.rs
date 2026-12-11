//! Native segment commands retain the existing input/session/history owner.
use super::cowriter_border_segments::green;
use openapp_geo::LayoutDirection;
use openapp_model::CellAddr;
use openapp_text::*;
use openapp_widgets::rich_doc_area_shared;
#[test]
fn native_segment_command_preserves_pending_and_refusal_history() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.push_table(3, 2);
        let (table, key) = {
            let t = raw.block(0).as_table().unwrap();
            (
                t.id(),
                t.border_segment(
                    CellAddr::new(1, 0),
                    DocCellSide::Right,
                    LayoutDirection::Ltr,
                )
                .unwrap(),
            )
        };
        let model = SharedRichDocModel::new(raw);
        let denied = openapp_signals::Signal::new(false);
        let area = rich_doc_area_shared(model.clone()).read_only(denied.clone());
        let h = area.handle();
        h.set_caret(DocCaret {
            block: 1,
            pos: BytePos(0),
        });
        h.toggle_format(RunFormat::Bold);
        let state = h.edit_state();
        let pending = h.caret_format().bold;
        let before = model.revision();
        h.set_table_border_segments(before, table, &[(key, Some(green()))])
            .unwrap();
        let revision = model.revision();
        assert!(
            !h.set_table_border_segments(revision, table, &[(key, Some(green()))])
                .unwrap()
                .changed
        );
        assert_eq!(model.revision(), revision);
        assert_eq!(h.edit_state(), state);
        assert_eq!(h.caret_format().bold, pending);
        assert!(matches!(
            h.set_table_border_segments(before, table, &[]),
            Err(DocTransactionError::StaleRevision { .. })
        ));
        {
            let reader = model.borrow_untracked();
            assert!(matches!(
                h.set_table_border_segments(revision, table, &[]),
                Err(DocTransactionError::Borrowed)
            ));
            drop(reader);
        }
        denied.set(true);
        assert!(matches!(
            h.set_table_border_segments(revision, table, &[]),
            Err(DocTransactionError::EditDenied)
        ));
        denied.set(false);
        assert!(h.undo());
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .border_segment_policy(&key),
            None
        );
        assert!(!h.undo());
        assert!(h.redo());
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .border_segment_policy(&key),
            Some(green())
        );
        assert_eq!(h.edit_state(), state);
        assert_eq!(h.caret_format().bold, pending);
    });
}
#[test]
fn native_segment_command_preserves_real_ime_then_grid_selection() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_geo::Point;
        use openapp_platform::WindowId;
        use openapp_widget::{UiEvent, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.push_table(3, 2);
        let (table, key) = {
            let t = raw.block(0).as_table().unwrap();
            (
                t.id(),
                t.border_segment(
                    CellAddr::new(0, 0),
                    DocCellSide::Right,
                    LayoutDirection::Ltr,
                )
                .unwrap(),
            )
        };
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 500.0,
            height: 300.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        h.click_at(Point::new(30.0, 30.0));
        h.tick();
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "marked".into(),
            cursor: Some((0, 6)),
        });
        let revision = model.revision();
        assert!(matches!(
            handle.set_table_border_segments(revision, table, &[(key, Some(green()))]),
            Err(DocTransactionError::Rejected(DocStyleError::InputBusy))
        ));
        assert_eq!(model.revision(), revision);
        h.dispatch_event(&UiEvent::ImeCommit {
            text: "kept".into(),
        });
        h.tick();
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "kept"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Escape,
                modifiers: openapp_platform::Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick();
        let grid = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::RichDocArea>()
                .unwrap();
            assert!(area.editing_cell_for_test().peek().is_none());
            area.cell_selection_for_test()
        };
        let selected = grid(&h);
        assert!(!selected.rects().is_empty());
        handle
            .set_table_border_segments(model.revision(), table, &[(key, Some(green()))])
            .unwrap();
        h.tick();
        assert_eq!(grid(&h), selected);
        assert!(handle.undo());
        h.tick();
        assert_eq!(grid(&h), selected);
        assert!(handle.redo());
        h.tick();
        assert_eq!(grid(&h), selected);
    });
}
#[test]
fn fill_and_segment_batch_commits_or_rolls_back_together_in_one_native_undo() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.push_table(2, 2);
        let (table, key) = {
            let t = raw.block(0).as_table().unwrap();
            (
                t.id(),
                t.border_segment(
                    CellAddr::new(0, 0),
                    DocCellSide::Right,
                    LayoutDirection::Ltr,
                )
                .unwrap(),
            )
        };
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone());
        let h = area.handle();
        let before = model.revision();
        let props =
            DocCellProps::default().with_fill(Some(openapp_paint::Color::rgb(220, 230, 240)));
        let rejected = h.transaction(before, |draft, _| {
            assert!(draft.set_table_cell_props(0, CellAddr::new(0, 0), props));
            draft.set_table_border_segments(
                table,
                &[(
                    key,
                    Some(DocCellBorder::Solid {
                        color: openapp_paint::Color::rgb(1, 2, 3),
                        width: f32::NAN,
                    }),
                )],
            )
        });
        assert!(matches!(
            rejected,
            Err(DocTransactionError::Rejected(
                DocStyleError::InvalidDefinition
            ))
        ));
        assert_eq!(model.revision(), before);
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .props
                .fill,
            None
        );
        assert!(!h.undo());
        let applied = h
            .transaction(before, |draft, _| {
                assert!(draft.set_table_cell_props(0, CellAddr::new(0, 0), props));
                draft.set_table_border_segments(table, &[(key, Some(green()))])
            })
            .unwrap();
        assert!(applied.changed);
        assert!(model.revision() > before);
        assert_eq!(model.revision(), applied.revision);
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .props
                .fill,
            props.fill
        );
        assert!(h.undo());
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .props
                .fill,
            None
        );
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .border_segment_policy(&key),
            None
        );
        assert!(!h.undo());
        assert!(h.redo());
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .border_segment_policy(&key),
            Some(green())
        );
    });
}
