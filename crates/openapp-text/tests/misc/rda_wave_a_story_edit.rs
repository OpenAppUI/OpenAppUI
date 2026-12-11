//! Shared editing contract: compare body and cell storage without flattening styles.
use openapp_model::CellAddr;
use openapp_text::{
    Affinity, BytePos, CellCaret, CellParagraph, DocAddress, DocCaret, DocEditState, DocHistory,
    DocSelection, DocTextEdit, ParagraphProps, ResolvedDocAddress, RichDocModel, RichStyle,
    SnapshotSource, StyledParagraphCell, StyledString, StyledTextModel,
};

fn body(model: &RichDocModel, block: usize, byte: usize) -> DocAddress {
    model
        .address_of(ResolvedDocAddress::Document {
            caret: DocCaret {
                block,
                pos: BytePos(byte),
            },
            affinity: Affinity::Downstream,
        })
        .unwrap()
}
fn cell(model: &RichDocModel, row: u32, byte: usize) -> DocAddress {
    model
        .address_of(ResolvedDocAddress::Cell {
            caret: CellCaret::new(1, row, 0, BytePos(byte)),
            affinity: Affinity::Downstream,
        })
        .unwrap()
}
fn seed(text: &str) -> RichDocModel {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), text);
    model.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(text.len()),
        },
        2,
        1,
    );
    assert!(model.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text(text, RichStyle::plain().with_bold(true))
    ));
    model
}
fn select(caret: DocAddress) -> DocSelection {
    DocSelection::new(caret)
}
fn cell_value(model: &RichDocModel) -> StyledParagraphCell {
    model
        .blocks()
        .find_map(|b| b.as_table())
        .unwrap()
        .cell_or_default(0, 0)
}

#[test]
fn shared_cell_replacement_split_merge_and_grapheme_deletion_preserve_body() {
    let mut model = seed("a\u{301}bc");
    let original_body = model.paragraph(0).text().as_str().to_owned();
    let selection = DocSelection::new(cell(&model, 0, 5)).with_anchor(Some(cell(&model, 0, 0)));
    let after = model
        .edit_text(selection, DocTextEdit::Insert("bold"))
        .unwrap();
    assert_eq!(after.anchor, None);
    assert_eq!(cell_value(&model).flat_text(), "bold");
    assert!(cell_value(&model).paras[0].text.style_at(BytePos(0)).bold);
    let at = select(cell(&model, 0, 2));
    let split = model.edit_text(at, DocTextEdit::Split).unwrap();
    assert_eq!(
        cell_value(&model)
            .paras
            .iter()
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>(),
        ["bo", "ld"]
    );
    let merged = model.edit_text(split, DocTextEdit::DeleteBackward).unwrap();
    assert_eq!(cell_value(&model).flat_text(), "bold");
    let after = model
        .edit_text(merged, DocTextEdit::Insert("e\u{301}"))
        .unwrap();
    model.edit_text(after, DocTextEdit::DeleteBackward).unwrap();
    assert_eq!(cell_value(&model).flat_text(), "bold");
    assert_eq!(model.paragraph(0).text().as_str(), original_body);
    assert!(matches!(after.caret, DocAddress::Cell { .. }));
    assert!(after.anchor.is_none());
}

#[test]
fn body_and_cell_use_identical_boundary_editing_and_multiline_rules() {
    let mut model = seed("abcd");
    let mut b = select(body(&model, 0, 2));
    let mut c = select(cell(&model, 0, 2));
    for edit in [
        DocTextEdit::Insert("x\ny"),
        DocTextEdit::DeleteBackward,
        DocTextEdit::DeleteBackward,
        DocTextEdit::DeleteForward,
    ] {
        b = model.edit_text(b, edit).unwrap();
        c = model.edit_text(c, edit).unwrap();
    }
    let paragraphs: Vec<_> = model
        .blocks()
        .filter_map(|b| b.as_paragraph())
        .map(|p| p.text().as_str())
        .collect();
    assert_eq!(
        paragraphs[..paragraphs.len() - 1].join("\n"),
        cell_value(&model).flat_text()
    );
}

