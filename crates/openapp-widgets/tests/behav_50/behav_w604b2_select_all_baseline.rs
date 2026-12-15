//! W6-04b2 preparation: measure real mounted keyboard/handle behavior before ruling differences.
#![forbid(unsafe_code)]
use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_platform::{Clipboard, Key, Modifiers};
use openapp_signals::Signal;
use openapp_text::{
    DocCaret, EditHistory, RichDocModel, RichStyle, SharedRichDocModel, StyledString,
};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::{on_main, MountSpec};
use std::panic::{catch_unwind, AssertUnwindSafe};
const SEED: &str = "alpha beta";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Field,
    Area,
    RichField,
    RichArea,
    Code,
    Doc,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Normal,
    Empty,
    ReadOnly,
    Disabled,
    Composition,
    OnFocus,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Door {
    Keyboard,
    Handle,
    ContextMenu,
}
struct Case {
    widget: Box<dyn Widget>,
    text: Box<dyn Fn() -> String>,
    selection: Box<dyn Fn() -> String>,
    select_all: Option<Box<dyn Fn()>>,
    composing: Option<Box<dyn Fn() -> bool>>,
    published: Option<Box<dyn Fn() -> String>>,
}
fn fixture(kind: Kind, mode: Mode) -> Case {
    let seed = if mode == Mode::Empty { "" } else { SEED };
    macro_rules! plain {
        ($builder:expr) => {{
            let builder = $builder
                .read_only(mode == Mode::ReadOnly)
                .select_all_on_focus(mode == Mode::OnFocus)
                .accessibility_label("Selection editor");
            let handle = builder.handle();
            let text = handle.clone();
            let select = handle.clone();
            let selection = handle.clone();
            let published = handle.selection_signal();
            let composing = handle.clone();
            Case {
                widget: Box::new(builder.build()),
                text: Box::new(move || text.text().with(str::to_owned)),
                selection: Box::new(move || {
                    format!(
                        "{:?}",
                        selection.caret().expect("mounted caret").selection()
                    )
                }),
                select_all: Some(Box::new(move || select.select_all())),
                composing: Some(Box::new(move || composing.composition_range().is_some())),
                published: Some(Box::new(move || format!("{:?}", published.peek()))),
            }
        }};
    }
    match kind {
        Kind::Field => plain!(text_field(EditHistory::new(openapp_text::GapBuffer::from(
            seed.to_owned()
        )))),
        Kind::Area => plain!(text_area(EditHistory::new(openapp_text::GapBuffer::from(
            seed.to_owned()
        )))),
        Kind::RichField => plain!(rich_text_field(StyledString::with_text(
            seed,
            RichStyle::plain()
        ))),
        Kind::RichArea => plain!(rich_text_area(StyledString::with_text(
            seed,
            RichStyle::plain()
        ))),
        Kind::Code => {
            let widget = code_area(EditHistory::new(openapp_text::GapBuffer::from(
                seed.to_owned(),
            )))
            .read_only(mode == Mode::ReadOnly)
            .accessibility_label("Selection editor");
            let handle = widget.handle();
            let text = handle.clone();
            let selection = handle.clone();
            let select = handle.clone();
            Case {
                widget: Box::new(widget),
                text: Box::new(move || text.text().with(str::to_owned)),
                selection: Box::new(move || format!("{:?}", selection.selection())),
                select_all: Some(Box::new(move || select.select_all())),
                composing: Some(Box::new(move || handle.ime_composing_for_test())),
                published: None,
            }
        }
        Kind::Doc => {
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), seed);
            let model = SharedRichDocModel::new(model);
            let widget =
                rich_doc_area_shared(model.clone()).accessibility_label("Selection editor");
            let handle = widget.handle();
            let select = handle.clone();
            Case {
                widget: Box::new(widget),
                text: Box::new(move || model.borrow_untracked().full_text()),
                selection: Box::new(move || format!("{:?}", handle.selection())),
                select_all: Some(Box::new(move || select.select_all())),
                composing: None,
                published: None,
            }
        }
    }
}
fn command_a(h: &mut HeadlessHarness<WidgetApp>) {
    h.raw_key(
        Key::Character("a".into()),
        true,
        Modifiers::NONE
            .with_cmd(cfg!(target_os = "macos"))
            .with_ctrl(!cfg!(target_os = "macos"))
            .with_accelerator(true),
        None,
    );
}
fn with_doc<R>(
    h: &HeadlessHarness<WidgetApp>,
    id: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h
        .app()
        .runtime(h.app().primary_window())
        .expect("primary runtime");
    let arena = runtime.arena();
    let node = arena.get(id).expect("mounted editor");
    let doc = (node as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .expect("document editor");
    f(doc)
}
fn measure(kind: Kind, mode: Mode, door: Door) {
    if (kind == Kind::Doc && mode == Mode::ReadOnly)
        || (kind == Kind::Code && door == Door::Handle)
        || (matches!(kind, Kind::Code | Kind::Doc) && mode == Mode::OnFocus)
    {
        println!(
            "W604B2_ROW {}",
            serde_json::json!({"editor":format!("{kind:?}"), "mode":format!("{mode:?}"),
            "door":format!("{door:?}"), "unavailable":if mode == Mode::OnFocus { "no select_all_on_focus builder" }
                else if kind == Kind::Doc { "no read-only builder" } else { "no handle select_all" }})
        );
        return;
    }
    let Case {
        widget,
        text,
        selection,
        select_all,
        composing,
        published,
    } = fixture(kind, mode);
    let disabled = Signal::new(false);
    let disable_root = disabled.clone();
    let app =
        WidgetApp::new_once(move || WidgetApp::root(column().disabled(disable_root).child(widget)));
    let mut h = MountSpec::new(Size {
        width: 600.0,
        height: 300.0,
    })
    .unpainted()
    .install(app);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let id = h
        .find(Query::label("Selection editor"))
        .unique_ax()
        .expect("editor AX published")
        .widget_id()
        .expect("editor id");
    assert!(h.ax_focus("Selection editor"), "fixture accepts focus");
    h.tick();
    assert_eq!(h.focused_widget(), Some(id), "fixture actually owns focus");
    assert_eq!(text(), if mode == Mode::Empty { "" } else { SEED });
    if mode == Mode::Disabled {
        disabled.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    if mode == Mode::Composition {
        h.compose("漢", Some((3, 3)));
    }
    let composing_now = |h: &HeadlessHarness<WidgetApp>| {
        composing.as_ref().map_or_else(
            || with_doc(h, id, |d| d.preedit_for_test().is_some()),
            |f| f(),
        )
    };
    let before = serde_json::json!({"text":text(), "selection":selection(), "composing":composing_now(&h),
        "focused":h.focused_widget() == Some(id), "published_selection":published.as_ref().map(|f| f())});
    if mode == Mode::Composition {
        assert_eq!(before["composing"], true, "fixture has active IME");
    }
    let mut menu_result = None;
    let result = catch_unwind(AssertUnwindSafe(|| match door {
        Door::Keyboard => command_a(&mut h),
        Door::Handle => select_all.as_ref().expect("supported handle")(),
        Door::ContextMenu => {
            let rect = h
                .find(Query::label("Selection editor"))
                .unique_ax()
                .unwrap()
                .bounds
                .expect("committed editor rect");
            h.right_click_at(Point::new(rect.origin.x + 4.0, rect.origin.y + 4.0));
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let visible = h.find(Query::label("Select All")).unique_ax().is_some();
            let outcome = if visible {
                Some(format!("{:?}", h.ax_press("Select All")))
            } else {
                None
            };
            menu_result = Some(
                serde_json::json!({"row_visible":visible,"activation":outcome,
                "announced_labels":h.ax_hits().into_iter().filter_map(|hit| hit.announced_label).collect::<Vec<_>>() }),
            );
        }
    }));
    let immediate = serde_json::json!({"selection":selection(), "published_selection":published.as_ref().map(|f| f())});
    h.tick();
    let after = serde_json::json!({"text":text(), "selection":selection(), "composing":composing_now(&h),
        "focused":h.focused_widget() == Some(id), "published_selection":published.as_ref().map(|f| f())});
    println!(
        "W604B2_ROW {}",
        serde_json::json!({"editor":format!("{kind:?}"), "mode":format!("{mode:?}"),
        "door":format!("{door:?}"), "panicked":result.is_err(), "before":before, "immediate":immediate, "after":after, "menu":menu_result})
    );
}
#[test]
fn six_editor_mounted_keyboard_handle_behavior_table() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            for kind in [
                Kind::Field,
                Kind::Area,
                Kind::RichField,
                Kind::RichArea,
                Kind::Code,
                Kind::Doc,
            ] {
                for mode in [
                    Mode::Normal,
                    Mode::Empty,
                    Mode::ReadOnly,
                    Mode::Disabled,
                    Mode::Composition,
                    Mode::OnFocus,
                ] {
                    for door in [Door::Keyboard, Door::Handle, Door::ContextMenu] {
                        measure(kind, mode, door);
                    }
                }
            }
        })
    });
}
#[derive(Clone, Copy, Debug)]
enum Atomic {
    Table,
    Embed,
}
fn atomic_doc(atomic: Atomic) -> SharedRichDocModel {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), SEED);
    match atomic {
        Atomic::Table => {
            model.push_table(1, 1);
        }
        Atomic::Embed => {
            model.push_embed(std::rc::Rc::new(1u32));
        }
    }
    assert_eq!(
        model.block_count(),
        2,
        "fixture ends in an atomic block without a trailing paragraph"
    );
    SharedRichDocModel::new(model)
}
fn mount_doc(
    model: SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle, WidgetId) {
    let widget = rich_doc_area_shared(model).accessibility_label("Selection editor");
    let handle = widget.handle();
    let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)));
    let mut h = MountSpec::new(Size {
        width: 600.0,
        height: 300.0,
    })
    .unpainted()
    .install(app);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let id = h
        .find(Query::label("Selection editor"))
        .unique_ax()
        .unwrap()
        .widget_id()
        .unwrap();
    assert!(h.ax_focus("Selection editor"));
    h.tick();
    assert_eq!(h.focused_widget(), Some(id));
    (h, handle, id)
}
fn atomic_select_delete(atomic: Atomic, door: Door) {
    on_main(move || {
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            let model = atomic_doc(atomic);
            let (mut h, handle, _) = mount_doc(model.clone());
            let result = catch_unwind(AssertUnwindSafe(|| match door {
                Door::Keyboard => command_a(&mut h),
                Door::Handle => handle.select_all(),
                Door::ContextMenu => unreachable!("atomic witnesses use keyboard/handle"),
            }));
            println!(
                "W604B2_ATOMIC {}",
                serde_json::json!({"atomic":format!("{atomic:?}"), "door":format!("{door:?}"),
            "panicked":result.is_err(), "selection":format!("{:?}",handle.selection())})
            );
            assert!(
                result.is_ok(),
                "w6-04b2: select-all on {atomic:?} must not panic through {door:?}"
            );
            Clipboard::set_text("sentinel").unwrap();
            handle.copy();
            let copied = Clipboard::get_text().unwrap();
            assert_eq!(
                copied,
                model.borrow_untracked().full_text(),
                "copy includes the atomic-ending document contribution"
            );
            h.press_key(Key::Backspace);
            let m = model.borrow_untracked();
            println!(
                "W604B2_ATOMIC_DELETE {}",
                serde_json::json!({"atomic":format!("{atomic:?}"), "door":format!("{door:?}"),
            "copied":copied,"remaining_blocks":m.block_count(),"remaining_text":m.full_text()})
            );
            assert_eq!(
                m.block_count(),
                1,
                "w6-04b2: whole-document selection includes the ending {atomic:?}"
            );
            assert!(
                m.paragraph(0).is_empty(),
                "delete after select-all empties the document"
            );
        })
    });
}
#[test]
fn keyboard_select_all_delete_includes_table_end() {
    atomic_select_delete(Atomic::Table, Door::Keyboard);
}
#[test]
fn keyboard_select_all_delete_includes_embed_end() {
    atomic_select_delete(Atomic::Embed, Door::Keyboard);
}
#[test]
fn handle_select_all_delete_includes_table_end() {
    atomic_select_delete(Atomic::Table, Door::Handle);
}
#[test]
fn handle_select_all_delete_includes_embed_end() {
    atomic_select_delete(Atomic::Embed, Door::Handle);
}
fn live_cell_select(door: Door, composition: bool) {
    on_main(move || {
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            let mut model = RichDocModel::new();
            model.insert_table_block(DocCaret::start(), 1, 1);
            model.insert_text(DocCaret::start(), "unrelated");
            let model = SharedRichDocModel::new(model);
            let (mut h, handle, id) = mount_doc(model.clone());
            let r = with_doc(&h, id, |d| d.table_cell_rect_for_test(1, 0, 0))
                .expect("committed cell rect");
            h.click_at(Point::new(
                r.origin.x + r.size.width / 2.0,
                r.origin.y + r.size.height / 2.0,
            ));
            h.tick();
            assert!(
                handle.active_cell().is_some(),
                "real pointer entry starts a live cell edit"
            );
            h.type_str(SEED);
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(1)
                    .as_table()
                    .unwrap()
                    .cell_or_default(0, 0)
                    .flat_text(),
                SEED,
                "fixture types into the real live cell"
            );
            let sink = std::rc::Rc::new(openapp_widgets_testkit::RecordingWindowSink::default());
            h.app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap()
                .bind_window_sink(sink.clone());
            if composition {
                let version_before = model.borrow_untracked().version();
                assert_eq!(
                    h.focused_widget(),
                    Some(id),
                    "the live cell uses the document's native receiver"
                );
                h.compose("漢", Some((3, 3)));
                assert!(
                    matches!(
                        h.app()
                            .runtime(openapp_platform::WindowId::MAIN)
                            .unwrap()
                            .ime_state(),
                        openapp_platform::ImeState::Composing { .. }
                    ),
                    "native session is actually composing"
                );
                assert_eq!(
                    model.borrow_untracked().version(),
                    version_before,
                    "preedit is off-model"
                );
                assert_eq!(
                    model
                        .borrow_untracked()
                        .block(1)
                        .as_table()
                        .unwrap()
                        .cell_or_default(0, 0)
                        .flat_text(),
                    SEED
                );
                assert_eq!(
                    with_doc(&h, id, |d| d.preedit_for_test()),
                    Some(("漢".into(), Some((3, 3))))
                );
                let published = with_doc(&h, id, |d| {
                    d.accessibility_text().expect("live-cell TEXT surface")
                });
                assert_eq!(published.runs.iter().map(|r| r.text.as_str()).collect::<String>(), format!("{SEED}漢"),
                "the shared provisional projection targets the cell, without a parked-body ghost");
            }
            let parked = handle.caret();
            let before = model
                .borrow_untracked()
                .block(0)
                .as_paragraph()
                .unwrap()
                .text()
                .as_str()
                .to_owned();
            assert_eq!(
                before, "unrelated",
                "parked document paragraph has real unrelated content"
            );
            match door {
                Door::Keyboard => command_a(&mut h),
                Door::Handle => handle.select_all(),
                Door::ContextMenu => unreachable!("cell witnesses use keyboard/handle"),
            }
            h.tick();
            let selection = with_doc(&h, id, |d| d.cell_text_selection_for_test());
            println!(
                "W604B2_CELL {}",
                serde_json::json!({"door":format!("{door:?}"), "cell_selection":selection,
            "document_selection":format!("{:?}",handle.selection()), "caret_moved":handle.caret()!=parked})
            );
            assert_eq!(
                handle.caret(),
                parked,
                "select-all in a cell must preserve the parked document caret"
            );
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_paragraph()
                    .unwrap()
                    .text()
                    .as_str(),
                before
            );
            let expected = if composition {
                format!("{SEED}漢")
            } else {
                SEED.to_owned()
            };
            let extent = expected.chars().count();
            assert_eq!(
                selection,
                Some((0, extent)),
                "w6-04b2: select-all targets the settled live cell through {door:?}"
            );
            if composition {
                let committed = model
                    .borrow_untracked()
                    .block(1)
                    .as_table()
                    .unwrap()
                    .cell_or_default(0, 0)
                    .flat_text();
                assert_eq!(committed, expected, "both Select All doors settle the visible cell preedit before measuring the range");
                assert_eq!(
                    committed.len(),
                    13,
                    "the settled fixture has thirteen UTF-8 bytes"
                );
                let published = with_doc(&h, id, |d| {
                    d.accessibility_text()
                        .expect("settled live-cell TEXT surface")
                });
                let (anchor, focus) = published.selection.expect("native selected range");
                let byte_at = |position: openapp_a11y::AxTextPosition| {
                    published.runs[..position.run]
                        .iter()
                        .map(|run| run.text.len())
                        .sum::<usize>()
                        + published.runs[position.run].character_lengths[..position.character]
                            .iter()
                            .map(|length| usize::from(*length))
                            .sum::<usize>()
                };
                assert_eq!(
                    (byte_at(anchor), byte_at(focus)),
                    (0, 13),
                    "native published endpoints span the actual settled UTF-8 cell story"
                );
                assert_eq!(
                    sink.events()
                        .iter()
                        .filter(|e| matches!(e, openapp_widgets_testkit::WindowSinkEvent::ImeReset))
                        .count(),
                    1
                );
                assert!(!matches!(
                    h.app()
                        .runtime(openapp_platform::WindowId::MAIN)
                        .unwrap()
                        .ime_state(),
                    openapp_platform::ImeState::Composing { .. }
                ));
                assert!(with_doc(&h, id, |d| d.preedit_for_test().is_none()));
                h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "漢".into() });
                h.tick();
                assert_eq!(
                    model
                        .borrow_untracked()
                        .block(1)
                        .as_table()
                        .unwrap()
                        .cell_or_default(0, 0)
                        .flat_text(),
                    committed
                );
                assert_eq!(
                    with_doc(&h, id, |d| d.cell_text_selection_for_test()),
                    Some((0, extent))
                );
                assert_eq!(
                    sink.events()
                        .iter()
                        .filter(|e| matches!(e, openapp_widgets_testkit::WindowSinkEvent::ImeReset))
                        .count(),
                    1,
                    "the superseded late commit cannot reset twice"
                );
            }
        })
    });
}
#[test]
fn keyboard_select_all_targets_live_cell() {
    live_cell_select(Door::Keyboard, false);
}
#[test]
fn handle_select_all_targets_live_cell() {
    live_cell_select(Door::Handle, false);
}

