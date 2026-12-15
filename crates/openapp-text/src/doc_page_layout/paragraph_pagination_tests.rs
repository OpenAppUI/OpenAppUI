//! Pagination contracts exercised against actual native paragraph geometry.
use super::*;
use crate::{
    CellParagraph, ParagraphPagination, RichDocModel, RichStyle, StyledParagraphCell, StyledString,
    TextStyle,
};

fn base() -> TextStyle {
    TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0))
}
fn setup(height: f32, columns: u32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(600.0)
        .with_page_height(height)
        .with_margin_top(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_margin_right(0.0)
        .with_column_count(columns)
        .with_column_gap(0.0)
}
fn prepared(model: &RichDocModel, width: f32) -> DocLayoutIndex {
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(model, &base(), width);
    index
}
fn set(model: &mut RichDocModel, block: usize, p: ParagraphPagination) {
    model.set_paragraph_props(block, (model.paragraph(block).props()).with_pagination(p));
}
fn lines(n: usize) -> String {
    vec!["native line"; n].join("\n")
}
fn line_height(index: &DocLayoutIndex) -> f32 {
    index.entries()[0].shaped().unwrap().line_box(0).1
}
fn carve(index: &DocLayoutIndex, height: f32, columns: u32) -> DocPageLayout {
    let mut pages = DocPageLayout::new();
    pages.try_paginate(index, setup(height, columns)).unwrap();
    pages
}
fn windows(pages: &DocPageLayout, block: BlockId) -> Vec<(usize, usize, usize, u32)> {
    pages
        .pages()
        .iter()
        .enumerate()
        .flat_map(|(page, p)| {
            p.slices
                .iter()
                .filter(move |s| s.block == block)
                .map(move |s| (page, s.first_line, s.line_count, s.column))
        })
        .collect()
}
#[cfg(feature = "skia")]
#[test]
fn widows_use_native_lines_and_leave_two_at_the_end() {
    let mut m = RichDocModel::new();
    m.push_paragraph_with_breaks(
        &lines(2),
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    let target = m.push_paragraph_with_breaks(
        &lines(5),
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    set(
        &mut m,
        1,
        ParagraphPagination {
            orphan_lines: 2,
            widow_lines: 2,
            ..Default::default()
        },
    );
    let index = prepared(&m, 600.0);
    let h = line_height(&index);
    assert_eq!(index.entries()[1].shaped().unwrap().line_count(), 5);
    assert_eq!(
        windows(&carve(&index, h * 6.0 + 0.05, 1), target),
        vec![(0, 0, 3, 0), (1, 3, 2, 0)]
    );
}
#[cfg(feature = "skia")]
#[test]
fn keep_together_moves_a_feasible_paragraph_intact() {
    let mut m = RichDocModel::new();
    m.push_paragraph_with_breaks(
        &lines(3),
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    let target = m.push_paragraph_with_breaks(
        &lines(4),
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    set(
        &mut m,
        1,
        ParagraphPagination {
            keep_together: true,
            ..Default::default()
        },
    );
    let index = prepared(&m, 600.0);
    assert_eq!(
        windows(&carve(&index, line_height(&index) * 6.0 + 0.05, 1), target),
        vec![(1, 0, 4, 0)]
    );
}
#[cfg(feature = "skia")]
#[test]
fn feasible_keep_chain_moves_together() {
    let mut m = RichDocModel::new();
    m.push_paragraph_with_breaks(
        &lines(4),
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    let a = m.push_paragraph_with_breaks(
        "heading a",
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    let b = m.push_paragraph_with_breaks(
        "heading b",
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    let c = m.push_paragraph_with_breaks(
        &lines(2),
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    for i in [1, 2] {
        set(
            &mut m,
            i,
            ParagraphPagination {
                keep_with_next: true,
                ..Default::default()
            },
        );
    }
    let index = prepared(&m, 600.0);
    let pages = carve(&index, line_height(&index) * 6.0 + 0.05, 1);
    for id in [a, b, c] {
        assert_eq!(windows(&pages, id)[0].0, 1);
    }
}
#[cfg(feature = "skia")]
#[test]
fn keep_tail_survives_an_oversized_pair() {
    let mut m = RichDocModel::new();
    let a = m.push_paragraph_with_breaks(
        &lines(6),
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    let b = m.push_paragraph_with_breaks(
        &lines(2),
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    set(
        &mut m,
        0,
        ParagraphPagination {
            keep_with_next: true,
            ..Default::default()
        },
    );
    let index = prepared(&m, 600.0);
    let pages = carve(&index, line_height(&index) * 6.0 + 0.05, 1);
    assert_eq!(windows(&pages, a), vec![(0, 0, 5, 0), (1, 5, 1, 0)]);
    assert_eq!(windows(&pages, b)[0].0, 1);
}
#[test]
fn forced_page_before_overrides_keeps_and_skips_remaining_columns() {
    let mut m = RichDocModel::new();
    let a = m.push_paragraph_with_breaks(
        "heading",
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    let b = m.push_paragraph_with_breaks(
        "forced",
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    set(
        &mut m,
        0,
        ParagraphPagination {
            keep_with_next: true,
            page_break_before: true,
            ..Default::default()
        },
    );
    set(
        &mut m,
        1,
        ParagraphPagination {
            page_break_before: true,
            ..Default::default()
        },
    );
    let index = prepared(&m, 300.0);
    let pages = carve(&index, 200.0, 2);
    assert_eq!(windows(&pages, a), vec![(0, 0, 1, 0)]);
    assert_eq!(windows(&pages, b), vec![(1, 0, 1, 0)]);
    assert_eq!(pages.pages().len(), 2);
}
#[cfg(feature = "skia")]
#[test]
fn impossible_keeps_counts_and_oversized_native_lines_terminate_without_loss() {
    let mut m = RichDocModel::new();
    let id = m.push_paragraph_with_breaks(
        &lines(7),
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    set(
        &mut m,
        0,
        ParagraphPagination {
            keep_together: true,
            keep_with_next: true,
            orphan_lines: u16::MAX,
            widow_lines: u16::MAX,
            page_break_before: true,
        },
    );
    let index = prepared(&m, 600.0);
    let pages = carve(&index, line_height(&index) / 2.0, 2);
    let w = windows(&pages, id);
    assert_eq!(w.len(), 7);
    for (line, window) in w.iter().enumerate() {
        assert_eq!((window.1, window.2), (line, 1));
    }
}
#[test]
fn keep_chain_edits_repaginate_identically_to_scratch() {
    let mut m = RichDocModel::new();
    for i in 0..30 {
        m.push_paragraph_with_breaks(
            &lines(1 + i % 3),
            RichStyle::plain(),
            crate::DocStoredParagraphBreaks::Preserve,
        );
    }
    for i in 0..29 {
        if i % 5 != 4 {
            set(
                &mut m,
                i,
                ParagraphPagination {
                    keep_with_next: true,
                    ..Default::default()
                },
            );
        }
    }
    let mut index = prepared(&m, 300.0);
    let page = setup(line_height(&index) * 7.0 + 0.05, 2);
    let mut live = DocPageLayout::new();
    live.try_paginate(&index, page.clone()).unwrap();
    for edit in 0..45 {
        let i = (edit * 13) % 30;
        set(
            &mut m,
            i,
            ParagraphPagination {
                keep_with_next: edit % 2 == 0,
                keep_together: edit % 3 == 0,
                orphan_lines: 1 + (edit % 4) as u16,
                widow_lines: 1 + (edit % 3) as u16,
                page_break_before: edit % 7 == 0,
            },
        );
        index.relayout(&m, &base(), 300.0);
        live.try_paginate(&index, page.clone()).unwrap();
        let mut scratch = DocPageLayout::new();
        scratch.try_paginate(&index, page.clone()).unwrap();
        assert_eq!(live.pages().len(), scratch.pages().len(), "edit {edit}");
        assert!(
            live.pages()
                .iter()
                .zip(scratch.pages())
                .all(|(a, b)| pages_equal(a, b)),
            "edit {edit}"
        );
    }
}
fn cell_paragraph(n: usize, policy: ParagraphPagination) -> CellParagraph {
    CellParagraph {
        text: StyledString::with_text(lines(n), RichStyle::plain()),
        props: (crate::ParagraphProps::default()).with_pagination(policy),
        ..Default::default()
    }
}
#[cfg(feature = "skia")]
#[test]
fn cell_widows_preserve_original_native_line_windows() {
    let mut m = RichDocModel::new();
    let id = m.push_table(1, 1);
    let cell = StyledParagraphCell {
        paras: vec![cell_paragraph(
            5,
            ParagraphPagination {
                orphan_lines: 2,
                widow_lines: 2,
                ..Default::default()
            },
        )],
        ..Default::default()
    };
    assert!(m.set_table_cell(0, openapp_model::CellAddr::new(0, 0), cell));
    let index = prepared(&m, 600.0);
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!()
    };
    let h = rows[0].cells[0].paras[0].shaped.line_box(0).1;
    let pages = carve(
        &index,
        h * 4.0
            + 2.0
                * (crate::doc_layout::DEFAULT_TABLE_RULE_WIDTH
                    + crate::doc_layout::TABLE_CELL_PADDING)
            + 0.05,
        1,
    );
    let pieces: Vec<_> = pages
        .pages()
        .iter()
        .flat_map(|p| &p.slices)
        .filter(|s| s.block == id)
        .flat_map(|s| s.table_pieces.as_ref().unwrap())
        .flat_map(|p| &p.cells)
        .flat_map(|c| &c.paragraphs)
        .map(|p| (p.paragraph, p.first_line, p.line_count))
        .collect();
    assert_eq!(pieces, vec![(0, 0, 3), (0, 3, 2)]);
}
#[test]
fn authored_cell_breaks_use_physical_pages_and_terminate_even_in_unsplittable_rows() {
    for can_split in [true, false] {
        let mut m = RichDocModel::new();
        let id = m.push_table(1, 1);
        assert!(m.set_table_row_can_split(0, 0, can_split));
        let cell = StyledParagraphCell {
            paras: vec![
                cell_paragraph(1, Default::default()),
                cell_paragraph(
                    1,
                    ParagraphPagination {
                        page_break_before: true,
                        ..Default::default()
                    },
                ),
            ],
            ..Default::default()
        };
        assert!(m.set_table_cell(0, openapp_model::CellAddr::new(0, 0), cell));
        let index = prepared(&m, 300.0);
        let pages = carve(&index, 200.0, 2);
        assert_eq!(pages.pages().len(), 2);
        for (page, expected) in pages.pages().iter().zip([0, 1]) {
            let slice = page.slices.iter().find(|s| s.block == id).unwrap();
            assert_eq!(slice.column, 0);
            let p = &slice.table_pieces.as_ref().unwrap()[0].cells[0].paragraphs;
            assert_eq!(p.len(), 1);
            assert_eq!(p[0].paragraph, expected);
        }
    }
}

#[test]
fn authored_cell_break_retains_its_own_before_spacing() {
    let mut m = RichDocModel::new();
    let id = m.push_table(1, 1);
    let mut second = cell_paragraph(
        1,
        ParagraphPagination {
            page_break_before: true,
            ..Default::default()
        },
    );
    second.props.spacing.before = 7.0;
    let cell = StyledParagraphCell {
        paras: vec![cell_paragraph(1, Default::default()), second],
        ..Default::default()
    };
    assert!(m.set_table_cell(0, openapp_model::CellAddr::new(0, 0), cell));
    let index = prepared(&m, 600.0);
    let pages = carve(&index, 200.0, 1);
    let slice = pages.pages()[1]
        .slices
        .iter()
        .find(|s| s.block == id)
        .unwrap();
    let paragraph = &slice.table_pieces.as_ref().unwrap()[0].cells[0].paragraphs[0];
    assert_eq!(paragraph.paragraph, 1);
    assert_eq!(paragraph.destination_y, 7.0);
}
#[test]
fn direct_neutral_controls_override_named_defaults_and_roundtrip_history() {
    let mut m = RichDocModel::new();
    let id = m.push_paragraph_with_breaks(
        "heading",
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    let policy = ParagraphPagination {
        keep_with_next: true,
        keep_together: true,
        orphan_lines: 3,
        widow_lines: 4,
        page_break_before: true,
    };
    let style = m
        .create_paragraph_style(crate::DocParagraphStyle {
            name: "Kept".into(),
            paragraph: (crate::ParagraphProps::default()).with_pagination(policy),
            character: RichStyle::plain(),
            tab_stops: Default::default(),
        })
        .unwrap();
    let selection = crate::DocSelection {
        caret: crate::DocAddress::Document {
            block: id,
            pos: crate::BytePos(0),
            affinity: crate::Affinity::Downstream,
        },
        anchor: None,
    };
    m.bind_paragraph_style(selection, Some(&style)).unwrap();
    let mut history = crate::DocHistory::new();
    history.snapshot(
        &m,
        crate::DocCaret::start(),
        crate::SnapshotSource::Structural,
    );
    assert!(m.edit_paragraphs(selection, crate::DocParagraphEdit::KeepWithNext(false)));
    assert!(m.edit_paragraphs(selection, crate::DocParagraphEdit::OrphanLines(0)));
    let mut direct = policy;
    direct.keep_with_next = false;
    direct.orphan_lines = 1;
    assert_eq!(m.paragraph(0).effective_props().pagination, direct);
    let version = m.version();
    assert!(!m.edit_paragraphs(selection, crate::DocParagraphEdit::KeepWithNext(false)));
    assert_eq!(m.version(), version);
    history.undo(&mut m, crate::DocCaret::start()).unwrap();
    assert_eq!(m.paragraph(0).effective_props().pagination, policy);
    history.redo(&mut m, crate::DocCaret::start()).unwrap();
    assert_eq!(m.paragraph(0).effective_props().pagination, direct);
    m.clear_paragraph_direct(selection).unwrap();
    assert_eq!(m.paragraph(0).effective_props().pagination, policy);
}
#[cfg(feature = "skia")]
#[test]
fn tall_inline_object_uses_actual_native_heights_without_remeasurement() {
    struct Objects(std::cell::Cell<usize>);
    impl crate::DocObjectRenderer for Objects {
        fn measure(&self, _: &dyn std::any::Any, _: &crate::ObjectMeasureCtx) -> openapp_geo::Size {
            self.0.set(self.0.get() + 1);
            openapp_geo::Size {
                width: 20.0,
                height: 80.0,
            }
        }
        fn paint(
            &self,
            _: &dyn std::any::Any,
            _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Local>,
        ) {
        }
    }
    let mut m = RichDocModel::new();
    let id = m.push_paragraph_with_breaks(
        "small\n\t\nsmall\nsmall\nsmall",
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    let (_, object) = m.insert_object(
        crate::DocCaret {
            block: 0,
            pos: crate::BytePos(7),
        },
        std::rc::Rc::new(()),
    );
    set(
        &mut m,
        0,
        ParagraphPagination {
            orphan_lines: 2,
            widow_lines: 2,
            ..Default::default()
        },
    );
    let selection = crate::DocSelection {
        caret: crate::DocAddress::Document {
            block: id,
            pos: crate::BytePos(0),
            affinity: crate::Affinity::Downstream,
        },
        anchor: None,
    };
    m.set_paragraph_tabs(
        selection,
        Some(crate::ParagraphTabs::new(
            [crate::TabStop {
                position: 60.0,
                alignment: crate::TabAlignment::Leading,
                leader: crate::TabLeader::Dots,
            }],
            None,
        )),
    )
    .unwrap();
    let renderer = Objects(std::cell::Cell::new(0));
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout_with_renderers(&m, &base(), 600.0, None, Some(&renderer));
    let native = index.entries()[0].shaped().unwrap();
    assert_eq!(native.line_count(), 5);
    assert!(native.line_box(1).1 > native.line_box(0).1 * 3.0);
    let height = native.line_box(1).0 + native.line_box(1).1 + 0.05;
    let pages = carve(&index, height, 1);
    assert_eq!(windows(&pages, id), vec![(0, 0, 2, 0), (1, 2, 3, 0)]);
    assert_eq!(index.entries()[0].object_ids, vec![object]);
    assert_eq!(renderer.0.get(), 1);
}

#[test]
fn forced_break_at_table_start_overrides_a_preceding_heading_keep() {
    let mut m = RichDocModel::new();
    m.push_paragraph_with_breaks(
        &lines(5),
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    let heading = m.push_paragraph_with_breaks(
        "heading",
        RichStyle::plain(),
        crate::DocStoredParagraphBreaks::Preserve,
    );
    set(
        &mut m,
        1,
        ParagraphPagination {
            keep_with_next: true,
            ..Default::default()
        },
    );
    let table = m.push_table(1, 1);
    let cell = StyledParagraphCell {
        paras: vec![cell_paragraph(
            1,
            ParagraphPagination {
                page_break_before: true,
                ..Default::default()
            },
        )],
        ..Default::default()
    };
    assert!(m.set_table_cell(2, openapp_model::CellAddr::new(0, 0), cell));
    let index = prepared(&m, 600.0);
    let pages = carve(&index, line_height(&index) * 6.0 + 0.05, 1);
    assert_eq!(windows(&pages, heading)[0].0, 0);
    assert_eq!(windows(&pages, table)[0].0, 1);
    assert_eq!(pages.pages().len(), 2);
}
