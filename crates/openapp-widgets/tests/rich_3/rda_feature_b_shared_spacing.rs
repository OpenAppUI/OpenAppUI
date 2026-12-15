//! F4b carrier/shared-edit/Handle consumers only; placement behavior is a later gate.
#![forbid(unsafe_code)]
use super::rda_wave_a_story_session::{cell_text, mounted_cell_with_properties};
use openapp_geo::MemoEq;
use openapp_model::CellAddr;
use openapp_text::{
    Affinity, BytePos, CellCaret, DocAddress, DocCaret, DocParagraphEdit, DocSelection,
    DocTextEdit, ParagraphProps, ParagraphSpacing, ResolvedDocAddress, RichDocModel, RichStyle,
    SharedRichDocModel, StyledParagraphCell,
};
use openapp_widgets::rich_doc_area_shared;

fn spacing() -> ParagraphSpacing {
    ParagraphSpacing::default()
        .with_before(12.0)
        .with_after(18.0)
}
fn seed() -> RichDocModel {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "source");
    model.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(6),
        },
        1,
        1,
    );
    assert!(model.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("source", RichStyle::plain())
    ));
    model
}
fn address(model: &RichDocModel, cell: bool, byte: usize) -> DocAddress {
    let resolved = if cell {
        ResolvedDocAddress::Cell {
            caret: CellCaret::new(1, 0, 0, BytePos(byte)),
            affinity: Affinity::Downstream,
        }
    } else {
        ResolvedDocAddress::Document {
            caret: DocCaret {
                block: 0,
                pos: BytePos(byte),
            },
            affinity: Affinity::Downstream,
        }
    };
    model.address_of(resolved).unwrap()
}
fn point(caret: DocAddress) -> DocSelection {
    DocSelection::new(caret)
}
fn props(model: &RichDocModel, cell: bool) -> ParagraphProps {
    if cell {
        model
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras[0]
            .props
    } else {
        model.paragraph(0).props()
    }
}

#[test]
fn body_cell_normalization_and_owned_spacing_noop_ignore_unrelated_nan() {
    let mut model = seed();
    let initial = ParagraphProps::default().with_font_size(Some(f32::NAN));
    let version = model.version();
    model.set_paragraph_props(0, initial);
    assert_eq!(
        model.version(),
        version,
        "invalid body font size refuses without a write"
    );
    let mut cell = model.block(1).as_table().unwrap().cell_or_default(0, 0);
    cell.paras[0].props = initial;
    assert!(model.set_table_cell(1, CellAddr::new(0, 0), cell));
    for in_cell in [false, true] {
        let selection = point(address(&model, in_cell, 0));
        let invalid = ParagraphSpacing::default()
            .with_before(f32::NAN)
            .with_after(f32::NEG_INFINITY);
        let before = model.version();
        assert!(!model.edit_paragraphs(selection, DocParagraphEdit::Spacing(invalid)));
        assert_eq!(
            model.version(),
            before,
            "owned normalized zero is silent despite unrelated NaN"
        );
        assert!(model.edit_paragraphs(selection, DocParagraphEdit::Spacing(spacing())));
        assert_eq!(props(&model, in_cell).spacing, spacing());
        if in_cell {
            assert!(props(&model, in_cell).font_size.unwrap().is_nan());
        } else {
            assert_eq!(
                props(&model, in_cell).font_size,
                None,
                "body admission refuses malformed font size"
            );
        }
        let before = model.version();
        assert!(!model.edit_paragraphs(selection, DocParagraphEdit::Spacing(spacing())));
        assert_eq!(model.version(), before);
        assert!(model.edit_paragraphs(selection, DocParagraphEdit::Spacing(invalid)));
        assert_eq!(props(&model, in_cell).spacing, ParagraphSpacing::default());
    }
}

