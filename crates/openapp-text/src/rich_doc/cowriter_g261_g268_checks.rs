//! Source identity and admission controls for the G261–G268 batch.
use super::*;
fn body(m: &RichDocModel, byte: usize) -> DocAddress {
    DocAddress::Document {
        block: m.block(0).id(),
        pos: BytePos(byte),
        affinity: crate::Affinity::Downstream,
    }
}
#[test]
fn g261_block_split_uses_original_splice_and_preserves_anchors_and_tail() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "headtail");
    let original = m.block(0).id();
    let at = body(&m, 4);
    let bookmark = m.create_bookmark("tail", body(&m, 7)).unwrap();
    let (id, after) = m
        .insert_block_selection(
            DocSelection::new(at),
            DocBlockPlacement::AtSelection,
            DocBlockInsert::Rule,
        )
        .unwrap();
    assert_eq!(m.block(0).id(), original);
    assert_eq!(m.paragraph(0).text().as_str(), "head");
    assert_eq!(m.block(1).id(), id);
    assert!(m.block(1).is_atomic());
    assert_eq!(m.paragraph(2).text().as_str(), "tail");
    assert_eq!(
        after.caret,
        m.address_of(ResolvedDocAddress::Document {
            caret: DocCaret {
                block: 2,
                pos: BytePos(0)
            },
            affinity: crate::Affinity::Downstream
        })
        .unwrap()
    );
    assert_eq!(m.bookmark("tail"), Some(bookmark));
    assert!(m.anchor(bookmark).is_some());
}
#[test]
fn g261_invalid_or_unsupported_block_plan_never_mints_or_changes_source() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "body");
    let at = body(&m, 2);
    let v = m.version();
    assert_eq!(
        m.insert_block_selection(
            DocSelection::new(at),
            DocBlockPlacement::AtSelection,
            DocBlockInsert::Table {
                rows: 0,
                columns: 1
            }
        ),
        Err(DocBlockInsertError::InvalidSize)
    );
    assert_eq!(m.version(), v);
    assert_eq!(m.block_count(), 1);
    let stale = body(&m, 99);
    assert_eq!(
        m.insert_block_selection(
            DocSelection::new(stale),
            DocBlockPlacement::AtSelection,
            DocBlockInsert::Rule
        ),
        Err(DocBlockInsertError::InvalidSelection)
    );
    assert_eq!(m.version(), v);
    assert_eq!(m.paragraph(0).text().as_str(), "body");
    let r = m
        .create_region(vec![RegionParagraphContent::default()])
        .unwrap();
    let p = m.region(r).unwrap().paragraphs()[0].id();
    let at = DocAddress::Region {
        region: r,
        block: p,
        pos: BytePos(0),
        affinity: crate::Affinity::Downstream,
    };
    let v = m.version();
    assert_eq!(
        m.insert_block_selection(
            DocSelection::new(at),
            DocBlockPlacement::AtSelection,
            DocBlockInsert::Rule
        ),
        Err(DocBlockInsertError::UnsupportedStory)
    );
    assert_eq!(m.version(), v);
    assert_eq!(m.block_count(), 1);
}
#[test]
fn g262_explicit_object_policy_agrees_between_vote_rewrite_and_source_identity() {
    for story in 0..3 {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "body");
        let at = match story {
            0 => body(&m, 0),
            1 => {
                m.push_table(1, 1);
                let t = m.blocks().find_map(DocBlock::as_table).unwrap();
                DocAddress::Cell {
                    table: t.id(),
                    row: t.row_id(0).unwrap(),
                    col: t.col_id(0).unwrap(),
                    pos: BytePos(0),
                    affinity: crate::Affinity::Downstream,
                }
            }
            _ => {
                let r = m
                    .create_region(vec![RegionParagraphContent::default()])
                    .unwrap();
                let p = m.region(r).unwrap().paragraphs()[0].id();
                DocAddress::Region {
                    region: r,
                    block: p,
                    pos: BytePos(0),
                    affinity: crate::Affinity::Downstream,
                }
            }
        };
        let payload = Rc::new(123_u32);
        let (after, id) = m
            .insert_object_selection(DocSelection::new(at), payload.clone())
            .unwrap();
        let range = after.with_anchor(Some(at));
        assert!(m.run_format(range).unwrap().styles().is_empty());
        assert_eq!(
            m.edit_runs(range, RunEdit::FontSize(Some(32.0))),
            Some(false)
        );
        let all = DocCharacterScope::TextAndOrdinaryObjects;
        assert_eq!(
            m.edit_runs_in(range, RunEdit::FontSize(Some(32.0)), all),
            Some(true)
        );
        let q = m.run_format_in(range, all).unwrap();
        assert_eq!(q.styles().len(), 1);
        assert_eq!(q.styles()[0].font_size, Some(32.0));
        assert_eq!(m.object_at_address(at).unwrap().0, id);
        assert_eq!(
            *m.object_at_address(at)
                .unwrap()
                .1
                .downcast_ref::<u32>()
                .unwrap(),
            123
        );
        let v = m.version();
        assert_eq!(
            m.edit_runs_in(range, RunEdit::FontSize(Some(32.0)), all),
            Some(false)
        );
        assert_eq!(m.version(), v);
        assert_eq!(
            m.edit_runs_in(range, RunEdit::Toggle(RunFormat::Bold), all),
            Some(true)
        );
        assert!(m.run_format_in(range, all).unwrap().styles()[0].bold);
    }
}

