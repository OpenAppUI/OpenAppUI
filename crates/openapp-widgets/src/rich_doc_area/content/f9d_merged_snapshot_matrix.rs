//! Real merged native fragments, source payload lifetime and detached replay.
use super::*;
use openapp_geo::LayoutDirection;
use openapp_model::{CellAddr, CellRect};
use openapp_text::{DocCellBorder, DocCellBorders, DocCellProps, DocCellVerticalAlign};

type MergedObjectModel = (
    RichDocModel,
    Vec<Weak<dyn Any>>,
    Weak<dyn Any>,
    Weak<dyn Any>,
);
fn merged_object_model() -> MergedObjectModel {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    model.push_table(4, 3);
    assert!(model.set_page_setup(
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(150.0)
            .with_page_height(110.0)
            .with_margin_top(5.0)
            .with_margin_bottom(5.0)
            .with_margin_left(5.0)
            .with_margin_right(5.0)
            .with_column_count(2)
            .with_column_gap(10.0)
    ));
    let mut paragraphs = Vec::new();
    let mut weak = Vec::new();
    for original in 0..18_u64 {
        let payload: Rc<dyn Any> = Rc::new(original);
        weak.push(Rc::downgrade(&payload));
        let mut text = StyledString::new();
        text.insert_object(BytePos(0), payload);
        paragraphs.push(
            CellParagraph::default()
                .with_text(text)
                .expect("matrix originals hold no separator"),
        );
    }
    assert!(model.set_table_cell(
        0,
        CellAddr::new(1, 0),
        StyledParagraphCell::default()
            .with_props(
                DocCellProps::default()
                    .with_fill(Some(Color::rgb(229, 239, 247)))
                    .with_vertical_align(DocCellVerticalAlign::Center)
                    .with_borders(
                        DocCellBorders::default()
                            .with_bottom(DocCellBorder::Solid {
                                color: Color::rgb(21, 171, 47),
                                width: 3.0
                            })
                            .with_right(DocCellBorder::Solid {
                                color: Color::rgb(211, 31, 37),
                                width: 2.0
                            })
                    )
            )
            .with_paras(paragraphs)
    ));
    let header: Rc<dyn Any> = Rc::new(99_u64);
    let header_weak = Rc::downgrade(&header);
    let mut header_cell = StyledParagraphCell::default();
    header_cell.paras[0].text.insert_object(BytePos(0), header);
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), header_cell));
    let hidden: Rc<dyn Any> = Rc::new(555_u64);
    let hidden_weak = Rc::downgrade(&hidden);
    let mut covered = StyledParagraphCell::default();
    covered.paras[0].text.insert_object(BytePos(0), hidden);
    assert!(model.set_table_cell(0, CellAddr::new(2, 1), covered));
    for row in 1..4 {
        assert!(model.set_table_cell(
            0,
            CellAddr::new(row, 2),
            StyledParagraphCell::with_text(format!("n{row}"), RichStyle::plain())
        ));
    }
    assert!(model.merge_table_cells(0, CellRect::new(0, 0, 0, 2)));
    assert!(model.merge_table_cells(0, CellRect::new(1, 0, 2, 1)));
    assert!(model.set_table_header_rows(0, 1));
    assert!(model.set_table_row_can_split(0, 0, false));
    (model, weak, header_weak, hidden_weak)
}
fn merged_prepare(
    model: &RichDocModel,
    renderer: &dyn DocObjectRenderer,
    rtl: bool,
) -> (DocLayoutIndex, DocPageLayout) {
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.set_window_direction(if rtl {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    });
    index.relayout_with_renderers(
        model,
        &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        model.page_setup().column_width(),
        None,
        Some(renderer),
    );
    let mut pages = DocPageLayout::new();
    pages.try_paginate(&index, model.page_setup()).unwrap();
    (index, pages)
}
fn page_objects(page: &openapp_text::PageAssignment) -> HashSet<u64> {
    let mut wanted = HashSet::new();
    for slice in &page.slices {
        if slice
            .repeated_table_rows
            .as_ref()
            .is_some_and(|range| range.contains(&0))
        {
            wanted.insert(99);
        }
        for row in slice.table_pieces.as_ref().into_iter().flatten() {
            for cell in &row.cells {
                if cell.cell == CellAddr::new(0, 0) && !cell.paragraphs.is_empty() {
                    wanted.insert(99);
                }
                if cell.cell == CellAddr::new(1, 0) {
                    wanted.extend(cell.paragraphs.iter().map(|window| window.paragraph as u64));
                }
            }
        }
    }
    wanted
}
fn merged_raster(snapshot: Rc<DocContentSnapshot>, page: usize, zoom: f32, tag: &str) -> Vec<u8> {
    let (frame, painted) = render_snapshot_for_test(
        snapshot,
        page,
        Rect::new(13.0, 17.0, 150.0 * zoom, 110.0 * zoom),
        tag,
    );
    assert!(painted);
    frame
}
#[test]
fn later_merged_source_band_retains_only_its_original_objects_after_all_source_owners_retire() {
    openapp_widgets_testkit::on_main(|| {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let (snapshot, weak, header, hidden, wanted) = {
            let (model, weak, header, hidden) = merged_object_model();
            let version = model.version();
            let renderer: Rc<dyn DocObjectRenderer> = Rc::new(RecordingObject(calls.clone()));
            let (index, pages) = merged_prepare(&model, renderer.as_ref(), false);
            let page = pages
                .pages()
                .iter()
                .enumerate()
                .skip(1)
                .find_map(|(at, page)| {
                    page.slices
                        .iter()
                        .any(|slice| {
                            slice.table_pieces.as_ref().is_some_and(|rows| {
                                rows.iter().any(|row| {
                                    row.row == 2
                                        && row.cells.iter().any(|cell| {
                                            cell.cell == CellAddr::new(1, 0)
                                                && !cell.paragraphs.is_empty()
                                        })
                                })
                            })
                        })
                        .then_some(at)
                })
                .unwrap();
            assert!(
                page > 0,
                "the real canonical merged source continues through a later covered-row page"
            );
            let wanted = page_objects(&pages.pages()[page]);
            assert!(wanted.contains(&99));
            assert!(wanted.iter().any(|object| *object < 18));
            assert!(!wanted.contains(&555));
            let snapshot = freeze(&model, &index, &pages, page..page + 1, Some(renderer));
            assert_eq!(model.version(), version);
            (Rc::new(snapshot), weak, header, hidden, wanted)
        };
        openapp_signals::SignalRuntime::drain_graveyard();
        for (index, payload) in weak.iter().enumerate() {
            assert_eq!(
                payload.upgrade().is_some(),
                wanted.contains(&(index as u64))
            );
        }
        assert!(header.upgrade().is_some());
        assert!(hidden.upgrade().is_none());
        calls.borrow_mut().clear();
        let first = merged_raster(snapshot.clone(), 0, 2.0, "f9d-merged-retired-sparse-zoom2");
        let actual = calls.borrow().clone();
        assert_eq!(
            actual.iter().map(|(id, _)| *id).collect::<HashSet<_>>(),
            wanted
        );
        assert_eq!(actual.iter().filter(|(id,_)|*id<18).count(),wanted.iter().filter(|id|**id<18).count(),
            "one callback per original body object; header copies remain independent column occurrences");
        for (_, slot) in actual {
            assert_eq!(slot, Rect::new(0.0, 0.0, 85.0, 30.0));
        }
        assert!(first.chunks_exact(4).any(|pixel| pixel == PURPLE));
        calls.borrow_mut().clear();
        assert_eq!(
            first,
            merged_raster(snapshot.clone(), 0, 2.0, "f9d-merged-retired-sparse-replay")
        );
        drop(snapshot);
        openapp_signals::SignalRuntime::drain_graveyard();
        assert!(weak.iter().all(|payload| payload.upgrade().is_none()));
        assert!(header.upgrade().is_none());
    });
}
#[test]
fn merged_full_native_snapshot_repeats_only_header_objects_and_preserves_full_slots_under_rtl_and_zoom(
) {
    openapp_widgets_testkit::on_main(|| {
        for rtl in [false, true] {
            for zoom in [1.0, 2.0] {
                let calls = Rc::new(RefCell::new(Vec::new()));
                let (mut model, _, _, _) = merged_object_model();
                let renderer: Rc<dyn DocObjectRenderer> = Rc::new(RecordingObject(calls.clone()));
                let (index, pages) = merged_prepare(&model, renderer.as_ref(), rtl);
                assert!(pages.pages().len() > 2);
                let expected: Vec<_> = pages.pages().iter().map(page_objects).collect();
                let snapshot = Rc::new(freeze(
                    &model,
                    &index,
                    &pages,
                    0..pages.pages().len(),
                    Some(renderer),
                ));
                assert!(model.unmerge_table_cell(0, CellAddr::new(2, 1)));
                drop(model);
                drop(index);
                drop(pages);
                let mut body_counts = HashMap::<u64, usize>::new();
                let mut repeated_headers = 0;
                for (page, wanted) in expected.iter().enumerate() {
                    calls.borrow_mut().clear();
                    let frame = merged_raster(
                        snapshot.clone(),
                        page,
                        zoom,
                        &format!("f9d-merged-full-rtl{rtl}-zoom{zoom}-page{page}"),
                    );
                    let actual = calls.borrow().clone();
                    assert_eq!(
                        actual.iter().map(|(id, _)| *id).collect::<HashSet<_>>(),
                        *wanted
                    );
                    assert!(!actual.iter().any(|(id, _)| *id == 555));
                    for (id, bounds) in actual {
                        assert_eq!(bounds, Rect::new(0.0, 0.0, 85.0, 30.0));
                        if id == 99 {
                            repeated_headers += 1;
                        } else {
                            *body_counts.entry(id).or_default() += 1;
                        }
                    }
                    if wanted.iter().any(|id| *id < 18) {
                        assert!(frame.chunks_exact(4).any(|pixel| pixel == PURPLE));
                    }
                }
                assert!(repeated_headers > 1);
                assert_eq!(body_counts.len(), 18);
                assert!(
                    body_counts.values().all(|count| *count == 1),
                    "every original merged object consumes its native source once"
                );
            }
        }
    });
}
#[test]
fn malformed_merged_source_band_is_rejected_before_payload_acquisition_and_valid_source_recovers() {
    openapp_widgets_testkit::on_main(|| {
        let (model, weak, _, _) = merged_object_model();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let renderer = RecordingObject(calls);
        let (index, pages) = merged_prepare(&model, &renderer, false);
        let page = pages
            .pages()
            .iter()
            .position(|page| {
                page.slices.iter().any(|slice| {
                    slice.table_pieces.as_ref().is_some_and(|rows| {
                        rows.iter().any(|row| {
                            row.row == 2
                                && row.cells.iter().any(|cell| {
                                    cell.cell == CellAddr::new(1, 0) && !cell.paragraphs.is_empty()
                                })
                        })
                    })
                })
            })
            .unwrap();
        let entry = &index.entries()[0];
        let counts: Vec<_> = weak.iter().map(Weak::strong_count).collect();
        for corruption in 0..3 {
            let mut bad = pages.pages()[page..page + 1].to_vec();
            let cell = bad[0]
                .slices
                .iter_mut()
                .flat_map(|slice| slice.table_pieces.as_mut().into_iter().flatten())
                .flat_map(|row| &mut row.cells)
                .find(|cell| cell.cell == CellAddr::new(1, 0) && !cell.paragraphs.is_empty())
                .unwrap();
            match corruption {
                0 => cell.band.as_mut().unwrap().height += 1.0,
                1 => cell.cell = CellAddr::new(2, 1),
                _ => cell.paragraphs.push(cell.paragraphs[0].clone()),
            }
            assert!(ContentResources::for_pages(&model, 0, entry, &bad).is_err());
            assert_eq!(
                weak.iter().map(Weak::strong_count).collect::<Vec<_>>(),
                counts
            );
        }
        let valid =
            ContentResources::for_pages(&model, 0, entry, &pages.pages()[page..page + 1]).unwrap();
        drop(valid);
        assert_eq!(
            weak.iter().map(Weak::strong_count).collect::<Vec<_>>(),
            counts
        );
    });
}

