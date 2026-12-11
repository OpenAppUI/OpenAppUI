//! w3-07: the same row-navigation contract across all seven card-owned widgets.
use crate::common::on_main;
use crate::style_support::roster::{sweep_table, sweep_tree};
use openapp_geo::Size;
use openapp_model::{Selection, VecModel};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_signals::Signal;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{
    column, command_palette, dropdown, list_view, table_view, text, Combobox, Tree,
};
use std::cell::RefCell;
use std::rc::Rc;
const LABEL: &str = "row navigation witness";
const NAMES: &[&str] = &[
    "ListView",
    "TableView",
    "Tree",
    "ColumnView",
    "Dropdown",
    "Combobox",
    "CommandPalette",
];
type Read = Box<dyn Fn() -> Option<usize>>;
type Seed = Box<dyn Fn(usize)>;
struct Case {
    widget: Box<dyn Widget>,
    read: Read,
    seed: Seed,
}
fn build(name: &str) -> Case {
    match name {
        "ListView" => {
            // Card `w5-24`: the list selects by the item's key (the item).
            const ROWS: [&str; 3] = ["zero", "one", "two"];
            let selection: Signal<Selection<&'static str>> = Signal::new(Selection::default());
            let read = selection.clone();
            let seed = selection.clone();
            Case {
                widget: Box::new(
                    list_view(VecModel::from(ROWS.to_vec()), |s: &&str, _| text(*s))
                        .selection(selection, |s: &&str| *s)
                        .accessibility_label(LABEL)
                        .width(240.0)
                        .height(100.0),
                ),
                read: Box::new(move || {
                    let key = *read.peek().anchor()?;
                    ROWS.iter().position(|row| *row == key)
                }),
                seed: Box::new(move |i| seed.update(|s| s.click(ROWS[i]))),
            }
        }
        "TableView" => {
            // The sweep table's rows carry no identity: keyed by row number.
            let selection = Signal::new(Selection::single(1usize));
            let read = selection.clone();
            let seed = selection.clone();
            Case {
                widget: Box::new(
                    table_view(sweep_table())
                        .selection(selection, |table_row| table_row.index())
                        .accessibility_label(LABEL)
                        .width(240.0)
                        .height(100.0),
                ),
                read: Box::new(move || read.peek().anchor().copied()),
                seed: Box::new(move |i| seed.update(|s| s.click(i))),
            }
        }
        "Tree" => {
            let selection = Signal::new(Selection::single(1u32));
            let read = selection.clone();
            let seed = selection.clone();
            let w = Tree::new(sweep_tree(), openapp_widgets::TreeCell::display)
                .selection(selection)
                .accessibility_label(LABEL)
                .width(240.0)
                .height(100.0);
            w.expand(0);
            Case {
                widget: Box::new(w),
                read: Box::new(move || read.peek().anchor().map(|i| *i as usize)),
                seed: Box::new(move |i| seed.set(Selection::single(i as u32))),
            }
        }
        "ColumnView" => {
            let selection = Signal::new(Selection::single(20u32));
            let read = selection.clone();
            let seed = selection.clone();
            Case {
                widget: Box::new(
                    openapp_widgets::column_view(
                        super::conf_w307_row_eligibility::RowTree::new(true),
                        openapp_widgets::TreeCell::display,
                    )
                    .selection(selection)
                    .accessibility_label(LABEL)
                    .width(240.0)
                    .height(100.0),
                ),
                read: Box::new(move || read.peek().first().map(|id| (id / 10 - 1) as usize)),
                seed: Box::new(move |index| seed.set(Selection::single((index as u32 + 1) * 10))),
            }
        }
        "Dropdown" => {
            let selection = Signal::new(1usize);
            let read = selection.clone();
            let seed = selection.clone();
            Case {
                widget: Box::new(
                    dropdown(selection)
                        .options(vec![
                            (0, "zero".into()),
                            (1, "one".into()),
                            (2, "two".into()),
                        ])
                        .accessibility_label(LABEL)
                        .width(240.0),
                ),
                read: Box::new(move || Some(read.peek())),
                seed: Box::new(move |i| seed.set(i)),
            }
        }
        "Combobox" => {
            let w = Combobox::new(Signal::new(String::new()))
                .options(Signal::new(vec![
                    "zero".to_owned(),
                    "one".to_owned(),
                    "two".to_owned(),
                ]))
                .option_label(|s: &String| s.clone())
                .min_chars_to_open(0)
                .accessibility_label(LABEL)
                .width(240.0);
            let read = w.cursor_signal();
            let seed = w.highlighted_index_writer_for_test();
            Case {
                widget: Box::new(w),
                read: Box::new(move || read.peek()),
                seed: Box::new(move |i| seed(Some(i))),
            }
        }
        "CommandPalette" => {
            let w = command_palette(Signal::new(true)).items(Signal::new(vec![
                "zero".to_owned(),
                "one".to_owned(),
                "two".to_owned(),
            ]));
            let read = w.cursor_signal();
            let seed = w.selected_index_writer_for_test();
            Case {
                widget: Box::new(w),
                read: Box::new(move || read.peek()),
                seed: Box::new(move |i| seed(Some(i))),
            }
        }
        _ => panic!("unknown case {name}"),
    }
}
fn probe(name: &'static str, keys: &[Key], start: usize) -> Option<usize> {
    let slot: Rc<RefCell<Option<(Read, Seed)>>> = Default::default();
    let sink = slot.clone();
    let app = WidgetApp::new(move || {
        let c = build(name);
        *sink.borrow_mut() = Some((c.read, c.seed));
        WidgetApp::root(column().child(c.widget))
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 400.0,
            height: 300.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if name == "Combobox" {
        h.click_label(LABEL);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    } else if name != "CommandPalette" {
        assert!(
            h.ax_focus(LABEL),
            "{name}: published collection must accept focus"
        );
    }
    (slot.borrow().as_ref().unwrap().1)(start);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        (slot.borrow().as_ref().unwrap().0)(),
        Some(start),
        "{name}: setup cursor must be seeded"
    );
    for key in keys {
        let (key, modifiers) = if matches!(name, "Combobox" | "CommandPalette")
            && matches!(key, Key::Home | Key::End)
        {
            let key = if openapp_geo::Platform::current().accelerator_is_command() {
                if *key == Key::Home {
                    Key::ArrowUp
                } else {
                    Key::ArrowDown
                }
            } else {
                key.clone()
            };
            (key, Modifiers::ACCELERATOR)
        } else {
            (key.clone(), Modifiers::NONE)
        };
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    (slot.borrow().as_ref().unwrap().0)()
}
fn sweep(keys: &[Key], start: usize, want: usize) {
    on_main({
        let keys = keys.to_vec();
        move || {
            openapp_text::install_default_text_model_registry_factory();
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            let mut offenders = Vec::new();
            for &name in NAMES {
                let got = probe(name, &keys, start);
                // Dropdown::move_selection documents wrapping for its CLOSED
                // native picker. The card explicitly preserves documented wrap.
                let want = match (name, keys.as_slice(), start) {
                    ("Dropdown", [Key::ArrowDown], 2) => 0,
                    ("Dropdown", [Key::ArrowUp], 0) => 2,
                    _ => want,
                };
                if got != Some(want) {
                    offenders.push(format!(
                        "{name}: {keys:?} from {start} -> {got:?}, expected {want}"
                    ));
                }
            }
            assert!(
                offenders.is_empty(),
                "row navigation offenders:\n{}",
                offenders.join("\n")
            );
        }
    });
}
#[test]
fn endpoint_command_reaches_first_row_in_every_collection() {
    sweep(&[Key::Home], 2, 0);
}
#[test]
fn endpoint_command_reaches_last_row_in_every_collection() {
    sweep(&[Key::End], 0, 2);
}
#[test]
fn page_up_reaches_first_row_when_all_rows_fit() {
    sweep(&[Key::PageUp], 1, 0);
}
#[test]
fn page_down_reaches_last_row_when_all_rows_fit() {
    sweep(&[Key::PageDown], 1, 2);
}
#[test]
fn arrow_down_advances_one_row() {
    sweep(&[Key::ArrowDown], 1, 2);
}
#[test]
fn arrow_up_advances_one_row() {
    sweep(&[Key::ArrowUp], 1, 0);
}
#[test]
fn arrow_down_obeys_documented_boundary_policy() {
    sweep(&[Key::ArrowDown], 2, 2);
}
#[test]
fn arrow_up_obeys_documented_boundary_policy() {
    sweep(&[Key::ArrowUp], 0, 0);
}
#[test]
fn popup_thumbs_have_one_shared_painter() {
    let mut sites = Vec::new();
    for file in crate::style_support::scan::all_source_files() {
        let raw =
            std::fs::read_to_string(crate::style_support::scan::widgets_src().join(&file)).unwrap();
        for (line, code) in crate::style_support::scan::production_lines(&raw) {
            if code.contains("const SCROLLBAR_THUMB_WIDTH") {
                sites.push(format!("{file}:{line}: {}", code.trim()));
            }
        }
    }
    assert!(
        sites.len() <= 1,
        "popup scrollbar width/painter is duplicated:\n{}",
        sites.join("\n")
    );
    // w5-14c — the one shared painter is the runtime's (openapp-widget
    // `scrollbar.rs`: `Scrollbar::paint`), and each popup list declares its
    // thumb as the Indicator bar of its scroll viewport instead of painting one.
    let shared = std::fs::read_to_string(
        crate::style_support::scan::widgets_src().join("../../openapp-widget/src/scrollbar.rs"),
    )
    .unwrap();
    assert!(
        shared.contains("pub(crate) fn paint("),
        "the runtime's scrollbar painter must own shared thumb painting"
    );
    for file in ["dropdown.rs", "combobox.rs", "command_palette.rs"] {
        let raw =
            std::fs::read_to_string(crate::style_support::scan::widgets_src().join(file)).unwrap();
        let code = crate::style_support::scan::production_lines(&raw)
            .into_iter()
            .map(|(_, line)| line)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            code.contains("ScrollbarKind::Indicator"),
            "{file}: must declare the shared painter's Indicator bar"
        );
        assert!(
            !code.contains("defaults::scroll_thumb("),
            "{file}: role ink belongs to shared painter"
        );
    }
}
#[test]
fn every_row_controller_consumer_has_an_enabled_row_policy() {
    // Existing APIs expose whole-widget disabled state, not per-row eligibility.
    // This source witness stays compilable before the new controller exists.
    let mut missing = Vec::new();
    for file in [
        "list_view.rs",
        "table_view.rs",
        "tree/widget.rs",
        "column_view.rs",
        "dropdown.rs",
        "combobox.rs",
        "command_palette.rs",
    ] {
        let raw =
            std::fs::read_to_string(crate::style_support::scan::widgets_src().join(file)).unwrap();
        let code = crate::style_support::scan::production_lines(&raw)
            .into_iter()
            .map(|(_, s)| s)
            .collect::<Vec<_>>()
            .join("\n");
        if !code.contains("RowCursor") || !code.contains("is_enabled") {
            missing.push(file);
        }
    }
    assert!(
        missing.is_empty(),
        "row navigation must consult the shared enabled-row policy: {missing:?}"
    );
}

#[test]
fn open_dropdown_navigates_without_committing_until_enter() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let selected: Rc<RefCell<Option<Signal<usize>>>> = Default::default();
        let sink = selected.clone();
        let app = WidgetApp::new(move || {
            let value = Signal::new(0);
            *sink.borrow_mut() = Some(value.clone());
            WidgetApp::root(
                column().child(
                    dropdown(value)
                        .options(vec![
                            (0, "zero".into()),
                            (1, "one".into()),
                            (2, "two".into()),
                        ])
                        .accessibility_label(LABEL)
                        .width(240.0),
                ),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 400.0,
                height: 300.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.click_label(LABEL);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            h.app()
                .runtime(openapp_platform::WindowId::MAIN)
                .unwrap()
                .popup_stack_depth(),
            1,
            "control: open popup"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowDown,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            selected.borrow().as_ref().unwrap().peek(),
            0,
            "moving popup cursor must not commit selection"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            selected.borrow().as_ref().unwrap().peek(),
            1,
            "Enter must commit the row reached by keyboard in the open list"
        );
    });
}

