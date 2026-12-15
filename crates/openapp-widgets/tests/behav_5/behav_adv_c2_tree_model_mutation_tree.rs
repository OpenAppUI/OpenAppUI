// Window-id seeds in this file are grouped MNEMONICALLY (card id + arm),
// not by digit size.
#![allow(clippy::unusual_byte_groupings)]
//! **Adversarial-conformance card D — `Tree<N>` × C2 (model mutation vs live
//! selection / expansion / drag).**
//!
//! Census cell: *"Tree x C2 — model row removed / expanded `HashSet<NodeId>` or
//! selected `Option<NodeId>` pointing at a node deleted from the model,
//! especially mid drag-reorder (`arm_drag` + `on_drop`)."*
//!
//! A `Tree<N>` runs over an UNSUBSCRIBED `Rc<RefCell<N>>` model (there is no
//! change-notification on `BasicTreeModel` — `docs/architectural_debt.md`
//! Entry 1). So an app that mutates the model out from under a live selection /
//! expansion / armed drag leaves the widget holding STALE `NodeId`s. The
//! documented contract that must survive that adversity:
//!
//! - `BasicTreeModel::node(id)` MAY PANIC for an unknown id — so every widget
//!   READ path (`walk_visible`, paint, the a11y readout) must only ever call
//!   `node()` on ids yielded by `root()`/`children()`, never on the possibly-
//!   stale `selected_id` / `expanded_ids` entries (`tree/model.rs:94-121`).
//! - The a11y container readout DEGRADES a selection that no longer resolves to
//!   a visible row to the collection-size floor (`collection_value(1, None, n)
//!   == "n items"`, `collection_a11y.rs` in-source test `:356`) — it does NOT
//!   announce a phantom "Row _k_ of _n_".
//!
//! # Observables — band-aid-immune only
//!
//! Signal `peek()` (never a source string), `walk_visible` membership, the
//! REAL translated `accesskit::Node` value (`ax_node_to_accesskit`), and the
//! MockPainter paragraph-op count. No-crash alone is never the oracle.
//!
//! # The one adversarial RED
//!
//! `drop_of_removed_payload_ungated_model_resurrects_stale_child` pins the
//! missing symmetry: `Tree::select`/`expand`/`toggle` all gate on
//! `BasicTreeModel::contains` before touching a caller-provided id, but the
//! drag-REORDER drop path (`Widget::register_drop_targets`' erased `move_node`
//! closure + the `DropTarget::on_drop` trait body it mirrors) calls
//! `model.move_node(payload, root, 0)` with NO `contains(payload)` gate — so a
//! drop of a since-removed payload, against a faithful in-contract `move_node`
//! (retain-then-insert, exactly the shipped `damage_idle_skip_tree_reorder`
//! `ReorderModel`), REINTRODUCES the deleted node as a ghost row. See that
//! test's body for the exact divergence + the proposed fix.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::TreeProbe as _;

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;
use std::rc::Rc;

use common::{on_main, paint_into_mock};

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::drag::DragEvent;
use openapp_widget::{Runtime, Widget, WidgetArena};
use openapp_widgets::Tree;

