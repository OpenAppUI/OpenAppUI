//! G159: complete independent review verdicts through one native lease/history.
use openapp_text::*;
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle, RichDocPreview};
const ORIGINAL: [&str; 3] = ["First original", "Second original", "Third original"];
fn fixture() -> (SharedRichDocModel, RichDocAreaHandle) {
    let mut raw = RichDocModel::new();
    for text in ORIGINAL {
        raw.push_paragraph(text, RichStyle::plain());
    }
    let model = SharedRichDocModel::new(raw);
    let handle = rich_doc_area_shared(model.clone()).handle();
    handle.select(
        DocCaret::start()..DocCaret {
            block: 0,
            pos: BytePos(ORIGINAL[0].len()),
        },
    );
    handle.set_format(RunFormat::Bold, true);
    (model, handle)
}
fn texts(m: &SharedRichDocModel) -> Vec<String> {
    let m = m.borrow_untracked();
    (0..3)
        .map(|i| m.paragraph(i).text().as_str().into())
        .collect()
}
fn bold(m: &SharedRichDocModel) -> bool {
    m.borrow_untracked()
        .paragraph(0)
        .text()
        .style_at(BytePos(0))
        .bold
}
fn append(queue: &mut RichDocPreview, index: usize, text: &str) -> DocReviewId {
    let out = queue
        .append_review(|draft, state| {
            let paragraph = draft.paragraph(index);
            let block = paragraph.id();
            let start = DocAddress::Document {
                block,
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            };
            let end = DocAddress::Document {
                block,
                pos: paragraph.text().len(),
                affinity: Affinity::Downstream,
            };
            state.selection = draft
                .paste_special(
                    DocSelection::new(end).with_anchor(Some(start)),
                    DocPaste::Plain(text),
                )
                .ok_or(())?;
            state.body_return = state.selection.caret;
            state.selected_atomic = None;
            state.region_occurrence = None;
            Ok::<_, ()>(())
        })
        .unwrap();
    assert!(out.changed);
    assert_eq!(out.value.after, out.value.id.as_ref().unwrap().checkpoint());
    out.value.id.unwrap()
}
fn pending(queue: &RichDocPreview) -> Vec<DocReviewId> {
    queue
        .reviews()
        .into_iter()
        .filter(|r| r.status == DocReviewStatus::Pending)
        .map(|r| r.id)
        .collect()
}
#[test]
fn accept_oldest_reject_newest_then_accept_rest_retains_every_prior_history_step() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let user = handle.history_checkpoint();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let ids = [
            append(&mut queue, 0, "ONE"),
            append(&mut queue, 1, "TWO"),
            append(&mut queue, 2, "THREE"),
        ];
        assert_eq!(pending(&queue), ids);
        assert_eq!(texts(&model), ["ONE", "TWO", "THREE"]);
        let accepted = queue.accept_review(&ids[0]).unwrap();
        assert_eq!(accepted.value.accepted, [ids[0].clone()]);
        assert_eq!(accepted.value.committed, [ids[0].clone()]);
        assert_eq!(pending(&queue), ids[1..]);
        assert_eq!(texts(&model), ["ONE", "TWO", "THREE"]);
        let rejected = queue.reject_review(&ids[2]).unwrap();
        assert_eq!(rejected.value.discarded, [ids[2].clone()]);
        assert_eq!(pending(&queue), [ids[1].clone()]);
        assert_eq!(texts(&model), ["ONE", "TWO", "Third original"]);
        queue.accept_all().unwrap();
        assert!(queue.is_closed());
        assert!(handle.undo());
        assert_eq!(texts(&model), ["ONE", "Second original", "Third original"]);
        assert_eq!(handle.history_checkpoint(), ids[0].checkpoint());
        assert!(handle.undo());
        assert_eq!(texts(&model), ORIGINAL);
        assert!(bold(&model));
        assert_eq!(handle.history_checkpoint(), user);
        assert!(handle.undo());
        assert!(!bold(&model));
        for _ in 0..3 {
            assert!(handle.redo());
        }
        assert_eq!(texts(&model), ["ONE", "TWO", "Third original"]);
        assert!(!handle.redo());
    });
}
#[test]
fn accept_newest_keeps_older_pending_and_cascade_rejection_preserves_user_history() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let user = handle.history_checkpoint();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let ids = [
            append(&mut queue, 0, "ONE"),
            append(&mut queue, 1, "TWO"),
            append(&mut queue, 2, "THREE"),
        ];
        let accepted = queue.accept_review(&ids[2]).unwrap();
        assert_eq!(accepted.value.accepted, [ids[2].clone()]);
        assert!(accepted.value.committed.is_empty());
        assert_eq!(pending(&queue), ids[..2]);
        assert_eq!(texts(&model), ["ONE", "TWO", "THREE"]);
        let rejected = queue.reject_review(&ids[1]).unwrap();
        assert_eq!(rejected.value.discarded, ids[1..]);
        assert_eq!(pending(&queue), [ids[0].clone()]);
        assert_eq!(texts(&model), ["ONE", "Second original", "Third original"]);
        queue.reject_review(&ids[0]).unwrap();
        assert!(queue.is_closed());
        assert_eq!(texts(&model), ORIGINAL);
        assert!(bold(&model));
        assert_eq!(handle.history_checkpoint(), user);
        assert!(handle.undo());
        assert!(!bold(&model));
        assert!(handle.redo());
        assert!(bold(&model));
        assert!(!handle.redo());
        assert_eq!(texts(&model), ORIGINAL);
    });
}
#[test]
fn review_noop_and_failed_turns_publish_no_checkpoint_or_history() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let before = handle.history_checkpoint();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let revision = model.revision();
        let noop = queue.append_review(|_, _| Ok::<_, ()>(17)).unwrap();
        assert!(!noop.changed);
        assert!(noop.value.id.is_none());
        assert_eq!(noop.value.before, before);
        assert_eq!(noop.value.after, before);
        assert_eq!(noop.value.value, 17);
        assert!(queue.reviews().is_empty());
        let failed = queue.append_review(|draft, _| {
            draft.insert_text(DocCaret::start(), "refused");
            Err::<(), _>("no")
        });
        assert!(matches!(
            failed,
            Err(DocPreviewError::Edit(DocTransactionError::Rejected("no")))
        ));
        assert_eq!(model.revision(), revision);
        assert_eq!(handle.history_checkpoint(), before);
        assert!(queue.reviews().is_empty());
        drop(queue);
        assert!(handle.undo());
        assert!(!bold(&model));
        assert!(!handle.undo());
    });
}
#[test]
fn review_sidecars_use_native_before_after_checkpoints_and_redo() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let before = handle.history_checkpoint();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let id = append(&mut queue, 0, "ONE");
        let sidecars = std::collections::HashMap::from([
            (before.clone(), "before"),
            (id.checkpoint(), "after"),
        ]);
        queue.accept_all().unwrap();
        assert_eq!(sidecars.get(&handle.history_checkpoint()), Some(&"after"));
        assert!(handle.undo());
        assert_eq!(sidecars.get(&handle.history_checkpoint()), Some(&"before"));
        assert!(handle.redo());
        assert_eq!(sidecars.get(&handle.history_checkpoint()), Some(&"after"));
    });
}

