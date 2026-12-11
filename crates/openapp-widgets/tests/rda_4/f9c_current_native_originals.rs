//! Current native cell composition originals over fixed physical destinations.
//! Outside/unregistered/uncompiled/unexecuted; requires checked C1/C2a first.
use crate::common::{on_main, queue_ax_selection};
use openapp_geo::space::{Committed, Rect};
use openapp_geo::{Point, Rect as WindowRect, Size};
use openapp_model::CellAddr;
use openapp_platform::{headless::HeadlessHarness, UiEvent, WindowId};
use openapp_text::{
    Affinity, BlockId, BytePos, DocAddress, LaidOutParagraph, RichDocModel, RichStyle,
    SharedRichDocModel, StyledParagraphCell, TABLE_CELL_PADDING,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle, ScrollController};
use std::{any::Any, cell::RefCell, rc::Rc};

type Harness = HeadlessHarness<WidgetApp>;
struct Scene {
    h: Harness,
    model: SharedRichDocModel,
    handle: RichDocAreaHandle,
    controller: ScrollController,
    table: BlockId,
    source: String,
    ime: Rc<RefCell<Vec<WindowRect>>>,
}
#[derive(Debug, PartialEq)]
struct Placement {
    page: usize,
    block: BlockId,
    column: u32,
    first: usize,
    count: usize,
    rows: Option<std::ops::Range<usize>>,
    prefix: Option<std::ops::Range<usize>>,
    pieces: Option<Vec<openapp_text::doc_page_layout::TableRowPiece>>,
    height: u32,
    leading: u32,
    trailing: u32,
}
fn committed(scene: &Scene) -> Vec<Placement> {
    scene
        .handle
        .with_page_layout(|layout| {
            layout
                .pages()
                .iter()
                .enumerate()
                .flat_map(|(page, assignment)| {
                    assignment.slices.iter().map(move |slice| Placement {
                        page,
                        block: slice.block,
                        column: slice.column,
                        first: slice.first_line,
                        count: slice.line_count,
                        rows: slice.table_rows.clone(),
                        prefix: slice.repeated_table_rows.clone(),
                        pieces: slice.table_pieces.clone(),
                        height: slice.height.to_bits(),
                        leading: slice.leading.to_bits(),
                        trailing: slice.trailing.to_bits(),
                    })
                })
                .collect()
        })
        .unwrap()
}
fn read<R>(scene: &Scene, f: impl FnOnce(&RichDocArea) -> R) -> R {
    let runtime = scene.h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    f((arena.get(runtime.root().unwrap()).unwrap() as &dyn Any)
        .downcast_ref()
        .unwrap())
}
fn text(scene: &Scene) -> openapp_a11y::AxTextContent {
    let runtime = scene.h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    arena
        .get(runtime.root().unwrap())
        .unwrap()
        .accessibility_text()
        .unwrap()
}
fn card(scene: &Scene, page: usize) -> Rect<Committed> {
    read(scene, |area| {
        area.paged_page_card_rect_for_test(page).unwrap()
    })
}
fn scene() -> Scene {
    openapp_text::install_default_text_model_registry_factory();
    let source = "MMMM ".repeat(40);
    let mut model = RichDocModel::new();
    let table = model.push_table(1, 1);
    assert!(model.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text(&source, RichStyle::plain())
    ));
    assert!(model.set_page_setup(
        (openapp_text::PageSetup::default())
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
    ));
    model.push_paragraph("parked body", RichStyle::plain());
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true);
    let controller = area.controller().clone();
    let handle = area.handle();
    handle.set_spellcheck(false);
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height: 240.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    assert!(
        handle.page_count().unwrap() > 2,
        "actual C1 native table continuations must exist"
    );
    handle.scroll_to_page(0);
    h.tick_until_idle();
    let bounds = {
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        let tree = runtime.publish_full_ax_tree();
        tree.nodes
            .iter()
            .find(|(_, node)| {
                node.role() == accesskit::Role::Cell
                    && node.row_index() == Some(0)
                    && node.column_index() == Some(0)
            })
            .unwrap()
            .1
            .bounds()
            .unwrap()
    };
    h.click_at(Point::new(
        bounds.x0 as f32 + 40.0,
        bounds.y0 as f32 + TABLE_CELL_PADDING + 8.0,
    ));
    h.tick_until_idle();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
    );
    let ime = Rc::new(RefCell::new(Vec::new()));
    let sink = ime.clone();
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .bind_window_sink(Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer(Rc::new(move |event| {
                if let openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(value) = event {
                    sink.borrow_mut().push(value);
                }
                true
            })),
        ));
    Scene {
        h,
        model,
        handle,
        controller,
        table,
        source,
        ime,
    }
}
fn seat(scene: &mut Scene, byte: usize) {
    let surface = text(scene);
    let mut remaining = byte;
    let mut target = None;
    for (run, value) in surface.runs.iter().enumerate() {
        assert!(
            value.character_lengths.iter().all(|length| *length == 1),
            "ASCII native fixture has no described objects"
        );
        if remaining <= value.text.len() {
            target = Some(openapp_a11y::AxTextPosition::new(run, remaining));
            break;
        }
        remaining -= value.text.len();
    }
    let position = target.unwrap();
    let runtime = scene.h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    let root = runtime.root().unwrap();
    queue_ax_selection(runtime, root, position, position);
    scene.h.tick_until_idle();
    assert!(
        matches!(scene.handle.edit_state().selection.caret,DocAddress::Cell {pos,..}if pos.0==byte)
    );
}
#[derive(Clone)]
struct Destination {
    page: usize,
    first: usize,
    count: usize,
    x: f32,
    y: f32,
    height: f32,
}
fn destinations(scene: &Scene) -> Vec<Destination> {
    scene
        .handle
        .with_page_layout(|layout| {
            layout
                .pages()
                .iter()
                .enumerate()
                .flat_map(|(page, assignment)| {
                    let mut result = Vec::new();
                    for (slice, top) in assignment
                        .placed_slices()
                        .filter(|(slice, _)| slice.block == scene.table)
                    {
                        let column = assignment.column_rect(slice.column).unwrap();
                        for row in slice
                            .table_pieces
                            .as_ref()
                            .expect("actual native row pieces")
                        {
                            for cell in &row.cells {
                                for paragraph in &cell.paragraphs {
                                    assert_eq!(cell.cell, CellAddr::new(0, 0));
                                    assert_eq!(paragraph.paragraph, 0);
                                    result.push(Destination {
                                        page,
                                        first: paragraph.first_line,
                                        count: paragraph.line_count,
                                        x: column.origin.x + TABLE_CELL_PADDING,
                                        y: column.origin.y
                                            + top
                                            + row.top
                                            + TABLE_CELL_PADDING
                                            + paragraph.destination_y,
                                        height: row.height,
                                    });
                                }
                            }
                        }
                    }
                    result
                })
                .collect()
        })
        .unwrap()
}
fn current(scene: &Scene) -> Rc<LaidOutParagraph> {
    read(scene, |area| {
        area.preedit_paragraph_for_test()
            .expect("actual retained current native paragraph")
    })
}
fn expected_current_caret(
    scene: &Scene,
    shape: &LaidOutParagraph,
    byte: usize,
    fixed: &[Destination],
) -> (f32, f32, f32) {
    let height = shape.line_box(0).1;
    assert!(height > 0.0);
    assert!(
        (0..shape.line_count()).all(|line| (shape.line_box(line).1 - height).abs() < 0.01),
        "this independent oracle uses actual uniform native lines, not averaged geometry"
    );
    for destination in fixed.iter().take(fixed.len() - 1) {
        assert!(
            (destination.height - 2.0 * TABLE_CELL_PADDING - destination.count as f32 * height)
                .abs()
                < 0.01
        );
    }
    let line = (0..shape.line_count())
        .find(|line| shape.line_range(*line).contains(&byte))
        .unwrap_or(shape.line_count() - 1);
    let destination = fixed
        .iter()
        .rev()
        .find(|destination| destination.first <= line)
        .unwrap();
    let native = shape.caret_rect_at(BytePos(byte), Affinity::Downstream);
    let page = card(scene, destination.page);
    (
        page.origin.x + destination.x + native.origin.x,
        page.origin.y + scene.controller.offset_signal().peek().y + destination.y + native.origin.y
            - shape.line_box(destination.first).0,
        native.size.height.max(4.0),
    )
}

