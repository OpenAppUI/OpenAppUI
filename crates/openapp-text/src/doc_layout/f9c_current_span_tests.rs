//! Outside native canonical-span and fixed-destination controls for C2b.
//! Unregistered/uncompiled/unexecuted; register privately only in final packet.
use super::*;
use crate::{
    doc_page_layout::{prepare_current_cell_windows, CurrentCellDestination, CurrentCellTerminal},
    BytePos, CellParagraph, DocPageLayout, PageSetup, ParagraphSpacing, RichStyle, StyledString,
    StyledTextModel,
};
use openapp_paint::Color;
use std::cell::Cell;

struct Objects {
    calls: Cell<usize>,
    configuration: u64,
}
impl DocObjectRenderer for Objects {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), self.configuration)
    }
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        self.calls.set(self.calls.get() + 1);
        Size {
            width: 40.0,
            height: 27.0,
        }
    }
    fn paint(
        &self,
        _: &dyn Any,
        _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
}
fn base() -> TextStyle {
    TextStyle::plain(16.0, Color::rgb(0, 0, 0))
}
fn cell(index: &DocLayoutIndex) -> &TableCellLayout {
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("actual native source table")
    };
    &rows[0].cells[0]
}
fn authored(before: f32, after: f32) -> ParagraphProps {
    ParagraphProps {
        spacing: ParagraphSpacing { before, after },
        ..Default::default()
    }
}
fn model(spacing: f32) -> RichDocModel {
    let mut model = RichDocModel::new();
    model.push_table(1, 1);
    let mut source = StyledParagraphCell::with_text("unchanged first", RichStyle::plain());
    source.paras[0].props = authored(7.0, spacing);
    let mut text = StyledString::with_text("before object and after", RichStyle::plain());
    text.insert_object(BytePos(7), Rc::new(1_u32));
    source.paras.push(CellParagraph {
        text,
        props: authored(4.0, spacing),
        formatting: Default::default(),
    });
    source.paras.push(CellParagraph {
        text: StyledString::with_text("unchanged last", RichStyle::plain()),
        props: authored(11.0, 13.0),
        formatting: Default::default(),
    });
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), source));
    model
}
fn native_span_matches_canonical(spacing: f32, configuration: u64, inserted: &str) {
    let source = model(spacing);
    let version = source.version();
    let objects = Objects {
        calls: Cell::new(0),
        configuration,
    };
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout_with_renderers(&source, &base(), 180.0, None, Some(&objects));
    let original = source.block(0).as_table().unwrap().cell_or_default(0, 0);
    let mut temporary = original.paras[1].text.clone();
    temporary.replace_styled(BytePos(0)..BytePos(0), inserted, RichStyle::plain());
    let before = objects.calls.get();
    let width = cell(&index).width - 2.0 * TABLE_CELL_PADDING;
    let shaped = Rc::new(index.layout_provisional_paragraph_formatted(
        &temporary,
        original.paras[1].props,
        &original.paras[1].formatting,
        &base(),
        width,
        Some(&objects),
    ));
    if configuration == u64::MAX {
        assert!(
            objects.calls.get() > before,
            "an actual MAX provisional preparation measures fresh"
        );
    }
    // The real owner restores committed preparation BEFORE accepting its map.
    index.relayout_with_renderers(&source, &base(), 180.0, None, Some(&objects));
    let accepted = cell(&index).clone();
    let committed_height = accepted.content_height;
    let current = accepted
        .with_current_native_paragraph(
            1,
            Rc::clone(&shaped),
            temporary.objects().map(|(_, byte, _)| byte.0).collect(),
        )
        .unwrap();
    assert_eq!(
        current.paras.len(),
        3,
        "preedit newline stays within its original paragraph ordinal"
    );
    for unchanged in [0, 2] {
        assert!(Rc::ptr_eq(
            &current.paras[unchanged].shaped,
            &accepted.paras[unchanged].shaped
        ));
    }
    assert!(Rc::ptr_eq(&current.paras[1].shaped, &shaped));
    assert_eq!(current.paras[1].object_ids, accepted.paras[1].object_ids);
    assert_eq!(
        current.paras[1].object_bytes,
        accepted.paras[1]
            .object_bytes
            .iter()
            .map(|byte| byte + inserted.len())
            .collect::<Vec<_>>()
    );
    let mut canonical = source.clone();
    let mut replacement = original;
    replacement.paras[1].text = temporary;
    assert!(canonical.set_table_cell(0, CellAddr::new(0, 0), replacement));
    let mut fresh = DocLayoutIndex::new();
    fresh.set_block_gap(0.0);
    fresh.relayout_with_renderers(&canonical, &base(), 180.0, None, Some(&objects));
    let expected = cell(&fresh);
    assert_eq!(current.content_height, expected.content_height);
    for (actual, reference) in current.paras.iter().zip(&expected.paras) {
        assert_eq!(
            (actual.y, actual.indent, actual.transition),
            (reference.y, reference.indent, reference.transition)
        );
        assert_eq!(actual.shaped.height(), reference.shaped.height());
        assert_eq!(actual.shaped.line_count(), reference.shaped.line_count());
        assert_eq!(
            actual.shaped.placeholder_rects(),
            reference.shaped.placeholder_rects()
        );
        for line in 0..actual.shaped.line_count() {
            assert_eq!(
                actual.shaped.line_range(line),
                reference.shaped.line_range(line)
            );
        }
    }
    assert_eq!(cell(&index).content_height, committed_height);
    assert_eq!(source.version(), version);
    let weak = Rc::downgrade(&shaped);
    drop(current);
    assert!(weak.upgrade().is_some());
    drop(shaped);
    assert!(
        weak.upgrade().is_none(),
        "last current-span/native owner retirement releases the original provisional Rc"
    );
}
#[test]
fn current_authored_span_matches_independent_fresh_native_cell() {
    native_span_matches_canonical(31.0, 0, "wide native composition ");
}
#[test]
fn current_max_spacing_and_provider_match_independent_fresh_native_cell() {
    native_span_matches_canonical(f32::MAX, u64::MAX, "wide native composition ");
}
#[test]
fn current_newline_preserves_original_paragraph_and_shifted_object_ordinal() {
    native_span_matches_canonical(31.0, 0, "WW\nZ");
}
fn paged_source() -> (RichDocModel, DocLayoutIndex, DocPageLayout) {
    let mut source = RichDocModel::new();
    source.push_table(1, 1);
    assert!(source.set_page_setup(PageSetup {
        page_width: 220.0,
        page_height: 100.0,
        margin_top: 10.0,
        margin_bottom: 10.0,
        margin_left: 10.0,
        margin_right: 10.0,
        ..Default::default()
    }));
    assert!(source.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("MMMM ".repeat(45), RichStyle::plain())
    ));
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(&source, &base(), 200.0);
    let mut pages = DocPageLayout::new();
    pages.try_paginate(&index, source.page_setup()).unwrap();
    assert!(pages.pages().len() > 2);
    (source, index, pages)
}
fn fixed(pages: &DocPageLayout) -> Vec<CurrentCellDestination> {
    pages
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .filter_map(|slice| slice.table_pieces.as_ref())
        .flatten()
        .filter(|row| row.row == 0)
        .map(|row| CurrentCellDestination {
            row_height: row.height,
        })
        .collect()
}
#[test]
fn terminal_current_window_owns_every_actual_native_line_once_on_fixed_destinations() {
    let (source, mut index, pages) = paged_source();
    let destinations = fixed(&pages);
    assert!(destinations.len() > 2);
    let text = StyledString::with_text("WWWW ".repeat(220), RichStyle::plain());
    let shaped =
        Rc::new(index.layout_provisional_paragraph(&text, Default::default(), &base(), 188.0));
    let count = shaped.line_count();
    index.relayout(&source, &base(), 200.0);
    let current = cell(&index)
        .with_current_native_paragraph(0, shaped, vec![])
        .unwrap();
    let prepared = prepare_current_cell_windows(
        index.entries()[0].id,
        CellAddr::new(0, 0),
        &current,
        &destinations,
    )
    .unwrap();
    assert_eq!(prepared.pieces.len(), destinations.len());
    assert_eq!(
        prepared.terminal,
        CurrentCellTerminal::OverflowOnce {
            destination: destinations.len() - 1
        }
    );
    let actual: Vec<_> = prepared
        .pieces
        .iter()
        .flat_map(|piece| &piece.paragraphs)
        .flat_map(|window| window.first_line..window.first_line + window.line_count)
        .collect();
    assert_eq!(
        actual,
        (0..count).collect::<Vec<_>>(),
        "no native tail is unplaced, duplicated or moved to a new page"
    );
    assert_eq!(
        fixed(&pages)
            .iter()
            .map(|slot| slot.row_height.to_bits())
            .collect::<Vec<_>>(),
        destinations
            .iter()
            .map(|slot| slot.row_height.to_bits())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        source
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        "MMMM ".repeat(45)
    );
}
#[test]
fn shortened_current_story_keeps_later_fixed_destinations_explicitly_empty() {
    let (source, mut index, pages) = paged_source();
    let destinations = fixed(&pages);
    let shaped = Rc::new(index.layout_provisional_paragraph(
        &StyledString::with_text("X", RichStyle::plain()),
        Default::default(),
        &base(),
        188.0,
    ));
    assert_eq!(shaped.line_count(), 1);
    index.relayout(&source, &base(), 200.0);
    let current = cell(&index)
        .with_current_native_paragraph(0, shaped, vec![])
        .unwrap();
    let prepared = prepare_current_cell_windows(
        index.entries()[0].id,
        CellAddr::new(0, 0),
        &current,
        &destinations,
    )
    .unwrap();
    assert_eq!(prepared.terminal, CurrentCellTerminal::Complete);
    assert_eq!(prepared.pieces.len(), destinations.len());
    assert_eq!(
        prepared.pieces[0]
            .paragraphs
            .iter()
            .map(|window| window.line_count)
            .sum::<usize>(),
        1
    );
    assert!(prepared
        .pieces
        .iter()
        .skip(1)
        .all(|piece| piece.paragraphs.is_empty()));
}

