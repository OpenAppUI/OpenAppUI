//! Mounted native controls for the document editor.
use super::*;
#[cfg(feature = "pdf")]
use openapp_paint::pdf::{PdfMetadata, PdfOptions};
#[cfg(feature = "pdf")]
use openapp_style::{ComputedStyle, Theme};
use openapp_text::DocAddress;
use openapp_text::{
    DocBlockInsert, DocBlockPlacement, DocCharacterScope, RunEdit, SharedRichDocModel,
};
use openapp_widget::FindOptions;
fn insertion(handle: &RichDocAreaHandle, kind: usize) -> Option<BlockId> {
    match kind {
        0 => handle.insert_rule(),
        1 => handle.insert_page_break(),
        2 => handle.insert_column_break(),
        3 => handle.insert_table(1, 1),
        _ => handle.insert_embed(Rc::new(9_u32)),
    }
}
#[test]
fn g261_legacy_insertions_enforce_edit_gate_and_preserve_following_pending_input() {
    openapp_widgets_testkit::on_main(|| {
        for kind in 0..5 {
            let source = SharedRichDocModel::new(RichDocModel::new());
            let editor = rich_doc_area_shared(source.clone()).read_only(true);
            let handle = editor.handle();
            let state = handle.edit_state();
            let checkpoint = handle.history_checkpoint();
            let revision = source.revision();
            assert!(insertion(&handle, kind).is_none());
            assert_eq!(source.revision(), revision);
            assert_eq!(handle.edit_state(), state);
            assert_eq!(handle.history_checkpoint(), checkpoint);
            let disabled = rich_doc_area_shared(source.clone()).disabled(true);
            let disabled_handle = disabled.handle();
            let disabled_checkpoint = disabled_handle.history_checkpoint();
            assert!(insertion(&disabled_handle, kind).is_none());
            assert_eq!(source.revision(), revision);
            assert_eq!(disabled_handle.history_checkpoint(), disabled_checkpoint);
            let editor = rich_doc_area_shared(source.clone());
            let handle = editor.handle();
            handle
                .edit_characters(source.revision(), RunEdit::FontSize(Some(32.0)))
                .unwrap();
            handle
                .edit_characters(
                    source.revision(),
                    RunEdit::absolute_flag(RunFormat::Underline, true),
                )
                .unwrap();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 500.0,
                height: 300.0,
            })
            .install(openapp_widget::WidgetApp::new_once(move || {
                openapp_widget::WidgetApp::root(editor)
            }));
            h.tick_until_idle();
            assert!(insertion(&handle, kind).is_some());
            h.tick_until_idle();
            let q = handle.run_format().unwrap();
            let style = q.insertion_style().unwrap();
            assert_eq!(style.font_size, Some(32.0));
            assert!(style.underline);
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(source.borrow_untracked().block_count(), 1);
            assert!(handle.redo());
            h.tick_until_idle();
            assert!(source.borrow_untracked().block_count() >= 2);
        }
    });
}
#[test]
fn g261_caret_block_plan_and_g262_object_command_use_one_native_undo_and_stale_guards() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "headtail");
        let source = SharedRichDocModel::new(raw);
        let editor = rich_doc_area_shared(source.clone());
        let handle = editor.handle();
        handle.select(
            DocCaret {
                block: 0,
                pos: BytePos(4),
            }..DocCaret {
                block: 0,
                pos: BytePos(4),
            },
        );
        let before = handle.edit_state();
        let revision = source.revision();
        assert!(handle
            .insert_block(
                revision - 1,
                DocBlockPlacement::AtSelection,
                DocBlockInsert::Rule
            )
            .is_err());
        handle
            .insert_block(
                revision,
                DocBlockPlacement::AtSelection,
                DocBlockInsert::Rule,
            )
            .unwrap();
        assert_eq!(
            source.borrow_untracked().paragraph(2).text().as_str(),
            "tail"
        );
        assert!(handle.undo());
        assert_eq!(handle.edit_state(), before);
        assert_eq!(source.borrow_untracked().full_text(), "headtail");
        let id = handle
            .insert_object_command(source.revision(), Rc::new(8_u32))
            .unwrap()
            .value;
        handle.select(
            DocCaret {
                block: 0,
                pos: BytePos(4),
            }..DocCaret {
                block: 0,
                pos: BytePos(7),
            },
        );
        let before = handle.edit_state();
        let q = handle
            .run_format_in(DocCharacterScope::TextAndOrdinaryObjects)
            .unwrap();
        assert_eq!(q.styles().len(), 1);
        assert!(
            handle
                .edit_characters_in(
                    source.revision(),
                    RunEdit::FontSize(Some(32.0)),
                    DocCharacterScope::TextAndOrdinaryObjects
                )
                .unwrap()
                .changed
        );
        assert_eq!(
            handle
                .run_format_in(DocCharacterScope::TextAndOrdinaryObjects)
                .unwrap()
                .styles()[0]
                .font_size,
            Some(32.0)
        );
        assert_eq!(handle.edit_state(), before);
        assert!(handle.undo());
        assert_eq!(
            source
                .borrow_untracked()
                .paragraph(0)
                .text()
                .objects()
                .next()
                .unwrap()
                .0,
            id
        );
    });
}

