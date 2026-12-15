//! **One tree model backs a Tree and a ColumnView** (card `w6-07a`).
//!
//! `openapp_model::TreeModel` is the one contract of both tree views. One model
//! VALUE — the stock `MapTreeModel` or a hand-written model on its one
//! publisher (`TreeNotifier`) — backs a Tree and a ColumnView in the same
//! window, and a change reaches both views AND the model's subscribers. Rows
//! come from `item()` through the view's cell (`TreeCell`): a Tree paint asks
//! for exactly one item per painted row, and a node whose item is not loaded
//! yet paints a placeholder row that takes no selection.
//!
//! Before w6-07a a Tree needed its own `BasicTreeModel` + `BasicTreeNodeView`
//! implementation: the stock model could not back it at all.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_model::ModelChannels;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_model::{
    MapTreeModel, NodeIdAny, Selection, TreeChange, TreeChildren, TreeModel, TreeNavigation,
    TreeNotifier,
};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::Key;
use openapp_signals::Signal;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{column_view, row, ColumnView, Tree, TreeCell};

use openapp_widgets_testkit::{main_runtime, on_main, paint_into_mock};

const WIN: Size = Size {
    width: 640.0,
    height: 320.0,
};
const ROW: f32 = 24.0;

/// The accessible row names a mounted tree view publishes — the same text it
/// paints (the cell label).
fn names(widget: &dyn Widget) -> Vec<String> {
    widget
        .accessibility_items()
        .map(|c| c.items.into_iter().filter_map(|i| i.node.name).collect())
        .unwrap_or_default()
}

/// Mount `model` twice — as a Tree (root expanded) and as a ColumnView — side
/// by side in ONE window, and read back what each shows.
struct TwoViews<M: TreeModel<NodeId = u32> + Clone + 'static> {
    h: HeadlessHarness<WidgetApp>,
    _m: std::marker::PhantomData<M>,
}

