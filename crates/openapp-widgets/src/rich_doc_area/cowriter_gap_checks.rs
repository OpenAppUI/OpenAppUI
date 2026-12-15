//! Authored-source, input and history tests for consumer-app document flows;
//! all signal work uses the shared worker.
use super::*;
use openapp_text::{
    Affinity, DocAddress, DocSelection, ParagraphStyleField, ParagraphStyleFields, RunEdit,
    SharedRichDocModel,
};
#[test]
fn g187_absolute_off_precedes_link_insertion_and_survives_undo_redo() {
    openapp_widgets_testkit::on_main(|| {
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let handle = rich_doc_area_shared(shared.clone()).handle();
        let outcome = handle
            .edit_characters(
                shared.revision(),
                RunEdit::absolute_flag(RunFormat::Underline, false),
            )
            .unwrap();
        assert!(outcome.value && !outcome.changed);
        assert!(
            !handle
                .edit_characters(
                    shared.revision(),
                    RunEdit::absolute_flag(RunFormat::Underline, false)
                )
                .unwrap()
                .value
        );
        handle
            .insert_linked_text(
                shared.revision(),
                "linked",
                Some("https://example.com/target".into()),
            )
            .unwrap();
        let read = || {
            let model = shared.borrow_untracked();
            model
                .paragraph(0)
                .text()
                .runs_in(BytePos(0)..BytePos(6))
                .next()
                .unwrap()
                .1
                .clone()
        };
        let raw = read();
        assert!(!raw.underline);
        assert!(raw.direct.contains(openapp_text::RunStyleField::Underline));
        assert_eq!(raw.link.as_deref(), Some("https://example.com/target"));
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().paragraph(0).text().as_str(), "");
        assert!(handle.redo());
        assert_eq!(read(), raw);
        handle.set_caret(DocCaret {
            block: 0,
            pos: BytePos(6),
        });
        handle
            .edit_characters(shared.revision(), RunEdit::Toggle(RunFormat::Bold))
            .unwrap();
        handle
            .edit_characters(shared.revision(), RunEdit::Toggle(RunFormat::Bold))
            .unwrap();
        assert!(handle.pending_format.borrow().is_none());
    });
}
#[test]
fn g183_selective_property_edit_preserves_absolute_pending_and_redo_on_noop() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "body");
        let shared = SharedRichDocModel::new(model);
        let handle = rich_doc_area_shared(shared.clone()).handle();
        handle
            .edit_paragraphs(
                shared.revision(),
                openapp_text::DocParagraphEdit::IndentLeft(25.0),
            )
            .unwrap();
        handle
            .edit_characters(
                shared.revision(),
                RunEdit::absolute_flag(RunFormat::Underline, false),
            )
            .unwrap();
        let pending = handle.pending_format.borrow().clone();
        let mut fields = ParagraphStyleFields::EMPTY;
        fields.insert(ParagraphStyleField::IndentLeft);
        assert!(
            handle
                .clear_paragraph_overrides(shared.revision(), fields)
                .unwrap()
                .changed
        );
        assert!(*handle.pending_format.borrow() == pending);
        assert!(handle.undo());
        assert_eq!(
            shared.borrow_untracked().paragraph(0).props().indents.left,
            25.0
        );
        assert!(
            !handle
                .clear_paragraph_overrides(shared.revision(), ParagraphStyleFields::EMPTY)
                .unwrap()
                .changed
        );
        assert!(handle.redo());
        assert_eq!(
            shared.borrow_untracked().paragraph(0).props().indents.left,
            0.0
        );
    });
}
#[test]
fn g185_native_activation_is_quiet_and_rejects_plain_or_foreign_sources() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "target");
        let target = DocAddress::Document {
            block: model.block(0).id(),
            pos: BytePos(2),
            affinity: Affinity::Downstream,
        };
        let bookmark = model.create_bookmark("target", target).unwrap();
        let source = model.push_paragraph("", RichStyle::plain());
        let at = DocSelection::new(DocAddress::Document {
            block: source,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        });
        let (_, object) = model
            .insert_page_reference_with_options(
                at,
                bookmark,
                openapp_text::DocPageReferenceOptions::default()
                    .with_interaction(openapp_text::DocFieldInteraction::Hyperlink),
            )
            .unwrap();
        let shared = SharedRichDocModel::new(model);
        let handle = rich_doc_area_shared(shared.clone()).handle();
        let revision = shared.revision();
        handle.activate_page_reference(at.caret, object).unwrap();
        assert_eq!(handle.edit_state().selection.caret, target);
        assert_eq!(shared.revision(), revision);
        assert!(!handle.undo());
        assert!(handle
            .activate_page_reference(at.caret, ObjectId::new(object.raw() + 1))
            .is_err());
        handle
            .set_page_reference_options(revision, at.caret, Default::default())
            .unwrap();
        assert!(handle.activate_page_reference(at.caret, object).is_err());
        assert!(handle.undo());
        handle.activate_page_reference(at.caret, object).unwrap();
    });
}

#[cfg(feature = "skia")]
#[test]
fn g185_accessibility_publishes_and_dispatches_the_same_native_field_activation() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::WindowId;
        use openapp_widget::{Styled as _, WidgetApp};
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "Reference ");
        let block = model.push_paragraph("destination", RichStyle::plain());
        let target = DocAddress::Document {
            block,
            pos: BytePos(2),
            affinity: Affinity::Downstream,
        };
        let anchor = model.create_bookmark("target", target).unwrap();
        let source = DocAddress::Document {
            block: model.block(0).id(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        model
            .insert_page_reference_with_options(
                DocSelection::new(source),
                anchor,
                openapp_text::DocPageReferenceOptions::default()
                    .with_interaction(openapp_text::DocFieldInteraction::Hyperlink),
            )
            .unwrap();
        let shared = SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(shared.clone())
            .paged(false)
            .font_size(20.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 300.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let node = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::TextRun && node.value() == Some("?"))
            .expect("native field keeps its existing text-run node");
        assert!(node.1.supports_action(accesskit::Action::Click));
        let id = node.0;
        let revision = shared.revision();
        openapp_widgets_testkit::queue_ax_request(
            h.app_mut().runtime_mut(WindowId::MAIN).unwrap(),
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: id,
                data: None,
            },
        );
        h.tick_until_idle();
        assert_eq!(handle.edit_state().selection.caret, target);
        assert_eq!(shared.revision(), revision);
        assert!(!handle.undo());
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_focus(Some(handle.widget_id().unwrap()));
        handle.set_caret(DocCaret::start());
        h.tick_until_idle();
        h.dispatch_event(
            &openapp_widgets_testkit::events::KeyDown {
                key: openapp_platform::Key::Enter,
                modifiers: openapp_platform::Modifiers::ACCELERATOR
                    | openapp_platform::Modifiers::SHIFT,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            handle.edit_state().selection.caret,
            target,
            "native keyboard action shares the same target"
        );
        handle.set_caret(DocCaret::start());
        h.tick_until_idle();
        let bounds = node.1.bounds().unwrap();
        h.dispatch_event(
            &openapp_widgets_testkit::events::MouseDown {
                pos: Point::new(
                    ((bounds.x0 + bounds.x1) / 2.0) as f32,
                    ((bounds.y0 + bounds.y1) / 2.0) as f32,
                ),
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::ACCELERATOR,
                click_count: 1,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            handle.edit_state().selection.caret,
            target,
            "modifier click shares the same exact original source target"
        );
        assert_eq!(shared.revision(), revision);
        assert!(!handle.undo());
    });
}

#[test]
fn g187_absolute_script_requests_and_later_toggles_keep_last_native_intent() {
    openapp_widgets_testkit::on_main(|| {
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let handle = rich_doc_area_shared(shared.clone()).handle();
        for edit in [
            RunEdit::absolute_flag(RunFormat::Superscript, true),
            RunEdit::absolute_flag(RunFormat::Subscript, true),
            RunEdit::Toggle(RunFormat::Superscript),
        ] {
            handle.edit_characters(shared.revision(), edit).unwrap();
        }
        handle.insert_text(shared.revision(), "script").unwrap();
        let model = shared.borrow_untracked();
        let style = model
            .paragraph(0)
            .text()
            .runs_in(BytePos(0)..BytePos(6))
            .next()
            .unwrap()
            .1;
        assert!(
            style.superscript && !style.subscript,
            "the last toggle is sampled after existing absolute script requests"
        );
    });
}

#[test]
fn g191_g194_native_apply_keeps_pending_input_and_one_complete_undo() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::WindowId;
        use openapp_text::{
            DocCharacterFamilyRelations, DocCharacterStyleRef, DocParagraphBatch, DocParagraphEdit,
            DocParagraphFamilyRelations, DocParagraphStyleRef, DocParagraphTabChange,
            DocStyleFamilyPlan, ParagraphTabs,
        };
        use openapp_widget::{Styled as _, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "body");
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone())
            .paged(false)
            .font_size(20.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 300.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_focus(Some(handle.widget_id().unwrap()));
        handle.set_caret(DocCaret {
            block: 0,
            pos: BytePos(4),
        });
        handle
            .edit_characters(
                model.revision(),
                RunEdit::absolute_flag(RunFormat::Underline, true),
            )
            .unwrap();
        let pending = handle.pending_format.borrow().clone();
        let state = handle.edit_state();
        let plan = DocParagraphBatch::default()
            .with_edits(vec![
                DocParagraphEdit::IndentLeft(12.0),
                DocParagraphEdit::SpaceBefore(6.0),
            ])
            .with_tabs(DocParagraphTabChange::Set(ParagraphTabs::new(
                [],
                Some(60.0),
            )));
        assert!(
            handle
                .edit_paragraph_batch(model.revision(), &plan)
                .unwrap()
                .changed
        );
        assert!(*handle.pending_format.borrow() == pending);
        assert_eq!(handle.edit_state(), state);
        assert!(handle.undo());
        assert_eq!(
            model.borrow_untracked().paragraph(0).props().indents.left,
            0.0
        );
        assert_eq!(
            model.borrow_untracked().paragraph(0).props().spacing.before,
            0.0
        );
        assert!(
            !handle
                .edit_paragraph_batch(model.revision(), &DocParagraphBatch::default())
                .unwrap()
                .changed
        );
        assert!(handle.redo());
        assert_eq!(
            model.borrow_untracked().paragraph(0).props().spacing.before,
            6.0
        );
        let family = DocStyleFamilyPlan::default()
            .with_paragraphs(vec![openapp_text::DocParagraphStyle::new("P".into())
                .with_paragraph(Default::default())
                .with_tab_stops(Default::default())
                .with_character(RichStyle::plain())])
            .with_characters(vec![
                openapp_text::DocCharacterStyle::new("C".into()).with_character(RichStyle::plain())
            ])
            .with_paragraph_relations(vec![(
                DocParagraphStyleRef::Created(0),
                DocParagraphFamilyRelations::default()
                    .with_linked(Some(DocCharacterStyleRef::Created(0))),
            )])
            .with_character_relations(vec![(
                DocCharacterStyleRef::Created(0),
                DocCharacterFamilyRelations::default()
                    .with_linked(Some(DocParagraphStyleRef::Created(0))),
            )]);
        let created = handle
            .author_style_family(model.revision(), &family)
            .unwrap()
            .value;
        assert!(*handle.pending_format.borrow() == pending);
        assert_eq!(handle.edit_state(), state);
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().paragraph_styles().count(), 0);
        assert_eq!(model.borrow_untracked().character_styles().count(), 0);
        assert!(handle.redo());
        assert_eq!(
            model
                .borrow_untracked()
                .paragraph_style_relations(&created.paragraphs[0])
                .unwrap()
                .linked,
            Some(created.characters[0].clone())
        );
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "Ω".into() });
        h.tick_until_idle();
        let m = model.borrow_untracked();
        assert_eq!(m.paragraph(0).text().as_str(), "bodyΩ");
        assert!(m.paragraph(0).text().style_at(BytePos(4)).underline);
    });
}
#[test]
fn g188_g189_pending_typing_and_g190_defaults_keep_one_native_source() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{DocParagraphDefaults, KerningPolicy, ParagraphProps, RunLanguageRole};
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let h = rich_doc_area_shared(shared.clone()).handle();
        h.edit_characters(
            shared.revision(),
            RunEdit::language(RunLanguageRole::Primary, Some("fr-FR".parse().unwrap())),
        )
        .unwrap();
        h.edit_characters(
            shared.revision(),
            RunEdit::Kerning(Some(KerningPolicy::MinimumSize(12.0))),
        )
        .unwrap();
        let pending = h.pending_format.borrow().clone();
        h.set_document_paragraph_defaults(
            shared.revision(),
            Some(
                DocParagraphDefaults::default()
                    .with_paragraph(ParagraphProps::default().with_line_spacing(1.5)),
            ),
        )
        .unwrap();
        assert!(*h.pending_format.borrow() == pending);
        h.insert_text(shared.revision(), "mot").unwrap();
        let source = shared.borrow_untracked();
        let style = source.paragraph(0).text().style_at(BytePos(0));
        assert_eq!(
            style
                .languages
                .get(RunLanguageRole::Primary)
                .unwrap()
                .to_string(),
            "fr-FR"
        );
        assert_eq!(style.kerning, Some(KerningPolicy::MinimumSize(12.0)));
        assert_eq!(source.paragraph(0).effective_props().line_spacing, 1.5);
        drop(source);
        assert!(h.undo());
        assert!(shared
            .borrow_untracked()
            .paragraph(0)
            .text()
            .as_str()
            .is_empty());
        assert!(h.redo());
        assert_eq!(
            shared.borrow_untracked().proofing_text().languages()[0]
                .locale
                .to_string(),
            "fr-FR"
        );
    });
}

#[cfg(feature = "skia")]
#[test]
fn g193_native_border_context_changes_only_unowned_edges_and_undo_restores_pixels() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::WindowId;
        use openapp_text::{DocCellBorder, DocCellBorders};
        use openapp_widget::WidgetApp;
        let mut raw = RichDocModel::new();
        raw.insert_table_after_block(0, 2, 2);
        let table = raw.block(1).id();
        let mut cell = raw.block(1).as_table().unwrap().cell_or_default(0, 0);
        cell.props.borders.top = DocCellBorder::Solid {
            color: openapp_paint::Color::rgb(230, 20, 20),
            width: 2.0,
        };
        assert!(raw.set_table_cell(1, CellAddr::new(0, 0), cell));
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone()).paged(false);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 300.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        let (cell, red) = {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            (
                area.table_cell_rect_for_test(1, 1, 1).unwrap(),
                area.table_cell_rect_for_test(1, 0, 0).unwrap(),
            )
        };
        let edge = |h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>,
                    rect: Rect<Local>,
                    vertical: bool| {
            (4..16)
                .flat_map(|along| (-2..=2).map(move |across| (along, across)))
                .map(|(along, across)| {
                    let (x, y) = if vertical {
                        (
                            rect.origin.x + rect.size.width + across as f32,
                            rect.origin.y + along as f32,
                        )
                    } else {
                        (rect.origin.x + along as f32, rect.origin.y + across as f32)
                    };
                    h.pixel_at(x.max(0.0) as u32, y.max(0.0) as u32)
                })
                .collect::<Vec<_>>()
        };
        let initial = edge(&mut h, cell, true);
        let authored = edge(&mut h, red, false);
        openapp_widgets_testkit::dump(&mut h, "g193-native-grid-before").unwrap();
        let none = DocCellBorders::default()
            .with_top(DocCellBorder::None)
            .with_bottom(DocCellBorder::None)
            .with_left(DocCellBorder::None)
            .with_right(DocCellBorder::None);
        handle
            .set_table_border_defaults(model.revision(), table, Some(none))
            .unwrap();
        h.tick_until_idle();
        assert_ne!(
            initial,
            edge(&mut h, cell, true),
            "context must reach actual native grid strokes"
        );
        assert_eq!(
            authored,
            edge(&mut h, red, false),
            "authored original-cell red edge must remain exact"
        );
        openapp_widgets_testkit::dump(&mut h, "g193-native-context-none").unwrap();
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(initial, edge(&mut h, cell, true));
        assert!(handle.redo());
        h.tick_until_idle();
        assert_ne!(initial, edge(&mut h, cell, true));
    });
}

