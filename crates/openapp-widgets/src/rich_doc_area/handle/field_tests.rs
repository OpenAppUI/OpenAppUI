//! Native command/history controls only; field glyph preparation is unexecuted.
use super::*;
use openapp_text::{Affinity, DocAddress, DocFieldKind, DocSelection, ResolvedDocAddress};
fn seed(story: u8, readonly: bool) -> (RichDocAreaHandle, DocAddress) {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "body");
    let at = match story {
        0 => model
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 0,
                    pos: BytePos(0),
                },
                affinity: Affinity::Downstream,
            })
            .unwrap(),
        1 => {
            model.insert_table_block(
                DocCaret {
                    block: 0,
                    pos: BytePos(4),
                },
                1,
                1,
            );
            model
                .address_of(ResolvedDocAddress::Cell {
                    caret: openapp_text::CellCaret::new(1, 0, 0, BytePos(0)),
                    affinity: Affinity::Downstream,
                })
                .unwrap()
        }
        _ => {
            let region = model
                .create_region(vec![openapp_text::RegionParagraphContent::default()])
                .unwrap();
            model
                .set_page_region(
                    openapp_text::PageRegionRole::Header,
                    Some(
                        openapp_text::PageRegionBinding::new(region)
                            .with_settings(Default::default()),
                    ),
                )
                .unwrap();
            model
                .address_of(ResolvedDocAddress::Region {
                    region,
                    paragraph: 0,
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                })
                .unwrap()
        }
    };
    let h = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
        .read_only(readonly)
        .handle();
    let mut state = h.edit_state();
    state.selection = DocSelection::new(at);
    state.region_occurrence = (story == 2).then_some(openapp_text::RegionOccurrenceHint::new(
        0,
        openapp_text::PageRegionRole::Header,
    ));
    h.session.restore(state);
    (h, at)
}
#[test]
fn field_command_uses_one_native_history_and_original_payload_in_all_three_stories() {
    for story in 0..3 {
        let (h, at) = seed(story, false);
        let before = h.edit_state();
        let body = h
            .model
            .borrow_untracked()
            .paragraph(0)
            .text()
            .as_str()
            .to_owned();
        let id = h.insert_field(DocFieldKind::PageNumber).unwrap();
        let after = h.edit_state();
        let (_, payload) = h.model.borrow_untracked().object_at_address(at).unwrap();
        assert_eq!(
            h.model.borrow_untracked().field_at_address(at),
            Some(DocFieldKind::PageNumber)
        );
        assert_eq!(after.region_occurrence, before.region_occurrence);
        assert_eq!(h.history.borrow().undo_len(), 1);
        if story != 0 {
            assert_eq!(
                h.model.borrow_untracked().paragraph(0).text().as_str(),
                body,
                "native source insert never falls through to parked body"
            );
        }
        assert!(h.undo());
        assert_eq!(h.edit_state(), before);
        assert!(h.model.borrow_untracked().field_at_address(at).is_none());
        assert!(!h.undo());
        assert!(h.redo());
        assert_eq!(h.edit_state(), after);
        let (restored_id, restored) = h.model.borrow_untracked().object_at_address(at).unwrap();
        assert_eq!(restored_id, id);
        assert!(Rc::ptr_eq(&payload, &restored));
    }
}
#[test]
fn textual_field_insertion_consumes_body_and_region_pending_intent_in_its_one_history_step() {
    for story in [0, 2] {
        let (h, at) = seed(story, false);
        let before = h.edit_state();
        let revision = h.model.revision();
        h.toggle_format(RunFormat::Bold);
        assert_eq!(h.model.revision(), revision);
        assert_eq!(h.history.borrow().undo_len(), 0);
        h.insert_field(DocFieldKind::TotalPages).unwrap();
        let after = h.edit_state();
        let query = h
            .model
            .borrow_untracked()
            .run_format(DocSelection::new(after.selection.caret).with_anchor(Some(at)))
            .unwrap();
        assert_eq!(query.styles().len(), 1);
        assert!(query.styles()[0].bold);
        assert!(h.pending_format.borrow().is_none());
        assert_eq!(h.history.borrow().undo_len(), 1);
        assert!(h.undo());
        assert_eq!(h.edit_state(), before);
        assert!(!h.undo());
    }
}
#[test]
fn unknown_field_reference_is_native_selection_revision_and_history_silent() {
    let (h, at) = seed(2, false);
    let stale = {
        let mut model = h.model.borrow_mut();
        let id = model
            .create_anchor(at, openapp_text::AnchorGravity::After)
            .unwrap();
        assert!(model.remove_anchor(id));
        id
    };
    let before = h.edit_state();
    let revision = h.model.revision();
    assert_eq!(h.insert_field(DocFieldKind::PageReference(stale)), None);
    assert_eq!(h.edit_state(), before);
    assert_eq!(h.model.revision(), revision);
    assert_eq!(h.history.borrow().undo_len(), 0);
}
#[test]
fn readonly_field_command_preserves_each_original_story_without_history() {
    for story in 0..3 {
        let (h, at) = seed(story, true);
        let before = h.edit_state();
        let revision = h.model.revision();
        assert_eq!(h.insert_field(DocFieldKind::PageNumber), None);
        assert_eq!(h.edit_state(), before);
        assert_eq!(h.model.revision(), revision);
        assert!(h.model.borrow_untracked().field_at_address(at).is_none());
        assert_eq!(h.history.borrow().undo_len(), 0);
    }
}
