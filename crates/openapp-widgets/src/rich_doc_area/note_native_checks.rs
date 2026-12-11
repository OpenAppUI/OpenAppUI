//! Native original-note editing, current input and detached vector output.
use super::*;
use openapp_text::{
    Affinity, DocAddress, DocNoteKind, DocNoteSource, DocSelection, DocStoryRetirement,
    RegionParagraphContent, StyledString,
};
use openapp_widget::{Accessible as _, Sizable as _, Styled as _, WidgetApp};
fn content(text: &str) -> Vec<RegionParagraphContent> {
    vec![RegionParagraphContent::default()
        .with_text(StyledString::with_text(text, RichStyle::plain()))]
}
fn setup() -> openapp_text::PageSetup {
    openapp_text::PageSetup::default()
        .with_page_width(340.0)
        .with_page_height(220.0)
        .with_margin_top(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_margin_right(20.0)
}
fn body(model: &RichDocModel, byte: usize) -> DocSelection {
    DocSelection::new(DocAddress::Document {
        block: model.paragraph(0).id(),
        pos: BytePos(byte),
        affinity: Affinity::Downstream,
    })
}
fn note_text(model: &RichDocModel, source: &DocNoteSource) -> String {
    model
        .note_paragraphs(source)
        .unwrap()
        .iter()
        .map(|p| p.text().as_str())
        .collect::<Vec<_>>()
        .join("\n")
}
#[test]
fn g259_closed_note_commands_share_pending_style_atomicity_and_single_history() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "original body");
        let shared = openapp_text::SharedRichDocModel::new(model);
        let handle = rich_doc_area_shared(shared.clone()).handle();
        handle
            .edit_characters(
                shared.revision(),
                openapp_text::RunEdit::absolute_flag(RunFormat::Bold, true),
            )
            .unwrap();
        let at = handle.edit_state().selection.caret;
        let source = handle
            .insert_note(
                shared.revision(),
                DocNoteKind::Footnote,
                content("original note"),
            )
            .unwrap()
            .value;
        {
            let model = shared.borrow_untracked();
            let reference = model.note_reference(&source).unwrap();
            assert_eq!(reference, at);
            assert!(
                model.paragraph(0).text().style_at(BytePos(0)).bold,
                "the inserted semantic reference receives native pending style"
            );
            assert!(
                !model
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(OBJECT_REPLACEMENT.len_utf8()))
                    .bold,
                "following body source keeps its own style"
            );
        }
        let committed = handle.edit_state();
        assert_eq!(
            note_text(&shared.borrow_untracked(), &source),
            "original note"
        );
        assert_eq!(handle.history.borrow().undo_len(), 1);
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().full_text(), "original body");
        assert!(shared.borrow_untracked().note_sources().is_empty());
        assert!(handle.redo());
        assert_eq!(handle.edit_state(), committed);
        assert!(shared.borrow_untracked().owns_note_source(&source));
        handle
            .edit_characters(
                shared.revision(),
                openapp_text::RunEdit::absolute_flag(RunFormat::Italic, true),
            )
            .unwrap();
        let pending = handle.pending_format.borrow().clone();
        let state = handle.edit_state();
        let mut policy = shared.borrow_untracked().note_policy();
        policy.footnotes.start = 4;
        handle.set_note_policy(shared.revision(), policy).unwrap();
        assert_eq!(handle.edit_state(), state);
        assert!(*handle.pending_format.borrow() == pending);
        let history = handle.history_checkpoint();
        assert!(
            !handle
                .set_note_policy(shared.revision(), policy)
                .unwrap()
                .changed
        );
        assert_eq!(handle.history_checkpoint(), history);
        let revision = shared.revision();
        assert!(handle
            .insert_note(revision - 1, DocNoteKind::Endnote, content("stale"))
            .is_err());
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().note_sources().len(), 1);
        handle
            .remove_note(revision, &source, DocStoryRetirement::RefuseActive)
            .unwrap();
        assert!(shared.borrow_untracked().note_sources().is_empty());
        assert_eq!(shared.borrow_untracked().full_text(), "original body");
        assert!(handle.undo());
        assert!(shared.borrow_untracked().owns_note_source(&source));
    });
}
#[cfg(feature = "skia")]
#[test]
fn g259_mounted_original_note_and_continuation_accept_native_ime_hit_and_history() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "body remains original");
        assert!(model.set_page_setup(setup()));
        let at = body(&model, 5);
        let original = (0..35)
            .map(|i| format!("original note line {i:02}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (_, source) = model
            .insert_note(at, DocNoteKind::Footnote, content(&original))
            .unwrap();
        let tail = match model.note_start(&source).unwrap() {
            DocAddress::Region { region, block, .. } => DocAddress::Region {
                region,
                block,
                pos: BytePos(original.len()),
                affinity: Affinity::Upstream,
            },
            _ => unreachable!(),
        };
        let bookmark = model.create_bookmark("original note tail", tail).unwrap();
        let body_before = model.full_text();
        let shared = openapp_text::SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(shared.clone())
            .paged(true)
            .font_size(14.0)
            .accessibility_label("Native note source")
            .width(520.0)
            .height(320.0);
        let handle = area.handle();
        let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        harness.tick_until_idle();
        handle.go_to_note(&source).unwrap();
        harness.tick_until_idle();
        openapp_widgets_testkit::drive::focus(&mut harness, handle.widget_id().unwrap());
        harness.tick_until_idle();
        assert_eq!(
            handle
                .edit_state()
                .region_occurrence
                .unwrap()
                .note_fragment()
                .unwrap()
                .0,
            source.id()
        );
        handle
            .edit_characters(
                shared.revision(),
                openapp_text::RunEdit::absolute_flag(RunFormat::Underline, true),
            )
            .unwrap();
        let before = handle.history.borrow().undo_len();
        harness.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((0, 2)),
        });
        harness.tick_until_idle();
        assert!(handle.preedit.is_active());
        assert_eq!(note_text(&shared.borrow_untracked(), &source), original);
        let publication = handle.current_preedit_read(handle.preedit_wrap_width(520.0));
        assert!(matches!(
            publication,
            super::preedit_cache::PreeditPublication::Accepted { .. }
        ));
        if let super::preedit_cache::PreeditPublication::Accepted { prepared, .. } = &publication {
            let hint = handle.edit_state().region_occurrence.unwrap();
            let pages = handle.page_layout.borrow();
            let (_, fragment) = hint.note_fragment().unwrap();
            let note = &pages.pages()[hint.page].notes()[fragment];
            let window = &note.windows()[0];
            let original_entry = &note.entries()[0];
            let lines = super::region_geometry::note_current_lines(
                original_entry,
                window.first_line..window.first_line + window.line_count,
                prepared,
            )
            .unwrap();
            assert_eq!(
                lines.len(),
                window.line_count,
                "short same-line marked input must not repaint the next paper's original line"
            );
        }
        openapp_widgets_testkit::dump(&mut harness, "g259-native-note-preedit").unwrap();
        harness.commit("N");
        harness.tick_until_idle();
        assert_eq!(
            note_text(&shared.borrow_untracked(), &source),
            format!("N{original}")
        );
        assert_eq!(shared.borrow_untracked().full_text(), body_before);
        assert_eq!(handle.history.borrow().undo_len(), before + 1);
        assert!(
            shared.borrow_untracked().note_paragraphs(&source).unwrap()[0]
                .text()
                .style_at(BytePos(0))
                .underline
        );
        assert!(handle.undo());
        harness.tick_until_idle();
        assert_eq!(note_text(&shared.borrow_untracked(), &source), original);
        assert!(handle.redo());
        harness.tick_until_idle();
        handle.go_to_reference(bookmark).unwrap();
        harness.tick_until_idle();
        let state = handle.edit_state();
        assert!(
            state.region_occurrence.unwrap().page > 0,
            "original tail resolves to its actual continuation paper"
        );
        let bounds = handle.layout_bounds.get().unwrap();
        let (rect, hint) = handle
            .query_core()
            .region_caret_geometry(bounds, state.selection.caret, state.region_occurrence, None)
            .unwrap();
        assert_eq!(hint, state.region_occurrence.unwrap());
        let hit = handle
            .query_core()
            .region_hit(
                bounds,
                Point::new(rect.origin.x + 0.1, rect.origin.y + rect.size.height / 2.0),
                &super::preedit_cache::PreeditPublication::Committed,
                None,
            )
            .unwrap();
        assert_eq!(hit.1, hint);
        assert!(matches!(hit.0,DocAddress::Region{region,..}if region==source.region_id()));
        harness.dispatch_event(&UiEvent::ImeComposition {
            preedit: "tail".into(),
            cursor: Some((0, 4)),
        });
        harness.tick_until_idle();
        assert!(handle.preedit.is_active());
        openapp_widgets_testkit::dump(&mut harness, "g259-native-note-continuation-preedit")
            .unwrap();
        harness.commit("Z");
        harness.tick_until_idle();
        assert!(note_text(&shared.borrow_untracked(), &source).ends_with('Z'));
        assert_eq!(shared.borrow_untracked().full_text(), body_before);
        let tail_state = handle.edit_state();
        let bounds = handle.layout_bounds.get().unwrap();
        let (rect, _) = handle
            .query_core()
            .region_caret_geometry(
                bounds,
                tail_state.selection.caret,
                tail_state.region_occurrence,
                None,
            )
            .unwrap();
        let first_hint = {
            let pages = handle.page_layout.borrow();
            pages
                .pages()
                .iter()
                .enumerate()
                .flat_map(|(page, p)| p.story_occurrences(page))
                .find(|(id, _)| *id == source.region_id())
                .unwrap()
                .1
        };
        let drag = handle
            .query_core()
            .region_drag_hit(
                bounds,
                source.region_id(),
                first_hint,
                Point::new(rect.origin.x + 0.1, rect.origin.y + rect.size.height / 2.0),
                &super::preedit_cache::PreeditPublication::Committed,
                None,
            )
            .unwrap();
        assert!(
            matches!(drag,DocAddress::Region{region,pos,..}if region==source.region_id()&&pos.0==note_text(&shared.borrow_untracked(),&source).len()),
            "a drag follows the same original source into its later physical window"
        );
        handle.select_all();
        let state = handle.edit_state();
        let all = note_text(&shared.borrow_untracked(), &source);
        assert_eq!(
            handle.selected_text().map(|t| t.to_string()).as_deref(),
            Some(all.as_str())
        );
        let (rectangles, _) = handle
            .query_core()
            .region_selection_geometry(
                bounds,
                state.selection,
                state.region_occurrence,
                &super::preedit_cache::PreeditPublication::Committed,
                None,
            )
            .unwrap();
        let lines = {
            let pages = handle.page_layout.borrow();
            pages
                .pages()
                .iter()
                .flat_map(|p| p.notes())
                .filter(|note| note.source() == source)
                .flat_map(|note| note.windows())
                .map(|w| w.line_count)
                .sum::<usize>()
        };
        assert!(
            rectangles.len() >= lines,
            "full native note selection covers every accepted physical fragment"
        );
        assert!(handle
            .remove_note(shared.revision(), &source, DocStoryRetirement::RefuseActive)
            .is_err());
        let history = handle.history.borrow().undo_len();
        handle
            .remove_note(shared.revision(), &source, DocStoryRetirement::ReturnToBody)
            .unwrap();
        harness.tick_until_idle();
        assert_eq!(handle.history.borrow().undo_len(), history + 1);
        assert!(matches!(
            handle.edit_state().selection.caret,
            DocAddress::Document { .. }
        ));
        assert!(handle.undo());
        harness.tick_until_idle();
        assert!(shared.borrow_untracked().owns_note_source(&source));
        assert!(
            matches!(handle.edit_state().selection.caret,DocAddress::Region{region,..}if region==source.region_id())
        );
        openapp_widgets_testkit::dump(&mut harness, "g259-native-note-restored").unwrap();
    });
}