#[cfg(feature = "skia")]
struct ClusterLanguageProvider;
#[cfg(feature = "skia")]
impl openapp_text::SpellCheckProvider for ClusterLanguageProvider {
    fn check_word(&self, word: &str, locale: &openapp_geo::Locale) -> openapp_text::WordVerdict {
        if word == "mot" && locale.to_string() == "fr-FR" {
            openapp_text::WordVerdict::MisSpelled
        } else {
            openapp_text::WordVerdict::Correct
        }
    }
    fn suggestions(&self, _: &str, locale: &openapp_geo::Locale, _: usize) -> Vec<String> {
        vec![format!("fixed-{}", locale)]
    }
    fn supports_locale(&self, _: &openapp_geo::Locale) -> bool {
        true
    }
}
#[cfg(feature = "skia")]
#[test]
fn g188_native_region_cell_hit_squiggles_and_menu_use_authored_locale() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::WindowId;
        use openapp_text::{
            PageRegionBinding, PageRegionRole, RegionOccurrenceHint, RegionParagraphContent,
            RunLanguageRole, StyledParagraphCell,
        };
        use openapp_widget::{Styled as _, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "mot");
        raw.insert_table_after_block(0, 1, 1);
        let mut french = RichStyle::plain();
        RunEdit::language(RunLanguageRole::Primary, Some("fr-FR".parse().unwrap()))
            .apply(&mut french)
            .unwrap();
        let mut cell = StyledParagraphCell::default();
        cell.paras[0].text = StyledString::with_text("mot", french.clone());
        assert!(raw.set_table_cell(1, CellAddr::new(0, 0), cell));
        let region = raw
            .create_region(vec![
                RegionParagraphContent::default().with_text(StyledString::with_text("mot", french))
            ])
            .unwrap();
        raw.set_page_region(
            PageRegionRole::Header,
            Some(PageRegionBinding::new(region).with_settings(Default::default())),
        )
        .unwrap();
        let header = DocAddress::Region {
            region,
            block: raw.region(region).unwrap().paragraphs()[0].id(),
            pos: BytePos(1),
            affinity: Affinity::Downstream,
        };
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone())
            .paged(true)
            .font_size(20.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 850.0,
            height: 700.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        let (header_rect, cell_rect) = {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let bounds = area.layout_bounds.get().unwrap();
            let rect = area
                .query_core()
                .region_caret_geometry(
                    bounds,
                    header,
                    Some(RegionOccurrenceHint::new(0, PageRegionRole::Header)),
                    None,
                )
                .unwrap()
                .0;
            (rect, area.table_cell_rect_for_test(1, 0, 0).unwrap())
        };
        let crop = |h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            let frame = h.snapshot();
            let frame_ref = &frame;
            (0..(header_rect.size.height as u32 + 9))
                .flat_map(|y| (0..90).map(move |x| (x, y)))
                .map(|(x, y)| {
                    let x = (header_rect.origin.x - 25.0).max(0.0) as u32 + x;
                    let y = header_rect.origin.y.max(0.0) as u32 + y;
                    assert!(x < frame_ref.width() && y < frame_ref.height());
                    let at = (y as usize * frame_ref.width() as usize + x as usize) * 4;
                    <[u8; 4]>::try_from(&frame_ref.rgba()[at..at + 4]).unwrap()
                })
                .collect::<Vec<_>>()
        };
        let before = crop(&mut h);
        {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            area.install_spell_provider(ClusterLanguageProvider);
            area.run_spellcheck_pass_for_test(ClusterLanguageProvider, openapp_geo::Locale::EN_US);
        }
        h.tick_until_idle();
        assert_ne!(
            before,
            crop(&mut h),
            "authored header locale must reach native squiggle paint"
        );
        openapp_widgets_testkit::dump(&mut h, "g188-native-authored-proofing").unwrap();
        let menu = {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let point = Point::new(
                header_rect.origin.x + 1.0,
                header_rect.origin.y + header_rect.size.height / 2.0,
            );
            let byte = area.query_core().proofing_at_point(point).unwrap();
            let source = model.borrow_untracked().proofing_text();
            assert_eq!(
                source
                    .locale_at(byte, &openapp_geo::Locale::EN_US)
                    .to_string(),
                "fr-FR"
            );
            let cell_point = Point::new(
                cell_rect.origin.x + TABLE_CELL_PADDING + 5.0,
                cell_rect.origin.y + TABLE_CELL_PADDING + 8.0,
            );
            let cell_byte = area.query_core().proofing_at_point(cell_point).unwrap();
            assert_eq!(
                source
                    .locale_at(cell_byte, &openapp_geo::Locale::EN_US)
                    .to_string(),
                "fr-FR"
            );
            area.spell_rows(point).unwrap()
        };
        assert_eq!(menu.suggestions, vec!["fixed-fr-FR"]);
        (menu.make_replace)("corrigé".into())();
        h.tick_until_idle();
        assert_eq!(
            model
                .borrow_untracked()
                .region(region)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            "corrigé"
        );
        assert_eq!(model.borrow_untracked().paragraph(0).text().as_str(), "mot");
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "mot"
        );
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(
            model
                .borrow_untracked()
                .region(region)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            "mot"
        );
    });
}

#[test]
fn g188_pending_inheritance_and_later_explicit_choices_share_native_attribute_identity() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{KerningPolicy, RunLanguageRole, RunStyleField};
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let h = rich_doc_area_shared(shared.clone()).handle();
        h.edit_characters(
            shared.revision(),
            RunEdit::language(RunLanguageRole::Primary, Some("de-DE".parse().unwrap())),
        )
        .unwrap();
        h.edit_characters(shared.revision(), RunEdit::Inherit(RunStyleField::Language))
            .unwrap();
        h.edit_characters(
            shared.revision(),
            RunEdit::language(RunLanguageRole::Primary, Some("fr-FR".parse().unwrap())),
        )
        .unwrap();
        h.edit_characters(shared.revision(), RunEdit::Inherit(RunStyleField::Color))
            .unwrap();
        h.edit_characters(
            shared.revision(),
            RunEdit::Color(Some(Color::rgb(8, 9, 10))),
        )
        .unwrap();
        h.edit_characters(
            shared.revision(),
            RunEdit::Kerning(Some(KerningPolicy::Disabled)),
        )
        .unwrap();
        h.edit_characters(shared.revision(), RunEdit::Inherit(RunStyleField::Kerning))
            .unwrap();
        h.insert_text(shared.revision(), "mot").unwrap();
        let model = shared.borrow_untracked();
        let raw = model.paragraph(0).text().style_at(BytePos(0));
        assert_eq!(
            raw.languages
                .get(RunLanguageRole::Primary)
                .unwrap()
                .to_string(),
            "fr-FR"
        );
        assert_eq!(raw.color, Some(Color::rgb(8, 9, 10)));
        assert_eq!(raw.kerning, None);
        assert!(!raw.direct.contains(RunStyleField::Kerning));
    });
}

#[test]
fn g192_canonical_neutral_choice_and_legacy_value_noop_keep_distinct_native_intent() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "body");
        let shared = SharedRichDocModel::new(raw);
        let h = rich_doc_area_shared(shared.clone()).handle();
        h.select(
            DocCaret::start()..DocCaret {
                block: 0,
                pos: BytePos(4),
            },
        );
        let revision = shared.revision();
        h.set_color(None);
        assert_eq!(shared.revision(), revision);
        assert!(
            h.edit_characters(shared.revision(), RunEdit::Color(None))
                .unwrap()
                .changed
        );
        let source = shared.borrow_untracked();
        assert!(source
            .paragraph(0)
            .text()
            .style_at(BytePos(0))
            .direct
            .contains(openapp_text::RunStyleField::Color));
        drop(source);
        assert!(h.undo());
        let revision = shared.revision();
        h.set_color(None);
        assert_eq!(shared.revision(), revision);
        assert!(h.redo());
        let revision = shared.revision();
        assert!(
            !h.edit_characters(revision, RunEdit::Color(None))
                .unwrap()
                .changed
        );
        assert_eq!(shared.revision(), revision);
    });
}

#[test]
fn g192_pending_inherit_then_toggle_displays_and_types_against_native_parent_context() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{DocParagraphStyle, RunStyleField};
        for parent in [false, true] {
            let mut raw = RichDocModel::new();
            raw.insert_text(DocCaret::start(), "seed");
            let mut character = RichStyle::plain();
            character.bold = parent;
            let id = raw
                .create_paragraph_style(
                    DocParagraphStyle::new("parent".into())
                        .with_paragraph(Default::default())
                        .with_tab_stops(Default::default())
                        .with_character(character),
                )
                .unwrap();
            let block = raw.block(0).id();
            let first = DocAddress::Document {
                block,
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            };
            let last = DocAddress::Document {
                block,
                pos: BytePos(4),
                affinity: Affinity::Downstream,
            };
            let selected = DocSelection::new(last).with_anchor(Some(first));
            raw.bind_paragraph_style(selected, Some(&id)).unwrap();
            raw.edit_runs(selected, RunEdit::absolute_flag(RunFormat::Bold, !parent))
                .unwrap();
            let model = SharedRichDocModel::new(raw);
            let h = rich_doc_area_shared(model.clone()).handle();
            h.set_caret(DocCaret {
                block: 0,
                pos: BytePos(4),
            });
            let version = model.revision();
            h.edit_characters(version, RunEdit::Inherit(RunStyleField::Bold))
                .unwrap();
            assert_eq!(h.caret_format().bold.is_on(), parent);
            h.edit_characters(version, RunEdit::Toggle(RunFormat::Bold))
                .unwrap();
            assert_eq!(h.caret_format().bold.is_on(), !parent);
            assert_eq!(model.revision(), version);
            h.insert_text(version, "x").unwrap();
            let m = model.borrow_untracked();
            let inserted = DocSelection::new(DocAddress::Document {
                block,
                pos: BytePos(5),
                affinity: Affinity::Downstream,
            })
            .with_anchor(Some(DocAddress::Document {
                block,
                pos: BytePos(4),
                affinity: Affinity::Downstream,
            }));
            assert_eq!(m.run_format(inserted).unwrap().styles()[0].bold, !parent);
            assert!(m
                .paragraph(0)
                .text()
                .style_at(BytePos(4))
                .direct
                .contains(RunStyleField::Bold));
            drop(m);
            assert!(h.undo());
            assert_eq!(
                model.borrow_untracked().paragraph(0).text().as_str(),
                "seed"
            );
            assert!(!h.undo());
        }
    });
}
#[test]
fn g192_preview_reject_retains_inherit_and_rebases_only_the_relative_toggle() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{DocParagraphStyle, RunStyleField};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "seed");
        let definition = DocParagraphStyle::new("parent".into())
            .with_paragraph(Default::default())
            .with_tab_stops(Default::default())
            .with_character(RichStyle::plain());
        let id = raw.create_paragraph_style(definition.clone()).unwrap();
        let block = raw.block(0).id();
        let first = DocAddress::Document {
            block,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        let last = DocAddress::Document {
            block,
            pos: BytePos(4),
            affinity: Affinity::Downstream,
        };
        let selected = DocSelection::new(last).with_anchor(Some(first));
        raw.bind_paragraph_style(selected, Some(&id)).unwrap();
        raw.edit_runs(selected, RunEdit::absolute_flag(RunFormat::Bold, true))
            .unwrap();
        let model = SharedRichDocModel::new(raw);
        let h = rich_doc_area_shared(model.clone()).handle();
        h.set_caret(DocCaret {
            block: 0,
            pos: BytePos(4),
        });
        let mut preview = h.preview(model.revision()).unwrap();
        let mut updated = definition;
        updated.character.bold = true;
        preview
            .update(|draft, _| draft.update_paragraph_style(&id, updated))
            .unwrap();
        h.edit_characters(model.revision(), RunEdit::Inherit(RunStyleField::Bold))
            .unwrap();
        assert!(h.caret_format().bold.is_on());
        h.edit_characters(model.revision(), RunEdit::Toggle(RunFormat::Bold))
            .unwrap();
        assert!(!h.caret_format().bold.is_on());
        preview.reject().unwrap();
        assert!(!h.caret_format().bold.is_on());
        assert!(
            !model
                .borrow_untracked()
                .paragraph_style(&id)
                .unwrap()
                .character
                .bold
        );
        h.insert_text(model.revision(), "x").unwrap();
        let m = model.borrow_untracked();
        let inserted = DocSelection::new(DocAddress::Document {
            block,
            pos: BytePos(5),
            affinity: Affinity::Downstream,
        })
        .with_anchor(Some(DocAddress::Document {
            block,
            pos: BytePos(4),
            affinity: Affinity::Downstream,
        }));
        assert!(!m.run_format(inserted).unwrap().styles()[0].bold);
        assert!(!m
            .paragraph(0)
            .text()
            .style_at(BytePos(4))
            .direct
            .contains(RunStyleField::Bold));
        drop(m);
        assert!(h.undo());
        assert!(!h.undo());
    });
}

#[test]
fn g196_page_geometry_preserves_pending_selection_and_single_history_step() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "body");
        let shared = SharedRichDocModel::new(model);
        let handle = rich_doc_area_shared(shared.clone()).handle();
        handle.set_caret(DocCaret {
            block: 0,
            pos: BytePos(2),
        });
        handle
            .edit_characters(
                shared.revision(),
                RunEdit::absolute_flag(RunFormat::Underline, true),
            )
            .unwrap();
        let pending = handle.pending_format.borrow().clone();
        let state = handle.edit_state();
        let before = shared.borrow_untracked().page_setup();
        let mut setup = before.clone();
        setup.column_count = 2;
        setup.column_gap = 31.0;
        let outcome = handle
            .set_page_setup(shared.revision(), setup.clone())
            .unwrap();
        assert!(outcome.value && outcome.changed);
        assert_eq!(handle.edit_state(), state);
        assert!(*handle.pending_format.borrow() == pending);
        assert_eq!(shared.borrow_untracked().page_setup(), setup);
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().page_setup(), before);
        let noop = handle
            .set_page_setup(shared.revision(), before.clone())
            .unwrap();
        assert!(noop.value && !noop.changed);
        assert!(handle.redo());
        assert_eq!(shared.borrow_untracked().page_setup(), setup);
        let version = shared.revision();
        let mut invalid = setup.clone();
        invalid.page_width = f32::NAN;
        assert!(handle.set_page_setup(version, invalid).is_err());
        assert_eq!(shared.revision(), version);
        assert_eq!(handle.edit_state(), state);
        assert!(*handle.pending_format.borrow() == pending);
        handle
            .insert_linked_text(shared.revision(), "Ω", None)
            .unwrap();
        let model = shared.borrow_untracked();
        assert_eq!(model.paragraph(0).text().as_str(), "boΩdy");
        assert!(
            model
                .paragraph(0)
                .text()
                .runs_in(BytePos(2)..BytePos(4))
                .next()
                .unwrap()
                .1
                .underline
        );
    });
}

#[cfg(feature = "skia")]
#[test]
fn g195_native_view_hit_and_caret_use_actual_unequal_fragment() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::WindowId;
        use openapp_text::{PageColumn, PageColumns};
        use openapp_widget::{Styled as _, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), &"one two three four ".repeat(90));
        assert!(raw.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_page_width(320.0)
                .with_page_height(220.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_column_count(2)
                .with_column_gap(20.0)
                .with_columns(PageColumns::Explicit(
                    vec![PageColumn::new(80.0, 20.0), PageColumn::new(180.0, 0.0)].into()
                ))
        ));
        let shared = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(shared).paged(true).font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 700.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        let pos = {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let geometry = area.build_paged_geometry(
                area.layout_bounds.get().unwrap(),
                area.presentation.get().page_gap(),
            );
            let slice = geometry.pages[0]
                .slices
                .iter()
                .find(|slice| slice.column == 1)
                .expect("actual wide continuation");
            assert!(slice.source_start > 0);
            assert_eq!(slice.column_rect.size.width, 180.0);
            let shape = slice.prepared.as_ref().unwrap().shaped().unwrap();
            BytePos(shape.line_range(slice.first_line).start + 2)
        };
        handle.set_caret(DocCaret { block: 0, pos });
        h.tick_until_idle();
        let point: Point<Committed> = {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let bounds = area.layout_bounds.get().unwrap();
            let (rect, _) = handle.caret_view_geometry(bounds).unwrap();
            let hit = area
                .caret_at_point_for_test(Point::new(
                    rect.origin.x + 0.1,
                    rect.origin.y + rect.size.height * 0.5,
                ))
                .unwrap();
            assert_eq!(
                hit,
                DocCaret { block: 0, pos },
                "native hit and caret must consume the same prepared wide-column source"
            );
            Point::new(rect.origin.x + 0.1, rect.origin.y + rect.size.height * 0.5)
        };
        let expected = handle.edit_state().selection.caret;
        handle.set_caret(DocCaret::start());
        h.tick_until_idle();
        let click = openapp_geo::space::Point::new(point.x, point.y);
        h.dispatch_event(&openapp_widgets_testkit::events::MouseDown::new(click).build());
        h.dispatch_event(&openapp_widgets_testkit::events::MouseUp::new(click).build());
        h.tick_until_idle();
        assert_eq!(
            handle.edit_state().selection.caret,
            expected,
            "actual pointer dispatch must use the same prepared native source"
        );
        let (from, to) = {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let geometry = area.build_paged_geometry(
                area.layout_bounds.get().unwrap(),
                area.presentation.get().page_gap(),
            );
            let narrow = geometry.pages[0]
                .slices
                .iter()
                .find(|slice| slice.column == 0)
                .unwrap();
            let wide = geometry.pages[0]
                .slices
                .iter()
                .find(|slice| slice.column == 1)
                .unwrap();
            let old = narrow.prepared.as_ref().unwrap();
            let next = wide.prepared.as_ref().unwrap();
            let shape = old.shaped().unwrap();
            let target = next.shaped().unwrap();
            let line = narrow.first_line + narrow.line_count - 1;
            let at = BytePos(shape.line_range(line).start + 1);
            let x = shape.caret_rect(at).origin.x + old.indent - next.indent;
            let (top, height) = target.line_box(wide.first_line);
            let (byte, _) =
                openapp_text::hit_test_paragraph_placed(target, Point::new(x, top + height * 0.5));
            (
                DocCaret { block: 0, pos: at },
                DocCaret {
                    block: 0,
                    pos: BytePos(byte),
                },
            )
        };
        handle.set_caret(from);
        h.tick_until_idle();
        h.dispatch_event(
            &openapp_widgets_testkit::events::KeyDown {
                key: openapp_platform::Key::ArrowDown,
                modifiers: openapp_platform::Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            handle.caret(),
            to,
            "native vertical motion crosses the actual narrow-to-wide destination"
        );
        {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let bounds = area.layout_bounds.get().unwrap();
            let (rect, _) = handle.caret_view_geometry(bounds).unwrap();
            let point = Point::new(rect.origin.x + 0.1, rect.origin.y + rect.size.height * 0.25);
            let target = handle.line_insertion_target_at(point).unwrap();
            assert_eq!(target.page_column(), Some((0, 1)));
            assert_eq!(target.line_rect().size.width, 180.0);
            let damage = area.query_core().spell_damage(
                &[],
                &[openapp_text::MisspelledSpan {
                    start: to.pos.0,
                    end: to.pos.0 + 1,
                }],
            );
            assert_eq!(damage.len(), 1);
            assert_eq!(damage[0].size.width, 180.0);
        }

        let frame = h.snapshot();
        assert!(frame
            .rgba()
            .chunks_exact(4)
            .any(|pixel| pixel[0] < 150 && pixel[1] < 150 && pixel[2] < 150));
    });
}

