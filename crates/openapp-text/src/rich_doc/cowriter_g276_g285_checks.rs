//! Original source, native graph, boundary, review and cascade controls.
use super::*;
use crate::{ShapedRunStyle, SharedRichDocModel, StyledSource};
use openapp_paint::{Shading, ShadingColor, ShadingDensity, ShadingPattern};
fn body(model: &RichDocModel, index: usize, byte: usize) -> DocAddress {
    DocAddress::Document {
        block: model.block(index).id(),
        pos: BytePos(byte),
        affinity: Affinity::Downstream,
    }
}
fn scalar_marker() -> StyledString {
    StyledString::from_source(
        StyledSource::try_new(
            "\u{fffc}\u{301}".into(),
            vec![
                (BytePos(0)..BytePos(3), RichStyle::plain().with_bold(true)),
                (
                    BytePos(3)..BytePos(5),
                    RichStyle::plain().with_underline(true),
                ),
            ],
            RichStyle::plain().with_italic(true),
            vec![],
        )
        .unwrap(),
    )
}
fn raw(text: &StyledString) -> Vec<(std::ops::Range<BytePos>, RichStyle)> {
    text.capture_source()
        .runs()
        .map(|(range, style)| (range, style.clone()))
        .collect()
}
#[test]
fn g276_stored_note_binding_preserves_raw_scalar_default_and_graph_in_body_and_cell() {
    for cell in [false, true] {
        let mut model = RichDocModel::new();
        let note = model
            .create_note(
                DocNoteKind::Footnote,
                vec![RegionParagraphContent::default()],
            )
            .unwrap();
        let text = scalar_marker();
        let runs = raw(&text);
        let defaults = text.capture_source().default_style().clone();
        let at = if cell {
            model.push_table(1, 1);
            let index = model
                .blocks()
                .position(|block| block.as_table().is_some())
                .unwrap();
            let content = StyledParagraphCell::default()
                .with_paras(vec![CellParagraph::default().with_text(text).unwrap()]);
            assert!(model.set_table_cell(index, CellAddr::new(0, 0), content));
            let table = model.block(index).as_table().unwrap();
            DocAddress::Cell {
                table: table.id(),
                row: table.row_id(0).unwrap(),
                col: table.col_id(0).unwrap(),
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            }
        } else {
            model
                .push_stored_paragraph(
                    text,
                    ParagraphProps::default(),
                    ParagraphFormatting::default(),
                )
                .unwrap();
            body(&model, 0, 0)
        };
        let mut mark = at;
        match &mut mark {
            DocAddress::Document { pos, .. }
            | DocAddress::Cell { pos, .. }
            | DocAddress::Region { pos, .. } => *pos = BytePos(3),
        }
        let bookmark = model.create_bookmark("combining", mark).unwrap();
        let id = model.bind_stored_note_reference(at, &note).unwrap();
        assert_eq!(model.note_reference(&note), Ok(at));
        assert_eq!(model.object_at_address(at).unwrap().0, id);
        let resolved = model.resolve_address(at).unwrap();
        let saved = match resolved {
            ResolvedDocAddress::Document { caret, .. } => {
                model.paragraph(caret.block).text().clone()
            }
            ResolvedDocAddress::Cell { caret, .. } => model
                .block(caret.block)
                .as_table()
                .unwrap()
                .cell_or_default(caret.row, caret.col)
                .paras[0]
                .text
                .clone(),
            _ => panic!("supported original source"),
        };
        assert_eq!(saved.as_str(), "\u{fffc}\u{301}");
        assert_eq!(raw(&saved), runs);
        assert_eq!(saved.capture_source().default_style(), &defaults);
        assert_eq!(model.anchor(bookmark), Some(AnchorState::Attached(mark)));
        let version = model.version();
        assert_eq!(model.bind_stored_note_reference(at, &note), Ok(id));
        assert_eq!(model.version(), version);
        assert!(model.bind_stored_note_reference(mark, &note).is_err());
        assert_eq!(model.version(), version);
        let mut foreign = RichDocModel::new();
        let other = foreign.create_note(DocNoteKind::Footnote, vec![]).unwrap();
        assert_eq!(
            model.bind_stored_note_reference(at, &other),
            Err(DocNoteError::ForeignSource)
        );
        assert_eq!(model.version(), version);
    }
}
#[test]
fn g277_native_start_boundary_keeps_original_paragraph_and_ordinary_targets_for_every_kind() {
    for kind in 0..5 {
        let mut model = RichDocModel::new();
        let text = scalar_marker();
        let runs = raw(&text);
        model
            .push_stored_paragraph(
                text,
                ParagraphProps::default().with_heading(Some(HeadingLevel::H2)),
                ParagraphFormatting::default(),
            )
            .unwrap();
        let original = model.block(0).id();
        let at = body(&model, 0, 0);
        let target = model.create_bookmark("original", at).unwrap();
        let kind = match kind {
            0 => DocBlockInsert::Rule,
            1 => DocBlockInsert::PageBreak,
            2 => DocBlockInsert::ColumnBreak,
            3 => DocBlockInsert::Table {
                rows: 2,
                columns: 2,
            },
            _ => DocBlockInsert::Embed(Rc::new(17_u32)),
        };
        let (inserted, after) = model
            .insert_block_selection(
                DocSelection::new(at),
                DocBlockPlacement::AtSelectionPreserveBoundary,
                kind,
            )
            .unwrap();
        assert_eq!(model.block_count(), 2);
        assert_eq!(model.block(0).id(), inserted);
        assert_eq!(model.block(1).id(), original);
        assert_eq!(raw(model.paragraph(1).text()), runs);
        assert_eq!(after.caret, at);
        assert_eq!(model.anchor(target), Some(AnchorState::Attached(at)));
        assert_eq!(model.paragraph(1).props().heading, Some(HeadingLevel::H2));
    }
}
#[test]
fn g277_explicit_before_section_side_and_legacy_split_remain_distinct() {
    for inside in [false, true] {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "original");
        let at = body(&model, 0, 0);
        let section = model
            .create_section(at, DocSectionProperties::default())
            .unwrap();
        let original = model.block(0).id();
        let (inserted, _) = model
            .insert_block_selection(
                DocSelection::new(at),
                if inside {
                    DocBlockPlacement::BeforeInSection(original)
                } else {
                    DocBlockPlacement::Before(original)
                },
                DocBlockInsert::Rule,
            )
            .unwrap();
        assert_eq!(model.sections()[0].id, section);
        let expected = if inside {
            DocAddress::Document {
                block: inserted,
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            }
        } else {
            at
        };
        assert_eq!(model.sections()[0].start, expected);
    }
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "original");
    let at = body(&model, 0, 0);
    model
        .insert_block_selection(
            DocSelection::new(at),
            DocBlockPlacement::AtSelection,
            DocBlockInsert::Rule,
        )
        .unwrap();
    assert_eq!(model.block_count(), 3);
    assert_eq!(model.paragraph(0).text().as_str(), "");
    assert_eq!(model.paragraph(2).text().as_str(), "original");
}
#[test]
fn g278_retained_review_formats_the_same_ordinary_object_in_every_source() {
    openapp_test_worker::on_main(|| {
        let mut model = RichDocModel::new();
        let at = body(&model, 0, 0);
        let (_, id) = model
            .insert_object_selection(DocSelection::new(at), Rc::new(29_u32))
            .unwrap();
        let end = body(&model, 0, 3);
        let selection = DocSelection {
            caret: end,
            anchor: Some(at),
        };
        let source = SharedRichDocModel::new(model);
        let mut preview = source.review_queue(source.revision()).unwrap();
        let first = preview
            .append_review(|draft| {
                Ok::<_, ()>(
                    draft
                        .edit_runs_in(
                            selection,
                            RunEdit::Color(Some(Color::rgb(10, 20, 30))),
                            DocCharacterScope::TextAndOrdinaryObjects,
                        )
                        .unwrap(),
                )
            })
            .unwrap()
            .value
            .id
            .unwrap();
        preview
            .append_review(|draft| {
                Ok::<_, ()>(
                    draft
                        .edit_runs_in(
                            selection,
                            RunEdit::FontSize(Some(31.)),
                            DocCharacterScope::TextAndOrdinaryObjects,
                        )
                        .unwrap(),
                )
            })
            .unwrap();
        let out = preview
            .format_characters_in(
                selection,
                RunEdit::absolute_flag(RunFormat::Underline, true),
                DocCharacterScope::TextAndOrdinaryObjects,
            )
            .unwrap();
        assert!(out.changed);
        assert!(!out.value.is_empty());
        assert_eq!(
            source.borrow_untracked().object_at_address(at).unwrap().0,
            id
        );
        assert!(
            source
                .borrow_untracked()
                .format_at(at)
                .unwrap()
                .style()
                .underline
        );
        preview.reject_review(&first).unwrap();
        let model = source.borrow_untracked();
        assert_eq!(model.object_at_address(at).unwrap().0, id);
        let style = model.format_at(at).unwrap().style().clone();
        assert!(style.underline);
        assert_eq!(style.color, None);
        assert_eq!(style.font_size, None);
    });
}
#[test]
fn g281_g282_shading_and_highlight_cascade_independently_and_keep_hidden_source() {
    let shade = Shading::new(
        ShadingPattern::Percent(ShadingDensity::new(35).unwrap()),
        ShadingColor::Automatic,
        ShadingColor::Color(Color::rgb(1, 2, 3)),
    );
    let base = RichStyle::plain().with_shading(Some(shade));
    let mut top = RichStyle::plain().with_highlight(Some(Color::rgb(8, 9, 10)));
    let effective = top.overlay_on(base.clone());
    assert_eq!(effective.shading, Some(shade));
    assert_eq!(effective.resolve().background, top.highlight);
    RunEdit::Highlight(None).apply(&mut top).unwrap();
    let effective = top.overlay_on(base.clone());
    assert_eq!(effective.resolve().background, None);
    assert_eq!(effective.resolve().shading, Some(shade));
    RunEdit::Shading(None).apply(&mut top).unwrap();
    assert_eq!(top.overlay_on(base.clone()).shading, None);
    RunEdit::Inherit(crate::RunStyleField::Shading)
        .apply(&mut top)
        .unwrap();
    assert_eq!(top.overlay_on(base).shading, Some(shade));
    assert!(crate::RunStyleFields::ALL.contains(crate::RunStyleField::Shading));
    let cell = DocCellProps::default()
        .with_fill(Some(Color::rgb(1, 1, 1)))
        .with_shading(Some(shade));
    assert_eq!(cell.fill, None);
    assert_eq!(cell.shading, Some(shade));
    assert!(cell.normalized().is_some());
    let mut invalid = cell;
    invalid.fill = Some(Color::rgb(2, 2, 2));
    assert!(invalid.normalized().is_none());
    let reset = cell.with_fill(Some(Color::rgb(4, 4, 4)));
    assert_eq!(reset.shading, None);
}
#[test]
fn g283_complete_range_reorder_keeps_ids_anchors_sections_and_noop_revisions() {
    let mut model = RichDocModel::new();
    for text in ["one", "two", "three", "four"] {
        model
            .push_stored_paragraph(
                StyledString::with_text(text, RichStyle::plain()),
                ParagraphProps::default(),
                ParagraphFormatting::default(),
            )
            .unwrap();
    }
    let first = body(&model, 0, 0);
    let second = body(&model, 1, 0);
    let last = body(&model, 3, 0);
    let bookmark = model.create_bookmark("two", second).unwrap();
    let section = model
        .create_section(second, DocSectionProperties::default())
        .unwrap();
    let original = model.blocks().map(DocBlock::id).collect::<Vec<_>>();
    assert!(model
        .reorder_blocks(first, second, last, DocBoundarySide::After)
        .unwrap());
    assert_eq!(
        model.blocks().map(DocBlock::id).collect::<Vec<_>>(),
        vec![original[2], original[3], original[0], original[1]]
    );
    assert_eq!(model.anchor(bookmark), Some(AnchorState::Attached(second)));
    assert_eq!(model.sections()[0].id, section);
    assert_eq!(model.sections()[0].start, second);
    let version = model.version();
    assert!(!model
        .reorder_blocks(first, second, last, DocBoundarySide::After)
        .unwrap());
    assert_eq!(model.version(), version);
    assert!(!model
        .reorder_blocks(first, second, first, DocBoundarySide::Before)
        .unwrap());
    assert_eq!(model.version(), version);
    let region = model
        .create_region(vec![
            RegionParagraphContent::default(),
            RegionParagraphContent::default(),
        ])
        .unwrap();
    let paragraphs = model.region(region).unwrap().paragraphs();
    let addresses = paragraphs
        .iter()
        .map(|p| DocAddress::Region {
            region,
            block: p.id(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
        .collect::<Vec<_>>();
    let version = model.version();
    assert!(model
        .reorder_blocks(first, second, addresses[0], DocBoundarySide::Before)
        .is_err());
    assert_eq!(model.version(), version);
    assert!(model
        .reorder_blocks(
            addresses[0],
            addresses[0],
            addresses[1],
            DocBoundarySide::After
        )
        .unwrap());
    assert_eq!(
        model.region(region).unwrap().paragraphs()[1].id(),
        match addresses[0] {
            DocAddress::Region { block, .. } => block,
            _ => unreachable!(),
        }
    );
}
#[test]
fn g285_saved_cr_lf_crlf_remain_one_original_paragraph_with_scalar_defaults() {
    for text in ["a\rb", "a\nb", "a\r\nb", "a\r\n\u{301}b"] {
        let mut model = RichDocModel::new();
        let defaults = RichStyle::plain().with_font_size(Some(27.));
        let source = StyledSource::try_new(
            text.into(),
            vec![(
                BytePos(0)..BytePos(text.len()),
                RichStyle::plain().with_bold(true),
            )],
            defaults.clone(),
            vec![],
        )
        .unwrap();
        let text = StyledString::from_source(source);
        let original = raw(&text);
        let version = model.version();
        assert!(model
            .push_stored_paragraph(
                text.clone(),
                ParagraphProps::default(),
                ParagraphFormatting::default()
            )
            .is_err());
        assert_eq!(model.version(), version);
        let id = model
            .push_stored_paragraph_with_breaks(
                text,
                ParagraphProps::default(),
                ParagraphFormatting::default(),
                DocStoredParagraphBreaks::Preserve,
            )
            .unwrap();
        assert_eq!(model.block_count(), 1);
        assert_eq!(model.block(0).id(), id);
        assert_eq!(raw(model.paragraph(0).text()), original);
        assert_eq!(
            model.paragraph(0).text().capture_source().default_style(),
            &defaults
        );
        let version = model.version();
        let invalid = StyledString::from_source(
            StyledSource::try_new(
                "x\n".into(),
                vec![(BytePos(0)..BytePos(2), RichStyle::plain())],
                RichStyle::plain().with_font_size(Some(f32::NAN)),
                vec![],
            )
            .unwrap(),
        );
        assert!(model
            .push_stored_paragraph_with_breaks(
                invalid,
                ParagraphProps::default(),
                ParagraphFormatting::default(),
                DocStoredParagraphBreaks::Preserve
            )
            .is_err());
        assert_eq!(model.version(), version);
    }
}

struct Metrics {
    measured: Rc<std::cell::Cell<usize>>,
    baselines: Rc<std::cell::RefCell<Vec<f32>>>,
}
impl crate::DocObjectRenderer for Metrics {
    fn measure(&self, _: &dyn Any, context: &crate::ObjectMeasureCtx) -> openapp_geo::Size {
        self.measured.set(self.measured.get() + 1);
        openapp_geo::Size {
            width: context.style.font_size,
            height: context.style.font_size,
        }
    }
    fn baseline_offset_styled(
        &self,
        _: &dyn Any,
        context: &crate::ObjectMeasureCtx,
    ) -> Option<f32> {
        self.baselines.borrow_mut().push(context.style.font_size);
        Some(context.style.font_size / 5.)
    }
    fn paint(
        &self,
        _: &dyn Any,
        _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
}
// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g280_native_measure_cache_and_old_preparation_keep_each_objects_accepted_style() {
    openapp_test_worker::on_main(|| {
        let mut model = RichDocModel::new();
        let mut text = StyledString::new();
        let payload: Rc<dyn Any> = Rc::new(37_u32);
        text.insert_object(BytePos(0), payload.clone());
        text.insert_object(BytePos(3), payload);
        model
            .push_stored_paragraph(text, Default::default(), Default::default())
            .unwrap();
        let first = DocSelection {
            caret: body(&model, 0, 3),
            anchor: Some(body(&model, 0, 0)),
        };
        let second = DocSelection {
            caret: body(&model, 0, 6),
            anchor: Some(body(&model, 0, 3)),
        };
        for (selection, size) in [(first, 18.), (second, 31.)] {
            model
                .edit_runs_in(
                    selection,
                    RunEdit::FontSize(Some(size)),
                    DocCharacterScope::TextAndOrdinaryObjects,
                )
                .unwrap();
        }
        let measured = Rc::new(std::cell::Cell::new(0));
        let baselines = Rc::new(std::cell::RefCell::new(Vec::new()));
        let renderer = Metrics {
            measured: measured.clone(),
            baselines: baselines.clone(),
        };
        let mut index = crate::DocLayoutIndex::new();
        let base = crate::TextStyle::plain(16., Color::rgb(0, 0, 0));
        index.relayout_with_renderers(&model, &base, 300., None, Some(&renderer));
        let frozen = index.entries()[0].clone();
        assert_eq!(measured.get(), 2);
        let native = frozen.shaped().unwrap();
        assert_eq!(
            native
                .object_paint_context(0)
                .unwrap()
                .measure
                .style
                .font_size,
            18.
        );
        assert_eq!(
            native
                .object_paint_context(1)
                .unwrap()
                .measure
                .style
                .font_size,
            31.
        );
        model
            .edit_runs_in(
                first,
                RunEdit::Color(Some(Color::rgb(10, 20, 30))),
                DocCharacterScope::TextAndOrdinaryObjects,
            )
            .unwrap();
        index.relayout_with_renderers(&model, &base, 300., None, Some(&renderer));
        assert_eq!(
            measured.get(),
            3,
            "the second source object reused its style-qualified measurement"
        );
        assert_eq!(
            index.entries()[0]
                .shaped()
                .unwrap()
                .object_paint_context(0)
                .unwrap()
                .measure
                .style
                .color,
            Color::rgb(10, 20, 30)
        );
        assert_eq!(
            frozen
                .shaped()
                .unwrap()
                .object_paint_context(0)
                .unwrap()
                .measure
                .style
                .color,
            base.color
        );
        assert_eq!(baselines.borrow().as_slice(), &[18., 31., 18., 31.]);
    });
}
// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g285_native_separator_layout_keeps_original_bytes_and_one_paragraph_identity() {
    openapp_test_worker::on_main(|| {
        for text in ["a\rb", "a\nb", "a\r\nb", "待\r导\tz", "待\r\n导\tz"] {
            let runs = text
                .char_indices()
                .enumerate()
                .map(|(index, (start, ch))| {
                    (
                        BytePos(start)..BytePos(start + ch.len_utf8()),
                        RichStyle::plain().with_bold(index % 2 == 0),
                    )
                })
                .collect();
            let stored = StyledString::from_source(
                StyledSource::try_new(text.into(), runs, RichStyle::plain(), vec![]).unwrap(),
            );
            let mut model = RichDocModel::new();
            let id = model
                .push_stored_paragraph_with_breaks(
                    stored,
                    Default::default(),
                    Default::default(),
                    DocStoredParagraphBreaks::Preserve,
                )
                .unwrap();
            let version = model.version();
            let mut index = crate::DocLayoutIndex::new();
            index.relayout(
                &model,
                &crate::TextStyle::plain(16., Color::rgb(0, 0, 0)),
                300.,
            );
            let shaped = index.entries()[0].shaped().unwrap();
            assert_eq!(
                shaped.line_count(),
                2,
                "{text:?} native hard-break behavior"
            );
            assert_eq!(shaped.text_byte_len(), text.len());
            assert_eq!(model.block_count(), 1);
            assert_eq!(model.block(0).id(), id);
            assert_eq!(model.paragraph(0).text().as_str(), text);
            assert_eq!(model.version(), version);
            let mut end = 0;
            for line in 0..shaped.line_count() {
                let range = shaped.line_range(line);
                assert_eq!(range.start, end);
                end = range.end;
            }
            assert_eq!(end, text.len());
        }
    });
}

// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g281_native_pattern_phase_continues_for_split_rows_empty_neighbors_and_merged_bands() {
    openapp_test_worker::on_main(|| {
        for merged in [false, true] {
            for spacing in [0.0, 5.0] {
                let mut model = RichDocModel::new();
                let table = model.push_table(if merged { 2 } else { 1 }, 2);
                let spacing_source = DocTableSpacing {
                    table: Some(spacing),
                    ..Default::default()
                };
                model.set_table_spacing(table, &spacing_source).unwrap();
                assert!(model.set_table_cell(
                    0,
                    CellAddr::new(0, 0),
                    StyledParagraphCell::with_text(
                        "long native source ".repeat(130),
                        RichStyle::plain()
                    )
                ));
                assert!(model.set_table_cell(
                    0,
                    CellAddr::new(0, 1),
                    StyledParagraphCell::with_text("short", RichStyle::plain())
                ));
                if merged {
                    assert!(model.merge_table_cells(0, openapp_model::CellRect::new(0, 0, 1, 0)));
                }
                let setup = PageSetup::default()
                    .with_page_width(300.)
                    .with_page_height(180.)
                    .with_margin_top(20.)
                    .with_margin_bottom(20.)
                    .with_margin_left(20.)
                    .with_margin_right(20.);
                assert!(model.set_page_setup(setup.clone()));
                let mut index = crate::DocLayoutIndex::new();
                let mut pages = crate::DocPageLayout::new();
                index
                    .prepare_pages(
                        &model,
                        &crate::TextStyle::plain(16., Color::rgb(0, 0, 0)),
                        &mut pages,
                        setup,
                        None,
                        None,
                    )
                    .unwrap();
                assert!(pages.pages().len() > 2);
                let mut rows = std::collections::HashMap::<usize, f32>::new();
                let mut spans = std::collections::HashMap::<CellAddr, f32>::new();
                let mut empty_continuations = 0;
                for page in pages.pages() {
                    for slice in &page.slices {
                        if let Some(pieces) = &slice.table_pieces {
                            for piece in pieces {
                                let expected = rows.entry(piece.row).or_default();
                                assert_eq!(piece.source_y, *expected);
                                *expected += piece.height;
                                for cell in &piece.cells {
                                    if !piece.first && cell.paragraphs.is_empty() {
                                        empty_continuations += 1;
                                    }
                                    if let Some(band) = cell.band {
                                        let expected = spans.entry(cell.cell).or_default();
                                        assert_eq!(band.source_y, *expected);
                                        *expected += band.height;
                                    }
                                }
                            }
                            let entry = page.prepared_layout(slice).unwrap_or_else(|| {
                                index
                                    .entries()
                                    .iter()
                                    .find(|entry| entry.id == slice.block)
                                    .unwrap()
                            });
                            for row in
                                crate::doc_page_layout::CellRowProjections::fragment(entry, slice)
                                    .unwrap()
                            {
                                for cell in row.cells() {
                                    let phase = cell.shading_origin();
                                    assert!(phase.x.is_finite() && phase.y.is_finite());
                                    assert_eq!(
                                        phase.x,
                                        cell.source.display_x() + cell.source.spacing.left
                                    );
                                    assert!(phase.y <= cell.row_top + cell.source.spacing.top);
                                    if cell.source_edges().0 {
                                        assert_eq!(phase, cell.slot().origin);
                                    }
                                }
                            }
                        }
                    }
                }
                assert!(
                    empty_continuations > 0,
                    "a completed peer must retain its continued background phase"
                );
                if merged {
                    assert!(!spans.is_empty());
                }
            }
        }
    });
}

// `source_projection` exists only with the `skia` feature.
#[cfg(feature = "skia")]
#[test]
fn g285_native_projection_accepts_only_exact_length_preserving_break_emission() {
    use crate::source_projection::{ProjectionBuilder, ProjectionError};
    let mut standalone = ProjectionBuilder::new("待\r导").unwrap();
    standalone.push_text("待\n导").unwrap();
    assert!(standalone.finish_against("待\n导").is_ok());
    let mut pair = ProjectionBuilder::new("a\r\nb").unwrap();
    pair.push_text("a\r").unwrap();
    pair.push_text("\nb").unwrap();
    assert!(pair.finish_against("a\r\nb").is_ok());
    let mut wrong = ProjectionBuilder::new("a\r\nb").unwrap();
    assert_eq!(
        wrong.push_text("a\n\nb"),
        Err(ProjectionError::SourceMismatch)
    );
    let mut changed = ProjectionBuilder::new("a\rb").unwrap();
    assert_eq!(
        changed.push_text("a\nx"),
        Err(ProjectionError::SourceMismatch)
    );
}
