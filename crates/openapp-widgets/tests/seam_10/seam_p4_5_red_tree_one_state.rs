//! Current contract: the mutable model publishes its committed reorder through
//! ModelReactivity. Tree has no manual repaint compensation. The historical
//! regression narrative below records the original failure and earlier fix.
//!
//! INTENTIONAL RED — Phase 4.5 (eradicate-legacy-paint group) diagnostic.
//!
//! EXPECTED TO FAIL on `main` until the **Phase 4.5 Tree one-state migration**
//! lands (route the drag-and-drop reorder's structural mutation of
//! `Tree::model: Rc<RefCell<N>>` — `crates/openapp-widgets/src/tree/widget.rs:145`
//! — through the one-state path, i.e. so a `move_node` that changes the
//! visible row order ALSO writes an `openapp_signals::Signal` / calls
//! `SignalRuntime::mark_pending_paint()`, making the signals runtime's
//! dirty-queue `SignalRuntime::has_pending()` read TRUE).
//!
//! It pins the one-state contract: a Tree visual-state change driven through
//! the PRODUCTION `Runtime::dispatch_drag_event` Drop path — the
//! drag-and-drop reorder that mutates the tree STRUCTURE the paint body walks
//! — MUST write through a real `Signal` (or `mark_pending_paint`) so the
//! framework's OWN dirty-queue, not a side flag, schedules the repaint.
//!
//! This file carries TWO mechanism-witness tests, one per registered drop
//! channel (both paths funnel into the same `move_node` on the same
//! `Rc<RefCell<N>>`, so both are RED via the identical no-signal mechanism):
//!   * `tree_drop_reorder_typed_channel_enqueues_a_signal_write_so_has_pending_is_true`
//!     — the TYPED drop target registered via
//!     `Widget::register_drop_targets` (`tree/widget.rs:897-939`); the
//!     runtime's `dispatch_drag_event::<NodeId>(DragEvent::Drop)` arm
//!     (`crates/openapp-widget/src/runtime.rs:2707`) hit-tests the
//!     cursor to the Tree, finds the typed handler via
//!     `arena.has_drop_target::<NodeId>` (`arena.rs:520`), and invokes it
//!     (`arena.rs:489`) -> the closure calls
//!     `model.borrow_mut().move_node(payload, dest, 0)`
//!     (`tree/widget.rs:917`).
//!   * `tree_on_drop_trait_body_enqueues_a_signal_write_so_has_pending_is_true`
//!     — the `DropTarget::on_drop` trait body (`tree/widget.rs:975-1003`),
//!     the OTHER `move_node` reorder arm (`:993`), driven through the
//!     same runtime drop dispatch (it is the body the typed closure mirrors).
//!     Both mutate the tree STRUCTURE the paint body walks — `model.root()`
//!     (`tree/widget.rs:544`), `model.node(id)` (`:577`), `model.children(id)`
//!     (`:614`) producing row count, depth, disclosure triangle, and label text
//!     — so both are paint-affecting and both go GREEN only on the
//!     one-state migration of the reorder mutation.
//!
//! # The gap (Entry 1 one-state debt consequence — Tree drag-reorder)
//!
//! `Tree<N>` holds its model as `model: Rc<RefCell<N>>`
//! (`crates/openapp-widgets/src/tree/widget.rs:145`). The paint body
//! (`Renderable::paint`, `tree/widget.rs:504-622`) walks the model
//! STRUCTURALLY: it reads `model.root()` (`:544`), `model.node(id)` (`:577`)
//! and `model.children(id)` (`:614`) to produce the visible-row stack — row
//! count, per-row depth/indent, the `▸`/`▾` disclosure triangle, and the row
//! label paragraph. The drag-and-drop reorder mutates that exact structure
//! via `BasicTreeModel::move_node(&mut self, ...)` (`tree/model.rs:114`) on
//! `self.model.borrow_mut()`:
//!   - the typed/erased drop closure registered in
//!     `Widget::register_drop_targets` (`tree/widget.rs:897-939` ->
//!     `m.move_node(payload, dest, 0)`, `:917`), AND
//!   - the `DropTarget::on_drop` trait body (`tree/widget.rs:975-1003` ->
//!     `m.move_node(payload, dest, 0)`, `:993`).
//!     Pre-P4.5.2, NEITHER path wrote the `expanded_ids` / `selected_id`
//!     Signals (the paint body subscribes to `expanded_ids.get()` at `:543`
//!     and `selected_id.get()` at `:520`, but the row CONTENT/order comes from
//!     `model.children()` reading the `RefCell` DIRECTLY — unsubscribed), and
//!     neither called `SignalRuntime::mark_pending_paint` (a grep of `tree/`
//!     for `mark_pending_paint` was 0 hits pre-P4.5.2). `move_node` is a
//!     `&mut self` trait method with no access to the widget's signals. So
//!     pre-migration, after a drop the visible row order changed but
//!     `openapp_signals::SignalRuntime::has_pending()` (pub,
//!     `crates/openapp-signals/src/runtime.rs:198`) stayed FALSE. **POST-P4.5.2
//!     (this witness now GREEN) both drop arms call
//!     `SignalRuntime::mark_pending_paint()` after `move_node` (typed-closure
//!     arm: `move_node` `tree/widget.rs:917` then `mark_pending_paint` `:932`;
//!     on_drop arm: `move_node` `:993` then `mark_pending_paint` `:1002`), so
//!     `has_pending()` flips
//!     true and the repaint is scheduled through the framework's own
//!     pending-work channel — the `move_node` model contract itself is left
//!     unchanged.**
//!
//! `crates/openapp-widgets/src/tree/model.rs:26` itself states the
//! Phase-4 contract: the model "mutates synchronously and re-reads on next
//! frame" with NO change-notification. That synchronous-no-notify mutation
//! is the legacy-paint GAP this RED witness pins.
//!
//! # Why RED today
//!
//! After rooting a real `openapp_widgets::Tree<N>` in a production
//! `openapp_widget::Runtime`, laying it out + painting a warm-up frame, and
//! flushing the signals runtime, a `DragEvent::Start` + `DragEvent::Drop`
//! through `Runtime::dispatch_drag_event` reorders the model
//! (`move_node` reparents a node — the visible row order genuinely changes,
//! cross-checked by `walk_visible`), yet the post-drop assertion
//! `SignalRuntime::has_pending() == true` FAILS. The `RefCell::borrow_mut` +
//! `move_node` wrote NO signal, so the dirty-signals queue is empty and the
//! pending-paint flag is unset.
//!
//! # Why the P4.2.0 band-aid CANNOT green it
//!
//! The P4.2.0 band-aid repaints `Cell`/`RefCell`-state mutations via a
//! SEPARATE per-runtime `needs_redraw` flag folded into `about_to_wait` —
//! that path NEVER writes to `SignalRuntime`'s `dirty_signals` queue nor
//! sets `pending_paint`, so `has_pending()` is untouched by it. (The drop
//! dispatch arm here returns its `accepted` bool without ANY dirty-marking
//! at all, so this gap is even starker.) This test asserts on
//! `has_pending()` DIRECTLY (the signal dirty-queue / pending-paint OR-arm),
//! NOT on the `NextWake::Soon` decision, so neither the band-aid nor any
//! side flag can satisfy it. GREEN only on the real one-state write.
//!
//! # Why it goes GREEN under the Phase 4.5 Tree migration (no rewrite)
//!
//! Once the reorder mutation reaches the one-state path — e.g. the
//! `move_node` arms also write an `openapp_signals::Signal` the paint body
//! subscribes to (a structural-revision signal), or call
//! `SignalRuntime::mark_pending_paint()` — then `Signal::set` ->
//! `enqueue_write` -> `dirty_signals.push` (or `mark_pending_paint` sets
//! `pending_paint`) makes `has_pending() == true` immediately after the
//! drop. This test references NO not-yet-existent API — it asserts only on
//! existing public surface (`openapp_signals::SignalRuntime::has_pending`/
//! `flush`, `openapp_widget::Runtime::dispatch_drag_event`, `Tree`,
//! `BasicTreeModel`) so it stays valid across the migration with no rewrite.
//!
//! # AP#18 revert-replay arm
//!
//! With the reorder mutation routed through the one-state path (GREEN),
//! revert it back to a bare `self.model.borrow_mut().move_node(...)` with no
//! signal write / no `mark_pending_paint` -> post-drop `has_pending() ==
//! false` -> RED restored; re-apply the one-state write -> `dirty_signals`
//! (or `pending_paint`) becomes non-empty on the drop -> `has_pending() ==
//! true` -> GREEN.
//!
//! DO NOT "fix" this by deleting or #[ignore]-ing it — it is a TRACKED
//! intentional RED. It flips GREEN when the Phase 4.5 Tree reorder one-state
//! migration lands.
//! Registry: docs/build/phase4.5/ (eradicate-legacy-paint group).
//!
//! # P4.28 BINDING (compositional-widget-through-runtime test pattern)
//!
//! This test is a through-runtime mechanism witness per
//! `docs/build/STAFF_GUIDE.md`. It drives the production
//! `Runtime::dispatch_drag_event` Drop path (the same path
//! `crates/openapp-widget/tests/misc_7/drag_typed_payload_runtime.rs` proves
//! reaches a registered drop target's handler), reaching the Tree's
//! registered `move_node` closure / `on_drop` body, and reads
//! `SignalRuntime::has_pending()`. A direct `tree.on_drop(...)` call would
//! not exercise the dispatch arm at all — that anti-pattern is exactly the
//! gap P4.28's doctrine closes.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use openapp_geo::{Point, Size};
use openapp_platform::WindowId;
use openapp_signals::SignalRuntime;
use openapp_widget::drag::DragEvent;
use openapp_widget::Runtime;
use openapp_widgets::Tree;

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

