//! Real native committed-fragment paint, sparse resource and recovery controls.
use super::rda_wave_b_2c_snapshot_runtime::tests::render_snapshot_for_test;
use super::*;
use openapp_text::{
    CellParagraph, DocObjectRenderer, ObjectMeasureCtx, RichStyle, StyledParagraphCell,
    StyledString, TextStyle,
};
use std::{
    any::Any,
    collections::{HashMap, HashSet},
    rc::Weak,
};

const PURPLE: [u8; 4] = [170, 31, 223, 255];
fn setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(300.0)
        .with_page_height(140.0)
        .with_margin_top(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_margin_right(20.0)
        .with_column_count(1)
        .with_column_gap(0.0)
}
fn color(original: usize) -> [u8; 3] {
    [
        30 + (original * 7 % 190) as u8,
        35 + (original * 11 % 180) as u8,
        45 + (original * 13 % 170) as u8,
    ]
}
fn colored_model() -> RichDocModel {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    model.push_table(1, 2);
    assert!(model.set_page_setup(setup()));
    let paragraphs = (0..24)
        .map(|original| {
            let rgb = color(original);
            CellParagraph::default()
                .with_text(StyledString::with_text(
                    format!("M{original:02}"),
                    RichStyle::plain()
                        .with_bold(true)
                        .with_color(Some(Color::rgb(rgb[0], rgb[1], rgb[2]))),
                ))
                .unwrap()
        })
        .collect();
    assert!(model.set_table_cell(
        0,
        openapp_model::CellAddr::new(0, 0),
        StyledParagraphCell::default()
            .with_props(Default::default())
            .with_paras(paragraphs)
    ));
    assert!(model.set_table_cell(
        0,
        openapp_model::CellAddr::new(0, 1),
        StyledParagraphCell::with_text(
            "SHORT",
            RichStyle::plain().with_color(Some(Color::rgb(190, 33, 155)))
        )
    ));
    model
}
fn prepare(
    model: &RichDocModel,
    renderer: Option<&dyn DocObjectRenderer>,
) -> (DocLayoutIndex, DocPageLayout) {
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout_with_renderers(
        model,
        &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        model.page_setup().column_width(),
        None,
        renderer,
    );
    let mut pages = DocPageLayout::new();
    pages.try_paginate(&index, model.page_setup()).unwrap();
    (index, pages)
}
fn freeze(
    model: &RichDocModel,
    index: &DocLayoutIndex,
    pages: &DocPageLayout,
    range: std::ops::Range<usize>,
    renderer: Option<Rc<dyn DocObjectRenderer>>,
) -> DocContentSnapshot {
    DocContentSnapshot::from_prepared(
        model,
        index,
        pages,
        range,
        None,
        &openapp_style::defaults::rich_doc_area(&openapp_style::Theme::light()),
        &EmbedRendererRegistry::new(),
        renderer,
    )
    .expect("valid real native original-piece fixture")
}
fn raster(snapshot: Rc<DocContentSnapshot>, page: usize, tag: &str) -> Vec<u8> {
    let (frame, painted) =
        render_snapshot_for_test(snapshot, page, Rect::new(13.0, 17.0, 300.0, 140.0), tag);
    assert!(painted);
    frame
}
fn ink(frame: &[u8], rgb: [u8; 3]) -> usize {
    frame
        .chunks_exact(4)
        .filter(|pixel| pixel[..3] == rgb && pixel[3] == 255)
        .count()
}

#[test]
fn frozen_partial_row_paints_only_its_native_paragraph_windows_after_source_retirement() {
    openapp_widgets_testkit::on_main(|| {
        let (snapshot, included) = {
            let model = colored_model();
            let version = model.version();
            let (index, pages) = prepare(&model, None);
            assert!(pages.pages().len() > 3);
            let slice = &pages.pages()[1].slices[0];
            let included: HashSet<_> = slice
                .table_pieces
                .as_ref()
                .unwrap()
                .iter()
                .flat_map(|row| &row.cells)
                .filter(|cell| cell.cell.col == 0)
                .flat_map(|cell| &cell.paragraphs)
                .map(|paragraph| paragraph.paragraph)
                .collect();
            assert!(!included.is_empty() && !included.contains(&0));
            let frozen = freeze(&model, &index, &pages, 1..2, None);
            assert_eq!(model.version(), version);
            (Rc::new(frozen), included)
        };
        let first = raster(snapshot.clone(), 0, "f9c-frozen-source-windows");
        for original in 0..24 {
            let pixels = ink(&first, color(original));
            if included.contains(&original) {
                assert!(
                    pixels > 15,
                    "real original native glyph interiors {original}"
                );
            } else {
                assert_eq!(
                    pixels, 0,
                    "omitted original paragraph {original} cannot replay"
                );
            }
        }
        assert_eq!(
            ink(&first, [190, 33, 155]),
            0,
            "finished short neighbor remains blank"
        );
        let retired = raster(snapshot, 0, "f9c-frozen-source-windows-replay");
        assert_eq!(
            first, retired,
            "same detached native program after every source owner retired"
        );
    });
}

