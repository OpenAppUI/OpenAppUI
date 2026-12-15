//! Native shared source edits exercise the existing model/history/anchor authorities.
use openapp_text::{
    Affinity, AnchorGravity, AnchorState, BytePos, DocAddress, DocCaret, DocEditState, DocHistory,
    DocParagraphEdit, DocSelection, DocTextEdit, DocTextMove, PageRegionBinding, PageRegionRole,
    RegionId, RegionOccurrenceHint, RegionParagraphContent, ResolvedDocAddress, RichDocModel,
    RichStyle, SnapshotSource, StyledString, StyledTextModel,
};
use std::rc::Rc;
fn seed(text: &str) -> (RichDocModel, RegionId) {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "parked body");
    let region = model
        .create_region(vec![RegionParagraphContent::default()
            .with_text(StyledString::with_text(text, RichStyle::plain()))])
        .unwrap();
    for role in [PageRegionRole::Header, PageRegionRole::Footer] {
        model
            .set_page_region(
                role,
                Some(PageRegionBinding::new(region).with_settings(Default::default())),
            )
            .unwrap();
    }
    (model, region)
}
fn at(model: &RichDocModel, region: RegionId, paragraph: usize, pos: usize) -> DocAddress {
    model
        .address_of(ResolvedDocAddress::Region {
            region,
            paragraph,
            pos: BytePos(pos),
            affinity: Affinity::Downstream,
        })
        .unwrap()
}
fn point(caret: DocAddress) -> DocSelection {
    DocSelection::new(caret)
}
fn text(model: &RichDocModel, region: RegionId) -> String {
    model
        .region(region)
        .unwrap()
        .paragraphs()
        .iter()
        .map(|p| p.text().as_str())
        .collect::<Vec<_>>()
        .join("\n")
}
fn state(model: &RichDocModel, region: RegionId, pos: usize) -> DocEditState {
    DocEditState::new(
        point(at(model, region, 0, pos)),
        model
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret::start(),
                affinity: Affinity::Downstream,
            })
            .unwrap(),
    )
    .with_region_occurrence(Some(RegionOccurrenceHint::new(3, PageRegionRole::Footer)))
}
#[test]
fn region_addresses_keep_source_paragraph_identity_and_affinity_with_native_utf8_clamping() {
    let (mut m, r) = seed("aéz");
    let original = at(&m, r, 0, 3);
    let DocAddress::Region { block, .. } = original else {
        panic!()
    };
    let raw = DocAddress::Region {
        region: r,
        block,
        pos: BytePos(2),
        affinity: Affinity::Upstream,
    };
    let resolved = m.resolve_address(raw).unwrap();
    assert!(
        matches!(resolved,ResolvedDocAddress::Region{region,paragraph:0,pos:BytePos(1),affinity:Affinity::Upstream}if region==r)
    );
    assert!(resolved.body_boundary().is_none());
    assert_ne!(m.address_of(resolved), Some(raw));
    let mut invalid = state(&m, r, 0);
    invalid.selection.caret = raw;
    assert!(!invalid.is_valid_in(&m));
    assert!(m.remove_region(r));
    assert!(m.resolve_address(original).is_none());
}
#[test]
fn cross_source_and_body_region_selections_refuse_before_model_or_anchor_changes() {
    let (mut m, r) = seed("first");
    let s = m
        .create_region(vec![RegionParagraphContent::default()])
        .unwrap();
    let native = state(&m, r, 1);
    let before = m.version();
    let body = m.full_text();
    for anchor in [at(&m, s, 0, 0), native.body_return] {
        let selection = DocSelection::new(native.selection.caret).with_anchor(Some(anchor));
        assert!(m.edit_text(selection, DocTextEdit::Insert("bad")).is_none());
        assert!(m
            .move_selection(selection, DocTextMove::Forward, true)
            .is_none());
        assert!(m.slice_selection(selection).is_none());
        let mut invalid = native;
        invalid.selection = selection;
        assert!(!invalid.is_valid_in(&m));
    }
    assert_eq!(m.version(), before);
    assert_eq!(m.full_text(), body);
    assert_eq!(text(&m, r), "first");
}
#[test]
fn repeated_bindings_edit_one_native_source_and_typing_undo_restores_the_same_occurrence_state() {
    let (mut m, r) = seed("");
    let initial = state(&m, r, 0);
    assert!(initial.is_valid_in(&m));
    let mut current = initial;
    let mut history = DocHistory::new();
    for input in ["a", "é"] {
        history.snapshot_state(&m, current, SnapshotSource::Text);
        current.selection = m
            .edit_text(current.selection, DocTextEdit::Insert(input))
            .unwrap();
    }
    assert_eq!(text(&m, r), "aé");
    assert_eq!(history.undo_len(), 1);
    assert_eq!(m.full_text(), "parked body");
    for role in [PageRegionRole::Header, PageRegionRole::Footer] {
        assert_eq!(m.page_region(role).unwrap().region, r);
    }
    assert_eq!(history.undo_state(&mut m, current), Some(initial));
    assert_eq!(text(&m, r), "");
    assert_eq!(history.redo_state(&mut m, initial), Some(current));
    assert_eq!(text(&m, r), "aé");
    assert_eq!(current.region_occurrence, initial.region_occurrence);
}
#[test]
fn one_native_split_merge_and_grapheme_delete_preserve_region_ids_and_parked_body() {
    let (mut m, r) = seed("a\u{301}bc");
    let original = m.region(r).unwrap().paragraphs()[0].id();
    let split = m
        .edit_text(point(at(&m, r, 0, 3)), DocTextEdit::Split)
        .unwrap();
    assert_eq!(text(&m, r), "a\u{301}\nbc");
    assert_eq!(m.region(r).unwrap().paragraphs()[0].id(), original);
    assert_ne!(m.region(r).unwrap().paragraphs()[1].id(), original);
    let joined = m.edit_text(split, DocTextEdit::DeleteBackward).unwrap();
    assert_eq!(text(&m, r), "a\u{301}bc");
    let deleted = m.edit_text(joined, DocTextEdit::DeleteBackward).unwrap();
    assert_eq!(text(&m, r), "bc");
    assert_eq!(deleted.caret, at(&m, r, 0, 0));
    assert_eq!(m.full_text(), "parked body");
}
#[test]
fn native_anchor_gravity_split_and_merge_preserve_the_original_region_address_kind() {
    let (mut m, r) = seed("abc");
    let source = at(&m, r, 0, 1);
    let before = m.create_anchor(source, AnchorGravity::Before).unwrap();
    let after = m.create_anchor(source, AnchorGravity::After).unwrap();
    m.edit_text(point(source), DocTextEdit::Insert("Z"))
        .unwrap();
    assert_eq!(
        m.anchor(before),
        Some(AnchorState::Attached(at(&m, r, 0, 1)))
    );
    assert_eq!(
        m.anchor(after),
        Some(AnchorState::Attached(at(&m, r, 0, 2)))
    );
    let second = m
        .edit_text(point(at(&m, r, 0, 2)), DocTextEdit::Split)
        .unwrap();
    assert_eq!(
        m.anchor(after),
        Some(AnchorState::Attached(at(&m, r, 1, 0)))
    );
    m.edit_text(second, DocTextEdit::DeleteBackward).unwrap();
    assert_eq!(
        m.anchor(after),
        Some(AnchorState::Attached(at(&m, r, 0, 2)))
    );
}
#[test]
fn opaque_replacement_retires_paragraph_anchors_but_role_unbinding_does_not() {
    let (mut m, r) = seed("old");
    let native = state(&m, r, 1);
    let anchor = m
        .create_anchor(native.selection.caret, AnchorGravity::After)
        .unwrap();
    for role in [PageRegionRole::Header, PageRegionRole::Footer] {
        m.set_page_region(role, None).unwrap();
    }
    assert_eq!(
        m.anchor(anchor),
        Some(AnchorState::Attached(native.selection.caret))
    );
    let capture = DocHistory::capture(&m, native);
    m.replace_region_content(
        r,
        vec![RegionParagraphContent::default()
            .with_text(StyledString::with_text("replacement", RichStyle::plain()))],
    )
    .unwrap();
    assert_eq!(m.anchor(anchor), Some(AnchorState::Detached));
    assert!(m.resolve_address(native.selection.caret).is_none());
    let mut history = DocHistory::new();
    history.record_capture(capture, SnapshotSource::Structural);
    let next = state(&m, r, 0);
    assert_eq!(history.undo_state(&mut m, next), Some(native));
    assert_eq!(
        m.anchor(anchor),
        Some(AnchorState::Attached(native.selection.caret))
    );
    assert_eq!(history.redo_state(&mut m, native), Some(next));
    assert_eq!(m.anchor(anchor), Some(AnchorState::Detached));
}
#[test]
fn copied_native_inline_objects_keep_payloads_and_touch_only_the_exact_region_source() {
    let (mut m, r) = seed("ab");
    let payload: Rc<dyn std::any::Any> = Rc::new(73_u32);
    let address = at(&m, r, 0, 1);
    let (after, id) = m
        .insert_object_selection(point(address), payload.clone())
        .unwrap();
    let (found, stored) = m.object_at_address(address).unwrap();
    assert_eq!(found, id);
    assert!(Rc::ptr_eq(&stored, &payload));
    let slice = m
        .slice_selection(DocSelection::new(after.caret).with_anchor(Some(address)))
        .unwrap();
    assert!(slice.has_objects());
    assert_eq!(slice.text(), "\u{fffc}");
    let version = m.region(r).unwrap().version();
    let body = m.paragraph(0).version();
    assert!(m.touch_object_at_address(address, id));
    assert!(m.region(r).unwrap().version() > version);
    assert_eq!(m.paragraph(0).version(), body);
    assert_eq!(m.full_text(), "parked body");
    assert!(m.paste_selection(point(at(&m, r, 0, 0)), &slice).is_some());
    let (_, copied) = m.object_at_address(at(&m, r, 0, 0)).unwrap();
    assert!(Rc::ptr_eq(&copied, &payload));
}
#[test]
fn same_native_paragraph_commands_and_movement_never_enter_the_body() {
    let (mut m, r) = seed("one");
    let selected = point(at(&m, r, 0, 1));
    assert!(m.edit_paragraphs(
        selected,
        DocParagraphEdit::Heading(Some(openapp_text::HeadingLevel::H2))
    ));
    assert_eq!(
        m.region(r).unwrap().paragraphs()[0].props().heading,
        Some(openapp_text::HeadingLevel::H2)
    );
    let end = m
        .move_selection(selected, DocTextMove::StoryEnd, true)
        .unwrap();
    let mut expected = at(&m, r, 0, 3);
    if let DocAddress::Region { affinity, .. } = &mut expected {
        *affinity = Affinity::Upstream;
    }
    assert_eq!(end.caret, expected);
    assert_eq!(m.full_text(), "parked body");
}
#[test]
fn named_paragraph_formatting_and_explicit_neutral_overrides_survive_native_region_split_and_samples(
) {
    let (mut m, r) = seed("styled");
    let definition = openapp_text::DocParagraphStyle::new("Native region defaults".into())
        .with_tab_stops(Default::default())
        .with_paragraph(
            openapp_text::ParagraphProps::default()
                .with_font_size(Some(26.0))
                .with_heading(Some(openapp_text::HeadingLevel::H2)),
        )
        .with_character(RichStyle::plain());
    let id = m.create_paragraph_style(definition).unwrap();
    let selected = point(at(&m, r, 0, 3));
    assert_eq!(m.bind_paragraph_style(selected, Some(&id)), Ok(true));
    assert!(m.edit_paragraphs(selected, DocParagraphEdit::Heading(None)));
    let source = m.region(r).unwrap().paragraphs()[0].clone();
    assert_eq!(source.props().font_size, None);
    assert_eq!(
        source.formatting().effective(source.props()).font_size,
        Some(26.0)
    );
    assert_eq!(source.formatting().effective(source.props()).heading, None);
    let sample = m.format_at(selected.caret).unwrap();
    m.edit_text(selected, DocTextEdit::Split).unwrap();
    for paragraph in m.region(r).unwrap().paragraphs() {
        assert_eq!(paragraph.formatting(), source.formatting());
        assert_eq!(paragraph.props(), source.props());
    }
    let body = m
        .address_of(ResolvedDocAddress::Document {
            caret: DocCaret::start(),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    assert_eq!(
        m.apply_format(
            point(body),
            &sample,
            openapp_text::DocFormatScope::Paragraph
        ),
        Some(true)
    );
    assert_eq!(m.paragraph(0).formatting(), source.formatting());
    assert_eq!(m.paragraph(0).props(), source.props());
    assert_eq!(m.paragraph(0).text().as_str(), "parked body");
}
#[test]
fn occurrence_hint_is_view_metadata_in_one_native_state_and_never_makes_body_or_cross_region_state_valid(
) {
    let (m, r) = seed("source");
    let mut native = state(&m, r, 1);
    native.region_occurrence = Some(RegionOccurrenceHint::new(
        usize::MAX,
        PageRegionRole::Header,
    ));
    assert!(
        native.is_valid_in(&m),
        "logical model validation must not invent page geometry"
    );
    native.selection = point(native.body_return);
    assert!(
        !native.is_valid_in(&m),
        "a body selection cannot retain regional view metadata"
    );
    native.region_occurrence = None;
    assert!(native.is_valid_in(&m));
    native.selection = point(at(&m, r, 0, 0));
    native.selected_atomic = Some(m.block(0).id());
    assert!(!native.is_valid_in(&m));
}
#[test]
fn structural_body_clip_refuses_region_paste_before_deleting_the_selected_source() {
    let (mut m, r) = seed("keep region");
    m.push_page_break();
    m.push_paragraph("tail", RichStyle::plain());
    let slice = m.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 2,
            pos: BytePos(4),
        },
    );
    assert!(slice.has_breaks());
    let selection = DocSelection::new(at(&m, r, 0, 4)).with_anchor(Some(at(&m, r, 0, 0)));
    let version = m.version();
    let body = m.full_text();
    let source = text(&m, r);
    assert!(m.paste_selection(selection, &slice).is_none());
    assert_eq!(m.version(), version);
    assert_eq!(m.full_text(), body);
    assert_eq!(text(&m, r), source);
}
#[test]
fn empty_region_edits_are_version_silent_and_the_one_paragraph_invariant_survives_whole_source_deletion(
) {
    let (mut m, r) = seed("");
    let original = m.region(r).unwrap().paragraphs()[0].id();
    let selection = point(at(&m, r, 0, 0));
    let version = m.version();
    for edit in [
        DocTextEdit::Insert(""),
        DocTextEdit::DeleteBackward,
        DocTextEdit::DeleteForward,
    ] {
        assert_eq!(m.edit_text(selection, edit), Some(selection));
    }
    assert_eq!(m.version(), version);
    assert_eq!(m.region(r).unwrap().paragraphs()[0].id(), original);
    let last = m
        .edit_text(selection, DocTextEdit::Insert("one\ntwo\nthree"))
        .unwrap();
    let all = DocSelection::new(last.caret).with_anchor(Some(at(&m, r, 0, 0)));
    m.edit_text(all, DocTextEdit::DeleteBackward).unwrap();
    assert_eq!(text(&m, r), "");
    assert_eq!(m.region(r).unwrap().paragraphs().len(), 1);
    assert_eq!(m.region(r).unwrap().paragraphs()[0].id(), original);
    assert_eq!(m.full_text(), "parked body");
}

