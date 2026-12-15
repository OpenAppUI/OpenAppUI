//! Native common transition/whole-row contract consumers; source only until admission.
#![forbid(unsafe_code)]
use super::*;
use crate::{
    DocPageLayout, PageRegionBinding, PageRegionRole, PageRegionSettings, PageSetup,
    ParagraphSpacing, RegionParagraphContent, RichStyle, StyledString,
};
use openapp_paint::Color;

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}
fn props(before: f32, after: f32) -> ParagraphProps {
    ParagraphProps {
        spacing: ParagraphSpacing { before, after },
        ..Default::default()
    }
}
fn setup() -> PageSetup {
    PageSetup {
        page_width: 240.0,
        page_height: 100.0,
        margin_top: 10.0,
        margin_bottom: 10.0,
        margin_left: 10.0,
        margin_right: 10.0,
        ..Default::default()
    }
}
fn source(text: &[&str], spacing: &[(f32, f32)], setup: PageSetup) -> RichDocModel {
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup(setup));
    for (i, text) in text.iter().enumerate() {
        model.push_paragraph(text, RichStyle::plain());
        model.set_paragraph_props(i, props(spacing[i].0, spacing[i].1));
    }
    model
}
fn prepare(model: &RichDocModel) -> (DocLayoutIndex, DocPageLayout) {
    let mut index = DocLayoutIndex::new();
    index.relayout(model, &base(), model.page_setup().column_width());
    let mut pages = DocPageLayout::new();
    pages.try_paginate(&index, model.page_setup()).unwrap();
    (index, pages)
}
fn receipt(pages: &DocPageLayout) -> Vec<String> {
    pages
        .pages()
        .iter()
        .enumerate()
        .flat_map(|(page, assignment)| {
            assignment.placed_slices().map(move |(s, top)| {
                format!(
                    "{page}:{:?}:{}:{}:{}:{:?}:{:?}:{}:{}:{}:{}",
                    s.block,
                    s.column,
                    s.first_line,
                    s.line_count,
                    s.table_rows,
                    s.repeated_table_rows,
                    s.height.to_bits(),
                    s.leading.to_bits(),
                    s.trailing.to_bits(),
                    top.to_bits()
                )
            })
        })
        .collect()
}
#[test]
fn native_soft_boundary_discards_max_adjacency_without_a_gap_only_page() {
    let model = source(
        &["first", "second"],
        &[(0.0, f32::MAX), (f32::MAX, 0.0)],
        setup(),
    );
    let (index, pages) = prepare(&model);
    assert_eq!(pages.pages().len(), 2);
    assert!(pages.pages().iter().all(|page| page.slices.len() == 1));
    for (entry, page) in index.entries().iter().zip(pages.pages()) {
        assert_eq!(entry.shaped().unwrap().line_count(), 1);
        assert_eq!(page.y_offset_for_block(entry.id), Some(0.0));
        assert_eq!(page.slices[0].trailing, 0.0);
        assert_eq!(page.total_height(), entry.height);
    }
    assert!(index.total_height().is_finite());
    assert_eq!(model.paragraph(0).props().spacing.after, f32::MAX);
    assert_eq!(model.paragraph(1).props().spacing.before, f32::MAX);
}
#[test]
fn native_same_flow_forward_inverse_use_one_resolved_spacing_receipt() {
    let model = source(&["first", "second"], &[(0.0, 5.0), (11.0, 7.0)], setup());
    let (index, pages) = prepare(&model);
    assert_eq!(pages.pages().len(), 1);
    let page = &pages.pages()[0];
    let second = &index.entries()[1];
    let top = index.entries()[0].height + 11.0 + index.block_gap();
    assert_eq!(page.y_offset_for_block(second.id), Some(top));
    assert_eq!(page.slices[1].leading, 11.0 + index.block_gap());
    assert_eq!(page.slice_at_y(0, index.entries()[0].height + 1.0), None);
    assert_eq!(
        page.slice_at_y(0, top + second.height * 0.5),
        Some((1, top))
    );
    assert_eq!(page.total_height(), top + second.height + 7.0);
    assert_eq!(page.slices[1].trailing, 7.0);
}
#[test]
fn native_authored_column_boundary_keeps_own_before_and_closes_previous_after() {
    let mut s = setup();
    s.column_count = 2;
    let mut model = source(&["first"], &[(0.0, f32::MAX)], s.clone());
    model.push_column_break();
    let next = model.push_paragraph("second", RichStyle::plain());
    model.set_paragraph_props(2, props(12.0, 0.0));
    let (index, pages) = prepare(&model);
    assert_eq!(pages.pages().len(), 1);
    let page = &pages.pages()[0];
    assert_eq!(page.column_for_block(next), Some(1));
    assert_eq!(page.y_offset_for_block(next), Some(12.0));
    assert_eq!(
        page.slices[0].trailing,
        s.content_height() - index.entries()[0].height
    );
    assert_eq!(page.slices[1].leading, 12.0);
}
#[test]
fn native_terminal_after_max_and_trailing_break_never_create_an_empty_page() {
    for trailing_break in [false, true] {
        let mut model = source(&["terminal"], &[(13.0, f32::MAX)], setup());
        if trailing_break {
            model.push_page_break();
        }
        let (index, pages) = prepare(&model);
        assert_eq!(pages.pages().len(), 1);
        let page = &pages.pages()[0];
        assert_eq!(page.slices.len(), 1);
        assert_eq!(page.slices[0].leading, 13.0);
        assert_eq!(
            page.slices[0].trailing,
            setup().content_height() - 13.0 - index.entries()[0].height
        );
        assert_eq!(page.total_height(), setup().content_height());
        assert_eq!(model.paragraph(0).props().spacing.after, f32::MAX);
    }
}
#[test]
fn native_oversized_first_line_overflows_once_at_zero_with_authored_max_retained() {
    let mut model = source(&["X"], &[(f32::MAX, f32::MAX)], setup());
    model.set_paragraph_props(
        0,
        ParagraphProps {
            font_size: Some(140.0),
            ..props(f32::MAX, f32::MAX)
        },
    );
    let (index, pages) = prepare(&model);
    let paragraph = index.entries()[0].shaped().unwrap();
    assert_eq!(paragraph.line_count(), 1);
    assert!(paragraph.line_box(0).1 > setup().content_height());
    assert_eq!(pages.pages().len(), 1);
    let page = &pages.pages()[0];
    assert_eq!(page.slices.len(), 1);
    assert_eq!(page.slices[0].line_count, 1);
    assert_eq!(page.slices[0].leading, 0.0);
    assert_eq!(page.slices[0].trailing, 0.0);
    assert_eq!(page.y_offset_for_block(index.entries()[0].id), Some(0.0));
    assert_eq!(
        model.paragraph(0).props().spacing,
        ParagraphSpacing {
            before: f32::MAX,
            after: f32::MAX
        }
    );
}
#[test]
fn native_complete_cell_span_excludes_row_minimum_padding_and_neighbor() {
    let mut model = RichDocModel::new();
    model.push_table(1, 2);
    let mut cell = StyledParagraphCell::with_text("first", RichStyle::plain());
    cell.paras[0].props = props(12.0, 18.0);
    cell.paras.push(crate::CellParagraph {
        formatting: Default::default(),
        text: StyledString::with_text("second", RichStyle::plain()),
        props: props(9.0, 7.0),
    });
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell));
    assert!(model.set_table_cell(
        0,
        CellAddr::new(0, 1),
        StyledParagraphCell::with_text_and_breaks(
            "tall\nneighbor\nwith\nmore\nlines",
            RichStyle::plain(),
            crate::DocStoredParagraphBreaks::Preserve
        )
    ));
    assert!(model.resize_row(0, 0, 500.0));
    let (index, _) = prepare(&model);
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("native table")
    };
    let cell = &rows[0].cells[0];
    assert_eq!(cell.paras.len(), 2);
    let last = &cell.paras[1];
    assert_eq!(cell.content_height, last.y + last.shaped.height() + 7.0);
    assert_eq!(cell.paras[0].y, 12.0);
    assert_eq!(last.y, 12.0 + cell.paras[0].shaped.height() + 18.0);
    assert_eq!(rows[0].height, 500.0);
    assert!(cell.content_height < rows[0].height - 2.0 * TABLE_CELL_PADDING);
    assert!(rows[0].cells[1].paras[0].shaped.line_count() > 1);
}
#[test]
fn native_max_cell_extent_stays_finite_and_continuation_source_indices_advance() {
    let mut model = RichDocModel::new();
    model.push_table(2, 1);
    assert!(model.set_table_row_can_split(0, 0, false));
    assert!(model.set_table_row_can_split(0, 1, false));
    assert_eq!(model.block_count(), 2);
    let original_seed = model.block(1).id();
    assert!(model.block_flat_text(1).is_empty());
    let mut cell = StyledParagraphCell::with_text("first", RichStyle::plain());
    cell.paras[0].props = props(f32::MAX, f32::MAX);
    cell.paras.push(crate::CellParagraph {
        formatting: Default::default(),
        text: StyledString::with_text("second", RichStyle::plain()),
        props: props(f32::MAX, f32::MAX),
    });
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell));
    assert!(model.set_table_cell(
        0,
        CellAddr::new(1, 0),
        StyledParagraphCell::with_text("last row", RichStyle::plain())
    ));
    assert!(model.set_page_setup(setup()));
    let (index, pages) = prepare(&model);
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("native table")
    };
    assert_eq!(rows[0].cells[0].content_height, f32::MAX);
    assert!(rows
        .iter()
        .all(|row| row.top.is_finite() && row.height.is_finite()));
    assert!(rows[0].cells[0]
        .paras
        .iter()
        .all(|p| p.y.is_finite() && p.shaped.height().is_finite()));
    assert!(index.total_height().is_finite());
    assert!(
        pages.pages().len() < 10,
        "MAX source spacing must terminate through real native progress"
    );
    let table_id = model.block(0).id();
    let slices: Vec<_> = pages.pages().iter().flat_map(|page| &page.slices).collect();
    assert!(slices
        .iter()
        .all(|slice| slice.height.is_finite() && slice.height > 0.0));
    let pieces: Vec<_> = slices
        .iter()
        .filter(|slice| slice.block == table_id)
        .flat_map(|slice| slice.table_pieces.as_ref().into_iter().flatten())
        .filter(|piece| piece.row == 0)
        .collect();
    assert!(
        pieces.len() > 1,
        "the intrinsically oversized authored keep follows native continuation"
    );
    assert!(pieces.first().unwrap().first && pieces.last().unwrap().last);
    assert_eq!(pieces.iter().filter(|piece| piece.first).count(), 1);
    assert_eq!(pieces.iter().filter(|piece| piece.last).count(), 1);
    let actual: Vec<_> = pieces
        .iter()
        .flat_map(|piece| &piece.cells)
        .flat_map(|cell| &cell.paragraphs)
        .flat_map(|window| {
            (window.first_line..window.first_line + window.line_count)
                .map(move |line| (window.paragraph, line))
        })
        .collect();
    let expected: Vec<_> = rows[0].cells[0]
        .paras
        .iter()
        .enumerate()
        .flat_map(|(paragraph, p)| (0..p.shaped.line_count()).map(move |line| (paragraph, line)))
        .collect();
    assert_eq!(
        actual, expected,
        "no native paragraph or line may be skipped or replayed at MAX boundaries"
    );
    let last_row: Vec<_> = slices
        .iter()
        .filter(|slice| {
            slice.block == table_id
                && slice
                    .table_rows
                    .as_ref()
                    .is_some_and(|range| range.contains(&1))
        })
        .collect();
    assert_eq!(
        last_row.len(),
        1,
        "the fitting final kept row is still indivisible"
    );
    let seed_slices: Vec<_> = slices
        .iter()
        .filter(|slice| slice.block == original_seed)
        .collect();
    assert_eq!(
        seed_slices.len(),
        1,
        "the G77 original seed is emitted once after the original table"
    );
    let seed_slice = seed_slices[0];
    assert_eq!(seed_slice.block, original_seed);
    assert_eq!(seed_slice.table_rows, None);
    assert_eq!((seed_slice.first_line, seed_slice.line_count), (0, 1));
    let seed_shape = index
        .entries()
        .iter()
        .find(|entry| entry.id == original_seed)
        .unwrap()
        .shaped()
        .unwrap();
    assert_eq!(seed_slice.height, seed_shape.height());
    assert_eq!(seed_slice.leading, index.block_gap());
    assert_eq!(seed_slice.trailing, 0.0);
}

