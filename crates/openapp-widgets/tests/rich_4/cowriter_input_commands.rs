//! Native public commands share typing, bookmark and history ownership.
use openapp_text::*;
use openapp_widgets::rich_doc_area_shared;
fn fixture() -> (SharedRichDocModel, openapp_widgets::RichDocAreaHandle) {
    let mut raw = RichDocModel::new();
    raw.push_paragraph("seed", RichStyle::plain());
    let model = SharedRichDocModel::new(raw);
    let handle = rich_doc_area_shared(model.clone()).handle();
    handle.set_caret(DocCaret::start());
    (model, handle)
}
#[test]
fn inserted_unicode_consumes_pending_format_and_has_discrete_native_history() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        handle.set_format(RunFormat::Underline, true);
        assert!(handle.caret_format().underline.is_on());
        assert!(handle.insert_text(model.revision(), "—").unwrap().changed);
        assert_eq!(model.borrow_untracked().full_text(), "—seed");
        assert!(
            model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .underline
        );
        assert!(handle.insert_text(model.revision(), "é").unwrap().changed);
        assert_eq!(model.borrow_untracked().full_text(), "—éseed");
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().full_text(), "—seed");
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().full_text(), "seed");
        assert!(handle.redo());
        assert_eq!(model.borrow_untracked().full_text(), "—seed");
        assert!(
            model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .underline
        );
    });
}
#[test]
fn empty_stale_and_borrowed_insertions_preserve_pending_input_and_redo() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        handle.set_format(RunFormat::Underline, true);
        let revision = model.revision();
        let state = handle.edit_state();
        assert!(!handle.insert_text(revision, "").unwrap().changed);
        assert!(matches!(
            handle.insert_text(revision + 1, "x"),
            Err(DocTransactionError::StaleRevision { .. })
        ));
        {
            let _guard = model.borrow_untracked();
            assert!(matches!(
                handle.insert_text(revision, "x"),
                Err(DocTransactionError::Borrowed)
            ));
        }
        assert_eq!(handle.edit_state(), state);
        assert_eq!(model.revision(), revision);
        assert!(handle.caret_format().underline.is_on());
        handle.insert_text(revision, "x").unwrap();
        assert!(handle.undo());
        assert!(!handle.insert_text(model.revision(), "").unwrap().changed);
        assert!(handle.redo());
        assert_eq!(model.borrow_untracked().full_text(), "xseed");
    });
}
#[test]
fn bookmark_commands_keep_pending_input_and_rename_identity() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        handle.set_format(RunFormat::Underline, true);
        let state = handle.edit_state();
        let address = state.selection.caret;
        let target = handle
            .create_bookmark(model.revision(), "Original", address)
            .unwrap()
            .value;
        assert_eq!(handle.edit_state(), state);
        assert!(handle.caret_format().underline.is_on());
        assert!(
            handle
                .rename_bookmark(model.revision(), target, "Renamed")
                .unwrap()
                .changed
        );
        assert_eq!(model.borrow_untracked().bookmark("Renamed"), Some(target));
        assert!(handle.caret_format().underline.is_on());
        let revision = model.revision();
        assert!(
            !handle
                .rename_bookmark(revision, target, "Renamed")
                .unwrap()
                .changed
        );
        assert_eq!(model.revision(), revision);
        assert!(
            handle
                .remove_bookmark(model.revision(), target)
                .unwrap()
                .changed
        );
        assert!(handle.caret_format().underline.is_on());
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().bookmark("Renamed"), Some(target));
        handle.set_format(RunFormat::Underline, true);
        handle.insert_text(model.revision(), "x").unwrap();
        assert!(
            model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .underline
        );
    });
}
#[test]
fn duplicate_bookmark_refusal_preserves_native_allocation_history_and_input() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let at = handle.edit_state().selection.caret;
        let first = handle
            .create_bookmark(model.revision(), "one", at)
            .unwrap()
            .value;
        handle.set_format(RunFormat::Underline, true);
        let revision = model.revision();
        assert!(matches!(
            handle.create_bookmark(revision, "one", at),
            Err(DocTransactionError::Rejected(BookmarkError::NameTaken))
        ));
        assert_eq!(model.revision(), revision);
        assert!(handle.caret_format().underline.is_on());
        let second = handle.create_bookmark(revision, "two", at).unwrap().value;
        assert_eq!(second.get(), first.get() + 1);
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().bookmark("two"), None);
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().bookmark("one"), None);
    });
}

