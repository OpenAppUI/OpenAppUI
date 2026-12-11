//! BEHAVIORAL — §43 `Tree::on_drop` production reachability through the
//! arena drop-target registries.
//!
//! [`Tree`] is the framework's first DUAL-payload drop target: it registers
//! its internal reorder sidecar (`N::NodeId`) AND the §43 external
//! file-drag sidecar (`DragPayload`) from the SAME
//! `Widget::register_drop_targets` hook. Pre-§43 the erased registry was
//! `WidgetId`-keyed, so the second registration silently clobbered the
//! first — the tree would have accepted file drags but lost its
//! drag-reorder. These tests insert a REAL `Tree` into a REAL
//! `WidgetArena` (the insert hook runs the production registration) and
//! pin, at the same seams the runtime's MouseUp Drop arm consumes:
//!
//!   1. BOTH erased sidecars are present after insert (the anti-clobber
//!      witness — RED at the pre-re-key baseline);
//!   2. an invoked `DragPayload` drop routes to the installed
//!      [`Tree::on_drop`] handler with the row under the release point
//!      (background → root);
//!   3. an invoked `NodeId` drop still routes to
//!      [`openapp_widgets::BasicTreeModel::move_node`] (reorder survived);
//!   4. the `DragPayload` can_accept verdict gates on handler presence,
//!      while the `NodeId` verdict stays accept-all.

// The observation-cell types are genuinely this shape (the
// `conf_s3_3_7_drag_enter_leave.rs` precedent).
#![allow(clippy::type_complexity)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use common::on_main;
type Point = openapp_geo::space::Point<openapp_geo::space::Local>;
use openapp_signals::SignalRuntime;
use openapp_widget::WidgetArena;
use openapp_widgets::tree::Tree;
use openapp_widgets::{DragPayload, TreeDrop, TreeNodeId};

fn mounted_tree(
    tree: Tree<RecordingModel>,
) -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    openapp_geo::WidgetId,
) {
    use openapp_widget::{Sizable, WidgetApp};
    let app = WidgetApp::new_once(move || WidgetApp::root(tree.row_height(22.0).height(240.0)));
    let mut h = common::MountSpec::new(openapp_geo::Size {
        width: 240.0,
        height: 240.0,
    })
    .unpainted()
    .install(app);
    h.tick();
    let id = h.find(openapp_platform::query::Query::type_name("Tree"))[0].owner;
    (h, id)
}

/// The `RecordingModel` id → label table (the `TreeDrop` payload carries the
/// target's `NodeId`; the consumer resolves it through its own model).
fn label_of(id: u32) -> String {
    ["root", "a", "b", "a1"][id as usize].to_string()
}

// ─── A minimal reorder-recording BasicTreeModel ─────────────────────────

#[derive(Clone)]
struct RowData {
    label: String,
    expandable: bool,
}

impl RowData {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for RowData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

struct RecordingModel {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<RowData>,
    moves: Rc<RefCell<Vec<(u32, u32, usize)>>>,
}

impl RecordingModel {
    /// root(0) → [a(1), b(2)]; a → [a1(3)].
    fn new(moves: Rc<RefCell<Vec<(u32, u32, usize)>>>) -> Self {
        Self {
            notifier: Default::default(),
            nodes: vec![
                RowData {
                    label: "root".into(),
                    expandable: true,
                },
                RowData {
                    label: "a".into(),
                    expandable: true,
                },
                RowData {
                    label: "b".into(),
                    expandable: false,
                },
                RowData {
                    label: "a1".into(),
                    expandable: false,
                },
            ],
            moves,
        }
    }
}

impl openapp_model::TreeNavigation for RecordingModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(match id {
            0 => vec![1, 2],
            1 => vec![3],
            _ => vec![],
        })
    }
}