#[test]
fn g198_section_split_is_one_native_structural_history_step() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "abcd");
        let shared = SharedRichDocModel::new(raw);
        let handle = rich_doc_area_shared(shared.clone()).handle();
        handle.set_caret(DocCaret {
            block: 0,
            pos: BytePos(2),
        });
        let before = handle.edit_state();
        handle
            .edit_characters(
                shared.revision(),
                RunEdit::absolute_flag(RunFormat::Underline, true),
            )
            .unwrap();
        let at = before.selection.caret;
        let created = handle
            .split_section(
                shared.revision(),
                at,
                openapp_text::DocSectionProperties::default(),
            )
            .unwrap();
        assert!(created.changed);
        assert_eq!(shared.borrow_untracked().block_count(), 2);
        assert_eq!(shared.borrow_untracked().sections()[0].id, created.value);
        assert!(handle.pending_format.borrow().is_none());
        assert_ne!(handle.edit_state().selection.caret, at);
        assert!(handle.undo());
        assert_eq!(
            shared.borrow_untracked().paragraph(0).text().as_str(),
            "abcd"
        );
        assert!(shared.borrow_untracked().sections().is_empty());
        assert_eq!(handle.edit_state(), before);
        assert!(handle.redo());
        assert_eq!(shared.borrow_untracked().sections()[0].id, created.value);
        assert_eq!(shared.borrow_untracked().paragraph(1).text().as_str(), "cd");
    });
}

#[cfg(feature = "skia")]
#[test]
fn g198_native_view_uses_variable_paper_stack_and_actual_ax_rows() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::WindowId;
        use openapp_text::{DocSectionBreak, DocSectionProperties};
        use openapp_widget::{Styled as _, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "first");
        let second = raw.push_paragraph(
            "wide native section words fit on one larger paper row",
            RichStyle::plain(),
        );
        let third = raw.push_paragraph("third", RichStyle::plain());
        let setup = PageSetup::default()
            .with_page_width(300.0)
            .with_page_height(200.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0);
        assert!(raw.set_page_setup(setup.clone()));
        let mut wide = setup.clone();
        wide.page_width = 500.0;
        wide.page_height = 260.0;
        for (block, paper) in [(second, wide), (third, setup)] {
            raw.create_section(
                DocAddress::Document {
                    block,
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                },
                DocSectionProperties::default()
                    .with_break_kind(DocSectionBreak::NextPage)
                    .with_page_setup(paper),
            )
            .unwrap();
        }
        let area = rich_doc_area_shared(SharedRichDocModel::new(raw))
            .paged(true)
            .font_size(14.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 420.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            assert_eq!(area.paged_page_count_for_test(), 3);
            let a = area.paged_page_card_rect_for_test(0).unwrap();
            let b = area.paged_page_card_rect_for_test(1).unwrap();
            let c = area.paged_page_card_rect_for_test(2).unwrap();
            let gap = area.presentation.get().page_gap();
            assert_eq!(
                a.size,
                Size {
                    width: 300.0,
                    height: 200.0
                }
            );
            assert_eq!(
                b.size,
                Size {
                    width: 500.0,
                    height: 260.0
                }
            );
            assert_eq!(c.size, a.size);
            assert_eq!(b.origin.y - a.origin.y, 200.0 + gap);
            assert_eq!(c.origin.y - b.origin.y, 260.0 + gap);
            let ax = area
                .current_body_ax_text(&super::preedit_cache::PreeditPublication::Committed)
                .unwrap();
            assert_eq!(
                ax.runs.len(),
                3,
                "AX rows must follow the actual wide native shape, not the uniform narrow index"
            );
            assert!(ax.runs[1].text.starts_with("wide native"));
            assert!(ax.runs[1].bounds.is_some());
        }
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_focus(Some(handle.widget_id().unwrap()));
        h.tick_until_idle();
        handle.set_caret(DocCaret {
            block: 2,
            pos: BytePos(3),
        });
        h.tick_until_idle();
        {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let bounds = area.layout_bounds.get().unwrap();
            let (rect, _) = handle.caret_view_geometry(bounds).unwrap();
            assert!(
                rect.origin.y >= bounds.origin.y
                    && rect.origin.y + rect.size.height <= bounds.origin.y + bounds.size.height
            );
        }
        let _ = h.snapshot();
    });
}

#[cfg(feature = "skia")]
#[test]
fn g195_current_body_uses_fixed_destinations_and_actual_width_shapes() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{UiEvent, WindowId};
        use openapp_text::{PageColumn, PageColumns};
        use openapp_widget::{Styled as _, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), &"one two three four ".repeat(36));
        assert!(raw.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_page_width(320.0)
                .with_page_height(220.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_column_count(2)
                .with_column_gap(20.0)
                .with_columns(PageColumns::Explicit(
                    vec![PageColumn::new(80.0, 20.0), PageColumn::new(180.0, 0.0)].into()
                ))
        ));
        let original = raw.full_text();
        let shared = SharedRichDocModel::new(raw);
        let revision = shared.revision();
        let area = rich_doc_area_shared(shared.clone())
            .paged(true)
            .font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 500.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_focus(Some(handle.widget_id().unwrap()));
        h.tick_until_idle();
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        let (before_pages, first_wide) = {
            let pages = handle.page_layout.borrow();
            (
                pages.pages().len(),
                pages.pages()[0]
                    .slices
                    .iter()
                    .find(|slice| slice.column == 1)
                    .unwrap()
                    .source_start,
            )
        };
        handle.set_caret(DocCaret {
            block: 0,
            pos: BytePos(first_wide + 4),
        });
        h.tick_until_idle();
        let selected = handle.edit_state();
        let marked = "é漢 ".to_owned();
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.clone(),
            cursor: Some((marked.len(), marked.len())),
        });
        h.tick_until_idle();
        let super::preedit_cache::PreeditPublication::Accepted { prepared, caret } =
            handle.current_preedit_read(handle.preedit_wrap_width(700.0))
        else {
            panic!("accepted unequal-width native composition")
        };
        assert_eq!(handle.page_layout.borrow().pages().len(), before_pages);
        assert!(prepared.body_fragments.len() > 2);
        let mut end = 0;
        let mut widths = std::collections::HashSet::new();
        for slice in &prepared.body_fragments {
            if slice.line_count == 0 {
                continue;
            }
            let shape = slice.prepared.as_ref().unwrap().shaped().unwrap();
            assert_eq!(
                shape.line_range(slice.first_line).start,
                end,
                "one exact current-byte stream across fixed native destinations"
            );
            end = shape
                .line_range(slice.first_line + slice.line_count - 1)
                .end;
            widths.insert((slice.column_rect.size.width).to_bits());
        }
        assert_eq!(end, original.len() + marked.len());
        assert_eq!(widths.len(), 2);
        {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let bounds = area.layout_bounds.get().unwrap();
            let tx = area
                .query_core()
                .view_tx_for_preedit(bounds, &prepared)
                .unwrap();
            let (rect, _) = handle.caret_view_geometry(bounds).unwrap();
            let hit = area
                .placed_at_point_in(
                    &tx,
                    &super::preedit_cache::PreeditPublication::Accepted {
                        prepared: Rc::clone(&prepared),
                        caret,
                    },
                    Point::new(rect.origin.x + 0.1, rect.origin.y + rect.size.height * 0.5),
                )
                .unwrap();
            assert_eq!(
                hit.at,
                DocCaret {
                    block: 0,
                    pos: BytePos(first_wide + 4)
                }
            );
            let ax = area
                .current_body_ax_text(&super::preedit_cache::PreeditPublication::Accepted {
                    prepared: Rc::clone(&prepared),
                    caret,
                })
                .unwrap();
            assert!(ax.runs.iter().any(|run| run.text.contains("é漢")));
        }
        let _ = h.snapshot();
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), original);
        h.dispatch_event(&UiEvent::ImeCommit { text: marked });
        h.tick_until_idle();
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(handle.edit_state(), selected);
        assert_eq!(shared.borrow_untracked().full_text(), original);
        handle.select(
            DocCaret::start()..DocCaret {
                block: 0,
                pos: BytePos(original.len()),
            },
        );
        h.tick_until_idle();
        let selected_all = handle.edit_state();
        let short = "é";
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: short.into(),
            cursor: Some((short.len(), short.len())),
        });
        h.tick_until_idle();
        let super::preedit_cache::PreeditPublication::Accepted { prepared, .. } =
            handle.current_preedit_read(handle.preedit_wrap_width(700.0))
        else {
            panic!("accepted short replacement in the same fixed body destinations")
        };
        assert_eq!(
            prepared
                .body_fragments
                .iter()
                .filter(|slice| slice.line_count > 0)
                .count(),
            1,
            "completed current source leaves later fixed destinations blank"
        );
        assert_eq!(
            prepared
                .body_fragments
                .iter()
                .filter(|slice| slice
                    .prepared
                    .as_ref()
                    .unwrap()
                    .shaped()
                    .is_some_and(|shape| slice.owns_caret(
                        shape,
                        BytePos(short.len()),
                        Affinity::Downstream
                    )))
                .count(),
            1,
            "one genuine end caret, without synthetic empty replays at later width changes"
        );
        let _ = h.snapshot();
        h.dispatch_event(&UiEvent::ImeCommit { text: short.into() });
        h.tick_until_idle();
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(handle.edit_state(), selected_all);
        assert_eq!(shared.borrow_untracked().full_text(), original);
    });
}

#[cfg(feature = "skia")]
#[test]
fn g195_current_cell_reflows_through_same_native_progress_at_unequal_widths() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{UiEvent, WindowId};
        use openapp_text::{PageColumn, PageColumns, StyledParagraphCell};
        use openapp_widget::{Styled as _, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.push_table(1, 1);
        let text = "one two three four ".repeat(28);
        assert!(raw.set_table_cell(
            0,
            CellAddr::new(0, 0),
            StyledParagraphCell::with_text_and_breaks(
                &text,
                RichStyle::plain(),
                openapp_text::DocStoredParagraphBreaks::Preserve
            )
        ));
        assert!(raw.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_page_width(320.0)
                .with_page_height(220.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_column_count(2)
                .with_column_gap(20.0)
                .with_columns(PageColumns::Explicit(
                    vec![PageColumn::new(80.0, 20.0), PageColumn::new(180.0, 0.0)].into()
                ))
        ));
        let shared = SharedRichDocModel::new(raw);
        let revision = shared.revision();
        let area = rich_doc_area_shared(shared.clone())
            .paged(true)
            .font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 500.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let ax = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let rect = ax
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::Cell)
            .unwrap()
            .1
            .bounds()
            .unwrap();
        h.click_at(Point::new(rect.x0 as f32 + 7.0, rect.y0 as f32 + 9.0));
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        let selected = handle.edit_state();
        let fixed = handle
            .page_layout
            .borrow()
            .pages()
            .iter()
            .map(|page| page.slices.clone())
            .collect::<Vec<_>>();
        let marked = "漢é ".to_owned();
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.clone(),
            cursor: Some((marked.len(), marked.len())),
        });
        h.tick_until_idle();
        let super::preedit_cache::PreeditPublication::Accepted { prepared, .. } =
            handle.current_preedit_read(handle.preedit_wrap_width(700.0))
        else {
            panic!("accepted unequal native cell composition")
        };
        let super::preedit_cache::PreparedPreeditScope::Cell(current) = &prepared.scope else {
            panic!("same existing cell owner")
        };
        let mut end = 0;
        let mut widths = std::collections::HashSet::new();
        for place in current
            .placements
            .iter()
            .filter(|place| !place.repeated_prefix)
        {
            for piece in &place.paragraphs {
                let shape = &place.cell.paras[piece.paragraph].shaped;
                assert_eq!(shape.line_range(piece.first_line).start, end);
                end = shape
                    .line_range(piece.first_line + piece.line_count - 1)
                    .end;
                widths.insert(place.cell.display_width().to_bits());
            }
        }
        assert_eq!(end, text.len() + marked.len());
        assert_eq!(widths.len(), 2);
        assert_eq!(shared.revision(), revision);
        assert_eq!(
            shared
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            text
        );
        let now = handle.page_layout.borrow();
        assert_eq!(now.pages().len(), fixed.len());
        for (page, expected) in now.pages().iter().zip(&fixed) {
            assert_eq!(page.slices.len(), expected.len());
            for (slice, old) in page.slices.iter().zip(expected) {
                assert_eq!(slice.column, old.column);
                assert_eq!(slice.height, old.height);
                assert_eq!(slice.table_pieces, old.table_pieces);
            }
        }
        drop(now);
        let _ = h.snapshot();
        let ax = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        assert!(ax
            .nodes
            .iter()
            .any(|(_, node)| node.role() == accesskit::Role::TextRun
                && node.value().is_some_and(|value| value.contains("漢é"))));
        h.dispatch_event(&UiEvent::ImeCommit { text: marked });
        h.tick_until_idle();
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(handle.edit_state(), selected);
        assert_eq!(
            shared
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            text
        );
    });
}

#[test]
fn g204_pending_query_captures_each_language_kerning_and_automatic_without_consuming_it() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{DocFormatValue, KerningPolicy, RunLanguageRole as Role};
        for edit in [
            RunEdit::language(Role::Primary, Some("fr-FR".parse().unwrap())),
            RunEdit::language(Role::EastAsian, Some("ja-JP".parse().unwrap())),
            RunEdit::language(Role::Complex, Some("hi-IN".parse().unwrap())),
            RunEdit::language(Role::Primary, None),
            RunEdit::Kerning(Some(KerningPolicy::Disabled)),
            RunEdit::Kerning(None),
        ] {
            let shared = SharedRichDocModel::new(RichDocModel::new());
            let handle = rich_doc_area_shared(shared.clone()).handle();
            let revision = shared.revision();
            handle.edit_characters(revision, edit).unwrap();
            let before = handle.pending_format.borrow().clone();
            let state = handle.edit_state();
            let query = handle.run_format().unwrap();
            let raw = query.insertion_source().unwrap().style().clone();
            assert_eq!(
                query.sample_source(Clone::clone),
                DocFormatValue::Uniform(raw.clone())
            );
            assert!(*handle.pending_format.borrow() == before);
            assert_eq!(handle.edit_state(), state);
            assert_eq!(shared.revision(), revision);
            handle
                .create_character_style(
                    revision,
                    openapp_text::DocCharacterStyle::new("captured pending".into())
                        .with_character(raw.clone()),
                )
                .unwrap();
            assert!(handle.undo());
            assert!(*handle.pending_format.borrow() == before);
            handle.insert_text(shared.revision(), "Ω").unwrap();
            assert_eq!(
                shared
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0)),
                &raw
            );
            assert!(handle.undo());
            assert_eq!(shared.borrow_untracked().full_text(), "");
            assert!(handle.redo());
            assert_eq!(shared.borrow_untracked().full_text(), "Ω");
            let held = shared.try_borrow_mut().unwrap();
            assert!(handle.run_format().is_none());
            drop(held);
        }
    });
}

#[cfg(feature = "skia")]
#[test]
fn g208_real_composition_refuses_objects_and_keeps_its_later_native_commit() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{UiEvent, WindowId};
        use openapp_text::{DocObjectError, DocTransactionError};
        use openapp_widget::WidgetApp;
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let area = rich_doc_area_shared(shared.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        let revision = shared.revision();
        let state = handle.edit_state();
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((2, 2)),
        });
        h.tick_until_idle();
        assert_eq!(shared.borrow_untracked().full_text(), "");
        let ax = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        assert!(
            ax.nodes
                .iter()
                .any(|(_, node)| node.role() == accesskit::Role::TextRun
                    && node.value() == Some("ni")),
            "real current native AX composition is nonvacuous"
        );
        assert!(matches!(
            handle.insert_object_command(revision, Rc::new("payload")),
            Err(DocTransactionError::Rejected(DocObjectError::InputBusy))
        ));
        assert!(handle.insert_object(Rc::new("legacy payload")).is_none());
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        openapp_widgets_testkit::dump(&mut h, "g208-refused-object-current-composition").unwrap();
        h.dispatch_event(&UiEvent::ImeCommit { text: "你".into() });
        h.tick_until_idle();
        assert_eq!(shared.borrow_untracked().full_text(), "你");
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(shared.borrow_untracked().full_text(), "");
    });
}

#[cfg(feature = "skia")]
#[test]
fn g208_object_consumes_real_pending_size_and_replacement_preserves_source_identity() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::WidgetApp;
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let area = rich_doc_area_shared(shared.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        handle
            .edit_characters(shared.revision(), RunEdit::FontSize(Some(31.0)))
            .unwrap();
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "T".into() }.build());
        h.tick_until_idle();
        assert_eq!(
            shared
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .font_size,
            Some(31.0)
        );
        assert!(handle.undo());
        h.tick_until_idle();
        handle
            .edit_characters(shared.revision(), RunEdit::FontSize(Some(31.0)))
            .unwrap();
        let old: Rc<dyn Any> = Rc::new(String::from("old"));
        let id = handle
            .insert_object_command(shared.revision(), old.clone())
            .unwrap()
            .value;
        h.tick_until_idle();
        let at = {
            let m = shared.borrow_untracked();
            m.address_of(openapp_text::ResolvedDocAddress::Document {
                caret: DocCaret::start(),
                affinity: Affinity::Downstream,
            })
            .unwrap()
        };
        let style = shared
            .borrow_untracked()
            .paragraph(0)
            .text()
            .style_at(BytePos(0))
            .clone();
        assert_eq!(style.font_size, Some(31.0));
        handle
            .edit_characters(
                shared.revision(),
                RunEdit::absolute_flag(RunFormat::Underline, false),
            )
            .unwrap();
        let selected = handle.edit_state();
        let pending = handle.pending_format.borrow().clone();
        let next: Rc<dyn Any> = Rc::new(String::from("new"));
        let outcome = handle
            .replace_object_payload(shared.revision(), at, id, next.clone())
            .unwrap();
        assert!(outcome.changed && outcome.value);
        assert_eq!(handle.edit_state(), selected);
        assert!(*handle.pending_format.borrow() == pending);
        assert_eq!(
            shared
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0)),
            &style
        );
        assert_eq!(
            shared.borrow_untracked().object_at_address(at).unwrap().0,
            id
        );
        assert!(Rc::ptr_eq(
            &shared.borrow_untracked().object_at_address(at).unwrap().1,
            &next
        ));
        let revision = shared.revision();
        let noop = handle
            .replace_object_payload(revision, at, id, next.clone())
            .unwrap();
        assert!(!noop.changed && !noop.value);
        assert_eq!(shared.revision(), revision);
        assert!(handle.undo());
        assert!(Rc::ptr_eq(
            &shared.borrow_untracked().object_at_address(at).unwrap().1,
            &old
        ));
        assert!(handle.redo());
        assert!(Rc::ptr_eq(
            &shared.borrow_untracked().object_at_address(at).unwrap().1,
            &next
        ));
        let held = shared.try_borrow_mut().unwrap();
        assert!(handle.insert_object(Rc::new("busy")).is_none());
        drop(held);
        openapp_widgets_testkit::dump(&mut h, "g208-identity-preserving-object-replacement")
            .unwrap();
    });
}