#[test]
fn every_select_all_door_commits_visible_preedit_before_reading_extent() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for kind in [
            Kind::Field,
            Kind::Area,
            Kind::RichField,
            Kind::RichArea,
            Kind::Code,
            Kind::Doc,
        ] {
            for door in [Door::Keyboard, Door::Handle] {
                let Case {
                    widget,
                    text,
                    selection,
                    select_all,
                    composing,
                    ..
                } = fixture(kind, Mode::Normal);
                let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)));
                let mut h = MountSpec::new(Size {
                    width: 600.0,
                    height: 300.0,
                })
                .unpainted()
                .install(app);
                {
                    let __w606_frame_count: u64 = 4;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert!(h.ax_focus("Selection editor"));
                h.tick();
                let id = h
                    .find(Query::label("Selection editor"))
                    .unique_ax()
                    .unwrap()
                    .widget_id()
                    .unwrap();
                let resets = std::rc::Rc::new(std::cell::Cell::new(0));
                let count = resets.clone();
                h.app_mut()
                    .runtime_mut(openapp_platform::WindowId::MAIN)
                    .unwrap()
                    .bind_window_sink(std::rc::Rc::new(
                        openapp_widgets_testkit::RecordingWindowSink::with_observer({
                            let callback: std::rc::Rc<dyn Fn()> =
                                std::rc::Rc::new(move || count.set(count.get() + 1));
                            std::rc::Rc::new(move |event| match event {
                                openapp_widgets_testkit::WindowSinkEvent::ImeReset => {
                                    callback();
                                    true
                                }
                                _ => true,
                            })
                        }),
                    ));
                h.compose("漢", Some((3, 3)));
                assert!(composing.as_ref().map_or_else(
                    || with_doc(&h, id, |d| d.preedit_for_test().is_some()),
                    |f| f()
                ));
                match door {
                    Door::Keyboard => command_a(&mut h),
                    Door::Handle => select_all.unwrap()(),
                    Door::ContextMenu => unreachable!(),
                }
                h.tick();
                let committed = text();
                assert_eq!(
                    committed.len(),
                    SEED.len() + "漢".len(),
                    "{kind:?}/{door:?}: retain visible preedit exactly once"
                );
                assert_eq!(committed.matches('漢').count(), 1);
                assert!(
                    !composing.as_ref().map_or_else(
                        || with_doc(&h, id, |d| d.preedit_for_test().is_some()),
                        |f| f()
                    ),
                    "{kind:?}/{door:?}: composition is settled"
                );
                let expected = match kind {
                    Kind::Code => "Some(0..13)".to_owned(),
                    Kind::Doc => format!(
                        "{:?}",
                        Some(
                            DocCaret::start()..DocCaret {
                                block: 0,
                                pos: openapp_text::BytePos(13)
                            }
                        )
                    ),
                    _ => "Some(0..11)".to_owned(),
                };
                assert_eq!(
                    selection(),
                    expected,
                    "{kind:?}/{door:?}: extent is read after commit"
                );
                assert_eq!(
                    resets.get(),
                    1,
                    "{kind:?}/{door:?}: use the existing single platform reset"
                );
                h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "漢".into() });
                h.tick();
                assert_eq!(
                    text(),
                    committed,
                    "{kind:?}/{door:?}: trailing native commit cannot replace the new selection"
                );
                assert_eq!(selection(), expected);
            }
        }
    });
}