impl openapp_model::ModelPublisher for RecordingModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for RecordingModel {
    type Item = RowData;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<RowData> {
        let node: &RowData = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &RowData = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}

impl openapp_model::MovableTreeModel for RecordingModel {
    fn move_node(
        &mut self,
        src: u32,
        dest: u32,
        position: usize,
    ) -> Result<(), openapp_model::MoveRefused> {
        self.moves.borrow_mut().push((src, dest, position));
        Ok(())
    }
}

fn payload(paths: &[&str]) -> DragPayload {
    DragPayload::new(paths.iter().map(PathBuf::from).collect())
}

// ─── 1 + 2 + 3: dual sidecars coexist and each routes ───────────────────

#[test]
fn tree_registers_both_reorder_and_drag_payload_sidecars() {
    on_main(|| {
        let moves: Rc<RefCell<Vec<(u32, u32, usize)>>> = Rc::new(RefCell::new(Vec::new()));
        let dropped: Rc<RefCell<Vec<(String, Vec<PathBuf>)>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&dropped);
        let tree = Tree::new(
            RecordingModel::new(Rc::clone(&moves)),
            openapp_widgets::TreeCell::display,
        )
        .reorderable();
        let _sub_dropped = tree.dropped().subscribe(move |d: &TreeDrop<u32>| {
            sink.borrow_mut()
                .push((label_of(d.target), d.payload.paths.clone()));
        });
        tree.expand(0);

        let (h, id) = mounted_tree(tree);
        let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
        let arena = runtime.arena();

        // 1. ANTI-CLOBBER: both erased sidecars survived registration.
        //    (RED at the pre-re-key baseline: the WidgetId-keyed registry
        //    kept only the later DragPayload entry.)
        assert!(
            arena.has_drop_target::<u32>(id),
            "the internal NodeId reorder sidecar must survive the §43 \
             DragPayload registration"
        );
        assert!(
            arena.has_drop_target::<DragPayload>(id),
            "the §43 DragPayload sidecar must be registered"
        );

        // 2. A DragPayload drop over row index 1 (root expanded → row 1 =
        //    "a") reaches the on_drop handler with that row's node.
        let p = payload(&["notes.md"]);
        assert!(arena.can_accept_drop_target::<DragPayload>(id, &p, Point::new(4.0, 23.0)));
        assert!(arena.invoke_drop_target::<DragPayload>(id, p, Point::new(4.0, 23.0)));
        SignalRuntime::flush();
        assert_eq!(
            *dropped.borrow(),
            vec![("a".to_string(), vec![PathBuf::from("notes.md")])]
        );
        assert!(
            moves.borrow().is_empty(),
            "a DragPayload drop must NOT route into move_node"
        );

        // 3. A NodeId drop still routes to move_node (the reorder channel
        //    survived the dual registration): payload node 2 released ABOVE
        //    row 1 ("a", the root's first child) → root, index 0. (Card w6-07a:
        //    the drop lands where it is dropped — it used to land at (root, 0)
        //    wherever it was released; y = 3 is now "above the root", refused.)
        assert!(arena.invoke_drop_target::<u32>(id, 2_u32, Point::new(4.0, 24.0)));
        assert_eq!(*moves.borrow(), vec![(2, 0, 0)]);
        SignalRuntime::flush();
        assert_eq!(
            dropped.borrow().len(),
            1,
            "a NodeId reorder drop must NOT re-fire the DragPayload handler"
        );
    });
}

// ─── 4: verdicts gate independently ─────────────────────────────────────