type ScrollRead = Box<dyn Fn(&dyn Widget) -> Option<f32>>;
fn scroll_reader<T: Widget + 'static>(_: &T, read: fn(&T) -> f32) -> ScrollRead {
    Box::new(move |w| (w as &dyn std::any::Any).downcast_ref::<T>().map(read))
}
fn popup_scroll(h: &HeadlessHarness<WidgetApp>, read: &ScrollRead) -> f32 {
    let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
    let arena = rt.arena();
    let mut stack = rt.mounted_popup_ids();
    while let Some(id) = stack.pop() {
        if let Some(w) = arena.get(id) {
            if let Some(value) = read(w) {
                return value;
            }
            w.children(&mut stack);
        }
    }
    panic!("mounted popup body must exist");
}
#[test]
fn popup_keyboard_reveal_is_complete_before_the_next_frame() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut offenders = Vec::new();
        for name in ["Combobox", "CommandPalette"] {
            let reader: Rc<RefCell<Option<ScrollRead>>> = Default::default();
            let sink = reader.clone();
            let app = WidgetApp::new(move || {
                let items = Signal::new((0..40).map(|i| format!("row {i:02}")).collect::<Vec<_>>());
                let w: Box<dyn Widget> = if name == "Combobox" {
                    let w = Combobox::new(Signal::new(String::new()))
                        .options(items)
                        .option_label(|s: &String| s.clone())
                        .min_chars_to_open(0)
                        .accessibility_label(LABEL)
                        .width(240.0);
                    // Infer the private body type from its public test constructor, but READ
                    // the actual mounted body in the runtime, never this throwaway instance.
                    *sink.borrow_mut() = Some(scroll_reader(&w.fresh_body_for_test(), |body| {
                        body.scroll_offset_for_test()
                    }));
                    Box::new(w)
                } else {
                    *sink.borrow_mut() = Some(Box::new(|w| {
                        (w as &dyn std::any::Any)
                            .downcast_ref::<openapp_widgets::PaletteBody<String>>()
                            .map(|b| b.scroll_offset_for_test())
                    }));
                    Box::new(command_palette(Signal::new(true)).items(items))
                };
                WidgetApp::root(column().child(w))
            });
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 600.0,
                    height: 500.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if name == "Combobox" {
                h.click_label(LABEL);
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            }
            let mut moved = false;
            // w7-15b (D3) — the popups' highlight follow is the engine's declared
            // `follow`, revealed at the key frame's commit (before its paint):
            // the frame the key's tick runs must leave the reveal COMPLETE, and
            // the frame after it must not move the offset again.
            for step in 0..30 {
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::ArrowDown,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let key_frame = popup_scroll(&h, reader.borrow().as_ref().unwrap());
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let next_frame = popup_scroll(&h, reader.borrow().as_ref().unwrap());
                moved |= key_frame > 0.0;
                if (key_frame - next_frame).abs() > 0.01 {
                    offenders.push(format!("{name} step {step}: the key's frame left scroll={key_frame}, the next frame changed it to {next_frame}"));
                }
            }
            assert!(
                moved,
                "{name}: control must actually navigate beyond the visible rows"
            );
        }
        assert!(
            offenders.is_empty(),
            "the reveal must be complete in the key's own frame, never a frame later:\n{}",
            offenders.join("\n")
        );
    });
}