#[test]
fn merged_native_t_junction_suppresses_covered_edges_and_keeps_the_same_wider_border_under_rtl_and_zoom(
) {
    openapp_widgets_testkit::on_main(|| {
        for rtl in [false, true] {
            for zoom in [1.0, 2.0] {
                openapp_text::install_default_text_model_registry_factory();
                let mut model = RichDocModel::new();
                model.push_table(3, 2);
                assert!(model.set_page_setup(
                    (PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(150.0)
                        .with_page_height(110.0)
                        .with_margin_top(5.0)
                        .with_margin_bottom(5.0)
                        .with_margin_left(5.0)
                        .with_margin_right(5.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                for row in 0..3 {
                    assert!(model.resize_row(0, row, 25.0));
                }
                let blue = Color::rgb(61, 129, 207);
                let red = Color::rgb(211, 31, 37);
                let green = Color::rgb(21, 171, 47);
                assert!(model.set_table_cell_props(
                    0,
                    CellAddr::new(0, 0),
                    DocCellProps::default().with_fill(Some(blue))
                ));
                assert!(model.set_table_cell_props(
                    0,
                    CellAddr::new(0, 1),
                    DocCellProps::default().with_borders(DocCellBorders::default().with_bottom(
                        DocCellBorder::Solid {
                            color: red,
                            width: 4.0
                        }
                    ))
                ));
                assert!(model.set_table_cell_props(
                    0,
                    CellAddr::new(1, 1),
                    DocCellProps::default().with_borders(DocCellBorders::default().with_top(
                        DocCellBorder::Solid {
                            color: green,
                            width: 2.0
                        }
                    ))
                ));
                assert!(model.merge_table_cells(0, CellRect::new(0, 0, 1, 0)));
                let mut index = DocLayoutIndex::new();
                index.set_block_gap(0.0);
                index.set_window_direction(if rtl {
                    LayoutDirection::Rtl
                } else {
                    LayoutDirection::Ltr
                });
                index.relayout(
                    &model,
                    &TextStyle::plain(8.0, Color::rgb(0, 0, 0)),
                    model.page_setup().column_width(),
                );
                let mut pages = DocPageLayout::new();
                pages.try_paginate(&index, model.page_setup()).unwrap();
                assert_eq!(pages.pages().len(), 1);
                let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
                    panic!("actual native table")
                };
                let anchor = &rows[0].cells[0];
                let neighbor = &rows[0].cells[1];
                let x_anchor = (13.0
                    + (5.0 + anchor.display_x() + anchor.display_width() * 0.5) * zoom)
                    as usize;
                let x_neighbor = (13.0
                    + (5.0 + neighbor.display_x() + neighbor.display_width() * 0.5) * zoom)
                    as usize;
                let y = (17.0
                    + (5.0 + rows[0].top + rows[0].height + index.table_rule_width() * 0.5) * zoom)
                    as usize;
                let snapshot = Rc::new(freeze(&model, &index, &pages, 0..1, None));
                drop(model);
                drop(index);
                drop(pages);
                let frame = merged_raster(
                    snapshot,
                    0,
                    zoom,
                    &format!("f9d-merged-native-T-rtl{rtl}-zoom{zoom}"),
                );
                let at = |x: usize| &frame[(y * 340 + x) * 4..(y * 340 + x) * 4 + 4];
                assert_eq!(
                    at(x_anchor),
                    [61, 129, 207, 255],
                    "the covered internal original-row edge cannot cross merged fill"
                );
                assert_eq!(
                    at(x_neighbor),
                    [211, 31, 37, 255],
                    "same wider Solid wins at the neighboring T-junction segment"
                );
            }
        }
    });
}
