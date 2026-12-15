//! Native accepted-plan relative references; same source and geometry owners.
use super::*;
use crate::{
    Affinity, AnchorGravity, BytePos, DocCaret, DocPageReferenceDisplay as Display, DocSelection,
    PageRegionBinding, PageRegionRole, RegionParagraphContent, ResolvedDocAddress, RichStyle,
};
fn body(m: &RichDocModel, block: usize, pos: usize) -> DocAddress {
    m.address_of(ResolvedDocAddress::Document {
        caret: DocCaret {
            block,
            pos: BytePos(pos),
        },
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn cell(m: &RichDocModel, block: usize, row: u32, col: u32, pos: usize) -> DocAddress {
    m.address_of(ResolvedDocAddress::Cell {
        caret: crate::CellCaret {
            block,
            row,
            col,
            pos: BytePos(pos),
        },
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn add(
    m: &mut RichDocModel,
    address: DocAddress,
    target: crate::AnchorId,
    format: Option<crate::NumberStyle>,
) {
    m.insert_page_reference_selection(
        DocSelection {
            caret: address,
            anchor: None,
        },
        target,
        Display::Relative,
        format,
    )
    .unwrap();
}
fn prepare(
    m: &RichDocModel,
    index: &mut crate::DocLayoutIndex,
    pages: &mut crate::DocPageLayout,
) -> PreparedDocFields {
    let base = crate::TextStyle::plain(16.0, openapp_paint::Color::rgb(0, 0, 0));
    assert_eq!(
        index.prepare_pages(m, &base, pages, m.page_setup(), None, None),
        Ok(true)
    );
    pages.prepared_fields(0..pages.pages().len()).unwrap()
}
fn get(
    m: &RichDocModel,
    f: &PreparedDocFields,
    at: DocAddress,
    occurrence: DocFieldOccurrence,
) -> PreparedDocField {
    let (id, payload) = m.object_at_address(at).unwrap();
    f.original_field_at(at, id, &payload, occurrence).unwrap()
}
#[test]
fn cowriter_relative_same_page_reading_order_tie_and_cross_page_printed_format() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "target");
    m.push_paragraph("", RichStyle::plain());
    let at = body(&m, 0, 0);
    let target = m.create_anchor(at, AnchorGravity::After).unwrap();
    add(&mut m, at, target, None);
    let after = body(&m, 1, 0);
    add(&mut m, after, target, None);
    let mut index = crate::DocLayoutIndex::new();
    let mut pages = crate::DocPageLayout::new();
    let f = prepare(&m, &mut index, &mut pages);
    let occurrence = DocFieldOccurrence {
        page: 0,
        region_role: None,
        column: Some(0),
    };
    assert_eq!(
        get(&m, &f, at, occurrence).value(),
        DocFieldValue::Relative(DocRelativePageValue::Below)
    );
    assert_eq!(get(&m, &f, after, occurrence).label(), "above");
    // Exact source coincidence has a deterministic above policy.
    let mut t = RichDocModel::new();
    let at = body(&t, 0, 0);
    let target = t.create_anchor(at, AnchorGravity::Before).unwrap();
    add(&mut t, at, target, None);
    let f = prepare(&t, &mut index, &mut pages);
    assert_eq!(get(&t, &f, at, occurrence).label(), "above");
    t.push_page_break();
    let block = t.block_count();
    t.push_paragraph("", RichStyle::plain());
    let at = body(&t, block, 0);
    add(&mut t, at, target, Some(crate::NumberStyle::UpperRoman));
    let f = prepare(&t, &mut index, &mut pages);
    let occurrence = DocFieldOccurrence {
        page: 1,
        ..occurrence
    };
    assert_eq!(get(&t, &f, at, occurrence).label(), "on page I");
}
#[test]
fn cowriter_relative_shared_region_roles_and_exact_clipboard_labels() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "target");
    let target = m
        .create_anchor(body(&m, 0, 0), AnchorGravity::Before)
        .unwrap();
    let region = m
        .create_region(vec![RegionParagraphContent::default()])
        .unwrap();
    for role in [PageRegionRole::Header, PageRegionRole::Footer] {
        m.set_page_region(
            role,
            Some(PageRegionBinding {
                region,
                settings: Default::default(),
            }),
        )
        .unwrap();
    }
    let at = m
        .address_of(ResolvedDocAddress::Region {
            region,
            paragraph: 0,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    add(&mut m, at, target, None);
    let mut index = crate::DocLayoutIndex::new();
    let mut pages = crate::DocPageLayout::new();
    let f = prepare(&m, &mut index, &mut pages);
    for (role, label) in [
        (PageRegionRole::Header, "below"),
        (PageRegionRole::Footer, "above"),
    ] {
        let occurrence = DocFieldOccurrence {
            page: 0,
            region_role: Some(role),
            column: None,
        };
        assert_eq!(get(&m, &f, at, occurrence).label(), label);
        let end = m
            .address_of(ResolvedDocAddress::Region {
                region,
                paragraph: 0,
                pos: BytePos(3),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let copied = m
            .slice_selection_with_fields_at(
                DocSelection {
                    caret: end,
                    anchor: Some(at),
                },
                Some(&f),
                Some(occurrence),
            )
            .unwrap();
        assert_eq!(
            copied
                .transfer(|_| panic!("native fields bypass application metadata"))
                .plain,
            label
        );
    }
    let (id, payload) = m.object_at_address(at).unwrap();
    assert!(
        f.original_field(at, id, &payload, 0).is_none(),
        "page-only ambiguity must refuse a wrong relative label"
    );
}
#[test]
fn cowriter_relative_repeated_header_distinguishes_two_columns_on_one_page() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "body");
    m.push_table(8, 1);
    let table = 1;
    assert!(m.set_table_header_rows(table, 1));
    for row in 0..8 {
        assert!(m.set_table_cell(
            table,
            openapp_model::CellAddr::new(row, 0),
            crate::StyledParagraphCell::with_text_and_breaks(
                if row == 1 { "target" } else { "row" },
                RichStyle::plain(),
                crate::DocStoredParagraphBreaks::Preserve
            )
        ));
        assert!(m.resize_row(table, row, 40.0));
    }
    let target = m
        .create_anchor(cell(&m, table, 1, 0, 0), AnchorGravity::Before)
        .unwrap();
    let at = cell(&m, table, 0, 0, 0);
    add(&mut m, at, target, None);
    assert!(m.set_page_setup(
        (crate::PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(500.0)
            .with_page_height(260.0)
            .with_margin_top(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_margin_right(20.0)
            .with_column_count(2)
            .with_column_gap(20.0)
    ));
    let mut index = crate::DocLayoutIndex::new();
    let mut pages = crate::DocPageLayout::new();
    let f = prepare(&m, &mut index, &mut pages);
    let slices: Vec<_> = pages.pages()[0]
        .slices
        .iter()
        .filter(|s| s.block == m.block(table).id())
        .collect();
    assert!(
        slices
            .iter()
            .any(|s| s.column == 1 && s.repeated_table_rows.is_some()),
        "fixture must actually repeat an original header in column one of page zero"
    );
    assert_eq!(
        get(
            &m,
            &f,
            at,
            DocFieldOccurrence {
                page: 0,
                region_role: None,
                column: Some(0)
            }
        )
        .label(),
        "below"
    );
    assert_eq!(
        get(
            &m,
            &f,
            at,
            DocFieldOccurrence {
                page: 0,
                region_role: None,
                column: Some(1)
            }
        )
        .label(),
        "above"
    );
}
#[test]
fn cowriter_relative_locale_is_frozen_and_mode_survives_target_graph_and_rich_copy() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "target");
    m.push_paragraph("", RichStyle::plain());
    let target = m
        .create_anchor(body(&m, 0, 0), AnchorGravity::Before)
        .unwrap();
    let at = body(&m, 1, 0);
    add(&mut m, at, target, None);
    let mut index = crate::DocLayoutIndex::new();
    let mut pages = crate::DocPageLayout::new();
    let old = prepare(&m, &mut index, &mut pages);
    let occurrence = DocFieldOccurrence {
        page: 0,
        region_role: None,
        column: Some(0),
    };
    index.set_field_labels(
        DocFieldLabels::new("oberhalb", "unterhalb", "auf Seite {page}").unwrap(),
    );
    let fresh = prepare(&m, &mut index, &mut pages);
    assert_eq!(get(&m, &fresh, at, occurrence).label(), "oberhalb");
    assert_eq!(get(&m, &old, at, occurrence).label(), "above");
    assert_ne!(
        old.resolved_text_fingerprint(),
        fresh.resolved_text_fingerprint()
    );
    let graph = m.target_graph();
    m.restore_target_graph(&graph).unwrap();
    assert_eq!(m.field_reference_display(at), Some(Display::Relative));
    let end = body(&m, 1, 3);
    let clip = m
        .slice_selection(DocSelection {
            caret: end,
            anchor: Some(at),
        })
        .unwrap();
    let mut other = RichDocModel::new();
    let where_at = body(&other, 0, 0);
    other
        .paste_selection(
            DocSelection {
                caret: where_at,
                anchor: None,
            },
            &clip,
        )
        .unwrap();
    assert_eq!(
        other.field_reference_display(where_at),
        Some(Display::Relative)
    );
    assert!(DocFieldLabels::new("bad\nlabel", "below", "page {page}").is_none());
    assert!(DocFieldLabels::new("above", "below", "page").is_none());
}

#[test]
fn cowriter_relative_merged_cell_uses_native_line_y_instead_of_cell_ordinals() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "body");
    m.push_table(2, 2);
    let table = 1;
    assert!(m.merge_table_cells(table, openapp_model::CellRect::new(0, 0, 1, 0)));
    let long = "first\nsecond\nthird\nfourth\n";
    let mut original = crate::StyledParagraphCell::with_text_and_breaks(
        long,
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    original.paras.push(crate::CellParagraph::default());
    assert!(m.set_table_cell(table, openapp_model::CellAddr::new(0, 0), original));
    assert!(m.set_table_cell(
        table,
        openapp_model::CellAddr::new(0, 1),
        crate::StyledParagraphCell::with_text_and_breaks(
            "target",
            RichStyle::plain(),
            crate::DocStoredParagraphBreaks::Preserve
        )
    ));
    let target = m
        .create_anchor(cell(&m, table, 0, 1, 0), AnchorGravity::Before)
        .unwrap();
    let at = cell(&m, table, 0, 0, long.len() + 1);
    add(&mut m, at, target, None);
    let mut index = crate::DocLayoutIndex::new();
    let mut pages = crate::DocPageLayout::new();
    let f = prepare(&m, &mut index, &mut pages);
    let placements = actual_source_placements(&m, &index, &pages, at).unwrap();
    let target_at = m.reference_target(target).unwrap();
    let targets = actual_source_placements(&m, &index, &pages, target_at).unwrap();
    assert!(
        placements[0].y > targets[0].y,
        "fixture needs a later native paragraph in the earlier original cell"
    );
    assert_eq!(get(&m, &f, at, placements[0].occurrence).label(), "above");
}

#[test]
fn cowriter_optional_hyphen_uses_one_native_shape_contract_in_all_text_stories() {
    use crate::{
        PageRegionBinding, PageRegionRole, ParagraphProps, RegionParagraphContent, StyledString,
        StyledTextModel,
    };
    for mixed in [false, true] {
        let mut text = StyledString::with_text("co\u{ad}operate", RichStyle::plain());
        if mixed {
            text.set_style(
                BytePos(0)..BytePos(4),
                RichStyle {
                    underline: true,
                    ..RichStyle::plain()
                },
            );
        }
        let mut m = RichDocModel::new();
        m.push_stored_paragraph(text.clone(), ParagraphProps::default(), Default::default())
            .unwrap();
        m.push_table(1, 1);
        assert!(m.set_table_cell(
            1,
            openapp_model::CellAddr::new(0, 0),
            crate::StyledParagraphCell {
                paras: vec![crate::CellParagraph {
                    text: text.clone(),
                    ..Default::default()
                }],
                ..Default::default()
            }
        ));
        let region = m
            .create_region(vec![RegionParagraphContent {
                text,
                ..Default::default()
            }])
            .unwrap();
        m.set_page_region(
            PageRegionRole::Header,
            Some(PageRegionBinding {
                region,
                settings: Default::default(),
            }),
        )
        .unwrap();
        assert!(m.set_page_setup(
            (crate::PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(112.0)
                .with_page_height(500.0)
                .with_margin_top(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
                .with_column_count(1)
                .with_column_gap(0.0)
        ));
        let mut style = crate::TextStyle::plain(16.0, openapp_paint::Color::rgb(0, 0, 0));
        style.font_family = "Arial".into();
        let mut index = crate::DocLayoutIndex::new();
        let mut pages = crate::DocPageLayout::new();
        assert_eq!(
            index.prepare_pages(&m, &style, &mut pages, m.page_setup(), None, None),
            Ok(true)
        );
        let body = index.entries()[0].shaped().unwrap();
        let crate::BlockLayoutKind::Table(rows) = &index.entries()[1].kind else {
            panic!("original table")
        };
        let cell = &rows[0].cells[0].paras[0].shaped;
        let (_, _, entries) = pages.pages()[0]
            .region_layout(PageRegionRole::Header)
            .unwrap();
        let region = entries[0].shaped().unwrap();
        for shaped in [body.as_ref(), cell, region.as_ref()] {
            assert_eq!(
                (0..shaped.line_count())
                    .map(|line| shaped.line_range(line))
                    .collect::<Vec<_>>(),
                [0..4, 4..11],
                "mixed={mixed}"
            );
            assert!(
                shaped
                    .selection_rects(2..4)
                    .iter()
                    .any(|rect| rect.size.width > 1.0),
                "all stories consume visible native discretionary ink/source box"
            );
        }
        let at = body_address(&m, 0, 0);
        let end = body_address(&m, 0, 11);
        let copy = m
            .slice_selection(DocSelection {
                caret: end,
                anchor: Some(at),
            })
            .unwrap();
        assert_eq!(copy.text(), "co\u{ad}operate");
        let before = m.clone();
        m.edit_text(
            DocSelection {
                caret: end,
                anchor: Some(at),
            },
            crate::DocTextEdit::Insert(""),
        )
        .unwrap();
        m.restore(&before);
        assert_eq!(m.paragraph(0).text().as_str(), "co\u{ad}operate");
    }
}
fn body_address(m: &RichDocModel, block: usize, pos: usize) -> DocAddress {
    body(m, block, pos)
}

#[test]
fn cowriter_relative_native_targets_move_delete_and_restore_through_the_same_source_owner() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "target");
    m.push_paragraph("", RichStyle::plain());
    let target = m
        .create_anchor(body(&m, 0, 0), AnchorGravity::Before)
        .unwrap();
    let at = body(&m, 1, 0);
    add(&mut m, at, target, None);
    let mut index = crate::DocLayoutIndex::new();
    let mut pages = crate::DocPageLayout::new();
    let occurrence = DocFieldOccurrence {
        page: 0,
        region_role: None,
        column: Some(0),
    };
    let f = prepare(&m, &mut index, &mut pages);
    assert_eq!(get(&m, &f, at, occurrence).label(), "above");
    assert!(m.move_block(0, 1));
    let f = prepare(&m, &mut index, &mut pages);
    assert_eq!(get(&m, &f, at, occurrence).label(), "below");
    let before = m.clone();
    assert!(m.remove_anchor(target));
    let f = prepare(&m, &mut index, &mut pages);
    assert_eq!(
        get(&m, &f, at, occurrence).value(),
        DocFieldValue::Unresolved(DocFieldUnresolvedReason::Missing)
    );
    m.restore(&before);
    let f = prepare(&m, &mut index, &mut pages);
    assert_eq!(get(&m, &f, at, occurrence).label(), "below");
}
#[test]
fn cowriter_relative_cross_page_uses_the_native_source_bound_counter_restart() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "reference ");
    m.push_page_break();
    let block = m.block_count();
    let target_block = m.push_paragraph("target", RichStyle::plain());
    let target = m
        .create_anchor(body(&m, block, 0), AnchorGravity::Before)
        .unwrap();
    let at = body(&m, 0, 0);
    add(&mut m, at, target, None);
    assert!(m
        .set_page_numbering(crate::DocPageNumbering {
            initial: Default::default(),
            restarts: vec![crate::DocPageNumberRestart {
                block: target_block,
                counter: crate::DocPageCounter {
                    start: 4,
                    style: crate::NumberStyle::LowerRoman
                }
            }]
        })
        .unwrap());
    let mut index = crate::DocLayoutIndex::new();
    let mut pages = crate::DocPageLayout::new();
    let f = prepare(&m, &mut index, &mut pages);
    assert_eq!(
        get(
            &m,
            &f,
            at,
            DocFieldOccurrence {
                page: 0,
                region_role: None,
                column: Some(0)
            }
        )
        .label(),
        "on page iv"
    );
}
#[test]
fn cowriter_relative_split_cell_caption_uses_its_real_field_placement_when_active_piece_omits_it() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "body");
    m.push_table(1, 1);
    let text = "line\n".repeat(40);
    assert!(m.set_table_cell(
        1,
        openapp_model::CellAddr::new(0, 0),
        crate::StyledParagraphCell::with_text_and_breaks(
            &text,
            RichStyle::plain(),
            crate::DocStoredParagraphBreaks::Preserve
        )
    ));
    let at = cell(&m, 1, 0, 0, text.len());
    let (after, _) = m
        .insert_field_selection(
            DocSelection {
                caret: at,
                anchor: None,
            },
            crate::DocFieldKind::PageNumber,
        )
        .unwrap();
    assert!(m.set_page_setup(
        (crate::PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(180.0)
            .with_margin_top(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_margin_right(20.0)
            .with_column_count(1)
            .with_column_gap(0.0)
    ));
    let mut index = crate::DocLayoutIndex::new();
    let mut pages = crate::DocPageLayout::new();
    let fields = prepare(&m, &mut index, &mut pages);
    let placements = actual_source_placements(&m, &index, &pages, at).unwrap();
    assert_eq!(placements.len(), 1);
    assert!(
        placements[0].occurrence.page > 0,
        "the original field must actually be in a later source-disjoint continuation"
    );
    let expected = get(&m, &fields, at, placements[0].occurrence)
        .label()
        .to_owned();
    let clip = m
        .slice_selection_with_fields_at(
            DocSelection {
                caret: after.caret,
                anchor: Some(at),
            },
            Some(&fields),
            Some(DocFieldOccurrence {
                page: 0,
                region_role: None,
                column: Some(0),
            }),
        )
        .unwrap();
    assert_eq!(clip.transfer(|_|panic!("native field metadata only")).plain,expected,"logical cell copy retains the actual original field caption even when another piece is active");
}

fn g225_numbered_section(
    m: &mut RichDocModel,
    block: usize,
    start: crate::DocSectionCounterStart,
    style: crate::NumberStyle,
    kind: crate::DocSectionBreak,
) -> crate::DocSectionId {
    m.create_section(
        body(m, block, 0),
        crate::DocSectionProperties {
            page_setup: m.page_setup(),
            break_kind: kind,
            page_numbering: Some(crate::DocSectionNumbering { start, style }),
            ..Default::default()
        },
    )
    .unwrap()
}
fn g225_region_fields(m: &mut RichDocModel) -> crate::RegionId {
    let mut text = crate::StyledString::with_text("PAGE / TOTAL ", RichStyle::plain());
    text.insert_object(
        BytePos(text.as_str().len()),
        RichDocModel::stored_total_pages_payload(
            crate::DocFieldNumberFormat::OccurrencePrintedStyle,
        ),
    );
    text.insert_object(
        BytePos(0),
        RichDocModel::stored_field_payload(crate::DocFieldKind::PageNumber, None).unwrap(),
    );
    let id = m
        .create_region(vec![RegionParagraphContent {
            text,
            ..Default::default()
        }])
        .unwrap();
    m.set_page_region(
        PageRegionRole::Footer,
        Some(PageRegionBinding {
            region: id,
            settings: crate::PageRegionSettings {
                edge_distance: 8.0,
                body_gap: 4.0,
                ..Default::default()
            },
        }),
    )
    .unwrap();
    id
}
#[test]
fn g225_g227_dynamic_section_continue_changes_format_and_keeps_shared_total_occurrences() {
    use crate::{DocSectionBreak as Break, DocSectionCounterStart as Start, NumberStyle as Style};
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "front");
    m.push_paragraph("chapter", RichStyle::plain());
    g225_numbered_section(
        &mut m,
        0,
        Start::Restart(4),
        Style::LowerRoman,
        Break::NextPage,
    );
    let id = g225_numbered_section(&mut m, 1, Start::Continue, Style::Decimal, Break::NextPage);
    let region = g225_region_fields(&mut m);
    let mut index = crate::DocLayoutIndex::new();
    let mut pages = crate::DocPageLayout::new();
    let fields = prepare(&m, &mut index, &mut pages);
    assert_eq!(pages.pages().len(), 2);
    let at = m
        .address_of(ResolvedDocAddress::Region {
            region,
            paragraph: 0,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    for (page, label) in ["iv", "5"].iter().enumerate() {
        assert_eq!(
            get(
                &m,
                &fields,
                at,
                DocFieldOccurrence {
                    page,
                    region_role: Some(PageRegionRole::Footer),
                    column: None
                }
            )
            .label(),
            *label
        );
    }
    let total = m.region(region).unwrap().paragraphs()[0]
        .text()
        .objects()
        .last()
        .unwrap()
        .1;
    let total = m
        .address_of(ResolvedDocAddress::Region {
            region,
            paragraph: 0,
            pos: total,
            affinity: Affinity::Downstream,
        })
        .unwrap();
    for (page, label) in ["ii", "2"].iter().enumerate() {
        assert_eq!(
            get(
                &m,
                &fields,
                total,
                DocFieldOccurrence {
                    page,
                    region_role: Some(PageRegionRole::Footer),
                    column: None
                }
            )
            .label(),
            *label
        );
    }
    // Same source boundary follows new physical front matter; Continue is not
    // replaced by a guessed imported numeric restart.
    let at = body(&m, 0, 0);
    m.edit_text(
        DocSelection {
            caret: at,
            anchor: None,
        },
        crate::DocTextEdit::Insert("front\n".repeat(150).as_str()),
    )
    .unwrap();
    prepare(&m, &mut index, &mut pages);
    let chapter = m
        .sections()
        .into_iter()
        .find(|source| source.id == id)
        .unwrap();
    let placement = actual_source_placements(&m, &index, &pages, chapter.start)
        .unwrap()
        .into_iter()
        .min_by(|a, b| a.compare(b))
        .unwrap();
    let page = placement.occurrence.page;
    assert!(page > 1);
    assert_eq!(
        m.section_printed_page_value(page, None, placement.section, |address| {
            actual_source_placements(&m, &index, &pages, address)?
                .iter()
                .map(|p| p.occurrence.page)
                .min()
        })
        .label(),
        (4 + page).to_string()
    );
}
#[test]
fn g226_zero_and_overflow_keep_physical_pages_nonzero_and_original_total_default() {
    use crate::{DocSectionBreak as Break, DocSectionCounterStart as Start, NumberStyle as Style};
    for style in [Style::Decimal, Style::LowerRoman, Style::UpperAlpha] {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), " ");
        m.push_page_break();
        m.push_paragraph("next", RichStyle::plain());
        let id = g225_numbered_section(&mut m, 0, Start::Restart(0), style, Break::NextPage);
        let at = body(&m, 0, 0);
        m.insert_field_selection(
            DocSelection {
                caret: at,
                anchor: None,
            },
            crate::DocFieldKind::PageNumber,
        )
        .unwrap();
        let total = body(&m, 0, 3);
        m.insert_field_selection(
            DocSelection {
                caret: total,
                anchor: None,
            },
            crate::DocFieldKind::TotalPages,
        )
        .unwrap();
        let target = m.create_anchor(at, AnchorGravity::Before).unwrap();
        let relative = body(&m, 2, 0);
        add(&mut m, relative, target, None);

        let mut index = crate::DocLayoutIndex::new();
        let mut pages = crate::DocPageLayout::new();
        let f = prepare(&m, &mut index, &mut pages);
        let occurrence = DocFieldOccurrence {
            page: 0,
            region_role: None,
            column: Some(0),
        };
        assert_eq!(get(&m, &f, at, occurrence).label(), "0");
        assert_eq!(get(&m, &f, total, occurrence).label(), "2");
        assert_eq!(pages.pages().len(), 2);
        assert_eq!(
            get(
                &m,
                &f,
                relative,
                DocFieldOccurrence {
                    page: 1,
                    region_role: None,
                    column: Some(0)
                }
            )
            .value(),
            DocFieldValue::Relative(DocRelativePageValue::OnPage { number: 0, style })
        );
        let mut props = m.sections()[0].properties.clone();
        props.page_numbering = Some(crate::DocSectionNumbering {
            start: Start::Restart(u32::MAX),
            style,
        });
        m.set_section_properties(&id, props).unwrap();
        let f = prepare(&m, &mut index, &mut pages);
        assert_eq!(
            get(&m, &f, at, occurrence).value(),
            DocFieldValue::PrintedPage {
                number: u32::MAX,
                style
            }
        );
        let second = body(&m, 2, 0);
        let place = actual_source_placements(&m, &index, &pages, second).unwrap()[0].clone();
        assert_eq!(
            m.section_printed_page_value(1, None, place.section, |address| {
                actual_source_placements(&m, &index, &pages, address)?
                    .iter()
                    .map(|p| p.occurrence.page)
                    .min()
            }),
            DocFieldValue::ContextUnavailable
        );
    }
}
#[test]
fn g228_continuous_restart_does_not_relabel_earlier_body_reference_or_footer() {
    use crate::{DocSectionBreak as Break, DocSectionCounterStart as Start, NumberStyle as Style};
    for kind in [Break::Continuous, Break::NextColumn] {
        let mut m = RichDocModel::new();
        if kind == Break::NextColumn {
            let mut setup = m.page_setup();
            setup.column_count = 2;
            setup.column_gap = 20.0;
            assert!(m.set_page_setup(setup));
        }
        m.insert_text(DocCaret::start(), "earlier target ");
        m.push_paragraph("later section ", RichStyle::plain());
        g225_numbered_section(
            &mut m,
            0,
            Start::Restart(4),
            Style::LowerRoman,
            Break::NextPage,
        );
        g225_numbered_section(&mut m, 1, Start::Restart(7), Style::Decimal, kind);
        let region = g225_region_fields(&mut m);
        let target = m
            .create_anchor(body(&m, 0, 0), AnchorGravity::Before)
            .unwrap();
        let number = body(&m, 1, 0);
        let (after, _) = m
            .insert_field_selection(
                DocSelection {
                    caret: number,
                    anchor: None,
                },
                crate::DocFieldKind::PageNumber,
            )
            .unwrap();
        let reference = after.caret;
        m.insert_page_reference_selection(
            DocSelection {
                caret: reference,
                anchor: None,
            },
            target,
            Display::Number,
            None,
        )
        .unwrap();
        let mut index = crate::DocLayoutIndex::new();
        let mut pages = crate::DocPageLayout::new();
        let f = prepare(&m, &mut index, &mut pages);
        assert_eq!(pages.pages().len(), 1);
        let occurrence =
            actual_source_placements(&m, &index, &pages, number).unwrap()[0].occurrence;
        assert_eq!(occurrence.page, 0);
        assert_eq!(
            occurrence.column,
            Some(if kind == Break::NextColumn { 1 } else { 0 })
        );
        assert_eq!(get(&m, &f, number, occurrence).label(), "7");
        assert_eq!(get(&m, &f, reference, occurrence).label(), "iv");
        let footer = m
            .address_of(ResolvedDocAddress::Region {
                region,
                paragraph: 0,
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        assert_eq!(
            get(
                &m,
                &f,
                footer,
                DocFieldOccurrence {
                    page: 0,
                    region_role: Some(PageRegionRole::Footer),
                    column: None
                }
            )
            .label(),
            "iv"
        );
    }
}
#[test]
fn g229_automatic_parity_blank_suppresses_only_opted_region_occurrences() {
    for suppress in [false, true] {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "first");
        m.push_paragraph("odd section", RichStyle::plain());
        g225_region_fields(&mut m);
        m.create_section(
            body(&m, 1, 0),
            crate::DocSectionProperties {
                page_setup: m.page_setup(),
                break_kind: crate::DocSectionBreak::OddPage,
                blank_regions: if suppress {
                    crate::DocSectionBlankRegions::SuppressAutomaticPadding
                } else {
                    Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        let mut index = crate::DocLayoutIndex::new();
        let mut pages = crate::DocPageLayout::new();
        prepare(&m, &mut index, &mut pages);
        assert_eq!(pages.pages().len(), 3);
        assert!(!pages.pages()[0].is_automatic_padding());
        assert!(pages.pages()[1].is_automatic_padding());
        assert!(!pages.pages()[2].is_automatic_padding());
        assert_eq!(
            pages.pages()[1]
                .region_layout(PageRegionRole::Footer)
                .is_none(),
            suppress
        );
        assert!(pages.pages()[0]
            .region_layout(PageRegionRole::Footer)
            .is_some());
        assert!(pages.pages()[2]
            .region_layout(PageRegionRole::Footer)
            .is_some());
        m.push_page_break();
        m.push_paragraph("explicit blank follows", RichStyle::plain());
        prepare(&m, &mut index, &mut pages);
        assert!(pages
            .pages()
            .iter()
            .filter(|p| !p.is_automatic_padding())
            .all(|p| p.region_layout(PageRegionRole::Footer).is_some()));
    }
}