#[cfg(feature = "skia")]
#[test]
fn g202_production_mounted_replay_changes_real_glyph_pixels_and_rejects_missing_pages() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{query::Query, WindowId};
        use openapp_widget::{Sizable as _, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "MMMM readable page");
        assert!(raw.set_page_setup(
            PageSetup::default()
                .with_page_width(240.0)
                .with_page_height(320.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
        ));
        let shared = SharedRichDocModel::new(raw);
        let page = Signal::new(0usize);
        let publish = Rc::new(RefCell::new(None));
        let output = publish.clone();
        let mounted = shared.clone();
        let selected = page.clone();
        let app = WidgetApp::new_once(move || {
            let area = rich_doc_area_shared(mounted)
                .paged(true)
                .width(360.0)
                .height(480.0);
            let handle = area.handle();
            let preview = handle.page_content(selected).width(180.0).height(240.0);
            *output.borrow_mut() = Some(handle);
            WidgetApp::root(crate::row().child(area).child(preview))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 620.0,
            height: 520.0,
        })
        .install(app);
        h.tick_until_idle();
        let handle = publish.borrow().clone().unwrap();
        let id = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .find(Query::of::<RichDocPageContent>())[0];
        let rect = h.widget_bounds(id).unwrap();
        assert!(rect.size.width > 100.0 && rect.size.height > 100.0);
        let pixels = |h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            (0..rect.size.height as u32)
                .flat_map(|y| (0..rect.size.width as u32).map(move |x| (x, y)))
                .map(|(x, y)| h.pixel_at(rect.origin.x as u32 + x, rect.origin.y as u32 + y))
                .collect::<Vec<_>>()
        };
        let before = pixels(&mut h);
        let version = handle.page_content_version(0).unwrap();
        handle
            .replace(
                DocCaret::start()..DocCaret {
                    block: 0,
                    pos: BytePos(4),
                },
                "WWWW",
            )
            .unwrap();
        h.tick_until_idle();
        assert_ne!(version, handle.page_content_version(0).unwrap());
        assert_ne!(before, pixels(&mut h));
        openapp_widgets_testkit::dump(&mut h, "g202-mounted-page-real-glyphs").unwrap();
        let revision = shared.revision();
        handle.select_all();
        h.tick_until_idle();
        let selected = pixels(&mut h);
        handle.set_caret(DocCaret::start());
        h.tick_until_idle();
        assert_eq!(
            selected,
            pixels(&mut h),
            "selection/caret never enter replay"
        );
        assert_eq!(shared.revision(), revision);
        page.set(999);
        h.tick_until_idle();
        let absent = pixels(&mut h);
        assert_ne!(
            absent, selected,
            "unavailable page cannot retain old successful picture"
        );
        page.set(0);
        h.tick_until_idle();
        assert_eq!(pixels(&mut h), selected);
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(pixels(&mut h), before);
    });
}

#[cfg(feature = "skia")]
#[test]
fn g201_completed_lent_field_returns_real_typing_and_separate_native_history() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        use openapp_platform::{query::Query, Key, WindowId};
        use openapp_widget::{Sizable as _, SubmitFocus, SubmitKey, WidgetApp};
        for rtl in [false, true] {
            let mut raw = RichDocModel::new();
            raw.insert_text(DocCaret::start(), "selected body");
            let shared = SharedRichDocModel::new(raw);
            let input = Signal::new(String::from("13"));
            let publish = Rc::new(RefCell::new(None));
            let output = publish.clone();
            let mounted = shared.clone();
            let bound = input.clone();
            let app = WidgetApp::new_once(move || {
                let area = rich_doc_area_shared(mounted).height(280.0);
                let handle = area.handle();
                let input = bound;
                let focus = handle.clone();
                let valid = input.clone();
                let policy = MaybeSignal::computed(move || {
                    // PEEK-IN-SCOPE-OK: a computed MaybeSignal source read at submit time, not a memo; the peek predates the opaque-MaybeSignal rewrite.
                    if valid
                        .peek()
                        .parse::<f32>()
                        .is_ok_and(|v| v.is_finite() && v > 0.0)
                    {
                        focus
                            .widget_id()
                            .map(SubmitFocus::CompleteTo)
                            .unwrap_or(SubmitFocus::Keep)
                    } else {
                        SubmitFocus::Keep
                    }
                });
                let builder = crate::text_field_bound(input.clone())
                    .submit_key(SubmitKey::Enter)
                    .submit_focus(policy);
                let field = builder.handle();
                let apply = handle.clone();
                let _subscription = builder.submitted().subscribe(move |text| {
                    if let Ok(size) = text.parse::<f32>() {
                        if size.is_finite() && size > 0.0 {
                            apply.set_run_font_size(Some(size));
                        }
                    }
                });
                let mut toolbar = crate::toolbar();
                for _ in 0..7 {
                    toolbar = toolbar.child(crate::button("item").width(80.0));
                }
                let toolbar = toolbar.child(builder.build().width(80.0));
                *output.borrow_mut() = Some((handle, field, _subscription));
                WidgetApp::root(crate::column().child(toolbar).child(area))
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 480.0,
                height: 400.0,
            })
            .install(app);
            let stored = publish.borrow();
            let (handle, field, _subscription) = stored.as_ref().unwrap();
            h.app_mut().set_layout_direction(
                WindowId::MAIN,
                if rtl {
                    openapp_geo::LayoutDirection::Rtl
                } else {
                    openapp_geo::LayoutDirection::Ltr
                },
            );
            h.tick_until_idle();
            handle.select_all();
            let more = h
                .find(Query::label("More"))
                .unique_ax()
                .expect("real native toolbar overflow");
            h.click_hit(&more);
            h.tick_until_idle();
            let field_id = field.widget_id().unwrap();
            openapp_widgets_testkit::drive::focus(&mut h, field_id);
            assert_eq!(h.open_popup_count(), 1);
            input.set(String::from("invalid"));
            h.tick_until_idle();
            h.press_key(Key::Enter);
            h.tick_until_idle();
            assert_eq!(h.open_popup_count(), 1);
            assert_eq!(h.focused_widget(), Some(field_id));
            input.set(String::from("13"));
            h.tick_until_idle();
            h.press_key(Key::Enter);
            h.tick_until_idle();
            assert_eq!(h.open_popup_count(), 0);
            assert_eq!(h.focused_widget(), handle.widget_id());
            assert_eq!(handle.caret_format().run_font_size, Some(13.0));
            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
            );
            h.tick_until_idle();
            assert_eq!(shared.borrow_untracked().full_text(), "Z");
            assert!(handle.undo());
            assert_eq!(shared.borrow_untracked().full_text(), "selected body");
            assert_eq!(handle.caret_format().run_font_size, Some(13.0));
            assert!(handle.undo());
            assert_eq!(
                shared
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .font_size,
                None
            );
            h.resize(Size {
                width: 1000.0,
                height: 400.0,
            });
            h.tick_until_idle();
            assert_eq!(field.widget_id(), Some(field_id));
            openapp_widgets_testkit::dump(
                &mut h,
                if rtl {
                    "g201-completed-lending-rtl"
                } else {
                    "g201-completed-lending-ltr"
                },
            )
            .unwrap();
        }
    });
}

#[cfg(feature = "skia")]
#[test]
fn g203_native_topological_perimeter_is_not_repeated_at_internal_row_or_span_cuts() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{query::Query, WindowId};
        use openapp_text::{
            DocCellBorder as Border, DocCellBorders, DocTableBorderDefaults, DocTableEdgeBorders,
        };
        use openapp_widget::{Sizable as _, WidgetApp};
        for merged in [false, true] {
            let mut raw = RichDocModel::new();
            let table = raw.push_table(if merged { 2 } else { 1 }, 1);
            assert!(raw.set_table_cell(
                0,
                CellAddr::new(0, 0),
                openapp_text::StyledParagraphCell::with_text_and_breaks(
                    vec!["native continuation"; 30].join("\n"),
                    RichStyle::plain(),
                    openapp_text::DocStoredParagraphBreaks::Preserve
                )
            ));
            if merged {
                assert!(raw.merge_table_cells(0, openapp_model::CellRect::new(0, 0, 1, 0)));
            }
            assert!(raw.set_page_setup(
                PageSetup::default()
                    .with_page_width(260.0)
                    .with_page_height(180.0)
                    .with_margin_top(20.0)
                    .with_margin_bottom(20.0)
                    .with_margin_left(20.0)
                    .with_margin_right(20.0)
            ));
            let red = Border::Solid {
                color: openapp_paint::Color::rgb(228, 23, 75),
                width: 3.0,
            };
            let blue = Border::Solid {
                color: openapp_paint::Color::rgb(23, 75, 228),
                width: 3.0,
            };
            let edges = DocTableEdgeBorders::default()
                .with_top(red)
                .with_bottom(blue)
                .with_left(Border::None)
                .with_right(Border::None)
                .with_inside_horizontal(Border::None)
                .with_inside_vertical(Border::None);
            raw.set_table_border_fallback(table, Some(DocTableBorderDefaults::Edges(edges)))
                .unwrap();
            let shared = SharedRichDocModel::new(raw);
            let page = Signal::new(0usize);
            let publish = Rc::new(RefCell::new(None));
            let output = publish.clone();
            let model = shared.clone();
            let selected = page.clone();
            let app = WidgetApp::new_once(move || {
                let area = rich_doc_area_shared(model)
                    .paged(true)
                    .width(340.0)
                    .height(300.0);
                let handle = area.handle();
                let thumb = handle.page_content(selected).width(260.0).height(180.0);
                *output.borrow_mut() = Some(handle);
                WidgetApp::root(crate::row().child(area).child(thumb))
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 720.0,
                height: 340.0,
            })
            .install(app);
            h.tick_until_idle();
            let handle = publish.borrow().clone().unwrap();
            let pages = handle
                .with_page_layout(|layout| {
                    layout
                        .pages()
                        .iter()
                        .enumerate()
                        .filter(|(_, page)| {
                            page.slices.iter().any(|slice| slice.table_rows.is_some())
                        })
                        .map(|(index, _)| index)
                        .collect::<Vec<_>>()
                })
                .unwrap();
            assert!(pages.len() > 2, "nonvacuous native fragmented table/span");
            let id = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .find(Query::of::<RichDocPageContent>())[0];
            let rect = h.widget_bounds(id).unwrap();
            let count = |h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>,
                         red: bool| {
                let mut count = 0;
                for y in 0..rect.size.height as u32 {
                    for x in 0..rect.size.width as u32 {
                        let c = h.pixel_at(rect.origin.x as u32 + x, rect.origin.y as u32 + y);
                        if if red {
                            c[0] > 150 && u16::from(c[0]) > 2 * u16::from(c[1]) && c[0] > c[2]
                        } else {
                            c[2] > 150 && u16::from(c[2]) > 2 * u16::from(c[1]) && c[2] > c[0]
                        } {
                            count += 1;
                        }
                    }
                }
                count
            };
            page.set(pages[0]);
            h.tick_until_idle();
            assert!(
                count(&mut h, true) > 10,
                "original top perimeter paints real red"
            );
            assert_eq!(count(&mut h, false), 0);
            page.set(pages[1]);
            h.tick_until_idle();
            assert_eq!(
                count(&mut h, true),
                0,
                "internal source cut must not invent another outer top"
            );
            assert_eq!(count(&mut h, false), 0);
            openapp_widgets_testkit::dump(
                &mut h,
                if merged {
                    "g203-merged-native-middle-cut"
                } else {
                    "g203-row-native-middle-cut"
                },
            )
            .unwrap();
            page.set(*pages.last().unwrap());
            h.tick_until_idle();
            assert_eq!(count(&mut h, true), 0);
            assert!(
                count(&mut h, false) > 10,
                "original final perimeter paints real blue"
            );
            if !merged {
                page.set(pages[1]);
                handle
                    .set_table_border_defaults(
                        shared.revision(),
                        table,
                        Some(
                            DocCellBorders::default()
                                .with_top(red)
                                .with_bottom(blue)
                                .with_left(Border::None)
                                .with_right(Border::None),
                        ),
                    )
                    .unwrap();
                h.tick_until_idle();
                assert!(
                    count(&mut h, true) > 10,
                    "legacy per-cell physical-piece behavior remains unchanged"
                );
                assert!(handle.undo());
                h.tick_until_idle();
                assert_eq!(count(&mut h, true), 0);
            }
        }
    });
}

#[cfg(feature = "skia")]
#[test]
fn g207_native_pagination_resolves_ambient_below_sparse_authored_root() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::WindowId;
        use openapp_text::{DocAmbientDefaults, DocParagraphDefaults, ParagraphStyleField};
        use openapp_widget::{Styled as _, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), &["native line"; 5].join("\n"));
        let shared = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(shared.clone())
            .font_size(18.0)
            .paged(true);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 500.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let height = {
            let index = handle.index.borrow();
            let shape = index.entries()[0].shaped().unwrap();
            assert_eq!(shape.line_count(), 5);
            let (y, height) = shape.line_box(3);
            y + height + shape.line_box(4).1 * 0.25
        };
        handle
            .set_page_setup(
                shared.revision(),
                PageSetup::default()
                    .with_page_width(260.0)
                    .with_page_height(height + 40.0)
                    .with_margin_top(20.0)
                    .with_margin_bottom(20.0)
                    .with_margin_left(20.0)
                    .with_margin_right(20.0),
            )
            .unwrap();
        h.tick_until_idle();
        let windows = || {
            handle
                .with_page_layout(|layout| {
                    layout
                        .pages()
                        .iter()
                        .flat_map(|page| page.slices.iter())
                        .filter(|slice| slice.table_rows.is_none())
                        .map(|slice| slice.line_count)
                        .collect::<Vec<_>>()
                })
                .unwrap()
        };
        assert_eq!(windows(), vec![4, 1]);
        let mut ambient = DocAmbientDefaults::default();
        ambient.paragraph.paragraph.pagination.orphan_lines = 2;
        ambient.paragraph.paragraph.pagination.widow_lines = 2;
        handle
            .set_document_ambient_defaults(shared.revision(), Some(ambient))
            .unwrap();
        h.tick_until_idle();
        assert_eq!(windows(), vec![3, 2]);
        let root = DocParagraphDefaults::default();
        handle
            .set_document_paragraph_defaults(shared.revision(), Some(root.clone()))
            .unwrap();
        h.tick_until_idle();
        assert_eq!(windows(), vec![3, 2]);
        assert_eq!(
            shared
                .borrow_untracked()
                .paragraph(0)
                .props()
                .pagination
                .widow_lines,
            1
        );
        assert!(!shared
            .borrow_untracked()
            .document_paragraph_defaults()
            .unwrap()
            .fields
            .contains(ParagraphStyleField::WidowLines));
        let mut explicit = root;
        explicit.fields.insert(ParagraphStyleField::WidowLines);
        handle
            .set_document_paragraph_defaults(shared.revision(), Some(explicit))
            .unwrap();
        h.tick_until_idle();
        assert_eq!(windows(), vec![4, 1]);
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(windows(), vec![3, 2]);
        assert!(
            h.app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree()
                .nodes
                .len()
                > 1
        );
        openapp_widgets_testkit::dump(&mut h, "g207-native-ambient-pagination-source-ownership")
            .unwrap();
    });
}

#[test]
fn g208_exact_body_cell_region_object_commands_preserve_other_stories_and_reject_stale_borrows() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{
            DocObjectError, DocTransactionError, KerningPolicy, RegionParagraphContent,
            RunLanguageRole,
        };
        for story in 0..3 {
            let mut raw = RichDocModel::new();
            raw.insert_text(DocCaret::start(), "body");
            raw.insert_table_after_block(0, 1, 1);
            let region = raw
                .create_region(vec![RegionParagraphContent::default()
                    .with_text(StyledString::with_text("header", RichStyle::plain()))])
                .unwrap();
            assert!(raw
                .set_page_region(
                    openapp_text::PageRegionRole::Header,
                    Some(
                        openapp_text::PageRegionBinding::new(region)
                            .with_settings(Default::default())
                    )
                )
                .unwrap());
            let at = match story {
                0 => raw
                    .address_of(openapp_text::ResolvedDocAddress::Document {
                        caret: DocCaret::start(),
                        affinity: Affinity::Downstream,
                    })
                    .unwrap(),
                1 => {
                    let t = raw.block(1).as_table().unwrap();
                    DocAddress::Cell {
                        table: t.id(),
                        row: t.row_id(0).unwrap(),
                        col: t.col_id(0).unwrap(),
                        pos: BytePos(0),
                        affinity: Affinity::Downstream,
                    }
                }
                _ => DocAddress::Region {
                    region,
                    block: raw.region(region).unwrap().paragraphs()[0].id(),
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                },
            };
            let shared = SharedRichDocModel::new(raw);
            let handle = rich_doc_area_shared(shared.clone()).handle();
            handle.session.set_selection(DocSelection::new(at));
            let selected = handle.edit_state();
            handle
                .edit_characters(shared.revision(), RunEdit::FontSize(Some(23.0)))
                .unwrap();
            handle
                .edit_characters(
                    shared.revision(),
                    RunEdit::language(RunLanguageRole::Primary, Some("fr-FR".parse().unwrap())),
                )
                .unwrap();
            handle
                .edit_characters(
                    shared.revision(),
                    RunEdit::Kerning(Some(KerningPolicy::Disabled)),
                )
                .unwrap();
            let before = shared.revision();
            let old: Rc<dyn Any> = Rc::new(story);
            let id = handle
                .insert_object_command(before, old.clone())
                .unwrap()
                .value;
            let m = shared.borrow_untracked();
            assert_eq!(m.object_at_address(at).unwrap().0, id);
            let raw = m.format_at(at).unwrap().style().clone();
            assert_eq!(raw.font_size, Some(23.0));
            assert_eq!(raw.kerning, Some(KerningPolicy::Disabled));
            assert_eq!(
                raw.languages
                    .get(RunLanguageRole::Primary)
                    .unwrap()
                    .to_string(),
                "fr-FR"
            );
            if story != 0 {
                assert_eq!(m.paragraph(0).text().as_str(), "body");
            }
            drop(m);
            let revision = shared.revision();
            let state = handle.edit_state();
            assert!(matches!(
                handle.insert_object_command(before, Rc::new("stale")),
                Err(DocTransactionError::StaleRevision { .. })
            ));
            assert_eq!(shared.revision(), revision);
            assert_eq!(handle.edit_state(), state);
            let held = shared.try_borrow_mut().unwrap();
            assert!(matches!(
                handle.insert_object_command(revision, Rc::new("borrowed")),
                Err(DocTransactionError::Borrowed)
            ));
            drop(held);
            let next: Rc<dyn Any> = Rc::new("changed");
            assert!(
                handle
                    .replace_object_payload(revision, at, id, next.clone())
                    .unwrap()
                    .changed
            );
            assert!(Rc::ptr_eq(
                &shared.borrow_untracked().object_at_address(at).unwrap().1,
                &next
            ));
            assert_eq!(
                shared.borrow_untracked().format_at(at).unwrap().style(),
                &raw
            );
            assert!(handle.undo());
            assert!(Rc::ptr_eq(
                &shared.borrow_untracked().object_at_address(at).unwrap().1,
                &old
            ));
            assert!(handle.undo());
            assert_eq!(handle.edit_state(), selected);
            assert!(shared.borrow_untracked().object_at_address(at).is_none());
            assert!(matches!(
                handle.replace_object_payload(shared.revision(), at, id, next),
                Err(DocTransactionError::Rejected(DocObjectError::UnknownObject))
            ));
        }
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let handle = rich_doc_area_shared(shared.clone())
            .read_only(true)
            .handle();
        let revision = shared.revision();
        assert!(matches!(
            handle.insert_object_command(revision, Rc::new("denied")),
            Err(DocTransactionError::EditDenied)
        ));
        assert_eq!(shared.revision(), revision);
        assert!(!handle.undo());
    });
}