#[test]
fn invalid_cross_story_and_deleted_cell_endpoints_are_version_silent() {
    let mut model = seed("text");
    let b = body(&model, 0, 1);
    let c = cell(&model, 0, 1);
    let other = cell(&model, 1, 0);
    let version = model.version();
    for selection in [
        DocSelection::new(c).with_anchor(Some(b)),
        DocSelection::new(c).with_anchor(Some(other)),
        DocSelection::new(b).with_anchor(Some(c)),
    ] {
        assert!(model
            .edit_text(selection, DocTextEdit::Insert("x"))
            .is_none());
        assert_eq!(model.version(), version);
    }
    assert!(model.delete_row(1, 0));
    let version = model.version();
    assert!(model.edit_text(select(c), DocTextEdit::Split).is_none());
    assert_eq!(model.version(), version);
}

#[test]
fn sparse_empty_cell_noop_stays_virtual_and_real_split_materializes_two_paragraphs() {
    let mut model = seed("");
    assert!(model.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell::default()
            .with_props(Default::default())
            .with_paras(vec![])
    ));
    let selection = select(cell(&model, 0, 0));
    let version = model.version();
    for edit in [
        DocTextEdit::Insert(""),
        DocTextEdit::DeleteBackward,
        DocTextEdit::DeleteForward,
    ] {
        assert_eq!(model.edit_text(selection, edit), Some(selection));
        assert!(cell_value(&model).paras.is_empty());
        assert_eq!(model.version(), version);
    }
    model.edit_text(selection, DocTextEdit::Split).unwrap();
    assert_eq!(cell_value(&model).paras.len(), 2);
}

#[test]
fn cell_split_merge_carries_object_identity_payload_runs_and_paragraph_properties() {
    let mut model = seed("");
    let payload = std::rc::Rc::new(42_u32);
    let mut text = StyledString::with_text("ab", RichStyle::plain().with_italic(true));
    let object = text.insert_object(BytePos(1), payload.clone());
    let props = ParagraphProps::default().with_align(openapp_text::TextAlign::Center);
    assert!(model.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell::default()
            .with_props(Default::default())
            .with_paras(vec![CellParagraph::default()
                .with_text(text)
                .unwrap()
                .with_props(props)])
    ));
    let split = model
        .edit_text(select(cell(&model, 0, 1)), DocTextEdit::Split)
        .unwrap();
    let value = cell_value(&model);
    assert_eq!(
        value.paras.len(),
        2,
        "the shared split creates both paragraphs before carrying their properties"
    );
    assert_eq!(value.paras[1].props, props);
    let carried = value.paras[1].text.objects().next().unwrap();
    assert_eq!((carried.0, carried.1), (object, BytePos(0)));
    assert!(std::rc::Rc::ptr_eq(
        &carried.2,
        &(payload.clone() as std::rc::Rc<dyn std::any::Any>)
    ));
    model.edit_text(split, DocTextEdit::DeleteBackward).unwrap();
    let value = cell_value(&model);
    let carried = value.paras[0].text.objects().next().unwrap();
    assert_eq!((carried.0, carried.1), (object, BytePos(1)));
    assert!(value.paras[0].text.style_at(BytePos(4)).italic);
}

