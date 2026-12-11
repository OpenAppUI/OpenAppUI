//! The actual original alignment overflow participates in page convergence.
use super::*;
#[test]
fn native_alignment_fallback_is_recorded_on_its_consumption_page_while_a_neighbor_continues() {
    for (after, height) in [(f32::MAX, 100.0), (2_000_000.0, 100.0), (550.0, 10.0)] {
        let mut model = crate::RichDocModel::new();
        let id = model.push_table(1, 2);
        let mut neighbor = crate::StyledParagraphCell {
            props: Default::default(),
            paras: (0..12)
                .map(|n| crate::CellParagraph {
                    text: crate::StyledString::with_text(
                        format!("native {n}"),
                        crate::RichStyle::plain(),
                    ),
                    props: Default::default(),
                    formatting: Default::default(),
                })
                .collect(),
        };
        neighbor.paras.last_mut().unwrap().props.spacing.after = after;
        assert!(model.set_table_cell(0, openapp_model::CellAddr::new(0, 0), neighbor));
        let mut short = crate::StyledParagraphCell::with_text("short", crate::RichStyle::plain());
        short.props.vertical_align = crate::DocCellVerticalAlign::Bottom;
        assert!(model.set_table_cell(0, openapp_model::CellAddr::new(0, 1), short));
        model.push_paragraph("reachable", crate::RichStyle::plain());
        let version = model.version();
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(360.0)
            .with_page_height(height)
            .with_margin_top(0.0)
            .with_margin_bottom(0.0)
            .with_margin_left(0.0)
            .with_margin_right(0.0)
            .with_column_count(1)
            .with_column_gap(0.0);
        let mut index = DocLayoutIndex::new();
        index.set_block_gap(0.0);
        index.relayout(
            &model,
            &crate::TextStyle::plain(16.0, openapp_paint::Color::rgb(0, 0, 0)),
            setup.column_width(),
        );
        let mut pages = DocPageLayout::new();
        pages.try_paginate(&index, setup).unwrap();
        let events: Vec<_> = pages
            .pages()
            .iter()
            .enumerate()
            .flat_map(|(page, value)| {
                value
                    .table_progress
                    .alignment_fallbacks
                    .iter()
                    .map(move |event| (page, event))
            })
            .collect();
        assert_eq!(events.len(),1,"one actual noncollapsible alignment fallback survives independently of original row completion");
        assert_eq!(events[0].1 .0, id);
        assert_eq!(events[0].1 .1.row(), 0);
        assert!(
            !events[0].1 .1.complete(),
            "the other original native story continues after this event"
        );
        let actual = &pages.pages()[events[0].0];
        let mut omitted = actual.clone();
        omitted.table_progress.alignment_fallbacks.clear();
        assert!(
            !pages_equal(actual, &omitted),
            "native source progress cannot converge after erasing its actual alignment decision"
        );
        assert!(pages.pages().len() < 32);
        assert_eq!(model.version(), version);
        assert_eq!(
            model
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras
                .last()
                .unwrap()
                .props
                .spacing
                .after,
            after
        );
    }
}