#[test]
fn g261_visible_native_composition_refuses_without_source_session_history_or_pending_loss() {
    openapp_widgets_testkit::on_main(|| {
        let source = SharedRichDocModel::new(RichDocModel::new());
        let editor = rich_doc_area_shared(source.clone());
        let handle = editor.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(editor)
        }));
        h.tick_until_idle();
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        handle
            .edit_characters(source.revision(), RunEdit::FontSize(Some(32.0)))
            .unwrap();
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((2, 2)),
        });
        h.tick_until_idle();
        let revision = source.revision();
        let state = handle.edit_state();
        let history = handle.history_checkpoint();
        let pending = handle.pending_format.borrow().clone();
        for kind in 0..5 {
            assert!(insertion(&handle, kind).is_none());
        }
        assert_eq!(source.revision(), revision);
        assert_eq!(source.borrow_untracked().full_text(), "");
        assert_eq!(handle.edit_state(), state);
        assert_eq!(handle.history_checkpoint(), history);
        assert!(*handle.pending_format.borrow() == pending);
        assert!(handle.preedit.is_active());
    });
}

fn native_combined_find(text: &str, pattern: &str, expected: usize, name: &str) {
    use openapp_widget::{Accessible, FindOptions, FindScope, Sizable, WidgetApp};
    openapp_text::install_default_text_model_registry_factory();
    let mut raw = RichDocModel::new();
    raw.insert_text(DocCaret::start(), text);
    let source = SharedRichDocModel::new(raw);
    let editor = rich_doc_area_shared(source.clone())
        .accessibility_label("Native Find document")
        .fill();
    let handle = editor.handle();
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height: 450.0,
    })
    .install(
        WidgetApp::new_once(move || WidgetApp::root(editor)).with_find_bar(crate::find_bar_surface),
    );
    h.tick_until_idle();
    assert!(h.ax_focus("Native Find document"));
    let _ = h.click_at(openapp_geo::Point::new(28.0, 28.0));
    h.tick_until_idle();
    let before = handle.edit_state();
    let checkpoint = handle.history_checkpoint();
    let window = h.window_id();
    let controller = openapp_platform::FindBarController::for_window(window);
    controller.set_scope(FindScope::FocusedTarget);
    controller.set_options(
        FindOptions::default()
            .with_case_sensitive(true)
            .with_whole_word(true)
            .with_regex(true),
    );
    controller.show_find();
    let _ = h.mouse_move(openapp_geo::Point::new(5.0, 5.0));
    h.tick_until_idle();
    h.app_mut()
        .runtime_mut(window)
        .unwrap()
        .find_bar_view()
        .unwrap()
        .set_search_query(pattern);
    h.tick_until_idle();
    let actual = h
        .app_mut()
        .runtime_mut(window)
        .unwrap()
        .find_bar_view()
        .unwrap()
        .match_count_for_test();
    assert_eq!(actual, expected);
    assert_eq!(source.borrow_untracked().full_text(), text);
    assert_eq!(handle.edit_state(), before);
    assert_eq!(handle.history_checkpoint(), checkpoint);
    openapp_widgets_testkit::dump(&mut h, name).unwrap();
}
#[test]
fn g266_regex_whole_word_composes_for_ascii_in_the_native_window() {
    openapp_widgets_testkit::on_main(|| {
        native_combined_find("cat Cat catalog CAT cat", "c.t", 2, "g266-ascii")
    });
}
#[test]
fn g266_regex_whole_word_composes_for_unicode_in_the_native_window() {
    openapp_widgets_testkit::on_main(|| {
        native_combined_find("Über über übersee", "über", 1, "g266-unicode")
    });
}
#[test]
fn g268_native_find_replacement_preserves_original_character_source_in_all_stories() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{
            Affinity, DocAddress, DocSelection, DocTextEdit, PageRegionBinding, PageRegionRole,
            RegionParagraphContent,
        };
        use openapp_widget::{Accessible, FindScope, Sizable, WidgetApp};
        for story in 0..4 {
            openapp_text::install_default_text_model_registry_factory();
            let mut raw = RichDocModel::new();
            raw.insert_text(
                DocCaret::start(),
                if story == 0 { "lynx" } else { "parked body" },
            );
            let at = match story {
                0 => DocAddress::Document {
                    block: raw.block(0).id(),
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                },
                1 => {
                    let table = raw.push_table(1, 1);
                    let t = raw
                        .blocks()
                        .find_map(openapp_text::DocBlock::as_table)
                        .unwrap();
                    DocAddress::Cell {
                        table,
                        row: t.row_id(0).unwrap(),
                        col: t.col_id(0).unwrap(),
                        pos: BytePos(0),
                        affinity: Affinity::Downstream,
                    }
                }
                _ => {
                    let region = raw
                        .create_region(vec![RegionParagraphContent::default()])
                        .unwrap();
                    let block = raw.region(region).unwrap().paragraphs()[0].id();
                    raw.set_page_region(
                        if story == 2 {
                            PageRegionRole::Header
                        } else {
                            PageRegionRole::Footer
                        },
                        Some(PageRegionBinding::new(region)),
                    )
                    .unwrap();
                    DocAddress::Region {
                        region,
                        block,
                        pos: BytePos(0),
                        affinity: Affinity::Downstream,
                    }
                }
            };
            let end = if story == 0 {
                let mut end = at;
                if let DocAddress::Document { pos, .. } = &mut end {
                    *pos = BytePos(4);
                }
                end
            } else {
                raw.edit_text(DocSelection::new(at), DocTextEdit::Insert("lynx"))
                    .unwrap()
                    .caret
            };
            let selected = DocSelection::new(end).with_anchor(Some(at));
            for edit in [
                RunEdit::FontSize(Some(17.5 * 96.0 / 72.0)),
                RunEdit::absolute_flag(RunFormat::Bold, true),
                RunEdit::absolute_flag(RunFormat::Italic, true),
                RunEdit::Color(Some(Color::rgb(0, 100, 40))),
            ] {
                raw.edit_runs(selected, edit).unwrap();
            }
            let original = raw.format_at(at).unwrap().style().clone();
            let source = SharedRichDocModel::new(raw);
            let editor = rich_doc_area_shared(source.clone())
                .accessibility_label("Native replacement document")
                .fill();
            let handle = editor.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 800.0,
                height: 550.0,
            })
            .install(
                WidgetApp::new_once(move || WidgetApp::root(editor))
                    .with_find_bar(crate::find_bar_surface),
            );
            h.tick_until_idle();
            assert!(h.ax_focus("Native replacement document"));
            let _ = h.click_at(openapp_geo::Point::new(28.0, 28.0));
            h.tick_until_idle();
            let window = h.window_id();
            let controller = openapp_platform::FindBarController::for_window(window);
            controller.set_scope(FindScope::FocusedTarget);
            controller.show_replace();
            let _ = h.mouse_move(openapp_geo::Point::new(5.0, 5.0));
            h.tick_until_idle();
            let count = h
                .app_mut()
                .runtime_mut(window)
                .unwrap()
                .find_bar_view()
                .unwrap()
                .replace_all("lynx", "ibis");
            h.tick_until_idle();
            assert_eq!(count, 1);
            assert!(source
                .borrow_untracked()
                .search_segments()
                .iter()
                .any(|segment| segment.text() == "ibis"));
            assert_eq!(
                source.borrow_untracked().format_at(at).unwrap().style(),
                &original
            );
            assert!(handle.undo());
            h.tick_until_idle();
            assert!(source
                .borrow_untracked()
                .search_segments()
                .iter()
                .any(|segment| segment.text() == "lynx"));
            assert_eq!(
                source.borrow_untracked().format_at(at).unwrap().style(),
                &original
            );
            assert!(handle.redo());
            h.tick_until_idle();
            assert_eq!(
                source.borrow_untracked().format_at(at).unwrap().style(),
                &original
            );
            openapp_widgets_testkit::dump(&mut h, &format!("g268-original-story-{story}")).unwrap();
        }
    });
}