fn bind_region(
    model: &mut RichDocModel,
    role: PageRegionRole,
    before: f32,
    after: f32,
) -> crate::RegionId {
    let region = model
        .create_region(vec![RegionParagraphContent {
            formatting: Default::default(),
            text: StyledString::with_text("native region", RichStyle::plain()),
            props: props(before, after),
        }])
        .unwrap();
    model
        .set_page_region(
            role,
            Some(PageRegionBinding {
                region,
                settings: PageRegionSettings {
                    edge_distance: 5.0,
                    body_gap: 3.0,
                    ..Default::default()
                },
            }),
        )
        .unwrap();
    region
}
#[test]
fn native_region_terminal_extent_and_actual_body_capacity_govern_start_cap() {
    let mut s = setup();
    s.page_height = 200.0;
    let mut model = source(&["body"], &[(f32::MAX, 0.0)], s.clone());
    bind_region(&mut model, PageRegionRole::Header, 7.0, 9.0);
    bind_region(&mut model, PageRegionRole::Footer, 7.0, 9.0);
    let (index, pages) = prepare(&model);
    assert_eq!(pages.pages().len(), 1);
    let page = &pages.pages()[0];
    let (_, header, entries) = page.region_layout(PageRegionRole::Header).unwrap();
    let last = entries.last().unwrap();
    assert_eq!(entries[0].y, 7.0);
    assert_eq!(header.size.height, last.y + last.height + 9.0);
    let body = page.body_rect();
    assert_eq!(body.origin.y, 5.0 + header.size.height + 3.0);
    assert!(body.size.height < s.content_height());
    let h = index.entries()[0].shaped().unwrap().line_box(0).1;
    assert!(h < body.size.height);
    assert_eq!(
        page.y_offset_for_block(index.entries()[0].id),
        Some(body.size.height - h)
    );
    assert_eq!(page.slices[0].leading, body.size.height - h);
}
#[test]
fn native_region_spacing_edit_refreshes_capacity_with_same_body_shape_and_matches_fresh() {
    let mut s = setup();
    s.page_height = 200.0;
    let mut model = source(&["body"], &[(f32::MAX, 0.0)], s.clone());
    let region = bind_region(&mut model, PageRegionRole::Header, 7.0, 2.0);
    let (mut index, mut warm) = prepare(&model);
    let shape = Rc::clone(index.entries()[0].shaped().unwrap());
    let old_capacity = warm.pages()[0].body_rect().size.height;
    let generation = warm.prepared_generation();
    model
        .replace_region_content(
            region,
            vec![RegionParagraphContent {
                formatting: Default::default(),
                text: StyledString::with_text("native region", RichStyle::plain()),
                props: props(7.0, 17.0),
            }],
        )
        .unwrap();
    index.relayout(&model, &base(), s.column_width());
    assert!(Rc::ptr_eq(&shape, index.entries()[0].shaped().unwrap()));
    warm.try_paginate(&index, s).unwrap();
    assert!(warm.prepared_generation() > generation);
    assert_eq!(warm.pages()[0].body_rect().size.height, old_capacity - 15.0);
    let (_, fresh) = prepare(&model);
    assert_eq!(receipt(&warm), receipt(&fresh));
    assert_eq!(warm.pages()[0].body_rect(), fresh.pages()[0].body_rect());
}
#[test]
fn native_incremental_neighbor_after_edit_reuses_unchanged_shape_and_matches_scratch() {
    let text = vec!["native paragraph"; 24];
    let spacing = vec![(0.0, 0.0); 24];
    let mut model = source(&text, &spacing, setup());
    let (mut index, mut warm) = prepare(&model);
    let next = Rc::clone(index.entries()[11].shaped().unwrap());
    let old_height = index.entries()[10].height;
    model.set_paragraph_props(10, props(0.0, 33.0));
    index.relayout(&model, &base(), setup().column_width());
    assert_eq!(index.entries()[10].height, old_height);
    assert!(Rc::ptr_eq(&next, index.entries()[11].shaped().unwrap()));
    warm.try_paginate(&index, setup()).unwrap();
    let mut scratch = DocPageLayout::new();
    scratch.try_paginate(&index, setup()).unwrap();
    assert_eq!(receipt(&warm), receipt(&scratch));
    let (_, fresh) = prepare(&model);
    assert_eq!(receipt(&warm), receipt(&fresh));
}
#[test]
fn native_equal_height_cell_fullspan_metadata_invalidates_warm_page_generation() {
    let mut model = RichDocModel::new();
    model.push_table(1, 1);
    assert!(model.resize_row(0, 0, 500.0));
    let (mut index, mut warm) = prepare(&model);
    let before = warm.prepared_generation();
    let old_height = index.entries()[0].height;
    let BlockLayoutKind::Table(rows) = &mut index.entries[0].kind else {
        panic!("native table")
    };
    let original = Rc::clone(&rows[0].cells[0].paras[0].shaped);
    // Prepared-receipt consumer: preserve native source/version/shape/row height
    // while changing the independently meaningful full original cell extent.
    rows[0].cells[0].content_height += 7.0;
    warm.try_paginate(&index, model.page_setup()).unwrap();
    assert!(warm.prepared_generation() > before);
    assert_eq!(index.entries()[0].height, old_height);
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        unreachable!()
    };
    assert!(Rc::ptr_eq(&original, &rows[0].cells[0].paras[0].shaped));
    let mut scratch = DocPageLayout::new();
    scratch.try_paginate(&index, model.page_setup()).unwrap();
    assert_eq!(receipt(&warm), receipt(&scratch));
}
#[test]
fn native_paragraph_to_table_gap_uses_the_same_owner_without_charging_cell_before_twice() {
    let mut s = setup();
    s.page_height = 200.0;
    let mut model = source(&["body"], &[(0.0, 31.0)], s);
    let table = model.push_table(1, 1);
    let mut cell = StyledParagraphCell::with_text("cell", RichStyle::plain());
    cell.paras[0].props = props(12.0, 7.0);
    assert!(model.set_table_cell(1, CellAddr::new(0, 0), cell));
    let (index, pages) = prepare(&model);
    assert_eq!(pages.pages().len(), 1);
    let page = &pages.pages()[0];
    assert_eq!(
        page.y_offset_for_block(table),
        Some(index.entries()[0].height + 31.0 + index.block_gap())
    );
    let BlockLayoutKind::Table(rows) = &index.entries()[1].kind else {
        panic!("native table")
    };
    assert_eq!(rows[0].cells[0].paras[0].y, 12.0);
    assert_eq!(
        rows[0].cells[0].content_height,
        12.0 + rows[0].cells[0].paras[0].shaped.height() + 7.0
    );
}
#[test]
fn native_semantic_empty_keeps_one_original_line_through_spacing_and_soft_continuation() {
    let model = source(
        &["", "second"],
        &[(f32::MAX, f32::MAX), (f32::MAX, 0.0)],
        setup(),
    );
    let (index, pages) = prepare(&model);
    let empty = index.entries()[0].shaped().unwrap();
    assert_eq!(empty.line_count(), 1);
    assert!(empty.line_box(0).1 > 0.0);
    assert_eq!(pages.pages().len(), 2);
    assert_eq!(pages.pages()[0].slices[0].line_count, 1);
    assert_eq!(pages.pages()[0].slices[0].first_line, 0);
    assert_eq!(pages.pages()[1].slices[0].leading, 0.0);
    assert_eq!(
        pages.pages()[1].y_offset_for_block(index.entries()[1].id),
        Some(0.0)
    );
    assert_eq!(index.entries()[0].object_ids.len(), 0);
}
