//! Ordinary hierarchical reads must establish their own reactive dependencies.
use openapp_model::{MapTreeModel, TreeModel};
use openapp_signals::{derived, SignalRuntime};
use openapp_widgets_testkit::on_main;

#[test]
fn shared_tree_model_reads_follow_committed_mutations() {
    on_main(|| {
        let mut model = MapTreeModel::new(0u64, String::from("root"));
        model.insert_child(0, 1, String::from("one")).unwrap();
        let reader = model.clone();
        let observed = derived(move || (reader.child_count(0), reader.item(1), reader.parent(1)));
        assert_eq!(observed.get(), (1, Some("one".into()), Some(0)));
        model.set_item(1, "updated".into()).unwrap();
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), (1, Some("updated".into()), Some(0)));
        model.insert_child(0, 2, "branch".into()).unwrap();
        model.insert_child(2, 1, "moved".into()).unwrap();
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), (1, Some("moved".into()), Some(2)));
        model.remove_subtree(2).unwrap();
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), (0, None, None));
    });
}

#[test]
fn surviving_tree_reader_updates_after_another_reader_is_dropped() {
    on_main(|| {
        let mut model = MapTreeModel::new(0u64, String::from("root"));
        let a = model.clone();
        let b = model.clone();
        let first = derived(move || a.child_count(a.root()));
        let second = derived(move || b.is_expandable(b.root()));
        assert_eq!(first.get(), 0);
        assert!(!second.get());
        drop(first);
        model.insert_child(0, 1, "one".into()).unwrap();
        SignalRuntime::settle_derived();
        assert!(second.get());
    });
}

use openapp_geo::Size;
use openapp_model::MovableTreeModel;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_widget::Runtime;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone)]
struct Row(&'static str);
impl Row {
    fn label(&self) -> &str {
        self.0
    }
    fn is_expandable(&self) -> bool {
        self.0 == "root"
    }
}

impl std::fmt::Display for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}
#[derive(Clone)]
struct SharedBasic {
    /// Shared by the clones (the publisher a `ModelReactivity` handle was).
    notifier: std::rc::Rc<openapp_model::TreeNotifier>,
    children: Rc<RefCell<Vec<u32>>>,
    rows: [Row; 3],
}
impl SharedBasic {
    fn new() -> Self {
        Self {
            notifier: Default::default(),
            children: Rc::new(RefCell::new(vec![1, 2])),
            rows: [Row("root"), Row("one"), Row("two")],
        }
    }
}
impl openapp_model::TreeNavigation for SharedBasic {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(if id == 0 {
            self.children.borrow().clone()
        } else {
            vec![]
        })
    }
}

impl openapp_model::ModelPublisher for SharedBasic {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        (*self.notifier).clone()
    }
}

impl openapp_model::TreeModel for SharedBasic {
    type Item = Row;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<Row> {
        if !{ id < 3 } {
            return None;
        }
        let node: &Row = { &self.rows[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        if !{ id < 3 } {
            return false;
        }
        let node: &Row = { &self.rows[id as usize] };
        node.is_expandable()
    }
}

impl openapp_model::MovableTreeModel for SharedBasic {
    fn move_node(
        &mut self,
        src: u32,
        dest: u32,
        pos: usize,
    ) -> Result<(), openapp_model::MoveRefused> {
        if src == 0 {
            return Err(openapp_model::MoveRefused::Root);
        }
        if self.item_untracked(src).is_none() {
            return Err(openapp_model::MoveRefused::UnknownNode);
        }
        if dest != 0 {
            // The flat model's only parent is the root.
            return Err(openapp_model::MoveRefused::UnknownParent);
        }
        let mut children = self.children.borrow_mut();
        let before = children.clone();
        children.retain(|id| *id != src);
        let pos = pos.min(children.len());
        children.insert(pos, src);
        let changed = *children != before;
        drop(children);
        if changed {
            self.notifier.notify(&openapp_model::TreeChange::Reset);
        }
        Ok(())
    }
}

#[test]
fn basic_model_publication_tracks_shared_reads_and_keeps_noops_quiet() {
    on_main(|| {
        let mut model = SharedBasic::new();
        let reader = model.clone();
        let calls = Rc::new(std::cell::Cell::new(0));
        let count = calls.clone();
        let observed = derived(move || {
            count.set(count.get() + 1);
            reader.children(reader.root())
        });
        assert_eq!(observed.get(), vec![1, 2]);
        let initial = calls.get();
        // A same-slot move is Ok; an unknown node names its rule.
        assert_eq!(model.move_node(1, 0, 0), Ok(()));
        assert_eq!(
            model.move_node(99, 0, 0),
            Err(openapp_model::MoveRefused::UnknownNode)
        );
        SignalRuntime::settle_derived();
        assert_eq!(calls.get(), initial);
        model.move_node(2, 0, 0).unwrap();
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), vec![2, 1]);
    });
}