// Searchable result navigation must preserve the independently editable query.
// w7-18a: the cursor is widget-owned — read-only plus a detached test writer.
struct SearchControls {
    query: openapp_signals::ReadSignal<String>,
    cursor: openapp_signals::ReadSignal<Option<usize>>,
    seed_cursor: Box<dyn Fn(Option<usize>)>,
}
fn search_controls(name: &'static str) -> (HeadlessHarness<WidgetApp>, SearchControls) {
    let state: Rc<RefCell<Option<SearchControls>>> = Default::default();
    let sink = state.clone();
    let app = WidgetApp::new(move || {
        let items = Signal::new(vec![
            "needle alpha".to_string(),
            "needle beta".to_string(),
            "needle omega".to_string(),
        ]);
        let (widget, query, cursor, seed_cursor): (Box<dyn Widget>, _, _, _) = if name == "Combobox"
        {
            let query = Signal::new("needle".to_string());
            let widget = Combobox::new(query.clone())
                .options(items)
                .option_label(|item: &String| item.clone())
                .min_chars_to_open(0)
                .accessibility_label(LABEL)
                .width(240.0);
            let cursor = widget.cursor_signal();
            let seed_cursor: Box<dyn Fn(Option<usize>)> =
                Box::new(widget.highlighted_index_writer_for_test());
            (Box::new(widget), query.read_only(), cursor, seed_cursor)
        } else {
            let widget = command_palette(Signal::new(true)).items(items);
            widget.set_query_for_test("needle".into());
            let query = widget.query_signal();
            let cursor = widget.cursor_signal();
            let seed_cursor: Box<dyn Fn(Option<usize>)> =
                Box::new(widget.selected_index_writer_for_test());
            (Box::new(widget), query, cursor, seed_cursor)
        };
        *sink.borrow_mut() = Some(SearchControls {
            query,
            cursor,
            seed_cursor,
        });
        WidgetApp::root(column().child(widget))
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 400.0,
            height: 300.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if name == "Combobox" {
        h.click_label(LABEL);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    let controls = state.borrow_mut().take().unwrap();
    assert_eq!(controls.query.peek(), "needle", "{name}: live query setup");
    (controls.seed_cursor)(Some(1));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, controls)
}

#[test]
fn searchable_home_end_remain_query_caret_commands() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        for name in ["Combobox", "CommandPalette"] {
            for (key, want) in [(Key::Home, "Xneedle"), (Key::End, "needleX")] {
                let (mut h, controls) = search_controls(name);
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = key;
                    let __w606_input_2 = Modifiers::NONE;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let modifiers: Modifiers = __w606_input_2;
                    h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert_eq!(
                    controls.cursor.peek(),
                    Some(1),
                    "{name}: plain Home/End preserve the result cursor"
                );
                h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
                );
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert_eq!(
                    controls.query.peek(),
                    want,
                    "{name}: text goes at the query endpoint"
                );
            }
        }
    });
}
#[test]
fn searchable_endpoint_chords_move_results_without_moving_the_query_caret() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let command = openapp_geo::Platform::current().accelerator_is_command();
        for name in ["Combobox", "CommandPalette"] {
            for last in [false, true] {
                let (mut h, controls) = search_controls(name);
                (controls.seed_cursor)(Some(if last { 0 } else { 2 }));
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                // Park the query caret at the OPPOSITE endpoint first.
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = if last { Key::Home } else { Key::End };
                    let __w606_input_2 = Modifiers::NONE;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let modifiers: Modifiers = __w606_input_2;
                    h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                let key = match (command, last) {
                    (true, false) => Key::ArrowUp,
                    (true, true) => Key::ArrowDown,
                    (false, false) => Key::Home,
                    (false, true) => Key::End,
                };
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = key;
                    let __w606_input_2 = Modifiers::ACCELERATOR;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let modifiers: Modifiers = __w606_input_2;
                    h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert_eq!(
                    controls.cursor.peek(),
                    Some(if last { 2 } else { 0 }),
                    "{name}: result endpoint chord"
                );
                assert_eq!(controls.query.peek(), "needle");
                h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
                );
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert_eq!(
                    controls.query.peek(),
                    if last { "Xneedle" } else { "needleX" },
                    "{name}: chord leaves query caret in place"
                );
            }
        }
    });
}