#[test]
fn current_original_cell_objects_exclude_native_tab_gaps_in_both_directions() {
    for direction in [crate::Direction::Ltr, crate::Direction::Rtl] {
        let mut source = model(4.0);
        let mut original = source.block(0).as_table().unwrap().cell_or_default(0, 0);
        original.paras[1].text.replace_styled(
            BytePos(0)..BytePos(0),
            "\t12.45 ",
            RichStyle::plain(),
        );
        original.paras[1].formatting.tab_stops = Some(crate::ParagraphTabs::new(
            [crate::TabStop {
                position: 80.0,
                alignment: crate::TabAlignment::Decimal('.'),
                leader: crate::TabLeader::Dots,
            }],
            None,
        ));
        assert!(source.set_table_cell(0, CellAddr::new(0, 0), original.clone()));
        let objects = Objects {
            calls: Cell::new(0),
            configuration: 0,
        };
        let mut index = DocLayoutIndex::new();
        index.set_window_direction(direction.into());
        index.relayout_with_renderers(&source, &base(), 180.0, None, Some(&objects));
        let mut temporary = original.paras[1].text.clone();
        temporary.replace_styled(BytePos(0)..BytePos(0), "é ", RichStyle::plain());
        let width = cell(&index).width - 2.0 * TABLE_CELL_PADDING;
        let shaped = Rc::new(index.layout_provisional_paragraph_formatted(
            &temporary,
            original.paras[1].props,
            &original.paras[1].formatting,
            &base(),
            width,
            Some(&objects),
        ));
        assert_eq!(shaped.authored_placeholder_rects().len(), 1);
        assert!(
            shaped.placeholder_rects().len() > 1,
            "real native paragraph contains an internal tab gap and original object"
        );
        index.relayout_with_renderers(&source, &base(), 180.0, None, Some(&objects));
        let accepted = cell(&index).clone();
        let before = objects.calls.get();
        let current=accepted.with_current_native_objects(1,Rc::clone(&shaped),
            temporary.objects().map(|(id,byte,_)|(id,byte.0)).collect())
            .expect("native tab gaps are not original objects and cannot reject the accepted cell composition");
        assert_eq!(
            objects.calls.get(),
            before,
            "current native admission never measures a second time"
        );
        assert_eq!(current.paras[1].object_ids, accepted.paras[1].object_ids);
        assert!(Rc::ptr_eq(&current.paras[1].shaped, &shaped));
        let mut canonical = source.clone();
        original.paras[1].text = temporary;
        assert!(canonical.set_table_cell(0, CellAddr::new(0, 0), original));
        let mut fresh = DocLayoutIndex::new();
        fresh.set_window_direction(direction.into());
        fresh.relayout_with_renderers(&canonical, &base(), 180.0, None, Some(&objects));
        assert_eq!(current.content_height, cell(&fresh).content_height);
        assert_eq!(
            current.paras[1].shaped.authored_placeholder_rects(),
            cell(&fresh).paras[1].shaped.authored_placeholder_rects()
        );
    }
}
