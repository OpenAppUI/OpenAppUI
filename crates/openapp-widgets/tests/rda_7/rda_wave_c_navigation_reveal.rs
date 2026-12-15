//! C11/C13: real mounted navigation and reveal policy regression witnesses.
#![forbid(unsafe_code)]
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, RichDocModel, SharedRichDocModel};
use openapp_widget::{FindOptions, Styled as _, Widget, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};
use std::any::Any;
#[test]
fn find_visible_line_in_oversized_paragraph_does_not_flash_scrollbar() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut model = RichDocModel::new();
        model.insert_text(
            DocCaret::start(),
            &format!("needle {} distant", "wrapping text ".repeat(100)),
        );
        let area = rich_doc_area_shared(SharedRichDocModel::new(model)).font_size(16.0);
        let handle = area.handle();
        let controller = area.controller().clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 240.0,
            height: 90.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        // Expire the stock mount-time scrollbar before looking for a new flash.
        h.advance(std::time::Duration::from_secs(3));
        h.tick_until_idle();
        let strip = |rgba: &[u8], width: usize| {
            rgba.chunks_exact(width * 4)
                .flat_map(|row| row[(width - 12) * 4..].iter().copied())
                .collect::<Vec<_>>()
        };
        let frame = h.snapshot();
        let before_strip = strip(frame.rgba(), frame.width() as usize);
        let background = &frame.rgba()[frame.rgba().len() - 4..];
        assert!(
            before_strip.chunks_exact(4).all(|p| p == background),
            "precondition: initial scrollbar has actually hidden"
        );
        let before = (
            controller.offset_signal().peek(),
            controller.scroll_activity_signal().peek(),
            handle.caret(),
        );
        {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(root).unwrap() as &dyn Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let find = area.as_findable().unwrap();
            let matches = find.find("needle", FindOptions::default());
            assert_eq!(matches.len(), 1);
            find.scroll_to(matches[0].clone());
        }
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "rda-wave-c-find-visible")
            .expect("captured find frame");
        assert_eq!(
            controller.offset_signal().peek(),
            before.0,
            "already-visible match must not move the viewport"
        );
        assert_eq!(
            controller.scroll_activity_signal().peek(),
            before.1,
            "already-visible match must not flash the scrollbar"
        );
        let frame = h.snapshot();
        assert_eq!(
            strip(frame.rgba(), frame.width() as usize),
            before_strip,
            "visible find match repainted a scrollbar flash"
        );
        assert_eq!(
            handle.caret(),
            before.2,
            "find reveal must not move the edit caret"
        );
        {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(root).unwrap() as &dyn Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let find = area.as_findable().unwrap();
            let matches = find.find("distant", FindOptions::default());
            assert_eq!(matches.len(), 1);
            find.scroll_to(matches[0].clone());
        }
        h.tick_until_idle();
        assert!(
            controller.offset_signal().peek().y > before.0.y,
            "offscreen match must actually reveal"
        );
        assert!(
            controller.scroll_activity_signal().peek() > before.1,
            "actual movement must show scroll activity"
        );
        assert_eq!(handle.caret(), before.2);
    });
}
#[test]
fn arrow_and_page_equal_doc_y_targets_hop_the_same_rule_and_table() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for table in [false, true] {
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), "before");
            let after = if table {
                model.insert_table_block(DocCaret::start(), 1, 1)
            } else {
                model.insert_rule_after(DocCaret::start())
            };
            model.insert_text(after, "after");
            let area = rich_doc_area_shared(SharedRichDocModel::new(model)).font_size(16.0);
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 500.0,
                height: 200.0,
            })
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            let p = Point::new(12.0, 12.0);
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            handle.set_caret(DocCaret::start());
            h.tick_until_idle();
            let height = handle
                .caret_rect_signal()
                .peek()
                .expect("prepared caret line")
                .size
                .height;
            // ArrowDown aims at y+1.5h. PageDown aims at y+(viewport-h).
            // This measured viewport makes their document-y targets identical.
            h.resize(Size {
                width: 500.0,
                height: height * 2.5,
            });
            h.tick_until_idle();
            let key = |key| {
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            };
            h.dispatch_event(&key(Key::ArrowDown));
            let arrow = handle.caret();
            assert_eq!(
                arrow.block, after.block,
                "Arrow must hop the structural block, table={table}"
            );
            handle.set_caret(DocCaret::start());
            h.tick_until_idle();
            h.dispatch_event(&key(Key::PageDown));
            assert_eq!(
                handle.caret(),
                arrow,
                "equal doc-y targets share one structural hop, table={table}"
            );
            handle.set_caret(after);
            // Reverse structural hops retain the existing step asymmetry:
            // ArrowUp aims half a line up; PageUp floors its step at one line.
            // Both targets still fall in the same preceding structural band.
            h.resize(Size {
                width: 500.0,
                height: height * 1.5,
            });
            h.tick_until_idle();
            h.dispatch_event(&key(Key::ArrowUp));
            let arrow_up = handle.caret();
            assert_eq!(
                arrow_up.block, 0,
                "ArrowUp must hop the structural block, table={table}"
            );
            handle.set_caret(after);
            h.tick_until_idle();
            h.dispatch_event(&key(Key::PageUp));
            assert_eq!(
                handle.caret(),
                arrow_up,
                "reverse structural hops must agree, table={table}"
            );
            h.tick_until_idle();
            openapp_widgets_testkit::dump(&mut h, &format!("rda-wave-c-navigation-{table}"))
                .expect("actual structural navigation frame");
            // Keep the narrow navigation evidence, then show the actual
            // structure in an overview after every movement assertion passed.
            h.resize(Size {
                width: 500.0,
                height: 180.0,
            });
            h.tick_until_idle();
            openapp_widgets_testkit::dump(
                &mut h,
                &format!("rda-wave-c-navigation-overview-{table}"),
            )
            .expect("actual structure and final caret overview");
        }
    });
}
// Existing-API C11 witness: run on the checked S4 + native dispatch
// predecessor, before changing Handle.caret_band. No reveal production fix yet.
#[test]
fn extending_to_an_offscreen_cell_end_reveals_the_active_story() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut failures = Vec::new();
        for paged in [false, true] {
            let text = "alpha beta ".repeat(20);
            let mut document = RichDocModel::new();
            document.insert_text(DocCaret::start(), "unrelated body");
            document.insert_table_block(DocCaret::start(), 1, 1);
            assert!(document.set_table_cell(
                1,
                openapp_model::CellAddr::new(0, 0),
                openapp_text::StyledParagraphCell::with_text(
                    text.clone(),
                    openapp_text::RichStyle::plain()
                )
            ));
            assert!(document.set_page_setup(
                openapp_text::PageSetup::default()
                    .with_page_width(300.0)
                    .with_page_height(350.0)
                    .with_margin_left(20.0)
                    .with_margin_right(20.0)
                    .with_margin_top(20.0)
                    .with_margin_bottom(20.0)
            ));
            let model = SharedRichDocModel::new(document);
            let mut area = rich_doc_area_shared(model.clone()).font_size(16.0);
            if paged {
                area = area.paged(true).page_zoom(2.0);
            }
            let controller = area.controller().clone();
            let handle = area.handle();
            let viewport = if paged {
                Size {
                    width: 700.0,
                    height: 180.0,
                }
            } else {
                Size {
                    width: 240.0,
                    height: 100.0,
                }
            };
            let mut h = openapp_widgets_testkit::MountSpec::new(viewport)
                .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
            let rect = {
                let runtime = h.app().runtime(WindowId::MAIN).unwrap();
                let arena = runtime.arena();
                let area = (arena.get(root).unwrap() as &dyn Any)
                    .downcast_ref::<RichDocArea>()
                    .unwrap();
                area.table_cell_rect_for_test(1, 0, 0)
                    .expect("canonical cell slot")
            };
            let zoom = if paged { 2.0 } else { 1.0 };
            let press = Point::new(rect.origin.x + 12.0 * zoom, rect.origin.y + 12.0 * zoom);
            assert!(press.y < viewport.height, "actual visible first cell line");
            assert!(
                rect.origin.y + rect.size.height > viewport.height,
                "cell end is genuinely below the viewport"
            );
            if paged {
                assert!(
                    rect.size.height < 310.0 * zoom,
                    "table fits one page; this witness adds no pagination requirement"
                );
            }
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick_until_idle();
            let active = Some((
                handle.block_id_for_test(1),
                openapp_model::CellAddr::new(0, 0),
            ));
            assert_eq!(handle.active_cell(), active);
            let before = (
                controller.offset_signal().peek(),
                controller.scroll_activity_signal().peek(),
                handle.caret(),
                model.borrow_untracked().version(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::End,
                    modifiers: Modifiers::SHIFT,
                    repeat: false,
                }
                .build(),
            );
            h.tick_until_idle();
            let selection = {
                let runtime = h.app().runtime(WindowId::MAIN).unwrap();
                let arena = runtime.arena();
                let area = (arena.get(root).unwrap() as &dyn Any)
                    .downcast_ref::<RichDocArea>()
                    .unwrap();
                area.cell_text_selection_for_test()
            };
            let (anchor, focus) = selection
                .expect("S4 precondition: native Shift-End really extends the cell selection");
            assert_eq!(focus, text.len());
            assert!(anchor < focus);
            assert_eq!(handle.active_cell(), active);
            assert_eq!(handle.caret(), before.2);
            assert_eq!(
                model.borrow_untracked().version(),
                before.3,
                "movement never changes either story"
            );
            if controller.offset_signal().peek().y <= before.0.y {
                failures.push(format!(
                    "paged={paged}: active cell endpoint was not revealed; offset {:?}",
                    controller.offset_signal().peek()
                ));
            }
            if controller.scroll_activity_signal().peek() <= before.1 {
                failures.push(format!(
                    "paged={paged}: actual endpoint reveal did not publish scroll activity"
                ));
            }
            openapp_widgets_testkit::dump(
                &mut h,
                &format!("rda-wave-c-native-cell-reveal-{paged}"),
            )
            .expect("actual revealed cell selection");
        }
        assert!(
            failures.is_empty(),
            "active cell endpoint follow failed:\n{}",
            failures.join("\n")
        );
    });
}