#[test]
fn native_history_restores_deleted_cell_content_identity_selection_and_return_context() {
    let mut model = seed("before");
    let mut history = DocHistory::new();
    let state = DocEditState::new(
        DocSelection::new(cell(&model, 0, 5)).with_anchor(Some(cell(&model, 0, 1))),
        body(&model, 0, 3),
    );
    let capture = DocHistory::capture(&model, state);
    assert!(model.delete_row(1, 0));
    history.record_capture(capture, SnapshotSource::Structural);
    let after = DocEditState::new(select(body(&model, 2, 0)), body(&model, 2, 0));
    assert!(model.resolve_address(state.selection.caret).is_none());
    assert_eq!(history.undo_state(&mut model, after), Some(state));
    assert_eq!(cell_value(&model).flat_text(), "before");
    assert!(matches!(
        model.resolve_address(state.selection.caret),
        Some(ResolvedDocAddress::Cell { .. })
    ));
    assert_eq!(history.redo_state(&mut model, state), Some(after));
    assert!(model.resolve_address(state.selection.caret).is_none());
}

#[test]
fn addressed_typing_uses_one_native_run_and_legacy_body_api_uses_same_stacks() {
    let mut model = seed("");
    let mut history = DocHistory::new();
    let initial = DocEditState::new(select(cell(&model, 0, 0)), body(&model, 0, 0));
    let mut state = initial;
    for text in ["a", "b"] {
        history.snapshot_state(&model, state, SnapshotSource::Text);
        state.selection = model
            .edit_text(state.selection, DocTextEdit::Insert(text))
            .unwrap();
    }
    assert_eq!(history.undo_len(), 1);
    assert_eq!(history.undo_state(&mut model, state), Some(initial));
    assert_eq!(cell_value(&model).flat_text(), "");
    assert_eq!(history.redo_state(&mut model, initial), Some(state));
    history.snapshot(&model, DocCaret::start(), SnapshotSource::Structural);
    model.insert_text(DocCaret::start(), "body");
    assert_eq!(history.undo_len(), 2);
    history.undo(&mut model, DocCaret::start()).unwrap();
    assert_eq!(model.paragraph(0).text().as_str(), "");
    assert_eq!(history.undo_state(&mut model, state), Some(initial));
    assert_eq!(cell_value(&model).flat_text(), "");
}

#[test]
fn body_atomic_boundaries_are_direction_independent_and_never_become_text_stories() {
    let mut model = seed("ab");
    let original = model.clone();
    let start = body(&model, 0, 1);
    let end = model
        .address_of(ResolvedDocAddress::Atomic {
            block: 1,
            affinity: Affinity::Downstream,
        })
        .unwrap();
    let version = model.version();
    assert!(model
        .edit_text(select(end), DocTextEdit::Insert("refused"))
        .is_none());
    assert_eq!(model.version(), version);
    let forward = model
        .edit_text(
            DocSelection::new(end).with_anchor(Some(start)),
            DocTextEdit::Insert("x"),
        )
        .unwrap();
    assert_eq!(model.paragraph(0).text().as_str(), "ax");
    assert_eq!(
        model.blocks().filter(|b| b.as_table().is_some()).count(),
        1,
        "endpoint table remains whole"
    );
    let expected = model.full_text();
    model.restore(&original);
    let reverse = model
        .edit_text(
            DocSelection::new(start).with_anchor(Some(end)),
            DocTextEdit::Insert("x"),
        )
        .unwrap();
    assert_eq!(model.full_text(), expected);
    let resolved = |a| match model.resolve_address(a).unwrap() {
        ResolvedDocAddress::Document { caret, .. } => caret,
        _ => panic!("body insertion"),
    };
    assert_eq!(resolved(forward.caret), resolved(reverse.caret));
}

