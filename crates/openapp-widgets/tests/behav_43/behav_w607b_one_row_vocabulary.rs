//! **One row vocabulary** (card `w6-07b`): the four row collections — ListView,
//! TableView, Tree, ColumnView — answer the same questions the same way.
//!
//! The matrix builds each collection over the same six rows (`a`…`f`, `e`
//! disabled by its ITEM) and drives the same pointer sequence in every
//! [`SelectionMode`]: a click, a shift-click, a modifier-click, a click on the
//! disabled row. After every step each collection's selection must equal what
//! the model's own `Selection` state machine says for that step (a lockstep
//! oracle, not a hand-written expectation). The keyboard leg moves down from a
//! row and must skip the disabled one on all four.
//!
//! RED before the fix: Tree and ColumnView answer every click with
//! `select_only`, so `Multiple` and `None` ignore the mode.
//!
//! Beside the matrix:
//! - ArrowLeft on a collapsed Tree row selects its parent;
//! - a Tree's selected row is revealed in the viewport around it with no
//!   controller handed to the Tree (the runtime's reveal);
//! - a horizontal wheel over a ColumnView scrolls its columns (a declared
//!   horizontal viewport);
//! - a vertical wheel over a column scrolls that column — allowed-red, the
//!   columns become child viewports in w6-05b;
//! - ColumnView publishes its role and name.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size};
use openapp_model::{
    ColumnSpec, ColumnWidth, MapTreeModel, Notifier, Selection, SelectionMode, TableChange,
    TableModel, VecModel,
};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column_view, list_view, table_view, text, ScrollArea, TableRow, Tree};
use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
const ROW: f32 = 24.0;
const LABELS: [&str; 6] = ["a", "b", "c", "d", "e", "f"];

/// The ONE predicate every collection's `row_enabled` reads (by the row's item).
fn enabled(label: &str) -> bool {
    label != "e"
}

/// Tree / ColumnView node ids: 0 is the root, 1..=6 are `a`…`f`.
fn label_of(id: u32) -> String {
    if id == 0 {
        "root".into()
    } else {
        LABELS[id as usize - 1].into()
    }
}

fn letters_tree() -> MapTreeModel<u32, String> {
    let mut model = MapTreeModel::new(0u32, "root".to_owned());
    for (i, label) in LABELS.iter().enumerate() {
        model
            .insert_child(0, i as u32 + 1, (*label).to_owned())
            .unwrap();
    }
    model
}

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    Name,
}

/// A one-column table over the six labels.
#[derive(Clone)]
struct Letters {
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Rc<Notifier<TableChange>>,
}

impl Letters {
    fn new() -> Self {
        Self {
            columns: Rc::new(vec![ColumnSpec::new(
                Col::Name,
                "Name",
                ColumnWidth::Fixed(160.0),
            )]),
            notifier: Rc::new(Notifier::new()),
        }
    }
}

impl TableModel for Letters {
    type Item = String;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        LABELS.len()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<String> {
        LABELS.get(row).map(|l| (*l).to_owned())
    }
}

impl openapp_model::ModelPublisher for Letters {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        (*self.notifier).clone()
    }
}

/// One mounted collection and a reader of its selection, as labels.
struct Rig {
    name: &'static str,
    h: HeadlessHarness<WidgetApp>,
    selected: Box<dyn Fn() -> BTreeSet<String>>,
}

impl Rig {
    /// The window-local center of the row that announces `label`.
    fn row(&self, label: &str) -> Point {
        let hit = self
            .h
            .ax_hits()
            .into_iter()
            .find(|a| a.announced_label.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("{}: no accessible row announces {label:?}", self.name));
        let b = hit
            .bounds
            .unwrap_or_else(|| panic!("{}: the row {label:?} has no bounds", self.name));
        // The row's middle: clear of a Tree's disclosure at the leading edge.
        Point::new(
            b.origin.x + b.size.width * 0.5,
            b.origin.y + b.size.height * 0.5,
        )
    }
}

fn mounted(name: &'static str, app: WidgetApp, selected: Box<dyn Fn() -> BTreeSet<String>>) -> Rig {
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    Rig { name, h, selected }
}

fn list_rig(mode: SelectionMode) -> Rig {
    let sel: Signal<Selection<String>> = Signal::new(Selection::new(mode));
    let s = sel.clone();
    let app = WidgetApp::new_once(move || {
        let items: Vec<String> = LABELS.iter().map(|l| (*l).to_owned()).collect();
        WidgetApp::root(
            list_view(VecModel::from(items), |l: &String, _| text(l.clone()))
                .row_height(ROW)
                .row_enabled(|l: &String| enabled(l))
                .selection(s, |l: &String| l.clone())
                .accessibility_label("Letters")
                .height(300.0),
        )
    });
    mounted(
        "ListView",
        app,
        Box::new(move || sel.peek().iter().collect()),
    )
}

fn table_rig(mode: SelectionMode) -> Rig {
    let sel: Signal<Selection<String>> = Signal::new(Selection::new(mode));
    let s = sel.clone();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            table_view(Letters::new())
                .cell_template(|_row, _col, item: &String| text(item.clone()))
                .row_height(ROW)
                .row_enabled(|row: &TableRow<'_, Letters>| {
                    row.cell(Col::Name).is_some_and(|label| enabled(&label))
                })
                .selection(s, |row: &TableRow<'_, Letters>| {
                    row.cell(Col::Name).unwrap_or_default()
                })
                // A TableView publishes its rows only when it is named.
                .accessibility_label("Letters")
                .height(300.0),
        )
    });
    mounted(
        "TableView",
        app,
        Box::new(move || sel.peek().iter().collect()),
    )
}

fn tree_rig(mode: SelectionMode) -> Rig {
    let sel: Signal<Selection<u32>> = Signal::new(Selection::new(mode));
    let s = sel.clone();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            Tree::new(letters_tree(), openapp_widgets::TreeCell::display)
                .row_height(ROW)
                .row_enabled(|label: &String| enabled(label))
                .selection(s)
                .expanded(Signal::new(HashSet::from([0u32])))
                .accessibility_label("Letters")
                .height(300.0),
        )
    });
    mounted(
        "Tree",
        app,
        Box::new(move || sel.peek().iter().map(label_of).collect()),
    )
}