#[cfg(feature = "skia")]
#[test]
fn g201_nested_completion_closes_only_its_owner_and_respects_the_remaining_trap() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        use openapp_platform::Key;
        use openapp_widget::{
            Popup, PopupAnchor, PopupWhen, Sizable as _, SubmitFocus, SubmitKey, WidgetApp,
        };
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let outer_open = Signal::new(true);
        let inner_open = Signal::new(false);
        let outer_field = Rc::new(RefCell::new(None));
        let inner_field = Rc::new(RefCell::new(None));
        let published = Rc::new(RefCell::new(None));
        let target = Signal::new(None::<openapp_geo::WidgetId>);
        let outer_publication = outer_field.clone();
        let inner_publication = inner_field.clone();
        let output = published.clone();
        let model = shared.clone();
        let outer = outer_open.clone();
        let inner = inner_open.clone();
        let destination = target.clone();
        let app = WidgetApp::new_once(move || {
            let area = rich_doc_area_shared(model);
            let document = area.handle();
            *output.borrow_mut() = Some(document.clone());
            let host = PopupWhen::from_popup(outer, move || {
                let document = document.clone();
                let focus = MaybeSignal::computed(move || {
                    document
                        .widget_id()
                        .map(SubmitFocus::CompleteTo)
                        .unwrap_or(SubmitFocus::Keep)
                });
                let field = crate::text_field_bound(Signal::new(String::from("outer")))
                    .submit_key(SubmitKey::Enter)
                    .submit_focus(focus);
                *outer_publication.borrow_mut() = Some(field.handle());
                let inner_publication = inner_publication.clone();
                let destination = destination.clone();
                let nested = PopupWhen::from_popup(inner.clone(), move || {
                    // PEEK-IN-SCOPE-OK: a computed MaybeSignal source read at submit time, not a memo; the peek predates the opaque-MaybeSignal rewrite.
                    let destination = destination.clone();
                    let focus = MaybeSignal::computed(move || {
                        destination
                            .peek()
                            .map(SubmitFocus::CompleteTo)
                            .unwrap_or(SubmitFocus::Keep)
                    });
                    let field = crate::text_field_bound(Signal::new(String::from("inner")))
                        .submit_key(SubmitKey::Enter)
                        .submit_focus(focus);
                    *inner_publication.borrow_mut() = Some(field.handle());
                    Popup::new(field.build().width(150.0))
                        .anchor(PopupAnchor::AtPoint(Point::new(250.0, 90.0)))
                        .autofocus()
                });
                Popup::new(
                    crate::column()
                        .child(field.build().width(150.0))
                        .child(nested),
                )
                .anchor(PopupAnchor::AtPoint(Point::new(30.0, 30.0)))
                .autofocus()
            });
            WidgetApp::root(crate::column().child(area).child(host))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .install(app);
        h.tick_until_idle();
        let document = published.borrow().clone().unwrap();
        let outer_id = outer_field.borrow().as_ref().unwrap().widget_id().unwrap();
        openapp_widgets_testkit::drive::focus(&mut h, outer_id);
        inner_open.set(true);
        h.tick_until_idle();
        let inner_id = inner_field.borrow().as_ref().unwrap().widget_id().unwrap();
        openapp_widgets_testkit::drive::focus(&mut h, inner_id);
        assert_eq!(h.open_popup_count(), 2);
        target.set(document.widget_id());
        h.press_key(Key::Enter);
        h.tick_until_idle();
        assert_eq!(
            h.open_popup_count(),
            2,
            "an accepted action cannot escape the enclosing live trap"
        );
        assert_eq!(h.focused_widget(), Some(inner_id));
        target.set(Some(outer_id));
        h.press_key(Key::Enter);
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 1);
        assert_eq!(h.focused_widget(), Some(outer_id));
        assert!(outer_open.peek());
        assert!(!inner_open.peek());
        h.press_key(Key::Enter);
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 0);
        assert_eq!(h.focused_widget(), document.widget_id());
        outer_open.set(true);
        h.tick_until_idle();
        let outer_id = outer_field.borrow().as_ref().unwrap().widget_id().unwrap();
        openapp_widgets_testkit::drive::focus(&mut h, outer_id);
        inner_open.set(true);
        h.tick_until_idle();
        h.press_key(Key::Escape);
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 1);
        assert_eq!(h.focused_widget(), Some(outer_id));
        h.press_key(Key::Escape);
        h.tick_until_idle();
        assert_eq!(h.open_popup_count(), 0);
        assert_eq!(h.focused_widget(), document.widget_id());
        openapp_widgets_testkit::dump(&mut h, "g201-nested-completion-and-trap-control").unwrap();
    });
}

#[test]
fn g209_whole_link_command_preserves_pending_view_and_one_undo_and_refuses_foreign() {
    openapp_widgets_testkit::on_main(|| {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "whole link tail");
        let id = m.block(0).id();
        let point = |pos| DocAddress::Document {
            block: id,
            pos: BytePos(pos),
            affinity: Affinity::Downstream,
        };
        m.edit_runs(
            DocSelection::new(point(10)).with_anchor(Some(point(0))),
            RunEdit::Link(Some("old".into())),
        )
        .unwrap();
        let shared = SharedRichDocModel::new(m);
        let area = rich_doc_area_shared(shared.clone());
        let h = area.handle();
        h.set_caret(DocCaret {
            block: 0,
            pos: BytePos(4),
        });
        h.edit_characters(
            shared.revision(),
            RunEdit::absolute_flag(RunFormat::Bold, true),
        )
        .unwrap();
        let pending = h.pending_format.borrow().clone();
        let state = h.edit_state();
        let target = h.committed_link_target().unwrap();
        let other = rich_doc_area_shared(SharedRichDocModel::new(RichDocModel::new())).handle();
        assert!(other
            .edit_link_target(&target, Some("foreign".into()))
            .is_err());
        assert!(
            h.edit_link_target(&target, Some("new".into()))
                .unwrap()
                .changed
        );
        assert_eq!(h.edit_state(), state);
        assert!(*h.pending_format.borrow() == pending);
        assert_eq!(shared.borrow_untracked().full_text(), "whole link tail");
        assert!(h.edit_link_target(&target, None).is_err());
        assert!(h.undo());
        assert_eq!(
            shared
                .borrow_untracked()
                .committed_link_at(point(4))
                .unwrap()
                .destination(),
            "old"
        );
        assert!(h.redo());
        assert_eq!(
            shared
                .borrow_untracked()
                .committed_link_at(point(4))
                .unwrap()
                .destination(),
            "new"
        );
    });
}
#[test]
fn g216_g217_closed_table_source_commands_are_atomic_preserve_policy_and_redo() {
    openapp_widgets_testkit::on_main(|| {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "body");
        let table = m.push_table(2, 2);
        let shared = SharedRichDocModel::new(m);
        let h = rich_doc_area_shared(shared.clone()).handle();
        let state = h.edit_state();
        h.edit_characters(
            shared.revision(),
            RunEdit::absolute_flag(RunFormat::Underline, false),
        )
        .unwrap();
        let pending = h.pending_format.borrow().clone();
        assert!(
            h.set_table_sizing(
                shared.revision(),
                table,
                openapp_text::TableSizing::Fill,
                &[1.0, 500.0]
            )
            .unwrap()
            .changed
        );
        let raw = shared
            .borrow_untracked()
            .blocks()
            .find(|b| b.id() == table)
            .unwrap()
            .as_table()
            .unwrap()
            .geometry_source();
        assert_eq!(h.edit_state(), state);
        assert!(*h.pending_format.borrow() == pending);
        assert!(
            !h.restore_table_geometry(shared.revision(), table, &raw)
                .unwrap()
                .changed
        );
        assert!(h.undo());
        let version = shared.revision();
        assert!(h.set_table_offset(version - 1, table, 20.0).is_err());
        assert!(h.set_table_offset(version, table, f32::NAN).is_err());
        assert_eq!(shared.revision(), version);
        assert!(h.redo());
        assert!(
            h.set_table_offset(shared.revision(), table, 30.0)
                .unwrap()
                .changed
        );
        let next = shared
            .borrow_untracked()
            .blocks()
            .find(|b| b.id() == table)
            .unwrap()
            .as_table()
            .unwrap()
            .geometry_source();
        assert_eq!(next.widths, raw.widths);
        assert_eq!(next.sizing, raw.sizing);
        assert_eq!(next.x_offset, 30.0);
    });
}

#[test]
fn g210_navigation_survives_unfocused_preparation_and_cancels_on_newer_placement() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        use openapp_widget::{Sizable as _, WidgetApp};
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "head");
        for _ in 0..80 {
            m.push_paragraph("native distant target", RichStyle::plain());
        }
        let target = DocAddress::Document {
            block: m.block(80).id(),
            pos: BytePos(5),
            affinity: Affinity::Downstream,
        };
        let bookmark = m.create_bookmark("last", target).unwrap();
        let shared = SharedRichDocModel::new(m);
        let area = rich_doc_area_shared(shared.clone()).height(220.0);
        let handle = area.handle();
        let controller = handle.controller.clone();
        let builder = crate::text_area_bound(Signal::new(String::new()));
        let field_handle = builder.handle();
        let field = builder.build().height(50.0);
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || {
            WidgetApp::root(crate::column().child(area).child(field))
        }));
        h.tick_until_idle();
        openapp_widgets_testkit::drive::focus(&mut h, field_handle.widget_id().unwrap());
        h.tick_until_idle();
        let version = shared.revision();
        handle.go_to_reference(bookmark).unwrap();
        h.tick_until_idle();
        assert_eq!(handle.edit_state().selection.caret, target);
        assert_eq!(shared.revision(), version);
        assert!(handle.explicit_reveal.get().is_some());
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        h.tick_until_idle();
        let caret = handle.caret_rect_signal().peek().unwrap();
        let offset = controller.offset_signal().peek();
        let viewport = controller.viewport_size_signal().peek();
        assert!(
            caret.origin.y >= offset.y - 1.0
                && caret.origin.y + caret.size.height <= offset.y + viewport.height + 1.0
        );
        assert!(handle.explicit_reveal.get().is_none());
        assert!(!handle.undo());
        handle.go_to_reference(bookmark).unwrap();
        handle.set_caret(DocCaret::start());
        assert!(handle.explicit_reveal.get().is_none());
        openapp_widgets_testkit::dump(&mut h, "g210-explicit-navigation-unfocused").unwrap();
    });
}
#[test]
fn g218_prepared_fit_table_receipts_and_native_offset_drag_keep_policy_and_cancel() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{Key, WindowId};
        use openapp_widget::WidgetApp;
        struct Move;
        impl DocChromeLayer for Move {
            fn z(&self) -> ChromeZ {
                ChromeZ::Overlay
            }
            fn rect(&self, ctx: &ChromeAnchor) -> Option<Rect<Local>> {
                let ChromeAnchor::Fragment(ctx) = ctx else {
                    return None;
                };
                let rect = ctx.table.as_ref()?.rect;
                Some(Rect::new(rect.origin.x, rect.origin.y, 16.0, 16.0))
            }
            fn paint(
                &self,
                _: &mut openapp_paint::LocalPaintScope<'_>,
                _: &ChromeAnchor,
                _: Rect<Local>,
            ) {
            }
            fn begin(&self, _: &DocDragRequest, _: &ChromeAnchor, _: Rect<Local>) -> bool {
                false
            }
            fn table_move(&self, _: &DocDragRequest, _: &ChromeAnchor, _: Rect<Local>) -> bool {
                true
            }
        }
        let mut m = RichDocModel::new();
        let table = m.push_table(2, 2);
        let at = m.blocks().position(|b| b.id() == table).unwrap();
        assert!(m.set_table_cell(
            at,
            CellAddr::new(0, 0),
            openapp_text::StyledParagraphCell::with_text_and_breaks(
                "fit",
                RichStyle::plain(),
                openapp_text::DocStoredParagraphBreaks::Preserve
            )
        ));
        assert!(m.set_table_sizing(at, openapp_text::TableSizing::FitContent, &[19.0, 37.0]));
        let original = m.block(at).as_table().unwrap().geometry_source();
        let shared = SharedRichDocModel::new(m);
        let area = rich_doc_area_shared(shared.clone()).chrome_layer(Move);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let receipt = handle.prepared_table_fragments(table).pop().unwrap();
        let held = shared.try_borrow_mut().unwrap();
        assert!(handle.prepared_table_fragments(table).is_empty());
        drop(held);
        assert_eq!(receipt.cells().len(), 4);
        assert!(receipt.rect.size.width < 300.0);
        assert!(!receipt.border_ink(Color::rgb(11, 22, 33)).is_empty());
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        let bounds = h.widget_bounds(root).unwrap();
        let press = Point::new(
            bounds.origin.x + receipt.rect.origin.x + 6.0,
            bounds.origin.y + receipt.rect.origin.y + 6.0,
        );
        let end = Point::new(press.x + 40.0, press.y);
        h.dispatch_event(&openapp_widgets_testkit::events::MouseDown::new(press).build());
        h.dispatch_event(&openapp_widgets_testkit::events::MouseMove::new(end).build());
        h.tick_until_idle();
        h.dispatch_event(&openapp_widgets_testkit::events::MouseUp::new(end).build());
        h.tick_until_idle();
        let read = || {
            shared
                .borrow_untracked()
                .blocks()
                .find(|b| b.id() == table)
                .unwrap()
                .as_table()
                .unwrap()
                .geometry_source()
        };
        let moved = read();
        assert_eq!(moved.sizing, original.sizing);
        assert_eq!(moved.widths, original.widths);
        assert!((moved.x_offset - 40.0).abs() < 0.01);
        assert!(handle.undo());
        assert_eq!(read(), original);
        assert!(handle.redo());
        assert_eq!(read(), moved);
        let receipt = handle.prepared_table_fragments(table).pop().unwrap();
        let press = Point::new(
            bounds.origin.x + receipt.rect.origin.x + 6.0,
            bounds.origin.y + receipt.rect.origin.y + 6.0,
        );
        let next = Point::new(press.x + 20.0, press.y);
        h.dispatch_event(&openapp_widgets_testkit::events::MouseDown::new(press).build());
        h.dispatch_event(&openapp_widgets_testkit::events::MouseMove::new(next).build());
        h.tick_until_idle();
        h.press_key(Key::Escape);
        h.tick_until_idle();
        assert_eq!(read(), moved);
        assert!(handle.undo());
        assert_eq!(read(), original);
        openapp_widgets_testkit::dump(&mut h, "g218-native-table-move-receipt").unwrap();
    });
}

#[test]
fn g209_same_destination_is_quiet_even_when_link_is_inherited() {
    openapp_widgets_testkit::on_main(|| {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "link");
        let mut style = {
            let mut sync_fixture = openapp_text::DocParagraphStyle::new("link inheritance".into());
            sync_fixture.paragraph = Default::default();
            sync_fixture.tab_stops = Default::default();
            sync_fixture.character = RichStyle::plain();
            sync_fixture
        };
        style.character.link = Some("inherited".into());
        let id = m.create_paragraph_style(style).unwrap();
        let at = DocSelection::new(DocAddress::Document {
            block: m.block(0).id(),
            pos: BytePos(1),
            affinity: Affinity::Downstream,
        })
        .with_anchor(None);
        m.bind_paragraph_style(at, Some(&id)).unwrap();
        let shared = SharedRichDocModel::new(m);
        let h = rich_doc_area_shared(shared.clone()).handle();
        h.set_caret(DocCaret {
            block: 0,
            pos: BytePos(1),
        });
        let target = h.committed_link_target().unwrap();
        let before = shared.revision();
        assert!(
            !h.edit_link_target(&target, Some("inherited".into()))
                .unwrap()
                .changed
        );
        assert_eq!(shared.revision(), before);
        assert!(!h.undo());
    });
}