#[test]
fn imported_spacing_and_total_equality_cover_both_components_and_extremes() {
    let mut model = seed();
    model.set_paragraph_props(
        0,
        ParagraphProps::default().with_spacing(
            ParagraphSpacing::default()
                .with_before(f32::INFINITY)
                .with_after(-3.0),
        ),
    );
    assert_eq!(
        model.paragraph(0).props().spacing,
        ParagraphSpacing::default()
    );
    let raw = ParagraphSpacing::default()
        .with_before(f32::NAN)
        .with_after(-0.0);
    assert!(
        raw.memo_eq(&raw),
        "public floating carrier has reflexive total equality"
    );
    let zero = ParagraphSpacing::default();
    assert!(!zero.memo_eq(&zero.with_before(1.0)));
    assert!(!zero.memo_eq(&zero.with_after(1.0)));
    let changed = ParagraphProps::default().with_spacing(spacing());
    assert!(!changed.memo_eq(&ParagraphProps::default()));
    let extreme = ParagraphSpacing::default()
        .with_before(f32::MAX)
        .with_after(f32::MIN_POSITIVE);
    assert_eq!(
        extreme.normalized(),
        extreme,
        "storage preserves finite authored values; layout termination is separate"
    );
    assert_eq!(
        ParagraphSpacing::default()
            .with_before(-0.0)
            .with_after(f32::NEG_INFINITY)
            .normalized()
            .before
            .to_bits(),
        0.0_f32.to_bits()
    );
}

#[test]
fn cross_story_spacing_selection_refuses_without_mutation() {
    let mut model = seed();
    let before = model.version();
    let selection =
        DocSelection::new(address(&model, true, 0)).with_anchor(Some(address(&model, false, 0)));
    assert!(!model.edit_paragraphs(selection, DocParagraphEdit::Spacing(spacing())));
    assert_eq!(model.version(), before);
    assert_eq!(props(&model, false).spacing, ParagraphSpacing::default());
    assert_eq!(props(&model, true).spacing, ParagraphSpacing::default());
}

#[test]
fn split_merge_and_paste_preserve_each_storys_receiving_spacing() {
    for in_cell in [false, true] {
        let mut model = seed();
        let at = point(address(&model, in_cell, 2));
        assert!(model.edit_paragraphs(at, DocParagraphEdit::Spacing(spacing())));
        let after = model.edit_text(at, DocTextEdit::Split).unwrap();
        if in_cell {
            let cell = model.block(1).as_table().unwrap().cell_or_default(0, 0);
            assert_eq!(cell.paras.len(), 2);
            assert!(cell.paras.iter().all(|p| p.props.spacing == spacing()));
        } else {
            assert_eq!(model.paragraph(1).props().spacing, spacing());
        }
        let after = model.edit_text(after, DocTextEdit::DeleteBackward).unwrap();
        assert_eq!(props(&model, in_cell).spacing, spacing());
        let selection = DocSelection::new(address(&model, in_cell, 6))
            .with_anchor(Some(address(&model, in_cell, 0)));
        let slice = model.slice_selection(selection).unwrap();
        let target = point(address(&model, !in_cell, 0));
        let receiving = ParagraphSpacing::default()
            .with_before(7.0)
            .with_after(11.0);
        assert!(model.edit_paragraphs(target, DocParagraphEdit::Spacing(receiving)));
        model.paste_selection(target, &slice).unwrap();
        assert_eq!(props(&model, !in_cell).spacing, receiving);
        assert_eq!(props(&model, in_cell).spacing, spacing());
        assert!(model.resolve_address(after.caret).is_some());
    }
}

#[test]
fn immutable_body_handle_spacing_has_one_history_step_and_preserves_selection() {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "body");
    doc.push_paragraph("untouched", RichStyle::plain());
    let model = SharedRichDocModel::new(doc);
    let handle = rich_doc_area_shared(model.clone()).handle();
    handle.select(
        DocCaret::start()..DocCaret {
            block: 0,
            pos: BytePos(4),
        },
    );
    let state = handle.edit_state();
    let sibling = model.borrow_untracked().paragraph(1).version();
    handle.set_paragraph_spacing(spacing());
    assert_eq!(
        model.borrow_untracked().paragraph(0).props().spacing,
        spacing()
    );
    assert_eq!(
        model.borrow_untracked().paragraph(1).props().spacing,
        ParagraphSpacing::default()
    );
    assert_eq!(model.borrow_untracked().paragraph(1).version(), sibling);
    assert_eq!(handle.edit_state(), state);
    assert!(handle.undo());
    assert_eq!(
        model.borrow_untracked().paragraph(0).props().spacing,
        ParagraphSpacing::default()
    );
    assert_eq!(handle.edit_state(), state);
    assert!(!handle.undo());
    assert!(handle.redo());
    assert_eq!(
        model.borrow_untracked().paragraph(0).props().spacing,
        spacing()
    );
}

