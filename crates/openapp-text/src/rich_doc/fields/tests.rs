//! Semantic native source controls; no page-number rendering claim.
use super::*;
use crate::{
    Affinity, AnchorGravity, CellCaret, DocCaret, DocEditState, DocHistory, RegionParagraphContent,
    ResolvedDocAddress, RichStyle, SnapshotSource, StyledString,
};
fn seed() -> RichDocModel {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "body");
    m
}
fn body(m: &RichDocModel, byte: usize) -> DocAddress {
    m.address_of(ResolvedDocAddress::Document {
        caret: DocCaret {
            block: 0,
            pos: BytePos(byte),
        },
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn point(caret: DocAddress) -> DocSelection {
    DocSelection {
        caret,
        anchor: None,
    }
}
#[test]
fn fields_use_original_body_cell_and_region_object_stores_without_a_second_identity() {
    let mut m = seed();
    m.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(4),
        },
        1,
        1,
    );
    let region = m
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("header", RichStyle::plain()),
            ..Default::default()
        }])
        .unwrap();
    let targets = [
        body(&m, 0),
        m.address_of(ResolvedDocAddress::Cell {
            caret: CellCaret {
                block: 1,
                row: 0,
                col: 0,
                pos: BytePos(0),
            },
            affinity: Affinity::Downstream,
        })
        .unwrap(),
        m.address_of(ResolvedDocAddress::Region {
            region,
            paragraph: 0,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
        .unwrap(),
    ];
    for address in targets {
        let (_, id) = m
            .insert_field_selection(point(address), DocFieldKind::PageNumber)
            .unwrap();
        assert_eq!(m.object_at_address(address).unwrap().0, id);
        assert_eq!(m.field_at_address(address), Some(DocFieldKind::PageNumber));
    }
    assert_eq!(m.paragraph(0).text().as_str(), "\u{fffc}body");
    assert_eq!(
        m.region(region).unwrap().paragraphs()[0].text().as_str(),
        "\u{fffc}header"
    );
}
#[test]
fn unknown_reference_and_malformed_utf8_targets_refuse_without_native_publication() {
    let mut m = seed();
    let address = body(&m, 1);
    let id = m.create_anchor(address, AnchorGravity::After).unwrap();
    assert!(m.remove_anchor(id));
    let version = m.version();
    let text = m.full_text();
    assert_eq!(
        m.insert_field_selection(point(address), DocFieldKind::PageReference(id)),
        Err(FieldInsertError::UnknownReference)
    );
    assert_eq!(m.version(), version);
    assert_eq!(m.full_text(), text);
    let mut unicode = RichDocModel::new();
    unicode.insert_text(DocCaret::start(), "aéz");
    let mut bad = body(&unicode, 3);
    if let DocAddress::Document { pos, .. } = &mut bad {
        *pos = BytePos(2);
    }
    let version = unicode.version();
    assert_eq!(
        unicode.insert_field_selection(point(bad), DocFieldKind::TotalPages),
        Err(FieldInsertError::InvalidSelection)
    );
    assert_eq!(unicode.version(), version);
    assert_eq!(unicode.full_text(), "aéz");
}
#[test]
fn cross_source_field_insert_does_not_delete_either_original_story() {
    let mut m = seed();
    let r = m
        .create_region(vec![RegionParagraphContent::default()])
        .unwrap();
    let caret = m
        .address_of(ResolvedDocAddress::Region {
            region: r,
            paragraph: 0,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    let selection = DocSelection {
        caret,
        anchor: Some(body(&m, 0)),
    };
    let version = m.version();
    assert_eq!(
        m.insert_field_selection(selection, DocFieldKind::PageNumber),
        Err(FieldInsertError::InvalidSelection)
    );
    assert_eq!(m.version(), version);
    assert_eq!(m.full_text(), "body");
    assert_eq!(m.region(r).unwrap().paragraphs()[0].text().as_str(), "");
}
#[test]
fn known_detached_reference_retains_typed_source_without_guessing_a_page() {
    let mut m = seed();
    let r = m
        .create_region(vec![RegionParagraphContent::default()])
        .unwrap();
    let target = m
        .address_of(ResolvedDocAddress::Region {
            region: r,
            paragraph: 0,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    let id = m.create_anchor(target, AnchorGravity::After).unwrap();
    assert!(m.remove_region(r));
    assert_eq!(m.anchor(id), Some(AnchorState::Detached));
    let at = body(&m, 4);
    m.insert_field_selection(point(at), DocFieldKind::PageReference(id))
        .unwrap();
    assert_eq!(
        m.field_at_address(at),
        Some(DocFieldKind::PageReference(id))
    );
    assert_eq!(
        m.native_field_source_at(at).unwrap().reference_target(&m),
        Some(Err(NativeFieldReferenceError::Detached))
    );
}
#[test]
fn copied_reference_payload_cannot_resolve_equal_ids_or_equal_text_in_another_document() {
    let mut original = seed();
    let target = body(&original, 1);
    let id = original
        .create_anchor(target, AnchorGravity::After)
        .unwrap();
    let at = body(&original, 4);
    original
        .insert_field_selection(point(at), DocFieldKind::PageReference(id))
        .unwrap();
    let (_, payload) = original.object_at_address(at).unwrap();
    let mut other = seed();
    let other_target = body(&other, 1);
    let other_id = other
        .create_anchor(other_target, AnchorGravity::After)
        .unwrap();
    assert_eq!(
        other_id, id,
        "independent document counters deliberately collide"
    );
    let at = body(&other, 4);
    other.insert_object_selection(point(at), payload).unwrap();
    assert_eq!(
        other
            .native_field_source_at(at)
            .unwrap()
            .reference_target(&other),
        Some(Err(NativeFieldReferenceError::Foreign))
    );
    assert_eq!(
        original
            .native_field_source_at(body(&original, 4))
            .unwrap()
            .reference_target(&original),
        Some(Ok(target))
    );
}
#[test]
fn original_record_provenance_survives_native_snapshot_undo_and_missing_target_stays_missing() {
    let mut m = seed();
    let target = body(&m, 1);
    let id = m.create_anchor(target, AnchorGravity::After).unwrap();
    let at = body(&m, 4);
    let (after, _) = m
        .insert_field_selection(point(at), DocFieldKind::PageReference(id))
        .unwrap();
    let state = DocEditState {
        selection: after,
        body_return: after.caret,
        selected_atomic: None,
        region_occurrence: None,
    };
    let mut history = DocHistory::new();
    history.snapshot_state(&m, state, SnapshotSource::Structural);
    assert!(m.remove_anchor(id));
    assert_eq!(
        m.native_field_source_at(at).unwrap().reference_target(&m),
        Some(Err(NativeFieldReferenceError::Missing))
    );
    assert_eq!(history.undo_state(&mut m, state), Some(state));
    assert_eq!(
        m.native_field_source_at(at).unwrap().reference_target(&m),
        Some(Ok(target))
    );
}
#[test]
fn queries_never_replace_placeholder_bytes_or_touch_native_revision() {
    let mut m = seed();
    let at = body(&m, 0);
    m.insert_field_selection(point(at), DocFieldKind::TotalPages)
        .unwrap();
    let version = m.version();
    let paragraph = m.paragraph(0).version();
    let text = m.full_text();
    for _ in 0..3 {
        assert_eq!(m.field_at_address(at), Some(DocFieldKind::TotalPages));
        assert!(m
            .native_field_source_at(at)
            .unwrap()
            .reference_target(&m)
            .is_none());
    }
    assert_eq!(m.version(), version);
    assert_eq!(m.paragraph(0).version(), paragraph);
    assert_eq!(m.full_text(), text);
    assert!(text.starts_with('\u{fffc}'));
}
#[test]
fn an_app_object_containing_the_public_kind_is_not_a_framework_semantic_field() {
    let mut m = seed();
    let at = body(&m, 0);
    m.insert_object_selection(point(at), Rc::new(DocFieldKind::PageNumber))
        .unwrap();
    assert!(m.field_at_address(at).is_none());
}

#[test]
fn semantic_fields_vote_and_rewrite_through_one_native_collector_in_all_three_stories() {
    let mut m = seed();
    m.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(4),
        },
        1,
        1,
    );
    let region = m
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("header", RichStyle::plain()),
            ..Default::default()
        }])
        .unwrap();
    let targets = [
        body(&m, 0),
        m.address_of(ResolvedDocAddress::Cell {
            caret: CellCaret {
                block: 1,
                row: 0,
                col: 0,
                pos: BytePos(0),
            },
            affinity: Affinity::Downstream,
        })
        .unwrap(),
        m.address_of(ResolvedDocAddress::Region {
            region,
            paragraph: 0,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
        .unwrap(),
    ];
    for address in targets {
        let (after, id) = m
            .insert_field_selection(point(address), DocFieldKind::PageNumber)
            .unwrap();
        let selected = DocSelection {
            caret: after.caret,
            anchor: Some(address),
        };
        let query = m.run_format(selected).unwrap();
        assert_eq!(query.styles().len(), 1);
        assert!(!query.styles()[0].bold);
        let payload = m.object_at_address(address).unwrap().1;
        assert_eq!(
            m.edit_runs(
                selected,
                RunEdit::Flag {
                    format: RunFormat::Bold,
                    on: true
                }
            ),
            Some(true)
        );
        assert!(m.run_format(selected).unwrap().styles()[0].bold);
        let revision = m.version();
        assert_eq!(
            m.edit_runs(
                selected,
                RunEdit::Flag {
                    format: RunFormat::Bold,
                    on: true
                }
            ),
            Some(false)
        );
        assert_eq!(m.version(), revision);
        let (current_id, current) = m.object_at_address(address).unwrap();
        assert_eq!(current_id, id);
        assert!(Rc::ptr_eq(&payload, &current));
        assert_eq!(m.field_at_address(address), Some(DocFieldKind::PageNumber));
    }
}
#[test]
fn ordinary_objects_and_app_kind_payloads_still_cast_no_vote_and_do_not_accept_text_rewrites() {
    let mut m = RichDocModel::new();
    for payload in [
        Rc::new(71_u64) as Rc<dyn std::any::Any>,
        Rc::new(DocFieldKind::PageNumber),
    ] {
        let address = body(&m, 0);
        let (after, id) = m
            .insert_object_selection(point(address), payload.clone())
            .unwrap();
        let selected = DocSelection {
            caret: after.caret,
            anchor: Some(address),
        };
        assert!(m.run_format(selected).unwrap().styles().is_empty());
        let revision = m.version();
        assert_eq!(
            m.edit_runs(
                selected,
                RunEdit::Flag {
                    format: RunFormat::Bold,
                    on: true
                }
            ),
            Some(false)
        );
        assert_eq!(m.version(), revision);
        let (current_id, current) = m.object_at_address(address).unwrap();
        assert_eq!(current_id, id);
        assert!(Rc::ptr_eq(&payload, &current));
        assert!(m.field_at_address(address).is_none());
    }
}

#[test]
fn logical_field_target_query_preserves_owner_provenance_without_any_page_plan() {
    let mut original = seed();
    let target = body(&original, 1);
    let id = original
        .create_anchor(target, AnchorGravity::After)
        .unwrap();
    let at = body(&original, 4);
    original
        .insert_field_selection(point(at), DocFieldKind::PageReference(id))
        .unwrap();
    let (_, payload) = original.object_at_address(at).unwrap();
    let version = original.version();
    assert_eq!(original.field_reference_target(at), Some(Ok(target)));
    assert_eq!(original.version(), version);
    let mut other = seed();
    let other_target = body(&other, 1);
    let collision = other
        .create_anchor(other_target, AnchorGravity::After)
        .unwrap();
    assert_eq!(collision, id);
    let copied = body(&other, 4);
    other
        .insert_object_selection(point(copied), payload)
        .unwrap();
    let version = other.version();
    assert_eq!(
        other.field_reference_target(copied),
        Some(Err(ReferenceError::UnknownTarget)),
        "foreign equal numeric anchor cannot become a local navigation target"
    );
    assert_eq!(other.version(), version);
    assert!(original.remove_anchor(id));
    let version = original.version();
    assert_eq!(
        original.field_reference_target(at),
        Some(Err(ReferenceError::UnknownTarget))
    );
    assert_eq!(original.version(), version);
    let number = body(&other, 0);
    other
        .insert_field_selection(point(number), DocFieldKind::PageNumber)
        .unwrap();
    assert_eq!(other.field_reference_target(number), None);
}

#[test]
fn attribution_keeps_original_story_axes_utf8_offsets_and_distinct_slots_for_shared_payload() {
    let mut m = seed();
    let body_at = body(&m, 0);
    let (_, body_id) = m
        .insert_field_selection(point(body_at), DocFieldKind::PageNumber)
        .unwrap();
    let (_, shared_payload) = m.object_at_address(body_at).unwrap();
    m.insert_table_block(
        DocCaret {
            block: 0,
            pos: m.paragraph(0).len(),
        },
        1,
        2,
    );
    assert!(m.set_table_cell(
        1,
        openapp_model::CellAddr::new(0, 0),
        StyledParagraphCell {
            props: Default::default(),
            paras: vec![
                CellParagraph {
                    text: StyledString::with_text("é", RichStyle::plain()),
                    props: Default::default(),
                    formatting: Default::default()
                },
                CellParagraph::default(),
            ]
        }
    ));
    let cell_at = m
        .address_of(ResolvedDocAddress::Cell {
            caret: CellCaret {
                block: 1,
                row: 0,
                col: 0,
                pos: BytePos("é".len() + 1),
            },
            affinity: Affinity::Downstream,
        })
        .unwrap();
    let (_, cell_id) = m
        .insert_field_selection(point(cell_at), DocFieldKind::TotalPages)
        .unwrap();
    let region = m
        .create_region(vec![RegionParagraphContent::default()])
        .unwrap();
    m.set_page_region(
        PageRegionRole::Header,
        Some(PageRegionBinding {
            region,
            settings: Default::default(),
        }),
    )
    .unwrap();
    let region_at = m
        .address_of(ResolvedDocAddress::Region {
            region,
            paragraph: 0,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    let (_, region_id) = m
        .insert_object_selection(point(region_at), shared_payload.clone())
        .unwrap();
    let unbound = m
        .create_region(vec![RegionParagraphContent::default()])
        .unwrap();
    let unbound_at = m
        .address_of(ResolvedDocAddress::Region {
            region: unbound,
            paragraph: 0,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    m.insert_field_selection(point(unbound_at), DocFieldKind::PageNumber)
        .unwrap();
    let revision = m.version();
    let text = m.full_text();
    let source_version = m.region(region).unwrap().version();
    let sparse = m.block(1).as_table().unwrap().grid.occupied_cells().len();
    assert_eq!(sparse, 1);
    let entries = m.native_field_sources();
    assert_eq!(
        entries.len(),
        3,
        "only body/occupied cell/configured region native source slots"
    );
    for (address, id, kind) in [
        (body_at, body_id, DocFieldKind::PageNumber),
        (cell_at, cell_id, DocFieldKind::TotalPages),
        (region_at, region_id, DocFieldKind::PageNumber),
    ] {
        let entry = entries
            .iter()
            .find(|entry| entry.address == address)
            .unwrap();
        let (actual_id, payload) = m.object_at_address(address).unwrap();
        assert_eq!(actual_id, id);
        assert!(entry.matches(address, id, &payload));
        assert_eq!(entry.source.kind(), kind);
    }
    let body_entry = entries
        .iter()
        .find(|entry| entry.address == body_at)
        .unwrap();
    let region_entry = entries
        .iter()
        .find(|entry| entry.address == region_at)
        .unwrap();
    assert!(
        Rc::ptr_eq(&body_entry.payload, &region_entry.payload),
        "the original opaque payload really is shared across source slots"
    );
    assert!(!body_entry.matches(region_at, region_id, &shared_payload));
    assert!(!region_entry.matches(body_at, body_id, &shared_payload));
    assert!(
        !body_entry.matches(body_at, region_id, &shared_payload),
        "payload/source address alone never substitutes for the original object ID"
    );
    assert_eq!(m.version(), revision);
    assert_eq!(m.full_text(), text);
    assert_eq!(m.region(region).unwrap().version(), source_version);
    assert_eq!(
        m.block(1).as_table().unwrap().grid.occupied_cells().len(),
        sparse
    );
    assert!(
        m.block(1)
            .as_table()
            .unwrap()
            .cell(openapp_model::CellAddr::new(0, 1))
            .is_none(),
        "attribution must not materialize a sparse neighbor"
    );
}

#[test]
fn whole_table_field_copy_without_page_context_uses_shared_question_labels_and_preserves_native_paste(
) {
    let mut m = seed();
    let at = body(&m, 0);
    m.insert_field_selection(point(at), DocFieldKind::PageNumber)
        .unwrap();
    let body_payload = m.object_at_address(at).unwrap().1;
    m.insert_object(
        DocCaret {
            block: 0,
            pos: m.paragraph(0).len(),
        },
        Rc::new(71_u64),
    );
    m.insert_table_block(
        DocCaret {
            block: 0,
            pos: m.paragraph(0).len(),
        },
        2,
        2,
    );
    assert!(m.set_table_cell(
        1,
        openapp_model::CellAddr::new(0, 0),
        StyledParagraphCell {
            props: Default::default(),
            paras: vec![CellParagraph {
                text: StyledString::with_text("x", RichStyle::plain()),
                props: Default::default(),
                formatting: Default::default()
            },]
        }
    ));
    assert!(m.set_table_cell(
        1,
        openapp_model::CellAddr::new(1, 1),
        StyledParagraphCell {
            props: Default::default(),
            paras: vec![
                CellParagraph {
                    text: StyledString::with_text("é", RichStyle::plain()),
                    props: Default::default(),
                    formatting: Default::default()
                },
                CellParagraph::default(),
            ]
        }
    ));
    let cell = m
        .address_of(ResolvedDocAddress::Cell {
            caret: CellCaret {
                block: 1,
                row: 1,
                col: 1,
                pos: BytePos("é".len() + 1),
            },
            affinity: Affinity::Downstream,
        })
        .unwrap();
    m.insert_field_selection(point(cell), DocFieldKind::TotalPages)
        .unwrap();
    let cell_payload = m.object_at_address(cell).unwrap().1;
    let end = DocCaret {
        block: m.block_count() - 1,
        pos: m.paragraph(m.block_count() - 1).len(),
    };
    let version = m.version();
    let slice = m.slice_in_range(DocCaret::start(), end);
    let expected = "?bodyalt\nx\n\n\né\n?\n";
    assert_eq!(slice.text(), "\u{fffc}body\u{fffc}\nx\n\n\né\n\u{fffc}\n");
    let calls = std::cell::Cell::new(0);
    let describe = |payload: &Rc<dyn std::any::Any>| {
        assert_eq!(
            payload.downcast_ref::<u64>(),
            Some(&71),
            "semantic table/body fields bypass every opaque caption callback"
        );
        calls.set(calls.get() + 1);
        "alt".to_owned()
    };
    assert_eq!(slice.to_plain_text(describe), expected);
    assert_eq!(calls.get(), 1);
    let html = crate::transfer::doc_clip_slice_to_html(&slice, describe);
    assert_eq!(
        crate::normalize_html::normalize_html(&html).as_str(),
        expected
    );
    assert_eq!(calls.get(), 2);
    let transfer = crate::TextTransfer::from_doc_slice(&slice, describe);
    assert_eq!(transfer.plain, expected);
    assert_eq!(
        crate::normalize_html::normalize_html(transfer.html.as_deref().unwrap()).as_str(),
        expected
    );
    assert_eq!(calls.get(), 3);
    let selection = DocSelection {
        caret: m
            .address_of(ResolvedDocAddress::Document {
                caret: end,
                affinity: Affinity::Downstream,
            })
            .unwrap(),
        anchor: Some(at),
    };
    let frozen = m
        .slice_selection_with_fields(selection, None, None)
        .unwrap();
    let aware = frozen.transfer(describe);
    assert_eq!(
        aware, transfer,
        "context-unavailable field-aware and generic copy share both actual source-byte encoders"
    );
    assert_eq!(calls.get(), 4);
    let mut pasted = RichDocModel::new();
    pasted.insert_slice(DocCaret::start(), frozen.slice());
    let fields = pasted.native_field_sources();
    assert_eq!(fields.len(), 2);
    assert!(fields
        .iter()
        .any(|source| source.source.kind() == DocFieldKind::PageNumber
            && Rc::ptr_eq(&source.payload, &body_payload)));
    assert!(fields
        .iter()
        .any(|source| source.source.kind() == DocFieldKind::TotalPages
            && Rc::ptr_eq(&source.payload, &cell_payload)));
    assert_eq!(m.version(), version);
    assert_eq!(
        m.block(1).as_table().unwrap().grid.occupied_cells().len(),
        2
    );
}