#[test]
fn queued_select_all_is_inert_after_receiving_editor_is_severed() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let Case {
            widget,
            selection,
            select_all,
            ..
        } = fixture(Kind::Field, Mode::Normal);
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)));
        let mut h = MountSpec::new(Size {
            width: 600.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(h.ax_focus("Selection editor"));
        h.tick();
        h.compose("漢", Some((3, 3)));
        // AX queries prepare a frame; resolve before queuing the operation.
        let id = h
            .find(Query::label("Selection editor"))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        let before = selection();
        select_all.unwrap()();
        assert_eq!(
            selection(),
            before,
            "composition settlement is deferred to its runtime boundary"
        );
        h.app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .unwrap()
            .remove_widget(id);
        h.tick();
        assert_eq!(
            selection(),
            before,
            "a retained deferred selection must not execute after severance"
        );
    });
}

#[test]
fn rich_clipboard_frames_at_4x() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/style-axes-evidence/codex-batch6/w6-04b3/frames");
            for (mode, theme) in [
                ("light", openapp_style::Theme::light()),
                ("dark", openapp_style::Theme::dark()),
            ] {
                for kind in [Kind::RichField, Kind::RichArea, Kind::Doc] {
                    let Case { widget, text, .. } = fixture(kind, Mode::Empty);
                    let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)))
                        .theme(Signal::new(theme.clone()));
                    let mut h = MountSpec::new(Size {
                        width: 360.0,
                        height: 140.0,
                    })
                    .scale_factor(4.0)
                    .unpainted()
                    .install(app);
                    {
                        let __w606_frame_count: u64 = 4;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    assert!(h.ax_focus("Selection editor"));
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    let dir = root.join(format!("{mode}-{kind:?}"));
                    let rest = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &dir.join("rest"),
                        None,
                    )
                    .unwrap();
                    Clipboard::write_transfer("Bold mid Ital Blue", Some("<p><b>Bold</b> mid <i>Ital</i> <span style=\"color:#237bd1\">Blue</span></p>")).unwrap();
                    h.raw_key(
                        Key::Character("v".into()),
                        true,
                        Modifiers::NONE
                            .with_cmd(cfg!(target_os = "macos"))
                            .with_ctrl(!cfg!(target_os = "macos"))
                            .with_accelerator(true),
                        None,
                    );
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    assert!(
                        text().contains("Bold mid Ital Blue"),
                        "{mode}/{kind:?}: actual pasted content"
                    );
                    let pasted = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &dir.join("pasted"),
                        None,
                    )
                    .unwrap();
                    assert_ne!(
                        rest.hashes["frame.png"], pasted.hashes["frame.png"],
                        "rich paste changes real native pixels"
                    );
                }
            }
        })
    });
}