#[test]
fn g218_paged_table_receipts_use_each_width_qualified_native_fragment() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::WidgetApp;
        let mut m = RichDocModel::new();
        let table = m.push_table(4, 1);
        let at = m.blocks().position(|b| b.id() == table).unwrap();
        for row in 0..4 {
            assert!(m.set_table_cell(
                at,
                CellAddr::new(row, 0),
                openapp_text::StyledParagraphCell::with_text_and_breaks(
                    "original source across unequal destinations ".repeat(5),
                    RichStyle::plain(),
                    openapp_text::DocStoredParagraphBreaks::Preserve
                )
            ));
        }
        assert!(m.set_table_sizing(at, openapp_text::TableSizing::FitContent, &[37.0]));
        assert!(m.set_page_setup(
            (openapp_text::PageSetup::default())
                .with_page_width(320.0)
                .with_page_height(220.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
                .with_margin_top(20.0)
                .with_margin_bottom(20.0)
                .with_columns(openapp_text::PageColumns::Explicit(
                    vec![
                        openapp_text::PageColumn::new(80.0, 20.0),
                        openapp_text::PageColumn::new(180.0, 0.0)
                    ]
                    .into()
                ))
        ));
        let shared = SharedRichDocModel::new(m);
        let area = rich_doc_area_shared(shared.clone()).paged(true);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 500.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let receipts = handle.prepared_table_fragments(table);
        assert!(receipts
            .iter()
            .all(|receipt| receipt.source_revision == shared.revision()
                && receipt.preparation_epoch.is_some()
                && receipt.cells().iter().all(|cell| cell.original.is_some())));
        let rects = handle.block_rects(table);
        assert_eq!(receipts.len(), rects.len());
        assert!(receipts.len() >= 2);
        let mut widths = Vec::new();
        for (receipt, fragment) in receipts.iter().zip(rects) {
            assert_eq!(receipt.table(), table);
            assert_eq!(receipt.page(), fragment.page);
            assert!((receipt.rect.size.width - fragment.rect.size.width).abs() < 0.01);
            assert!(!receipt.cells().is_empty());
            widths.push(receipt.rect.size.width);
        }
        assert!(
            widths.iter().any(|w| (*w - 80.0).abs() < 0.01)
                && widths.iter().any(|w| (*w - 180.0).abs() < 0.01),
            "actual narrow and wide native fragments must both be projected: {widths:?}"
        );
        assert_eq!(
            shared
                .borrow_untracked()
                .block(at)
                .as_table()
                .unwrap()
                .geometry_source()
                .sizing,
            openapp_text::TableSizing::FitContent
        );
        openapp_widgets_testkit::dump(&mut h, "g218-width-qualified-table-fragments").unwrap();
    });
}

#[test]
fn g230_closed_story_plan_preserves_pending_and_has_one_native_property_undo() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{
            DocSectionStoryBinding, DocSectionStoryPlan, DocSectionStorySource, PageRegionRole,
        };
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "body");
        let address = DocAddress::Document {
            block: raw.block(0).id(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        let section = raw.create_section(address, Default::default()).unwrap();
        let shared = SharedRichDocModel::new(raw);
        let handle = rich_doc_area_shared(shared.clone()).handle();
        handle
            .edit_characters(shared.revision(), RunEdit::FontSize(Some(31.0)))
            .unwrap();
        let pending = handle.pending_format.borrow().clone();
        let state = handle.edit_state();
        let grid = handle.cell_selection.peek();
        let sources = handle
            .author_section_stories(shared.revision(), {
                let mut sync_fixture = DocSectionStoryPlan::default();
                sync_fixture.sources = vec![DocSectionStorySource::Blank];
                sync_fixture.bindings = vec![DocSectionStoryBinding::new(
                    section.clone(),
                    PageRegionRole::Footer,
                    None,
                    0,
                    Default::default(),
                )];
                sync_fixture
            })
            .unwrap()
            .value;
        assert_eq!(sources.len(), 1);
        assert!(*handle.pending_format.borrow() == pending);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(handle.cell_selection.peek(), grid);
        let region = sources[0].id();
        assert!(shared.borrow_untracked().region(region).is_some());
        assert!(handle.undo());
        assert!(shared.borrow_untracked().region(region).is_none());
        assert!(!handle.undo());
        assert!(handle.redo());
        assert_eq!(
            shared.borrow_untracked().region_source(region),
            Some(sources[0].clone())
        );
        handle.insert_text(shared.revision(), "X").unwrap();
        assert_eq!(
            shared
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .font_size,
            Some(31.0)
        );
    });
}
#[cfg(feature = "skia")]
#[test]
fn g230_g231_real_ime_refuses_authorship_and_quiet_reveal_keeps_all_input_owners() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{
            DocSectionStoryBinding, DocSectionStoryPlan, DocSectionStorySource, PageRegionRole,
        };
        use openapp_widget::{Styled as _, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "body");
        raw.push_table(30, 1);
        for row in 0..30 {
            assert!(raw.set_table_cell(
                1,
                CellAddr::new(row, 0),
                openapp_text::StyledParagraphCell::with_text_and_breaks(
                    format!("row {row} heading"),
                    RichStyle::plain(),
                    openapp_text::DocStoredParagraphBreaks::Preserve
                )
            ));
        }
        assert!(raw.set_page_setup(
            (openapp_text::PageSetup::default())
                .with_page_width(300.0)
                .with_page_height(210.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
                .with_margin_top(20.0)
                .with_margin_bottom(20.0)
        ));
        let section = raw
            .create_section(
                DocAddress::Document {
                    block: raw.block(0).id(),
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                },
                {
                    let mut sync_fixture = openapp_text::DocSectionProperties::default();
                    sync_fixture.page_setup = raw.page_setup();
                    sync_fixture
                },
            )
            .unwrap();
        let target = raw
            .address_of(openapp_text::ResolvedDocAddress::Cell {
                caret: openapp_text::CellCaret::new(1, 29, 0, BytePos(4)),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let shared = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(shared.clone())
            .paged(true)
            .font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 320.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        h.tick_until_idle();
        handle
            .edit_characters(shared.revision(), RunEdit::FontSize(Some(31.0)))
            .unwrap();
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((2, 2)),
        });
        h.tick_until_idle();
        assert!(handle.preedit.is_active());
        let receipt = handle.view_target(target).unwrap();
        let revision = shared.revision();
        let state = handle.edit_state();
        let pending = handle.pending_format.borrow().clone();
        let checkpoint = handle.history_checkpoint();
        let grid = handle.cell_selection.peek();
        let text = shared.borrow_untracked().full_text();
        assert!(handle
            .author_section_stories(revision, {
                let mut sync_fixture = DocSectionStoryPlan::default();
                sync_fixture.sources = vec![DocSectionStorySource::Blank];
                sync_fixture.bindings = vec![DocSectionStoryBinding::new(
                    section,
                    PageRegionRole::Footer,
                    None,
                    0,
                    Default::default(),
                )];
                sync_fixture
            })
            .is_err());
        let expected = handle
            .addressed_view_band(target)
            .expect("original later-row native line");
        assert!(expected.origin.y > 400.0);
        handle.reveal_view_target(&receipt).unwrap();
        h.tick_until_idle();
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        assert!(*handle.pending_format.borrow() == pending);
        assert_eq!(handle.history_checkpoint(), checkpoint);
        assert_eq!(handle.cell_selection.peek(), grid);
        assert_eq!(shared.borrow_untracked().full_text(), text);
        assert!(handle.preedit.is_active());
        let offset = handle.controller.offset_signal().peek();
        assert!(offset.y > 0.0);
        assert!(
            offset.y <= expected.origin.y
                && offset.y + handle.controller.viewport_size_signal().peek().height
                    >= expected.origin.y
        );
        openapp_widgets_testkit::dump(&mut h, "g230-g231-native-quiet-reveal-with-ime").unwrap();
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((2, 2)),
        });
        h.tick_until_idle();
        assert!(
            handle.explicit_reveal.get().unwrap().2.is_some(),
            "an identical platform update keeps the explicit quiet view"
        );
        assert_eq!(handle.controller.offset_signal().peek(), offset);
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((1, 1)),
        });
        h.tick_until_idle();
        assert!(
            handle.explicit_reveal.get().is_none(),
            "a native cursor-only update also resumes caret follow"
        );
        handle.reveal_view_target(&receipt).unwrap();
        h.tick_until_idle();
        assert!(handle.explicit_reveal.get().unwrap().2.is_some());
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "nihao".into(),
            cursor: Some((5, 5)),
        });
        h.tick_until_idle();
        assert!(
            handle.explicit_reveal.get().is_none(),
            "later native input resumes normal caret follow"
        );
        let caret = handle.caret_band().unwrap();
        let resumed = handle.controller.offset_signal().peek();
        let viewport = handle.controller.viewport_size_signal().peek();
        assert!(
            resumed.y <= caret.origin.y
                && resumed.y + viewport.height >= caret.origin.y + caret.size.height
        );
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(handle.history_checkpoint(), checkpoint);
        assert!(*handle.pending_format.borrow() == pending);
        assert_eq!(shared.borrow_untracked().full_text(), text);
        assert!(handle.preedit.is_active());
        h.commit("你");
        h.tick_until_idle();
        assert!(shared.borrow_untracked().full_text().contains('你'));
        assert!(handle.reveal_view_target(&receipt).is_err());
    });
}
#[cfg(feature = "skia")]
#[test]
fn g231_addressed_reveal_refuses_foreign_stale_borrowed_unmounted_and_preserves_selection() {
    openapp_widgets_testkit::on_main(|| {
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let area = rich_doc_area_shared(shared.clone()).paged(true);
        let handle = area.handle();
        let address = handle.edit_state().selection.caret;
        let receipt = handle.view_target(address).unwrap();
        let state = handle.edit_state();
        let history = handle.history_checkpoint();
        assert!(handle.reveal_view_target(&receipt).is_err());
        let foreign = rich_doc_area_shared(SharedRichDocModel::new(RichDocModel::new())).handle();
        assert!(foreign.reveal_view_target(&receipt).is_err());
        {
            let _writer = shared.borrow_mut();
            assert!(handle.reveal_view_target(&receipt).is_err());
        }
        assert_eq!(handle.edit_state(), state);
        assert_eq!(handle.history_checkpoint(), history);
        handle.insert_text(shared.revision(), "changed").unwrap();
        assert!(handle.reveal_view_target(&receipt).is_err());
    });
}

#[cfg(feature = "pdf")]
#[test]
fn g225_g229_native_pdf_keeps_zero_shared_context_and_suppressed_padding_paper() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_paint::pdf::{PdfMetadata, PdfOptions};
        use openapp_text::{
            DocFieldKind, DocFieldNumberFormat, DocSectionBlankRegions as Blank,
            DocSectionBreak as Break, DocSectionCounterStart as Start, DocSectionNumbering,
            DocSectionProperties, NumberStyle, PageRegionBinding, PageRegionRole,
            PageRegionSettings, RegionParagraphContent,
        };
        let output = std::env::var_os("OPENAPP_DUMP_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::env::temp_dir().join(format!("g225-pdf-{}", std::process::id()))
            });
        std::fs::create_dir_all(&output).unwrap();
        for continuous in [false, true] {
            for suppress in [false, true] {
                if continuous && suppress {
                    continue;
                }
                let mut m = RichDocModel::new();
                let setup = (openapp_text::PageSetup::default())
                    .with_page_width(400.0)
                    .with_page_height(300.0)
                    .with_margin_top(40.0)
                    .with_margin_bottom(40.0)
                    .with_margin_left(40.0)
                    .with_margin_right(40.0);
                assert!(m.set_page_setup(setup.clone()));
                m.insert_text(DocCaret::start(), "Original front target");
                m.push_paragraph("Original next section ", RichStyle::plain());
                let at = |m: &RichDocModel, block| DocAddress::Document {
                    block: m.block(block).id(),
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                };
                m.create_section(at(&m, 0), {
                    let mut sync_fixture = DocSectionProperties::default();
                    sync_fixture.page_setup = setup.clone();
                    sync_fixture.page_numbering = Some({
                        let mut sync_fixture = DocSectionNumbering::default();
                        sync_fixture.start = Start::Restart(if continuous { 4 } else { 0 });
                        sync_fixture.style = NumberStyle::LowerRoman;
                        sync_fixture
                    });
                    sync_fixture
                })
                .unwrap();
                m.create_section(at(&m, 1), {
                    let mut sync_fixture = DocSectionProperties::default();
                    sync_fixture.page_setup = setup;
                    sync_fixture.break_kind = if continuous {
                        Break::Continuous
                    } else {
                        Break::OddPage
                    };
                    sync_fixture.page_numbering = Some({
                        let mut sync_fixture = DocSectionNumbering::default();
                        sync_fixture.start = if continuous {
                            Start::Restart(7)
                        } else {
                            Start::Continue
                        };
                        sync_fixture.style = NumberStyle::Decimal;
                        sync_fixture
                    });
                    sync_fixture.blank_regions = if suppress {
                        Blank::SuppressAutomaticPadding
                    } else {
                        Blank::Preserve
                    };
                    sync_fixture
                })
                .unwrap();
                let target = m.create_bookmark("original front", at(&m, 0)).unwrap();
                let (after, _) = m
                    .insert_field_selection(
                        DocSelection::new(at(&m, 1)).with_anchor(None),
                        DocFieldKind::PageNumber,
                    )
                    .unwrap();
                m.insert_page_reference_selection(
                    after,
                    target,
                    openapp_text::DocPageReferenceDisplay::Number,
                    None,
                )
                .unwrap();
                let mut text = StyledString::with_text(" / ", RichStyle::plain());
                text.insert_object(
                    BytePos(0),
                    RichDocModel::stored_field_payload(DocFieldKind::PageNumber, None).unwrap(),
                );
                text.insert_object(
                    BytePos(text.as_str().len()),
                    RichDocModel::stored_total_pages_payload(
                        DocFieldNumberFormat::OccurrencePrintedStyle,
                    ),
                );
                let region = m
                    .create_region(vec![{
                        let mut sync_fixture = RegionParagraphContent::default();
                        sync_fixture.text = text;
                        sync_fixture
                    }])
                    .unwrap();
                m.set_page_region(
                    PageRegionRole::Footer,
                    Some({
                        let mut sync_fixture = PageRegionBinding::new(region);
                        sync_fixture.settings = {
                            let mut sync_fixture = PageRegionSettings::default();
                            sync_fixture.edge_distance = 16.0;
                            sync_fixture.body_gap = 8.0;
                            sync_fixture
                        };
                        sync_fixture
                    }),
                )
                .unwrap();
                let style = RichDocPdfStyle {
                    page_numbers: None,
                    text: TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
                    computed: openapp_style::ComputedStyle::root_default(),
                    theme: openapp_style::Theme::light(),
                    direction: openapp_geo::LayoutDirection::Ltr,
                    field_labels: Default::default(),
                    block_gap: 8.0,
                    table_rule: openapp_widget::HairlineStyle::new(),
                };
                let revision = m.version();
                let snapshot =
                    RichDocPdfSnapshot::prepare(&m, style, &EmbedRendererRegistry::new(), None)
                        .unwrap()
                        .with_points_per_unit(0.75)
                        .unwrap();
                assert_eq!(snapshot.pages().len(), if continuous { 1 } else { 3 });
                assert_eq!(m.version(), revision);
                if !continuous {
                    assert!(snapshot.pages()[1].is_automatic_padding());
                    assert_eq!(
                        snapshot.pages()[1]
                            .region_layout(PageRegionRole::Footer)
                            .is_none(),
                        suppress
                    );
                }
                let label = if continuous {
                    "g228-continuous"
                } else if suppress {
                    "g229-suppress"
                } else {
                    "g229-preserve"
                };
                drop(m);
                let bytes = snapshot
                    .to_bytes(
                        &{
                            let mut sync_fixture = PdfMetadata::default();
                            sync_fixture.title = label.into();
                            sync_fixture
                        },
                        PdfOptions::default(),
                        PdfFontPolicy::RejectUnresolved,
                    )
                    .unwrap();
                std::fs::write(output.join(format!("{label}.pdf")), bytes).unwrap();
                std::fs::write(output.join(format!("{label}-expected.json")),serde_json::to_vec_pretty(&serde_json::json!({"pages":if continuous{1}else{3},"page_size":[300.0,225.0],"continuous":continuous,"suppress":suppress,"native_points_per_unit":0.75})).unwrap()).unwrap();
            }
        }
    });
}

#[cfg(feature = "skia")]
#[test]
fn g231_quiet_exact_continued_cell_line_uses_native_columns_zoom_and_direction() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::{Styled as _, WidgetApp};
        for rtl in [false, true] {
            for zoom in [1.0, 1.75] {
                let mut raw = RichDocModel::new();
                raw.insert_text(DocCaret::start(), "body selection stays here");
                raw.push_table(1, 1);
                let content = (0..60)
                    .map(|i| format!("line {i:02}\n"))
                    .collect::<String>();
                assert!(raw.set_table_cell(
                    1,
                    CellAddr::new(0, 0),
                    openapp_text::StyledParagraphCell::with_text_and_breaks(
                        &content,
                        RichStyle::plain(),
                        openapp_text::DocStoredParagraphBreaks::Preserve
                    )
                ));
                assert!(raw.set_page_setup(
                    (openapp_text::PageSetup::default())
                        .with_page_width(420.0)
                        .with_page_height(220.0)
                        .with_margin_left(20.0)
                        .with_margin_right(20.0)
                        .with_margin_top(20.0)
                        .with_margin_bottom(20.0)
                        .with_column_count(2)
                        .with_column_gap(20.0)
                ));
                let byte = content.find("line 50").unwrap();
                let address = raw
                    .address_of(openapp_text::ResolvedDocAddress::Cell {
                        caret: openapp_text::CellCaret::new(1, 0, 0, BytePos(byte)),
                        affinity: Affinity::Downstream,
                    })
                    .unwrap();
                let shared = SharedRichDocModel::new(raw);
                let area = rich_doc_area_shared(shared.clone())
                    .paged(true)
                    .page_zoom(zoom)
                    .font_size(14.0);
                let handle = area.handle();
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 640.0,
                    height: 330.0,
                })
                .install(WidgetApp::new_once(move || WidgetApp::root(area)));
                h.tick_until_idle();
                h.app_mut().set_layout_direction(
                    openapp_platform::WindowId::MAIN,
                    if rtl {
                        openapp_geo::LayoutDirection::Rtl
                    } else {
                        openapp_geo::LayoutDirection::Ltr
                    },
                );
                h.tick_until_idle();
                let target = handle.view_target(address).unwrap();
                let state = handle.edit_state();
                let revision = shared.revision();
                let band = handle.addressed_view_band(address).unwrap();
                assert!(band.origin.y > 500.0);
                handle.reveal_view_target(&target).unwrap();
                h.tick_until_idle();
                assert_eq!(handle.edit_state(), state);
                assert_eq!(shared.revision(), revision);
                assert!(!handle.undo());
                let offset = handle.controller.offset_signal().peek();
                let height = handle.controller.viewport_size_signal().peek().height;
                assert!(
                    offset.y > 0.0
                        && offset.y <= band.origin.y
                        && offset.y + height >= band.origin.y + band.size.height
                );
                openapp_widgets_testkit::dump(
                    &mut h,
                    &format!(
                        "g231-continued-cell-{}-{zoom}",
                        if rtl { "rtl" } else { "ltr" }
                    ),
                )
                .unwrap();
            }
        }
    });
}