#[test]
fn explicit_native_piece_receipt_selects_original_paragraph_without_recarving() {
    openapp_widgets_testkit::on_main(|| {
        let model = colored_model();
        let (index, pages) = prepare(&model, None);
        let mut snapshot = freeze(&model, &index, &pages, 0..1, None);
        let piece = &mut snapshot.pages[0].slices[0].table_pieces.as_mut().unwrap()[0];
        for cell in &mut piece.cells {
            cell.paragraphs.clear();
        }
        piece.first = false;
        piece.last = false;
        piece.cells[0]
            .paragraphs
            .push(openapp_text::doc_page_layout::TableParagraphPiece::new(
                16, 0, 1, 0.0,
            ));
        drop(model);
        drop(index);
        drop(pages);
        let frame = raster(Rc::new(snapshot), 0, "f9c-independent-native-piece-input");
        assert!(ink(&frame, color(16)) > 15);
        for original in 0..24 {
            if original != 16 {
                assert_eq!(ink(&frame, color(original)), 0);
            }
        }
        assert_eq!(ink(&frame, [190, 33, 155]), 0);
    });
}

type ObjectCalls = Rc<RefCell<Vec<(u64, Rect<Local>)>>>;
struct RecordingObject(ObjectCalls);
fn full_local_slot(native: Rect<Local>) -> Rect<Local> {
    // The document callback frame is local to its full native reservation.
    // Its clip is inherited independently and never changes these dimensions.
    Rect::new(0.0, 0.0, native.size.width, native.size.height)
}
impl DocObjectRenderer for RecordingObject {
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        Size {
            width: 85.0,
            height: 30.0,
        }
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        self.0
            .borrow_mut()
            .push((*payload.downcast_ref::<u64>().unwrap(), bounds));
        ctx.painter.fill_rect(
            bounds,
            &Paint::Solid(Color::rgb(PURPLE[0], PURPLE[1], PURPLE[2])),
        );
    }
}
fn object_model() -> (RichDocModel, Vec<Weak<dyn Any>>, Vec<usize>) {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    model.push_table(1, 1);
    assert!(model.set_page_setup(setup()));
    let mut text = StyledString::new();
    let mut weak = Vec::new();
    let mut bytes = Vec::new();
    for ordinal in 0..12_u64 {
        let payload: Rc<dyn Any> = Rc::new(ordinal);
        weak.push(Rc::downgrade(&payload));
        let byte = text.as_str().len();
        bytes.push(byte);
        text.insert_object(BytePos(byte), payload);
    }
    assert!(model.set_table_cell(
        0,
        openapp_model::CellAddr::new(0, 0),
        StyledParagraphCell::default()
            .with_props(Default::default())
            .with_paras(vec![CellParagraph::default()
                .with_text(text)
                .expect("control originals hold no separator")])
    ));
    (model, weak, bytes)
}