#[test]
fn multi_paragraph_paste_is_one_undo_action_across_six_editors() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();
            let plain = (0..120)
                .map(|i| format!("paragraph {i}"))
                .collect::<Vec<_>>()
                .join("\n");
            let html = format!("<pre><b>{plain}</b></pre>");
            let cmd = Modifiers::NONE
                .with_cmd(cfg!(target_os = "macos"))
                .with_ctrl(!cfg!(target_os = "macos"))
                .with_accelerator(true);
            for kind in [
                Kind::Field,
                Kind::Area,
                Kind::RichField,
                Kind::RichArea,
                Kind::Code,
                Kind::Doc,
            ] {
                let Case {
                    widget,
                    text,
                    select_all,
                    ..
                } = fixture(kind, Mode::Normal);
                let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)));
                let mut h = MountSpec::new(Size {
                    width: 600.0,
                    height: 300.0,
                })
                .unpainted()
                .install(app);
                {
                    let __w606_frame_count: u64 = 4;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert!(h.ax_focus("Selection editor"));
                h.tick();
                select_all.unwrap()();
                Clipboard::write_transfer(&plain, Some(&html)).unwrap();
                h.raw_key(Key::Character("v".into()), true, cmd, None);
                h.tick();
                let expected = if matches!(kind, Kind::Field | Kind::RichField) {
                    plain.replace('\n', "")
                } else {
                    plain.clone()
                };
                assert_eq!(text(), expected, "{kind:?}: real replacement paste");
                h.raw_key(Key::Character("z".into()), true, cmd, None);
                h.tick();
                assert_eq!(
                    text(),
                    SEED,
                    "{kind:?}: one undo restores the entire selection replaced by 120 paragraphs"
                );
                h.raw_key(Key::Character("z".into()), true, cmd.with_shift(true), None);
                h.tick();
                assert_eq!(
                    text(),
                    expected,
                    "{kind:?}: one redo reapplies the whole transaction"
                );
            }
        })
    });
}

#[test]
fn keyboard_live_cell_select_all_settles_suppressed_preedit() {
    live_cell_select(Door::Keyboard, true);
}
#[test]
fn handle_live_cell_select_all_settles_suppressed_preedit() {
    live_cell_select(Door::Handle, true);
}
