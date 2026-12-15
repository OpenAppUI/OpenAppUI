//! G172–G179 public native owner contracts; host policy stays outside the SDK.
use openapp_geo::LayoutDirection;
use openapp_model::CellAddr;
use openapp_text::*;
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle, RichDocPreview};
fn fixture() -> (SharedRichDocModel, RichDocAreaHandle) {
    let mut raw = RichDocModel::new();
    raw.push_paragraph("original", RichStyle::plain());
    raw.push_paragraph("second", RichStyle::plain());
    let model = SharedRichDocModel::new(raw);
    let handle = rich_doc_area_shared(model.clone()).handle();
    handle.set_caret(DocCaret::start());
    (model, handle)
}
fn append(queue: &mut RichDocPreview, block: usize, text: &str) -> DocReviewId {
    queue
        .append_review(|draft, state| {
            let p = draft.paragraph(block);
            let start = DocAddress::Document {
                block: p.id(),
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            };
            let end = DocAddress::Document {
                block: p.id(),
                pos: p.len(),
                affinity: Affinity::Downstream,
            };
            state.selection = draft
                .paste_special(
                    DocSelection::new(end).with_anchor(Some(start)),
                    DocPaste::Plain(text),
                )
                .unwrap();
            state.body_return = state.selection.caret;
            Ok::<_, ()>(())
        })
        .unwrap()
        .value
        .id
        .unwrap()
}
fn body_text(model: &SharedRichDocModel) -> Vec<String> {
    model
        .borrow_untracked()
        .blocks()
        .filter_map(|p| p.as_paragraph().map(|p| p.text().as_str().to_owned()))
        .collect()
}
#[test]
fn committed_views_are_historical_and_do_not_settle_or_invalidate_reviews() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let initial = handle.history_checkpoint();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let one = append(&mut queue, 0, "ONE");
        let two = append(&mut queue, 1, "TWO");
        let revision = model.revision();
        let state = handle.edit_state();
        handle.set_format(RunFormat::Underline, true);
        let view = queue.committed_view().unwrap();
        assert_eq!(view.model().full_text(), "original\nsecond");
        assert_eq!(view.checkpoint(), initial);
        assert_eq!(model.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(queue.reviews().len(), 2);
        assert!(handle.caret_format().underline.is_on());
        queue.accept_review(&one).unwrap();
        let prefix = queue.committed_view().unwrap();
        assert_eq!(prefix.model().full_text(), "ONE\nsecond");
        assert_eq!(prefix.checkpoint(), one.checkpoint());
        queue.reject_review(&two).unwrap();
        assert_eq!(body_text(&model), ["ONE", "second"]);
        assert_eq!(view.model().full_text(), "original\nsecond");
        assert_eq!(prefix.model().full_text(), "ONE\nsecond");
        assert!(matches!(
            queue.committed_view(),
            Err(DocPreviewError::Closed)
        ));
    });
}
#[test]
fn stale_committed_read_refuses_without_closing_or_rolling_back() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        append(&mut queue, 0, "ONE");
        model.edit(|draft| draft.insert_text(DocCaret::start(), "new "));
        let revision = model.revision();
        assert!(matches!(
            queue.committed_view(),
            Err(DocPreviewError::Edit(
                DocTransactionError::StaleRevision { .. }
            ))
        ));
        assert!(!queue.is_closed());
        assert_eq!(model.revision(), revision);
        drop(queue);
        assert_eq!(body_text(&model), ["new ONE", "second"]);
    });
}
#[test]
fn all_and_selective_verdicts_keep_pending_choices_and_subsequent_typing() {
    openapp_widgets_testkit::on_main(|| {
        for accept in [false, true] {
            for selective in [false, true] {
                let (model, handle) = fixture();
                let mut queue = handle.review_queue(model.revision()).unwrap();
                let id = append(&mut queue, 1, "Preview second");
                handle.set_caret(DocCaret::start());
                handle.set_format(RunFormat::Underline, true);
                let state = handle.edit_state();
                if selective {
                    if accept {
                        queue.accept_review(&id).unwrap();
                    } else {
                        queue.reject_review(&id).unwrap();
                    }
                } else if accept {
                    queue.accept_all().unwrap();
                } else {
                    queue.reject_all().unwrap();
                }
                assert_eq!(handle.edit_state(), state);
                assert!(handle.caret_format().underline.is_on());
                handle.insert_text(model.revision(), "Z").unwrap();
                assert!(
                    model
                        .borrow_untracked()
                        .paragraph(0)
                        .text()
                        .style_at(BytePos(0))
                        .underline
                );
                assert_eq!(body_text(&model)[1].starts_with("Preview"), accept);
            }
        }
    });
}
#[test]
fn reject_rebases_only_authored_pending_flags_and_drop_stays_strict() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        queue
            .append_review(|draft, _| {
                draft.set_run_format(
                    DocCaret::start(),
                    DocCaret {
                        block: 0,
                        pos: BytePos(8),
                    },
                    RunFormat::Bold,
                    true,
                );
                Ok::<_, ()>(())
            })
            .unwrap();
        handle.set_format(RunFormat::Bold, false);
        handle.set_format(RunFormat::Underline, true);
        queue.reject_all().unwrap();
        assert!(handle.caret_format().underline.is_on());
        assert!(!handle.caret_format().bold.is_on());
        handle.insert_text(model.revision(), "z").unwrap();
        let m = model.borrow_untracked();
        let s = m.paragraph(0).text().style_at(BytePos(0));
        assert!(s.underline);
        assert!(!s.bold);
        drop(m);
        let mut queue = handle.review_queue(model.revision()).unwrap();
        append(&mut queue, 1, "keep visible");
        handle.set_format(RunFormat::Italic, true);
        drop(queue);
        assert_eq!(body_text(&model)[1], "keep visible");
        assert!(handle.caret_format().italic.is_on());
    });
}
#[test]
fn collapsed_cell_commands_linked_insertion_and_explicit_whole_cell_share_history() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.push_paragraph("body", RichStyle::plain());
        raw.push_table(1, 1);
        assert!(raw.set_table_cell(
            1,
            CellAddr::new(0, 0),
            StyledParagraphCell::with_text("seed", RichStyle::plain())
        ));
        let address = {
            let t = raw.block(1).as_table().unwrap();
            DocAddress::Cell {
                table: t.id(),
                row: t.row_id(0).unwrap(),
                col: t.col_id(0).unwrap(),
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            }
        };
        let target = raw.create_bookmark("cell", address).unwrap();
        let model = SharedRichDocModel::new(raw);
        let handle = rich_doc_area_shared(model.clone()).handle();
        handle.go_to_reference(target).unwrap();
        let revision = model.revision();
        let out = handle
            .edit_characters(revision, RunEdit::absolute_flag(RunFormat::Italic, true))
            .unwrap();
        assert!(out.value);
        assert!(!out.changed);
        assert_eq!(model.revision(), revision);
        assert!(handle.caret_format().italic.is_on());
        assert!(
            !model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .text
                .style_at(BytePos(0))
                .italic
        );
        handle
            .insert_linked_text(revision, "é\n中", Some("https://example.test".into()))
            .unwrap();
        let cell = model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0);
        assert_eq!(cell.flat_text(), "é\n中seed");
        assert!(cell.paras[0].text.style_at(BytePos(0)).italic);
        assert_eq!(
            cell.paras[1].text.style_at(BytePos(0)).link.as_deref(),
            Some("https://example.test")
        );
        assert!(handle.undo());
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "seed"
        );
        assert!(handle.redo());
        handle
            .edit_cell_characters(
                model.revision(),
                RunEdit::absolute_flag(RunFormat::Bold, true),
            )
            .unwrap();
        assert!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[1]
                .text
                .style_at(BytePos(4))
                .bold
        );
        assert_eq!(
            model.borrow_untracked().paragraph(0).text().as_str(),
            "body"
        );
    });
}
#[test]
fn appearance_plan_validates_shadowed_values_and_net_noops_before_writing() {
    let mut raw = RichDocModel::new();
    raw.push_table(1, 1);
    let table = raw.block(0).id();
    let address = CellAddr::new(0, 0);
    let key = raw
        .block(0)
        .as_table()
        .unwrap()
        .border_segment(address, DocCellSide::Top, LayoutDirection::Ltr)
        .unwrap();
    let original = raw.block(0).as_table().unwrap().cell_or_default(0, 0).props;
    let changed = original.with_fill(Some(openapp_paint::Color::rgb(1, 2, 3)));
    let revision = raw.version();
    assert_eq!(
        raw.set_table_appearance(
            table,
            &[(address, changed), (address, original)],
            &[(key, Some(DocCellBorder::None)), (key, None)]
        ),
        Ok((0, false))
    );
    assert_eq!(raw.version(), revision);
    let invalid = DocCellBorder::Solid {
        width: f32::NAN,
        color: openapp_paint::Color::rgb(0, 0, 0),
    };
    assert_eq!(
        raw.set_table_appearance(
            table,
            &[(address, changed)],
            &[(key, Some(invalid)), (key, None)]
        ),
        Err(DocStyleError::InvalidDefinition)
    );
    assert_eq!(raw.version(), revision);
    assert_eq!(
        raw.block(0).as_table().unwrap().cell_or_default(0, 0).props,
        original
    );
}
#[test]
fn composed_select_all_format_survives_reject_and_undo_cannot_resurrect_ai() {
    openapp_widgets_testkit::on_main(|| {
        for selective in [false, true] {
            let (model, handle) = fixture();
            handle.set_caret(DocCaret::start());
            handle.insert_text(model.revision(), "user ").unwrap();
            let mut queue = handle.review_queue(model.revision()).unwrap();
            let one = append(&mut queue, 0, "ONE");
            append(&mut queue, 1, "TWO");
            handle.select_all();
            let maps = queue
                .format_characters(RunEdit::Toggle(RunFormat::Bold))
                .unwrap();
            assert!(maps.changed);
            assert!(!maps.value.is_empty());
            assert_eq!(queue.reviews().len(), 2);
            assert!(
                model
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .bold
            );
            assert!(
                queue
                    .committed_view()
                    .unwrap()
                    .model()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .bold
            );
            // Move to a resolvable caret before explicit cancellation.
            handle.set_caret(DocCaret::start());
            if selective {
                queue.reject_review(&one).unwrap();
            } else {
                queue.reject_all().unwrap();
            }
            assert_eq!(body_text(&model), ["user original", "second"]);
            assert!(
                model
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .bold
            );
            assert!(handle.undo());
            assert_eq!(body_text(&model), ["user original", "second"]);
            assert!(
                !model
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .bold
            );
            assert!(handle.undo());
            assert_eq!(body_text(&model), ["original", "second"]);
            assert!(handle.redo());
            assert!(handle.redo());
            assert_eq!(body_text(&model), ["user original", "second"]);
            assert!(
                model
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .bold
            );
        }
    });
}
#[test]
fn composed_formats_accept_in_native_order_and_partial_replacements_refuse_atomically() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let initial = handle.edit_state();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        append(&mut queue, 0, "replacement");
        append(&mut queue, 1, "TWO");
        handle.select(
            DocCaret {
                block: 0,
                pos: BytePos(1),
            }..DocCaret {
                block: 0,
                pos: BytePos(4),
            },
        );
        let revision = model.revision();
        let checkpoint = handle.history_checkpoint();
        assert!(matches!(
            queue.format_characters(RunEdit::Toggle(RunFormat::Bold)),
            Err(DocPreviewError::FormatConflict)
        ));
        assert_eq!(model.revision(), revision);
        assert_eq!(handle.history_checkpoint(), checkpoint);
        assert_eq!(queue.reviews().len(), 2);
        handle.select_all();
        queue
            .format_characters(RunEdit::Toggle(RunFormat::Bold))
            .unwrap();
        queue
            .format_characters(RunEdit::Toggle(RunFormat::Underline))
            .unwrap();
        queue.accept_all().unwrap();
        assert!(handle.undo());
        assert_eq!(body_text(&model), ["replacement", "TWO"]);
        assert!(
            model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .bold
        );
        assert!(
            !model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .underline
        );
        assert!(handle.undo());
        assert_eq!(body_text(&model), ["replacement", "TWO"]);
        assert!(
            !model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .bold
        );
        assert!(handle.undo());
        assert_eq!(body_text(&model), ["original", "second"]);
        assert_eq!(handle.edit_state(), initial);
    });
}
#[test]
fn combined_appearance_is_one_undo_step_and_preserves_pending_body_input() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.push_paragraph("body", RichStyle::plain());
        raw.push_table(2, 2);
        let table = raw.block(1).id();
        let address = CellAddr::new(0, 0);
        let key = raw
            .block(1)
            .as_table()
            .unwrap()
            .border_segment(address, DocCellSide::Right, LayoutDirection::Ltr)
            .unwrap();
        let model = SharedRichDocModel::new(raw);
        let handle = rich_doc_area_shared(model.clone()).handle();
        handle.set_caret(DocCaret::start());
        handle.set_format(RunFormat::Underline, true);
        let state = handle.edit_state();
        let props = DocCellProps::default().with_fill(Some(openapp_paint::Color::rgb(21, 31, 41)));
        assert!(
            handle
                .set_table_appearance(
                    model.revision(),
                    table,
                    &[(address, props)],
                    &[(key, Some(DocCellBorder::None))]
                )
                .unwrap()
                .changed
        );
        assert_eq!(handle.edit_state(), state);
        assert!(handle.caret_format().underline.is_on());
        assert!(handle.undo());
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .props,
            DocCellProps::default()
        );
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .border_segment_policy(&key),
            None
        );
        assert!(!handle.undo());
        assert!(handle.redo());
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .props,
            props
        );
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .border_segment_policy(&key),
            Some(DocCellBorder::None)
        );
    });
}
#[test]
fn mounted_paged_zoom_scrolls_paper_and_keeps_content_receipts_scroll_free() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::{Styled as _, WidgetApp};
        for rtl in [false, true] {
            let mut raw = RichDocModel::new();
            raw.push_paragraph(&"x".repeat(120), RichStyle::plain());
            let model = SharedRichDocModel::new(raw);
            let revision = model.revision();
            let area = rich_doc_area_shared(model.clone())
                .paged(true)
                .page_zoom(2.0)
                .font_size(16.0);
            let controller = area.controller().clone();
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
                width: 450.0,
                height: 320.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            h.app_mut().set_layout_direction(
                openapp_platform::WindowId::MAIN,
                if rtl {
                    openapp_geo::LayoutDirection::Rtl
                } else {
                    openapp_geo::LayoutDirection::Ltr
                },
            );
            for _ in 0..4 {
                h.tick();
            }
            let page = handle.page_rect(0).unwrap();
            assert!(
                controller.content_size_signal().peek().width
                    > controller.viewport_size_signal().peek().width
            );
            h.click_at(openapp_geo::Point::new(180.0, 180.0));
            h.tick();
            handle.set_caret(DocCaret {
                block: 0,
                pos: BytePos(45),
            });
            for _ in 0..4 {
                h.tick();
            }
            let offset = controller.offset_signal().peek();
            assert!(
                offset.x > 0.0,
                "right-hand caret must reveal through the native viewport"
            );
            let caret = handle.caret_rect_signal().peek().unwrap();
            assert!(caret.origin.x >= offset.x - 1.0);
            assert!(
                caret.origin.x + caret.size.width
                    <= offset.x + controller.viewport_size_signal().peek().width + 1.0,
                "caret {caret:?}, offset {offset:?}, viewport {:?}",
                controller.viewport_size_signal().peek()
            );
            openapp_widgets_testkit::dump(
                &mut h,
                if rtl {
                    "g179-reveal-rtl"
                } else {
                    "g179-reveal-ltr"
                },
            )
            .unwrap();
            assert_eq!(handle.page_rect(0).unwrap(), page);
            let content_caret = caret;
            controller
                .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 0.0));
            for _ in 0..3 {
                h.tick();
            }
            assert_eq!(handle.page_rect(0).unwrap(), page);
            assert_eq!(handle.caret_rect_signal().peek().unwrap(), content_caret);
            assert_eq!(model.revision(), revision);
            openapp_widgets_testkit::dump(
                &mut h,
                if rtl {
                    "g179-leading-rtl"
                } else {
                    "g179-leading-ltr"
                },
            )
            .unwrap();
        }
    });
}
#[test]
fn composed_partial_unchanged_span_and_prefix_reject_preserve_native_history() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let one = append(&mut queue, 1, "TWO");
        handle.select(
            DocCaret {
                block: 0,
                pos: BytePos(1),
            }..DocCaret {
                block: 0,
                pos: BytePos(4),
            },
        );
        let selection = handle.edit_state();
        queue
            .format_characters(RunEdit::absolute_flag(RunFormat::Italic, true))
            .unwrap();
        queue.reject_review(&one).unwrap();
        assert_eq!(handle.edit_state(), selection);
        assert!(
            !model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .italic
        );
        assert!(
            model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(2))
                .italic
        );
        assert!(handle.undo());
        assert_eq!(handle.edit_state(), selection);
        assert_eq!(body_text(&model), ["original", "second"]);
        assert!(
            !model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(2))
                .italic
        );
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let one = append(&mut queue, 0, "ONE");
        let two = append(&mut queue, 1, "TWO");
        handle.select_all();
        queue
            .format_characters(RunEdit::Toggle(RunFormat::Bold))
            .unwrap();
        queue
            .format_characters(RunEdit::Toggle(RunFormat::Underline))
            .unwrap();
        queue.accept_review(&one).unwrap();
        handle.set_caret(DocCaret::start());
        queue.reject_review(&two).unwrap();
        assert_eq!(body_text(&model), ["ONE", "second"]);
        assert!(
            model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .underline
        );
        assert!(handle.undo());
        assert_eq!(body_text(&model), ["ONE", "second"]);
        assert!(
            !model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .underline
        );
        assert!(handle.undo());
        assert_eq!(body_text(&model), ["ONE", "second"]);
        assert!(
            !model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .bold
        );
        assert!(handle.undo());
        assert_eq!(body_text(&model), ["original", "second"]);
    });
}
#[test]
fn composed_format_then_ordinary_typing_or_undo_promotes_the_same_native_interval() {
    openapp_widgets_testkit::on_main(|| {
        for typing in [false, true] {
            let (model, handle) = fixture();
            let mut queue = handle.review_queue(model.revision()).unwrap();
            append(&mut queue, 0, "ONE");
            append(&mut queue, 1, "TWO");
            handle.select_all();
            queue
                .format_characters(RunEdit::Toggle(RunFormat::Bold))
                .unwrap();
            if typing {
                handle.set_caret(DocCaret::start());
                handle.insert_text(model.revision(), "u").unwrap();
                assert!(handle.undo());
                assert_eq!(body_text(&model), ["ONE", "TWO"]);
            }
            assert!(handle.undo());
            assert_eq!(body_text(&model), ["ONE", "TWO"]);
            assert!(
                !model
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .bold
            );
            assert!(matches!(
                queue.reject_all(),
                Err(DocPreviewError::Edit(
                    DocTransactionError::StaleRevision { .. }
                ))
            ));
            drop(queue);
            assert!(handle.undo());
            assert_eq!(body_text(&model), ["original", "second"]);
            assert!(handle.redo());
            assert!(handle.redo());
            if typing {
                assert!(handle.redo());
                assert_eq!(body_text(&model), ["uONE", "TWO"]);
            } else {
                assert_eq!(body_text(&model), ["ONE", "TWO"]);
            }
            // Ordinary insertion keeps the native start-boundary policy. Compare
            // a no-preview control and separately require the formatted old bytes.
            let (control, plain_handle) = fixture();
            plain_handle.select_all();
            plain_handle.set_format(RunFormat::Bold, true);
            if typing {
                plain_handle.set_caret(DocCaret::start());
                plain_handle.insert_text(control.revision(), "u").unwrap();
            }
            assert_eq!(
                model
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .bold,
                control
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .bold
            );
            assert!(
                model
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(usize::from(typing)))
                    .bold
            );
        }
    });
}
#[test]
fn composed_accepted_descendant_cascade_never_replays_callbacks_or_rejected_text() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let calls = std::cell::Cell::new(0);
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let mut ids = Vec::new();
        for block in 0..2 {
            ids.push(
                queue
                    .append_review(|draft, state| {
                        calls.set(calls.get() + 1);
                        state.selection = draft
                            .edit_text(
                                state.selection,
                                DocTextEdit::Insert(if block == 0 { "A" } else { "B" }),
                            )
                            .unwrap();
                        state.body_return = state.selection.caret;
                        Ok::<_, ()>(())
                    })
                    .unwrap()
                    .value
                    .id
                    .unwrap(),
            );
        }
        handle.select_all();
        queue
            .format_characters(RunEdit::absolute_flag(RunFormat::Bold, true))
            .unwrap();
        queue.accept_review(&ids[1]).unwrap();
        handle.set_caret(DocCaret::start());
        let result = queue.reject_review(&ids[0]).unwrap();
        assert_eq!(result.value.discarded, ids);
        assert_eq!(calls.get(), 2);
        assert_eq!(body_text(&model), ["original", "second"]);
        assert!(handle.undo());
        assert_eq!(body_text(&model), ["original", "second"]);
        assert!(handle.redo());
        assert_eq!(body_text(&model), ["original", "second"]);
        assert_eq!(calls.get(), 2);
    });
}
#[test]
fn selected_original_cell_link_rewrites_exact_utf8_bytes_and_undo() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.push_paragraph("parked", RichStyle::plain());
        raw.push_table(1, 1);
        assert!(raw.set_table_cell(
            1,
            CellAddr::new(0, 0),
            StyledParagraphCell::with_text("éab中", RichStyle::plain())
        ));
        let t = raw.block(1).as_table().unwrap();
        let at = |pos| DocAddress::Cell {
            table: t.id(),
            row: t.row_id(0).unwrap(),
            col: t.col_id(0).unwrap(),
            pos: BytePos(pos),
            affinity: Affinity::Downstream,
        };
        let selection = DocSelection::new(at(7)).with_anchor(Some(at(2)));
        let target = raw
            .create_bookmark_range(
                "range",
                selection,
                AnchorGravity::After,
                AnchorGravity::Before,
            )
            .unwrap();
        let model = SharedRichDocModel::new(raw);
        let handle = rich_doc_area_shared(model.clone()).handle();
        handle.select_reference(target).unwrap();
        let state = handle.edit_state();
        assert!(
            handle
                .edit_characters(
                    model.revision(),
                    RunEdit::Link(Some("https://example.test".into()))
                )
                .unwrap()
                .changed
        );
        assert_eq!(handle.edit_state(), state);
        let cell = model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0);
        assert_eq!(cell.paras[0].text.style_at(BytePos(0)).link, None);
        assert_eq!(
            cell.paras[0].text.style_at(BytePos(2)).link.as_deref(),
            Some("https://example.test")
        );
        assert_eq!(
            cell.paras[0].text.style_at(BytePos(4)).link.as_deref(),
            Some("https://example.test")
        );
        assert!(handle.undo());
        assert!(model
            .borrow_untracked()
            .run_format(selection)
            .unwrap()
            .styles()
            .iter()
            .all(|s| s.link.is_none()));
        assert!(!handle.undo());
        assert_eq!(
            model.borrow_untracked().paragraph(0).text().as_str(),
            "parked"
        );
    });
}
#[test]
fn header_and_footer_linked_typing_use_the_same_pending_slot_and_native_undo() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::WidgetApp;
        for role in [PageRegionRole::Header, PageRegionRole::Footer] {
            let mut raw = RichDocModel::new();
            raw.push_paragraph("parked", RichStyle::plain());
            let region = raw
                .create_region(vec![RegionParagraphContent::default()
                    .with_text(StyledString::with_text("seed", RichStyle::plain()))])
                .unwrap();
            raw.set_page_region(
                role,
                Some(PageRegionBinding::new(region).with_settings(Default::default())),
            )
            .unwrap();
            let at = raw
                .address_of(ResolvedDocAddress::Region {
                    region,
                    paragraph: 0,
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            let target = raw.create_bookmark("region", at).unwrap();
            let model = SharedRichDocModel::new(raw);
            let area = rich_doc_area_shared(model.clone()).paged(true);
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
                width: 700.0,
                height: 700.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            for _ in 0..3 {
                h.tick();
            }
            handle.go_to_reference(target).unwrap();
            let revision = model.revision();
            handle
                .edit_characters(revision, RunEdit::absolute_flag(RunFormat::Underline, true))
                .unwrap();
            assert_eq!(model.revision(), revision);
            assert!(handle.caret_format().underline.is_on());
            handle
                .insert_linked_text(revision, "λ", Some("https://example.test".into()))
                .unwrap();
            let end = handle.edit_state().selection.caret;
            let styles = model
                .borrow_untracked()
                .run_format(DocSelection::new(end).with_anchor(Some(at)))
                .unwrap();
            assert!(styles
                .styles()
                .iter()
                .all(|s| s.underline && s.link.as_deref() == Some("https://example.test")));
            assert_eq!(
                model
                    .borrow_untracked()
                    .region(region)
                    .unwrap()
                    .paragraphs()[0]
                    .text()
                    .as_str(),
                "λseed"
            );
            assert!(handle.undo());
            assert_eq!(
                model
                    .borrow_untracked()
                    .region(region)
                    .unwrap()
                    .paragraphs()[0]
                    .text()
                    .as_str(),
                "seed"
            );
            assert!(!handle.undo());
            assert_eq!(
                model.borrow_untracked().paragraph(0).text().as_str(),
                "parked"
            );
        }
    });
}
#[test]
fn formatting_an_empty_review_queue_creates_only_its_independent_undo_step() {
    openapp_widgets_testkit::on_main(|| {
        for accept in [false, true] {
            let (model, handle) = fixture();
            let mut queue = handle.review_queue(model.revision()).unwrap();
            handle.select_all();
            queue
                .format_characters(RunEdit::absolute_flag(RunFormat::Bold, true))
                .unwrap();
            assert!(queue.reviews().is_empty());
            assert_eq!(
                queue.committed_view().unwrap().checkpoint(),
                handle.history_checkpoint()
            );
            let out = if accept {
                queue.accept_all()
            } else {
                queue.reject_all()
            };
            assert!(!out.unwrap().changed);
            assert!(
                model
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .bold
            );
            assert!(handle.undo());
            assert!(
                !model
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .bold
            );
            assert!(!handle.undo());
            assert!(handle.redo());
            assert!(
                model
                    .borrow_untracked()
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .bold
            );
            assert!(!handle.redo());
        }
    });
}
#[test]
fn body_pending_readback_and_typing_share_the_exact_upstream_native_address() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.push_paragraph("seed", RichStyle::plain());
        let at = DocAddress::Document {
            block: raw.block(0).id(),
            pos: BytePos(0),
            affinity: Affinity::Upstream,
        };
        let target = raw.create_bookmark("upstream", at).unwrap();
        let model = SharedRichDocModel::new(raw);
        let handle = rich_doc_area_shared(model.clone()).handle();
        handle.go_to_reference(target).unwrap();
        let revision = model.revision();
        let color = openapp_paint::Color::rgb(11, 22, 133);
        handle
            .edit_characters(revision, RunEdit::Color(Some(color)))
            .unwrap();
        handle
            .edit_characters(revision, RunEdit::absolute_flag(RunFormat::Underline, true))
            .unwrap();
        assert_eq!(model.revision(), revision);
        assert_eq!(handle.caret_format().color, Some(color));
        assert!(handle.caret_format().underline.is_on());
        handle.insert_text(revision, "x").unwrap();
        let m = model.borrow_untracked();
        let style = m.paragraph(0).text().style_at(BytePos(0));
        assert_eq!(style.color, Some(color));
        assert!(style.underline);
    });
}
#[test]
fn rejected_composed_review_keys_retire_but_accepted_prefix_keys_remain_reachable() {
    openapp_widgets_testkit::on_main(|| {
        for prefix in [false, true] {
            let (model, handle) = fixture();
            let mut queue = handle.review_queue(model.revision()).unwrap();
            let one = append(&mut queue, 0, "ONE");
            let two = append(&mut queue, 1, "TWO");
            handle.select_all();
            queue
                .format_characters(RunEdit::Toggle(RunFormat::Bold))
                .unwrap();
            if prefix {
                queue.accept_review(&one).unwrap();
            }
            handle.set_caret(DocCaret::start());
            queue.reject_all().unwrap();
            let keys = handle.history_checkpoints();
            assert!(!keys.contains(&two.checkpoint()));
            assert_eq!(keys.contains(&one.checkpoint()), prefix);
            assert!(handle.undo());
            assert!(!handle.history_checkpoints().contains(&two.checkpoint()));
            assert!(handle.redo());
            assert!(!handle.history_checkpoints().contains(&two.checkpoint()));
            assert_eq!(
                body_text(&model),
                if prefix {
                    vec!["ONE", "second"]
                } else {
                    vec!["original", "second"]
                }
            );
        }
    });
}
#[test]
fn select_all_composition_keeps_terminal_atomic_blocks_and_rejects_only_ai_source() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.push_paragraph("original", RichStyle::plain());
        raw.push_rule();
        let rule = raw.block(1).id();
        let model = SharedRichDocModel::new(raw);
        let handle = rich_doc_area_shared(model.clone()).handle();
        handle.set_caret(DocCaret::start());
        let mut queue = handle.review_queue(model.revision()).unwrap();
        append(&mut queue, 0, "replacement");
        handle.select_all();
        queue
            .format_characters(RunEdit::absolute_flag(RunFormat::Bold, true))
            .unwrap();
        assert_eq!(model.borrow_untracked().block(1).id(), rule);
        handle.set_caret(DocCaret::start());
        queue.reject_all().unwrap();
        assert_eq!(
            model.borrow_untracked().paragraph(0).text().as_str(),
            "original"
        );
        assert!(
            model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .bold
        );
        assert_eq!(model.borrow_untracked().block(1).id(), rule);
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().block(1).id(), rule);
        assert!(
            !model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .bold
        );
    });
}
#[test]
fn whole_region_composition_projects_reminted_paragraphs_without_replaying_callbacks() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.push_paragraph("body", RichStyle::plain());
        let content = |text: &str| {
            RegionParagraphContent::default()
                .with_text(StyledString::with_text(text, RichStyle::plain()))
        };
        let region = raw.create_region(vec![content("original")]).unwrap();
        let model = SharedRichDocModel::new(raw);
        let calls = std::cell::Cell::new(0);
        let mut preview = model.review_queue(model.revision()).unwrap();
        preview
            .append_review(|draft| {
                calls.set(calls.get() + 1);
                draft
                    .replace_region_content(region, vec![content("first"), content("second")])
                    .unwrap();
                Ok::<_, ()>(())
            })
            .unwrap();
        let selection = {
            let m = model.borrow_untracked();
            let paragraphs = m.region(region).unwrap().paragraphs();
            DocSelection::new(DocAddress::Region {
                region,
                block: paragraphs[1].id(),
                pos: paragraphs[1].len(),
                affinity: Affinity::Upstream,
            })
            .with_anchor(Some(DocAddress::Region {
                region,
                block: paragraphs[0].id(),
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            }))
        };
        preview
            .format_characters(selection, RunEdit::absolute_flag(RunFormat::Bold, true))
            .unwrap();
        assert!(
            preview
                .committed_view()
                .unwrap()
                .model()
                .region(region)
                .unwrap()
                .paragraphs()[0]
                .text()
                .style_at(BytePos(0))
                .bold
        );
        preview.reject_all().unwrap();
        assert_eq!(calls.get(), 1);
        assert_eq!(
            model
                .borrow_untracked()
                .region(region)
                .unwrap()
                .paragraphs()[0]
                .text()
                .as_str(),
            "original"
        );
        assert!(
            model
                .borrow_untracked()
                .region(region)
                .unwrap()
                .paragraphs()[0]
                .text()
                .style_at(BytePos(0))
                .bold
        );
        assert_eq!(
            model.borrow_untracked().paragraph(0).text().as_str(),
            "body"
        );
    });
}
#[test]
fn valid_drop_of_composed_preview_retires_rejected_keys_and_keeps_formatting() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        handle.select_all();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let id = queue
            .append_review(|draft, _| {
                draft.insert_text(DocCaret::start(), "AI ");
                Ok::<_, ()>(())
            })
            .unwrap()
            .value
            .id
            .unwrap();
        queue
            .format_characters(RunEdit::absolute_flag(RunFormat::Bold, true))
            .unwrap();
        let visible = handle.history_checkpoint();
        drop(queue);
        assert_eq!(body_text(&model), ["original", "second"]);
        assert!(
            model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .bold
        );
        let keys = handle.history_checkpoints();
        assert!(!keys.contains(&id.checkpoint()));
        assert!(!keys.contains(&visible));
        assert!(handle.undo());
        assert_eq!(body_text(&model), ["original", "second"]);
        assert!(
            !model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .bold
        );
        assert!(!handle.undo());
        assert!(handle.redo());
        assert_eq!(body_text(&model), ["original", "second"]);
    });
}
#[test]
fn native_hit_testing_inverts_horizontal_paper_panning_in_both_layout_directions() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::{Styled as _, WidgetApp};
        for rtl in [false, true] {
            let mut raw = RichDocModel::new();
            raw.push_paragraph(&"x".repeat(120), RichStyle::plain());
            let model = SharedRichDocModel::new(raw);
            let revision = model.revision();
            let area = rich_doc_area_shared(model.clone())
                .paged(true)
                .page_zoom(2.0)
                .font_size(16.0);
            let controller = area.controller().clone();
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
                width: 450.0,
                height: 320.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            h.app_mut().set_layout_direction(
                openapp_platform::WindowId::MAIN,
                if rtl {
                    openapp_geo::LayoutDirection::Rtl
                } else {
                    openapp_geo::LayoutDirection::Ltr
                },
            );
            for _ in 0..3 {
                h.tick();
            }
            controller.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(300.0, 0.0),
            );
            handle.set_caret(DocCaret {
                block: 0,
                pos: BytePos(20),
            });
            for _ in 0..3 {
                h.tick();
            }
            let caret = handle.caret_rect_signal().peek().unwrap();
            let offset = controller.offset_signal().peek();
            let point = openapp_geo::Point::new(
                caret.origin.x - offset.x + 0.5,
                caret.origin.y - offset.y + caret.size.height * 0.5,
            );
            assert!(
                point.x > 20.0 && point.x < 420.0,
                "native source caret must be inside the panned paper viewport: {point:?}"
            );
            assert!(offset.x > 0.0);
            handle.set_caret(DocCaret {
                block: 0,
                pos: BytePos(21),
            });
            for _ in 0..2 {
                h.tick();
            }
            h.click_at(point);
            for _ in 0..3 {
                h.tick();
            }
            assert_eq!(
                handle.caret(),
                DocCaret {
                    block: 0,
                    pos: BytePos(20)
                }
            );
            assert_eq!(model.revision(), revision);
            openapp_widgets_testkit::dump(
                &mut h,
                if rtl { "g179-hit-rtl" } else { "g179-hit-ltr" },
            )
            .unwrap();
        }
    });
}