#[cfg(feature = "skia")]
#[test]
fn g259_native_ax_reads_each_note_original_once_and_activates_its_exact_reference() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "native body");
        assert!(model.set_page_setup(setup()));
        let at = body(&model, 0);
        let text = (0..26)
            .map(|i| format!("AX_NOTE_{i:02}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (_, source) = model
            .insert_note(at, DocNoteKind::Footnote, content(&text))
            .unwrap();
        let shared = openapp_text::SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(shared.clone())
            .paged(true)
            .font_size(14.0)
            .width(520.0)
            .height(320.0);
        let handle = area.handle();
        let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        harness.tick_until_idle();
        let revision = shared.revision();
        let tree = harness
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let logical = tree
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == accesskit::Role::TextRun)
            .filter_map(|(_, node)| node.value())
            .collect::<Vec<_>>()
            .join("\n");
        for i in 0..26 {
            assert_eq!(
                logical.matches(&format!("AX_NOTE_{i:02}")).count(),
                1,
                "one logical source, not copied per physical paper"
            );
        }
        let off_page = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == accesskit::Role::TextRun
                    && node
                        .value()
                        .is_some_and(|value| value.contains("AX_NOTE_25"))
            })
            .unwrap();
        assert!(
            off_page.1.bounds().is_none(),
            "logical off-fragment text cannot inherit first-paper geometry"
        );
        let reference = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == accesskit::Role::TextRun
                    && node.value() == Some("1")
                    && node.supports_action(accesskit::Action::Click)
            })
            .unwrap()
            .0;
        openapp_widgets_testkit::queue_ax_request(
            harness
                .app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap(),
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: reference,
                data: None,
            },
        );
        harness.tick_until_idle();
        assert_eq!(
            handle.edit_state().selection.caret,
            shared.borrow_untracked().note_start(&source).unwrap()
        );
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.history.borrow().undo_len(), 0);
        openapp_widgets_testkit::dump(&mut harness, "g259-native-note-ax-activation").unwrap();
    });
}