impl<M> TwoViews<M>
where
    M: TreeModel<NodeId = u32> + Clone + 'static,
    M::Item: std::fmt::Display,
{
    fn mount(model: &M) -> Self {
        let (for_tree, for_columns) = (model.clone(), model.clone());
        let app = WidgetApp::new_once(move || {
            let tree = Tree::new(for_tree, openapp_widgets::TreeCell::display)
                .row_height(ROW)
                .width(200.0)
                .height(300.0);
            tree.expand(0);
            WidgetApp::root(
                row().child(tree).child(
                    column_view(for_columns, openapp_widgets::TreeCell::display)
                        .width(400.0)
                        .height(300.0),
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
        let _ = h.tick();
        Self {
            h,
            _m: std::marker::PhantomData,
        }
    }

    /// `(the Tree's rows, the ColumnView's rows)` after one more frame.
    fn shown(&mut self) -> (Vec<String>, Vec<String>) {
        let _ = self.h.tick();
        let rt = main_runtime(&self.h);
        let root = rt.root().expect("mounted");
        let arena = rt.arena();
        let tree = rt
            .find(openapp_platform::query::Query::of::<Tree<M>>().in_subtree(root))
            .first()
            .and_then(|id| arena.get(*id))
            .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<Tree<M>>())
            .expect("the Tree is mounted");
        let columns =
            rt.find(openapp_platform::query::Query::of::<ColumnView<M>>().in_subtree(root))[0];
        let descendants = rt.descendants(columns);
        let column_names = self
            .h
            .ax_hits()
            .into_iter()
            .filter_map(|hit| match hit.target {
                openapp_platform::AxTarget::Item { owner, .. } if descendants.contains(&owner) => {
                    hit.announced_label
                }
                _ => None,
            })
            .collect();
        // U4-9: rows are published by their real column child, not the parent.
        (names(tree), column_names)
    }
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=behavioural; mechanism=one TreeModel value backs a Tree and a ColumnView in one window; a change reaches both
#[test]
fn one_map_tree_model_backs_a_tree_and_a_column_view() {
    on_main(|| {
        let mut model = MapTreeModel::<u32, String>::new(0, "root".into());
        model.insert_child(0, 1, "a".into()).unwrap();
        model.insert_child(0, 2, "b".into()).unwrap();
        let mut views = TwoViews::mount(&model);
        let mut failures = Vec::new();
        let (tree, columns) = views.shown();
        if tree != ["root", "a", "b"] || columns != ["a", "b"] {
            failures.push(format!(
                "mounted: the Tree shows {tree:?}, the ColumnView {columns:?}"
            ));
        }
        model.insert_child(0, 3, "c".into()).unwrap();
        let (tree, columns) = views.shown();
        if tree != ["root", "a", "b", "c"] || columns != ["a", "b", "c"] {
            failures.push(format!("after an insert through a clone: the Tree shows {tree:?}, the ColumnView {columns:?}"));
        }
        assert!(failures.is_empty(), "[w6-07a (a)]\n{}", failures.join("\n"));
    });
}

/// A hand-written model on the one publisher: a root (0) and its rows 1..
#[derive(Clone)]
struct Songs {
    titles: Rc<RefCell<Vec<&'static str>>>,
    notifier: Rc<TreeNotifier>,
}

impl Songs {
    fn new(titles: &[&'static str]) -> Self {
        Self {
            titles: Rc::new(RefCell::new(titles.to_vec())),
            notifier: Rc::new(TreeNotifier::new()),
        }
    }

    fn push(&self, title: &'static str) {
        let start = {
            let mut titles = self.titles.borrow_mut();
            titles.push(title);
            titles.len() - 1
        };
        self.notifier.notify(&TreeChange::Inserted {
            parent: NodeIdAny::new(0u32),
            start,
            len: 1,
        });
    }
}

impl TreeNavigation for Songs {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, node: u32) -> TreeChildren<u32> {
        let rows = if node == 0 {
            (1..=self.titles.borrow().len() as u32).collect()
        } else {
            Vec::new()
        };
        TreeChildren::dense(rows)
    }
}

impl openapp_model::ModelPublisher for Songs {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        (*self.notifier).clone()
    }
}

impl TreeModel for Songs {
    type Item = String;
    fn parent_untracked(&self, node: u32) -> Option<u32> {
        (node != 0 && node as usize <= self.titles.borrow().len()).then_some(0)
    }
    fn item_untracked(&self, node: u32) -> Option<String> {
        if node == 0 {
            return Some("songs".into());
        }
        self.titles
            .borrow()
            .get(node as usize - 1)
            .map(|t| t.to_string())
    }
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=behavioural; mechanism=a custom model publishing through its one notifier reaches both views and its subscribers
#[test]
fn one_custom_model_backs_a_tree_and_a_column_view() {
    on_main(|| {
        let model = Songs::new(&["intro", "verse"]);
        let deltas = Rc::new(Cell::new(0));
        let sink = Rc::clone(&deltas);
        let _sub = model.subscribe(move |_| sink.set(sink.get() + 1));
        let mut views = TwoViews::mount(&model);
        let mut failures = Vec::new();
        let (tree, columns) = views.shown();
        if tree != ["songs", "intro", "verse"] || columns != ["intro", "verse"] {
            failures.push(format!(
                "mounted: the Tree shows {tree:?}, the ColumnView {columns:?}"
            ));
        }
        model.push("chorus");
        let (tree, columns) = views.shown();
        if tree != ["songs", "intro", "verse", "chorus"] || columns != ["intro", "verse", "chorus"]
        {
            failures.push(format!(
                "after a push: the Tree shows {tree:?}, the ColumnView {columns:?}"
            ));
        }
        if deltas.get() != 1 {
            failures.push(format!(
                "the subscriber saw {} deltas for one push, want 1",
                deltas.get()
            ));
        }
        assert!(
            failures.is_empty(),
            "[w6-07a custom]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=behavioural; mechanism=a ColumnView row's accessible name is its cell label, the text it paints
#[test]
fn a_column_view_row_is_named_by_its_cell() {
    on_main(|| {
        let mut model = MapTreeModel::<u32, String>::new(0, "root".into());
        model.insert_child(0, 1, "a".into()).unwrap();
        let view = column_view(model, |item: &String| TreeCell::new(format!("» {item}")));
        let view = openapp_widgets_testkit::column_fixture::MountedColumns::new(view);
        let _ = view.paint(Rect::new(0.0, 0.0, 400.0, 300.0));
        assert_eq!(
            view.item_names(),
            ["» a"],
            "[w6-07a] the row announces another text than its cell paints"
        );
    });
}

/// A root with `n` rows; every `item()` read is counted.
struct Counted {
    n: u32,
    reads: Rc<Cell<usize>>,
    notifier: TreeNotifier,
}

impl TreeNavigation for Counted {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, node: u32) -> TreeChildren<u32> {
        TreeChildren::dense(if node == 0 {
            (1..=self.n).collect()
        } else {
            Vec::new()
        })
    }
}

impl openapp_model::ModelPublisher for Counted {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl TreeModel for Counted {
    type Item = String;
    fn parent_untracked(&self, node: u32) -> Option<u32> {
        (node != 0 && node <= self.n).then_some(0)
    }
    fn item_untracked(&self, node: u32) -> Option<String> {
        self.reads.set(self.reads.get() + 1);
        (node <= self.n).then(|| format!("row {node}"))
    }
}

/// The perf witness pins WORK (the w5-59 idiom): a Tree paint of N visible rows
/// asks the model for N items — one owned item per painted row — not more.
// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=perf-witness; mechanism=one item fetch per painted visible row per paint
#[test]
fn a_tree_paint_fetches_one_item_per_visible_row() {
    on_main(|| {
        const N: u32 = 40;
        let reads = Rc::new(Cell::new(0));
        let tree = Tree::new(
            Counted {
                n: N,
                reads: Rc::clone(&reads),
                notifier: TreeNotifier::new(),
            },
            openapp_widgets::TreeCell::display,
        )
        .row_height(ROW);
        tree.expand(0);
        let visible = N as usize + 1;
        let bounds = Rect::new(0.0, 0.0, 300.0, ROW * (visible as f32 + 2.0));
        let mut failures = Vec::new();
        for frame in 0..2 {
            let before = reads.get();
            let _ = paint_into_mock(&tree, bounds);
            let asked = reads.get() - before;
            if asked != visible {
                failures.push(format!(
                    "paint {frame}: {asked} item reads for {visible} visible rows, want {visible}"
                ));
            }
        }
        // A viewport that shows only 10 rows asks for 10 items.
        let before = reads.get();
        let _ = paint_into_mock(&tree, Rect::new(0.0, 0.0, 300.0, ROW * 10.0));
        if reads.get() - before != 10 {
            failures.push(format!(
                "a 10-row viewport read {} items, want 10",
                reads.get() - before
            ));
        }
        assert!(
            failures.is_empty(),
            "[w6-07a work]\n{}",
            failures.join("\n")
        );
    });
}

/// Root 0 → [1, 2, 3]; 2 is expandable (child 4) but its item is NOT LOADED.
struct Unloaded {
    notifier: TreeNotifier,
}

impl TreeNavigation for Unloaded {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, node: u32) -> TreeChildren<u32> {
        TreeChildren::dense(match node {
            0 => vec![1, 2, 3],
            2 => vec![4],
            _ => Vec::new(),
        })
    }
}

impl openapp_model::ModelPublisher for Unloaded {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl TreeModel for Unloaded {
    type Item = String;
    fn parent_untracked(&self, node: u32) -> Option<u32> {
        match node {
            1..=3 => Some(0),
            4 => Some(2),
            _ => None,
        }
    }
    fn item_untracked(&self, node: u32) -> Option<String> {
        (node != 2 && node <= 4).then(|| format!("row {node}"))
    }
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=behavioural; mechanism=an unloaded item is a placeholder row — painted without a label, not enabled for click / keyboard / AX / its disclosure
#[test]
fn an_unloaded_row_paints_a_placeholder_and_is_not_selectable() {
    on_main(|| {
        let selection: Signal<Selection<u32>> = Signal::new(Selection::default());
        let expanded = Signal::new(std::collections::HashSet::from([0u32]));
        let (sel, exp) = (selection.clone(), expanded.clone());
        let app = WidgetApp::new_once(move || {
            let tree = Tree::new(
                Unloaded {
                    notifier: TreeNotifier::new(),
                },
                openapp_widgets::TreeCell::display,
            )
            .row_height(ROW)
            .height(300.0)
            .selection(sel)
            .expanded(exp);
            WidgetApp::root(tree)
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = h.tick();
        let mut failures = Vec::new();
        let row_y = |row: usize| row as f32 * ROW + ROW * 0.5;
        let tap = |h: &mut HeadlessHarness<WidgetApp>, at: Point| {
            let _ = h.mouse_down(at);
            let _ = h.mouse_up(at);
        };

        // Paint: four rows, three labels — the placeholder paints no label.
        {
            let rt = main_runtime(&h);
            let root = rt.root().expect("mounted");
            let arena = rt.arena();
            let tree = rt
                .find(openapp_platform::query::Query::of::<Tree<Unloaded>>().in_subtree(root))
                .first()
                .and_then(|id| arena.get(*id))
                .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<Tree<Unloaded>>())
                .expect("mounted");
            let mock = paint_into_mock(tree, Rect::new(0.0, 0.0, 300.0, 300.0));
            let labels = mock.paragraph_calls().count();
            if labels != 3 {
                failures.push(format!(
                    "four visible rows painted {labels} labels, want 3 (the placeholder has none)"
                ));
            }
            let items = tree
                .accessibility_items()
                .map(|c| c.items)
                .unwrap_or_default();
            match items.get(2) {
                Some(item) if item.node.name.is_none() && item.node.state.disabled => {}
                Some(item) => failures.push(format!(
                    "the placeholder row publishes name {:?}, disabled {}; want no name, disabled",
                    item.node.name, item.node.state.disabled
                )),
                None => failures.push("the placeholder row is not published".into()),
            }
        }
        // A click on the placeholder's label area takes no selection.
        tap(&mut h, Point::new(150.0, row_y(2)));
        if !selection.peek().is_empty() {
            failures.push(format!(
                "a click on the placeholder selected {:?}",
                selection.peek().first()
            ));
        }
        // A click on its disclosure does not expand it.
        tap(&mut h, Point::new(20.0, row_y(2)));
        if expanded.peek().contains(&2) {
            failures.push("a click on the placeholder's disclosure expanded it".into());
        }
        // The keyboard skips it: row 1 selected, ArrowDown lands on row 3.
        tap(&mut h, Point::new(150.0, row_y(1)));
        let _ = h.press_key(Key::ArrowDown);
        if selection.peek().first().copied() != Some(3) {
            failures.push(format!(
                "ArrowDown from row 1 selected {:?}, want 3 (skipping the placeholder)",
                selection.peek().first()
            ));
        }
        assert!(
            failures.is_empty(),
            "[w6-07a placeholder]\n{}",
            failures.join("\n")
        );
    });
}
