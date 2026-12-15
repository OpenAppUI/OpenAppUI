//! G151 complete target import/export and unavailable provenance controls.
use openapp_text::*;
fn point(m: &RichDocModel, pos: usize) -> DocAddress {
    m.address_of(ResolvedDocAddress::Document {
        caret: DocCaret {
            block: 0,
            pos: BytePos(pos),
        },
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn fixture() -> (RichDocModel, DocTargetGraph) {
    let mut text = StyledString::with_text("tail", RichStyle::plain());
    for index in 0..4 {
        text.insert_object(
            BytePos(index * 3),
            RichDocModel::stored_page_reference_payload(0, DocReferenceProvenance::Missing),
        );
    }
    let mut m = RichDocModel::new();
    m.push_stored_paragraph(text, Default::default(), Default::default())
        .unwrap();
    m.create_anchor(point(&m, 12), AnchorGravity::After)
        .unwrap();
    let anchors = vec![
        DocStoredAnchor::new(
            0,
            AnchorState::Attached(point(&m, 12)),
            AnchorGravity::Before,
        )
        .with_name(Some("chapter".into())),
        DocStoredAnchor::new(5, AnchorState::Detached, AnchorGravity::After)
            .with_name(Some("deleted".into())),
        DocStoredAnchor::new(
            7,
            AnchorState::Attached(point(&m, 16)),
            AnchorGravity::After,
        ),
    ];
    let references = [
        DocStoredReferenceTarget::Anchor(0),
        DocStoredReferenceTarget::Foreign(0),
        DocStoredReferenceTarget::Anchor(5),
        DocStoredReferenceTarget::Missing(0),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, target)| DocStoredReference::new(point(&m, index * 3), target))
    .collect();
    (
        m,
        DocTargetGraph::default()
            .with_sections(Vec::new())
            .with_anchors(anchors)
            .with_references(references),
    )
}
#[test]
fn complete_graph_restores_named_unnamed_detached_and_reference_provenance() {
    let (mut m, graph) = fixture();
    let original_objects = m
        .paragraph(0)
        .text()
        .objects()
        .map(|(id, pos, _)| (id, pos))
        .collect::<Vec<_>>();
    let bytes = m.full_text();
    let mapping = m.restore_target_graph(&graph).unwrap();
    assert_eq!(mapping.anchors.len(), 3);
    assert_ne!(
        mapping.anchors[&0].get(),
        0,
        "stored ordinal must not impersonate the old record"
    );
    assert_eq!(m.bookmark("chapter"), Some(mapping.anchors[&0]));
    assert_eq!(m.anchor(mapping.anchors[&5]), Some(AnchorState::Detached));
    assert_eq!(m.bookmark_name(mapping.anchors[&7]), None);
    assert_eq!(
        m.field_reference_target(point(&m, 0)),
        Some(Ok(point(&m, 12)))
    );
    assert_eq!(
        m.field_reference_target(point(&m, 3)),
        Some(Err(ReferenceError::UnknownTarget))
    );
    assert_eq!(
        m.field_reference_target(point(&m, 6)),
        Some(Err(ReferenceError::DetachedTarget))
    );
    assert_eq!(
        m.field_reference_target(point(&m, 9)),
        Some(Err(ReferenceError::UnknownTarget))
    );
    assert_eq!(m.full_text(), bytes);
    assert_eq!(
        m.paragraph(0)
            .text()
            .objects()
            .map(|(id, pos, _)| (id, pos))
            .collect::<Vec<_>>(),
        original_objects
    );
    let saved = m.target_graph();
    assert_eq!(saved.anchors.len(), 3);
    assert_eq!(
        saved.references[1].target,
        DocStoredReferenceTarget::Foreign(0)
    );
    assert_eq!(
        saved.references[3].target,
        DocStoredReferenceTarget::Missing(0)
    );
    let version = m.version();
    assert_eq!(m.target_graph(), saved);
    assert_eq!(m.version(), version);
}
#[test]
fn invalid_graphs_preserve_content_allocation_and_current_target_records() {
    let (_, graph) = fixture();
    for variant in 0..6 {
        let (mut m, mut bad) = fixture();
        let before = m.target_graph();
        let version = m.version();
        let mut control = m.clone();
        match variant {
            0 => bad.anchors.push(bad.anchors[0].clone()),
            1 => bad.anchors[2].name = Some(" deleted ".into()),
            2 => {
                bad.anchors[0].state = AnchorState::Attached(DocAddress::Document {
                    block: m.block(0).id(),
                    pos: BytePos(1),
                    affinity: Affinity::Downstream,
                })
            }
            3 => {
                bad.anchors.remove(0);
            }
            4 => {
                bad.references.pop();
            }
            _ => bad.references[1].address = bad.references[0].address,
        }
        assert!(
            m.restore_target_graph(&bad).is_err(),
            "invalid variant{variant}"
        );
        assert_eq!(m.version(), version);
        assert_eq!(m.target_graph(), before);
        let location = point(&m, 12);
        assert_eq!(
            m.create_anchor(location, AnchorGravity::After).unwrap(),
            control
                .create_anchor(location, AnchorGravity::After)
                .unwrap()
        );
    }
    assert_eq!(graph.references.len(), 4);
}
#[test]
fn unavailable_reference_provenance_survives_equal_future_native_ordinals() {
    for provenance in [
        DocReferenceProvenance::Missing,
        DocReferenceProvenance::Foreign,
    ] {
        let mut text = StyledString::with_text("x", RichStyle::plain());
        text.insert_object(
            BytePos(0),
            RichDocModel::stored_page_reference_payload(0, provenance),
        );
        let mut m = RichDocModel::new();
        m.push_stored_paragraph(text, Default::default(), Default::default())
            .unwrap();
        let target = match provenance {
            DocReferenceProvenance::Missing => DocStoredReferenceTarget::Missing(0),
            DocReferenceProvenance::Foreign => DocStoredReferenceTarget::Foreign(0),
        };
        let graph = DocTargetGraph::default()
            .with_sections(Vec::new())
            .with_anchors(Vec::new())
            .with_references(vec![DocStoredReference::new(point(&m, 0), target)]);
        m.restore_target_graph(&graph).unwrap();
        let id = m.create_anchor(point(&m, 3), AnchorGravity::After).unwrap();
        assert_eq!(id.get(), 0);
        assert_eq!(
            m.field_reference_target(point(&m, 0)),
            Some(Err(ReferenceError::UnknownTarget))
        );
        assert_eq!(m.target_graph().references[0].target, target);
    }
}
#[test]
fn target_graph_includes_reference_fields_in_unbound_region_sources() {
    let mut text = StyledString::new();
    text.insert_object(
        BytePos(0),
        RichDocModel::stored_page_reference_payload(50, DocReferenceProvenance::Missing),
    );
    let mut m = RichDocModel::new();
    let region = m
        .create_region(vec![RegionParagraphContent::default().with_text(text)])
        .unwrap();
    assert!(m.page_region_sources().is_empty());
    assert_eq!(m.all_region_sources(), vec![region]);
    let address = DocAddress::Region {
        region,
        block: m.region(region).unwrap().paragraphs()[0].id(),
        pos: BytePos(0),
        affinity: Affinity::Downstream,
    };
    let body = point(&m, 0);
    let graph = DocTargetGraph::default()
        .with_sections(Vec::new())
        .with_anchors(vec![DocStoredAnchor::new(
            50,
            AnchorState::Attached(body),
            AnchorGravity::After,
        )])
        .with_references(vec![DocStoredReference::new(
            address,
            DocStoredReferenceTarget::Anchor(50),
        )]);
    m.restore_target_graph(&graph).unwrap();
    assert_eq!(m.field_reference_target(address), Some(Ok(body)));
    assert_eq!(m.target_graph().references.len(), 1);
}
#[test]
fn graph_restore_is_one_native_undo_and_preserves_pending_typing() {
    let (d, graph) = fixture();
    let m = SharedRichDocModel::new(d);
    let h = openapp_widgets::rich_doc_area_shared(m.clone()).handle();
    let before = m.borrow_untracked().target_graph();
    h.select(
        DocCaret {
            block: 0,
            pos: BytePos(16),
        }..DocCaret {
            block: 0,
            pos: BytePos(16),
        },
    );
    h.set_format(RunFormat::Italic, true);
    assert!(h.caret_format().italic.is_on());
    let mapping = h.restore_target_graph(m.revision(), &graph).unwrap().value;
    assert!(h.caret_format().italic.is_on());
    assert_eq!(
        m.borrow_untracked().bookmark("chapter"),
        Some(mapping.anchors[&0])
    );
    assert!(h.undo());
    assert_eq!(m.borrow_untracked().target_graph(), before);
    assert!(!h.undo());
    assert!(h.redo());
    assert_eq!(
        m.borrow_untracked().bookmark("chapter"),
        Some(mapping.anchors[&0])
    );
}
#[test]
fn graph_editor_restore_refuses_live_input_without_cancelling_it() {
    openapp_widgets_testkit::on_main(|| {
        let (mut harness, m, h, _) = super::rda_wave_a_story_session::mounted_cell_with_seed(
            Some(("cell", RichStyle::plain())),
            "",
        );
        let graph = m.borrow_untracked().target_graph();
        harness.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((0, 2)),
        });
        harness.tick_until_idle();
        let version = m.revision();
        assert!(matches!(
            h.restore_target_graph(version, &graph),
            Err(DocTransactionError::Rejected(
                DocTargetGraphError::InputBusy
            ))
        ));
        assert_eq!(m.revision(), version);
        harness.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "你".into() });
        harness.tick_until_idle();
        assert!(super::rda_wave_a_story_session::cell_text(&m).contains('你'));
    });
}
