//! F7c native formatting/paste, one story and existing transaction/history.
#![forbid(unsafe_code)]
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::{
    Affinity, AnchorGravity, BytePos, CellCaret, DocAddress, DocCaret, DocFormat, DocFormatError,
    DocFormatScope, DocPaste, DocSelection, DocTransactionError, HeadingLevel, ListStyle,
    NumberStyle, ParagraphIndents, ParagraphProps, ResolvedDocAddress, RichDocModel, RichStyle,
    SharedRichDocModel, StyledParagraphCell, StyledTextModel as _, TextAlign,
};
use openapp_widgets::rich_doc_area_shared;
use std::rc::Rc;
fn at(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}
fn body(doc: &RichDocModel, block: usize, pos: usize) -> DocAddress {
    doc.address_of(ResolvedDocAddress::Document {
        caret: at(block, pos),
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn cell(doc: &RichDocModel, block: usize, pos: usize) -> DocAddress {
    doc.address_of(ResolvedDocAddress::Cell {
        caret: CellCaret::new(block, 0, 0, BytePos(pos)),
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn span(caret: DocAddress, anchor: DocAddress) -> DocSelection {
    DocSelection::new(caret).with_anchor(Some(anchor))
}
fn collapsed(caret: DocAddress) -> DocSelection {
    DocSelection::new(caret).with_anchor(None)
}
fn style() -> RichStyle {
    {
        let mut sync_fixture = RichStyle::plain();
        sync_fixture.bold = true;
        sync_fixture.italic = true;
        sync_fixture.underline = true;
        sync_fixture.strikethrough = true;
        sync_fixture.color = Some(Color::rgb(151, 31, 71));
        sync_fixture.highlight = Some(Color::rgb(240, 220, 120));
        sync_fixture.link = Some("https://example.test/format".into());
        sync_fixture.superscript = true;
        sync_fixture.subscript = false;
        sync_fixture.font_family = Some("serif".into());
        sync_fixture.font_size = Some(19.0);
        sync_fixture
    }
}
fn props() -> ParagraphProps {
    (ParagraphProps::default())
        .with_overflow_wrap(Default::default())
        .with_align(TextAlign::Center)
        .with_font_size(Some(22.0))
        .with_list(ListStyle::Numbered)
        .with_list_level(2)
        .with_line_spacing(1.4)
        .with_number_style(NumberStyle::UpperAlpha)
        .with_indents({
            let mut sync_fixture = ParagraphIndents::default();
            sync_fixture.left = 5.0;
            sync_fixture.right = 7.0;
            sync_fixture.first_line = 3.0;
            sync_fixture
        })
        .with_heading(Some(HeadingLevel::H2))
        .with_spacing(openapp_text::ParagraphSpacing::default())
        .with_pagination(Default::default())
        .with_list_instance(None)
        .with_list_start(None)
}
fn seeded() -> (RichDocModel, DocFormat) {
    let mut d = RichDocModel::new();
    d.push_paragraph("source", style());
    d.set_paragraph_props(0, props());
    d.push_paragraph("target", RichStyle::plain().with_subscript(true));
    let f = d.format_at(body(&d, 0, 1)).unwrap();
    (d, f)
}
fn body_style(d: &RichDocModel, block: usize, lo: usize, hi: usize) -> RichStyle {
    d.paragraph(block)
        .text()
        .runs_in(BytePos(lo)..BytePos(hi))
        .next()
        .unwrap()
        .1
        .clone()
}
fn rich_slice_with_expected_source() -> (openapp_text::DocClipSlice, RichStyle) {
    let mut d = RichDocModel::new();
    d.push_paragraph("rich", style());
    d.insert_object(at(0, 4), Rc::new("equation".to_owned()));
    d.split_paragraph(at(0, 7));
    d.insert_text(at(1, 0), "tail");
    let mut expected = style();
    expected.default_context = Some(d.capture_defaults_context());
    (d.slice_in_range(at(0, 0), at(1, 4)), expected)
}
fn rich_slice() -> openapp_text::DocClipSlice {
    rich_slice_with_expected_source().0
}
#[test]
fn model_body_to_cell_copies_all_attributes_without_moving_anchors_or_payloads() {
    let (mut d, f) = seeded();
    d.push_table(1, 1);
    let mut c = StyledParagraphCell::with_text("βeta", RichStyle::plain());
    let payload: Rc<dyn std::any::Any> = Rc::new(42u32);
    let id = c.paras[0].text.insert_object(BytePos(5), payload.clone());
    let original_style = c.paras[0]
        .text
        .runs_in(BytePos(5)..BytePos(8))
        .next()
        .unwrap()
        .1
        .clone();
    assert!(d.set_table_cell(2, CellAddr::new(0, 0), c));
    let begin = cell(&d, 2, 0);
    let end = cell(&d, 2, 8);
    let anchor = d
        .create_anchor(cell(&d, 2, 2), AnchorGravity::After)
        .unwrap();
    let saved = d.anchor(anchor);
    let table = d.block(2).id();
    assert_eq!(
        d.apply_format(span(end, begin), &f, DocFormatScope::Both),
        Some(true)
    );
    let c = d.block(2).as_table().unwrap().cell_or_default(0, 0);
    assert_eq!(c.flat_text(), "βeta\u{fffc}");
    assert_eq!(c.paras[0].props, props());
    assert_eq!(
        c.paras[0]
            .text
            .runs_in(BytePos(0)..BytePos(5))
            .next()
            .unwrap()
            .1,
        &style()
    );
    assert_eq!(
        c.paras[0]
            .text
            .runs_in(BytePos(5)..BytePos(8))
            .next()
            .unwrap()
            .1,
        &original_style
    );
    assert!(Rc::ptr_eq(
        &c.paras[0].text.object_payload(id).unwrap(),
        &payload
    ));
    assert_eq!(d.anchor(anchor), saved);
    assert_eq!(d.block(2).id(), table);
    let version = d.version();
    assert_eq!(
        d.apply_format(span(begin, end), &f, DocFormatScope::Both),
        Some(false)
    );
    assert_eq!(d.version(), version);
}
#[test]
fn model_cell_sample_applies_to_body_across_paragraphs_and_skips_atomic_content() {
    let (mut d, _) = seeded();
    d.push_table(1, 1);
    let mut c = StyledParagraphCell::with_text("cell", style());
    c.paras[0].props = props();
    assert!(d.set_table_cell(2, CellAddr::new(0, 0), c));
    let f = d.format_at(cell(&d, 2, 1)).unwrap();
    let table = d.block(2).id();
    d.push_paragraph("last", RichStyle::plain());
    let sel = span(body(&d, 1, 0), body(&d, 3, 4));
    assert_eq!(d.apply_format(sel, &f, DocFormatScope::Both), Some(true));
    assert_eq!(body_style(&d, 1, 0, 6), style());
    assert_eq!(body_style(&d, 3, 0, 4), style());
    assert_eq!(d.paragraph(1).props(), props());
    assert_eq!(d.paragraph(3).props(), props());
    assert_eq!(d.block(2).id(), table);
    assert_eq!(
        d.block(2)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        "cell"
    );
}
#[test]
fn character_scope_preserves_paragraphs_and_unselected_text() {
    let (mut d, f) = seeded();
    let before = d.paragraph(1).props();
    let sel = span(body(&d, 1, 1), body(&d, 1, 4));
    assert_eq!(
        d.apply_format(sel, &f, DocFormatScope::Character),
        Some(true)
    );
    assert_eq!(body_style(&d, 1, 1, 4), style());
    assert!(body_style(&d, 1, 0, 1).subscript);
    assert!(body_style(&d, 1, 4, 6).subscript);
    assert_eq!(d.paragraph(1).props(), before);
}
#[test]
fn paragraph_scope_preserves_runs_and_collapsed_character_scope_is_silent() {
    let (mut d, f) = seeded();
    let target = collapsed(body(&d, 1, 2));
    let original = body_style(&d, 1, 0, 6);
    let v = d.version();
    assert_eq!(
        d.apply_format(target, &f, DocFormatScope::Character),
        Some(false)
    );
    assert_eq!(d.version(), v);
    assert_eq!(
        d.apply_format(target, &f, DocFormatScope::Paragraph),
        Some(true)
    );
    assert_eq!(d.paragraph(1).props(), props());
    assert_eq!(body_style(&d, 1, 0, 6), original);
}
#[test]
fn samples_respect_affinity_and_refuse_deleted_clamped_and_atomic_sources() {
    let (mut d, _) = seeded();
    d.set_run_color(at(1, 0), at(1, 3), Some(Color::rgb(1, 2, 3)));
    let mut address = body(&d, 1, 3);
    let right = d.format_at(address).unwrap();
    if let DocAddress::Document { affinity, .. } = &mut address {
        *affinity = Affinity::Upstream;
    }
    let left = d.format_at(address).unwrap();
    assert_ne!(left.style().color, right.style().color);
    if let DocAddress::Document { pos, .. } = &mut address {
        *pos = BytePos(999);
    }
    assert!(d.format_at(address).is_none());
    d.push_rule();
    let atom = d
        .address_of(ResolvedDocAddress::Atomic {
            block: 2,
            affinity: Affinity::Downstream,
        })
        .unwrap();
    assert!(d.format_at(atom).is_none());
    let deleted = body(&d, 1, 1);
    d.delete_range(at(0, 6), at(1, 6));
    assert!(d.format_at(deleted).is_none());
}
#[test]
fn empty_cells_receive_only_paragraph_changes_and_raw_nan_reapply_is_silent() {
    let (mut d, f) = seeded();
    d.push_table(1, 1);
    let a = cell(&d, 2, 0);
    let v = d.version();
    assert_eq!(
        d.apply_format(collapsed(a), &f, DocFormatScope::Character),
        Some(false)
    );
    assert_eq!(d.version(), v);
    assert_eq!(
        d.apply_format(collapsed(a), &f, DocFormatScope::Both),
        Some(true)
    );
    assert_eq!(
        d.block(2).as_table().unwrap().cell_or_default(0, 0).paras[0].props,
        props()
    );
    let mut raw = RichDocModel::new();
    raw.push_paragraph("a", RichStyle::plain().with_font_size(Some(f32::NAN)));
    let f = raw.format_at(body(&raw, 0, 0)).unwrap();
    let target = span(body(&raw, 0, 0), body(&raw, 0, 1));
    let v = raw.version();
    assert_eq!(
        raw.apply_format(target, &f, DocFormatScope::Both),
        Some(false)
    );
    assert_eq!(raw.version(), v);
}
#[test]
fn cross_story_and_invalid_utf8_commands_refuse_before_any_write() {
    let (mut d, f) = seeded();
    d.push_table(1, 1);
    assert!(d.set_table_cell(
        2,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("β", RichStyle::plain())
    ));
    let cross = span(body(&d, 1, 0), cell(&d, 2, 0));
    let v = d.version();
    assert_eq!(d.apply_format(cross, &f, DocFormatScope::Both), None);
    assert_eq!(d.paste_special(cross, DocPaste::Plain("lost")), None);
    let mut bad = cell(&d, 2, 0);
    if let DocAddress::Cell { pos, .. } = &mut bad {
        *pos = BytePos(1);
    }
    assert_eq!(
        d.apply_format(collapsed(bad), &f, DocFormatScope::Both),
        None
    );
    assert_eq!(
        d.paste_special(collapsed(bad), DocPaste::Source(&rich_slice())),
        None
    );
    assert_eq!(d.version(), v);
}
fn paste_policy(policy: u8, cell_target: bool) {
    let (mut d, _) = seeded();
    let receiving = RichStyle::plain()
        .with_italic(true)
        .with_color(Some(Color::rgb(12, 70, 130)));
    let receiver_props = ParagraphProps::default().with_align(TextAlign::End);
    let selection = if cell_target {
        d.push_table(1, 1);
        let mut c = StyledParagraphCell::with_text("keep", receiving.clone());
        c.paras[0].props = receiver_props;
        assert!(d.set_table_cell(2, CellAddr::new(0, 0), c));
        collapsed(cell(&d, 2, 4))
    } else {
        d.push_paragraph("keep", receiving.clone());
        d.set_paragraph_props(2, receiver_props);
        collapsed(body(&d, 2, 4))
    };
    let (slice, expected_source) = rich_slice_with_expected_source();
    let payload = slice.payloads().next().unwrap().clone();
    let plain = slice.to_plain_text(|_| "equation".into());
    let paste = match policy {
        0 => DocPaste::Source(&slice),
        1 => DocPaste::Destination(&slice),
        _ => DocPaste::Plain(&plain),
    };
    let result = d.paste_special(selection, paste).unwrap();
    assert!(result.anchor.is_none());
    let paragraphs = if cell_target {
        d.block(2).as_table().unwrap().cell_or_default(0, 0).paras
    } else {
        vec![
            openapp_text::CellParagraph::default()
                .with_text(d.paragraph(2).text().clone())
                .unwrap()
                .with_props(d.paragraph(2).props()),
            openapp_text::CellParagraph::default()
                .with_text(d.paragraph(3).text().clone())
                .unwrap()
                .with_props(d.paragraph(3).props()),
        ]
    };
    assert_eq!(paragraphs.len(), 2);
    assert!(paragraphs.iter().all(|p| p.props == receiver_props));
    assert_eq!(
        paragraphs[0].text.as_str(),
        if policy == 2 {
            "keeprichequation"
        } else {
            "keeprich\u{fffc}"
        }
    );
    assert_eq!(paragraphs[1].text.as_str(), "tail");
    let actual = paragraphs[0]
        .text
        .runs_in(BytePos(4)..BytePos(8))
        .next()
        .unwrap()
        .1
        .clone();
    assert_eq!(
        actual,
        if policy == 0 {
            expected_source
        } else {
            receiving
        }
    );
    if policy == 2 {
        assert_eq!(paragraphs[0].text.objects().count(), 0);
    } else {
        let inserted = paragraphs[0].text.objects().next().unwrap();
        assert!(Rc::ptr_eq(&inserted.2, &payload));
    }
}
#[test]
fn source_paste_keeps_runs_and_receiving_paragraphs_in_body_and_cell() {
    for cell in [false, true] {
        paste_policy(0, cell);
    }
}
#[test]
fn destination_paste_uses_receiving_runs_and_keeps_payloads_in_both_carriers() {
    for cell in [false, true] {
        paste_policy(1, cell);
    }
}
#[test]
fn plain_paste_uses_app_alt_text_without_rich_payloads_in_both_carriers() {
    for cell in [false, true] {
        paste_policy(2, cell);
    }
}
#[test]
fn whole_structural_cell_paste_refuses_without_deleting_its_selection() {
    let (mut d, _) = seeded();
    d.push_rule();
    d.push_paragraph("end", RichStyle::plain());
    let slice = d.slice_in_range(at(1, 0), at(3, 3));
    assert!(slice.has_atomic_blocks());
    d.push_table(1, 1);
    assert!(d.set_table_cell(
        4,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("keep", RichStyle::plain())
    ));
    let selected = span(cell(&d, 4, 0), cell(&d, 4, 4));
    let v = d.version();
    for paste in [DocPaste::Source(&slice), DocPaste::Destination(&slice)] {
        assert_eq!(d.paste_special(selected, paste), None);
        assert_eq!(d.version(), v);
        assert_eq!(
            d.block(4)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "keep"
        );
    }
}
fn frame(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    name: &str,
) {
    h.tick_until_idle();
    openapp_widgets_testkit::dump(h, name).unwrap();
}
#[test]
fn native_body_format_restores_all_state_with_one_undo_and_exact_frames() {
    openapp_widgets_testkit::on_main(|| {
        let (d, f) = seeded();
        let m = SharedRichDocModel::new(d);
        let area = rich_doc_area_shared(m.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 640.0,
            height: 360.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        handle.select(at(1, 0)..at(1, 6));
        let before = handle.edit_state();
        let original = m.borrow_untracked().paragraph(1).props();
        frame(&mut h, "f7c-body-before");
        assert!(
            handle
                .apply_format(m.revision(), &f, DocFormatScope::Both)
                .unwrap()
                .changed
        );
        assert_eq!(handle.edit_state(), before);
        assert_eq!(m.borrow_untracked().paragraph(1).props(), props());
        assert_eq!(body_style(&m.borrow_untracked(), 1, 0, 6), style());
        frame(&mut h, "f7c-body-applied");
        assert!(
            !handle
                .apply_format(m.revision(), &f, DocFormatScope::Both)
                .unwrap()
                .changed
        );
        assert!(handle.undo());
        assert_eq!(handle.edit_state(), before);
        assert_eq!(m.borrow_untracked().paragraph(1).props(), original);
        frame(&mut h, "f7c-body-undo");
        assert!(!handle.undo());
        assert!(handle.redo());
        assert_eq!(body_style(&m.borrow_untracked(), 1, 0, 6), style());
    });
}
#[test]
fn native_cell_format_preserves_parked_body_and_one_session_history() {
    openapp_widgets_testkit::on_main(|| {
        let (_, f) = seeded();
        let (mut h, m, handle, _) =
            super::rda_wave_a_story_session::mounted_cell_with_seed(None, "target");
        handle.select_all();
        let before = handle.edit_state();
        let body = m.borrow_untracked().paragraph(0).text().as_str().to_owned();
        frame(&mut h, "f7c-cell-before");
        assert!(
            handle
                .apply_format(m.revision(), &f, DocFormatScope::Both)
                .unwrap()
                .changed
        );
        assert_eq!(handle.edit_state(), before);
        let c = m
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0);
        assert_eq!(c.paras[0].props, props());
        assert_eq!(
            c.paras[0]
                .text
                .runs_in(BytePos(0)..BytePos(6))
                .next()
                .unwrap()
                .1,
            &style()
        );
        frame(&mut h, "f7c-cell-applied");
        assert!(handle.undo());
        assert_eq!(handle.edit_state(), before);
        assert_eq!(m.borrow_untracked().paragraph(0).text().as_str(), body);
        frame(&mut h, "f7c-cell-undo");
        assert!(handle.redo());
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(1), CellAddr::new(0, 0)))
        );
    });
}
#[test]
fn native_cell_destination_paste_is_one_undo_and_noop_keeps_redo() {
    openapp_widgets_testkit::on_main(|| {
        let (_, f) = seeded();
        let (mut h, m, handle, _) =
            super::rda_wave_a_story_session::mounted_cell_with_seed(None, "target");
        handle.select_all();
        let before = handle.edit_state();
        let slice = rich_slice();
        frame(&mut h, "f7c-paste-before");
        assert!(
            handle
                .paste_special(m.revision(), DocPaste::Destination(&slice))
                .unwrap()
                .changed
        );
        assert_eq!(
            super::rda_wave_a_story_session::cell_text(&m),
            "rich\u{fffc}\ntail"
        );
        frame(&mut h, "f7c-paste-applied");
        assert!(handle.undo());
        assert_eq!(handle.edit_state(), before);
        assert_eq!(super::rda_wave_a_story_session::cell_text(&m), "target");
        frame(&mut h, "f7c-paste-undo");
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::ArrowRight,
                modifiers: openapp_platform::Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        let state = handle.edit_state();
        let result = handle
            .apply_format(m.revision(), &f, DocFormatScope::Character)
            .unwrap();
        assert!(!result.changed);
        assert_eq!(handle.edit_state(), state);
        assert!(handle.redo());
        assert_eq!(
            super::rda_wave_a_story_session::cell_text(&m),
            "rich\u{fffc}\ntail"
        );
    });
}
#[test]
fn stale_borrowed_readonly_and_disabled_commands_preserve_content() {
    for disabled in [false, true] {
        let (d, f) = seeded();
        let m = SharedRichDocModel::new(d);
        let denied = openapp_signals::Signal::new(false);
        let area = if disabled {
            rich_doc_area_shared(m.clone()).disabled(denied.clone())
        } else {
            rich_doc_area_shared(m.clone()).read_only(denied.clone())
        };
        let h = area.handle();
        h.select(at(1, 0)..at(1, 6));
        let state = h.edit_state();
        let version = m.revision();
        assert!(matches!(
            h.apply_format(version - 1, &f, DocFormatScope::Both),
            Err(DocTransactionError::StaleRevision { .. })
        ));
        {
            let borrow = m.borrow_untracked();
            assert!(matches!(
                h.paste_special(version, DocPaste::Plain("bad")),
                Err(DocTransactionError::Borrowed)
            ));
            assert_eq!(borrow.paragraph(1).text().as_str(), "target");
        }
        {
            let borrow = m.borrow_mut();
            assert!(matches!(
                h.apply_format(version, &f, DocFormatScope::Both),
                Err(DocTransactionError::Borrowed)
            ));
            assert!(matches!(
                h.paste_special(version, DocPaste::Plain("bad")),
                Err(DocTransactionError::Borrowed)
            ));
            assert_eq!(borrow.paragraph(1).text().as_str(), "target");
        }
        denied.set(true);
        assert!(matches!(
            h.apply_format(version, &f, DocFormatScope::Both),
            Err(DocTransactionError::EditDenied)
        ));
        assert!(matches!(
            h.paste_special(version, DocPaste::Plain("bad")),
            Err(DocTransactionError::EditDenied)
        ));
        assert_eq!(h.edit_state(), state);
        assert_eq!(m.revision(), version);
        assert!(!h.undo());
    }
}
#[test]
fn live_composition_refuses_format_and_paste_without_cancelling_input() {
    openapp_widgets_testkit::on_main(|| {
        let (_, f) = seeded();
        let (mut h, m, handle, _) = super::rda_wave_a_story_session::mounted_cell_with_seed(
            Some(("cell", RichStyle::plain())),
            "",
        );
        let version = m.revision();
        let state = handle.edit_state();
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "n".into(),
            cursor: Some((1, 1)),
        });
        h.tick_until_idle();
        assert!(matches!(
            handle.apply_format(version, &f, DocFormatScope::Both),
            Err(DocTransactionError::Rejected(DocFormatError::InputBusy))
        ));
        assert!(matches!(
            handle.paste_special(version, DocPaste::Plain("bad")),
            Err(DocTransactionError::Rejected(DocFormatError::InputBusy))
        ));
        assert_eq!(m.revision(), version);
        assert_eq!(handle.edit_state(), state);
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "n".into() });
        h.tick_until_idle();
        assert!(super::rda_wave_a_story_session::cell_text(&m).contains('n'));
        assert!(handle.undo());
        assert_eq!(super::rda_wave_a_story_session::cell_text(&m), "cell");
    });
}
#[test]
fn rejected_combined_format_and_paste_draft_leaves_prior_redo_and_original_state() {
    let (d, f) = seeded();
    let m = SharedRichDocModel::new(d);
    let h = rich_doc_area_shared(m.clone()).handle();
    h.select(at(1, 0)..at(1, 6));
    let before = h.edit_state();
    let text = m.borrow_untracked().full_text();
    h.transaction(m.revision(), |draft, state| {
        state.selection = draft
            .edit_text(state.selection, openapp_text::DocTextEdit::Insert("prior"))
            .unwrap();
        state.body_return = state.selection.caret;
        Ok::<_, ()>(())
    })
    .unwrap();
    assert!(h.undo());
    assert_eq!(h.edit_state(), before);
    let result = h.transaction(m.revision(), |draft, state| {
        draft
            .apply_format(state.selection, &f, DocFormatScope::Both)
            .unwrap();
        state.selection = draft
            .paste_special(state.selection, DocPaste::Plain("rejected"))
            .unwrap();
        Err::<(), _>("last operation refused")
    });
    assert!(matches!(
        result,
        Err(DocTransactionError::Rejected("last operation refused"))
    ));
    assert_eq!(m.borrow_untracked().full_text(), text);
    assert_eq!(h.edit_state(), before);
    assert!(body_style(&m.borrow_untracked(), 1, 0, 6).subscript);
    assert!(!h.undo());
    assert!(h.redo());
    assert_eq!(m.borrow_untracked().paragraph(1).text().as_str(), "prior");
}