#[test]
fn drag_payload_verdict_gates_on_handler_while_reorder_verdict_is_the_resolvers() {
    on_main(|| {
        let moves: Rc<RefCell<Vec<(u32, u32, usize)>>> = Rc::new(RefCell::new(Vec::new()));
        // NO on_drop handler installed.
        let tree = Tree::new(
            RecordingModel::new(Rc::clone(&moves)),
            openapp_widgets::TreeCell::display,
        )
        .reorderable();
        let (h, id) = mounted_tree(tree);
        let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
        let arena = runtime.arena();

        let p = payload(&["f.txt"]);
        assert!(
            !arena.can_accept_drop_target::<DragPayload>(id, &p, Point::new(2.0, 2.0)),
            "without an on_drop handler the tree must REFUSE DragPayload \
             drags (they fall through to an enclosing target)"
        );
        // Card w6-07a: the NodeId reorder verdict is the drop resolver's (it
        // no longer accepts everything) — independent of the DragPayload
        // handler: a release under the last row (the root's end) is valid.
        assert!(
            arena.can_accept_drop_target::<u32>(id, &3_u32, Point::new(2.0, 30.0)),
            "the internal NodeId reorder verdict accepts a valid drop without a \
             DragPayload handler"
        );
    });
}

// ─── background release resolves to the root through the arena path ─────

#[test]
fn drag_payload_background_release_resolves_to_root_through_the_arena_path() {
    on_main(|| {
        use openapp_widget::{DragEvent, Sizable, WidgetApp};
        let dropped = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&dropped);
        let tree = Tree::new(
            RecordingModel::new(Rc::new(RefCell::new(Vec::new()))),
            openapp_widgets::TreeCell::display,
        )
        .height(2400.0);
        let _subscription = tree
            .dropped()
            .subscribe(move |d: &TreeDrop<u32>| sink.borrow_mut().push(label_of(d.target)));
        tree.expand(0);
        let app = WidgetApp::new_once(move || WidgetApp::root(tree));
        let mut h = common::MountSpec::new(openapp_geo::Size {
            width: 240.0,
            height: 2400.0,
        })
        .unpainted()
        .install(app);
        h.tick();
        let id = h.find(openapp_platform::query::Query::type_name("Tree"))[0].owner;
        // The real dispatch must agree with the existing handler's
        // background-to-root semantics.
        let cursor = openapp_geo::Point::new(4.0, 2000.0);
        h.app_mut().dispatch_drag_event(
            openapp_platform::WindowId::MAIN,
            DragEvent::Start {
                source_id: id,
                payload: payload(&["z.txt"]),
                cursor,
            },
        );
        assert!(
            h.app_mut().dispatch_drag_event::<DragPayload>(
                openapp_platform::WindowId::MAIN,
                DragEvent::Drop { cursor }
            ),
            "the mounted resolver must accept the background root target"
        );
        SignalRuntime::flush();
        assert_eq!(*dropped.borrow(), vec!["root".to_string()]);
    });
}

// ─── from_root trees carry the DragPayload sidecar (no reorder: w6-07a) ──

#[test]
fn from_root_tree_registers_the_drag_payload_target_and_no_reorder_target() {
    on_main(|| {
        struct Leaf {
            name: String,
        }
        impl openapp_widgets::TreeNode for Leaf {
            fn label(&self) -> &str {
                &self.name
            }
            fn children(&self) -> &[Self] {
                &[]
            }
            fn id(&self) -> TreeNodeId {
                TreeNodeId::from_hash(&self.name)
            }
        }
        let tree = Tree::from_root(Leaf {
            name: "root".into(),
        });
        // Minting the event is what registers the DragPayload sidecar.
        let _ev = tree.dropped();
        let mut arena = WidgetArena::new();
        let (id, _handle) = arena.insert_dyn(Box::new(tree));
        // Card w6-07a: a `from_root` tree's model (the immutable `TreeNode`
        // forest adapter) is not a `MovableTreeModel`, so it registers NO
        // `TreeNodeId` reorder target — the one it registered before led to a
        // `move_node` that did nothing. The DragPayload channel is unchanged.
        assert!(
            !arena.has_drop_target::<TreeNodeId>(id),
            "a from_root tree cannot reorder rows: no TreeNodeId drop target"
        );
        assert!(arena.has_drop_target::<DragPayload>(id));
    });
}