#[test]
fn stable_atomic_sides_preserve_exclusive_body_range_and_whole_unit_replacement() {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "body");
    model.push_rule();
    let start = body(&model, 0, 0);
    let end = model
        .address_of(ResolvedDocAddress::Atomic {
            block: 1,
            affinity: Affinity::Upstream,
        })
        .unwrap();
    assert_eq!(
        model.resolve_address(end).unwrap().body_boundary(),
        Some(DocCaret {
            block: 2,
            pos: BytePos(0)
        })
    );
    let snapshot = model.clone();
    model
        .edit_text(
            DocSelection::new(end).with_anchor(Some(start)),
            DocTextEdit::Insert("replaced"),
        )
        .unwrap();
    assert_eq!(model.block_count(), 1);
    assert_eq!(model.full_text(), "replaced");
    model.restore(&snapshot);
    let leading = model
        .address_of(ResolvedDocAddress::Atomic {
            block: 1,
            affinity: Affinity::Downstream,
        })
        .unwrap();
    model
        .edit_text(
            DocSelection::new(end).with_anchor(Some(leading)),
            DocTextEdit::DeleteBackward,
        )
        .unwrap();
    assert_eq!(model.block_count(), 1);
    assert_eq!(model.full_text(), "body");
}

#[test]
fn rich_story_copy_paste_preserves_runs_payloads_and_fresh_object_identity_in_both_carriers() {
    use std::rc::Rc;
    let mut model = seed("body");
    let payload: Rc<dyn std::any::Any> = Rc::new(73u32);
    let mut text = StyledString::with_text("ab", RichStyle::plain().with_bold(true));
    let source_id = text.insert_object(BytePos(1), Rc::clone(&payload));
    let source = StyledParagraphCell::default()
        .with_props(Default::default())
        .with_paras(vec![
            CellParagraph::default()
                .with_text(text)
                .unwrap()
                .with_props(ParagraphProps::default()),
            CellParagraph::default()
                .with_text(StyledString::with_text("tail", RichStyle::plain()))
                .unwrap()
                .with_props(ParagraphProps::default()),
        ]);
    let expected = source.flat_text();
    assert!(model.set_table_cell(1, CellAddr::new(0, 0), source));
    let selected =
        DocSelection::new(cell(&model, 0, expected.len())).with_anchor(Some(cell(&model, 0, 0)));
    let before_copy = model.version();
    let clip = model.slice_selection(selected).unwrap();
    assert_eq!(clip.text(), expected);
    assert_eq!(
        model.version(),
        before_copy,
        "copy is a read of the active story"
    );
    let dest = select(cell(&model, 1, 0));
    let after = model.paste_selection(dest, &clip).unwrap();
    assert!(after.anchor.is_none());
    let pasted = model.block(1).as_table().unwrap().cell_or_default(1, 0);
    assert_eq!(pasted.flat_text(), expected);
    assert_eq!(pasted.paras.len(), 2);
    assert!(pasted.paras[0].text.style_at(BytePos(0)).bold);
    let (id, _, actual) = pasted.paras[0].text.objects().next().unwrap();
    assert_ne!(
        id, source_id,
        "paste remints an inline object rather than aliasing its edit identity"
    );
    assert!(
        Rc::ptr_eq(&actual, &payload),
        "the native payload itself keeps its shared identity"
    );
    let selected = DocSelection::new(body(&model, 0, 4)).with_anchor(Some(body(&model, 0, 0)));
    model.paste_selection(selected, &clip).unwrap();
    assert_eq!(
        model.paragraph(0).text().as_str(),
        format!("a{}b", openapp_text::OBJECT_REPLACEMENT)
    );
    assert_eq!(model.paragraph(1).text().as_str(), "tail");
    assert!(model.paragraph(0).text().style_at(BytePos(0)).bold);
    let (body_id, _, actual) = model.paragraph(0).text().objects().next().unwrap();
    assert_ne!(body_id, id);
    assert_ne!(body_id, source_id);
    assert!(Rc::ptr_eq(&actual, &payload));
    assert_eq!(
        model
            .blocks()
            .find_map(|b| b.as_table())
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        expected,
        "pasting into body storage leaves the source cell intact across the table's index shift"
    );
}