#[cfg(feature = "skia")]
#[test]
fn g231_composing_original_body_cell_and_region_refuse_before_scroll() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{
            PageRegionBinding, PageRegionRole, PageRegionSettings, ReferenceError,
            RegionParagraphContent, ResolvedDocAddress,
        };
        use openapp_widget::{Styled as _, WidgetApp};
        for story in 0..3 {
            let mut raw = RichDocModel::new();
            raw.insert_text(DocCaret::start(), "body original heading");
            raw.push_table(1, 1);
            assert!(raw.set_table_cell(
                1,
                CellAddr::new(0, 0),
                openapp_text::StyledParagraphCell::with_text_and_breaks(
                    "cell original heading",
                    RichStyle::plain(),
                    openapp_text::DocStoredParagraphBreaks::Preserve
                )
            ));
            let region = raw
                .create_region(vec![{
                    let mut sync_fixture = RegionParagraphContent::default();
                    sync_fixture.text =
                        StyledString::with_text("region original heading", RichStyle::plain());
                    sync_fixture
                }])
                .unwrap();
            raw.set_page_region(
                PageRegionRole::Header,
                Some({
                    let mut sync_fixture = PageRegionBinding::new(region);
                    sync_fixture.settings = {
                        let mut sync_fixture = PageRegionSettings::default();
                        sync_fixture.edge_distance = 16.0;
                        sync_fixture.body_gap = 8.0;
                        sync_fixture
                    };
                    sync_fixture
                }),
            )
            .unwrap();
            assert!(raw.set_page_setup(
                (openapp_text::PageSetup::default())
                    .with_page_width(400.0)
                    .with_page_height(300.0)
                    .with_margin_top(40.0)
                    .with_margin_bottom(40.0)
                    .with_margin_left(40.0)
                    .with_margin_right(40.0)
            ));
            let address = |model: &RichDocModel, byte| {
                model
                    .address_of(match story {
                        0 => ResolvedDocAddress::Document {
                            caret: DocCaret {
                                block: 0,
                                pos: BytePos(byte),
                            },
                            affinity: Affinity::Downstream,
                        },
                        1 => ResolvedDocAddress::Cell {
                            caret: openapp_text::CellCaret::new(1, 0, 0, BytePos(byte)),
                            affinity: Affinity::Downstream,
                        },
                        _ => ResolvedDocAddress::Region {
                            region,
                            paragraph: 0,
                            pos: BytePos(byte),
                            affinity: Affinity::Downstream,
                        },
                    })
                    .unwrap()
            };
            let target = address(&raw, 10);
            let input = raw.create_bookmark("input", address(&raw, 0)).unwrap();
            let shared = SharedRichDocModel::new(raw);
            let area = rich_doc_area_shared(shared.clone())
                .paged(true)
                .font_size(14.0);
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 600.0,
                height: 360.0,
            })
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            h.tick_until_idle();
            handle.go_to_reference(input).unwrap();
            h.tick_until_idle();
            openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
            h.tick_until_idle();
            handle
                .edit_characters(
                    shared.revision(),
                    RunEdit::absolute_flag(RunFormat::Underline, false),
                )
                .unwrap();
            let marked = "ni\n".repeat(4);
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: marked,
                cursor: Some((0, 0)),
            });
            h.tick_until_idle();
            assert!(handle.preedit.is_active());
            let receipt = handle.view_target(target).unwrap();
            let state = handle.edit_state();
            let revision = shared.revision();
            let history = handle.history_checkpoint();
            let pending = handle.pending_format.borrow().clone();
            let composing = handle.preedit.snapshot();
            let offset = handle.controller.offset_signal().peek();
            assert_eq!(
                handle.reveal_view_target(&receipt),
                Err(ReferenceError::UnavailableView)
            );
            h.tick_until_idle();
            assert_eq!(shared.revision(), revision);
            assert_eq!(handle.edit_state(), state);
            assert_eq!(handle.history_checkpoint(), history);
            assert!(*handle.pending_format.borrow() == pending);
            assert_eq!(handle.preedit.snapshot(), composing);
            assert_eq!(handle.controller.offset_signal().peek(), offset);
            openapp_widgets_testkit::dump(&mut h, &format!("g231-same-story-ime-refusal-{story}"))
                .unwrap();
            h.commit("你");
            h.tick_until_idle();
            let model = shared.borrow_untracked();
            let contents = [
                model.paragraph(0).text().as_str().to_owned(),
                model
                    .block(1)
                    .as_table()
                    .unwrap()
                    .cell(CellAddr::new(0, 0))
                    .unwrap()
                    .flat_text(),
                model.region(region).unwrap().paragraphs()[0]
                    .text()
                    .as_str()
                    .to_owned(),
            ];
            for (index, original) in [
                "body original heading",
                "cell original heading",
                "region original heading",
            ]
            .into_iter()
            .enumerate()
            {
                assert_eq!(
                    contents[index],
                    if index == story {
                        format!("你{original}")
                    } else {
                        original.to_owned()
                    },
                    "only the true native input owner receives the commit"
                );
            }
        }
    });
}

#[test]
fn g253_find_escape_and_return_input_belong_to_the_underlying_native_modal() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        use openapp_widget::{Accessible, Sizable, WidgetApp};
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let editor = rich_doc_area_shared(shared.clone())
            .accessibility_label("Parked native document")
            .fill();
        let handle = editor.handle();
        let visible = Signal::new(true);
        let draft = Signal::new("heron draft".to_owned());
        let shown = visible.clone();
        let value = draft.clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 900.0,
            height: 600.0,
        })
        .install(
            WidgetApp::new_once(move || {
                let modal = crate::modal_dialog(
                    shown.clone(),
                    crate::text_field_bound(value.clone())
                        .accessibility_label("Native modal draft")
                        .build()
                        .width(360.0),
                )
                .title("Native modal")
                .width(400.0);
                WidgetApp::root(crate::stack().child(editor).child(modal).fill())
            })
            .with_find_bar(crate::find_bar_surface),
        );
        h.tick_until_idle();
        assert!(h.ax_focus("Native modal draft"));
        h.tick_until_idle();
        let before = shared.borrow_untracked().full_text();
        let state = handle.edit_state();
        let history = handle.history_checkpoint();
        let find = openapp_platform::FindBarController::for_window(h.window_id());
        find.show();
        h.tick_until_idle();
        h.commit("heron");
        h.tick_until_idle();
        assert!(find.visible_signal().peek());
        h.press_key(openapp_platform::Key::Escape);
        h.tick_until_idle();
        assert!(!find.visible_signal().peek());
        assert!(visible.peek());
        assert_eq!(draft.peek(), "heron draft");
        assert_eq!(handle.edit_state(), state);
        assert_eq!(handle.history_checkpoint(), history);
        h.commit("RETURNED INPUT");
        h.tick_until_idle();
        assert!(draft.peek().contains("RETURNED INPUT"));
        assert_eq!(shared.borrow_untracked().full_text(), before);
        h.press_key(openapp_platform::Key::Escape);
        h.tick_until_idle();
        assert!(!visible.peek());
        openapp_widgets_testkit::dump(&mut h, "g253-modal-find-ending").unwrap();
    });
}
#[test]
fn g255_native_find_escape_and_controller_hide_restore_the_next_document_commit() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        use openapp_widget::{Accessible, Sizable, WidgetApp};
        for controller_hide in [false, true] {
            let mut raw = RichDocModel::new();
            raw.insert_text(DocCaret::start(), "Heron native text");
            let shared = SharedRichDocModel::new(raw);
            let editor = rich_doc_area_shared(shared.clone())
                .accessibility_label("Native return editor")
                .fill();
            let handle = editor.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
                width: 800.0,
                height: 500.0,
            })
            .install(
                WidgetApp::new_once(move || WidgetApp::root(editor))
                    .with_find_bar(crate::find_bar_surface),
            );
            h.tick_until_idle();
            openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
            handle
                .edit_characters(
                    shared.revision(),
                    RunEdit::absolute_flag(RunFormat::Underline, true),
                )
                .unwrap();
            let pending = handle.pending_format.borrow().clone();
            let state = handle.edit_state();
            let history = handle.history_checkpoint();
            let find = openapp_platform::FindBarController::for_window(h.window_id());
            find.show();
            h.tick_until_idle();
            h.commit("Heron");
            h.tick_until_idle();
            if controller_hide {
                find.hide();
                h.tick_until_idle();
            } else {
                h.press_key(openapp_platform::Key::Escape);
                h.tick_until_idle();
            }
            assert!(!find.visible_signal().peek());
            assert_eq!(handle.edit_state(), state);
            assert_eq!(handle.history_checkpoint(), history);
            assert!(*handle.pending_format.borrow() == pending);
            h.commit("RETURNED INPUT");
            h.tick_until_idle();
            assert!(shared
                .borrow_untracked()
                .full_text()
                .contains("RETURNED INPUT"));
            assert!(handle.undo());
            assert_eq!(shared.borrow_untracked().full_text(), "Heron native text");
            openapp_widgets_testkit::dump(
                &mut h,
                if controller_hide {
                    "g255-controller-hide"
                } else {
                    "g255-escape"
                },
            )
            .unwrap();
        }
    });
}
#[test]
fn g254_delivered_quiet_page_intent_retains_mixed_paper_under_focused_body_zoom() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::{Sizable, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "first");
        raw.push_paragraph("landscape", RichStyle::plain());
        raw.push_paragraph("last", RichStyle::plain());
        let portrait = PageSetup::default()
            .with_page_width(816.0)
            .with_page_height(1056.0);
        let landscape = portrait
            .clone()
            .with_page_width(960.0)
            .with_page_height(480.0);
        assert!(raw.set_page_setup(portrait.clone()));
        for i in 0..3 {
            let at = DocAddress::Document {
                block: raw.paragraph(i).id(),
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            };
            raw.create_section(
                at,
                openapp_text::DocSectionProperties::default().with_page_setup(if i == 1 {
                    landscape.clone()
                } else {
                    portrait.clone()
                }),
            )
            .unwrap();
        }
        let shared = SharedRichDocModel::new(raw);
        let scroll = ScrollController::new();
        let editor = rich_doc_area_shared(shared.clone())
            .paged(true)
            .page_inset(16.0)
            .page_gap(24.0)
            .scroll(scroll.clone())
            .fill();
        let handle = editor.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 770.0,
            height: 558.0,
        })
        .install(
            WidgetApp::new_once(move || WidgetApp::root(editor))
                .with_find_bar(crate::find_bar_surface),
        );
        h.tick_until_idle();
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        let state = handle.edit_state();
        let history = handle.history_checkpoint();
        let version = shared.revision();
        let text = shared.borrow_untracked().full_text();
        assert_eq!(handle.page_count(), Some(3));
        handle.scroll_to_page(1);
        h.tick_until_idle();
        assert_eq!(handle.current_page(), Some(1));
        let viewport = scroll.viewport_size_signal().peek();
        let zoom = (viewport.width / (960.0 + 32.0)).min(viewport.height / (480.0 + 32.0));
        scroll.note_user_scroll();
        handle.set_page_zoom(zoom);
        handle.scroll_to_page(1);
        for _ in 0..4 {
            h.tick();
            assert_eq!(handle.zoom_signal().peek(), zoom);
            assert_eq!(handle.current_page(), Some(1));
        }
        assert_eq!(handle.edit_state(), state);
        assert_eq!(handle.history_checkpoint(), history);
        assert_eq!(shared.revision(), version);
        assert_eq!(shared.borrow_untracked().full_text(), text);
        openapp_widgets_testkit::dump(&mut h, "g254-native-mixed-paper-body-zoom").unwrap();
    });
}

#[test]
fn g258_root_plan_keeps_pending_native_input_and_is_one_property_history_step() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{
            DocRootStoryBinding, DocRootStoryChoice, DocRootStoryPlan, DocSectionStorySource,
            PageRegionRole,
        };
        use openapp_widget::{Sizable, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "body");
        let shared = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(shared.clone()).paged(true).fill();
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 800.0,
            height: 500.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        handle
            .edit_characters(
                shared.revision(),
                RunEdit::absolute_flag(RunFormat::Underline, true),
            )
            .unwrap();
        let pending = handle.pending_format.borrow().clone();
        let state = handle.edit_state();
        let history = handle.history_checkpoint();
        let plan = || {
            DocRootStoryPlan::new(
                vec![DocSectionStorySource::Blank],
                vec![DocRootStoryBinding::new(
                    PageRegionRole::Footer,
                    None,
                    DocRootStoryChoice::Source(0, Default::default()),
                )],
            )
        };
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "未定".into(),
            cursor: None,
        });
        h.tick_until_idle();
        let revision = shared.revision();
        assert!(handle.author_root_stories(revision, plan()).is_err());
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(handle.history_checkpoint(), history);
        assert!(*handle.pending_format.borrow() == pending);
        assert!(handle.preedit.is_active());
        h.commit("你");
        h.tick_until_idle();
        assert_eq!(shared.borrow_untracked().full_text(), "你body");
        let state = handle.edit_state();
        let pending = handle.pending_format.borrow().clone();
        let outcome = handle
            .author_root_stories(shared.revision(), plan())
            .unwrap();
        assert!(outcome.changed);
        let source = outcome.value[0].clone();
        assert_eq!(handle.edit_state(), state);
        assert!(*handle.pending_format.borrow() == pending);
        assert!(handle.undo());
        assert!(shared.borrow_untracked().region(source.id()).is_none());
        assert_eq!(shared.borrow_untracked().full_text(), "你body");
        assert!(handle.redo());
        assert_eq!(
            shared.borrow_untracked().region_source(source.id()),
            Some(source)
        );
        h.commit("X");
        h.tick_until_idle();
        let model = shared.borrow_untracked();
        assert!(model.full_text().contains('X'));
        assert!(
            model
                .paragraph(0)
                .text()
                .style_at(BytePos("你".len()))
                .underline
        );
        drop(model);
        openapp_widgets_testkit::dump(&mut h, "g258-root-native-input").unwrap();
    });
}
#[test]
fn g258_explicit_active_retirement_returns_through_native_body_state_and_undo() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{
            DocRootStoryPlan, DocStoryRetirement, PageRegionBinding, PageRegionRole,
        };
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "body");
        let id = raw.create_region(Vec::new()).unwrap();
        raw.set_page_region(PageRegionRole::Header, Some(PageRegionBinding::new(id)))
            .unwrap();
        let source = raw.region_source(id).unwrap();
        let block = raw.region(id).unwrap().paragraphs()[0].id();
        let shared = SharedRichDocModel::new(raw);
        let handle = rich_doc_area_shared(shared.clone()).handle();
        let address = DocAddress::Region {
            region: id,
            block,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        assert!(handle.session.enter_region(address, None));
        let regional = handle.edit_state();
        let mut plan = DocRootStoryPlan::new(Vec::new(), Vec::new());
        plan.removals = vec![source.clone()];
        let revision = shared.revision();
        assert!(handle.author_root_stories(revision, plan.clone()).is_err());
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.edit_state(), regional);
        plan.retirement = DocStoryRetirement::ReturnToBody;
        assert!(handle.author_root_stories(revision, plan).unwrap().changed);
        assert!(matches!(
            handle.edit_state().selection.caret,
            DocAddress::Document { .. }
        ));
        assert!(shared.borrow_untracked().region(id).is_none());
        assert!(handle.undo());
        assert_eq!(handle.edit_state(), regional);
        assert_eq!(shared.borrow_untracked().region_source(id), Some(source));
        assert!(handle.redo());
        assert!(matches!(
            handle.edit_state().selection.caret,
            DocAddress::Document { .. }
        ));
    });
}