#[test]
fn g263_g264_mapped_case_keeps_original_scalar_run_provenance() {
    let first = RichStyle {
        italic: true,
        ..RichStyle::plain()
    };
    let second = RichStyle {
        underline: true,
        ..RichStyle::plain()
    };
    let source = crate::StyledSource::try_new(
        "ΟΣ".into(),
        vec![
            (BytePos(0)..BytePos(2), first.clone()),
            (BytePos(2)..BytePos(4), second.clone()),
        ],
        RichStyle::plain(),
        vec![],
    )
    .unwrap();
    let mut m = RichDocModel::new();
    m.para_mut(0).text = StyledString::from_source(source).into();
    let a = body(&m, 0);
    let b = body(&m, 4);
    let selection = DocSelection::new(a).with_anchor(Some(b));
    let after = m
        .transform_text(selection, openapp_style::TextTransform::Capitalize)
        .unwrap();
    assert_eq!(after, selection);
    assert_eq!(m.paragraph(0).text().as_str(), "Ος");
    let capture = m.paragraph(0).text().capture_source();
    let runs: Vec<_> = capture.runs().collect();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].1, &first);
    assert_eq!(runs[1].1, &second);
    let source = crate::StyledSource::try_new(
        "I\u{301}".into(),
        vec![
            (BytePos(0)..BytePos(1), first.clone()),
            (BytePos(1)..BytePos(3), second.clone()),
        ],
        RichStyle::plain(),
        vec![],
    )
    .unwrap();
    let mut m = RichDocModel::new();
    m.para_mut(0).text = StyledString::from_source(source).into();
    let a = body(&m, 0);
    let b = body(&m, 3);
    m.transform_text_with(
        DocSelection::new(b).with_anchor(Some(a)),
        crate::DocCaseEdit::new(openapp_style::TextTransform::Lowercase)
            .with_policy(crate::DocCasePolicy::Lithuanian),
    )
    .unwrap();
    assert_eq!(m.paragraph(0).text().as_str(), "i\u{307}\u{301}");
    let capture = m.paragraph(0).text().capture_source();
    let runs: Vec<_> = capture.runs().collect();
    assert_eq!(
        runs,
        vec![
            (BytePos(0)..BytePos(3), &first),
            (BytePos(3)..BytePos(5), &second)
        ]
    );
}

#[test]
fn g264_character_mapping_keeps_unrelated_raw_mark_attributes() {
    let base = RichStyle {
        italic: true,
        ..RichStyle::plain()
    };
    let mark = RichStyle {
        underline: true,
        ..RichStyle::plain()
    };
    let raw = crate::StyledSource::try_new(
        "e\u{301}".into(),
        vec![
            (BytePos(0)..BytePos(1), base.clone()),
            (BytePos(1)..BytePos(3), mark.clone()),
        ],
        RichStyle::plain(),
        vec![],
    )
    .unwrap();
    let mut m = RichDocModel::new();
    m.para_mut(0).text = StyledString::from_source(raw).into();
    let selection = DocSelection::new(body(&m, 3)).with_anchor(Some(body(&m, 0)));
    assert_eq!(
        story_edit::formatting::map_character(&mut m, selection, &|old| RichStyle {
            bold: true,
            ..old.clone()
        }),
        Some(true)
    );
    let capture = m.paragraph(0).text().capture_source();
    let runs: Vec<_> = capture.runs().collect();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].1, &RichStyle { bold: true, ..base });
    assert_eq!(runs[1].1, &RichStyle { bold: true, ..mark });
}

#[test]
fn g264_g268_plain_receiving_splice_preserves_unselected_scalar_attributes() {
    let base = RichStyle {
        italic: true,
        ..RichStyle::plain()
    };
    let mark = RichStyle {
        underline: true,
        ..RichStyle::plain()
    };
    let plain = RichStyle::plain();
    let source = crate::StyledSource::try_new(
        "e\u{301}X".into(),
        vec![
            (BytePos(0)..BytePos(1), base.clone()),
            (BytePos(1)..BytePos(3), mark.clone()),
            (BytePos(3)..BytePos(4), plain.clone()),
        ],
        plain.clone(),
        vec![],
    )
    .unwrap();
    let mut m = RichDocModel::new();
    m.para_mut(0).text = StyledString::from_source(source).into();
    let selection = DocSelection::new(body(&m, 1)).with_anchor(Some(body(&m, 0)));
    m.paste_special(selection, DocPaste::Plain("E")).unwrap();
    let capture = m.paragraph(0).text().capture_source();
    assert_eq!(capture.text(), "E\u{301}X");
    assert_eq!(
        capture.runs().collect::<Vec<_>>(),
        vec![
            (BytePos(0)..BytePos(1), &base),
            (BytePos(1)..BytePos(3), &mark),
            (BytePos(3)..BytePos(4), &plain)
        ]
    );
}