// ─────────────────────────────────────────────────────────────────────────
// MutTree — a mutable `BasicTreeModel` whose STRUCTURE (children topology +
// membership set) is shared with the test via `Rc<RefCell<Topo>>`, so the
// test can delete / reorder a node WHILE the widget holds a live selection /
// expansion / armed drag over it.
//
// The per-node DATA (`nodes`) is a stable `Vec<MockNode>` indexed by id and is
// NEVER freed — a structural removal only detaches the node from the topology.
// That keeps `node(id) -> &MockNode` returnable as a `&self` borrow (a
// RefCell-backed store cannot hand out `&Node` across the guard) AND — crucially
// for the resurrection witness — lets a walk that visits a resurrected ghost id
// resolve its data WITHOUT a `node()` panic, so the defect surfaces as a clean
// `walk_visible`-membership assertion rather than an uncontrolled crash.
// ─────────────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct MockNode {
    label: String,
    expandable: bool,
}
impl MockNode {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for MockNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

struct Topo {
    /// The one publisher (card w6-07a — both channels in one call).
    notifier: Rc<openapp_model::TreeNotifier>,
    children: HashMap<u32, Vec<u32>>,
    present: HashSet<u32>,
    /// When `true`, `move_node` gates on membership (`contains(src)`) — the
    /// robust, defensive model. When `false`, it is the faithful naive
    /// retain-then-insert of the shipped `ReorderModel`.
    gate_move: bool,
}

struct MutTree {
    /// Stable per-id node data; index `i` is the node with id `i`. Never freed.
    nodes: Vec<MockNode>,
    topo: Rc<RefCell<Topo>>,
}

impl MutTree {
    /// Seed the fixture forest:
    /// ```text
    /// 0 Root
    /// ├ 1 A            (expandable)
    /// │  ├ 3 A1
    /// │  └ 4 A2
    /// └ 2 B
    /// ```
    fn new(gate_move: bool) -> (Self, Rc<RefCell<Topo>>) {
        let nodes = vec![
            MockNode {
                label: "Root".into(),
                expandable: true,
            },
            MockNode {
                label: "A".into(),
                expandable: true,
            },
            MockNode {
                label: "B".into(),
                expandable: false,
            },
            MockNode {
                label: "A1".into(),
                expandable: false,
            },
            MockNode {
                label: "A2".into(),
                expandable: false,
            },
        ];
        let mut children = HashMap::new();
        children.insert(0u32, vec![1u32, 2u32]);
        children.insert(1u32, vec![3u32, 4u32]);
        let present: HashSet<u32> = [0, 1, 2, 3, 4].into_iter().collect();
        let topo = Rc::new(RefCell::new(Topo {
            notifier: Default::default(),
            children,
            present,
            gate_move,
        }));
        (
            Self {
                nodes,
                topo: Rc::clone(&topo),
            },
            topo,
        )
    }
}

/// Structural removal via the shared handle: detach `id` from the topology
/// (membership set + every child vec + its own child entry). The node's DATA
/// stays in `nodes` (a real store would free it, but keeping it lets the ghost
/// surface as a walk-membership defect, not a `node()` panic).
fn topo_remove(topo: &Rc<RefCell<Topo>>, id: u32) {
    let mut t = topo.borrow_mut();
    let changed = t.present.remove(&id);
    t.children.remove(&id);
    for kids in t.children.values_mut() {
        kids.retain(|&c| c != id);
    }
    let publication = Rc::clone(&t.notifier);
    drop(t);
    if changed {
        publication.notify(&openapp_model::TreeChange::Reset);
    }
}

impl openapp_model::TreeNavigation for MutTree {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(
            self.topo
                .borrow()
                .children
                .get(&id)
                .cloned()
                .unwrap_or_default(),
        )
    }
}

impl openapp_model::ModelPublisher for MutTree {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        (*self.topo.borrow().notifier).clone()
    }
}

impl openapp_model::TreeModel for MutTree {
    type Item = MockNode;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<MockNode> {
        if !{ self.topo.borrow().present.contains(&id) } {
            return None;
        }
        let node: &MockNode = {
            // Documented "MAY panic for an unknown id" — but our stable store holds
            // every seeded id, so a stale-but-seeded id resolves. The widget read
            // paths only ever pass ids yielded by `children()`/`root()`.
            &self.nodes[id as usize]
        };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        if !{ self.topo.borrow().present.contains(&id) } {
            return false;
        }
        let node: &MockNode = {
            // Documented "MAY panic for an unknown id" — but our stable store holds
            // every seeded id, so a stale-but-seeded id resolves. The widget read
            // paths only ever pass ids yielded by `children()`/`root()`.
            &self.nodes[id as usize]
        };
        node.is_expandable()
    }
}

