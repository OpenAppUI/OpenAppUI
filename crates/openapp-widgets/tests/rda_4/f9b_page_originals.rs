//! Semantic F9b controls after the real metadata/command producer.
use openapp_paint::Color;
use openapp_text::{BlockId, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel, TextStyle};
use std::ops::Range;
fn setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(360.0)
        .with_page_height(125.0)
        .with_margin_top(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_margin_right(0.0)
        .with_column_count(1)
        .with_column_gap(0.0)
}
fn fixture(headers: u32) -> (RichDocModel, BlockId) {
    let mut m = RichDocModel::new();
    let id = m.push_table(6, 1);
    for row in 0..6 {
        assert!(m.resize_row(0, row, 40.0));
        assert!(m.set_table_row_can_split(0, row, false));
    }
    assert!(m.set_table_header_rows(0, headers));
    (m, id)
}
fn layout(m: &RichDocModel) -> DocLayoutIndex {
    let mut i = DocLayoutIndex::new();
    i.set_block_gap(0.0);
    i.relayout(m, &TextStyle::plain(14.0, Color::rgb(0, 0, 0)), 360.0);
    i
}
fn assignments(p: &DocPageLayout, id: BlockId) -> Vec<(Range<usize>, u32, u32)> {
    p.pages()
        .iter()
        .flat_map(|page| page.slices.iter())
        .filter(|s| s.block == id)
        .map(|s| {
            (
                s.table_rows
                    .clone()
                    .expect("actual original row assignment"),
                s.height.to_bits(),
                s.column,
            )
        })
        .collect()
}
fn paginate(m: &RichDocModel) -> DocPageLayout {
    let mut p = DocPageLayout::new();
    p.paginate(&layout(m), setup());
    p
}
fn ranges(p: &DocPageLayout, id: BlockId) -> Vec<Range<usize>> {
    assignments(p, id).into_iter().map(|(r, _, _)| r).collect()
}
#[test]
fn continuation_capacity_includes_one_repeated_original_header_with_one_shared_border() {
    let (m, id) = fixture(1);
    let p = paginate(&m);
    assert_eq!(
        ranges(&p, id),
        vec![0..3, 3..5, 5..6],
        "a repeated header consumes real continuation capacity"
    );
    let heights: Vec<_> = assignments(&p, id)
        .into_iter()
        .map(|(_, h, _)| f32::from_bits(h))
        .collect();
    assert_eq!(
        heights,
        vec![124.0, 124.0, 83.0],
        "three then three then two painted rows, shared borders counted once"
    );
    assert_eq!(
        m.block(0).as_table().unwrap().rows(),
        6,
        "view repeats do not add model rows"
    );
}
#[test]
fn two_header_prefix_repeats_only_with_meaningful_original_body_progress() {
    let (m, id) = fixture(2);
    let p = paginate(&m);
    assert_eq!(ranges(&p, id), vec![0..3, 3..4, 4..5, 5..6]);
    assert!(assignments(&p, id)
        .iter()
        .all(|(r, h, _)| !r.is_empty() && f32::from_bits(*h) == 124.0));
}
#[test]
fn default_zero_and_all_header_tables_keep_unique_original_assignments() {
    for headers in [0, 6] {
        let (m, id) = fixture(headers);
        let p = paginate(&m);
        assert_eq!(
            ranges(&p, id),
            vec![0..3, 3..6],
            "no repeat-only page when headers={headers}"
        );
        assert_eq!(
            assignments(&p, id)
                .iter()
                .map(|(_, h, _)| *h)
                .collect::<Vec<_>>(),
            vec![124.0f32.to_bits(); 2]
        );
    }
}
#[test]
fn repeat_is_suppressed_when_it_would_prevent_the_next_whole_body_row_fitting_a_fresh_column() {
    let (mut m, id) = fixture(1);
    for row in 0..6 {
        assert!(m.resize_row(0, row, 80.0));
    }
    let p = paginate(&m);
    assert_eq!(ranges(&p, id), (0..6).map(|r| r..r + 1).collect::<Vec<_>>());
    assert!(assignments(&p, id)
        .iter()
        .all(|(_, h, _)| f32::from_bits(*h) == 82.0));
}
#[test]
fn changing_only_header_metadata_recarves_incrementally_to_the_same_physical_rows_as_scratch() {
    let (mut m, id) = fixture(0);
    let mut i = layout(&m);
    let mut p = DocPageLayout::new();
    p.paginate(&i, setup());
    assert_eq!(ranges(&p, id), vec![0..3, 3..6]);
    let original = m.block(0).as_table().unwrap().row_id(4);
    assert!(m.set_table_header_rows(0, 1));
    i.relayout(&m, &TextStyle::plain(14.0, Color::rgb(0, 0, 0)), 360.0);
    p.paginate(&i, setup());
    assert_eq!(ranges(&p, id), vec![0..3, 3..5, 5..6]);
    assert_eq!(assignments(&p, id), assignments(&paginate(&m), id));
    assert_eq!(m.block(0).as_table().unwrap().row_id(4), original);
}

