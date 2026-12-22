#![cfg(feature = "ui-testing")]
//! Everyday work in sheets, text editors, timelines and schedules, driven
//! through the public harness: a copy and a paste keep every value, an edit
//! lands in its own cell, a caret keeps its column, a held arrow keeps moving,
//! and a click or a drag changes only what the user moved.
use std::{rc::Rc, time::Duration};

use openapp::{
    prelude::*,
    testing::{role, run, Ui},
    AxRole,
};
use openapp_platform::{
    clipboard::{with_mock_backend, Clipboard},
    headless::HeadlessHarness,
    input_recipe::KeyDown,
};

type Harness = HeadlessHarness<WidgetApp>;

/// Long enough for every animation an input starts to end.
const REST: Duration = Duration::from_millis(600);

fn at(row: u32, col: u32) -> CellAddr {
    CellAddr::new(row, col)
}

fn text_cell(text: &str) -> CellContent {
    CellContent::Value(CellValue::Text(text.into()))
}

/// A focused sheet over `model`, with the caret in the first cell.
fn sheet(
    model: &Rc<SparseGridModel>,
    configure: impl Fn(SheetView) -> SheetView + 'static,
) -> (Signal<Selection2D>, Ui) {
    let selection = Signal::new(Selection2D::default());
    let (model, bound) = (model.clone(), selection.clone());
    let mut ui = Ui::new(
        WidgetApp::new(move || {
            let view = sheet_view(model.clone())
                .selection(bound.clone())
                .auto_focus(true);
            WidgetApp::root(column().child(configure(view).height(500.0)))
        }),
        Size {
            width: 900.0,
            height: 700.0,
        },
    );
    ui.settle();
    ui.press(Key::ArrowDown);
    ui.press(Key::ArrowUp);
    (selection, ui)
}

fn plain(view: SheetView) -> SheetView {
    view
}

fn cells(model: &SparseGridModel) -> Vec<((u32, u32), CellContent)> {
    let mut cells: Vec<_> = model
        .occupied_cells()
        .into_iter()
        .map(|(addr, content)| ((addr.row, addr.col), content))
        .collect();
    cells.sort_by_key(|(addr, _)| *addr);
    cells
}

fn mount(body: impl Fn() -> Column + 'static) -> Harness {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let mut h = Harness::new(
        WidgetApp::new(move || WidgetApp::root(body())),
        Size {
            width: 900.0,
            height: 700.0,
        },
    );
    h.advance(REST);
    h
}

/// Hold `key` down for one press and `repeats` repeats.
fn hold(h: &mut Harness, key: Key, repeats: usize) {
    for i in 0..=repeats {
        let event = KeyDown {
            repeat: i > 0,
            ..KeyDown::new(key.clone())
        };
        h.dispatch_event(&event.build());
        h.tick();
    }
    h.advance(REST);
}

fn bounds(h: &Harness, name: &str) -> Vec<Rect> {
    h.ax_walk()
        .into_iter()
        .filter(|hit| {
            hit.announced_label
                .as_deref()
                .is_some_and(|label| label.contains(name))
        })
        .filter_map(|hit| hit.bounds)
        .collect()
}

fn focused_name(h: &Harness) -> String {
    let focused = h.focused_widget();
    h.ax_walk()
        .into_iter()
        .find(|hit| {
            matches!(hit.target, openapp_platform::app::AxTarget::Widget(id) if Some(id) == focused)
        })
        .and_then(|hit| hit.announced_label.clone())
        .unwrap_or_default()
}