#[test]
fn rich_paste_refuses_cross_story_ranges_and_structural_cell_payloads_before_writing() {
    let mut model = seed("keep");
    let clip = model.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 0,
            pos: BytePos(4),
        },
    );
    let invalid = DocSelection::new(cell(&model, 0, 4)).with_anchor(Some(body(&model, 0, 0)));
    let version = model.version();
    assert!(model.slice_selection(invalid).is_none());
    assert!(model.paste_selection(invalid, &clip).is_none());
    assert_eq!(model.version(), version);
    assert_eq!(cell_value(&model).flat_text(), "keep");
    let invalid = DocSelection::new(cell(&model, 0, 4)).with_anchor(Some(cell(&model, 1, 0)));
    assert!(model.slice_selection(invalid).is_none());
    assert!(model.paste_selection(invalid, &clip).is_none());
    assert_eq!(model.version(), version);
    model.push_rule();
    let structured = model.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: model.block_count(),
            pos: BytePos(0),
        },
    );
    assert!(structured.has_atomic_blocks());
    let selection = DocSelection::new(cell(&model, 0, 4)).with_anchor(Some(cell(&model, 0, 0)));
    let version = model.version();
    assert!(model.paste_selection(selection, &structured).is_none());
    assert_eq!(model.version(), version);
    assert_eq!(cell_value(&model).flat_text(), "keep");
    assert_eq!(model.paragraph(0).text().as_str(), "keep");
}

#[test]
fn copied_cell_paragraph_join_pastes_as_a_real_split_and_native_history_restores_it() {
    let mut model = seed("ab");
    model
        .edit_text(select(cell(&model, 0, 2)), DocTextEdit::Insert("\ncd"))
        .unwrap();
    assert_eq!(
        cell_value(&model).flat_text(),
        "ab\ncd",
        "the common insert creates the paragraph join being copied"
    );
    let selected = DocSelection::new(cell(&model, 0, 3)).with_anchor(Some(cell(&model, 0, 2)));
    let join = model.slice_selection(selected).unwrap();
    assert_eq!(join.text(), "\n");
    let initial = DocEditState::new(select(cell(&model, 1, 0)), body(&model, 0, 0));
    let mut history = DocHistory::new();
    history.snapshot_state(&model, initial, SnapshotSource::Structural);
    let after = model.paste_selection(initial.selection, &join).unwrap();
    let pasted = model.block(1).as_table().unwrap().cell_or_default(1, 0);
    assert_eq!(pasted.flat_text(), "\n");
    assert_eq!(pasted.paras.len(), 2);
    let after = initial.with_selection(after);
    let restored = history.undo_state(&mut model, after).unwrap();
    assert_eq!(restored, initial);
    assert_eq!(
        model
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(1, 0)
            .flat_text(),
        ""
    );
    let redone = history.redo_state(&mut model, restored).unwrap();
    assert_eq!(redone, after);
    assert_eq!(
        model
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(1, 0)
            .paras
            .len(),
        2
    );
    assert_eq!(cell_value(&model).flat_text(), "ab\ncd");
}

#[test]
fn logical_movement_extends_the_same_grapheme_range_in_body_and_stable_cell_stories() {
    use openapp_text::DocTextMove;
    let mut model = seed("a\u{301}b");
    let body_end = body(&model, 0, 4);
    let cell_end = cell(&model, 0, 4);
    let version = model.version();
    for end in [body_end, cell_end] {
        let selected = model
            .move_selection(select(end), DocTextMove::Backward, true)
            .unwrap();
        assert_eq!(selected.anchor, Some(end));
        assert_eq!(model.slice_selection(selected).unwrap().text(), "b");
        let selected = model
            .move_selection(selected, DocTextMove::Backward, true)
            .unwrap();
        assert_eq!(model.slice_selection(selected).unwrap().text(), "a\u{301}b");
        let collapsed = model
            .move_selection(selected, DocTextMove::Forward, false)
            .unwrap();
        assert!(collapsed.anchor.is_none());
        let start = model
            .move_selection(collapsed, DocTextMove::ParagraphStart, false)
            .unwrap();
        let whole = model
            .move_selection(start, DocTextMove::ParagraphEnd, true)
            .unwrap();
        assert_eq!(model.slice_selection(whole).unwrap().text(), "a\u{301}b");
    }
    assert_eq!(
        model.version(),
        version,
        "logical movement never edits storage"
    );
    let invalid = DocSelection::new(cell_end).with_anchor(Some(body_end));
    assert!(model
        .move_selection(invalid, DocTextMove::Backward, true)
        .is_none());
    assert_eq!(model.version(), version);
    assert!(model.insert_row(1, 0));
    let selected = model
        .move_selection(select(cell_end), DocTextMove::Backward, true)
        .unwrap();
    assert_eq!(model.slice_selection(selected).unwrap().text(), "b");
    let ResolvedDocAddress::Cell { caret, .. } = model.resolve_address(selected.caret).unwrap()
    else {
        panic!("same cell story");
    };
    assert_eq!((caret.row, caret.pos.0), (1, 3));
}