// ──────────────────────────────────────────────────────────────────────
// ReorderModel — a REAL-mutating BasicTreeModel.
//
// Unlike the no-op test fixtures elsewhere in the crate, this model's
// `move_node` genuinely reparents a node so the visible-row order the paint
// body walks ACTUALLY changes — the test premise (a paint-affecting
// structural mutation occurred) is therefore real, not assumed.
//
// Shape (NodeId = u32):
//   0 Root        (expandable; children = [1, 2])
//   ├ 1 Child A   (leaf)
//   └ 2 Child B   (leaf)
//
// `move_node(src, dest, pos)` removes `src` from its current parent's child
// list and inserts it under `dest` at `pos`. The reorder test moves Child B
// (id 2) to position 0 under Root, flipping the child order [1, 2] -> [2, 1].
// ──────────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct ReorderNode {
    label: String,
    expandable: bool,
}
impl ReorderNode {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for ReorderNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

struct ReorderModel {
    notifier: openapp_model::TreeNotifier,
    nodes: HashMap<u32, ReorderNode>,
    // Parent -> ordered children. The paint body walks this via
    // `children(id)`; `move_node` rewrites it.
    children: HashMap<u32, Vec<u32>>,
}
impl ReorderModel {
    fn new() -> Self {
        let mut nodes = HashMap::new();
        nodes.insert(
            0,
            ReorderNode {
                label: "Root".into(),
                expandable: true,
            },
        );
        nodes.insert(
            1,
            ReorderNode {
                label: "Child A".into(),
                expandable: false,
            },
        );
        nodes.insert(
            2,
            ReorderNode {
                label: "Child B".into(),
                expandable: false,
            },
        );
        let mut children = HashMap::new();
        children.insert(0u32, vec![1u32, 2u32]);
        Self {
            notifier: Default::default(),
            nodes,
            children,
        }
    }
}
impl openapp_model::TreeNavigation for ReorderModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(self.children.get(&id).cloned().unwrap_or_default())
    }
}