#[test]
fn terminal_cell_preedit_keeps_native_caret_ime_and_quiet_reveal_on_fixed_pages() {
    on_main(|| {
        let mut scene = scene();
        let end = scene.source.len();
        seat(&mut scene, end);
        let fixed = destinations(&scene);
        let last = fixed.last().unwrap();
        scene.handle.scroll_to_page(last.page);
        scene.h.tick_until_idle();
        let before = committed(&scene);
        let version = scene.model.revision();
        let parked = scene.handle.caret();
        let offset = scene.controller.offset_signal().peek();
        let preedit = "WWWWWW ".repeat(80);
        scene.ime.borrow_mut().clear();
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: preedit.clone(),
            cursor: Some((preedit.len(), preedit.len())),
        });
        scene.h.tick_until_idle();
        let shape = current(&scene);
        assert!(shape.line_count() > fixed.iter().map(|part| part.count).sum::<usize>() + 5);
        let expected = expected_current_caret(&scene, &shape, end + preedit.len(), &fixed);
        let paper = card(&scene, last.page);
        assert!(
            expected.1 > paper.origin.y + scene.controller.offset_signal().peek().y + 140.0 + 19.0
        );
        let actual = scene
            .handle
            .caret_rect_signal()
            .peek()
            .expect("valid off-clip native caret is not None");
        openapp_widgets_testkit::dump(&mut scene.h, "f9c-terminal-current-native-caret-original")
            .unwrap();
        assert!((actual.origin.x-expected.0).abs()<0.5&&(actual.origin.y-expected.1).abs()<0.5
            &&(actual.size.height-expected.2).abs()<0.5,
            "terminal current caret must use the final fixed native destination; actual={actual:?},expected={expected:?}");
        assert_eq!(
            scene.controller.offset_signal().peek(),
            offset,
            "an unrevealable native tail must not move scroll"
        );
        let runtime = scene.h.app().runtime(WindowId::MAIN).unwrap();
        let lifted = runtime
            .focused_caret_window_rect_for_test()
            .expect("true native CaretView survives ink clipping");
        assert_eq!(
            scene.ime.borrow().last(),
            Some(&lifted),
            "OS IME uses the ordinary runtime lift, never widget-origin fallback"
        );
        assert_eq!(
            text(&scene)
                .runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>(),
            scene.source.clone() + &preedit
        );
        assert_eq!(committed(&scene), before);
        assert_eq!(scene.model.revision(), version);
        assert_eq!(scene.handle.caret(), parked);
    });
}