#[cfg(feature = "skia")]
#[test]
fn g259_native_note_hanging_hit_and_selection_do_not_belong_to_running_footer() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "body");
        assert!(model.set_page_setup(setup()));
        let footer = model.create_region(content("running footer")).unwrap();
        model
            .set_page_region(
                openapp_text::PageRegionRole::Footer,
                Some(
                    openapp_text::PageRegionBinding::new(footer).with_settings(
                        openapp_text::PageRegionSettings::default()
                            .with_edge_distance(4.0)
                            .with_body_gap(2.0),
                    ),
                ),
            )
            .unwrap();
        let header = model.create_region(content("header")).unwrap();
        model
            .set_page_region(
                openapp_text::PageRegionRole::Header,
                Some(
                    openapp_text::PageRegionBinding::new(header).with_settings(
                        openapp_text::PageRegionSettings::default()
                            .with_edge_distance(0.0)
                            .with_body_gap(0.0),
                    ),
                ),
            )
            .unwrap();
        let at = body(&model, 0);
        let (_, source) =
            model
                .insert_note(
                    at,
                    DocNoteKind::Footnote,
                    vec![RegionParagraphContent::default()
                        .with_text(StyledString::with_text(
                            "original hanging note",
                            RichStyle::plain(),
                        ))
                        .with_props(openapp_text::ParagraphProps::default().with_indents(
                            openapp_text::ParagraphIndents::default().with_left(-8.0),
                        ))],
                )
                .unwrap();
        let shared = openapp_text::SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(shared.clone())
            .paged(true)
            .font_size(14.0)
            .width(520.0)
            .height(320.0);
        let handle = area.handle();
        let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        harness.tick_until_idle();
        handle.go_to_note(&source).unwrap();
        harness.tick_until_idle();
        let state = handle.edit_state();
        let bounds = handle.layout_bounds.get().unwrap();
        let (rect, hint) = handle
            .query_core()
            .region_caret_geometry(bounds, state.selection.caret, state.region_occurrence, None)
            .unwrap();
        let hit = handle
            .query_core()
            .region_hit(
                bounds,
                Point::new(rect.origin.x + 0.1, rect.origin.y + rect.size.height / 2.0),
                &super::preedit_cache::PreeditPublication::Committed,
                None,
            )
            .unwrap();
        assert_eq!(hit.1, hint);
        assert!(matches!(hit.0,DocAddress::Region{region,..}if region==source.region_id()));
        handle.select_all();
        let state = handle.edit_state();
        let (rectangles, _) = handle
            .query_core()
            .region_selection_geometry(
                bounds,
                state.selection,
                state.region_occurrence,
                &super::preedit_cache::PreeditPublication::Committed,
                None,
            )
            .unwrap();
        assert!(rectangles.iter().any(|r| r.origin.x <= rect.origin.x + 0.5));
        {
            let pages = handle.page_layout.borrow();
            let page = &pages.pages()[hint.page];
            let original_bottom = page.body_rect().origin.y + page.body_rect().size.height;
            for (role, height) in [
                (openapp_text::PageRegionRole::Header, 40.0),
                (openapp_text::PageRegionRole::Footer, 40.0),
            ] {
                let projected = page
                    .with_provisional_region_height(
                        page.page_setup().clone(),
                        hint.page,
                        role,
                        height,
                    )
                    .unwrap();
                assert_eq!(projected.notes()[0].windows(), page.notes()[0].windows());
                assert!(
                    projected.body_rect().origin.y + projected.body_rect().size.height
                        <= original_bottom + 0.5
                );
            }
        }
        openapp_widgets_testkit::dump(&mut harness, "g259-native-note-running-footer-hit").unwrap();
    });
}