#[test]
fn repeated_receipts_reference_only_original_prefix_without_widening_unique_rows() {
    let (m, id) = fixture(1);
    let p = paginate(&m);
    let slices: Vec<_> = p
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .filter(|s| s.block == id)
        .collect();
    assert_eq!(
        slices
            .iter()
            .map(|s| s.repeated_table_rows.clone())
            .collect::<Vec<_>>(),
        vec![None, Some(0..1), Some(0..1)]
    );
    assert_eq!(
        slices
            .iter()
            .flat_map(|s| s.table_rows.clone().unwrap())
            .collect::<Vec<_>>(),
        (0..6).collect::<Vec<_>>()
    );
    assert_eq!(m.block(0).as_table().unwrap().rows(), 6);
}
#[test]
fn each_physical_column_carries_its_original_prefix_and_unique_body_receipts() {
    let (m, id) = fixture(1);
    let mut s = setup();
    s.column_count = 2;
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        &m,
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        s.column_width(),
    );
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, s.clone());
    let records: Vec<_> = pages
        .pages()
        .iter()
        .enumerate()
        .flat_map(|(page, assignment)| {
            assignment
                .slices
                .iter()
                .filter(move |slice| slice.block == id)
                .map(move |slice| {
                    (
                        page,
                        slice.column,
                        slice.table_rows.clone(),
                        slice.repeated_table_rows.clone(),
                    )
                })
        })
        .collect();
    assert_eq!(
        records,
        vec![
            (0, 0, Some(0..3), None),
            (0, 1, Some(3..5), Some(0..1)),
            (1, 0, Some(5..6), Some(0..1))
        ]
    );
}
#[test]
fn shared_border_exact_fresh_capacity_keeps_repeat_and_half_pixel_less_suppresses_it() {
    let (m, id) = fixture(1);
    for (height, repeats) in [(83.0, true), (82.5, false)] {
        let mut s = setup();
        s.page_height = height;
        let mut p = DocPageLayout::new();
        p.paginate(&layout(&m), s.clone());
        let slices: Vec<_> = p
            .pages()
            .iter()
            .flat_map(|page| &page.slices)
            .filter(|s| s.block == id)
            .collect();
        assert!(slices[0].repeated_table_rows.is_none());
        assert!(slices
            .iter()
            .skip(1)
            .all(|s| s.repeated_table_rows.is_some() == repeats));
        assert!(slices.iter().all(|s| s.height <= height));
        assert_eq!(
            slices
                .iter()
                .flat_map(|s| s.table_rows.clone().unwrap())
                .collect::<Vec<_>>(),
            (0..6).collect::<Vec<_>>()
        );
    }
}
#[test]
fn prefix_larger_than_fresh_column_never_creates_repeat_only_fragments() {
    let (m, id) = fixture(4);
    let p = paginate(&m);
    assert_eq!(ranges(&p, id), vec![0..3, 3..6]);
    assert!(p
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .filter(|s| s.block == id)
        .all(|s| s.repeated_table_rows.is_none()));
}
#[test]
fn oversized_original_body_row_continues_with_bounded_minimum_and_original_sources() {
    let (mut m, id) = fixture(1);
    assert!(m.resize_row(0, 1, 300.0));
    let version = m.version();
    let source_ids = (0..6)
        .map(|row| m.block(0).as_table().unwrap().row_id(row))
        .collect::<Vec<_>>();
    let p = paginate(&m);
    let slices: Vec<_> = p
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .filter(|slice| slice.block == id)
        .collect();
    assert!(
        slices.len() > 3 && slices.len() < 20,
        "the oversized authored keep uses finite native continuation"
    );
    assert!(slices
        .iter()
        .all(|slice| slice.height > 0.0 && slice.height <= setup().page_height + 0.01));
    let pieces: Vec<_> = slices
        .iter()
        .flat_map(|slice| slice.table_pieces.as_ref().into_iter().flatten())
        .filter(|piece| piece.row == 1)
        .collect();
    assert!(pieces.len() > 1);
    assert_eq!(pieces.iter().filter(|piece| piece.first).count(), 1);
    assert_eq!(pieces.iter().filter(|piece| piece.last).count(), 1);
    assert!(pieces.first().unwrap().first && pieces.last().unwrap().last);
    let padding = 2.0 * openapp_text::TABLE_CELL_PADDING;
    let paid: f32 = pieces.iter().map(|piece| piece.height - padding).sum();
    assert!(
        (paid - (300.0 - padding)).abs() < 0.01,
        "native content and whitespace pay the authored minimum exactly once"
    );
    let index = layout(&m);
    let openapp_text::BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("original table")
    };
    let expected: Vec<_> = rows
        .iter()
        .enumerate()
        .flat_map(|(row, source)| {
            source.cells[0]
                .paras
                .iter()
                .enumerate()
                .flat_map(move |(paragraph, p)| {
                    (0..p.shaped.line_count()).map(move |line| (row, paragraph, line))
                })
        })
        .collect();
    let mut actual = Vec::new();
    for slice in &slices {
        if let Some(pieces) = &slice.table_pieces {
            for piece in pieces {
                for cell in &piece.cells {
                    for window in &cell.paragraphs {
                        actual.extend(
                            (window.first_line..window.first_line + window.line_count)
                                .map(|line| (piece.row, window.paragraph, line)),
                        );
                    }
                }
            }
        } else {
            for row in slice.table_rows.clone().unwrap() {
                for (paragraph, p) in rows[row].cells[0].paras.iter().enumerate() {
                    actual.extend((0..p.shaped.line_count()).map(|line| (row, paragraph, line)));
                }
            }
        }
    }
    assert_eq!(
        actual, expected,
        "every original native line occurs once; repeated headers are separate receipts"
    );
    assert!(
        slices
            .iter()
            .any(|slice| slice.repeated_table_rows == Some(0..1)),
        "fitting continuations resume the original header"
    );
    assert_eq!(m.version(), version);
    assert_eq!(
        (0..6)
            .map(|row| m.block(0).as_table().unwrap().row_id(row))
            .collect::<Vec<_>>(),
        source_ids
    );
    assert!(!m.block(0).as_table().unwrap().row_can_split(1));
}
