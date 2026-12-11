//! RDA6b RED-first cancellation witness; CellText implementation waits for S2.
#![forbid(unsafe_code)]
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_model::CellAddr;
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::{DocCaret, RichDocModel, SharedRichDocModel};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};
use std::any::Any;
#[test]
fn cancelled_cell_text_drag_cannot_resume_after_native_cancellation() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut model = RichDocModel::new();
        model.insert_table_block(DocCaret::start(), 1, 1);
        let area = rich_doc_area_shared(SharedRichDocModel::new(model)).font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        let cell = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(root).unwrap() as &dyn Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            area.table_cell_rect_for_test(1, 0, 0)
                .expect("actual cell placement")
        };
        let press = Point::new(cell.origin.x + 8.0, cell.origin.y + cell.size.height / 2.0);
        let down = |pos| {
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        };
        let up = |pos| {
            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        };
        let moved = |pos| {
            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build()
        };
        h.dispatch_event(&down(press));
        h.dispatch_event(&up(press));
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(1), CellAddr::new(0, 0)))
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "alpha bravo charlie delta".into(),
            }
            .build(),
        );
        h.tick_until_idle();
        let selection = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(root).unwrap() as &dyn Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            // Re-point this observation to S2's actual canonical selection door
            // when the old test accessor is retired; never retain another owner.
            area.cell_text_selection_for_test()
        };
        h.dispatch_event(&down(press));
        h.dispatch_event(&moved(Point::new(cell.origin.x + 110.0, press.y)));
        h.tick_until_idle();
        assert!(
            selection(&h).is_some(),
            "precondition: actual live-cell selection drag"
        );
        openapp_widgets_testkit::dump(&mut h, "rda-wave-c-native-cell-selection")
            .expect("captured native cell selection");
        h.dispatch_event(&UiEvent::PointerCancelled);
        h.tick_until_idle();
        let before = selection(&h);
        h.dispatch_event(&moved(Point::new(cell.origin.x + 200.0, press.y)));
        h.tick_until_idle();
        assert_eq!(
            selection(&h),
            before,
            "cancelled cell text gesture resumed on a buttonless move"
        );
        h.dispatch_event(&up(Point::new(cell.origin.x + 240.0, press.y)));
        h.tick_until_idle();
        assert_eq!(
            selection(&h),
            before,
            "cancelled cell text gesture accepted a later release"
        );
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(1), CellAddr::new(0, 0))),
            "cancellation keeps the live editing session"
        );
    });
}

// Prepare before C6 native capture; run only after checked widget-session intake.
#[test]
fn lazy_table_drag_undo_restores_the_live_cell_story() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut doc = RichDocModel::new();
        doc.insert_table_block(DocCaret::start(), 1, 1);
        let model = SharedRichDocModel::new(doc);
        let area = rich_doc_area_shared(model.clone()).font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        let cell = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(root).unwrap() as &dyn Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            area.table_cell_rect_for_test(1, 0, 0)
                .expect("actual cell placement")
        };
        let down = |pos| {
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        };
        let up = |pos| {
            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        };
        let p = Point::new(cell.origin.x + 10.0, cell.origin.y + cell.size.height / 2.0);
        h.dispatch_event(&down(p));
        h.dispatch_event(&up(p));
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "abc".into() }.build());
        h.tick_until_idle();
        let active = handle.active_cell();
        assert_eq!(
            active,
            Some((handle.block_id_for_test(1), CellAddr::new(0, 0)))
        );
        let editing = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(root).unwrap() as &dyn Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            area.editing_cell_for_test().peek()
        };
        assert_eq!(
            editing(&h),
            Some(CellAddr::new(0, 0)),
            "precondition: actual TEXT mode, not only grid selection"
        );
        let before = model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .row_min_height(0);
        let edge = Point::new(
            cell.origin.x + cell.size.width / 2.0,
            cell.origin.y + cell.size.height,
        );
        let end = Point::new(edge.x, edge.y + 18.0);
        h.dispatch_event(&down(edge));
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: end,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(&up(end));
        h.tick_until_idle();
        assert!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .row_min_height(0)
                > before,
            "precondition: real live-cell border drag changed the row"
        );
        assert_eq!(
            handle.active_cell(),
            active,
            "precondition: safe border drag keeps the native cell session"
        );
        assert_eq!(
            editing(&h),
            Some(CellAddr::new(0, 0)),
            "precondition: drag keeps TEXT mode"
        );
        assert!(
            handle.undo(),
            "checked native history admits Undo in the live cell"
        );
        h.tick_until_idle();
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .row_min_height(0),
            before,
            "one native Undo restores the row"
        );
        assert_eq!(
            handle.active_cell(),
            active,
            "lazy drag capture must restore the live cell story, not only its body return"
        );
        assert_eq!(
            editing(&h),
            Some(CellAddr::new(0, 0)),
            "native history must restore actual TEXT mode"
        );
    });
}