#[test]
fn paragraph_commands_share_props_normalization_and_refuse_foreign_stories() {
    use openapp_text::{DocParagraphEdit as Edit, ListStyle, NumberStyle, TextAlign};
    let mut model = seed("item");
    let b = select(body(&model, 0, 2));
    let c = select(cell(&model, 0, 2));
    for edit in [
        Edit::Alignment(TextAlign::Center),
        Edit::LineSpacing(2.0),
        Edit::LineSpacing(f32::NAN),
        Edit::FontSize(Some(24.0)),
        Edit::step_font_size(2.0, 16.0),
        Edit::NumberStyle(NumberStyle::UpperAlpha),
        Edit::ToggleList(ListStyle::Bullet),
        Edit::IndentList,
        Edit::OutdentList,
        Edit::OutdentList,
        Edit::ClearList,
    ] {
        let changed = model.edit_paragraphs(b, edit);
        assert_eq!(model.edit_paragraphs(c, edit), changed);
        assert_eq!(
            model.paragraph(0).props(),
            cell_value(&model).paras[0].props
        );
        assert_eq!(model.paragraph(0).text().as_str(), "item");
        assert_eq!(cell_value(&model).flat_text(), "item");
    }
    let version = model.version();
    for selection in [
        DocSelection::new(c.caret).with_anchor(Some(b.caret)),
        DocSelection::new(b.caret).with_anchor(Some(c.caret)),
        DocSelection::new(c.caret).with_anchor(Some(cell(&model, 1, 0))),
    ] {
        assert!(!model.edit_paragraphs(selection, Edit::Alignment(TextAlign::End)));
        assert_eq!(model.version(), version);
    }
    assert!(!model.edit_paragraphs(c, Edit::ClearList));
    assert_eq!(model.version(), version);
    assert!(model.delete_row(1, 0));
    let version = model.version();
    assert!(!model.edit_paragraphs(c, Edit::ToggleList(ListStyle::Bullet)));
    assert_eq!(model.version(), version);
}

#[test]
fn unrelated_invalid_size_keeps_noop_paragraph_commands_version_silent() {
    use openapp_text::{DocParagraphEdit as Edit, NumberStyle, TextAlign};
    let mut model = seed("item");
    let props = ParagraphProps::default().with_font_size(Some(f32::NAN));
    model.set_paragraph_props(0, props);
    let mut value = cell_value(&model);
    value.paras[0].props = props;
    assert!(model.set_table_cell(1, CellAddr::new(0, 0), value));
    let points = [select(body(&model, 0, 0)), select(cell(&model, 0, 0))];
    let version = model.version();
    for point in points {
        for edit in [
            Edit::Alignment(TextAlign::Start),
            Edit::LineSpacing(1.0),
            Edit::NumberStyle(NumberStyle::Auto),
            Edit::ClearList,
        ] {
            assert!(
                !model.edit_paragraphs(point, edit),
                "unchanged command must not compare an unrelated NaN field"
            );
            assert_eq!(model.version(), version);
        }
    }
}