impl openapp_model::MovableTreeModel for MutTree {
    fn move_node(
        &mut self,
        src: u32,
        dest: u32,
        position: usize,
    ) -> Result<(), openapp_model::MoveRefused> {
        let mut t = self.topo.borrow_mut();
        if t.gate_move && !t.present.contains(&src) {
            // Robust model: refuse to "move" a node that is gone.
            return Err(openapp_model::MoveRefused::UnknownNode);
        }
        let before = t.children.clone();
        for kids in t.children.values_mut() {
            kids.retain(|&c| c != src);
        }
        t.children.entry(dest).or_default();
        let d = t.children.get_mut(&dest).expect("dest child-vec ensured");
        let pos = position.min(d.len());
        d.insert(pos, src);
        // The naive path re-admits `src` to the membership set (a faithful
        // in-memory model keeps `present` consistent with the child vecs).
        t.present.insert(src);
        let changed = t.children != before;
        let publication = Rc::clone(&t.notifier);
        drop(t);
        if changed {
            publication.notify(&openapp_model::TreeChange::Reset);
        }
        Ok(())
    }
}

// ── helpers ────────────────────────────────────────────────────────────────

const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 240.0,
        height: 300.0,
    },
};

fn visible(t: &Tree<MutTree>) -> Vec<u32> {
    let mut rows = Vec::new();
    t.walk_visible(|_d, id| rows.push(id));
    rows
}

fn paragraph_count(m: &MockPainter) -> usize {
    m.calls.iter().filter_map(|c| c.paragraph_origin()).count()
}

/// Read the container a11y node's spoken `value` through the REAL accesskit
/// translation (never a source string).
fn ax_value(t: &Tree<MutTree>) -> Option<String> {
    let node = <Tree<MutTree> as Widget>::accessibility(t).expect("named tree publishes");
    ax_node_to_accesskit(&node).value().map(str::to_string)
}

/// Framedump: render the tree through the REAL skia paint pipeline and write a
/// PNG. Evidence for the human review (in addition to the programmatic asserts).
fn framedump(t: &Tree<MutTree>, path: &str) {
    let info = skia_safe::ImageInfo::new_n32_premul((240, 300), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(BOUNDS, &Paint::Solid(Color::rgba(255, 255, 255, 255)));
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let wid = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx =
            openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, wid, &arena);
        openapp_widgets_testkit::paint_node(&mut ctx, t, BOUNDS);
    }
    let mut surface = drain_test_painter(painter).expect("surface");
    let data = surface
        .image_snapshot()
        .encode(
            None::<&mut skia_safe::gpu::DirectContext>,
            skia_safe::EncodedImageFormat::PNG,
            None,
        )
        .expect("png");
    // Best-effort diagnostic write, mirroring the canonical
    // `HeadlessHarness::dump_png` / `write_rgba_png` (headless.rs:682): create
    // the parent dir and IGNORE write errors. `DUMP_DIR` is a session-scoped
    // scratchpad path that is absent under a different session, and a framedump
    // is evidence for human review — never an assertion — so a missing dump dir
    // must not panic the programmatic asserts.
    if let Some(parent) = std::path::Path::new(path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, data.as_bytes());
}

/// Diagnostic frame-dump directory (`OPENAPP_DUMP_DIR` or the OS temp dir; Windows-port Wave 0, dev-09).
fn dump_dir() -> std::path::PathBuf {
    openapp_platform::headless::dump_dir("adversarial_framedumps/D")
}