#[test]
fn later_original_object_ordinals_keep_full_native_callback_slots_and_sparse_payload_lifetimes() {
    openapp_widgets_testkit::on_main(|| {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let (snapshot, weak, included, slots) = {
            let (model, weak, bytes) = object_model();
            let renderer: Rc<dyn DocObjectRenderer> = Rc::new(RecordingObject(calls.clone()));
            let (index, pages) = prepare(&model, Some(renderer.as_ref()));
            assert!(pages.pages().len() > 2);
            let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
                panic!("real native table")
            };
            let native = &rows[0].cells[0].paras[0].shaped;
            assert!(native.line_count() > 2);
            let slice = &pages.pages()[1].slices[0];
            let mut included = HashSet::new();
            for row in slice.table_pieces.as_ref().unwrap() {
                for cell in &row.cells {
                    for paragraph in &cell.paragraphs {
                        for line in
                            paragraph.first_line..paragraph.first_line + paragraph.line_count
                        {
                            let range = native.line_range(line);
                            included.extend(bytes.iter().enumerate().filter_map(
                                |(ordinal, byte)| range.contains(byte).then_some(ordinal as u64),
                            ));
                        }
                    }
                }
            }
            assert!(!included.is_empty() && !included.contains(&0));
            let slots: HashMap<_, _> = included
                .iter()
                .map(|ordinal| {
                    (
                        *ordinal,
                        full_local_slot(native.placeholder_rects()[*ordinal as usize]),
                    )
                })
                .collect();
            (
                Rc::new(freeze(&model, &index, &pages, 1..2, Some(renderer))),
                weak,
                included,
                slots,
            )
        };
        openapp_signals::SignalRuntime::drain_graveyard();
        for (ordinal, payload) in weak.iter().enumerate() {
            assert_eq!(
                payload.upgrade().is_some(),
                included.contains(&(ordinal as u64))
            );
        }
        calls.borrow_mut().clear();
        let frame = raster(snapshot.clone(), 0, "f9c-sparse-original-object-ordinals");
        let actual = calls.borrow().clone();
        assert!(!actual.is_empty());
        assert_eq!(
            actual
                .iter()
                .map(|(ordinal, _)| *ordinal)
                .collect::<HashSet<_>>(),
            included
        );
        eprintln!("F9C_SPARSE_NATIVE_FULL_SLOTS actual={actual:?} native_oracle={slots:?}");
        assert_eq!(
            actual.len(),
            included.len(),
            "each included original object receives exactly one callback on this native page"
        );
        for (ordinal, bounds) in &actual {
            assert_eq!(Some(bounds),slots.get(ordinal),
                "physical clips never shrink the original full native callback slot, ordinal={ordinal}");
        }
        assert!(
            frame
                .chunks_exact(4)
                .filter(|pixel| *pixel == PURPLE)
                .count()
                > 1000
        );
        drop(snapshot);
        openapp_signals::SignalRuntime::drain_graveyard();
        assert!(weak.iter().all(|payload| payload.upgrade().is_none()));
    });
}