#[test]
fn actual_shift_enter_keeps_paragraph_identity_and_a_separate_undo_step() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::WidgetApp;
        let mut raw = RichDocModel::new();
        raw.push_stored_paragraph(
            StyledString::new(),
            ParagraphProps::default().with_list(ListStyle::Numbered),
            Default::default(),
        )
        .unwrap();
        let original = raw.block(0).id();
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 500.0,
            height: 260.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        h.click_at(openapp_geo::Point::new(40.0, 10.0));
        h.tick();
        handle.set_format(RunFormat::Underline, true);
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Enter,
                modifiers: openapp_platform::Modifiers::SHIFT,
                repeat: false,
            }
            .build(),
        );
        h.tick();
        {
            let m = model.borrow_untracked();
            assert_eq!(m.block_count(), 1);
            assert_eq!(m.block(0).id(), original);
            assert_eq!(m.full_text(), "\u{2028}");
            assert_eq!(m.paragraph(0).props().list, ListStyle::Numbered);
        }
        assert!(handle.caret_format().underline.is_on());
        h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "after".into(),
            }
            .build(),
        );
        h.tick();
        assert_eq!(model.borrow_untracked().full_text(), "\u{2028}after");
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().full_text(), "\u{2028}");
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().full_text(), "");
        assert!(handle.redo());
        assert_eq!(model.borrow_untracked().full_text(), "\u{2028}");
    });
}
#[test]
fn insertion_and_bookmark_commands_refuse_active_ime_without_losing_the_composition() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::WidgetApp;
        let mut raw = RichDocModel::new();
        raw.push_paragraph("seed", RichStyle::plain());
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 500.0,
            height: 260.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        h.click_at(openapp_geo::Point::new(8.0, 8.0));
        h.tick();
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((0, 2)),
        });
        h.tick();
        let revision = model.revision();
        let address = handle.edit_state().selection.caret;
        assert!(
            handle.insert_field(DocFieldKind::PageNumber).is_none(),
            "the legacy field facade shares busy-input refusal"
        );
        assert!(matches!(
            handle.insert_text(revision, "x"),
            Err(DocTransactionError::Rejected(DocFormatError::InputBusy))
        ));
        assert!(matches!(
            handle.create_bookmark(revision, "busy", address),
            Err(DocTransactionError::Rejected(BookmarkError::InputBusy))
        ));
        assert_eq!(model.revision(), revision);
        assert_eq!(model.borrow_untracked().bookmark("busy"), None);
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "你".into() });
        h.tick();
        assert!(model.borrow_untracked().full_text().contains('你'));
    });
}

#[test]
fn native_range_creation_selection_navigation_and_history_share_one_owner() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let start = handle.edit_state().selection.caret;
        let end = DocAddress::Document {
            block: model.borrow_untracked().block(0).id(),
            pos: BytePos(3),
            affinity: Affinity::Downstream,
        };
        handle.set_format(RunFormat::Underline, true);
        let state = handle.edit_state();
        let id = handle
            .create_bookmark_range(
                model.revision(),
                "extent",
                DocSelection::new(end).with_anchor(Some(start)),
                AnchorGravity::After,
                AnchorGravity::Before,
            )
            .unwrap()
            .value;
        assert_eq!(handle.edit_state(), state);
        assert!(handle.caret_format().underline.is_on());
        handle.select_reference(id).unwrap();
        assert_eq!(
            handle.selected_text().map(|t| t.to_string()).as_deref(),
            Some("see")
        );
        handle.go_to_reference(id).unwrap();
        assert_eq!(handle.edit_state().selection.caret, start);
        assert_eq!(handle.edit_state().selection.anchor, None);
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().bookmark("extent"), None);
        assert!(handle.redo());
        assert_eq!(model.borrow_untracked().bookmark("extent"), Some(id));
        handle.select_reference(id).unwrap();
        assert_eq!(
            handle.selected_text().map(|t| t.to_string()).as_deref(),
            Some("see")
        );
    });
}

