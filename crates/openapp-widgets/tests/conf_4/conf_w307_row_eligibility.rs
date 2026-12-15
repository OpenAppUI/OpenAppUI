//! Live data eligibility, independently of index and paint state.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_model::{ListModel, Selection, VecModel};
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers};
use openapp_signals::Signal;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{column, command_palette, dropdown, list_view, text, Combobox};
use std::{cell::RefCell, rc::Rc};

const LABEL: &str = "eligible rows";
const VALUES: [&str; 3] = ["alpha", "blocked", "omega"];
struct Case {
    widget: Box<dyn Widget>,
    read: Box<dyn Fn() -> Option<usize>>,
    seed: Box<dyn Fn(usize)>,
    shrink: Option<Box<dyn Fn()>>,
}
fn flat_case(name: &str, enabled: Signal<Vec<&'static str>>) -> Case {
    match name {
        "ListView" => {
            let model = Rc::new(VecModel::from(VALUES.to_vec()));
            let shrunk = model.clone();
            // Card `w5-24`: the list selects by the item's key (the item).
            let selection: Signal<Selection<&'static str>> = Signal::new(Selection::default());
            let read = selection.clone();
            let seed = selection.clone();
            let rows = model.clone();
            let widget = list_view(model, |item: &&str, _| text(*item))
                .row_enabled(move |item: &&str| enabled.get().contains(item))
                .selection(selection, |item: &&str| *item)
                .accessibility_label(LABEL)
                .width(240.0)
                .height(100.0);
            Case {
                widget: Box::new(widget),
                // The cursor row: where the selected key stands in the LIVE model.
                read: Box::new(move || {
                    let key = *read.peek().first()?;
                    (0..rows.len()).find(|&i| rows.item(i) == Some(key))
                }),
                seed: Box::new(move |i| seed.update(|s| s.click(VALUES[i]))),
                shrink: Some(Box::new(move || shrunk.truncate(2))),
            }
        }
        "Combobox" => {
            let items = Signal::new(VALUES.iter().map(|s| s.to_string()).collect::<Vec<_>>());
            let shrunk = items.clone();
            let widget = Combobox::new(Signal::new(String::new()))
                .options(items)
                .option_label(|s: &String| s.clone())
                .row_enabled(move |item: &String| enabled.get().contains(&item.as_str()))
                .min_chars_to_open(0)
                .accessibility_label(LABEL)
                .width(240.0);
            let read = widget.cursor_signal();
            let seed = widget.highlighted_index_writer_for_test();
            Case {
                widget: Box::new(widget),
                read: Box::new(move || read.peek()),
                seed: Box::new(move |i| seed(Some(i))),
                shrink: Some(Box::new(move || shrunk.update(|v| v.truncate(2)))),
            }
        }
        "CommandPalette" => {
            let items = Signal::new(VALUES.iter().map(|s| s.to_string()).collect::<Vec<_>>());
            let shrunk = items.clone();
            let widget = command_palette(Signal::new(true))
                .items(items)
                .row_enabled(move |item: &String| enabled.get().contains(&item.as_str()));
            let read = widget.cursor_signal();
            let seed = widget.selected_index_writer_for_test();
            Case {
                widget: Box::new(widget),
                read: Box::new(move || read.peek()),
                seed: Box::new(move |i| seed(Some(i))),
                shrink: Some(Box::new(move || shrunk.update(|v| v.truncate(2)))),
            }
        }
        "Dropdown" => {
            let widget = dropdown(Signal::new("alpha".to_string()))
                .options(
                    VALUES
                        .iter()
                        .map(|s| (s.to_string(), s.to_string().into()))
                        .collect(),
                )
                .row_enabled(move |item: &String| enabled.get().contains(&item.as_str()))
                .accessibility_label(LABEL)
                .width(240.0);
            let read = widget.cursor_signal();
            let seed = widget.highlighted_index_writer_for_test();
            Case {
                widget: Box::new(widget),
                read: Box::new(move || read.peek()),
                seed: Box::new(move |i| seed(Some(i))),
                shrink: None,
            }
        }
        _ => tree_table_case(name, enabled),
    }
}