fn full_snapshot_callback_windows(repeat_header: bool) {
    openapp_widgets_testkit::on_main(move || {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let (snapshot, weak, expected, slots) = {
            let (mut model, mut weak, _) = object_model();
            if repeat_header {
                let body = model.block(0).as_table().unwrap().cell_or_default(0, 0);
                let mut replacement = RichDocModel::new();
                replacement.push_table(2, 1);
                assert!(replacement.set_page_setup(setup()));
                assert!(replacement.set_table_cell(0, openapp_model::CellAddr::new(1, 0), body));
                let mut header = StyledParagraphCell::default();
                let payload: Rc<dyn Any> = Rc::new(99_u64);
                weak.push(Rc::downgrade(&payload));
                header.paras[0].text.insert_object(BytePos(0), payload);
                assert!(replacement.set_table_cell(0, openapp_model::CellAddr::new(0, 0), header));
                assert!(replacement.set_table_header_rows(0, 1));
                assert!(replacement.set_table_row_can_split(0, 0, false));
                model = replacement;
            }
            let renderer: Rc<dyn DocObjectRenderer> = Rc::new(RecordingObject(calls.clone()));
            let (index, pages) = prepare(&model, Some(renderer.as_ref()));
            assert!(pages.pages().len() > 2);
            if repeat_header {
                assert!(pages.pages()[1].slices[0].repeated_table_rows.is_some());
            }
            let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
                panic!("real native table")
            };
            let table = model.block(0).as_table().unwrap();
            let mut expected = Vec::new();
            let mut slots = HashMap::new();
            for (row, prepared) in rows.iter().enumerate() {
                for (column, cell) in prepared.cells.iter().enumerate() {
                    let original = table.cell_or_default(row as u32, column as u32);
                    for (paragraph, source) in cell.paras.iter().enumerate() {
                        for (ordinal, (_, _, payload)) in
                            original.paras[paragraph].text.objects().enumerate()
                        {
                            let id = *payload.downcast_ref::<u64>().unwrap();
                            assert!(slots
                                .insert(
                                    id,
                                    full_local_slot(source.shaped.placeholder_rects()[ordinal])
                                )
                                .is_none());
                        }
                    }
                }
            }
            for page in pages.pages() {
                let mut ids = HashSet::new();
                for slice in &page.slices {
                    if let Some(prefix) = slice.repeated_table_rows.as_ref() {
                        for row in prefix.clone() {
                            for column in 0..table.cols() {
                                let cell = table.cell_or_default(row as u32, column);
                                for paragraph in &cell.paras {
                                    ids.extend(paragraph.text.objects().map(|(_, _, payload)| {
                                        *payload.downcast_ref::<u64>().unwrap()
                                    }));
                                }
                            }
                        }
                    }
                    if let Some(pieces) = slice.table_pieces.as_ref() {
                        for piece in pieces {
                            for cell in &piece.cells {
                                for window in &cell.paragraphs {
                                    let original =
                                        table.cell_or_default(cell.cell.row, cell.cell.col);
                                    let native = &rows[cell.cell.row as usize].cells
                                        [cell.cell.col as usize]
                                        .paras[window.paragraph]
                                        .shaped;
                                    for (_, byte, payload) in
                                        original.paras[window.paragraph].text.objects()
                                    {
                                        if (window.first_line
                                            ..window.first_line + window.line_count)
                                            .any(|line| native.line_range(line).contains(&byte.0))
                                        {
                                            ids.insert(*payload.downcast_ref::<u64>().unwrap());
                                        }
                                    }
                                }
                            }
                        }
                    } else if let Some(assigned) = slice.table_rows.as_ref() {
                        for row in assigned.clone() {
                            for column in 0..table.cols() {
                                let cell = table.cell_or_default(row as u32, column);
                                for paragraph in &cell.paras {
                                    ids.extend(paragraph.text.objects().map(|(_, _, payload)| {
                                        *payload.downcast_ref::<u64>().unwrap()
                                    }));
                                }
                            }
                        }
                    }
                }
                expected.push(ids);
            }
            assert!(
                expected.iter().filter(|ids| !ids.is_empty()).count() > 1,
                "native source objects occupy multiple actual fixed pages"
            );
            let source_count = pages.pages().len();
            (
                Rc::new(freeze(
                    &model,
                    &index,
                    &pages,
                    0..source_count,
                    Some(renderer),
                )),
                weak,
                expected,
                slots,
            )
        };
        openapp_signals::SignalRuntime::drain_graveyard();
        assert!(
            weak.iter().all(|payload| payload.upgrade().is_some()),
            "full snapshot legitimately retains the requested-page UNION"
        );
        let mut body_seen = HashSet::new();
        for (page, wanted) in expected.iter().enumerate() {
            calls.borrow_mut().clear();
            let frame = raster(
                snapshot.clone(),
                page,
                &format!("f9c-full-snapshot-callback-windows-header{repeat_header}-page{page}"),
            );
            let actual = calls.borrow().clone();
            let ids = actual.iter().map(|(id, _)| *id).collect::<HashSet<_>>();
            assert_eq!(
                &ids, wanted,
                "resource UNION must not invoke callbacks from another native window"
            );
            eprintln!("F9C_FULL_NATIVE_WINDOWS header={repeat_header} page={page} wanted={wanted:?} actual={actual:?} native_oracle={slots:?}");
            assert_eq!(
                actual.len(),
                wanted.len(),
                "each original member receives exactly one callback on page={page}"
            );
            for (id, bounds) in &actual {
                assert_eq!(
                    Some(bounds),
                    slots.get(id),
                    "callback keeps its complete original native slot on page={page}, id={id}"
                );
            }
            for id in ids {
                if id != 99 {
                    assert!(
                        body_seen.insert(id),
                        "body source object cannot replay on another page"
                    );
                }
            }
            let purple = frame
                .chunks_exact(4)
                .filter(|pixel| *pixel == PURPLE)
                .count();
            if wanted.is_empty() {
                assert!(
                    actual.is_empty(),
                    "an independently empty native window invokes zero callbacks"
                );
                assert_eq!(
                    purple, 0,
                    "an independently empty native window paints zero purple pixels"
                );
            } else {
                assert!(
                    purple > 1000,
                    "nonempty native original window has real object ink"
                );
            }
        }
        assert_eq!(body_seen, (0..12_u64).collect::<HashSet<_>>());
        drop(snapshot);
        openapp_signals::SignalRuntime::drain_graveyard();
        assert!(weak.iter().all(|payload| payload.upgrade().is_none()));
    });
}
#[test]
fn full_snapshot_same_paragraph_callbacks_match_only_each_native_split_window() {
    full_snapshot_callback_windows(false);
}
#[test]
fn full_snapshot_repeated_prefix_and_split_body_callbacks_keep_exact_source_membership() {
    full_snapshot_callback_windows(true);
}