#[test]
fn mounted_tree_and_column_view_repaint_after_external_model_change_without_input() {
    on_main(|| {
        let size = Size {
            width: 400.0,
            height: 250.0,
        };
        for basic in [false, true] {
            let mut runtime = Runtime::new(WindowId::MAIN);
            let mut map = MapTreeModel::new(0u64, String::from("root"));
            map.insert_child(0, 1, "one".into()).unwrap();
            let mut model = SharedBasic::new();
            let widget: Box<dyn openapp_widget::Widget> =
                runtime.scope_run(|| -> Box<dyn openapp_widget::Widget> {
                    if basic {
                        let tree = openapp_widgets::Tree::new(
                            model.clone(),
                            openapp_widgets::TreeCell::display,
                        );
                        tree.expand(0);
                        Box::new(tree)
                    } else {
                        Box::new(openapp_widgets::column_view(
                            map.clone(),
                            openapp_widgets::TreeCell::display,
                        ))
                    }
                });
            let (root, _) = runtime.insert_dyn_scoped(widget);
            runtime.set_root(root);
            let mut first = MockPainter::new();
            runtime.tick(&[], size, &mut first);
            assert!(first.calls.iter().any(|c| c.paragraph_origin().is_some()));
            let mut idle = MockPainter::new();
            runtime.tick(&[], size, &mut idle);
            assert!(
                !idle.calls.iter().any(|c| c.paragraph_origin().is_some()),
                "premise: steady idle does not paint"
            );
            if basic {
                model.move_node(2, 0, 0).unwrap();
            } else {
                map.set_item(1, "updated".into()).unwrap();
            }
            let mut next = MockPainter::new();
            runtime.tick(&[], size, &mut next);
            assert!(
                next.calls.iter().any(|c| c.paragraph_origin().is_some()),
                "{basic}: model publication must reach painted damage without an input event"
            );
        }
    });
}

#[test]
fn explicit_untracked_reads_do_not_subscribe_but_public_reads_do() {
    on_main(|| {
        let mut model = MapTreeModel::new(0u64, String::from("root"));
        let raw = model.clone();
        let public = model.clone();
        let untracked = derived(move || raw.child_count_untracked(0));
        let tracked = derived(move || public.child_count(0));
        assert_eq!(untracked.get(), 0);
        assert_eq!(tracked.get(), 0);
        model.insert_child(0, 1, "one".into()).unwrap();
        SignalRuntime::settle_derived();
        assert_eq!(untracked.get(), 0);
        assert_eq!(tracked.get(), 1);
    });
}

#[derive(Clone)]
struct LazyTree(MapTreeModel<u64, String>);
impl openapp_model::TreeNavigation for LazyTree {
    type NodeId = u64;
    fn root_untracked(&self) -> u64 {
        0
    }
    fn child_count_untracked(&self, id: u64) -> usize {
        if id == 0 {
            2
        } else {
            0
        }
    }
    fn child_untracked(&self, id: u64, index: usize) -> Option<u64> {
        let key = index as u64 + 1;
        (id == 0 && index < 2 && self.0.item_untracked(key).is_some()).then_some(key)
    }
    fn child_slots_untracked(
        &self,
        node: Self::NodeId,
    ) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::sparse(
            (0..self.child_count_untracked(node))
                .map(|index| self.child_untracked(node, index))
                .collect(),
        )
    }
}

impl openapp_model::ModelPublisher for LazyTree {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.0.notifier()
    }
}

impl TreeModel for LazyTree {
    type Item = String;

    fn parent_untracked(&self, id: u64) -> Option<u64> {
        self.0.parent_untracked(id)
    }
    fn item_untracked(&self, id: u64) -> Option<String> {
        self.0.item_untracked(id)
    }
    fn is_expandable_untracked(&self, id: u64) -> bool {
        id == 0 || id == 2
    }
}

#[test]
fn lazy_hole_completion_publishes_without_changing_navigation_contract() {
    on_main(|| {
        let mut model = LazyTree(MapTreeModel::new(0, "root".into()));
        model.0.insert_child(0, 2, "loaded second".into()).unwrap();
        let reader = model.clone();
        let observed = derived(move || {
            (
                reader.child_count(0),
                reader.child(0, 0),
                reader.child(0, 1),
                reader.item(1),
                reader.is_expandable(2),
            )
        });
        assert_eq!(observed.get(), (2, None, Some(2), None, true));
        model
            .0
            .insert_child(0, 1, "completed first".into())
            .unwrap();
        SignalRuntime::settle_derived();
        assert_eq!(
            observed.get(),
            (2, Some(1), Some(2), Some("completed first".into()), true)
        );
    });
}

#[test]
fn shared_model_survives_first_observing_window_teardown() {
    on_main(|| {
        let size = Size {
            width: 400.0,
            height: 250.0,
        };
        let mut model = MapTreeModel::new(0u64, String::from("root"));
        model.insert_child(0, 1, "one".into()).unwrap();
        let mut windows = Vec::new();
        for id in [901, 902] {
            let window = WindowId::from_raw(std::num::NonZeroU64::new(id).unwrap());
            let mut runtime = Runtime::new(window);
            let view = runtime.scope_run(|| {
                openapp_widgets::column_view(model.clone(), openapp_widgets::TreeCell::display)
            });
            let (root, _) = runtime.insert_dyn_scoped(Box::new(view));
            runtime.set_root(root);
            runtime.tick(&[], size, &mut MockPainter::new());
            windows.push(runtime);
        }
        drop(windows.remove(0));
        let runtime = &mut windows[0];
        runtime.tick(&[], size, &mut MockPainter::new());
        model.insert_child(0, 2, "two".into()).unwrap();
        let mut painter = MockPainter::new();
        runtime.tick(&[], size, &mut painter);
        assert_eq!(painter.paragraph_calls().count(), 2, "the surviving window must paint both children after the original observing scope is gone");
    });
}

use openapp_model::TreeNavigation as _;

#[test]
fn one_navigation_algorithm_accepts_borrowed_and_owned_payload_models() {
    fn children<N: openapp_model::TreeNavigation>(model: &N) -> Vec<N::NodeId> {
        model.children(model.root())
    }
    on_main(|| {
        let basic = SharedBasic::new();
        let mut owned = MapTreeModel::new(0u32, "root");
        owned.insert_child(0, 1, "one").unwrap();
        owned.insert_child(0, 2, "two").unwrap();
        assert_eq!(children(&basic), children(&owned));
    });
}