// ─────────────────────────────────────────────────────────────────────────
// CELL D-tree-1 — a removed SELECTED node: every read path stays total, and
// the a11y readout DEGRADES to the size floor (documented, `:356`).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn selected_node_removed_read_paths_stay_total_and_a11y_degrades() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let (model, topo) = MutTree::new(true);
            let t = Tree::new(model, openapp_widgets::TreeCell::display);
            t.expand(0);
            t.expand(1);
            t.select(Some(3)); // A1

            // Precondition: A1 is a live, visible, selected row (index 2).
            assert_eq!(visible(&t), vec![0, 1, 3, 4, 2], "pre: full expanded walk");
            assert_eq!(
                t.selection_signal().peek().first().copied(),
                Some(3),
                "pre: A1 selected"
            );
            assert_eq!(
                ax_value(&t),
                Some("Row 3 of 5".to_string()),
                "pre: the selection is spoken at its 1-based visible position"
            );
            framedump(
                &t,
                &format!("{}/tree_cell1_before_select_A1.png", dump_dir().display()),
            );

            // ── Adversity: delete the selected node out from under the widget.
            topo_remove(&topo, 3);

            // walk_visible drops A1 and stays consistent with the model — no
            // panic (on_main resume_unwinds a worker panic into this thread).
            assert_eq!(
                visible(&t),
                vec![0, 1, 4, 2],
                "post: walk_visible no longer visits the removed A1 and stays consistent"
            );
            // The selection Signal is INHERENTLY stale — there is no change-
            // notification, so the widget cannot observe the external removal
            // (architectural_debt Entry 1). This is characterized, not a bug:
            assert_eq!(
                t.selection_signal().peek().first().copied(),
                Some(3),
                "post: selected_id keeps the stale id (no notify path exists to clear it)"
            );
            // …but because the stale id no longer resolves to a VISIBLE row, the
            // a11y readout degrades to the size floor (documented `:356`), NOT a
            // phantom "Row k of 4".
            assert_eq!(
                ax_value(&t),
                Some("4 items".to_string()),
                "post: a selection that no longer resolves to a visible row degrades to \
                 the collection-size floor — collection_value(1, None, 4) == \"4 items\""
            );

            // Paint stays total and renders exactly the 4 surviving visible rows.
            let mock = paint_into_mock(&t, BOUNDS);
            assert_eq!(
                (paragraph_count(&mock), mock.image_rects.len()),
                (4, 2),
                "post: paint walks only the 4 surviving visible rows — no node() on the \
                 stale selection. 4 row-label paragraphs + 2 disclosure-chevron icons \
                 (rows 0 and 1 are expandable parents; template icons since card \
                 glyph-icons); the stale selection draws only a fill highlight, so it \
                 adds nothing"
            );
            framedump(
                &t,
                &format!("{}/tree_cell1_after_remove_A1.png", dump_dir().display()),
            );

            // Recovery: re-selecting a survivor is coherent.
            t.select(Some(4)); // A2
            assert_eq!(
                t.selection_signal().peek().first().copied(),
                Some(4),
                "recovery: re-select lands"
            );
            assert_eq!(
                ax_value(&t),
                Some("Row 3 of 4".to_string()),
                "recovery: A2 is visible index 2 → 1-based \"Row 3 of 4\""
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL D-tree-2 — a removed EXPANDED branch node: the stale `expanded_ids`
// entry is inert; the lazy walk stays total + consistent.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn expanded_set_entry_at_removed_node_walk_stays_total() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (model, topo) = MutTree::new(true);
            let t = Tree::new(model, openapp_widgets::TreeCell::display);
            t.expand(0);
            t.expand(1); // A expanded — expanded_ids == {0, 1}
            assert_eq!(visible(&t), vec![0, 1, 3, 4, 2], "pre: A expanded");

            // ── Adversity: remove the expanded branch node A (id 1). Its two
            // children (3,4) become unreachable; the expanded_ids set still
            // holds the stale id 1.
            topo_remove(&topo, 1);

            assert!(
                t.expanded_signal().peek().contains(&1),
                "post: the stale expanded id survives in the set (no notify)"
            );
            // The walk never re-encounters id 1 (root's children no longer list
            // it), so its stale expanded membership is INERT — the walk visits
            // only root + B and never descends a removed subtree.
            assert_eq!(
                visible(&t),
                vec![0, 2],
                "post: walk_visible is [Root, B] — the removed branch + its kids are gone, \
                 and the stale expanded entry is inert"
            );
            let mock = paint_into_mock(&t, BOUNDS);
            assert_eq!(
                (paragraph_count(&mock), mock.image_rects.len()),
                (2, 1),
                "post: paint renders the 2 surviving rows (Root label + B label) plus \
                 Root's disclosure-chevron icon — 2 labels + 1 chevron; the removed \
                 branch + its kids contribute nothing"
            );

            // Recovery: collapse/expand still coherent over the survivor.
            t.collapse(0);
            assert_eq!(visible(&t), vec![0], "recovery: collapse root → root only");
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL D-tree-3 — `arm_drag(id)` then delete `id`: the DragSource payload
// snapshot returns the armed id verbatim without panicking.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn drag_source_payload_after_removal_returns_armed_id_no_panic() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (model, topo) = MutTree::new(true);
            let t = Tree::new(model, openapp_widgets::TreeCell::display).reorderable();
            t.expand(0);
            t.probe_arm_drag(2); // arm a drag over B

            // ── Adversity: delete the armed node mid-drag.
            topo_remove(&topo, 2);

            // The payload snapshot (read by the runtime's threshold-cross
            // translation) returns the armed id verbatim — it is a pure read of
            // the `active_drag` cell, not a model lookup, so it cannot panic on a
            // stale id.
            let armed = t.__active_drag_handle();
            let mut arena = openapp_widget::WidgetArena::new();
            let (id, _) = arena.insert_dyn(Box::new(t));
            assert_eq!(
                arena
                    .drag_snapshot_for_test::<u32>(id, openapp_geo::space::Point::ZERO)
                    .unwrap(),
                2,
                "DragSource::payload returns the armed id snapshot even after the node is \
                 deleted (no model lookup on the drag-source read path)"
            );
            assert_eq!(
                *armed.borrow(),
                None,
                "the source snapshot moved the stale id into the runtime carrier"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL D-tree-4 — end-to-end production drop of a removed payload, ROBUST
// (contains-gated) model: a clean no-op, no resurrection.
// ─────────────────────────────────────────────────────────────────────────

const DROP_CURSOR: Point = openapp_geo::space::Point::new(20.0, 30.0);

fn runtime_visible(rt: &Runtime, id: WidgetId) -> Vec<u32> {
    let arena = rt.arena();
    let w = arena.get(id).expect("tree in arena");
    let t = (w as &dyn std::any::Any)
        .downcast_ref::<Tree<MutTree>>()
        .expect("root is Tree<MutTree>");
    let mut rows = Vec::new();
    t.walk_visible(|_d, r| rows.push(r));
    rows
}

#[test]
fn drop_of_removed_payload_gated_model_is_a_clean_noop() {
    on_main(|| {
        let (model, topo) = MutTree::new(true); // gated move_node
        let t = Tree::new(model, openapp_widgets::TreeCell::display).reorderable();
        t.expand(0);

        let window = WindowId::from_raw(NonZeroU64::new(0xD7_EE_01).unwrap());
        let mut rt = Runtime::new(window);
        let (tree_id, _h) = rt.insert_dyn_scoped(Box::new(t));
        rt.set_root(tree_id);
        rt.layout(Size {
            width: 240.0,
            height: 300.0,
        });

        assert_eq!(
            runtime_visible(&rt, tree_id),
            vec![0, 1, 2],
            "pre: Root, A, B"
        );

        // Begin a real drag carrying A (id 1) as payload…
        assert!(
            rt.dispatch_drag_event::<u32>(DragEvent::Start {
                source_id: rt.root().expect("the mounted root is the live drag source"),
                payload: 1u32,
                cursor: DROP_CURSOR,
            }),
            "DragEvent::Start persists the typed payload"
        );
        // ── Adversity: delete the in-flight payload node from the model.
        topo_remove(&topo, 1);
        // …then drop. Card w6-07a: the tree's drop verdict (the one resolver)
        // refuses a payload the model no longer holds, so the drop is not
        // accepted and the model is never asked (before, the verdict accepted
        // everything and only the gated move_node made it a no-op).
        assert!(
            !rt.dispatch_drag_event::<u32>(DragEvent::Drop {
                cursor: DROP_CURSOR
            }),
            "the drop of a removed payload is refused by the Tree's verdict"
        );

        assert_eq!(
            runtime_visible(&rt, tree_id),
            vec![0, 2],
            "post: A is gone and NOT resurrected — a contains-gated move_node makes the \
             stale drop a clean no-op"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL D-tree-5 — the ADVERSARIAL RED: end-to-end drop of a removed payload,
// FAITHFUL in-contract (naive retain-then-insert) model.
//
// `Tree::select`/`expand`/`toggle` all gate a caller-provided id on
// `BasicTreeModel::contains` before use (`tree/widget.rs:575/600/646`). The
// drag-reorder drop path does NOT: the erased `move_node` closure
// (`register_drop_targets`, `:1855-1870`) and the `::on_drop` trait
// body (`:2041-2058`) both call `model.move_node(payload, root, 0)` on the
// drag-start payload snapshot with no `contains(payload)` re-check. Against a
// faithful in-contract `move_node` (retain-then-insert — the SHIPPED
// `damage_idle_skip_tree_reorder_paints::ReorderModel`, `:186-193`, which the
// production reorder witness itself uses), dropping a since-removed payload
// REINTRODUCES the deleted node as a ghost row the paint body then walks.
//
// DOCTRINE PROPOSAL (asserted here): a drop whose payload is no longer in the
// model must be a no-op — it must NOT reintroduce the id. FIX: gate the two
// drop arms on `contains(payload)`, symmetric with select/expand/toggle.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn drop_of_removed_payload_ungated_model_resurrects_stale_child() {
    on_main(|| {
        let (model, topo) = MutTree::new(false); // faithful naive move_node
        let t = Tree::new(model, openapp_widgets::TreeCell::display).reorderable();
        t.expand(0);

        let window = WindowId::from_raw(NonZeroU64::new(0xD7_EE_05).unwrap());
        let mut rt = Runtime::new(window);
        let (tree_id, _h) = rt.insert_dyn_scoped(Box::new(t));
        rt.set_root(tree_id);
        rt.layout(Size {
            width: 240.0,
            height: 300.0,
        });

        assert_eq!(
            runtime_visible(&rt, tree_id),
            vec![0, 1, 2],
            "pre: Root, A, B"
        );

        assert!(
            rt.dispatch_drag_event::<u32>(DragEvent::Start {
                source_id: rt.root().expect("the mounted root is the live drag source"),
                payload: 1u32, // A
                cursor: DROP_CURSOR,
            }),
            "DragEvent::Start persists the payload"
        );
        // ── Adversity: delete the in-flight payload node.
        topo_remove(&topo, 1);
        assert_eq!(
            runtime_visible(&rt, tree_id),
            vec![0, 2],
            "sanity: with A removed the live tree is [Root, B]"
        );
        // …then drop the now-stale payload.
        // Card w6-07a: the Tree's verdict refuses the stale payload before the
        // (ungated) model can be asked — the gate is the widget's, not the
        // model's.
        assert!(
            !rt.dispatch_drag_event::<u32>(DragEvent::Drop {
                cursor: DROP_CURSOR
            }),
            "the drop of a removed payload is refused by the Tree's verdict"
        );

        // Proposed coherent behavior: the drop of a removed node is a no-op.
        assert!(
            !runtime_visible(&rt, tree_id).contains(&1),
            "a drop whose payload was removed from the model must NOT reintroduce it — the \
             drag-reorder drop path must gate move_node's src on contains(payload), the way \
             Tree::select/expand/toggle already gate. Without that gate the deleted node A \
             is resurrected as a ghost row: visible = {:?}.",
            runtime_visible(&rt, tree_id)
        );
    });
}