#[test]
fn relative_field_commands_share_pending_history_and_property_preservation() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let at = handle.edit_state().selection.caret;
        let target = handle
            .create_bookmark(model.revision(), "relative", at)
            .unwrap()
            .value;
        handle.set_format(RunFormat::Underline, true);
        let revision = model.revision();
        assert!(matches!(
            handle.insert_page_reference(
                revision + 1,
                target,
                DocPageReferenceDisplay::Relative,
                None
            ),
            Err(DocTransactionError::StaleRevision { .. })
        ));
        assert!(handle.caret_format().underline.is_on());
        let inserted = handle
            .insert_page_reference(revision, target, DocPageReferenceDisplay::Relative, None)
            .unwrap();
        assert!(inserted.changed);
        assert_eq!(
            model.borrow_untracked().object_at_address(at).unwrap().0,
            inserted.value
        );
        assert_eq!(
            model.borrow_untracked().field_reference_display(at),
            Some(DocPageReferenceDisplay::Relative)
        );
        assert!(
            model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .underline
        );
        handle.set_format(RunFormat::Italic, true);
        let state = handle.edit_state();
        let revision = model.revision();
        assert!(
            !handle
                .set_page_reference_display(revision, at, DocPageReferenceDisplay::Relative)
                .unwrap()
                .changed
        );
        assert_eq!(model.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        assert!(handle.caret_format().italic.is_on());
        assert!(
            handle
                .set_page_reference_display(revision, at, DocPageReferenceDisplay::Number)
                .unwrap()
                .changed
        );
        assert_eq!(handle.edit_state(), state);
        assert!(handle.caret_format().italic.is_on());
        assert!(handle.undo());
        assert_eq!(
            model.borrow_untracked().field_reference_display(at),
            Some(DocPageReferenceDisplay::Relative)
        );
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().full_text(), "seed");
        assert!(handle.redo());
        assert_eq!(
            model.borrow_untracked().object_at_address(at).unwrap().0,
            inserted.value
        );
        assert_eq!(
            model.borrow_untracked().field_reference_display(at),
            Some(DocPageReferenceDisplay::Relative)
        );
    });
}

#[test]
fn optional_hyphen_text_insertion_and_native_undo_redo_retain_the_original_scalar() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        handle
            .insert_text(model.revision(), "co\u{ad}operate")
            .unwrap();
        assert_eq!(model.borrow_untracked().full_text(), "co\u{ad}operateseed");
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().full_text(), "seed");
        assert!(handle.redo());
        assert_eq!(model.borrow_untracked().full_text(), "co\u{ad}operateseed");
    });
}

#[test]
fn native_relative_locale_switch_repaints_and_updates_accepted_ax_without_source_edits() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::App as _;
        use openapp_widget::WidgetApp;
        let service = openapp_i18n::install_locale_service(openapp_geo::Locale::EN_US);
        let language = service.strings_locale_signal();
        let bridge = openapp_signals::guarded_effect(move || {
            let active = language.get();
            let translator = openapp_i18n::FluentTranslator::from_roots(
                &[active, openapp_geo::Locale::EN_US],
                &[std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n")],
            )
            .unwrap();
            openapp_i18n::install_translator(std::rc::Rc::new(translator));
        });
        openapp_signals::SignalRuntime::flush();
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "target");
        raw.push_paragraph("", RichStyle::plain());
        let target_at = raw
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret::start(),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let target = raw.create_anchor(target_at, AnchorGravity::Before).unwrap();
        let at = raw
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 1,
                    pos: BytePos(0),
                },
                affinity: Affinity::Downstream,
            })
            .unwrap();
        raw.insert_page_reference_selection(
            DocSelection::new(at),
            target,
            DocPageReferenceDisplay::Relative,
            None,
        )
        .unwrap();
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone()).paged(true);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 760.0,
            height: 900.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)))
        .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
        h.tick_until_idle();
        let revision = model.revision();
        let values = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            h.app()
                .runtime(h.window_id())
                .unwrap()
                .publish_full_ax_tree()
                .into_accesskit()
                .nodes
                .into_iter()
                .filter_map(|(_, node)| node.value().map(str::to_owned))
                .collect::<Vec<_>>()
        };
        assert!(values(&h).iter().any(|value| value == "above"));
        openapp_widgets_testkit::dump(&mut h, "g171-live-relative-en").unwrap();
        service.set_locale(openapp_geo::Locale::FR);
        assert!(
            h.app().window_needs_redraw(h.window_id()),
            "a locale switch owes actual native field repaint"
        );
        h.tick_until_idle();
        assert_eq!(model.revision(), revision);
        assert!(
            values(&h).iter().any(|value| value == "ci-dessus"),
            "AX consumes the same newly accepted French glyph label"
        );
        openapp_widgets_testkit::dump(&mut h, "g171-live-relative-fr").unwrap();
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        drop(bridge);
    });
}
