//! Borrow actual native occurrence receipts. No layout/session/source cache.
use super::*;
use openapp_text::DocAddress;

/// Logical availability is separate from geometric preparation. In particular,
/// a current typed layout error never means the source has been deleted.
pub(super) fn available(model: &RichDocModel, address: DocAddress) -> bool {
    let DocAddress::Region { region, .. } = address else {
        return true;
    };
    model.resolve_address(address).is_some() && model.prepared_story_sources().contains(&region)
}

/// ONE ending for explicit exit, source retirement and loss of all bindings.
/// Cancel provisional/native input before moving the existing text selection.
pub(super) fn finish(
    session: &session::DocEditSession,
    preedit: &crate::editor::DocumentPreedit,
    repaint: &RefCell<Option<openapp_widget::RepaintHandle>>,
    history: &RefCell<DocHistory>,
    pending: &PendingSlot,
    gesture: &RefCell<Option<gestures::DocGesture>>,
    cell: &Signal<Selection2D>,
) -> bool {
    if !session.region_edit_active() {
        return false;
    }
    preedit.cancel(repaint);
    if !session.exit_region() {
        return false;
    }
    pending.borrow_mut().take();
    gestures::retire(gesture);
    history.borrow_mut().break_run();
    cell.set_if_changed(Selection2D::default());
    crate::editor::caret::repaint(repaint);
    true
}
impl RichDocAreaHandle {
    pub(super) fn finish_region_edit(&self) -> bool {
        finish(
            &self.session,
            &self.preedit,
            &self.editor_repaint,
            &self.history,
            &self.pending_format,
            &self.gesture,
            &self.cell_selection,
        )
    }
    pub(super) fn retire_unavailable_region(&self) -> bool {
        if !self.session.region_edit_active() {
            return false;
        }
        // An exclusive caller borrow is not source deletion. Keep the logical
        // owner and suppress geometry until it can be validated normally.
        let unavailable = self
            .model
            .try_borrow_untracked()
            .ok()
            .is_some_and(|m| !available(&m, self.session.edit_state().selection.caret));
        unavailable && self.finish_region_edit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_text::{PageRegionRole, RegionId, RegionOccurrenceHint, ResolvedDocAddress};
    fn handle() -> (RichDocAreaHandle, RegionId, DocAddress) {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "parked body");
        let r = m
            .create_region(vec![openapp_text::RegionParagraphContent::default()])
            .unwrap();
        m.set_page_region(
            PageRegionRole::Header,
            Some(openapp_text::PageRegionBinding::new(r).with_settings(Default::default())),
        )
        .unwrap();
        let address = m
            .address_of(ResolvedDocAddress::Region {
                region: r,
                paragraph: 0,
                pos: BytePos(0),
                affinity: openapp_text::Affinity::Downstream,
            })
            .unwrap();
        let h = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).handle();
        let mut state = h.edit_state();
        state.selection = openapp_text::DocSelection::new(address);
        state.region_occurrence = Some(RegionOccurrenceHint::new(3, PageRegionRole::Header));
        h.session.restore(state);
        (h, r, address)
    }
    // Start through the supported body adapter, then change the SAME session.
    // The provisional input remains bound to its original selection and is
    // stale before the common finisher cancels it. No fixture-only adapter.
    fn body_preedit_then_region_transition(h: &RichDocAreaHandle, text: &str) {
        let regional = h.edit_state();
        assert!(h.session.exit_region());
        h.preedit.apply(&UiEvent::ImeComposition {
            preedit: text.into(),
            cursor: None,
        });
        assert!(h.preedit.is_active());
        assert!(h.preedit.composition_is_current());
        h.session.restore(regional);
        assert!(!h.preedit.composition_is_current());
    }
    #[test]
    fn native_stage_region_refuses_provisional_input_until_mounted_adapter_exists() {
        let (h, _, _) = handle();
        let state = h.edit_state();
        let revision = h.model.revision();
        assert_eq!(
            h.preedit.apply(&UiEvent::ImeComposition {
                preedit: "unsupported".into(),
                cursor: None
            }),
            None
        );
        assert!(!h.preedit.is_active());
        assert_eq!(h.edit_state(), state);
        assert_eq!(h.model.revision(), revision);
        assert_eq!(h.history.borrow().undo_len(), 0);
    }
    #[test]
    fn retiring_parked_body_return_repairs_only_that_projection_and_keeps_live_region_owner() {
        let (h, _, address) = handle();
        {
            let mut m = h.model.borrow_mut();
            m.push_paragraph("retired", RichStyle::plain());
            m.push_paragraph("tail", RichStyle::plain());
        }
        let mut state = h.edit_state();
        state.body_return = h
            .model
            .borrow_untracked()
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 1,
                    pos: BytePos(2),
                },
                affinity: openapp_text::Affinity::Downstream,
            })
            .unwrap();
        h.session.restore(state);
        h.model.borrow_mut().delete_range(
            DocCaret {
                block: 0,
                pos: BytePos(11),
            },
            DocCaret {
                block: 2,
                pos: BytePos(0),
            },
        );
        assert!(h
            .model
            .borrow_untracked()
            .resolve_address(state.body_return)
            .is_none());
        h.session.reconcile();
        let repaired = h.edit_state();
        assert_eq!(repaired.selection.caret, address);
        assert_eq!(repaired.region_occurrence, state.region_occurrence);
        assert_ne!(repaired.body_return, state.body_return);
        assert!(repaired.is_valid_in(&h.model.borrow_untracked()));
        assert_eq!(h.history.borrow().undo_len(), 0);
    }
    #[test]
    fn body_only_structural_and_arbitrary_history_commands_refuse_before_callback_or_snapshot() {
        let (h, _, address) = handle();
        h.model.borrow_mut().push_rule();
        let before = h.model.borrow_untracked().full_text();
        let revision = h.model.revision();
        let history = h.history.borrow().undo_len();
        let called = std::cell::Cell::new(false);
        assert!(h
            .with_history(SnapshotSource::Structural, |_| called.set(true))
            .is_none());
        assert!(!called.get());
        assert!(h.insert_rule().is_none());
        assert!(h.insert_page_break().is_none());
        assert!(!h.select_block(h.block_id_for_test(1)));
        assert_eq!(h.model.revision(), revision);
        assert_eq!(h.history.borrow().undo_len(), history);
        assert_eq!(h.model.borrow_untracked().full_text(), before);
        assert_eq!(h.edit_state().selection.caret, address);
    }
    #[test]
    fn explicit_body_caret_placement_uses_the_same_cancel_before_source_exit() {
        let (h, _, _) = handle();
        body_preedit_then_region_transition(&h, "provisional");
        let revision = h.model.revision();
        h.set_caret(DocCaret {
            block: 0,
            pos: BytePos(3),
        });
        assert!(!h.preedit.is_active());
        assert!(!h.session.region_edit_active());
        assert_eq!(h.edit_state().region_occurrence, None);
        assert_eq!(
            h.caret(),
            DocCaret {
                block: 0,
                pos: BytePos(3)
            }
        );
        assert_eq!(h.model.revision(), revision);
        assert_eq!(h.history.borrow().undo_len(), 0);
    }
    #[test]
    fn select_all_and_plain_selected_text_use_the_same_native_region_without_body_projection() {
        let (h, _, _) = handle();
        assert!(h.edit_story_text(openapp_text::DocTextEdit::Insert("header")));
        h.select_all();
        assert_eq!(
            h.selected_text().map(|t| t.to_string()).as_deref(),
            Some("header")
        );
        let state = h.edit_state();
        assert!(matches!(
            state.selection.caret,
            DocAddress::Region {
                pos: BytePos(6),
                ..
            }
        ));
        assert!(matches!(
            state.selection.anchor,
            Some(DocAddress::Region {
                pos: BytePos(0),
                ..
            })
        ));
        assert_eq!(h.model.borrow_untracked().full_text(), "parked body");
    }
    #[test]
    fn attached_region_reference_without_navigable_view_is_not_a_deleted_target() {
        let (h, _, address) = handle();
        let id = h
            .model
            .borrow_mut()
            .create_bookmark("attached region", address)
            .unwrap();
        let state = h.edit_state();
        let revision = h.model.revision();
        assert_eq!(h.model.borrow_untracked().reference_target(id), Ok(address));
        assert_eq!(
            h.go_to_reference(id),
            Err(openapp_text::ReferenceError::UnavailableView)
        );
        assert_eq!(h.edit_state(), state);
        assert_eq!(h.model.revision(), revision);
        assert_eq!(h.history.borrow().undo_len(), 0);
    }
    #[test]
    fn pending_region_style_applies_to_native_source_and_one_undo_restores_occurrence() {
        let (h, r, address) = handle();
        let before = h.edit_state();
        let body = h.model.borrow_untracked().full_text();
        h.toggle_format(RunFormat::Bold);
        h.set_font_family(Some("native region family".into()));
        assert_eq!(h.pending_format.borrow().as_ref().unwrap().0, address);
        let toolbar = h.caret_format();
        assert_eq!(toolbar.bold, FormatState::On);
        assert_eq!(toolbar.font_family.as_deref(), Some("native region family"));
        assert!(h.edit_story_text(openapp_text::DocTextEdit::Insert("x")));
        {
            let m = h.model.borrow_untracked();
            let p = &m.region(r).unwrap().paragraphs()[0];
            assert_eq!(p.text().as_str(), "x");
            assert!(p.text().style_at(BytePos(0)).bold);
            assert_eq!(
                p.text().style_at(BytePos(0)).font_family.as_deref(),
                Some("native region family")
            );
            assert_eq!(m.full_text(), body);
        }
        assert_eq!(h.history.borrow().undo_len(), 1);
        assert!(h.undo());
        assert_eq!(h.edit_state(), before);
        assert_eq!(
            h.model.borrow_untracked().region(r).unwrap().paragraphs()[0]
                .text()
                .as_str(),
            ""
        );
        assert!(h.redo());
        assert_eq!(h.edit_state().region_occurrence, before.region_occurrence);
    }
    #[test]
    fn repeated_collapsed_absolute_region_flag_is_idempotent_before_next_native_insert() {
        let (h, r, _) = handle();
        h.set_format(RunFormat::Bold, true);
        h.set_format(RunFormat::Bold, true);
        assert_eq!(
            h.pending_format.borrow().as_ref().unwrap().1.flags,
            vec![openapp_text::RunEdit::absolute_flag(RunFormat::Bold, true)]
        );
        h.set_format(RunFormat::Bold, false);
        assert_eq!(
            h.pending_format.borrow().as_ref().unwrap().1.flags,
            vec![openapp_text::RunEdit::absolute_flag(RunFormat::Bold, false)]
        );
        h.set_format(RunFormat::Bold, false);
        assert_eq!(
            h.pending_format.borrow().as_ref().unwrap().1.flags,
            vec![openapp_text::RunEdit::absolute_flag(RunFormat::Bold, false)]
        );
        assert!(h.edit_story_text(openapp_text::DocTextEdit::Insert("plain")));
        assert!(
            !h.model.borrow_untracked().region(r).unwrap().paragraphs()[0]
                .text()
                .style_at(BytePos(0))
                .bold
        );
        assert_eq!(h.model.borrow_untracked().full_text(), "parked body");
    }
    #[test]
    fn range_region_request_uses_existing_single_history_bracket_and_redundant_set_is_silent() {
        let (h, r, start) = handle();
        assert!(h.edit_story_text(openapp_text::DocTextEdit::Insert("range")));
        let end = h.edit_state().selection.caret;
        h.session
            .set_selection(openapp_text::DocSelection::new(end).with_anchor(Some(start)));
        h.set_format(RunFormat::Italic, true);
        let undo = h.history.borrow().undo_len();
        let version = h.model.revision();
        h.set_format(RunFormat::Italic, true);
        assert_eq!(h.history.borrow().undo_len(), undo);
        assert_eq!(h.model.revision(), version);
        assert!(
            h.model.borrow_untracked().region(r).unwrap().paragraphs()[0]
                .text()
                .style_at(BytePos(0))
                .italic
        );
        assert!(h.undo());
        assert!(
            !h.model.borrow_untracked().region(r).unwrap().paragraphs()[0]
                .text()
                .style_at(BytePos(0))
                .italic
        );
        assert_eq!(h.model.borrow_untracked().full_text(), "parked body");
        assert_eq!(h.edit_state().region_occurrence.unwrap().page, 3);
    }
    #[test]
    fn one_pending_slot_keeps_same_byte_offsets_in_distinct_sources_separate() {
        let (h, _, address) = handle();
        let body = h.edit_state().body_return;
        toggle_pending(&h.pending_format, address, RunFormat::Bold);
        assert_eq!(h.pending_format.borrow().as_ref().unwrap().0, address);
        toggle_pending(&h.pending_format, body, RunFormat::Italic);
        let pending = h.pending_format.borrow();
        let (anchor, patch) = pending.as_ref().unwrap();
        assert_eq!(*anchor, body);
        assert_eq!(
            patch.flags,
            vec![openapp_text::RunEdit::Toggle(RunFormat::Italic)]
        );
    }
    #[test]
    fn source_retirement_cancels_provisional_input_before_body_fallback_without_history() {
        let (h, r, address) = handle();
        let body = h.edit_state().body_return;
        body_preedit_then_region_transition(&h, "pending");
        assert!(h.model.borrow_mut().remove_region(r));
        h.session.reconcile();
        assert_eq!(
            h.edit_state().selection.caret,
            address,
            "generic reconciliation cannot silently replace a regional input owner"
        );
        assert!(h.retire_unavailable_region());
        assert!(!h.preedit.is_active());
        assert_eq!(h.edit_state().selection.caret, body);
        assert_eq!(h.edit_state().region_occurrence, None);
        assert_eq!(h.model.borrow_untracked().full_text(), "parked body");
        assert_eq!(h.history.borrow().undo_len(), 0);
        assert!(!h.finish_region_edit());
    }
    #[test]
    fn current_live_source_under_exclusive_borrow_is_not_retired_as_deleted() {
        let (h, _, address) = handle();
        let guard = h.model.borrow_mut();
        assert!(!h.retire_unavailable_region());
        assert_eq!(h.edit_state().selection.caret, address);
        drop(guard);
        assert!(!h.retire_unavailable_region());
        assert_eq!(h.edit_state().region_occurrence.unwrap().page, 3);
    }
    #[test]
    fn removing_final_role_binding_uses_same_ending_but_keeps_native_source() {
        let (h, r, _) = handle();
        body_preedit_then_region_transition(&h, "pending");
        h.model
            .borrow_mut()
            .set_page_region(PageRegionRole::Header, None)
            .unwrap();
        assert!(h.retire_unavailable_region());
        assert!(!h.preedit.is_active());
        assert!(h.model.borrow_untracked().region(r).is_some());
        assert!(!h.session.region_edit_active());
        assert_eq!(h.history.borrow().undo_len(), 0);
    }
    #[test]
    fn native_region_keeps_primary_body_text_without_publishing_parked_caret_or_stale_preedit() {
        let (h, _, address) = handle();
        let area = rich_doc_area_shared(h.model.clone());
        let native = area.handle();
        let mut state = native.edit_state();
        state.selection = openapp_text::DocSelection::new(address);
        state.region_occurrence = Some(RegionOccurrenceHint::new(3, PageRegionRole::Header));
        native.session.restore(state);
        body_preedit_then_region_transition(&native, "pending source");
        let content = area
            .accessibility_text()
            .expect("primary BODY remains readable");
        assert_eq!(
            content
                .runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>(),
            "parked body"
        );
        assert_eq!(content.selection, None);
        assert!(native.preedit.is_active());
        assert!(!native.preedit.composition_is_current());
    }
}