// Real model publication and stable node identities for the collection adapters.
use openapp_model::{TableModel, TreeModel, TreeNavigation};
#[derive(Clone)]
struct RowTable {
    values: Rc<RefCell<Vec<String>>>,
    columns: Rc<Vec<openapp_model::ColumnSpec<u8>>>,
    notifier: Rc<openapp_model::Notifier<openapp_model::TableChange>>,
}
impl RowTable {
    fn new() -> Self {
        Self {
            values: Rc::new(RefCell::new(VALUES.iter().map(|s| s.to_string()).collect())),
            columns: Rc::new(vec![openapp_model::ColumnSpec::new(
                0,
                "Value",
                openapp_model::ColumnWidth::Fixed(180.0),
            )]),
            notifier: Rc::new(openapp_model::Notifier::<openapp_model::TableChange>::new()),
        }
    }
    fn shrink(&self) {
        self.values.borrow_mut().truncate(2);
        self.notifier.notify(&openapp_model::TableChange::Reset);
    }
}
impl TableModel for RowTable {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        self.values.borrow().len()
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _: u8) -> Option<String> {
        self.values.borrow().get(row).cloned()
    }
}

impl openapp_model::ModelPublisher for RowTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        (*self.notifier).clone()
    }
}
#[derive(Clone)]
pub(super) struct RowTree {
    model: Rc<RefCell<openapp_model::MapTreeModel<u32, String>>>,
}
impl RowTree {
    pub(super) fn new(column: bool) -> Self {
        let root = if column { 0 } else { 10 };
        let mut model = openapp_model::MapTreeModel::new(
            root,
            if column { "root" } else { "alpha" }.to_owned(),
        );
        if column {
            model.insert_child(root, 10, "alpha".to_owned()).unwrap();
        }
        model.insert_child(root, 20, "blocked".to_owned()).unwrap();
        model.insert_child(root, 30, "omega".to_owned()).unwrap();
        Self {
            model: Rc::new(RefCell::new(model)),
        }
    }
    fn shrink(&self) {
        self.model.borrow_mut().remove_subtree(30).unwrap();
    }
}
impl TreeNavigation for RowTree {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        self.model.borrow().root_untracked()
    }
    fn child_slots_untracked(&self, node: u32) -> openapp_model::TreeChildren<u32> {
        self.model.borrow().child_slots_untracked(node)
    }
}

impl openapp_model::ModelPublisher for RowTree {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.model.borrow().notifier()
    }
}
impl TreeModel for RowTree {
    type Item = String;
    fn parent_untracked(&self, id: u32) -> Option<u32> {
        self.model.borrow().parent_untracked(id)
    }
    fn item_untracked(&self, id: u32) -> Option<String> {
        self.model.borrow().item_untracked(id)
    }
}
fn tree_table_case(name: &str, enabled: Signal<Vec<&'static str>>) -> Case {
    match name {
        "TableView" => {
            let model = RowTable::new();
            let shrunk = model.clone();
            // Card `w5-24`: the table selects by the row's value (its key).
            let selection: Signal<Selection<String>> = Signal::new(Selection::default());
            let read = selection.clone();
            let seed = selection.clone();
            let rows = model.clone();
            let widget = openapp_widgets::table_view(model)
                .row_enabled(move |table_row| {
                    let model = table_row.model();
                    let row = table_row.index();
                    model
                        .cell(row, 0)
                        .is_some_and(|value| enabled.get().contains(&value.as_str()))
                })
                .selection(selection, |table_row| {
                    let model = table_row.model();
                    let row = table_row.index();
                    model.cell(row, 0).unwrap_or_default()
                })
                .accessibility_label(LABEL)
                .width(240.0)
                .height(100.0);
            Case {
                widget: Box::new(widget),
                // The cursor row: where the selected key stands in the LIVE table.
                read: Box::new(move || {
                    let key = read.peek().first().cloned()?;
                    (0..rows.row_count())
                        .find(|&i| rows.cell(i, 0).as_deref() == Some(key.as_str()))
                }),
                seed: Box::new(move |i| seed.update(|s| s.click(VALUES[i].to_string()))),
                shrink: Some(Box::new(move || shrunk.shrink())),
            }
        }
        "Tree" => {
            let model = RowTree::new(false);
            let shrunk = model.clone();
            let selection = Signal::new(Selection::default());
            let read = selection.clone();
            let seed = selection.clone();
            let widget = openapp_widgets::Tree::new(model, openapp_widgets::TreeCell::display)
                // Card w6-07b — the predicate reads the row's ITEM (its label).
                .row_enabled(move |label: &String| enabled.get().contains(&label.as_str()))
                .selection(selection)
                .accessibility_label(LABEL)
                .width(240.0)
                .height(100.0);
            widget.expand(10);
            Case {
                widget: Box::new(widget),
                read: Box::new(move || read.peek().first().map(|id| (id / 10 - 1) as usize)),
                seed: Box::new(move |i| seed.set(Selection::single((i as u32 + 1) * 10))),
                shrink: Some(Box::new(move || shrunk.shrink())),
            }
        }
        "ColumnView" => {
            let model = RowTree::new(true);
            let shrunk = model.clone();
            let selection = Signal::new(Selection::default());
            let read = selection.clone();
            let seed = selection.clone();
            let widget = openapp_widgets::column_view(model, openapp_widgets::TreeCell::display)
                // Card w6-07b — the predicate reads the row's ITEM (its label).
                .row_enabled(move |label: &String| enabled.get().contains(&label.as_str()))
                .selection(selection)
                .accessibility_label(LABEL)
                .width(240.0)
                .height(100.0);
            Case {
                widget: Box::new(widget),
                read: Box::new(move || read.peek().first().map(|id| (id / 10 - 1) as usize)),
                seed: Box::new(move |i| seed.set(Selection::single((i as u32 + 1) * 10))),
                shrink: Some(Box::new(move || shrunk.shrink())),
            }
        }
        _ => panic!("unknown model case {name}"),
    }
}