#[test]
fn addressed_run_request_changes_only_the_selected_region_and_redundant_set_is_silent() {
    use openapp_text::{RunEdit, RunFormat};
    let (mut m, r) = seed("region");
    let selection = DocSelection::new(at(&m, r, 0, 6)).with_anchor(Some(at(&m, r, 0, 0)));
    let body = m.paragraph(0).version();
    assert_eq!(
        m.edit_runs(selection, RunEdit::absolute_flag(RunFormat::Bold, true)),
        Some(true)
    );
    let version = m.version();
    assert_eq!(
        m.edit_runs(selection, RunEdit::absolute_flag(RunFormat::Bold, true)),
        Some(false)
    );
    assert_eq!(m.version(), version);
    assert!(m
        .run_format(selection)
        .unwrap()
        .styles()
        .iter()
        .all(|s| s.bold));
    assert_eq!(m.paragraph(0).version(), body);
    assert_eq!(m.full_text(), "parked body");
}
#[test]
fn region_toggle_resolves_one_absolute_vote_across_mixed_runs_before_rewriting() {
    use openapp_text::{RunEdit, RunFormat};
    let (mut m, r) = seed("abcd");
    let half = DocSelection::new(at(&m, r, 0, 2)).with_anchor(Some(at(&m, r, 0, 0)));
    assert_eq!(
        m.edit_runs(half, RunEdit::absolute_flag(RunFormat::Bold, true)),
        Some(true)
    );
    let all = DocSelection::new(at(&m, r, 0, 4)).with_anchor(Some(at(&m, r, 0, 0)));
    assert_eq!(
        m.edit_runs(all, RunEdit::Toggle(RunFormat::Bold)),
        Some(true)
    );
    assert!(m.run_format(all).unwrap().styles().iter().all(|s| s.bold));
    assert_eq!(
        m.edit_runs(all, RunEdit::Toggle(RunFormat::Bold)),
        Some(true)
    );
    assert!(m.run_format(all).unwrap().styles().iter().all(|s| !s.bold));
}
#[test]
fn malformed_cross_story_and_collapsed_run_requests_have_exact_no_write_contracts() {
    use openapp_text::{RunEdit, RunFormat};
    let (mut m, r) = seed("aéz");
    let at = at(&m, r, 0, 3);
    let version = m.version();
    let cross = DocSelection::new(at).with_anchor(Some(state(&m, r, 0).body_return));
    assert_eq!(m.edit_runs(cross, RunEdit::Toggle(RunFormat::Bold)), None);
    for size in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(m.edit_runs(point(at), RunEdit::FontSize(Some(size))), None);
    }
    assert_eq!(
        m.edit_runs(point(at), RunEdit::absolute_flag(RunFormat::Italic, true)),
        Some(false)
    );
    let mut bad = at;
    if let DocAddress::Region { pos, .. } = &mut bad {
        *pos = BytePos(2);
    }
    assert_eq!(m.edit_runs(point(bad), RunEdit::Clear), None);
    assert_eq!(m.version(), version);
}
#[test]
fn region_named_off_and_script_exclusion_share_the_canonical_native_request() {
    use openapp_text::{DocParagraphStyle, RunEdit, RunFormat};
    let (mut m, r) = seed("text");
    let all = DocSelection::new(at(&m, r, 0, 4)).with_anchor(Some(at(&m, r, 0, 0)));
    let id = m
        .create_paragraph_style(
            DocParagraphStyle::new("region request".into())
                .with_tab_stops(Default::default())
                .with_character(RichStyle::plain().with_bold(true)),
        )
        .unwrap();
    m.bind_paragraph_style(all, Some(&id)).unwrap();
    assert!(m.run_format(all).unwrap().styles().iter().all(|s| s.bold));
    assert_eq!(
        m.edit_runs(all, RunEdit::absolute_flag(RunFormat::Bold, false)),
        Some(true)
    );
    assert!(m.run_format(all).unwrap().styles().iter().all(|s| !s.bold));
    let version = m.version();
    assert_eq!(
        m.edit_runs(all, RunEdit::absolute_flag(RunFormat::Bold, false)),
        Some(false)
    );
    assert_eq!(m.version(), version);
    m.edit_runs(all, RunEdit::absolute_flag(RunFormat::Superscript, true))
        .unwrap();
    m.edit_runs(all, RunEdit::absolute_flag(RunFormat::Subscript, true))
        .unwrap();
    assert!(m
        .run_format(all)
        .unwrap()
        .styles()
        .iter()
        .all(|s| s.subscript && !s.superscript));
}
#[test]
fn region_object_only_request_never_formats_the_opaque_payload_or_bumps_version() {
    use openapp_text::{RunEdit, RunFormat};
    let (mut m, r) = seed("");
    let original = at(&m, r, 0, 0);
    let (after, id) = m
        .insert_object_selection(point(original), Rc::new(7_u32))
        .unwrap();
    let all = DocSelection::new(after.caret).with_anchor(Some(original));
    let version = m.version();
    assert_eq!(
        m.edit_runs(all, RunEdit::Toggle(RunFormat::Italic)),
        Some(false)
    );
    assert_eq!(m.version(), version);
    assert_eq!(m.object_at_address(original).unwrap().0, id);
    assert!(m.run_format(all).unwrap().styles().is_empty());
}
#[test]
fn g173_explicit_original_cell_links_share_the_canonical_run_rewrite() {
    use openapp_text::{CellCaret, RunEdit, StyledParagraphCell};
    let (mut m, r) = seed("region");
    m.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(11),
        },
        1,
        1,
    );
    assert!(m.set_table_cell(
        1,
        openapp_model::CellAddr::new(0, 0),
        StyledParagraphCell::with_text("cell", RichStyle::plain())
    ));
    let at = |m: &RichDocModel, pos| {
        m.address_of(ResolvedDocAddress::Cell {
            caret: CellCaret::new(1, 0, 0, BytePos(pos)),
            affinity: Affinity::Downstream,
        })
        .unwrap()
    };
    let selection = DocSelection::new(at(&m, 4)).with_anchor(Some(at(&m, 0)));
    let version = m.version();
    // G173 explicitly admits this carrier through the existing rewrite. Keep
    // other stories, source bytes and redundant publication controls intact.
    let original = m.full_text();
    let region = m.region(r).unwrap().paragraphs()[0]
        .text()
        .as_str()
        .to_owned();
    assert_eq!(
        m.edit_runs(
            selection,
            RunEdit::Link(Some("https://example.invalid".into()))
        ),
        Some(true)
    );
    assert!(m.version() > version);
    assert!(m
        .run_format(selection)
        .unwrap()
        .styles()
        .iter()
        .all(|style| style.link.as_deref() == Some("https://example.invalid")));
    assert_eq!(m.full_text(), original);
    assert_eq!(m.region(r).unwrap().paragraphs()[0].text().as_str(), region);
    let version = m.version();
    assert_eq!(
        m.edit_runs(
            selection,
            RunEdit::Link(Some("https://example.invalid".into()))
        ),
        Some(false)
    );
    assert_eq!(m.version(), version);
}