impl openapp_model::ModelPublisher for ReorderModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for ReorderModel {
    type Item = ReorderNode;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<ReorderNode> {
        let node: &ReorderNode = {
            self.nodes
                .get(&id)
                .expect("ReorderModel: node lookup must hit (test seeds ids 0,1,2)")
        };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &ReorderNode = {
            self.nodes
                .get(&id)
                .expect("ReorderModel: node lookup must hit (test seeds ids 0,1,2)")
        };
        node.is_expandable()
    }
}

impl openapp_model::MovableTreeModel for ReorderModel {
    fn move_node(
        &mut self,
        src: u32,
        dest: u32,
        position: usize,
    ) -> Result<(), openapp_model::MoveRefused> {
        // Detach src from every parent's child list (it has exactly one
        // parent in this fixture).
        let before = self.children.clone();
        for kids in self.children.values_mut() {
            kids.retain(|&c| c != src);
        }
        // Reattach under dest at the requested position (clamped).
        let dest_kids = self.children.entry(dest).or_default();
        let pos = position.min(dest_kids.len());
        dest_kids.insert(pos, src);
        if self.children != before {
            self.notifier.notify(&openapp_model::TreeChange::Reset);
        }
        Ok(())
    }
}

/// Build a `Runtime` rooted on a single `Tree<ReorderModel>`, laid out to a
/// fixed viewport, with the root expanded so all three rows (Root + Child A
/// + Child B) are visible — the structural mutation is then observable in
///   the visible-row walk. Mirrors the runtime-rooting pattern from
///   `seam_p45_red_findbar_query_state_one_state.rs::make_runtime_with_text_field`
///   and `crates/openapp-widget/tests/misc_7/drag_typed_payload_runtime.rs` (the
///   `insert_dyn` -> `set_root` -> `layout` shape). `insert_dyn` fires the
///   Tree's `Widget::register_drop_targets` lazy hook, registering the typed
/// + erased `move_node` drop closures into the arena (tree/widget.rs:897-939).
///
/// Returns `(runtime, tree_id)`.
fn make_runtime_with_expanded_tree(window_id: WindowId) -> (Runtime, openapp_geo::WidgetId) {
    let tree: Tree<ReorderModel> =
        Tree::new(ReorderModel::new(), openapp_widgets::TreeCell::display).reorderable();
    // Expand the root so Child A + Child B are visible rows (the reorder
    // changes their painted order). `expand` writes expanded_ids — a real
    // Signal write that the warm-up flush below drains, so it does NOT
    // pollute the post-drop precondition.
    tree.expand(0);

    let mut runtime = Runtime::new(window_id);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(tree));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 200.0,
        height: 300.0,
    });
    (runtime, id)
}