#[cfg(feature = "skia")]
#[test]
fn g259_native_find_reveals_original_note_continuation_without_changing_selection() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "body remains original");
        assert!(raw.set_page_setup(setup()));
        let original = (0..35)
            .map(|line| {
                if line == 34 {
                    "NEEDLE original tail".to_owned()
                } else {
                    format!("original note line {line:02}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let at = body(&raw, 0);
        let (_, source) = raw
            .insert_note(at, DocNoteKind::Footnote, content(&original))
            .unwrap();
        let shared = openapp_text::SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(shared.clone())
            .paged(true)
            .font_size(14.0)
            .width(520.0)
            .height(320.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let selection = handle.edit_state();
        let revision = shared.revision();
        let matched = {
            let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let widget = arena.get(handle.widget_id().unwrap()).unwrap();
            let area = (widget as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let matches = area.addressed_matches("NEEDLE", openapp_widget::FindOptions::default());
            assert_eq!(
                matches.len(),
                1,
                "original note searched once across all fragments"
            );
            let matched = matches[0].data_ref::<DocFindMatch>().unwrap().clone();
            assert!(
                matches!(matched.selection().caret,DocAddress::Region{region,..}if region==source.region_id())
            );
            area.addressed_highlight(Some(matched.clone()));
            area.addressed_reveal(&matched);
            matched
        };
        h.tick_until_idle();
        {
            let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let widget = arena.get(handle.widget_id().unwrap()).unwrap();
            let area = (widget as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            assert_eq!(area.addressed_find.peek(), Some(matched.clone()));
            let band = area
                .addressed_match_band()
                .expect("tail match has current native fragment geometry");
            assert!(band.size.width > 0.0 && band.size.height > 0.0);
            area.find_mode.set(DocFindMode::PhysicalOccurrences);
            let physical = area.addressed_matches("NEEDLE", openapp_widget::FindOptions::default());
            assert_eq!(
                physical.len(),
                1,
                "one tail source occurrence, not one duplicate per continuation"
            );
            let actual = physical[0].data_ref::<DocFindMatch>().unwrap();
            let page = actual.occurrence().unwrap().page;
            assert!(page > 0, "tail is on an actual continuation paper");
            assert_eq!(actual.selection(), matched.selection());
            let rectangles = handle
                .page_layout
                .borrow()
                .source_selection_rects(
                    &shared.borrow_untracked(),
                    &handle.index.borrow(),
                    matched.selection(),
                )
                .unwrap();
            assert!(!rectangles.is_empty());
            assert!(
                rectangles
                    .iter()
                    .all(|(at, _)| at.page == page && at.region_role.is_none()),
                "only accepted note windows project this original tail"
            );
        }
        assert_eq!(handle.edit_state(), selection);
        assert_eq!(shared.revision(), revision);
        assert_eq!(note_text(&shared.borrow_untracked(), &source), original);
        openapp_widgets_testkit::dump(&mut h, "g259-native-find-note-continuation").unwrap();
    });
}