#[derive(Clone, Copy)]
enum Scenario {
    Skip,
    AllDisabled,
    Shrink,
}
fn run_case(name: &'static str, scenario: Scenario) {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let enabled = Signal::new(vec!["alpha", "omega"]);
    let policy = enabled.clone();
    let state: Rc<RefCell<Option<Case>>> = Default::default();
    let sink = state.clone();
    let app = WidgetApp::new(move || {
        let mut case = flat_case(name, policy.clone());
        let widget = std::mem::replace(&mut case.widget, Box::new(text("unused")));
        *sink.borrow_mut() = Some(case);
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
    if name == "Combobox" || name == "Dropdown" {
        h.click_label(LABEL);
    } else if name != "CommandPalette" {
        assert!(
            h.ax_focus(LABEL),
            "{name}: collection must accept keyboard focus"
        );
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let start = if matches!(scenario, Scenario::Shrink) {
        2
    } else {
        0
    };
    (state.borrow().as_ref().unwrap().seed)(start);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        (state.borrow().as_ref().unwrap().read)(),
        Some(start),
        "{name}: setup cursor"
    );
    match scenario {
        Scenario::Skip => {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::ArrowDown;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
            };
            assert_eq!(
                (state.borrow().as_ref().unwrap().read)(),
                Some(2),
                "{name}: skip disabled row DATA"
            );
        }
        Scenario::AllDisabled => {
            enabled.set(Vec::new());
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                (state.borrow().as_ref().unwrap().read)(),
                None,
                "{name}: all-disabled cursor"
            );
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::ArrowDown;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::ArrowUp;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
            };
            assert_eq!(
                (state.borrow().as_ref().unwrap().read)(),
                None,
                "{name}: finite all-disabled navigation"
            );
        }
        Scenario::Shrink => {
            enabled.set(vec!["alpha"]);
            if let Some(shrink) = &state.borrow().as_ref().unwrap().shrink {
                shrink();
            }
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if selects_by_key(name) {
                // Card `w5-24` (R1): a collection's selection is keyed by the
                // model, so the selected row the shrink removed DROPS OUT of it
                // — no other row takes its place. "No phantom" holds by
                // construction: a key the model no longer has is never selected.
                assert_eq!(
                    (state.borrow().as_ref().unwrap().read)(),
                    None,
                    "{name}: a vanished selected row drops out of the selection (no jump)"
                );
            } else if name == "Combobox" {
                // Card `w6-05b1` CONTRACT CHANGE (ruling F8, named in the card
                // report): Combobox's highlight names its candidate by POOL
                // index and follows it, so the highlighted row the shrink
                // removed clears it — no other row takes its place.
                assert_eq!(
                    (state.borrow().as_ref().unwrap().read)(),
                    None,
                    "{name}: a vanished highlighted candidate clears the highlight (no jump)"
                );
            } else {
                // A picker's highlight is a cursor over a short option list,
                // not a selection: it clamps to live eligible data.
                assert_eq!(
                    (state.borrow().as_ref().unwrap().read)(),
                    Some(0),
                    "{name}: shrink clamps to live eligible data"
                );
            }
        }
    }
}
/// The collections whose selection is keyed by the model (card `w5-24`).
fn selects_by_key(name: &str) -> bool {
    matches!(name, "ListView" | "TableView" | "Tree" | "ColumnView")
}
macro_rules! case {
    ($test:ident, $widget:literal, $scenario:ident) => {
        #[test]
        fn $test() {
            on_main(|| run_case($widget, Scenario::$scenario));
        }
    };
}
case!(list_skips_disabled_data, "ListView", Skip);
case!(list_all_disabled_is_none, "ListView", AllDisabled);
case!(list_shrink_drops_the_vanished_row, "ListView", Shrink);
case!(table_skips_disabled_data, "TableView", Skip);
case!(table_all_disabled_is_none, "TableView", AllDisabled);
case!(table_shrink_drops_the_vanished_row, "TableView", Shrink);
case!(tree_skips_disabled_data, "Tree", Skip);
case!(tree_all_disabled_is_none, "Tree", AllDisabled);
case!(tree_shrink_drops_the_vanished_row, "Tree", Shrink);
case!(column_skips_disabled_data, "ColumnView", Skip);
case!(column_all_disabled_is_none, "ColumnView", AllDisabled);
case!(column_shrink_drops_the_vanished_row, "ColumnView", Shrink);
case!(dropdown_skips_disabled_data, "Dropdown", Skip);
case!(dropdown_all_disabled_is_none, "Dropdown", AllDisabled);
case!(dropdown_shrink_clamps_to_eligible_data, "Dropdown", Shrink);
case!(combobox_skips_disabled_data, "Combobox", Skip);
case!(combobox_all_disabled_is_none, "Combobox", AllDisabled);
// Card `w6-05b1` (F8): was `combobox_shrink_clamps_to_eligible_data`.
case!(
    combobox_shrink_drops_the_vanished_highlight,
    "Combobox",
    Shrink
);
case!(palette_skips_disabled_data, "CommandPalette", Skip);
case!(palette_all_disabled_is_none, "CommandPalette", AllDisabled);
case!(
    palette_shrink_clamps_to_eligible_data,
    "CommandPalette",
    Shrink
);