#[test]
fn reverse_verdicts_flush_in_logical_order_without_replaying_callbacks() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let ids = [
            append(&mut queue, 0, "ONE"),
            append(&mut queue, 1, "TWO"),
            append(&mut queue, 2, "THREE"),
        ];
        for i in [2, 1] {
            let out = queue.accept_review(&ids[i]).unwrap();
            assert!(out.value.committed.is_empty());
        }
        let again = queue.accept_review(&ids[2]).unwrap();
        assert!(!again.changed);
        assert!(again.value.accepted.is_empty());
        let out = queue.accept_review(&ids[0]).unwrap();
        assert_eq!(out.value.committed, ids);
        assert!(queue.is_closed());
        for (checkpoint, expected) in [
            (ids[1].checkpoint(), vec!["ONE", "TWO", "Third original"]),
            (
                ids[0].checkpoint(),
                vec!["ONE", "Second original", "Third original"],
            ),
        ] {
            assert!(handle.undo());
            assert_eq!(texts(&model), expected);
            assert_eq!(handle.history_checkpoint(), checkpoint);
        }
        assert!(handle.undo());
        assert_eq!(texts(&model), ORIGINAL);
        assert!(bold(&model));
        assert!(handle.undo());
        assert!(!bold(&model));
    });
}
#[test]
fn accept_all_groups_only_remaining_interval_and_drop_keeps_committed_prefix() {
    openapp_widgets_testkit::on_main(|| {
        for accept in [false, true] {
            let (model, handle) = fixture();
            let mut queue = handle.review_queue(model.revision()).unwrap();
            let first = append(&mut queue, 0, "ONE");
            append(&mut queue, 1, "TWO");
            append(&mut queue, 2, "THREE");
            queue.accept_review(&first).unwrap();
            if accept {
                queue.accept_all().unwrap();
            }
            drop(queue);
            assert_eq!(
                texts(&model),
                if accept {
                    vec!["ONE", "TWO", "THREE"]
                } else {
                    vec!["ONE", "Second original", "Third original"]
                }
            );
            if accept {
                assert!(handle.undo());
                assert_eq!(texts(&model), ["ONE", "Second original", "Third original"]);
            }
            assert_eq!(handle.history_checkpoint(), first.checkpoint());
            assert!(handle.undo());
            assert_eq!(texts(&model), ORIGINAL);
            assert!(bold(&model));
            assert!(handle.undo());
            assert!(!bold(&model));
        }
    });
}
#[test]
fn selective_reject_retains_valid_navigation_and_refuses_unresolvable_navigation() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let first = append(&mut queue, 0, "ONE");
        let second = append(&mut queue, 1, "TWO");
        handle.set_caret(DocCaret {
            block: 2,
            pos: BytePos(1),
        });
        let navigation = handle.edit_state();
        queue.reject_review(&second).unwrap();
        assert_eq!(handle.edit_state(), navigation);
        assert_eq!(texts(&model), ["ONE", "Second original", "Third original"]);
        queue.reject_review(&first).unwrap();
        assert_eq!(handle.edit_state(), navigation);
        assert_eq!(texts(&model), ORIGINAL);
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let id = append(&mut queue, 0, "A much longer replacement paragraph");
        handle.set_caret(DocCaret {
            block: 0,
            pos: BytePos(30),
        });
        let revision = model.revision();
        assert!(matches!(
            queue.reject_review(&id),
            Err(DocPreviewError::Edit(DocTransactionError::InvalidEditState))
        ));
        assert_eq!(model.revision(), revision);
        handle.set_caret(DocCaret {
            block: 0,
            pos: BytePos(1),
        });
        queue.reject_review(&id).unwrap();
        assert_eq!(texts(&model), ORIGINAL);
    });
}
#[test]
fn live_undo_uses_existing_preview_policy_and_preserves_prior_user_history() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let first = append(&mut queue, 0, "ONE");
        append(&mut queue, 1, "TWO");
        queue.accept_review(&first).unwrap();
        assert!(handle.undo());
        assert_eq!(texts(&model), ORIGINAL);
        assert!(bold(&model));
        assert!(matches!(
            queue.reject_all(),
            Err(DocPreviewError::Edit(
                DocTransactionError::StaleRevision { .. }
            ))
        ));
        drop(queue);
        assert!(handle.undo());
        assert!(!bold(&model));
        for _ in 0..2 {
            assert!(handle.redo());
        }
        assert_eq!(texts(&model), ["ONE", "TWO", "Third original"]);
    });
}
#[test]
fn borrowed_selective_reject_is_retryable_after_navigation_and_drop_is_strict() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let id = append(&mut queue, 0, "ONE");
        handle.set_caret(DocCaret {
            block: 2,
            pos: BytePos(1),
        });
        let navigation = handle.edit_state();
        let reader = model.borrow_untracked();
        assert!(matches!(
            queue.reject_review(&id),
            Err(DocPreviewError::Edit(DocTransactionError::Borrowed))
        ));
        assert!(!queue.is_closed());
        drop(reader);
        queue.reject_review(&id).unwrap();
        assert_eq!(handle.edit_state(), navigation);
        assert_eq!(texts(&model), ORIGINAL);
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let id = append(&mut queue, 0, "ONE");
        handle.set_caret(DocCaret {
            block: 2,
            pos: BytePos(2),
        });
        queue.accept_review(&id).unwrap();
        drop(queue);
        assert_eq!(texts(&model), ["ONE", "Second original", "Third original"]);
    });
}
#[test]
fn queue_budget_noop_failed_panic_and_mode_guards_publish_atomically() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let mut single = handle.preview(model.revision()).unwrap();
        let called = std::cell::Cell::new(false);
        assert!(matches!(
            single.append_review(|_, _| {
                called.set(true);
                Ok::<_, ()>(())
            }),
            Err(DocPreviewError::WrongMode)
        ));
        assert!(!called.get());
        single.reject().unwrap();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        assert!(matches!(
            queue.update(|_, _| {
                called.set(true);
                Ok::<_, ()>(())
            }),
            Err(DocPreviewError::WrongMode)
        ));
        assert!(!called.get());
        assert!(matches!(
            model.preview(model.revision()),
            Err(DocPreviewError::AlreadyActive)
        ));
        let other = rich_doc_area_shared(model.clone()).handle();
        assert!(matches!(
            other.review_queue(model.revision()),
            Err(DocPreviewError::AlreadyActive)
        ));
        let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            queue.append_review::<(), ()>(|draft, _| {
                draft.insert_text(DocCaret::start(), "discard");
                panic!("discard isolated turn")
            })
        }));
        assert!(unwind.is_err());
        assert!(queue.reviews().is_empty());
        assert_eq!(texts(&model), ORIGINAL);
        let mut first = None;
        for i in 0..100 {
            let id = append(&mut queue, 0, &format!("Turn {i}"));
            if first.is_none() {
                first = Some(id);
            }
        }
        let revision = model.revision();
        let marker = handle.history_checkpoint();
        assert!(!queue.append_review(|_, _| Ok::<_, ()>(())).unwrap().changed);
        let refusal = queue.append_review(|draft, _| {
            draft.insert_text(DocCaret::start(), "overflow");
            Ok::<_, ()>(())
        });
        assert!(matches!(refusal, Err(DocPreviewError::ReviewLimit)));
        assert_eq!(model.revision(), revision);
        assert_eq!(handle.history_checkpoint(), marker);
        assert_eq!(queue.reviews().len(), 100);
        queue.accept_review(&first.unwrap()).unwrap();
        append(&mut queue, 0, "Freed budget");
        queue.reject_all().unwrap();
        assert_eq!(
            texts(&model),
            ["Turn 0", "Second original", "Third original"]
        );
    });
}
#[test]
fn foreign_review_and_newer_ordinary_edit_never_restore_obsolete_content() {
    openapp_widgets_testkit::on_main(|| {
        let (other_model, other_handle) = fixture();
        let mut other = other_handle.review_queue(other_model.revision()).unwrap();
        let foreign = append(&mut other, 0, "OTHER");
        let (model, handle) = fixture();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let first = append(&mut queue, 0, "ONE");
        append(&mut queue, 1, "TWO");
        let revision = model.revision();
        assert!(matches!(
            queue.accept_review(&foreign),
            Err(DocPreviewError::UnknownReview)
        ));
        assert!(matches!(
            queue.reject_review(&foreign),
            Err(DocPreviewError::UnknownReview)
        ));
        assert_eq!(model.revision(), revision);
        queue.accept_review(&first).unwrap();
        handle
            .transaction(model.revision(), |draft, _| {
                draft.insert_text(DocCaret::start(), "user ");
                Ok::<_, ()>(())
            })
            .unwrap();
        assert!(matches!(
            queue.reject_all(),
            Err(DocPreviewError::Edit(
                DocTransactionError::StaleRevision { .. }
            ))
        ));
        drop(queue);
        assert_eq!(texts(&model), ["user ONE", "TWO", "Third original"]);
        assert!(handle.undo());
        assert_eq!(texts(&model), ["ONE", "TWO", "Third original"]);
        assert!(handle.undo());
        assert_eq!(texts(&model), ["ONE", "Second original", "Third original"]);
        assert!(handle.undo());
        assert_eq!(texts(&model), ORIGINAL);
        assert!(bold(&model));
    });
}
#[test]
fn read_only_queue_refuses_publication_but_can_cancel_its_owned_interval() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        for text in ORIGINAL {
            raw.push_paragraph(text, RichStyle::plain());
        }
        let model = SharedRichDocModel::new(raw);
        let denied = openapp_signals::Signal::new(false);
        let area = rich_doc_area_shared(model.clone()).read_only(denied.clone());
        let handle = area.handle();
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let id = append(&mut queue, 0, "ONE");
        let revision = model.revision();
        denied.set(true);
        let called = std::cell::Cell::new(false);
        assert!(matches!(
            queue.append_review(|_, _| {
                called.set(true);
                Ok::<_, ()>(())
            }),
            Err(DocPreviewError::Edit(DocTransactionError::EditDenied))
        ));
        assert!(!called.get());
        assert!(matches!(
            queue.accept_review(&id),
            Err(DocPreviewError::Edit(DocTransactionError::EditDenied))
        ));
        assert_eq!(model.revision(), revision);
        queue.reject_review(&id).unwrap();
        assert_eq!(texts(&model), ORIGINAL);
        assert!(!handle.undo());
    });
}
#[test]
fn mounted_review_queue_preserves_live_composition_and_renders_partial_verdicts() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{
            input_recipe::{MouseDown, MouseUp},
            Modifiers, MouseButton,
        };
        use openapp_widget::WidgetApp;
        let mut raw = RichDocModel::new();
        for text in ORIGINAL {
            raw.push_paragraph(text, RichStyle::plain());
        }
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
        let pos = openapp_geo::Point::new(16.0, 16.0);
        h.dispatch_event(
            &MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick();
        handle.select(
            DocCaret::start()..DocCaret {
                block: 0,
                pos: BytePos(ORIGINAL[0].len()),
            },
        );
        handle.set_format(RunFormat::Bold, true);
        let mut queue = handle.review_queue(model.revision()).unwrap();
        let ids = [
            append(&mut queue, 0, "ONE"),
            append(&mut queue, 1, "TWO"),
            append(&mut queue, 2, "THREE"),
        ];
        let dump = |h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>, name: &str| {
            for _ in 0..3 {
                h.tick();
            }
            if let Some(path) = std::env::var_os("OPENAPP_G159_EVIDENCE_DIR") {
                let path = std::path::PathBuf::from(path);
                std::fs::create_dir_all(&path).unwrap();
                h.snapshot().write_png(&path.join(name));
            }
        };
        dump(&mut h, "queue-visible.png");
        queue.accept_review(&ids[0]).unwrap();
        queue.reject_review(&ids[2]).unwrap();
        dump(&mut h, "queue-partial.png");
        let revision = model.revision();
        h.dispatch_event(&openapp_widget::UiEvent::ImeComposition {
            preedit: "marked".into(),
            cursor: Some((0, 6)),
        });
        let called = std::cell::Cell::new(false);
        assert!(matches!(
            queue.append_review(|_, _| {
                called.set(true);
                Ok::<_, ()>(())
            }),
            Err(DocPreviewError::InputBusy)
        ));
        assert!(!called.get());
        assert!(matches!(
            queue.accept_all(),
            Err(DocPreviewError::InputBusy)
        ));
        assert!(matches!(
            queue.reject_all(),
            Err(DocPreviewError::InputBusy)
        ));
        assert_eq!(model.revision(), revision);
        h.dispatch_event(&openapp_widget::UiEvent::ImeCommit {
            text: "typed".into(),
        });
        h.tick();
        assert!(model.borrow_untracked().full_text().contains("typed"));
        assert!(matches!(
            queue.reject_all(),
            Err(DocPreviewError::Edit(
                DocTransactionError::StaleRevision { .. }
            ))
        ));
        drop(queue);
        assert!(handle.undo());
        assert_eq!(texts(&model), ["ONE", "TWO", "Third original"]);
        assert!(handle.undo());
        assert_eq!(texts(&model), ["ONE", "Second original", "Third original"]);
        assert!(handle.undo());
        assert_eq!(texts(&model), ORIGINAL);
        assert!(bold(&model));
    });
}