#[test]
fn straddling_current_native_line_selects_one_real_fixed_destination() {
    on_main(|| {
        let mut scene = scene();
        let fixed = destinations(&scene);
        let surface = text(&scene);
        let cut = surface
            .runs
            .iter()
            .take(fixed[0].count)
            .map(|run| run.text.len())
            .sum::<usize>();
        assert!(cut > 1 && cut < scene.source.len());
        let insertion = cut - 1;
        seat(&mut scene, insertion);
        let before = committed(&scene);
        let version = scene.model.revision();
        let preedit = "WWWW";
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: preedit.into(),
            cursor: Some((4, 4)),
        });
        scene.h.tick_until_idle();
        let shape = current(&scene);
        let mapped_cut = cut + preedit.len();
        assert!(
            (0..shape.line_count()).any(|line| {
                let range = shape.line_range(line);
                range.start < mapped_cut && mapped_cut < range.end
            }),
            "actual current native line must straddle the old byte-window boundary"
        );
        let expected = expected_current_caret(&scene, &shape, insertion + preedit.len(), &fixed);
        let actual = scene.handle.caret_rect_signal().peek().unwrap();
        openapp_widgets_testkit::dump(&mut scene.h, "f9c-straddling-current-native-line-original")
            .unwrap();
        assert!((actual.origin.x-expected.0).abs()<0.5&&(actual.origin.y-expected.1).abs()<0.5,
            "a straddling current-native line must select exactly one fixed destination; actual={actual:?},expected={expected:?}");
        assert_eq!(committed(&scene), before);
        assert_eq!(scene.model.revision(), version);
    });
}

#[test]
fn overflow_cell_ax_text_is_partitioned_by_actual_current_native_visual_rows() {
    on_main(|| {
        let mut scene = scene();
        let end = scene.source.len();
        seat(&mut scene, end);
        let before = committed(&scene);
        let version = scene.model.revision();
        let preedit = "WWWWWW ".repeat(80);
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: preedit.clone(),
            cursor: Some((preedit.len(), preedit.len())),
        });
        scene.h.tick_until_idle();
        let shape = current(&scene);
        let actual = text(&scene);
        assert_eq!(
            actual
                .runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>(),
            scene.source.clone() + &preedit
        );
        openapp_widgets_testkit::dump(&mut scene.h, "f9c-overflow-current-native-ax-original")
            .unwrap();
        assert_eq!(actual.runs.len(),shape.line_count(),
            "current ASCII AX runs must use actual current native visual rows instead of splicing over committed wrapping");
        assert_eq!(committed(&scene), before);
        assert_eq!(scene.model.revision(), version);
    });
}

#[test]
fn cursor_only_cell_composition_reuses_native_shape_and_committed_assignments() {
    on_main(|| {
        let mut scene = scene();
        seat(&mut scene, 0);
        let before = committed(&scene);
        let version = scene.model.revision();
        let parked = scene.handle.caret();
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "abc".into(),
            cursor: Some((0, 0)),
        });
        scene.h.tick_until_idle();
        let first = current(&scene);
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "abc".into(),
            cursor: Some((3, 3)),
        });
        scene.h.tick_until_idle();
        assert!(
            Rc::ptr_eq(&first, &current(&scene)),
            "cursor-only update cannot shape another paragraph"
        );
        assert_eq!(committed(&scene), before);
        assert_eq!(scene.model.revision(), version);
        assert_eq!(scene.handle.caret(), parked);
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        scene.h.tick_until_idle();
        assert_eq!(
            scene
                .model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            scene.source
        );
        assert!(
            !scene.handle.undo(),
            "composition/cursor/cancel are not model history edits"
        );
    });
}

#[path = "f9c_current_object_originals.rs"]
mod objects;

#[path = "f9c_current_ax_history_originals.rs"]
mod ax_history;

#[path = "f9c_current_fixed_matrix_originals.rs"]
mod matrices;