// SEAM-TEST-TAXONOMY: cell=SHEET-CLIPBOARD × L8; kind=mechanism-witness; mechanism=a pasted field that holds or starts with a plain quote lands as it is, beside its neighbours, instead of the whole paste being refused
#[test]
fn a_paste_with_plain_quotes_keeps_them() {
    run(|| {
        with_mock_backend(|| {
            for (clip, first) in [
                ("5\" pipe\tx\nb\tc", "5\" pipe"),
                ("\"Hi\" she said\tx\nb\tc", "\"Hi\" she said"),
                ("\"a \"\"b\"\" c\" d\tx\nb\tc", "\"a \"\"b\"\" c\" d"),
            ] {
                let model = Rc::new(SparseGridModel::new());
                let (_, mut ui) = sheet(&model, plain);
                Clipboard::set_text(clip).unwrap();
                ui.chord(Modifiers::ACCELERATOR, Key::Character("v".into()));
                assert_eq!(
                    cells(&model),
                    [
                        ((0, 0), text_cell(first)),
                        ((0, 1), text_cell("x")),
                        ((1, 0), text_cell("b")),
                        ((1, 1), text_cell("c")),
                    ],
                    "pasting {clip:?}"
                );
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SHEET-CLIPBOARD × L8; kind=mechanism-witness; mechanism=the line break that ends text copied from a spreadsheet adds no row, so the cell below the pasted block keeps its value, and a copied block that ends in an empty cell still clears that cell
#[test]
fn a_paste_leaves_the_row_below_it_alone() {
    run(|| {
        with_mock_backend(|| {
            let model = Rc::new(SparseGridModel::new());
            model.set_cell(at(2, 0), text_cell("keep"));
            let (selection, mut ui) = sheet(&model, plain);
            Clipboard::set_text("a\tb\r\nc\td\r\n").unwrap();
            ui.chord(Modifiers::ACCELERATOR, Key::Character("v".into()));
            assert_eq!(model.cell(at(1, 1)), Some(text_cell("d")));
            assert_eq!(model.cell(at(2, 0)), Some(text_cell("keep")));

            // The block A1:A2 of another sheet, whose second cell is empty.
            model.set_cell(at(0, 4), text_cell("top"));
            model.set_cell(at(3, 5), text_cell("old"));
            let mut block = Selection2D::default();
            block.click(at(0, 4));
            block.extend_to(at(1, 4));
            selection.set(block);
            ui.settle();
            ui.chord(Modifiers::ACCELERATOR, Key::Character("c".into()));
            let mut target = Selection2D::default();
            target.click(at(2, 5));
            selection.set(target);
            ui.settle();
            ui.chord(Modifiers::ACCELERATOR, Key::Character("v".into()));
            assert_eq!(model.cell(at(2, 5)), Some(text_cell("top")));
            assert_eq!(model.cell(at(3, 5)), Some(text_cell("")));
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SHEET-CLIPBOARD × L8; kind=mechanism-witness; mechanism=copying after Select all, or a whole column or row, puts the occupied cells on the clipboard, and copying a whole empty sheet leaves the clipboard as it was
#[test]
fn copying_a_whole_sheet_column_or_row_copies_its_cells() {
    run(|| {
        with_mock_backend(|| {
            let model = Rc::new(SparseGridModel::new());
            let (selection, mut ui) = sheet(&model, plain);
            Clipboard::set_text("before").unwrap();
            ui.chord(Modifiers::ACCELERATOR, Key::Character("a".into()));
            ui.chord(Modifiers::ACCELERATOR, Key::Character("c".into()));
            assert_eq!(Clipboard::get_text().as_deref(), Some("before"));

            for (row, col, text) in [(0, 0, "a"), (0, 1, "b"), (1, 0, "c"), (1, 1, "d")] {
                model.set_cell(at(row, col), text_cell(text));
            }
            ui.chord(Modifiers::ACCELERATOR, Key::Character("c".into()));
            assert_eq!(Clipboard::get_text().as_deref(), Some("a\tb\nc\td"));

            let mut column = Selection2D::default();
            column.select_col(1);
            let mut row = Selection2D::default();
            row.select_row(1);
            for (picked, copied) in [(column, "b\nd"), (row, "c\td")] {
                selection.set(picked);
                ui.settle();
                ui.chord(Modifiers::ACCELERATOR, Key::Character("c".into()));
                assert_eq!(Clipboard::get_text().as_deref(), Some(copied));
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SHEET-EDIT × L8; kind=mechanism-witness; mechanism=opening a cell with F2 and closing it unchanged keeps the stored value and its type, by Enter, by Tab and by a click elsewhere; a changed cell still commits
#[test]
fn closing_an_unchanged_cell_keeps_its_value_and_type() {
    run(|| {
        for value in [
            CellValue::Text("007".into()),
            CellValue::Text("1e5".into()),
            CellValue::Text(String::new()),
            CellValue::Bool(true),
            CellValue::Float(3.0),
        ] {
            for leave in ["enter", "tab", "click"] {
                let content = CellContent::Value(value.clone());
                let model = Rc::new(SparseGridModel::new());
                model.set_cell(at(0, 0), content.clone());
                model.set_cell(at(3, 2), text_cell("elsewhere"));
                let (_, mut ui) = sheet(&model, plain);
                ui.press(Key::F2);
                match leave {
                    "enter" => ui.press(Key::Enter),
                    "tab" => ui.press(Key::Tab),
                    _ => ui.click(role(AxRole::Cell).named("elsewhere")),
                }
                ui.settle();
                assert_eq!(model.cell(at(0, 0)), Some(content), "left by {leave}");
            }
        }
        let model = Rc::new(SparseGridModel::new());
        model.set_cell(at(0, 0), text_cell("00"));
        let (_, mut ui) = sheet(&model, plain);
        ui.press(Key::F2);
        ui.type_text("7");
        ui.press(Key::Enter);
        assert_eq!(
            model.cell(at(0, 0)),
            Some(CellContent::Value(CellValue::Int(7)))
        );
        // Typing the value a cell already shows is an entry, not a no-op.
        model.set_cell(at(1, 0), text_cell("8"));
        ui.settle();
        ui.type_text("8");
        ui.press(Key::Enter);
        assert_eq!(
            model.cell(at(1, 0)),
            Some(CellContent::Value(CellValue::Int(8)))
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SHEET-EDIT × L8; kind=mechanism-witness; mechanism=an edit follows its cell when the application inserts, removes or moves rows and columns around it, and removing the edited row discards the edit
#[test]
fn an_edit_follows_its_cell_when_rows_and_columns_change() {
    run(|| {
        let model = Rc::new(SparseGridModel::new());
        model.set_cell(at(1, 0), text_cell("bob"));
        let (_, mut ui) = sheet(&model, plain);
        ui.press(Key::ArrowDown);
        ui.press(Key::F2);
        ui.type_text("X");
        model.insert_rows(0, 2);
        model.insert_cols(0, 1);
        ui.settle();
        model.remove_rows(0, 1);
        ui.settle();
        ui.type_text("Y");
        ui.press(Key::Enter);
        ui.settle();
        assert_eq!(cells(&model), [((2, 1), text_cell("bobXY"))]);

        let model = Rc::new(SparseGridModel::new());
        model.set_cell(at(1, 0), text_cell("bob"));
        model.set_cell(at(4, 0), text_cell("eve"));
        let (_, mut ui) = sheet(&model, plain);
        ui.press(Key::ArrowDown);
        ui.press(Key::F2);
        model.move_rows(1, 3, 1);
        ui.settle();
        ui.type_text("X");
        ui.press(Key::Enter);
        ui.settle();
        assert_eq!(
            cells(&model),
            [((3, 0), text_cell("bobX")), ((4, 0), text_cell("eve"))]
        );

        let model = Rc::new(SparseGridModel::new());
        model.set_cell(at(0, 0), text_cell("gone"));
        model.set_cell(at(1, 0), text_cell("stays"));
        let (_, mut ui) = sheet(&model, plain);
        ui.press(Key::F2);
        ui.type_text("X");
        model.remove_rows(0, 1);
        ui.settle();
        ui.press(Key::Tab);
        ui.settle();
        assert_eq!(cells(&model), [((0, 0), text_cell("stays"))]);
    });
}

// SEAM-TEST-TAXONOMY: cell=SHEET-CLIPBOARD × L8; kind=mechanism-witness; mechanism=a paste writes no cell that `cell_enabled` disables and reports it as rejected
#[test]
fn a_paste_leaves_disabled_cells_alone() {
    run(|| {
        with_mock_backend(|| {
            let model = Rc::new(SparseGridModel::new());
            model.set_cell(at(0, 1), text_cell("locked"));
            let (_, mut ui) = sheet(&model, |view| {
                view.cell_enabled(|cell| cell.addr().col != 1)
            });
            Clipboard::set_text("a\tb\tc").unwrap();
            ui.chord(Modifiers::ACCELERATOR, Key::Character("v".into()));
            assert_eq!(
                cells(&model),
                [
                    ((0, 0), text_cell("a")),
                    ((0, 1), text_cell("locked")),
                    ((0, 2), text_cell("c")),
                ]
            );
            let view =
                sheet_view(model.clone()).cell_enabled(|cell: &CellRef<'_>| cell.addr().col != 1);
            let PasteOutcome::Partial { applied, rejected } = view.paste_at(at(0, 0)) else {
                panic!("a paste over a disabled cell is partial");
            };
            assert_eq!((applied, rejected.len()), (2, 1));
            assert_eq!(rejected[0].cell, at(0, 1));
        });
    });
}

fn value_of(model: &openapp_text::SharedTextModel<openapp_text::StyledString>) -> String {
    use openapp_text::TextModel;
    let model = model.borrow_untracked();
    model
        .text_slice(openapp_text::BytePos(0)..model.len())
        .to_string()
}

// SEAM-TEST-TAXONOMY: cell=SHEET-FILL × L8; kind=mechanism-witness; mechanism=dragging the fill grip across a cell that `cell_enabled` disables fills the cells around it and leaves that one as it was
#[test]
fn a_fill_leaves_disabled_cells_alone() {
    run(|| {
        let model = Rc::new(SparseGridModel::new());
        model.set_cell(at(0, 0), text_cell("a"));
        model.set_cell(at(0, 1), text_cell("locked"));
        let shared = model.clone();
        let mut h = mount(move || {
            column().child(
                sheet_view(shared.clone())
                    .cell_enabled(|cell| cell.addr().col != 1)
                    .with_fill_handle(true)
                    .height(500.0),
            )
        });
        let named = |h: &Harness, name: &str| bounds(h, name)[0];
        h.click_at(center(named(&h, "a")));
        h.advance(REST);
        let (source, middle) = (named(&h, "a"), named(&h, "locked"));
        let grip = Point::new(
            source.origin.x + source.size.width,
            source.origin.y + source.size.height,
        );
        let last = Point::new(middle.origin.x + middle.size.width * 1.5, center(middle).y);
        h.drag(grip, last, 8);
        h.advance(REST);
        assert_eq!(
            cells(&model),
            [
                ((0, 0), text_cell("a")),
                ((0, 1), text_cell("locked")),
                ((0, 2), text_cell("a")),
            ]
        );
    });
}

const RAGGED: &str = "abcdefgh\n\nabcdefgh\nzz";

// SEAM-TEST-TAXONOMY: cell=EDITOR-CARET × L8; kind=mechanism-witness; mechanism=in every multi-line editor Down through an empty line and back to a long one returns to the starting column, and a move along the line picks a new one
#[test]
fn up_and_down_keep_the_column_through_shorter_lines() {
    fn walk(h: &mut Harness) {
        for _ in 0..6 {
            h.press_key(Key::ArrowRight);
        }
        h.press_key(Key::ArrowDown);
        h.press_key(Key::ArrowDown);
        h.type_str("|");
        // From column 7: up to the empty line, along it, and up again.
        h.press_key(Key::ArrowUp);
        h.press_key(Key::Home);
        h.press_key(Key::ArrowUp);
        h.type_str("^");
        h.advance(REST);
    }
    const WALKED: &str = "^abcdefgh\n\nabcdef|gh\nzz";
    run(|| {
        let value = Signal::new(RAGGED.to_string());
        let bound = value.clone();
        let mut h =
            mount(move || column().child(text_area_bound(bound.clone()).build().height(300.0)));
        h.press_key(Key::Tab);
        h.chord(Modifiers::ACCELERATOR, document_start());
        walk(&mut h);
        assert_eq!(value.peek(), WALKED, "text area");

        let code = CodeAreaHandle::new();
        let attached = code.clone();
        let mut h = mount(move || {
            column().child(
                code_area(EditHistory::new(GapBuffer::from(RAGGED)))
                    .with_handle(&attached)
                    .height(300.0),
            )
        });
        h.press_key(Key::Tab);
        code.set_caret(0);
        walk(&mut h);
        assert_eq!(code.text().to_string(), WALKED, "code area");

        let styled = openapp_text::SharedTextModel::new(openapp_text::StyledString::with_text(
            RAGGED,
            Default::default(),
        ));
        let shared = styled.clone();
        let mut h = mount(move || {
            column().child(rich_text_area_shared(shared.clone()).build().height(300.0))
        });
        h.press_key(Key::Tab);
        h.chord(Modifiers::ACCELERATOR, document_start());
        walk(&mut h);
        assert_eq!(value_of(&styled), WALKED, "rich text area");

        let doc = openapp_text::SharedRichDocModel::new(RichDocModel::new());
        let shared = doc.clone();
        let mut h =
            mount(move || column().child(rich_doc_area_shared(shared.clone()).height(300.0)));
        h.press_key(Key::Tab);
        for (i, line) in RAGGED.split('\n').enumerate() {
            if i > 0 {
                h.press_key(Key::Enter);
            }
            h.type_str(line);
        }
        h.chord(Modifiers::ACCELERATOR, document_start());
        walk(&mut h);
        assert_eq!(
            doc.borrow_untracked().full_text(),
            WALKED,
            "rich document area"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=EDITOR-CARET × L8; kind=mechanism-witness; mechanism=in the code editor Page Down onto an empty line and Page Up back to a long one returns to the starting column
#[test]
fn page_keys_keep_the_column_through_shorter_lines() {
    run(|| {
        let content = format!("abcdefgh{}", "\n".repeat(60));
        let code = CodeAreaHandle::new();
        let attached = code.clone();
        let mut h = mount(move || {
            column().child(
                code_area(EditHistory::new(GapBuffer::from(content.as_str())))
                    .with_handle(&attached)
                    .height(300.0),
            )
        });
        h.press_key(Key::Tab);
        code.set_caret(0);
        for _ in 0..6 {
            h.press_key(Key::ArrowRight);
        }
        h.press_key(Key::PageDown);
        h.press_key(Key::PageUp);
        h.type_str("|");
        h.advance(REST);
        assert!(
            code.text().to_string().starts_with("abcdef|gh\n"),
            "code area"
        );
    });
}

/// The key that goes to the start of a document with the accelerator.
fn document_start() -> Key {
    if cfg!(target_os = "macos") {
        Key::ArrowUp
    } else {
        Key::Home
    }
}

// SEAM-TEST-TAXONOMY: cell=EDITOR-FIND × L8; kind=mechanism-witness; mechanism=in a regular-expression search `^` and `$` match at the start and the end of every line, also of lines that end in CRLF
#[test]
fn regex_find_matches_the_ends_of_every_line() {
    run(|| {
        use openapp_text::Findable;
        let field = text("one\ntwo\r\none");
        let mut options = FindOptions::default();
        options.regex = true;
        for (pattern, count) in [("^o", 2), ("^one$", 2), ("two$", 1)] {
            assert_eq!(field.find(pattern, options).len(), count, "{pattern}");
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=HELD-KEY × L8; kind=mechanism-witness; mechanism=a held arrow key keeps moving through a radio group, a segmented control, a chip group, a kanban column and a day's appointments
#[test]
fn a_held_arrow_keeps_moving() {
    run(|| {
        let picked = Signal::new(0);
        let bound = picked.clone();
        let mut h = mount(move || {
            column().child((0..8).fold(radio_group(bound.clone()), |group, i| {
                group.option(i, format!("option {i}"))
            }))
        });
        h.press_key(Key::Tab);
        hold(&mut h, Key::ArrowDown, 3);
        assert_eq!(picked.peek(), 4, "radio group");

        let picked = Signal::new(0);
        let bound = picked.clone();
        let mut h = mount(move || {
            column().child((0..8).fold(segmented_control(bound.clone()), |control, i| {
                control.segment(i, format!("segment {i}"))
            }))
        });
        h.press_key(Key::Tab);
        hold(&mut h, Key::ArrowRight, 3);
        assert_eq!(picked.peek(), 4, "segmented control");

        let mut h = mount(|| {
            column().child(
                chip_group(Signal::new((0..8).collect::<Vec<i32>>()))
                    .chip_builder(|i| chip(format!("chip {i}")).removable(true))
                    .keyboard_navigation(true),
            )
        });
        h.press_key(Key::Tab);
        hold(&mut h, Key::ArrowRight, 3);
        assert!(
            focused_name(&h).contains("chip 4"),
            "chip group: {}",
            focused_name(&h)
        );

        let mut h = mount(|| {
            let column_id = KanbanColumnId::new(1);
            let cards = (0..8)
                .map(|i| KanbanCard::new(KanbanCardId::new(i + 1), column_id, format!("card {i}")))
                .collect();
            let board = KanbanDocument::new(vec![KanbanColumn::new(column_id, "Doing")], cards);
            column().child(KanbanBoard::new(Signal::new(board)).unwrap())
        });
        while !focused_name(&h).contains("card 0") {
            h.press_key(Key::Tab);
        }
        hold(&mut h, Key::ArrowDown, 3);
        assert!(
            focused_name(&h).contains("card 4"),
            "kanban board: {}",
            focused_name(&h)
        );

        let schedule = SchedulerViewHandle::new();
        let attached = schedule.clone();
        let day = CalendarDate::from_ymd(2026, 11, 3);
        let events = (0..6_u32)
            .map(|i| {
                let start = seconds(day) + i64::from(i) * 7_200;
                ScheduleEvent::new(
                    ScheduleEventId::new(u64::from(i) + 1),
                    format!("event {i}"),
                    ScheduleRange::Timed(start, start + 3_600),
                )
            })
            .collect();
        let source = Signal::new(ScheduleDocument::new(events));
        let mut h = mount(move || {
            column().child(
                scheduler_view(source.clone(), day, utc())
                    .unwrap()
                    .with_handle(&attached)
                    .height(690.0),
            )
        });
        schedule.set_mode(ScheduleMode::Agenda);
        h.advance(REST);
        for _ in 0..40 {
            if focused_name(&h).contains("event 0") {
                break;
            }
            h.press_key(Key::Tab);
        }
        hold(&mut h, Key::ArrowDown, 3);
        assert!(
            focused_name(&h).contains("event 4"),
            "schedule: {}",
            focused_name(&h)
        );
    });
}

fn utc() -> CivilTimeZone {
    CivilTimeZone::named("UTC").unwrap()
}

fn seconds(day: CalendarDate) -> i64 {
    DateTime::new(day, Time::default()).to_unix_seconds()
}

// SEAM-TEST-TAXONOMY: cell=TIMELINE × L8; kind=mechanism-witness; mechanism=a click on a clip or a marker near a snap step selects it and moves nothing, while a drag still snaps
#[test]
fn a_click_on_a_timeline_clip_does_not_move_it() {
    run(|| {
        let track = TimelineTrackId::new(1);
        let clip = TimelineClip::new(TimelineClipId::new(10), track, "Intro", 1_030, 3_000);
        let mut document = TimelineDocument::new(
            TimelineTimebase::new(1_000),
            vec![TimelineTrack::new(track, "Video")],
            vec![clip.clone()],
        );
        document.markers = vec![TimelineMarker::new(
            TimelineMarkerId::new(20),
            "Beat",
            4_040,
        )];
        let source = Signal::new(document.clone());
        let handle = TimelineViewHandle::new();
        let (bound, attached) = (source.clone(), handle.clone());
        let mut h = mount(move || {
            column().child(
                timeline_view(bound.clone())
                    .unwrap()
                    .with_handle(&attached)
                    .height(500.0),
            )
        });
        handle.set_snap_step(Some(1_000)).unwrap();
        h.advance(REST);
        for name in ["Intro;", "Beat;"] {
            let hit = bounds(&h, name)[0];
            h.click_at(center(hit));
            h.advance(REST);
            assert_eq!(source.peek(), document, "a click on {name}");
        }
        let from = center(bounds(&h, "Intro;")[0]);
        h.drag(from, Point::new(from.x + 78.0, from.y), 8);
        h.advance(REST);
        assert_eq!(source.peek().clips[0].start, 2_000, "a drag snaps");
    });
}

fn center(rect: Rect) -> Point {
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

/// A wide schedule in `mode`, showing `event` alone.
fn schedule(
    range: ScheduleRange,
    day: CalendarDate,
    mode: ScheduleMode,
) -> (Signal<ScheduleDocument>, SchedulerViewHandle, Harness) {
    let event = ScheduleEvent::new(ScheduleEventId::new(1), "Trip", range);
    let source = Signal::new(ScheduleDocument::new(vec![event]));
    let handle = SchedulerViewHandle::new();
    let (bound, attached) = (source.clone(), handle.clone());
    let mut h = mount(move || {
        column().child(
            scheduler_view(bound.clone(), day, utc())
                .unwrap()
                .hour_height(24.0)
                .with_handle(&attached)
                .height(690.0),
        )
    });
    h.resize(Size {
        width: 1_900.0,
        height: 900.0,
    });
    handle.set_mode(mode);
    h.advance(REST);
    (source, handle, h)
}

// SEAM-TEST-TAXONOMY: cell=SCHEDULER × L8; kind=mechanism-witness; mechanism=dragging the end of a late event down to midnight ends it at midnight
#[test]
fn an_event_can_be_dragged_to_end_at_midnight() {
    run(|| {
        let day = CalendarDate::from_ymd(2026, 11, 3);
        let hour = |h: i64| seconds(day) + h * 3_600;
        let (source, handle, mut h) = schedule(
            ScheduleRange::Timed(hour(20), hour(22)),
            day,
            ScheduleMode::Day,
        );
        handle
            .controller()
            .scroll_to(openapp_geo::space::Point::new(0.0, 600.0));
        h.advance(REST);
        // The resize band is at the bottom of the two-hour (48 px) tile.
        let title = bounds(&h, "Trip")[0];
        let grip = Point::new(title.origin.x + 20.0, title.origin.y + 38.0);
        h.drag(grip, Point::new(grip.x, grip.y + 48.0), 12);
        h.advance(REST);
        assert_eq!(
            source.peek().events[0].range,
            ScheduleRange::Timed(hour(20), hour(24))
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SCHEDULER × L8; kind=mechanism-witness; mechanism=a multi-day all-day event dragged by its second day moves by as many days as the pointer does
#[test]
fn an_all_day_event_moves_by_the_dragged_distance() {
    run(|| {
        let day = CalendarDate::from_ymd(2026, 11, 3);
        let (source, _, mut h) = schedule(
            ScheduleRange::AllDay(day, day.add_days(3)),
            day,
            ScheduleMode::Week,
        );
        let tiles = bounds(&h, "Trip");
        let column = tiles[1].origin.x - tiles[0].origin.x;
        // The move grip is the narrow column beside the title.
        let grip = Point::new(tiles[1].origin.x - 12.0, center(tiles[1]).y);
        h.drag(grip, Point::new(grip.x + 30.0, grip.y + 3.0), 10);
        h.advance(REST);
        assert_eq!(
            source.peek().events[0].range,
            ScheduleRange::AllDay(day, day.add_days(3)),
            "dropped in its own column"
        );
        h.drag(grip, Point::new(grip.x + column, grip.y + 3.0), 10);
        h.advance(REST);
        assert_eq!(
            source.peek().events[0].range,
            ScheduleRange::AllDay(day.add_days(1), day.add_days(4)),
            "dropped one column to the right"
        );
    });
}