#[test]
fn mounted_cell_spacing_batch_uses_one_history_entry_and_preserves_body() {
    let (mut h, model, handle, _) =
        mounted_cell_with_properties(None, "left\nright", ParagraphProps::default());
    handle.select_all();
    h.tick_until_idle();
    let state = handle.edit_state();
    let active = handle.active_cell();
    let body = model.borrow_untracked().paragraph(0).props();
    handle.set_paragraph_spacing(spacing());
    h.tick_until_idle();
    let read = || {
        model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras
    };
    assert_eq!(read().len(), 2);
    assert!(read().iter().all(|p| p.props.spacing == spacing()));
    assert_eq!(cell_text(&model), "left\nright");
    assert_eq!(handle.active_cell(), active);
    assert_eq!(handle.edit_state(), state);
    assert_eq!(model.borrow_untracked().paragraph(0).props(), body);
    assert!(handle.undo());
    h.tick_until_idle();
    assert!(read()
        .iter()
        .all(|p| p.props.spacing == ParagraphSpacing::default()));
    assert_eq!(handle.active_cell(), active);
    assert_eq!(handle.edit_state(), state);
    assert!(handle.redo());
    h.tick_until_idle();
    assert!(read().iter().all(|p| p.props.spacing == spacing()));
}

#[test]
fn mounted_cell_spacing_noop_with_nan_keeps_redo_and_parked_body() {
    let props = ParagraphProps::default().with_font_size(Some(f32::NAN));
    let (_h, model, handle, _) =
        mounted_cell_with_properties(Some(("cell", RichStyle::plain())), "", props);
    handle.select_all();
    let state = handle.edit_state();
    let active = handle.active_cell();
    let requested = ParagraphSpacing::default()
        .with_before(f32::NAN)
        .with_after(18.0);
    let expected = ParagraphSpacing::default()
        .with_before(0.0)
        .with_after(18.0);
    handle.set_paragraph_spacing(requested);
    let read = || {
        model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras[0]
            .props
    };
    assert_eq!(read().spacing, expected);
    assert!(read().font_size.unwrap().is_nan());
    let revision = model.revision();
    handle.set_paragraph_spacing(requested);
    assert_eq!(model.revision(), revision);
    assert_eq!(handle.edit_state(), state);
    assert_eq!(handle.active_cell(), active);
    assert!(handle.undo());
    assert_eq!(read().spacing, ParagraphSpacing::default());
    assert!(
        !handle.undo(),
        "a normalized no-op adds no extra history entry"
    );
    handle.set_paragraph_spacing(ParagraphSpacing::default());
    assert!(handle.redo(), "the no-op preserves existing Redo");
    assert_eq!(read().spacing, expected);
    assert!(read().font_size.unwrap().is_nan());
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
}

#[test]
fn normalized_zero_spacing_keeps_actual_native_frame_and_revision() {
    let (mut h, model, handle, _) = mounted_cell_with_properties(
        Some(("cell", RichStyle::plain())),
        "",
        ParagraphProps::default(),
    );
    assert!(handle.active_cell().is_some());
    assert!(handle.caret_rect_signal().peek().is_some());
    let revision = model.revision();
    let before = h.framebuffer_rgba();
    assert_eq!(before.len(), 640 * 360 * 4);
    let dump = |h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
                label: &str| {
        if let Some(root) = std::env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            let dir = std::path::PathBuf::from(root).join(format!("f4b-zero-spacing-{label}"));
            std::fs::create_dir_all(&dir).unwrap();
            openapp_widgets_testkit::dump::dump_with_traces(h, &dir, None).expect("evidence dump");
        }
    };
    dump(&mut h, "before");
    handle.set_paragraph_spacing(ParagraphSpacing::default());
    handle.set_paragraph_spacing(
        ParagraphSpacing::default()
            .with_before(f32::NAN)
            .with_after(-3.0),
    );
    h.tick_until_idle();
    assert_eq!(model.revision(), revision);
    assert_eq!(
        h.framebuffer_rgba(),
        before,
        "zero/default API adapter leaves actual native pixels unchanged"
    );
    assert_eq!(cell_text(&model), "cell");
    assert!(!handle.undo());
    dump(&mut h, "after");
}