#[test]
fn g267_native_validation_facade_and_accessible_error_retire_with_the_query_owner() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::FindQueryStatus as Status;
        use openapp_widget::{Accessible, FindOptions, FindScope, Sizable, WidgetApp};
        openapp_text::install_default_text_model_registry_factory();
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "cat");
        let source = SharedRichDocModel::new(raw);
        let editor = rich_doc_area_shared(source.clone())
            .accessibility_label("Native validation source")
            .fill();
        let handle = editor.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 800.0,
            height: 500.0,
        })
        .install(
            WidgetApp::new_once(move || WidgetApp::root(editor))
                .with_find_bar(crate::find_bar_surface),
        );
        h.tick_until_idle();
        assert!(h.ax_focus("Native validation source"));
        let _ = h.click_at(openapp_geo::Point::new(28.0, 28.0));
        h.tick_until_idle();
        let state = handle.edit_state();
        let history = handle.history_checkpoint();
        let window = h.window_id();
        let controller = openapp_platform::FindBarController::for_window(window);
        let status = controller.query_status_signal();
        controller.set_scope(FindScope::FocusedTarget);
        controller.set_options(FindOptions::default().with_regex(true));
        controller.show_replace();
        let _ = h.mouse_move(openapp_geo::Point::new(5.0, 5.0));
        h.tick_until_idle();
        h.app_mut()
            .runtime_mut(window)
            .unwrap()
            .find_bar_view()
            .unwrap()
            .set_search_query("a(");
        h.tick_until_idle();
        assert!(matches!(status.peek(), Status::Incomplete { .. }));
        let field = h
            .app_mut()
            .runtime_mut(window)
            .unwrap()
            .find_bar_view()
            .unwrap()
            .search_field_id_for_test()
            .unwrap();
        assert!(h
            .app()
            .runtime(window)
            .unwrap()
            .arena()
            .accessibility_error_message_of(field)
            .is_some());
        assert_eq!(
            h.app_mut()
                .runtime_mut(window)
                .unwrap()
                .find_bar_view()
                .unwrap()
                .current_search_query(),
            "a("
        );
        assert_eq!(
            h.app_mut()
                .runtime_mut(window)
                .unwrap()
                .find_bar_view()
                .unwrap()
                .replace_all("a(", "changed"),
            0
        );
        h.tick_until_idle();
        assert_eq!(source.borrow_untracked().full_text(), "cat");
        assert_eq!(handle.edit_state(), state);
        assert_eq!(handle.history_checkpoint(), history);
        openapp_widgets_testkit::dump(&mut h, "g267-incomplete-native-pattern").unwrap();
        h.app_mut()
            .runtime_mut(window)
            .unwrap()
            .find_bar_view()
            .unwrap()
            .set_search_query("z");
        h.tick_until_idle();
        assert_eq!(status.peek(), Status::Ready);
        assert!(h
            .app()
            .runtime(window)
            .unwrap()
            .arena()
            .accessibility_error_message_of(field)
            .is_none());
        assert_eq!(
            h.app_mut()
                .runtime_mut(window)
                .unwrap()
                .find_bar_view()
                .unwrap()
                .match_count_for_test(),
            0
        );
        h.app_mut()
            .runtime_mut(window)
            .unwrap()
            .find_bar_view()
            .unwrap()
            .set_search_query("\\b");
        h.tick_until_idle();
        assert_eq!(status.peek(), Status::Ready);
        assert_eq!(
            h.app_mut()
                .runtime_mut(window)
                .unwrap()
                .find_bar_view()
                .unwrap()
                .match_count_for_test(),
            0
        );
        controller.hide();
        let _ = h.mouse_move(openapp_geo::Point::new(5.0, 5.0));
        h.tick_until_idle();
        assert_eq!(status.peek(), Status::Unavailable);
        drop(h);
        assert_eq!(status.peek(), Status::Unavailable);
    });
}
#[cfg(feature = "pdf")]
#[derive(Clone)]
struct IntrinsicEmbed {
    size: Size,
    paints: Rc<RefCell<Vec<(bool, Size)>>>,
    measures: Rc<RefCell<Vec<f32>>>,
}
#[cfg(feature = "pdf")]
impl openapp_text::TypedDocEmbedRenderer<u32> for IntrinsicEmbed {
    fn measure(&self, _: &u32, _: f32) -> f32 {
        999.0
    }
    fn intrinsic_size(&self, _: &u32, width: f32) -> Option<Size> {
        self.measures.borrow_mut().push(width);
        Some(self.size)
    }
    fn paint(&self, _: &u32, ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>, bounds: Rect<Local>) {
        self.paints.borrow_mut().push((
            ctx.target == openapp_widget::PaintTarget::Print,
            bounds.size,
        ));
        ctx.painter
            .fill_rect(bounds, &openapp_paint::Paint::Solid(Color::rgb(0, 140, 70)));
    }
}
#[cfg(feature = "pdf")]
#[test]
fn g265_measured_intrinsic_box_is_shared_by_native_paint_geometry_placement_and_frozen_pdf() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::{Sizable, WidgetApp};
        for paged in [false, true] {
            let mut raw = RichDocModel::new();
            let block = raw.push_embed(Rc::new(1_u32));
            assert!(raw.set_page_setup(
                PageSetup::default()
                    .with_page_width(320.0)
                    .with_page_height(220.0)
                    .with_margin_left(20.0)
                    .with_margin_right(20.0)
                    .with_margin_top(20.0)
                    .with_margin_bottom(20.0)
            ));
            let source = SharedRichDocModel::new(raw);
            let paints = Rc::new(RefCell::new(Vec::new()));
            let measures = Rc::new(RefCell::new(Vec::new()));
            let provider = IntrinsicEmbed {
                size: Size {
                    width: 120.0,
                    height: 60.0,
                },
                paints: paints.clone(),
                measures: measures.clone(),
            };
            let editor = rich_doc_area_shared(source.clone())
                .embed_renderer_for::<u32>(provider.clone())
                .paged(paged)
                .fill();
            let handle = editor.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 650.0,
                height: 420.0,
            })
            .install(WidgetApp::new_once(move || WidgetApp::root(editor)));
            h.tick_until_idle();
            let before = handle.embed_geometry(block).unwrap();
            assert_eq!(before.block(), block);
            assert_eq!(before.rect().size.width, 120.0 * before.zoom());
            assert_eq!(before.rect().size.height, 60.0 * before.zoom());
            let state = handle.edit_state();
            handle
                .set_embed_placement(
                    source.revision(),
                    block,
                    openapp_text::DocEmbedPlacement::Relative(openapp_geo::Alignment::EndTop),
                )
                .unwrap();
            h.tick_until_idle();
            let after = handle.embed_geometry(block).unwrap();
            assert_eq!(after.rect().size, before.rect().size);
            assert!(
                (after.rect().origin.x
                    - before.rect().origin.x
                    - (after.wrap_width() - 120.0) * after.zoom())
                .abs()
                    < 0.01
            );
            assert_eq!(handle.edit_state(), state);
            assert_eq!(
                source
                    .borrow_untracked()
                    .blocks()
                    .find(|entry| entry.id() == block)
                    .unwrap()
                    .as_embed()
                    .unwrap()
                    .sizing(),
                openapp_text::DocEmbedSizing::Measured
            );
            let mut registry = openapp_text::EmbedRendererRegistry::new();
            registry.insert::<u32>(provider);
            let style = RichDocPdfStyle {
                page_numbers: None,
                text: TextStyle::plain(12.0, Color::rgb(0, 0, 0)),
                computed: ComputedStyle::root_default(),
                theme: Theme::light(),
                direction: openapp_geo::LayoutDirection::Ltr,
                field_labels: Default::default(),
                block_gap: 8.0,
                table_rule: openapp_widget::HairlineStyle::new(),
            };
            let pdf =
                RichDocPdfSnapshot::prepare(&source.borrow_untracked(), style, &registry, None)
                    .unwrap()
                    .to_bytes(
                        &PdfMetadata::default(),
                        PdfOptions::default(),
                        PdfFontPolicy::RejectUnresolved,
                    )
                    .unwrap();
            if let Some(dir) = std::env::var_os("OPENAPP_DUMP_DIR") {
                let dir = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join(format!("g265-intrinsic-paged-{paged}.pdf")), &pdf)
                    .unwrap();
            }
            assert!(paints.borrow().iter().any(|(print, _)| *print));
            assert!(paints.borrow().iter().any(|(print, _)| !*print));
            assert!(paints.borrow().iter().all(|(_, size)| *size
                == Size {
                    width: 120.0,
                    height: 60.0
                }));
            assert!(measures.borrow().contains(&280.0));
            openapp_widgets_testkit::dump(&mut h, &format!("g265-intrinsic-paged-{paged}"))
                .unwrap();
        }
    });
}

#[test]
fn g268_pending_choice_uses_native_anchor_translation_and_refusal_is_exact() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "cat tail");
        let source = SharedRichDocModel::new(raw);
        let editor = rich_doc_area_shared(source.clone());
        let handle = editor.handle();
        handle.select(DocCaret::start()..DocCaret::start());
        handle
            .edit_characters(source.revision(), RunEdit::FontSize(Some(31.0)))
            .unwrap();
        let matches = editor.addressed_matches("cat", FindOptions::default());
        assert_eq!(matches.len(), 1);
        let target = matches[0].data_ref::<DocFindMatch>().unwrap();
        assert!(editor.addressed_replace(target, "lynx"));
        let pending = editor.pending_format.borrow();
        let (at, _) = pending.as_ref().expect("native pending choice retained");
        assert!(matches!(
            at,
            DocAddress::Document {
                pos: BytePos(4),
                ..
            }
        ));
        drop(pending);
        let before = source.revision();
        let history = handle.history_checkpoint();
        assert!(!editor.addressed_replace(target, "again"));
        assert_eq!(source.revision(), before);
        assert_eq!(handle.history_checkpoint(), history);
        assert!(editor.pending_format.borrow().is_some());
    });
}