#[cfg(feature = "skia")]
fn g260_tick_native(app: &mut openapp_widget::WidgetApp, label: &str) {
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};
    let size = Size {
        width: 800.0,
        height: 600.0,
    };
    let info = skia_safe::ImageInfo::new_n32_premul((800, 600), None);
    let mut painter = build_test_painter(skia_safe::surfaces::raster(&info, None, None).unwrap());
    app.runtime_mut(openapp_platform::WindowId::MAIN)
        .unwrap()
        .tick(&[], size, &mut painter);
    let mut surface = drain_test_painter(painter).unwrap();
    let dir = openapp_widgets_testkit::dump::dump_dir(label);
    std::fs::create_dir_all(&dir).unwrap();
    let image = surface.image_snapshot();
    let png = image
        .encode(None, skia_safe::EncodedImageFormat::PNG, None)
        .unwrap();
    std::fs::write(dir.join(format!("{label}.png")), png.as_bytes()).unwrap();
}
#[cfg(feature = "skia")]
#[test]
fn g260_run_owned_quit_settles_each_original_story_before_policy_for_each_native_reason() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{QuitDecision, QuitDriver, QuitPolicy, QuitReason, WindowId};
        use openapp_text::{
            PageRegionBinding, PageRegionRole, RegionParagraphContent, ResolvedDocAddress,
        };
        use openapp_widget::{Sizable, WidgetApp};
        for story in 0..4 {
            for attempt in 0..4 {
                let mut raw = RichDocModel::new();
                raw.insert_text(DocCaret::start(), "body");
                raw.push_table(1, 1);
                assert!(raw.set_table_cell(
                    1,
                    CellAddr::new(0, 0),
                    openapp_text::StyledParagraphCell::with_text_and_breaks(
                        "cell",
                        RichStyle::plain(),
                        openapp_text::DocStoredParagraphBreaks::Preserve
                    )
                ));
                let header = raw
                    .create_region(vec![RegionParagraphContent::default()
                        .with_text(StyledString::with_text("header", RichStyle::plain()))])
                    .unwrap();
                let footer = raw
                    .create_region(vec![RegionParagraphContent::default()
                        .with_text(StyledString::with_text("footer", RichStyle::plain()))])
                    .unwrap();
                raw.set_page_region(PageRegionRole::Header, Some(PageRegionBinding::new(header)))
                    .unwrap();
                raw.set_page_region(PageRegionRole::Footer, Some(PageRegionBinding::new(footer)))
                    .unwrap();
                let addressed = raw
                    .address_of(match story {
                        0 => ResolvedDocAddress::Document {
                            caret: DocCaret::start(),
                            affinity: Affinity::Downstream,
                        },
                        1 => ResolvedDocAddress::Cell {
                            caret: openapp_text::CellCaret::new(1, 0, 0, BytePos(0)),
                            affinity: Affinity::Downstream,
                        },
                        _ => ResolvedDocAddress::Region {
                            region: if story == 2 { header } else { footer },
                            paragraph: 0,
                            pos: BytePos(0),
                            affinity: Affinity::Downstream,
                        },
                    })
                    .unwrap();
                let input = raw.create_bookmark("quit input", addressed).unwrap();
                let shared = SharedRichDocModel::new(raw);
                let area = rich_doc_area_shared(shared.clone()).paged(true).fill();
                let handle = area.handle();
                let seen = Rc::new(Cell::new(0));
                let called = seen.clone();
                let source = shared.clone();
                let reason = match attempt {
                    0 => QuitReason::Command,
                    1 => QuitReason::LastWindow,
                    _ => QuitReason::SessionTermination,
                };
                let policy = QuitPolicy::Decide(Rc::new(move |actual| {
                    assert_eq!(actual, reason);
                    let model = source.borrow_untracked();
                    let contents = [
                        model.paragraph(0).text().as_str().to_owned(),
                        model
                            .block(1)
                            .as_table()
                            .unwrap()
                            .cell(CellAddr::new(0, 0))
                            .unwrap()
                            .flat_text(),
                        model.region(header).unwrap().paragraphs()[0]
                            .text()
                            .as_str()
                            .to_owned(),
                        model.region(footer).unwrap().paragraphs()[0]
                            .text()
                            .as_str()
                            .to_owned(),
                    ];
                    for (index, original) in
                        ["body", "cell", "header", "footer"].into_iter().enumerate()
                    {
                        assert_eq!(
                            contents[index],
                            if index == story {
                                format!("待关闭{original}")
                            } else {
                                original.to_owned()
                            },
                            "policy must read settled original input, exactly once"
                        );
                    }
                    if let Some(dir) = std::env::var_os("OPENAPP_DUMP_DIR") {
                        std::fs::create_dir_all(&dir).unwrap();
                        std::fs::write(
                            std::path::Path::new(&dir)
                                .join(format!("g260-policy-save-{story}-{attempt}.txt")),
                            contents.join("\n"),
                        )
                        .unwrap();
                    }
                    called.set(called.get() + 1);
                    QuitDecision::Allow
                }));
                let mut driver = QuitDriver::new(
                    WidgetApp::new_once(move || WidgetApp::root(area)).quit_policy(policy),
                );
                driver.with_app(|app| {
                    g260_tick_native(app, &format!("g260-before-{story}-{attempt}"));
                    handle.go_to_reference(input).unwrap();
                    app.runtime_mut(WindowId::MAIN)
                        .unwrap()
                        .set_focus(Some(handle.widget_id().unwrap()));
                    g260_tick_native(app, "g260-prepared-view");
                    let _ = app.runtime_mut(WindowId::MAIN).unwrap().dispatch_event(
                        &UiEvent::ImeComposition {
                            preedit: "待关闭".into(),
                            cursor: None,
                        },
                    );
                    g260_tick_native(app, &format!("g260-visible-preedit-{story}-{attempt}"));
                    assert!(handle.preedit.is_active());
                });
                if attempt == 3 {
                    assert!(driver.session_query());
                    assert!(driver.session_query());
                    assert_eq!(seen.get(), 1);
                    driver.session_end(true);
                } else {
                    assert!(driver.native_quit(reason));
                }
                assert_eq!(seen.get(), 1);
                let app = driver.into_app();
                assert_eq!(app.runtime_count(), 0);
                drop(app);
            }
        }
    });
}
#[cfg(feature = "skia")]
#[test]
fn g260_borrowed_input_refuses_before_policy_and_cancelled_session_never_becomes_command() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{QuitDecision, QuitDriver, QuitPolicy, QuitReason, WindowId};
        use openapp_widget::{Sizable, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "body");
        let shared = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(shared.clone()).fill();
        let handle = area.handle();
        let seen = Rc::new(Cell::new(0));
        let called = seen.clone();
        let read = shared.clone();
        let mut driver = QuitDriver::new(
            WidgetApp::new_once(move || WidgetApp::root(area)).quit_policy(QuitPolicy::Decide(
                Rc::new(move |reason| {
                    assert_eq!(reason, QuitReason::SessionTermination);
                    assert_eq!(read.borrow_untracked().full_text(), "待关闭body");
                    called.set(called.get() + 1);
                    QuitDecision::Allow
                }),
            )),
        );
        driver.with_app(|app| {
            g260_tick_native(app, "g260-busy-original");
            app.runtime_mut(WindowId::MAIN)
                .unwrap()
                .set_focus(Some(handle.widget_id().unwrap()));
            let _ =
                app.runtime_mut(WindowId::MAIN)
                    .unwrap()
                    .dispatch_event(&UiEvent::ImeComposition {
                        preedit: "待关闭".into(),
                        cursor: None,
                    });
            g260_tick_native(app, "g260-busy-visible");
        });
        let revision = shared.revision();
        let composing = handle.preedit.snapshot();
        let history = handle.history_checkpoint();
        {
            let _reader = shared.borrow_untracked();
            assert!(!driver.session_query());
        }
        assert_eq!(seen.get(), 0);
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.preedit.snapshot(), composing);
        assert_eq!(handle.history_checkpoint(), history);
        assert!(driver.session_query());
        assert_eq!(seen.get(), 1);
        driver.session_end(false);
        assert_eq!(seen.get(), 1);
        driver.with_app(|app| assert_eq!(app.runtime_count(), 1));
        assert_eq!(shared.borrow_untracked().full_text(), "待关闭body");
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().full_text(), "body");
        let app = driver.into_app();
        drop(app);
    });
}

#[cfg(feature = "skia")]
#[test]
fn g259_note_quit_settles_original_note_input_before_run_owned_policy() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{QuitDecision, QuitDriver, QuitPolicy, QuitReason, WindowId};
        use openapp_text::{DocNoteKind, RegionParagraphContent};
        use openapp_widget::{Sizable as _, WidgetApp};
        for kind in [DocNoteKind::Footnote, DocNoteKind::Endnote] {
            for attempt in 0..4 {
                let mut raw = RichDocModel::new();
                raw.insert_text(DocCaret::start(), "body");
                let at = DocSelection::new(DocAddress::Document {
                    block: raw.paragraph(0).id(),
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                });
                let (_, note) = raw
                    .insert_note(
                        at,
                        kind,
                        vec![
                            RegionParagraphContent::default().with_text(StyledString::with_text(
                                "original note",
                                RichStyle::plain(),
                            )),
                        ],
                    )
                    .unwrap();
                let body = raw.full_text();
                let shared = SharedRichDocModel::new(raw);
                let area = rich_doc_area_shared(shared.clone()).paged(true).fill();
                let handle = area.handle();
                let seen = Rc::new(Cell::new(0));
                let called = seen.clone();
                let source = shared.clone();
                let saved_note = note.clone();
                let reason = match attempt {
                    0 => QuitReason::Command,
                    1 => QuitReason::LastWindow,
                    _ => QuitReason::SessionTermination,
                };
                let mut driver = QuitDriver::new(
                    WidgetApp::new_once(move || WidgetApp::root(area)).quit_policy(
                        QuitPolicy::Decide(Rc::new(move |actual| {
                            assert_eq!(actual, reason);
                            let model = source.borrow_untracked();
                            assert_eq!(model.full_text(), body);
                            let text = model.note_paragraphs(&saved_note).unwrap()[0]
                                .text()
                                .as_str();
                            assert_eq!(text, "待关闭original note");
                            if let Some(dir) = std::env::var_os("OPENAPP_DUMP_DIR") {
                                std::fs::create_dir_all(&dir).unwrap();
                                std::fs::write(
                                    std::path::Path::new(&dir).join(format!(
                                        "g259-note-policy-save-{kind:?}-{attempt}.txt"
                                    )),
                                    text,
                                )
                                .unwrap();
                            }
                            called.set(called.get() + 1);
                            QuitDecision::Allow
                        })),
                    ),
                );
                driver.with_app(|app| {
                    g260_tick_native(app, "g259-note-quit-before");
                    handle.go_to_note(&note).unwrap();
                    app.runtime_mut(WindowId::MAIN)
                        .unwrap()
                        .set_focus(Some(handle.widget_id().unwrap()));
                    g260_tick_native(app, "g259-note-quit-focused");
                    let _ = app.runtime_mut(WindowId::MAIN).unwrap().dispatch_event(
                        &UiEvent::ImeComposition {
                            preedit: "待关闭".into(),
                            cursor: None,
                        },
                    );
                    g260_tick_native(app, &format!("g259-note-quit-{kind:?}-{attempt}"));
                    assert!(handle.preedit.is_active());
                });
                if attempt == 3 {
                    assert!(driver.session_query());
                    assert!(driver.session_query());
                    assert_eq!(seen.get(), 1);
                    driver.session_end(true);
                } else {
                    assert!(driver.native_quit(reason));
                }
                assert_eq!(seen.get(), 1);
                let app = driver.into_app();
                assert_eq!(app.runtime_count(), 0);
                drop(app);
            }
        }
    });
}

#[cfg(feature = "skia")]
#[test]
fn a_page_card_repaints_for_an_edit_on_its_own_page_only() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{query::Query, WindowId};
        use openapp_widget::{Sizable as _, WidgetApp};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "MMMM first page");
        for i in 0..40 {
            raw.push_paragraph(&format!("paragraph {i} of the body"), RichStyle::plain());
        }
        assert!(raw.set_page_setup(
            PageSetup::default()
                .with_page_width(240.0)
                .with_page_height(320.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
        ));
        let shared = SharedRichDocModel::new(raw);
        let publish = Rc::new(RefCell::new(None));
        let output = publish.clone();
        let mounted = shared.clone();
        let app = WidgetApp::new_once(move || {
            let area = rich_doc_area_shared(mounted)
                .paged(true)
                .width(300.0)
                .height(480.0);
            let handle = area.handle();
            let first = handle.page_content(0usize).width(150.0).height(200.0);
            let second = handle.page_content(1usize).width(150.0).height(200.0);
            *output.borrow_mut() = Some(handle);
            WidgetApp::root(
                crate::row()
                    .gap(20.0)
                    .child(area)
                    .child(first)
                    .child(second),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 520.0,
        })
        .install(app);
        h.tick_until_idle();
        let handle = publish.borrow().clone().unwrap();
        assert!(handle.page_count().unwrap() >= 2, "two pages to tell apart");
        let cards = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .find(Query::of::<RichDocPageContent>());
        let first = h.widget_bounds(cards[0]).unwrap();
        let second = h.widget_bounds(cards[1]).unwrap();
        assert!(first.origin.x < second.origin.x && !first.intersects(second));
        let pixels = |h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>,
                      rect: openapp_geo::Rect| {
            (0..rect.size.height as u32)
                .flat_map(|y| (0..rect.size.width as u32).map(move |x| (x, y)))
                .map(|(x, y)| h.pixel_at(rect.origin.x as u32 + x, rect.origin.y as u32 + y))
                .collect::<Vec<_>>()
        };
        let first_before = pixels(&mut h, first);
        let second_before = pixels(&mut h, second);
        let second_version = handle.page_content_version(1).unwrap();
        // Same width, different glyphs: the edit stays on page 1 of the
        // document and moves no page boundary.
        handle
            .replace(
                DocCaret::start()..DocCaret {
                    block: 0,
                    pos: BytePos(4),
                },
                "WWWW",
            )
            .unwrap();
        let touches = |damage: &[openapp_geo::Rect], card: openapp_geo::Rect| {
            damage.iter().any(|rect| {
                rect.origin.x < card.origin.x + card.size.width
                    && card.origin.x < rect.origin.x + rect.size.width
                    && rect.origin.y < card.origin.y + card.size.height
                    && card.origin.y < rect.origin.y + rect.size.height
            })
        };
        let (mut first_damaged, mut second_damaged) = (false, false);
        for _ in 0..6 {
            h.tick();
            let damage = h.last_damage_rects();
            first_damaged |= touches(&damage, first);
            second_damaged |= touches(&damage, second);
        }
        assert_eq!(second_version, handle.page_content_version(1).unwrap());
        assert_ne!(
            first_before,
            pixels(&mut h, first),
            "the edited page's card shows the edit"
        );
        assert!(first_damaged, "the edited page's card repaints");
        assert_eq!(second_before, pixels(&mut h, second));
        assert!(
            !second_damaged,
            "a card whose page did not change is left alone"
        );
    });
}

/// An edit repaints the stretch of a page view that it changed, and what the
/// view then shows is what one painted whole from the same document shows.
#[cfg(feature = "skia")]
#[test]
fn a_page_card_repaints_the_stretch_an_edit_changed() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{query::Query, WindowId};
        use openapp_widget::{Sizable as _, WidgetApp};
        type Harness = openapp_platform::headless::HeadlessHarness<WidgetApp>;
        let document = || {
            let mut raw = RichDocModel::new();
            raw.insert_text(DocCaret::start(), "MMMM first page");
            for i in 0..9 {
                raw.push_paragraph(&format!("paragraph {i} of the body"), RichStyle::plain());
            }
            assert!(raw.set_page_setup(
                PageSetup::default()
                    .with_page_width(240.0)
                    .with_page_height(320.0)
                    .with_margin_top(20.0)
                    .with_margin_right(20.0)
                    .with_margin_bottom(20.0)
                    .with_margin_left(20.0)
            ));
            raw
        };
        let mount = |raw: RichDocModel| -> (Harness, RichDocAreaHandle, openapp_geo::Rect) {
            let shared = SharedRichDocModel::new(raw);
            let publish = Rc::new(RefCell::new(None));
            let output = publish.clone();
            let app = WidgetApp::new_once(move || {
                let area = rich_doc_area_shared(shared)
                    .paged(true)
                    .width(300.0)
                    .height(480.0);
                let handle = area.handle();
                let card = handle.page_content(0usize).width(240.0).height(320.0);
                *output.borrow_mut() = Some(handle);
                WidgetApp::root(crate::row().gap(20.0).child(area).child(card))
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 700.0,
                height: 520.0,
            })
            .install(app);
            h.tick_until_idle();
            let handle = publish.borrow().clone().unwrap();
            let cards = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .find(Query::of::<RichDocPageContent>());
            let card = h.widget_bounds(cards[0]).unwrap();
            (h, handle, card)
        };
        let pixels = |h: &mut Harness, rect: openapp_geo::Rect| {
            (0..rect.size.height as u32)
                .flat_map(|y| (0..rect.size.width as u32).map(move |x| (x, y)))
                .map(|(x, y)| h.pixel_at(rect.origin.x as u32 + x, rect.origin.y as u32 + y))
                .collect::<Vec<_>>()
        };
        // Each edit, the tallest damage it may leave on the card (`None`: any).
        type Edit = (&'static str, fn(&RichDocAreaHandle), Option<f32>);
        let edits: [Edit; 3] = [
            (
                "same width, first line",
                |handle| {
                    let end = DocCaret {
                        block: 0,
                        pos: BytePos(4),
                    };
                    handle.replace(DocCaret::start()..end, "WWWW").unwrap();
                },
                Some(120.0),
            ),
            (
                "a paragraph grows by lines and moves the ones below",
                |handle| {
                    let at = DocCaret {
                        block: 4,
                        pos: BytePos(0),
                    };
                    handle
                        .replace(
                            at..at,
                            "many more words than one line of this page can hold ",
                        )
                        .unwrap();
                },
                None,
            ),
            (
                "same width, last paragraph",
                |handle| {
                    let (from, to) = (
                        DocCaret {
                            block: 9,
                            pos: BytePos(0),
                        },
                        DocCaret {
                            block: 9,
                            pos: BytePos(9),
                        },
                    );
                    handle.replace(from..to, "PARAGRAPH").unwrap();
                },
                Some(120.0),
            ),
        ];
        for (name, edit, tallest) in edits {
            let (mut h, handle, card) = mount(document());
            assert_eq!(handle.page_count(), Some(1), "{name}: one page");
            let before = pixels(&mut h, card);
            edit(&handle);
            let mut damaged = Vec::new();
            for _ in 0..6 {
                h.tick();
                damaged.extend(h.last_damage_rects().into_iter().filter(|rect| {
                    rect.origin.x < card.origin.x + card.size.width
                        && card.origin.x < rect.origin.x + rect.size.width
                        && rect.origin.y < card.origin.y + card.size.height
                        && card.origin.y < rect.origin.y + rect.size.height
                }));
            }
            assert!(!damaged.is_empty(), "{name}: the card repaints");
            if let Some(tallest) = tallest {
                for rect in &damaged {
                    assert!(
                        rect.size.height <= tallest,
                        "{name}: {rect:?} is more than the changed stretch of a {} card",
                        card.size.height
                    );
                }
            }
            let after = pixels(&mut h, card);
            assert_ne!(before, after, "{name}: the card shows the edit");

            // The same document, mounted and painted whole.
            let mut whole = document();
            let raw = handle.model.borrow_untracked();
            whole.restore(&raw);
            drop(raw);
            let (mut fresh, _, fresh_card) = mount(whole);
            assert_eq!(fresh_card, card);
            let expected = pixels(&mut fresh, fresh_card);
            let differing = after.iter().zip(&expected).filter(|(a, b)| a != b).count();
            assert_eq!(
                differing, 0,
                "{name}: {differing} pixels differ from a whole repaint"
            );
        }
    });
}