fn column_rig(mode: SelectionMode) -> Rig {
    let sel: Signal<Selection<u32>> = Signal::new(Selection::new(mode));
    let s = sel.clone();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            column_view(letters_tree(), openapp_widgets::TreeCell::display)
                .row_enabled(|label: &String| enabled(label))
                .selection(s)
                .accessibility_label("Letters")
                .height(300.0),
        )
    });
    mounted(
        "ColumnView",
        app,
        Box::new(move || sel.peek().iter().map(label_of).collect()),
    )
}

fn rigs(mode: SelectionMode) -> Vec<Rig> {
    vec![
        list_rig(mode),
        table_rig(mode),
        tree_rig(mode),
        column_rig(mode),
    ]
}

#[derive(Copy, Clone, Debug)]
enum Press {
    Click(&'static str),
    Shift(&'static str),
    Modifier(&'static str),
}

const MODES: [SelectionMode; 4] = [
    SelectionMode::Single,
    SelectionMode::Multiple,
    SelectionMode::MultipleWithModifier,
    SelectionMode::None,
];

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural-matrix; mechanism=one click routine over the Selection state machine, the mode honoured, a disabled row (by item) skipped — the same answer on all four row collections
#[test]
fn every_row_collection_answers_the_same_clicks_the_same_way() {
    on_main(|| {
        let order: Vec<String> = LABELS.iter().map(|l| (*l).to_owned()).collect();
        let presses = [
            Press::Click("a"),
            Press::Shift("c"),
            Press::Modifier("d"),
            Press::Click("e"),
            Press::Modifier("b"),
        ];
        let shift = Modifiers::NONE.with_shift(true);
        let accelerator = Modifiers::NONE.with_cmd(true).with_accelerator(true);
        let mut failures = Vec::new();
        for mode in MODES {
            for mut rig in rigs(mode) {
                let mut oracle: Selection<String> = Selection::new(mode);
                for press in presses {
                    let (label, modifiers) = match press {
                        Press::Click(l) => (l, Modifiers::NONE),
                        Press::Shift(l) => (l, shift),
                        Press::Modifier(l) => (l, accelerator),
                    };
                    let at = rig.row(label);
                    let _ = rig.h.click_with(at, modifiers);
                    {
                        let __w606_frame_count: u64 = 1;
                        let _ = rig.h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = rig.h.tick();
                        }
                    };
                    if enabled(label) {
                        match press {
                            Press::Click(l) => oracle.click(l.to_owned()),
                            Press::Shift(l) => oracle.shift_click(l.to_owned(), order.clone()),
                            Press::Modifier(l) => oracle.modifier_click(l.to_owned()),
                        }
                    }
                    let want: BTreeSet<String> = oracle.iter().collect();
                    let got = (rig.selected)();
                    if got != want {
                        failures.push(format!(
                            "{} {mode:?} after {press:?}: selected {got:?}, the Selection state machine says {want:?}",
                            rig.name
                        ));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-07b clicks] {} failures:\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural-matrix; mechanism=a later Shift press re-ranges from the anchor over what the anchor's click left (a desktop list), on all four row collections
/// **D-03 — Shift re-ranges, it does not accumulate.** A hand-written desktop
/// expectation (Finder / NSTableView), not the lockstep oracle: click `a`,
/// Shift+click `d` selects `a`…`d`; Shift+click `b` then SHRINKS it to `a`,`b`.
/// What the anchor's click left stays: Cmd+click `d` (the new anchor) gives
/// `a`,`b`,`d`; Shift+click `c` adds `c`; Shift+click `d` takes it away again
/// and keeps `a`,`b`,`d`.
#[test]
fn a_second_shift_click_re_ranges_from_the_anchor_on_every_row_collection() {
    on_main(|| {
        let shift = Modifiers::NONE.with_shift(true);
        let accelerator = Modifiers::NONE.with_cmd(true).with_accelerator(true);
        let set = |labels: &[&str]| -> BTreeSet<String> {
            labels.iter().map(|l| (*l).to_owned()).collect()
        };
        let steps: [(&str, Modifiers, BTreeSet<String>); 6] = [
            ("a", Modifiers::NONE, set(&["a"])),
            ("d", shift, set(&["a", "b", "c", "d"])),
            ("b", shift, set(&["a", "b"])),
            ("d", accelerator, set(&["a", "b", "d"])),
            ("c", shift, set(&["a", "b", "c", "d"])),
            ("d", shift, set(&["a", "b", "d"])),
        ];
        let mut failures = Vec::new();
        for mut rig in rigs(SelectionMode::MultipleWithModifier) {
            for (label, modifiers, want) in &steps {
                let at = rig.row(label);
                let _ = rig.h.click_with(at, *modifiers);
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = rig.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = rig.h.tick();
                    }
                };
                let got = (rig.selected)();
                if &got != want {
                    failures.push(format!("{} after {label:?} {modifiers:?}: selected {got:?}, a desktop list selects {want:?}", rig.name));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[D-03 re-range] {} failures:\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural-matrix; mechanism=the keyboard step skips a disabled row (by item) — the same answer on all four row collections
#[test]
fn every_row_collection_steps_past_a_disabled_row() {
    on_main(|| {
        let mut failures = Vec::new();
        for mut rig in rigs(SelectionMode::Single) {
            let at = rig.row("d");
            let _ = rig.h.click_with(at, Modifiers::NONE);
            let _ = rig.h.press_key(Key::ArrowDown);
            {
                let __w606_frame_count: u64 = 1;
                let _ = rig.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = rig.h.tick();
                }
            };
            let got = (rig.selected)();
            let want = BTreeSet::from(["f".to_owned()]);
            if got != want {
                failures.push(format!(
                    "{}: ArrowDown from `d` selected {got:?}, want {want:?} (`e` is disabled)",
                    rig.name
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-07b keyboard]\n{}",
            failures.join("\n")
        );
    });
}

/// Root 0 → [1 `a`, 2 `b`]; `b` → [3 `b1`]; only the root is expanded.
fn nested_tree() -> MapTreeModel<u32, String> {
    let mut model = MapTreeModel::new(0u32, "root".to_owned());
    model.insert_child(0, 1, "a".to_owned()).unwrap();
    model.insert_child(0, 2, "b".to_owned()).unwrap();
    model.insert_child(2, 3, "b1".to_owned()).unwrap();
    model
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=ArrowLeft on a collapsed Tree row moves to its parent (parent() on the one tree contract)
#[test]
fn arrow_left_on_a_collapsed_row_selects_its_parent() {
    on_main(|| {
        let sel: Signal<Selection<u32>> = Signal::new(Selection::new(SelectionMode::Single));
        let s = sel.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                Tree::new(nested_tree(), openapp_widgets::TreeCell::display)
                    .row_height(ROW)
                    .selection(s)
                    .expanded(Signal::new(HashSet::from([0u32])))
                    .height(300.0),
            )
        });
        let mut rig = mounted("Tree", app, Box::new(BTreeSet::new));
        let at = rig.row("b");
        let _ = rig.h.click_with(at, Modifiers::NONE);
        let _ = rig.h.press_key(Key::ArrowLeft);
        {
            let __w606_frame_count: u64 = 1;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        let got: Vec<String> = sel.peek().iter().map(label_of_nested).collect();
        assert_eq!(
            got,
            vec!["root".to_owned()],
            "[w6-07b] ArrowLeft on the collapsed row `b` selects {got:?}, want its parent"
        );
    });
}

fn label_of_nested(id: u32) -> String {
    ["root", "a", "b", "b1"][id as usize].to_owned()
}

/// A tree of `n` leaf rows under an expanded root.
fn long_tree(n: u32) -> MapTreeModel<u32, String> {
    let mut model = MapTreeModel::new(0u32, "root".to_owned());
    for id in 1..=n {
        model.insert_child(0, id, format!("row {id}")).unwrap();
    }
    model
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=the Tree reveals its selected row through the runtime's reveal in the nearest declared viewport — no controller is handed to the Tree
#[test]
fn a_tree_reveals_its_selected_row_in_the_viewport_around_it() {
    on_main(|| {
        // The ScrollArea's own controller is the observation point; the Tree
        // gets none.
        let viewport = openapp_widget::ScrollController::new();
        let v = viewport.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                ScrollArea::new(
                    Tree::new(long_tree(60), openapp_widgets::TreeCell::display)
                        .row_height(ROW)
                        .expanded(Signal::new(HashSet::from([0u32]))),
                )
                .with_controller(v)
                .height(200.0),
            )
        });
        let mut rig = mounted("Tree", app, Box::new(BTreeSet::new));
        let at = rig.row("row 2");
        let _ = rig.h.click_with(at, Modifiers::NONE);
        {
            let __w606_frame_count: u64 = 2;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        // End reveals the last row, Home the first: each must land in the
        // viewport, whatever the other left behind.
        let visible = |top: f32| {
            let offset = viewport.offset_signal().peek().y;
            let height = viewport.viewport_size_signal().peek().height;
            (
                top >= offset - 0.5 && top + ROW <= offset + height + 0.5,
                offset,
                height,
            )
        };
        let mut failures = Vec::new();
        // `row 60` is the 61st visible row (the root is row 0).
        for (key, name, top) in [(Key::End, "row 60", 60.0 * ROW), (Key::Home, "root", 0.0)] {
            let _ = rig.h.press_key(key.clone());
            {
                let __w606_frame_count: u64 = 3;
                let _ = rig.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = rig.h.tick();
                }
            };
            let (shown, offset, height) = visible(top);
            if !shown {
                failures.push(format!(
                    "after {key:?} the selected row `{name}` ({top}..{}) is outside the viewport {offset}..{}: \
                     the Tree did not reveal it",
                    top + ROW,
                    offset + height
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-07b reveal]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=the Tree's keyboard page is the part of it that is visible (clipped by the viewport around it), never its whole content box
#[test]
fn a_tree_page_is_the_rows_that_fit_in_the_viewport_around_it() {
    on_main(|| {
        let sel: Signal<Selection<u32>> = Signal::new(Selection::new(SelectionMode::Single));
        let s = sel.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                ScrollArea::new(
                    Tree::new(long_tree(60), openapp_widgets::TreeCell::display)
                        .row_height(ROW)
                        .selection(s)
                        .expanded(Signal::new(HashSet::from([0u32]))),
                )
                .height(200.0),
            )
        });
        let mut rig = mounted("Tree", app, Box::new(BTreeSet::new));
        let at = rig.row("root");
        let _ = rig.h.click_with(at, Modifiers::NONE);
        {
            let __w606_frame_count: u64 = 2;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        // 61 rows of 24 px in a 200 px viewport: a page is the 8 rows that fit.
        let page = (200.0 / ROW).floor() as u32;
        let selected = || sel.peek().anchor().copied();
        let mut failures = Vec::new();
        for (key, want) in [
            (Key::PageDown, page),
            (Key::PageDown, 2 * page),
            (Key::PageUp, page),
        ] {
            let _ = rig.h.press_key(key.clone());
            {
                let __w606_frame_count: u64 = 3;
                let _ = rig.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = rig.h.tick();
                }
            };
            let got = selected();
            if got != Some(want) {
                failures.push(format!(
                    "{key:?} selects row {got:?}, want row {want}: a page is the {page} rows visible in the \
                     200 px viewport, not the Tree's whole content box"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-07b page]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=the page of a Tree only partly inside the viewport is the rows of that part, and never zero
#[test]
fn a_tree_partly_scrolled_out_pages_by_its_visible_part_and_never_by_zero() {
    on_main(|| {
        let viewport = openapp_widget::ScrollController::new();
        let v = viewport.clone();
        let sel: Signal<Selection<u32>> = Signal::new(Selection::new(SelectionMode::Single));
        let s = sel.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                ScrollArea::new(
                    openapp_widgets::column()
                        .child(
                            Tree::new(long_tree(60), openapp_widgets::TreeCell::display)
                                .row_height(ROW)
                                .selection(s)
                                .expanded(Signal::new(HashSet::from([0u32]))),
                        )
                        .child(openapp_widgets::spacer_of(400.0)),
                )
                .with_controller(v)
                .height(200.0),
            )
        });
        let mut rig = mounted("Tree", app, Box::new(BTreeSet::new));
        let tree_h = 61.0 * ROW;
        let selected = || sel.peek().anchor().copied();
        let mut failures = Vec::new();
        // Tab gives the Tree the keyboard (its focus reveal runs now, before
        // the scroll below); the selection is the app's write, which reveals
        // nothing.
        let _ = rig.h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        // Only the tree's last 100 px show, the filler below them: a page is
        // the 4 rows of those 100 px.
        viewport.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, tree_h - 100.0),
        );
        sel.update(|selection| selection.select_only(58));
        {
            let __w606_frame_count: u64 = 3;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        let _ = rig.h.press_key(Key::PageUp);
        {
            let __w606_frame_count: u64 = 3;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        if selected() != Some(54) {
            failures.push(format!(
                "with its last 100 px visible, PageUp from row 58 selects {:?}, want row 54 (a page of the 4 visible rows)",
                selected()
            ));
        }
        // Only 10 px show: less than a row, and still a page of one.
        viewport.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, tree_h - 10.0),
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        let from = selected();
        let _ = rig.h.press_key(Key::PageUp);
        {
            let __w606_frame_count: u64 = 3;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        let want = from.and_then(|row| row.checked_sub(1));
        if selected() != want {
            failures.push(format!(
                "with 10 px of it visible, PageUp from row {from:?} selects {:?}, want {want:?}: a page is never zero rows",
                selected()
            ));
        }
        assert!(
            failures.is_empty(),
            "[w6-07b partial page]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=a click on a fully visible row of a Tree inside a ScrollArea selects it and moves no offset — the focus reveal of the whole Tree and the row's reveal both leave a visible rect where it is (46's w5-111 rule)
#[test]
fn a_click_on_a_fully_visible_tree_row_moves_no_offset() {
    on_main(|| {
        let mut failures = Vec::new();
        // (the rig, the offset, the row clicked): the Tree filling the viewport
        // and scrolled to its middle; the Tree with only its last 100 px shown.
        for (partly, offset, row) in [(false, 700.0, 32u32), (true, 61.0 * ROW - 100.0, 58)] {
            let viewport = openapp_widget::ScrollController::new();
            let v = viewport.clone();
            let sel: Signal<Selection<u32>> = Signal::new(Selection::new(SelectionMode::Single));
            let s = sel.clone();
            let app = WidgetApp::new_once(move || {
                let tree = Tree::new(long_tree(60), openapp_widgets::TreeCell::display)
                    .row_height(ROW)
                    .selection(s)
                    .expanded(Signal::new(HashSet::from([0u32])));
                let content: Box<dyn openapp_widget::Widget> = if partly {
                    Box::new(
                        openapp_widgets::column()
                            .child(tree)
                            .child(openapp_widgets::spacer_of(400.0)),
                    )
                } else {
                    Box::new(tree)
                };
                WidgetApp::root(ScrollArea::new(content).with_controller(v).height(200.0))
            });
            let mut rig = mounted("Tree", app, Box::new(BTreeSet::new));
            viewport.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, offset),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = rig.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = rig.h.tick();
                }
            };
            let before = viewport.offset_signal().peek().y;
            let at = rig.row(&format!("row {row}"));
            let _ = rig.h.click_with(at, Modifiers::NONE);
            {
                let __w606_frame_count: u64 = 3;
                let _ = rig.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = rig.h.tick();
                }
            };
            let after = viewport.offset_signal().peek().y;
            let what = if partly {
                "a Tree with its last 100 px shown"
            } else {
                "a Tree scrolled to its middle"
            };
            if sel.peek().anchor().copied() != Some(row) {
                failures.push(format!(
                    "{what}: the click on `row {row}` selected {:?}",
                    sel.peek().anchor()
                ));
            }
            if (after - before).abs() > 0.5 {
                failures.push(format!(
                    "{what}: a click on the fully visible `row {row}` moved the viewport {before} → {after}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-07b click]\n{}",
            failures.join("\n")
        );
    });
}

/// A root with `n` rows. Every `item()` and every `parent()` is counted, the
/// ones asked inside the runtime's geometry preparation apart.
struct Tall {
    n: u32,
    reads: Rc<Reads>,
    notifier: openapp_model::TreeNotifier,
}

#[derive(Default)]
struct Reads {
    items: std::cell::Cell<usize>,
    parents: std::cell::Cell<usize>,
    prepare_items: std::cell::Cell<usize>,
    prepare_parents: std::cell::Cell<usize>,
    predicates: std::cell::Cell<usize>,
}

/// The most one scroll tick of the viewport around a Tree asked (of five).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TickWork {
    prepare_items: usize,
    prepare_parents: usize,
    /// Item reads outside the geometry preparation (the paint's).
    paint_items: usize,
    /// `row_enabled` calls outside the geometry preparation.
    paint_predicates: usize,
}

fn in_preparation() -> bool {
    openapp_widget::geometry_discovery_probe::active_stage().is_some()
}

impl openapp_model::TreeNavigation for Tall {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, node: u32) -> openapp_model::TreeChildren<u32> {
        openapp_model::TreeChildren::dense(if node == 0 {
            (1..=self.n).collect()
        } else {
            Vec::new()
        })
    }
}

impl openapp_model::ModelPublisher for Tall {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for Tall {
    type Item = String;
    fn parent_untracked(&self, node: u32) -> Option<u32> {
        let reads = &self.reads;
        reads.parents.set(reads.parents.get() + 1);
        if in_preparation() {
            reads.prepare_parents.set(reads.prepare_parents.get() + 1);
        }
        (node != 0 && node <= self.n).then_some(0)
    }
    fn item_untracked(&self, node: u32) -> Option<String> {
        let reads = &self.reads;
        reads.items.set(reads.items.get() + 1);
        if in_preparation() {
            reads.prepare_items.set(reads.prepare_items.get() + 1);
        }
        (node <= self.n).then(|| format!("row {node}"))
    }
}

/// Per scroll tick of the viewport around a Tree of `n` rows in 200 px, the
/// most any of five ticks asked the model, split at the geometry preparation.
fn work_per_scroll_tick(n: u32) -> TickWork {
    use openapp_widget::geometry_discovery_probe::{capture, Mode};
    let reads = Rc::new(Reads::default());
    let viewport = openapp_widget::ScrollController::new();
    let v = viewport.clone();
    let sel: Signal<Selection<u32>> = Signal::new(Selection::new(SelectionMode::Single));
    let s = sel.clone();
    let r = Rc::clone(&reads);
    let app = WidgetApp::new_once(move || {
        let model = Tall {
            n,
            reads: Rc::clone(&r),
            notifier: openapp_model::TreeNotifier::new(),
        };
        let counted = Rc::clone(&r);
        WidgetApp::root(
            ScrollArea::new(
                Tree::new(model, openapp_widgets::TreeCell::display)
                    .row_height(ROW)
                    .row_enabled(move |label: &String| {
                        if !in_preparation() {
                            counted.predicates.set(counted.predicates.get() + 1);
                        }
                        label != "row 7"
                    })
                    .selection(s)
                    .expanded(Signal::new(HashSet::from([0u32]))),
            )
            .with_controller(v)
            .height(200.0),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    sel.update(|selection| selection.select_only(3));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let mut most = TickWork::default();
    for _ in 0..5 {
        let before = (
            reads.prepare_items.get(),
            reads.prepare_parents.get(),
            reads.items.get(),
            reads.predicates.get(),
        );
        viewport.scroll_by(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 2.0 * ROW),
        );
        let _ = capture(Mode::Allocations, || {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        });
        let prepare_items = reads.prepare_items.get() - before.0;
        let took = TickWork {
            prepare_items,
            prepare_parents: reads.prepare_parents.get() - before.1,
            paint_items: reads.items.get() - before.2 - prepare_items,
            paint_predicates: reads.predicates.get() - before.3,
        };
        most = TickWork {
            prepare_items: most.prepare_items.max(took.prepare_items),
            prepare_parents: most.prepare_parents.max(took.prepare_parents),
            paint_items: most.paint_items.max(took.paint_items),
            paint_predicates: most.paint_predicates.max(took.paint_predicates),
        };
    }
    assert!(
        viewport.offset_signal().peek().y > 0.0,
        "the viewport around the Tree did not scroll"
    );
    most
}

/// The price of the visible-rect page: a scroll of the viewport around a Tree
/// re-prepares it, and that preparation must not grow with the rows.
// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=perf-witness; mechanism=a scroll re-prepares the Tree for its visible part at a constant model cost, the same for 61 rows and for 10 000
#[test]
fn a_scroll_around_a_tree_re_prepares_it_at_a_cost_the_rows_do_not_grow() {
    on_main(|| {
        let small = work_per_scroll_tick(60);
        let large = work_per_scroll_tick(9_999);
        eprintln!("[w6-07b work] 61 rows: {small:?}; 10 000 rows: {large:?}");
        let mut failures = Vec::new();
        for (
            rows,
            TickWork {
                prepare_items: items,
                prepare_parents: parents,
                ..
            },
        ) in [(61, small), (10_000, large)]
        {
            // The selected row's eligibility (one item) and its membership
            // (one parent): the one-row selection's, never the rows'.
            if items > 1 || parents > 1 {
                failures.push(format!(
                    "{rows} rows: a scroll tick's preparation read {items} items and {parents} parents, want at most 1 and 1"
                ));
            }
        }
        if (small.prepare_items, small.prepare_parents)
            != (large.prepare_items, large.prepare_parents)
        {
            failures.push(format!("the preparation per scroll tick grows with the rows: {small:?} for 61, {large:?} for 10 000"));
        }
        assert!(
            failures.is_empty(),
            "[w6-07b work]\n{}",
            failures.join("\n")
        );
    });
}

/// The paint half: a scroll of the viewport around a Tree paints the rows it
/// shows. A row straddling the clip's edge is painted; a row wholly outside is
/// not, so its item is never fetched and its eligibility never asked.
// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=perf-witness; mechanism=the Tree's paint fetches items and asks eligibility only for the rows inside its prepared visible rect, the same for 61 rows and for 10 000
#[test]
fn a_scroll_around_a_tree_paints_only_the_rows_it_shows() {
    on_main(|| {
        let small = work_per_scroll_tick(60);
        let large = work_per_scroll_tick(9_999);
        // 200 px of 24 px rows: 9 rows, 10 when both edges cut one.
        let fit = (200.0 / ROW).ceil() as usize + 1;
        let mut failures = Vec::new();
        for (rows, work) in [(61, small), (10_000, large)] {
            if work.paint_items > fit || work.paint_predicates > fit {
                failures.push(format!(
                    "{rows} rows: a scroll tick's paint fetched {} items and asked {} eligibilities, want at most the {fit} rows in the 200 px viewport",
                    work.paint_items, work.paint_predicates
                ));
            }
        }
        if (small.paint_items, small.paint_predicates)
            != (large.paint_items, large.paint_predicates)
        {
            failures.push(format!("the paint per scroll tick grows with the rows: {small:?} for 61, {large:?} for 10 000"));
        }
        assert!(
            failures.is_empty(),
            "[w6-07b paint work]\n{}",
            failures.join("\n")
        );
    });
}

/// A chain root → c1 → c2 → … → c`depth`, each with `width` leaves, the chain
/// selected to its end: `depth + 1` columns.
fn deep_tree(depth: u32, leaves: u32) -> (MapTreeModel<u32, String>, u32) {
    let mut model = MapTreeModel::new(0u32, "root".to_owned());
    let mut next = 1u32;
    let mut parent = 0u32;
    let mut chain_end = 0u32;
    for level in 0..depth {
        let child = next;
        next += 1;
        model
            .insert_child(parent, child, format!("c{level}"))
            .unwrap();
        for leaf in 0..leaves {
            model
                .insert_child(parent, next, format!("leaf {level}.{leaf}"))
                .unwrap();
            next += 1;
        }
        parent = child;
        chain_end = child;
    }
    (model, chain_end)
}

fn bounds_of(h: &HeadlessHarness<WidgetApp>, label: &str) -> Option<Rect> {
    h.ax_hits()
        .into_iter()
        .find(|a| a.announced_label.as_deref() == Some(label))
        .and_then(|a| a.bounds)
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=ColumnView is a declared horizontal viewport, so the runtime's wheel scrolls its columns
#[test]
fn a_horizontal_wheel_over_a_column_view_scrolls_its_columns() {
    on_main(|| {
        let (model, end) = deep_tree(8, 2);
        let sel: Signal<Selection<u32>> = Signal::new(Selection::new(SelectionMode::Single));
        sel.update(|s| s.click(end));
        let s = sel.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                column_view(model, openapp_widgets::TreeCell::display)
                    .selection(s)
                    .width(500.0)
                    .height(300.0),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let before = bounds_of(&h, "c0").expect("the first column's `c0` row publishes its bounds");
        let _ = h.scroll_at(Point::new(250.0, 100.0), -120.0, 0.0);
        let _ = h.scroll_at(Point::new(250.0, 100.0), 120.0, 0.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after_right = bounds_of(&h, "c0");
        let _ = h.scroll_at(Point::new(250.0, 100.0), 400.0, 0.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = bounds_of(&h, "c0");
        let moved = |b: Option<Rect>| {
            b.map(|b| (b.origin.x - before.origin.x).abs() > 0.5)
                .unwrap_or(true)
        };
        assert!(
            moved(after) || moved(after_right),
            "[w6-07b] a horizontal wheel over a ColumnView of 9 columns in 500 px did not move its columns: \
             `c0` stays at x = {} (ColumnView is not a declared horizontal viewport)",
            before.origin.x
        );
    });
}

/// The ColumnView mounted under `root`, and its box.
fn column_view_box(h: &HeadlessHarness<WidgetApp>) -> (Rect, Size, Size, f32) {
    let rt = openapp_widgets_testkit::main_runtime(h);
    let root = rt.root().expect("mounted");
    let arena = rt.arena();
    let view = rt
        .find(
            openapp_platform::query::Query::of::<
                openapp_widgets::ColumnView<MapTreeModel<u32, String>>,
            >()
            .in_subtree(root),
        )
        .first()
        .and_then(|id| arena.get(*id))
        .and_then(|widget| {
            (widget as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::ColumnView<MapTreeModel<u32, String>>>()
        })
        .expect("the ColumnView is mounted");
    let controller = view.controller();
    let id = h
        .find(openapp_platform::query::Query::label("Columns"))
        .unique_ax()
        .and_then(|n| n.widget_id())
        .expect("the ColumnView publishes its name");
    // Column extent and scrollbar premises need the full mapped allocation, not
    // the visible-clipped bounds.
    let bounds = rt
        .native_allocation_for_test(id)
        .expect("full mapped allocation, not viewport-clipped visibility");
    (
        bounds,
        controller.viewport_size_signal().peek(),
        controller.content_size_signal().peek(),
        controller.offset_signal().peek().x,
    )
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=an UNSIZED ColumnView takes the width its parent offers (its preferred width is its columns'), so its declared horizontal viewport overflows and a horizontal wheel scrolls it; under an unbounded width it keeps its columns' width
#[test]
fn an_unsized_column_view_takes_its_parents_width_and_scrolls_the_rest() {
    on_main(|| {
        // Five 200 px columns (1000 px) in a 300 px parent, no explicit size.
        let build = || {
            let (model, end) = deep_tree(4, 3);
            column_view(model, openapp_widgets::TreeCell::display)
                .selection(Signal::new(Selection::single(end)))
                .accessibility_label("Columns")
        };
        let mut failures = Vec::new();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                openapp_widgets::container()
                    .width(300.0)
                    .height(200.0)
                    .body(build()),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let (bounds, viewport, content, _) = column_view_box(&h);
        if (bounds.size.width - 300.0).abs() > 0.5 {
            failures.push(format!(
                "in a 300 px parent the unsized ColumnView lays out {} px wide, want 300 (viewport {viewport:?}, content {content:?})",
                bounds.size.width
            ));
        }
        if content.width <= viewport.width + 0.5 {
            failures.push(format!(
                "its viewport reports content {} px in a {} px viewport: five columns must overflow it",
                content.width, viewport.width
            ));
        }
        let _ = h.scroll_at(Point::new(150.0, 100.0), -120.0, 0.0);
        let _ = h.scroll_at(Point::new(150.0, 100.0), 120.0, 0.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (_, _, _, offset) = column_view_box(&h);
        if offset.abs() < 0.5 {
            failures.push(
                "a horizontal wheel over it moved no column: its offset stays at 0".to_owned(),
            );
        }
        // Under an unbounded width (a horizontal ScrollArea) its preferred
        // width is its columns'.
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                ScrollArea::new(build())
                    .horizontal(true)
                    .width(300.0)
                    .height(200.0),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let (bounds, _, _, _) = column_view_box(&h);
        if (bounds.size.width - 1000.0).abs() > 0.5 {
            failures.push(format!(
                "under an unbounded width the ColumnView lays out {} px wide, want its five columns' 1000",
                bounds.size.width
            ));
        }
        assert!(
            failures.is_empty(),
            "[w6-07b measure]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=a ColumnView is exactly as tall as its rows, so its horizontal bar lies over its last row: while the bar shows (its appearance flash), a press on that row's lower half still selects the row — the bar is an Indicator, which takes no pointer
#[test]
fn a_press_under_a_shown_column_bar_selects_the_last_row() {
    on_main(|| {
        // Five 200 px columns in 300 px: the bar flashes at mount. Column 0
        // holds `c0` and three leaves; its last row is `leaf 0.2` (id 4).
        let sel: Signal<Selection<u32>> = Signal::new(Selection::new(SelectionMode::Single));
        let s = sel.clone();
        let app = WidgetApp::new_once(move || {
            let (model, end) = deep_tree(4, 3);
            s.update(|selection| selection.select_only(end));
            // A column parent: the ColumnView is as tall as its rows.
            WidgetApp::root(
                openapp_widgets::column().width(300.0).height(200.0).child(
                    column_view(model, openapp_widgets::TreeCell::display)
                        .selection(s.clone())
                        .accessibility_label("Columns"),
                ),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let row = bounds_of(&h, "leaf 0.2").expect("the last row of column 0 publishes its bounds");
        let (view, _, _, _) = column_view_box(&h);
        assert!(
            (view.origin.y + view.size.height - (row.origin.y + row.size.height)).abs() < 0.5,
            "precondition: the ColumnView ends with its last row ({view:?}, row {row:?})"
        );
        let press = Point::new(
            row.origin.x + row.size.width * 0.5,
            row.origin.y + row.size.height - 4.0,
        );
        let _ = h.click_with(press, Modifiers::NONE);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            sel.peek().anchor().copied(),
            Some(4),
            "[w6-07b bar] a press at y {} on the lower half of the last row ({}..{}), while the column bar shows, \
             did not select the row — the bar took it",
            press.y,
            row.origin.y,
            row.origin.y + row.size.height
        );
    });
}

/// The physical pixels of the band along the bottom edge of `r` (the
/// horizontal Indicator's strip: 2 px inset + 3 px thumb, plus a margin).
fn bottom_band(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> Vec<u8> {
    let (w, _) = h.physical_size();
    let fb = h.framebuffer_rgba();
    let scale = w as f32 / WIN.width;
    let mut out = Vec::new();
    let (x0, x1) = (
        (r.origin.x * scale) as u32,
        ((r.origin.x + r.size.width) * scale) as u32,
    );
    let (y0, y1) = (
        ((r.origin.y + r.size.height - 7.0) * scale) as u32,
        ((r.origin.y + r.size.height) * scale) as u32,
    );
    for y in y0..y1 {
        for x in x0..x1 {
            let o = ((y * w + x) * 4) as usize;
            out.extend_from_slice(&fb[o..o + 4]);
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=the Indicator kind covers the horizontal axis: a ColumnView's thin bar shows at its appearance and while it scrolls, at the bottom edge (its pass-through is the neighbouring leg's)
#[test]
fn a_column_views_indicator_shows_at_appearance_and_while_it_scrolls() {
    on_main(|| {
        let app = WidgetApp::new_once(move || {
            let (model, end) = deep_tree(4, 3);
            WidgetApp::root(
                openapp_widgets::column().width(300.0).height(200.0).child(
                    column_view(model, openapp_widgets::TreeCell::display)
                        .selection(Signal::new(Selection::single(end)))
                        .accessibility_label("Columns"),
                ),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let (view, _, _, _) = column_view_box(&h);
        let hide = |h: &mut HeadlessHarness<WidgetApp>| {
            let _ = h.advance(std::time::Duration::from_secs(3));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let mut failures = Vec::new();
        let at_mount = bottom_band(&mut h, view);
        hide(&mut h);
        let hidden = bottom_band(&mut h, view);
        if at_mount == hidden {
            failures.push("at its appearance no bar shows along the bottom edge".to_owned());
        }
        let (_, _, _, rest) = column_view_box(&h);
        let _ = h.scroll_at(Point::new(150.0, 40.0), 120.0, 0.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (_, _, _, scrolled) = column_view_box(&h);
        assert!(
            (scrolled - rest).abs() > 0.5,
            "precondition: a horizontal wheel scrolls the columns ({rest} → {scrolled})"
        );
        // The same offset, shown and then hidden: only the bar differs.
        let shown = bottom_band(&mut h, view);
        hide(&mut h);
        if shown == bottom_band(&mut h, view) {
            failures.push(format!(
                "while it scrolls (offset {scrolled}) no bar shows along the bottom edge"
            ));
        }
        // It takes no pointer: `a_press_under_a_shown_column_bar_selects_the_last_row`.
        assert!(
            failures.is_empty(),
            "[w6-07b indicator]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=a vertical wheel over a column scrolls that column (allowed-red: card w6-05b — each column becomes a child node with its own vertical viewport)
#[test]
fn a_wheel_over_a_column_scrolls_that_column() {
    on_main(|| {
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                column_view(long_tree(60), openapp_widgets::TreeCell::display)
                    .width(500.0)
                    .height(200.0),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let before = bounds_of(&h, "row 1").expect("the first row publishes its bounds");
        let _ = h.scroll_at(Point::new(60.0, 100.0), 0.0, -120.0);
        let _ = h.scroll_at(Point::new(60.0, 100.0), 0.0, 120.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let a = bounds_of(&h, "row 1");
        let _ = h.scroll_at(Point::new(60.0, 100.0), 0.0, 120.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let b = bounds_of(&h, "row 1");
        let moved = |r: Option<Rect>| {
            r.map(|r| (r.origin.y - before.origin.y).abs() > 0.5)
                .unwrap_or(true)
        };
        assert!(
            moved(a) || moved(b),
            "[w6-07b] a vertical wheel over a column of 60 rows in 200 px did not move it: the column's vertical \
             offset stays at 0 (`row 1` at y = {})",
            before.origin.y
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=ColumnView publishes its role and its name
#[test]
fn a_column_view_publishes_its_role_and_name() {
    on_main(|| {
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                column_view(letters_tree(), openapp_widgets::TreeCell::display)
                    .accessibility_label("Files")
                    .width(500.0)
                    .height(200.0),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let found = h.ax_hits().into_iter().any(|a| {
            a.node.role == openapp_a11y::AxRole::Tree
                && a.announced_label.as_deref() == Some("Files")
        });
        assert!(found, "[w6-07b] no accessible node with the role Tree announces the ColumnView's name \"Files\"");
    });
}

// ── SheetView: the same verbs, per cell ────────────────────────────────────

const SHEET_CELL_W: f32 = 80.0;
const SHEET_CELL_H: f32 = 20.0;
const SHEET_COL_HEADER_H: f32 = 22.0;
const SHEET_ROW_HEADER_W: f32 = 44.0;

fn sheet_cell(row: usize, col: usize) -> Point {
    Point::new(
        SHEET_ROW_HEADER_W + col as f32 * SHEET_CELL_W + SHEET_CELL_W * 0.5,
        SHEET_COL_HEADER_H + row as f32 * SHEET_CELL_H + SHEET_CELL_H * 0.5,
    )
}

/// The mounted sheet's selection: its active cell and whether it holds `cells`.
fn sheet_state(
    h: &HeadlessHarness<WidgetApp>,
    cells: &[(usize, usize)],
) -> ((usize, usize), Vec<bool>) {
    let rt = openapp_widgets_testkit::main_runtime(h);
    let root = rt.root().expect("mounted");
    let arena = rt.arena();
    let sheet = rt
        .find(openapp_platform::query::Query::of::<openapp_widgets::SheetView>().in_subtree(root))
        .first()
        .and_then(|id| arena.get(*id))
        .and_then(|widget| {
            (widget as &dyn std::any::Any).downcast_ref::<openapp_widgets::SheetView>()
        })
        .expect("the SheetView is mounted");
    let sel = sheet.selection_signal().peek();
    let active = sel.active();
    let held = cells
        .iter()
        .map(|&(row, col)| sel.contains(openapp_model::CellAddr::new(row as u32, col as u32)))
        .collect();
    ((active.row as usize, active.col as usize), held)
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural-matrix; mechanism=SheetView takes the row collections' verbs per cell — selection_mode and cell_enabled (a disabled cell skipped by pointer and keyboard)
#[test]
fn a_sheet_view_takes_the_same_verbs_per_cell() {
    on_main(|| {
        let shift = Modifiers::NONE.with_shift(true);
        let accelerator = Modifiers::NONE.with_cmd(true).with_accelerator(true);
        let mut failures = Vec::new();
        for mode in MODES {
            let app = WidgetApp::new_once(move || {
                let model = openapp_model::SparseGridModel::new();
                for r in 0..6u32 {
                    for c in 0..4u32 {
                        model.set_cell(
                            openapp_model::CellAddr::new(r, c),
                            openapp_model::CellContent::Value(openapp_model::CellValue::Int(
                                (r * 10 + c) as i64,
                            )),
                        );
                    }
                }
                WidgetApp::root(
                    openapp_widgets::SheetView::new(model)
                        .cell_enabled(|cell: &openapp_widgets::CellRef<'_>| {
                            cell.addr() != openapp_model::CellAddr::new(1, 1)
                        })
                        .selection_mode(mode),
                )
            });
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 460.0,
                    height: 260.0,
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
            let (start, _) = sheet_state(&h, &[]);
            let _ = h.click_with(sheet_cell(0, 0), Modifiers::NONE);
            let _ = h.click_with(sheet_cell(0, 2), shift);
            let _ = h.click_with(sheet_cell(2, 2), accelerator);
            let _ = h.click_with(sheet_cell(1, 1), Modifiers::NONE); // disabled: no press
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let probe = [(0, 0), (0, 1), (0, 2), (2, 2), (1, 1)];
            let (active, held) = sheet_state(&h, &probe);
            let (want_active, want_held) = match mode {
                SelectionMode::Multiple | SelectionMode::MultipleWithModifier => {
                    ((2, 2), vec![true, true, true, true, false])
                }
                SelectionMode::Single => ((2, 2), vec![false, false, false, true, false]),
                SelectionMode::None => (start, vec![start == (0, 0), false, false, false, false]),
                // `#[non_exhaustive]` (P1): `MODES` lists only the four documented modes.
                other => unreachable!("MODES lists only the four documented modes, not {other:?}"),
            };
            if active != want_active || held != want_held {
                failures.push(format!(
                    "SheetView {mode:?}: after click (0,0), shift (0,2), accelerator (2,2), click on the disabled (1,1): \
                     active {active:?} holding {held:?} of {probe:?}; want active {want_active:?} holding {want_held:?}"
                ));
            }
            // The keyboard steps over the disabled cell: (0,1) ArrowDown → (2,1).
            if mode != SelectionMode::None {
                let _ = h.click_with(sheet_cell(0, 1), Modifiers::NONE);
                let _ = h.press_key(Key::ArrowDown);
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let (active, _) = sheet_state(&h, &[]);
                if active != (2, 1) {
                    failures.push(format!(
                        "SheetView {mode:?}: ArrowDown from (0,1) lands on {active:?}, want (2,1) — (1,1) is disabled"
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-07b sheet]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=behavioural; mechanism=ColumnView implements the shared Accessible builder (accessibility_hidden reaches its declaration)
#[test]
fn a_column_view_takes_the_shared_accessibility_builder() {
    use openapp_widget::Accessible;
    on_main(|| {
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                column_view(letters_tree(), openapp_widgets::TreeCell::display)
                    .accessibility_label("Files")
                    .accessibility_hidden()
                    .width(500.0)
                    .height(200.0),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let found = h
            .ax_hits()
            .into_iter()
            .any(|a| a.announced_label.as_deref() == Some("Files"));
        assert!(
            !found,
            "[w6-07b] `accessibility_hidden()` on a ColumnView still publishes its node \"Files\""
        );
    });
}

#[test]
fn view_configuration_preserves_shared_selection_and_its_application_owned_mode() {
    on_main(|| {
        let mut initial = Selection::new(SelectionMode::Multiple);
        initial.click("a".to_owned());
        initial.click("b".to_owned());
        let selection = Signal::new(initial);
        let list = list_view(
            VecModel::from(vec!["a".to_owned(), "b".to_owned()]),
            |s: &String, _| text(s.clone()),
        )
        .row_enabled(|_| true)
        .selection(selection.clone(), |s| s.clone());
        let table = table_view(Letters::new())
            .selection(selection.clone(), |row| row.cell(Col::Name).unwrap())
            .row_enabled(|_| true);
        assert_eq!(
            list.selection_signal().peek().mode(),
            SelectionMode::Multiple
        );
        assert_eq!(
            table.selection_signal().peek().mode(),
            SelectionMode::Multiple
        );
        assert_eq!(selection.peek().iter().collect::<Vec<_>>(), vec!["a", "b"]);

        let mut initial = Selection::new(SelectionMode::Multiple);
        initial.click(1u32);
        initial.click(2u32);
        let selection = Signal::new(initial);
        let first = Tree::new(letters_tree(), openapp_widgets::TreeCell::display)
            .row_enabled(|_| true)
            .selection(selection.clone());
        let second = Tree::new(letters_tree(), openapp_widgets::TreeCell::display)
            .selection(selection.clone())
            .row_enabled(|_| true);
        assert_eq!(
            first.selection_signal().peek().mode(),
            SelectionMode::Multiple
        );
        assert_eq!(
            second.selection_signal().peek().iter().collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(selection.peek().iter().collect::<Vec<_>>(), vec![1, 2]);
    });
}