#[test]
fn source_paste_mints_fresh_ids_for_existing_same_document_objects() {
    let (mut d, _) = seeded();
    let payload: Rc<dyn std::any::Any> = Rc::new(7u32);
    let (_, original) = d.insert_object(at(0, 6), payload.clone());
    let slice = d.slice_in_range(at(0, 0), at(0, 9));
    let target = collapsed(body(&d, 1, 6));
    d.paste_special(target, DocPaste::Source(&slice)).unwrap();
    let inserted = d.paragraph(1).text().objects().next().unwrap();
    assert_ne!(inserted.0, original);
    assert!(Rc::ptr_eq(&inserted.2, &payload));
    assert!(Rc::ptr_eq(
        &d.paragraph(0).text().object_payload(original).unwrap(),
        &payload
    ));
}
#[test]
fn native_body_plain_paste_is_one_undo_with_original_selection_and_frames() {
    openapp_widgets_testkit::on_main(|| {
        let (d, _) = seeded();
        let m = SharedRichDocModel::new(d);
        let area = rich_doc_area_shared(m.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 640.0,
            height: 360.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        handle.select(at(1, 0)..at(1, 6));
        let before = handle.edit_state();
        let original = m.borrow_untracked().full_text();
        frame(&mut h, "f7c-plain-before");
        assert!(
            handle
                .paste_special(m.revision(), DocPaste::Plain("plain\ntext"))
                .unwrap()
                .changed
        );
        assert_eq!(m.borrow_untracked().paragraph(1).text().as_str(), "plain");
        assert_eq!(m.borrow_untracked().paragraph(2).text().as_str(), "text");
        frame(&mut h, "f7c-plain-applied");
        assert!(handle.undo());
        assert_eq!(m.borrow_untracked().full_text(), original);
        assert_eq!(handle.edit_state(), before);
        frame(&mut h, "f7c-plain-undo");
        assert!(!handle.undo());
        assert!(handle.redo());
        assert_eq!(m.borrow_untracked().paragraph(2).text().as_str(), "text");
    });
}

fn grid_only(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    handle: &openapp_widgets::RichDocAreaHandle,
    root: openapp_geo::WidgetId,
) {
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: openapp_platform::Key::Escape,
            modifiers: openapp_platform::Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    h.tick_until_idle();
    let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let area = (arena.get(root).unwrap() as &dyn std::any::Any)
        .downcast_ref::<openapp_widgets::RichDocArea>()
        .unwrap();
    assert!(area.editing_cell_for_test().peek().is_none());
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(1), CellAddr::new(0, 0)))
    );
    assert!(
        !area.cell_selection_for_test().rects().is_empty(),
        "actual CELL selection, not a body-only fixture"
    );
}
#[test]
fn grid_cell_mode_format_refuses_instead_of_mutating_the_parked_body() {
    openapp_widgets_testkit::on_main(|| {
        let (_, f) = seeded();
        let (mut h, m, handle, root) =
            super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
        grid_only(&mut h, &handle, root);
        let state = handle.edit_state();
        let version = m.revision();
        let before = m.borrow_untracked().full_text();
        let props = m.borrow_untracked().paragraph(0).props();
        let result = handle.apply_format(version, &f, DocFormatScope::Both);
        let actual = m.borrow_untracked().paragraph(0).props();
        assert!(matches!(result,Err(DocTransactionError::Rejected(DocFormatError::InvalidSelection))),"CELL has no active text story; parked body must not be formatted: result={result:?}, before={props:?}, actual={actual:?}");
        assert_eq!(actual, props);
        assert_eq!(m.revision(), version);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(m.borrow_untracked().full_text(), before);
    });
}
#[test]
fn grid_cell_mode_paste_refuses_instead_of_inserting_at_the_parked_body() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, m, handle, root) =
            super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
        grid_only(&mut h, &handle, root);
        let state = handle.edit_state();
        let version = m.revision();
        let before = m.borrow_untracked().full_text();
        let result = handle.paste_special(version, DocPaste::Plain("wrong body"));
        let actual = m.borrow_untracked().full_text();
        assert!(matches!(result,Err(DocTransactionError::Rejected(DocFormatError::InvalidSelection))),"CELL has no active text story; parked body must not receive paste: result={result:?}, before={before:?}, actual={actual:?}");
        assert_eq!(actual, before);
        assert_eq!(m.revision(), version);
        assert_eq!(handle.edit_state(), state);
    });
}