#[test]
fn original_region_format_sample_uses_checked_shared_adoption_and_redundant_reapply_is_silent() {
    let (sample, foreign) = {
        let mut source = RichDocModel::new();
        let id = source
            .create_character_style(
                openapp_text::DocCharacterStyle::new("Region captured".into())
                    .with_character(RichStyle::plain().with_font_size(Some(48.0))),
            )
            .unwrap();
        let binding = source.character_style_binding(&id).unwrap();
        source.push_paragraph("sample", RichStyle::plain().with_named_style(Some(binding)));
        let address = source
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret::start(),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        (source.format_at(address).unwrap(), id)
    };
    let (mut m, r) = seed("target");
    let original = m.region(r).unwrap().paragraphs()[0].id();
    let collision = m
        .create_character_style(
            openapp_text::DocCharacterStyle::new("Region captured".into())
                .with_character(RichStyle::plain().with_font_size(Some(36.0))),
        )
        .unwrap();
    let selected = DocSelection::new(at(&m, r, 0, 6)).with_anchor(Some(at(&m, r, 0, 0)));
    assert_eq!(
        m.apply_format(selected, &sample, openapp_text::DocFormatScope::Character),
        Some(true)
    );
    let stored = m.region(r).unwrap().paragraphs()[0]
        .text()
        .style_at(BytePos(0))
        .named_style
        .clone()
        .unwrap();
    assert_ne!(stored.id(), &foreign);
    assert_ne!(stored.id(), &collision);
    assert_eq!(stored.definition().character.font_size, Some(48.0));
    assert_eq!(m.character_style(stored.id()), Some(stored.definition()));
    assert_eq!(m.character_styles().count(), 2);
    let revision = m.version();
    assert_eq!(
        m.apply_format(selected, &sample, openapp_text::DocFormatScope::Character),
        Some(false)
    );
    assert_eq!(m.version(), revision);
    assert_eq!(m.character_styles().count(), 2);
    assert_eq!(m.region(r).unwrap().paragraphs()[0].id(), original);
    assert_eq!(m.full_text(), "parked body");
    assert_eq!(text(&m, r), "target");
}
#[test]
fn original_region_rich_paste_adopts_only_reached_definitions_and_preserves_opaque_payload() {
    let original = Rc::new(91_u64);
    let clip = {
        let mut source = RichDocModel::new();
        let id = source
            .create_character_style(
                openapp_text::DocCharacterStyle::new("Reached".into())
                    .with_character(RichStyle::plain().with_font_size(Some(48.0))),
            )
            .unwrap();
        source
            .create_character_style(
                openapp_text::DocCharacterStyle::new("Not reached".into())
                    .with_character(RichStyle::plain().with_font_size(Some(56.0))),
            )
            .unwrap();
        let binding = source.character_style_binding(&id).unwrap();
        source.push_paragraph("native", RichStyle::plain().with_named_style(Some(binding)));
        source.insert_object(
            DocCaret {
                block: 0,
                pos: BytePos(6),
            },
            original.clone(),
        );
        source.slice_in_range(
            DocCaret::start(),
            DocCaret {
                block: 0,
                pos: BytePos(9),
            },
        )
    };
    let (mut m, r) = seed("x");
    let selected = DocSelection::new(at(&m, r, 0, 1)).with_anchor(Some(at(&m, r, 0, 0)));
    let after = m
        .paste_special(selected, openapp_text::DocPaste::Source(&clip))
        .unwrap();
    assert_eq!(text(&m, r), "native\u{fffc}");
    assert_eq!(m.character_styles().count(), 1);
    assert_eq!(m.paragraph_styles().count(), 0);
    let paragraph = &m.region(r).unwrap().paragraphs()[0];
    let binding = paragraph
        .text()
        .style_at(BytePos(0))
        .named_style
        .as_ref()
        .unwrap();
    assert_eq!(binding.definition().name, "Reached");
    assert_eq!(m.character_style(binding.id()), Some(binding.definition()));
    let (_, _, payload) = paragraph.text().objects().next().unwrap();
    assert!(Rc::ptr_eq(&payload.downcast::<u64>().unwrap(), &original));
    assert!(matches!(after.caret,DocAddress::Region{region,..}if region==r));
    assert_eq!(m.full_text(), "parked body");
}