#[test]
fn authored_bottom_and_shared_edges_use_the_physical_continuation_band() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = colored_model();
        let solid = |width, color| openapp_text::DocCellBorder::Solid { width, color };
        assert!(model.set_table_cell_props(
            0,
            openapp_model::CellAddr::new(0, 0),
            openapp_text::DocCellProps::default()
                .with_fill(Some(Color::rgb(240, 190, 30)))
                .with_borders(
                    openapp_text::DocCellBorders::default()
                        .with_bottom(solid(4.0, Color::rgb(173, 33, 211)))
                        .with_right(solid(4.0, Color::rgb(220, 14, 7)))
                )
        ));
        assert!(model.set_table_cell_props(
            0,
            openapp_model::CellAddr::new(0, 1),
            openapp_text::DocCellProps::default()
                .with_fill(Some(Color::rgb(21, 167, 73)))
                .with_borders(
                    openapp_text::DocCellBorders::default()
                        .with_bottom(solid(4.0, Color::rgb(173, 33, 211)))
                        .with_left(solid(8.0, Color::rgb(13, 67, 221)))
                )
        ));
        let (index, pages) = prepare(&model, None);
        let slice = &pages.pages()[1].slices[0];
        let height = slice.height;
        assert!(height <= 100.5);
        let frozen = Rc::new(freeze(&model, &index, &pages, 1..2, None));
        drop(model);
        drop(index);
        drop(pages);
        let frame = raster(frozen, 0, "f9c-native-physical-piece-edges");
        let pixel = |x: usize, y: usize| &frame[4 * (y * 340 + x)..4 * (y * 340 + x) + 4];
        assert_eq!(
            pixel(93, (37.0 + height - 2.0).floor() as usize),
            [173, 33, 211, 255]
        );
        assert_eq!(pixel(163, 57), [13, 67, 221, 255]);
        assert_eq!(pixel(200, 57), [21, 167, 73, 255]);
    });
}

fn malformed_piece_refuses_and_recovers(wrong_cell: bool) {
    openapp_widgets_testkit::on_main(move || {
        let (model, weak, _) = object_model();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let renderer = RecordingObject(calls.clone());
        let (index, pages) = prepare(&model, Some(&renderer));
        let entry = &index.entries()[0];
        let version = model.version();
        let counts: Vec<_> = weak.iter().map(Weak::strong_count).collect();
        let mut malformed = pages.pages()[1..2].to_vec();
        let cell = &mut malformed[0].slices[0].table_pieces.as_mut().unwrap()[0].cells[0];
        if wrong_cell {
            cell.cell = openapp_model::CellAddr::new(1, 0);
        } else {
            cell.paragraphs[0].line_count = usize::MAX;
        }
        let rejected = ContentResources::for_pages(&model, 0, entry, &malformed);
        assert!(
            matches!(rejected,Err(openapp_text::PageRegionLayoutError::InvalidTableProgress {block,row:0}) if block==entry.id)
        );
        assert_eq!(
            weak.iter().map(Weak::strong_count).collect::<Vec<_>>(),
            counts
        );
        assert!(calls.borrow().is_empty());
        assert_eq!(model.version(), version);
        let valid = ContentResources::for_pages(&model, 0, entry, &pages.pages()[1..2])
            .expect("same native source recovers");
        drop(valid);
        assert_eq!(
            weak.iter().map(Weak::strong_count).collect::<Vec<_>>(),
            counts
        );
    });
}
#[test]
fn malformed_original_cell_address_is_rejected_before_payload_acquisition_and_recovers() {
    malformed_piece_refuses_and_recovers(true);
}
#[test]
fn overflowing_native_window_is_rejected_before_payload_acquisition_and_recovers() {
    malformed_piece_refuses_and_recovers(false);
}

#[path = "f9e_alignment_native_controls.rs"]
mod alignment;

#[path = "f9d_merged_snapshot_matrix.rs"]
mod merged;
