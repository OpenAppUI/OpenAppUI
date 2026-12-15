//! RDA-0: mounted before/after frames and operation streams for a mechanical move.
#![forbid(unsafe_code)]
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App as _, Key, Modifiers, MouseButton, WindowId};
use openapp_style::{platform_bridge::force_system_theme_for_test, Theme};
use openapp_text::{DocCaret, RichDocModel, RichStyle, RunFormat};
use openapp_widget::{Styled as _, Widget, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[test]
fn mounted_rda0_reference_frames_and_operations() {
    let output = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT").map(std::path::PathBuf::from);
    if let Some(path) = &output {
        std::fs::create_dir_all(path).unwrap();
    }
    for dark in [false, true] {
        for rtl in [false, true] {
            for paged in [false, true] {
                let _theme =
                    force_system_theme_for_test(if dark { Theme::dark() } else { Theme::light() });
                let mut m = RichDocModel::new();
                m.push_paragraph("Rich document: Grüße — مرحبا", RichStyle::plain());
                m.push_paragraph(&"Wrapping text and geometry remain identical across the mechanical module split. ".repeat(4), RichStyle::plain());
                m.push_rule();
                m.insert_table_block(DocCaret::start(), 2, 2);
                let model = openapp_text::SharedRichDocModel::new(m);
                let area = rich_doc_area_shared(model.clone())
                    .paged(paged)
                    .font_size(16.0);
                let handle = area.handle();
                let mut app = WidgetApp::new_once(move || WidgetApp::root(area));
                app.window_created(
                    WindowId::MAIN,
                    &openapp_platform::WindowConfig::default(),
                    &openapp_platform::window::empty_window_handle_for_test_support(WindowId::MAIN),
                );
                let mut h: HeadlessHarness<WidgetApp> =
                    openapp_widgets_testkit::MountSpec::new(Size {
                        width: 720.0,
                        height: 560.0,
                    })
                    .unpainted()
                    .install(app);
                h.app_mut().set_layout_direction(
                    WindowId::MAIN,
                    if rtl {
                        openapp_geo::LayoutDirection::Rtl
                    } else {
                        openapp_geo::LayoutDirection::Ltr
                    },
                );
                for _ in 0..3 {
                    h.tick();
                }
                let key = format!(
                    "{}-{}-{}",
                    if dark { "dark" } else { "light" },
                    if rtl { "rtl" } else { "ltr" },
                    if paged { "paged" } else { "continuous" }
                );
                for state in ["initial", "formatted", "cell", "ime"] {
                    if state == "formatted" {
                        handle.select(
                            DocCaret {
                                block: 2,
                                pos: openapp_text::BytePos(0),
                            }..DocCaret {
                                block: 2,
                                pos: openapp_text::BytePos(4),
                            },
                        );
                        handle.toggle_format(RunFormat::Bold);
                    }
                    if state == "cell" {
                        let pos = {
                            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
                            let root = runtime.root().unwrap();
                            let arena = runtime.arena();
                            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                                .downcast_ref::<RichDocArea>()
                                .unwrap();
                            let rect = area
                                .table_cell_rect_for_test(1, 0, 0)
                                .expect("visible first table cell");
                            let pos = if paged {
                                let fragment = area.paged_block_fragments_for_test(1)[0];
                                Point::new(
                                    fragment.paint_origin.x
                                        + rect.size.width * if rtl { 1.5 } else { 0.5 },
                                    fragment.clip_top_window + rect.size.height / 2.0,
                                )
                            } else {
                                Point::new(
                                    rect.origin.x + rect.size.width / 2.0,
                                    rect.origin.y + rect.size.height / 2.0,
                                )
                            };
                            assert_eq!(
                                area.cell_addr_at_point_for_test(
                                    1,
                                    openapp_geo::space::Point::new(pos.x, pos.y)
                                ),
                                Some(openapp_model::CellAddr { row: 0, col: 0 }),
                                "capture click is in the actual first cell"
                            );
                            pos
                        };
                        h.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos,
                                button: MouseButton::Left,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                            }
                            .build(),
                        );
                        h.dispatch_event(
                            &openapp_platform::input_recipe::MouseUp {
                                pos,
                                button: MouseButton::Left,
                                modifiers: Modifiers::default(),
                            }
                            .build(),
                        );
                        h.tick();
                        assert_eq!(
                            handle.active_cell(),
                            Some((
                                handle.block_id_for_test(1),
                                openapp_model::CellAddr { row: 0, col: 0 }
                            ))
                        );
                        h.dispatch_event(
                            &openapp_platform::input_recipe::TextInput {
                                text: "Cell text".into(),
                            }
                            .build(),
                        );
                    }
                    if state == "ime" {
                        h.dispatch_event(
                            &openapp_platform::input_recipe::KeyDown {
                                key: Key::Escape,
                                modifiers: Modifiers::default(),
                                repeat: false,
                            }
                            .build(),
                        );
                        handle.commit_cell_edit();
                        handle.set_caret(DocCaret {
                            block: 2,
                            pos: openapp_text::BytePos(0),
                        });
                        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                            preedit: "préedit".into(),
                            cursor: Some((0, 8)),
                        });
                    }
                    for _ in 0..3 {
                        h.tick();
                    }
                    let ax = {
                        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
                        let root = runtime.root().unwrap();
                        let arena = runtime.arena();
                        let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                            .downcast_ref::<RichDocArea>()
                            .unwrap();
                        format!("{:?}", area.accessibility_text())
                    };
                    let (width, height) = h.physical_size();
                    let bytes = h.framebuffer_rgba();
                    assert_eq!(bytes.len(), (width * height * 4) as usize);
                    assert!(
                        bytes.chunks_exact(4).any(|px| px != &bytes[..4]),
                        "nonuniform mounted frame"
                    );
                    if let Some(output) = &output {
                        let stem = format!("{key}-{state}");
                        std::fs::write(output.join(format!("{stem}.rgba")), bytes).unwrap();
                        openapp_widgets_testkit::dump::dump_with_traces(
                            &mut h,
                            &output.join(&stem),
                            None,
                        )
                        .expect("reference dump");
                        std::fs::write(output.join(format!("{stem}.txt")), format!("size={width}x{height}\ntext={:?}\ncaret={:?}\nselection={:?}\nformat={:?}\nactive_cell={:?}\npages={:?}\nax={ax}\n", model.borrow_untracked().full_text(), handle.caret(), handle.selection(), handle.caret_format(), handle.active_cell(), handle.page_count())).unwrap();
                    }
                }
            }
        }
    }
}