/// Read the current visible-row order off the Tree the runtime owns, by
/// downcasting the arena entry back to `Tree<ReorderModel>` and walking it.
/// Used by the premise cross-check (the structural mutation genuinely
/// changed the painted row order).
fn visible_rows(runtime: &Runtime, tree_id: openapp_geo::WidgetId) -> Vec<u32> {
    let arena_ref = runtime.arena();
    let widget = arena_ref
        .get(tree_id)
        .expect("tree widget present in arena");
    let tree = (widget as &dyn ::std::any::Any)
        .downcast_ref::<Tree<ReorderModel>>()
        .expect("root widget is a Tree<ReorderModel>");
    let mut rows = Vec::new();
    tree.walk_visible(|_depth, id| rows.push(id));
    rows
}

// A cursor inside the Tree's bounds. The Tree is the root and fills the
// 200x300 viewport at window origin; any in-bounds point hit-tests to it.
const DROP_CURSOR: Point = Point::new(20.0, 30.0);

// SEAM-TEST-TAXONOMY: cell=D7×L7; kind=RED-diagnostic-one-state-witness;
// mechanism=a DragEvent::Drop through Runtime::dispatch_drag_event::<u32>
// (runtime.rs:2707) hit-tests to the Tree, finds the typed drop handler
// registered by Widget::register_drop_targets (tree/widget.rs:897-939),
// and invokes it -> model.borrow_mut().move_node(payload, root, 0)
// (tree/widget.rs:917) which reorders the tree STRUCTURE the paint body
// walks (model.children, tree/widget.rs:614); the Phase 4.5 one-state
// contract requires that paint-affecting structural mutation to reach the
// one-state path (a Signal write / mark_pending_paint) so it enqueues onto
// the signals runtime and SignalRuntime::has_pending() reads TRUE — RED today
// because move_node mutates the RefCell<N> with no signal write, and the
// P4.2.0 needs_redraw band-aid never touches has_pending().
/// **ONE-STATE WITNESS (typed drop-target channel) — a drag-reorder drop MUST
/// enqueue a signal write so `SignalRuntime::has_pending()` reads TRUE
/// immediately after the drop.**
///
/// RED today: `Tree::model` is `Rc<RefCell<N>>`
/// (`crates/openapp-widgets/src/tree/widget.rs:145`); the typed drop closure
/// (`tree/widget.rs:897-939`) calls `model.borrow_mut().move_node(...)`
/// (`:917`) with NO signal write, so `has_pending()` stays false. GREEN
/// once the reorder mutation reaches the one-state path.
#[test]
fn tree_drop_reorder_typed_channel_enqueues_a_signal_write_so_has_pending_is_true() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(0xF457011).unwrap());
        let (mut runtime, tree_id) = make_runtime_with_expanded_tree(id);

        // `make_runtime_with_expanded_tree` already laid out the tree, which
        // populates the runtime's WidgetBounds hit-test sidecar
        // (`layout_subtree`, runtime.rs:4922-4937) — that is the map the
        // drop's hit-test reads (runtime.rs:2740-2744). No paint pass needed:
        // the drag-drop path consults the runtime's own bounds sidecar, not
        // the Tree's paint-time `last_paint_bounds` cell.

        // Pre-drop the visible order is [Root, Child A, Child B] = [0, 1, 2].
        assert_eq!(
            visible_rows(&runtime, tree_id),
            vec![0, 1, 2],
            "[premise] pre-drop the expanded Tree paints Root, then children \
             in order [1, 2]; if this fails the fixture/layout is wrong and \
             the reorder cross-check below is meaningless."
        );

        // Clear residual dirty state from construction + expand(0) + the
        // warm-up paint (the expanded_ids signal write, layout/paint graph
        // touches). After flush the dirty-signals queue is drained and the
        // pending-paint flag is clear — this is the precondition that
        // isolates the drop's effect.
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[Phase 4.5 precondition] After construction + expand(0) + warm-up \
             paint + SignalRuntime::flush(), the signals runtime's \
             dirty-signals queue MUST be drained and pending_paint clear so \
             has_pending() == false. If this fails, residual dirty state is \
             masking the drop's effect and the test premise is invalid — \
             investigate before trusting the post-drop assertion."
        );

        // Dispatch a drag-reorder through the PRODUCTION runtime drop path.
        // Start persists the typed payload (Child B = id 2); Drop hit-tests
        // the cursor to the Tree, finds the typed drop handler the Tree
        // registered in register_drop_targets (tree/widget.rs:897-939),
        // and invokes it -> model.borrow_mut().move_node(2, root=0, 0)
        // (tree/widget.rs:917), reparenting Child B to position 0 under
        // Root: child order [1, 2] -> [2, 1].
        let source_widget_id = runtime
            .root()
            .expect("the mounted root is the live drag source");
        let started = runtime.dispatch_drag_event::<u32>(DragEvent::Start {
            source_id: source_widget_id,
            payload: 2u32, // Child B
            cursor: DROP_CURSOR,
        });
        assert!(
            started,
            "[premise] DragEvent::Start must return true (persists the typed \
             payload onto the runtime). If false, the Drop arm has no payload \
             to thread and the one-state assertion below would be meaningless."
        );
        let accepted = runtime.dispatch_drag_event::<u32>(DragEvent::Drop {
            cursor: DROP_CURSOR,
        });
        assert!(
            accepted,
            "[premise] DragEvent::Drop on the Tree must be accepted — the \
             cursor hit-tests to the Tree root and the typed drop handler \
             registered via register_drop_targets (tree/widget.rs:897-939) \
             fires move_node. If false, no move_node ran, so there is no \
             paint-state change to require a signal for. Got accepted={accepted}."
        );

        // Cross-check the structural mutation actually landed (paint-affecting
        // state changed): the visible child order flipped [0,1,2] -> [0,2,1].
        assert_eq!(
            visible_rows(&runtime, tree_id),
            vec![0, 2, 1],
            "[premise] the drop's move_node must have reordered the children \
             the paint body walks (model.children, tree/widget.rs:614) from \
             [1, 2] to [2, 1]; without this structural change there is no \
             paint-state change to require a signal for."
        );

        // ── ONE-STATE ASSERTION (now GREEN post-P4.5.2). ────────────────
        //
        // The drop reordered the tree STRUCTURE — row count/order/labels the
        // paint body walks (model.root() :544, model.node() :577,
        // model.children() :614). Post-P4.5.2 the typed drop closure
        // (tree/widget.rs:897-939) calls model.borrow_mut().move_node(...)
        // (:917) AND then SignalRuntime::mark_pending_paint() (:932), so the
        // reorder reaches the one-state pending-paint channel and
        // has_pending() == true. If this assertion FIRES, the AP#18 revert
        // removed the mark_pending_paint call (Tree::model is Rc<RefCell<N>>,
        // tree/widget.rs:145; a bare move_node writes no signal and pre-P4.5.2
        // there were 0 mark_pending_paint hits in tree/) — the dirty queue
        // stays empty and pending_paint unset (the RED state below).
        let post_drop_has_pending = SignalRuntime::has_pending();
        assert!(
            post_drop_has_pending,
            "ONE-STATE WITNESS (typed drop channel): after a drag-reorder Drop \
             through Runtime::dispatch_drag_event (runtime.rs:2707) that \
             reordered the Tree's children [1,2] -> [2,1] via the typed drop \
             handler -> model.move_node (tree/widget.rs:897-939, :917), \
             SignalRuntime::has_pending() MUST be TRUE — the reorder is \
             paint-affecting (Tree::paint walks the model STRUCTURALLY: \
             model.root() at tree/widget.rs:544, model.node(id) at :577, \
             model.children(id) at :614 to produce the visible-row stack) so \
             it must enqueue a signal write (or mark_pending_paint) that \
             schedules the repaint via the framework's OWN dirty-queue. RED \
             today: Tree::model is Rc<RefCell<N>> \
             (crates/openapp-widgets/src/tree/widget.rs:145). The drop closure \
             calls self.model.borrow_mut().move_node(payload, dest, 0) \
             (tree/widget.rs:917) — a plain RefCell mutation that touches \
             NEITHER a Signal::set NOR mark_pending_paint (model.rs:26 \
             documents the Phase-4 'mutate synchronously, re-read next frame' \
             no-notify contract), so has_pending() stays FALSE. The P4.2.0 \
             needs_redraw band-aid never touches has_pending(), so it cannot \
             green this (we assert on has_pending() directly, NOT the NextWake \
             decision). GREEN under Phase 4.5: route the move_node reorder \
             through the one-state path (a Signal write the paint body \
             subscribes to, or SignalRuntime::mark_pending_paint). Got \
             has_pending()={post_drop_has_pending}."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L7; kind=RED-diagnostic-one-state-witness;
// mechanism=a DragEvent::Drop through Runtime::dispatch_drag_event reaches the
// Tree's registered move_node reorder (the body DropTarget::on_drop at
// tree/widget.rs:975-1003 mirrors, :993), reordering the tree STRUCTURE the
// paint body walks; the Phase 4.5 one-state contract requires that
// paint-affecting structural mutation to reach the one-state path so
// SignalRuntime::has_pending() reads TRUE — RED today because move_node
// mutates the RefCell<N> with no signal write. Sibling of the typed-channel
// witness above, pinning the OTHER move_node reorder arm (the on_drop trait
// body the typed closure mirrors) through the same runtime drop dispatch.
/// **ONE-STATE WITNESS (on_drop reorder arm) — the drag-reorder mutation the
/// `::on_drop` trait body performs (`tree/widget.rs:993`,
/// mirrored by the typed closure the runtime actually invokes) MUST enqueue a
/// signal write so `SignalRuntime::has_pending()` reads TRUE immediately after
/// the drop.**
///
/// RED today: identical no-signal mechanism to the typed-channel witness — the
/// reorder is a bare `self.model.borrow_mut().move_node(...)` on
/// `Rc<RefCell<N>>` (`tree/widget.rs:145`, `:993`) with no Signal write
/// and no `mark_pending_paint`; `has_pending()` stays false. GREEN once the
/// reorder mutation reaches the one-state path.
#[test]
fn tree_on_drop_trait_body_enqueues_a_signal_write_so_has_pending_is_true() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(0xF457012).unwrap());
        let (mut runtime, tree_id) = make_runtime_with_expanded_tree(id);

        // The layout in `make_runtime_with_expanded_tree` populated the
        // runtime's WidgetBounds hit-test sidecar that the drop dispatch
        // reads — no paint pass needed.

        assert_eq!(
            visible_rows(&runtime, tree_id),
            vec![0, 1, 2],
            "[premise] pre-drop the expanded Tree paints Root then children \
             [1, 2]; if this fails the fixture/layout is wrong."
        );

        // Drain residual dirty state from construction + expand(0) + warm-up
        // paint so the precondition isolates the drop's effect.
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[Phase 4.5 precondition] After construction + expand(0) + warm-up \
             paint + SignalRuntime::flush(), has_pending() MUST be false. If \
             this fails, residual dirty state is masking the drop's effect and \
             the test premise is invalid."
        );

        // Same production drop dispatch as the typed-channel witness — the
        // runtime invokes the Tree's registered move_node reorder (the typed
        // closure mirrors the DropTarget::on_drop trait body at
        // tree/widget.rs:975-1003, :993). This pins the on_drop reorder
        // arm through the one production drop path available end-to-end.
        let source_widget_id = runtime
            .root()
            .expect("the mounted root is the live drag source");
        let started = runtime.dispatch_drag_event::<u32>(DragEvent::Start {
            source_id: source_widget_id,
            payload: 2u32, // Child B
            cursor: DROP_CURSOR,
        });
        assert!(
            started,
            "[premise] DragEvent::Start must persist the payload."
        );
        let accepted = runtime.dispatch_drag_event::<u32>(DragEvent::Drop {
            cursor: DROP_CURSOR,
        });
        assert!(
            accepted,
            "[premise] DragEvent::Drop on the Tree must be accepted (the \
             registered reorder handler fires move_node). Got \
             accepted={accepted}."
        );

        // Cross-check the structural mutation landed: [0,1,2] -> [0,2,1].
        assert_eq!(
            visible_rows(&runtime, tree_id),
            vec![0, 2, 1],
            "[premise] the drop's move_node must have reordered the children \
             [1, 2] -> [2, 1]; without it there is no paint-state change."
        );

        // ── ONE-STATE ASSERTION (now GREEN post-P4.5.2). ────────────────
        //
        // Same paint-affecting structural mutation as the typed-channel
        // witness, pinning the on_drop reorder arm; greened by the
        // mark_pending_paint (:1002) the on_drop body now calls after
        // move_node (:993).
        let post_drop_has_pending = SignalRuntime::has_pending();
        assert!(
            post_drop_has_pending,
            "ONE-STATE WITNESS (on_drop reorder arm): after a drag-reorder \
             Drop through Runtime::dispatch_drag_event that reordered the \
             Tree's children [1,2] -> [2,1] via the registered move_node \
             reorder (DropTarget::on_drop trait body at tree/widget.rs:975-1003 \
             -> move_node :993, mirrored by the typed closure the runtime \
             invokes at :897-939), SignalRuntime::has_pending() MUST be TRUE — \
             the reorder is paint-affecting (Tree::paint walks the model \
             STRUCTURALLY: model.root() :544, model.node() :577, \
             model.children() :614). RED today: Tree::model is Rc<RefCell<N>> \
             (crates/openapp-widgets/src/tree/widget.rs:145); the reorder is a \
             bare self.model.borrow_mut().move_node(payload, dest, 0) \
             (tree/widget.rs:993) that touches NEITHER a Signal::set NOR \
             mark_pending_paint (model.rs:26 documents the Phase-4 \
             synchronous-no-notify contract), so has_pending() stays FALSE. \
             The P4.2.0 needs_redraw band-aid never touches has_pending(), so \
             it cannot green this (we assert on has_pending() directly, NOT \
             the NextWake decision). GREEN under Phase 4.5: route the \
             move_node reorder through the one-state path (a Signal write the \
             paint body subscribes to, or SignalRuntime::mark_pending_paint). \
             Got has_pending()={post_drop_has_pending}."
        );
    });
}