fn selected_atomic() -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    SharedRichDocModel,
    openapp_widgets::RichDocAreaHandle,
    DocFormat,
) {
    let (mut d, f) = seeded();
    d.push_rule();
    d.push_paragraph("parked body", RichStyle::plain());
    let m = SharedRichDocModel::new(d);
    let area = rich_doc_area_shared(m.clone());
    let handle = area.handle();
    let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
        width: 640.0,
        height: 360.0,
    })
    .install(openapp_widget::WidgetApp::new_once(move || {
        openapp_widget::WidgetApp::root(area)
    }));
    assert!(handle.select_block(handle.block_id_for_test(2)));
    h.tick_until_idle();
    assert_eq!(handle.selected_block(), Some(2));
    assert!(handle.edit_state().selection.anchor.is_none());
    assert_eq!(handle.caret().block, 3);
    (h, m, handle, f)
}
#[test]
fn selected_atomic_format_refuses_instead_of_formatting_the_parked_paragraph() {
    openapp_widgets_testkit::on_main(|| {
        let (_h, m, handle, f) = selected_atomic();
        let state = handle.edit_state();
        let version = m.revision();
        let props = m.borrow_untracked().paragraph(3).props();
        let result = handle.apply_format(version, &f, DocFormatScope::Both);
        let actual = m.borrow_untracked().paragraph(3).props();
        assert!(matches!(result,Err(DocTransactionError::Rejected(DocFormatError::InvalidSelection))),"selected whole atomic is not the parked paragraph: result={result:?}, before={props:?}, actual={actual:?}");
        assert_eq!(actual, props);
        assert_eq!(m.revision(), version);
        assert_eq!(handle.selected_block(), Some(2));
        assert_eq!(handle.edit_state(), state);
    });
}
#[test]
fn selected_atomic_paste_refuses_instead_of_inserting_in_the_parked_paragraph() {
    openapp_widgets_testkit::on_main(|| {
        let (_h, m, handle, _) = selected_atomic();
        let state = handle.edit_state();
        let version = m.revision();
        let before = m.borrow_untracked().full_text();
        let result = handle.paste_special(version, DocPaste::Plain("wrong paragraph"));
        let actual = m.borrow_untracked().full_text();
        assert!(matches!(result,Err(DocTransactionError::Rejected(DocFormatError::InvalidSelection))),"selected whole atomic is not the parked paragraph: result={result:?}, before={before:?}, actual={actual:?}");
        assert_eq!(actual, before);
        assert_eq!(m.revision(), version);
        assert_eq!(handle.selected_block(), Some(2));
        assert_eq!(handle.edit_state(), state);
    });
}

#[test]
fn native_pointer_gesture_refuses_commands_until_the_real_release() {
    openapp_widgets_testkit::on_main(|| {
        let (_, f) = seeded();
        let (mut h, m, handle, _) = super::rda_wave_a_story_session::mounted_cell_with_seed(
            Some(("cell", RichStyle::plain())),
            "",
        );
        let caret = handle.caret_rect_signal().peek().unwrap();
        let point = openapp_geo::Point::new(
            caret.origin.x + 0.5,
            caret.origin.y + caret.size.height * 0.5,
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.tick_until_idle();
        let state = handle.edit_state();
        let version = m.revision();
        assert!(matches!(
            handle.apply_format(version, &f, DocFormatScope::Both),
            Err(DocTransactionError::Rejected(DocFormatError::InputBusy))
        ));
        assert!(matches!(
            handle.paste_special(version, DocPaste::Plain("bad")),
            Err(DocTransactionError::Rejected(DocFormatError::InputBusy))
        ));
        assert_eq!(m.revision(), version);
        assert_eq!(handle.edit_state(), state);
        h.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
        h.tick_until_idle();
        assert!(
            handle
                .apply_format(version, &f, DocFormatScope::Paragraph)
                .unwrap()
                .changed
        );
    });
}