#[test]
fn column_view_is_reachable_by_keyboard_tab() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                openapp_widgets::column_view(
                    RowTree::new(true),
                    openapp_widgets::TreeCell::display,
                )
                .accessibility_label(LABEL)
                .width(240.0)
                .height(100.0),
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Tab;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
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
        let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
        // The focused node AS PUBLISHED (w5-160: the declared name is folded
        // in by the runtime).
        let name = rt
            .focus()
            .focused()
            .and_then(|handle| crate::common::published_node(rt, handle.id()))
            .and_then(|node| node.name);
        assert_eq!(
            name.as_deref(),
            Some(LABEL),
            "Tab must reach the column browser"
        );
    });
}

#[test]
fn column_end_reveals_painted_data_and_preserves_pointer_mapping() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let selected = Signal::new(Selection::single(1_u32));
        let build_selection = selected.clone();
        let app = WidgetApp::new(move || {
            let mut model = openapp_model::MapTreeModel::new(0_u32, "root".to_string());
            for id in 1..=40 {
                model.insert_child(0, id, format!("row {id}")).unwrap();
            }
            WidgetApp::root(
                openapp_widgets::column_view(model, openapp_widgets::TreeCell::display)
                    .selection(build_selection.clone())
                    .accessibility_label(LABEL)
                    .width(240.0)
                    .height(100.0),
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
        assert!(h.ax_focus(LABEL));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        fn record(h: &mut HeadlessHarness<WidgetApp>) -> openapp_paint::test_support::MockPainter {
            h.app()
                .runtime(openapp_platform::WindowId::MAIN)
                .unwrap()
                .mark_root_paint_dirty_window_scoped();
            let mut painter = openapp_paint::test_support::MockPainter::new();
            openapp_platform::App::draw(
                h.app_mut(),
                openapp_platform::WindowId::MAIN,
                &mut painter,
                Size {
                    width: 400.0,
                    height: 300.0,
                },
            );
            painter
        }
        let has_text = |record: &openapp_paint::test_support::mock::ParagraphRecord, text: &str| {
            record
                .cache_key
                .as_ref()
                .is_some_and(|key| key.paragraph_inputs_for_test().0 == text)
        };
        let before = record(&mut h);
        assert!(
            before
                .paragraph_records
                .iter()
                .any(|r| has_text(r, "row 1")),
            "visible data control"
        );
        assert!(
            !before
                .paragraph_records
                .iter()
                .any(|r| has_text(r, "row 40")),
            "last row starts outside the viewport"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::End;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        assert_eq!(
            selected.peek().first().copied(),
            Some(40),
            "End selects the last live identity immediately"
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = record(&mut h);
        let last = after
            .paragraph_records
            .iter()
            .find(|r| has_text(r, "row 40"))
            .expect("End must actually paint the selected last row");
        assert!(
            (0.0..100.0).contains(&last.origin.y),
            "last row is drawn in the bounded viewport"
        );
        let max_rows = (100.0 / openapp_widgets_testkit::stock_small_row()).ceil() as usize + 1;
        assert!(
            after.paragraph_records.len() <= max_rows,
            "only the visible row window paints"
        );
        let click = openapp_geo::Point::new(last.origin.x + 5.0, last.origin.y + 5.0);
        selected.set(Selection::single(1));
        h.click_at(click);
        assert_eq!(
            selected.peek().first().copied(),
            Some(40),
            "hit testing includes the same revealed offset as paint"
        );
    });
}

/// Optional framedump diagnostic; behavior is asserted by the matrices above.
#[test]
fn row_navigation_frames() {
    let Ok(dir) = std::env::var("OPENAPP_ROWS_FRAME_DIR") else {
        return;
    };
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "ListView",
            "TableView",
            "Tree",
            "ColumnView",
            "Dropdown",
            "Combobox",
            "CommandPalette",
        ] {
            let state: Rc<RefCell<Option<Case>>> = Default::default();
            let sink = state.clone();
            let app = WidgetApp::new(move || {
                let mut case = flat_case(name, Signal::new(vec!["alpha", "omega"]));
                let widget = std::mem::replace(&mut case.widget, Box::new(text("unused")));
                *sink.borrow_mut() = Some(case);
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
            if name == "Combobox" || name == "Dropdown" {
                h.click_label(LABEL);
            } else if name != "CommandPalette" {
                assert!(h.ax_focus(LABEL));
            }
            {
                let __w606_frame_count: u64 = 12;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            (state.borrow().as_ref().unwrap().seed)(0);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            openapp_widgets_testkit::dump::dump_with_traces(
                &mut h,
                &std::path::Path::new(&dir).join(format!("{name}-resting")),
                None,
            )
            .expect("evidence dump");
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::ArrowDown;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            openapp_widgets_testkit::dump::dump_with_traces(
                &mut h,
                &std::path::Path::new(&dir).join(format!("{name}-driven")),
                None,
            )
            .expect("evidence dump");
        }
    });
}

/// The AX key a keyed collection publishes for the row keyed `key`: the row
/// key hashed (card `w5-24`, `collection_a11y::stable_item_key` — std's
/// `DefaultHasher`; `str` and `String` hash alike).
fn ax_key(key: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

fn assistive_row_activation(name: &'static str) {
    on_main(move || {
        let enabled = Signal::new(vec!["alpha", "omega"]);
        let case = flat_case(name, enabled.clone());
        let mut fixture = openapp_widgets_testkit::AxFixture::new(case.widget);
        (case.seed)(0);
        let key = ax_key(VALUES[1]);
        fixture.item(key, accesskit::Action::Click);
        assert_eq!(
            (case.read)(),
            Some(0),
            "{name}: AT cannot select disabled row data"
        );
        let last = ax_key(VALUES[2]);
        fixture.item(last, accesskit::Action::Click);
        assert_eq!(
            (case.read)(),
            Some(2),
            "{name}: enabled AT activation remains operable"
        );
        enabled.set(vec!["alpha"]);
        (case.seed)(0);
        fixture.item(last, accesskit::Action::Click);
        assert_eq!(
            (case.read)(),
            Some(0),
            "{name}: AT rechecks live data eligibility"
        );
    });
}

#[test]
fn list_assistive_activation_obeys_live_eligibility() {
    assistive_row_activation("ListView");
}
#[test]
fn table_assistive_activation_obeys_live_eligibility() {
    assistive_row_activation("TableView");
}
